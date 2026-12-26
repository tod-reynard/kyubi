// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A text file in the media viewer (D570;
//! [ui-and-keyboard.md, Media viewer](../../../../docs/ui-and-keyboard.md#media-viewer)):
//! its lines with their numbers, wrapped at the window's width and coloured
//! by the file's name, and a Markdown file as the document it writes (D571),
//! with its source one key away.
//!
//! The file is a stranger's, up to 4 MiB of it. So all that reads it whole
//! runs off the main thread, before it is shown and again when the window's
//! width is another one: the core cuts its lines into rows of a bounded
//! length (`kyubi_core::text_file::text_rows`), and only the rows in sight
//! are drawn.
//!
//! What is copied is the file's own text: a selection by the bytes of the
//! file it goes from and to, so that a wrapped line is copied as one, and a
//! character drawn as its name as itself.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    AnyElement, AppContext as _, Context, InteractiveElement as _, IntoElement as _, ListAlignment,
    ListOffset, ListState, MouseButton, ParentElement as _, Pixels, Role, ScrollStrategy,
    StatefulInteractiveElement as _, Styled as _, Task, UniformListScrollHandle, Window, div, font,
    list, px, uniform_list,
};
use gpui_base::TextSelection;
use kyubi_core::app_link::{self, AppLink};
use kyubi_core::egress::{LinkAction, link_action_for};
use kyubi_core::rich_text::Theme;
use kyubi_core::text_file::{MarkdownView, text_rows};

use super::Workspace;
use super::link_opener::{LinkAsk, facts};
use super::media_viewer::{MediaViewer, SIDE, actions};
use super::rich_rows::document::{self, Document};
use super::status::StatusLine;
use super::text_line::line;
use super::text_select::{self, Picked, Said, Selectable};
use crate::clipboard;
use crate::syntax::{self, FILE_TIME, Syntax};
use crate::theme::fonts::code;
use crate::theme::{Tokens, scaled};

/// The size of the text, and the height of a row.
const TEXT: f32 = 12.5;
const ROW: f32 = 18.;
/// The space on each side of a row, and between its number and its text.
const EDGE: f32 = 14.;
/// The rows a key moves the page by.
const STEP: f32 = 3.;
/// About how tall a block of a document is before it was drawn.
const BLOCK: f32 = 40.;

/// A row of the file: the bytes it is of, and its line, from 1. A row whose
/// line is the row's before it goes on with that line.
#[derive(Clone, Copy)]
struct Row {
    from: u32,
    to: u32,
    line: u32,
}

/// The width there is for a row with its number, in the advances of a
/// character.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Width {
    all: f32,
    advance: f32,
}

impl Width {
    /// What `window` gives a page.
    pub(super) fn of(window: &Window) -> Self {
        let rem = window.rem_size();
        let sides = 2. * f32::from(scaled(SIDE).to_pixels(rem));
        let edges = 3. * f32::from(scaled(EDGE).to_pixels(rem));
        let texts = window.text_system();
        let size = scaled(TEXT).to_pixels(rem);
        let advance = texts
            .em_advance(texts.resolve_font(&font(code())), size)
            .map_or(f32::from(size) * 0.6, f32::from);
        Self {
            all: f32::from(window.viewport_size().width) - sides - edges,
            advance: advance.max(1.),
        }
    }

    /// The cells a row of text has beside the numbers of `lines` lines.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a small whole number; one past the range is the range's end"
    )]
    fn cells(self, lines: usize) -> usize {
        let cells = (self.all / self.advance).floor().max(0.) as usize;
        cells.saturating_sub(digits(lines))
    }
}

/// How many digits the number of the last of `lines` lines has.
fn digits(lines: usize) -> usize {
    lines.checked_ilog10().map_or(1, |tens| tens as usize + 1)
}

/// `text` cut into rows of `cells`.
fn wrapped(text: &str, cells: usize) -> Vec<Row> {
    let chars: Vec<char> = text.chars().collect();
    let cut = text_rows(&chars, cells);
    let mut chars = chars.into_iter();
    // The rows come in order, so one walk finds the bytes of them all.
    let (mut at, mut byte) = (0, 0);
    let mut place = |to: usize| {
        while at < to
            && let Some(c) = chars.next()
        {
            at += 1;
            byte += c.len_utf8();
        }
        u32::try_from(byte).unwrap_or(u32::MAX)
    };
    cut.iter()
        .map(|row| Row {
            from: place(row.from),
            to: place(row.to),
            line: u32::try_from(row.line).unwrap_or(u32::MAX),
        })
        .collect()
}

/// A file as it was read off the main thread.
pub(super) struct Read {
    text: Arc<str>,
    classes: Vec<(Range<usize>, Syntax)>,
    lines: usize,
    rows: Vec<Row>,
    cells: usize,
    document: Option<(Theme, Result<Document, MarkdownView>)>,
}

/// Reads the file `text`, called `name`, for a page of `width`, and as
/// Markdown too where `markdown` gives the theme to read it for.
pub(super) fn read(text: Arc<str>, name: &str, width: Width, markdown: Option<Theme>) -> Read {
    // A `\r` alone ends a line too, as the core has it (TF-13).
    let ends = text.matches(['\n', '\r']).count() - text.matches("\r\n").count();
    let lines = ends + usize::from(!text.ends_with(['\n', '\r']));
    let cells = width.cells(lines);
    Read {
        classes: syntax::highlight_file(name, &text, Instant::now() + FILE_TIME),
        rows: wrapped(&text, cells),
        document: markdown.map(|theme| (theme, document::read(&text, theme))),
        lines,
        cells,
        text,
    }
}

/// A Markdown file as a document.
struct Rendered {
    theme: Theme,
    read: Result<Rc<Document>, MarkdownView>,
    list: ListState,
    /// The size of the interface it was last measured at.
    rem: Pixels,
    reading: Task<()>,
}

/// A text file that is shown.
pub(super) struct Page {
    text: Arc<str>,
    classes: Vec<(Range<usize>, Syntax)>,
    lines: usize,
    rows: Vec<Row>,
    /// The cells the rows are cut for, or are being cut for.
    cells: usize,
    cutting: Task<()>,
    scroll: UniformListScrollHandle,
    document: Option<Rendered>,
    /// Whether the source of a document is shown in its place.
    source: bool,
    picked: Picked,
    /// The bytes of the file each selected row has selected, by its place.
    selected: Rc<RefCell<HashMap<usize, Range<usize>>>>,
}

/// Where a key moves the page.
#[derive(Clone, Copy)]
pub(super) enum Go {
    /// A few lines, down or up.
    Lines(bool),
    /// As many pages down, or up where it is less than none.
    Pages(f32),
    /// To its end, or its beginning.
    End(bool),
}

/// The list of `document`'s blocks, from its first.
fn blocks_of(document: &Result<Rc<Document>, MarkdownView>) -> ListState {
    let count = document.as_ref().map_or(0, |document| document.len());
    ListState::new(count, ListAlignment::Top, px(600.))
}

impl Page {
    /// The page of a file that was read, at its beginning.
    pub(super) fn new(read: Read, window: &Window) -> Self {
        let document = read.document.map(|(theme, read)| {
            let read = read.map(Rc::new);
            Rendered {
                theme,
                list: blocks_of(&read),
                read,
                rem: window.rem_size(),
                reading: Task::ready(()),
            }
        });
        Self {
            text: read.text,
            classes: read.classes,
            lines: read.lines,
            rows: read.rows,
            cells: read.cells,
            cutting: Task::ready(()),
            scroll: UniformListScrollHandle::new(),
            document,
            source: false,
            picked: Picked::default(),
            selected: Rc::default(),
        }
    }

    /// The document that is shown, where it is and not its source.
    fn shown_document(&self) -> Option<(&Rc<Document>, &ListState)> {
        let rendered = self.document.as_ref().filter(|_| !self.source)?;
        Some((rendered.read.as_ref().ok()?, &rendered.list))
    }

    /// The page's state in a snapshot: `text`, or for a Markdown file
    /// `document` or `source`.
    pub(super) fn name(&self) -> &'static str {
        match &self.document {
            None => "text",
            Some(_) if self.shown_document().is_some() => "document",
            Some(_) => "source",
        }
    }

    /// Whether the file has a document and a source to go between.
    pub(super) fn has_both(&self) -> bool {
        self.document.as_ref().is_some_and(|d| d.read.is_ok())
    }

    /// The row at the top, as the last frame drew them.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "a place among rows of one height; off by one it is still near"
    )]
    fn top(&self) -> usize {
        let scroll = self.scroll.0.borrow();
        let all = scroll
            .last_item_size
            .map_or(0., |size| f32::from(size.contents.height));
        let down = -f32::from(scroll.base_handle.offset().y);
        if all <= 0. {
            return 0;
        }
        (down / all * self.rows.len() as f32).round().max(0.) as usize
    }

    /// The number of the line at the top, for the snapshot; none while a
    /// document is shown.
    pub(super) fn top_line(&self) -> Option<u32> {
        let row = self.rows.get(self.top());
        row.filter(|_| self.shown_document().is_none())
            .map(|row| row.line)
    }

    /// What is said of the file under it.
    pub(super) fn note(&self) -> Option<&'static str> {
        let rendered = self.document.as_ref()?;
        match &rendered.read {
            Ok(document) if document.shortened() && !self.source => {
                Some("The rest of this document is too long to show. Its source has it all.")
            }
            Ok(_) => None,
            Err(MarkdownView::TooLarge) => {
                Some("Shown as its source: the document is too large to draw")
            }
            Err(MarkdownView::TooDeep) => {
                Some("Shown as its source: the document is nested too deeply to draw")
            }
            Err(MarkdownView::TooMuchHtml | MarkdownView::Rendered) => {
                Some("Shown as its source: the document holds too much HTML to draw")
            }
        }
    }

    /// Goes between a document and its source.
    pub(super) fn toggle_source(&mut self) {
        if self.has_both() {
            self.source = !self.source;
        }
    }

    /// Moves what is shown.
    pub(super) fn go(&self, go: Go, window: &Window) {
        let step = scaled(ROW * STEP).to_pixels(window.rem_size());
        let handle = self.scroll.0.borrow().base_handle.clone();
        let document = self.shown_document().map(|(_, list)| list);
        let height = match document {
            Some(list) => list.viewport_bounds().size.height,
            None => handle.bounds().size.height,
        };
        let by = match go {
            Go::Lines(down) => step * if down { 1. } else { -1. },
            // A page leaves some of the last one in sight.
            Go::Pages(pages) => (height - step) * pages,
            Go::End(end) => {
                match document {
                    Some(list) if end => list.scroll_to_end(),
                    Some(list) => list.scroll_to(ListOffset::default()),
                    None if end => self.scroll.scroll_to_bottom(),
                    None => self.scroll.scroll_to_item(0, ScrollStrategy::Top),
                }
                return;
            }
        };
        if let Some(list) = document {
            list.scroll_by(by);
        } else {
            let mut offset = handle.offset();
            offset.y = (offset.y - by).clamp(-handle.max_offset().y, px(0.));
            handle.set_offset(offset);
        }
    }

    /// The classes that colour the bytes from `from` on.
    fn classes_from(&self, from: usize) -> &[(Range<usize>, Syntax)] {
        let first = self.classes.partition_point(|(range, _)| range.end <= from);
        self.classes.get(first..).unwrap_or_default()
    }

    /// The file's own text that the selection takes in.
    fn selected(&self) -> Option<&str> {
        let selected = self.selected.borrow();
        let mut parts = self
            .picked
            .places()
            .filter_map(|at| selected.get(&at).cloned());
        let first = parts.next()?;
        let whole = parts.fold(first, |all, part| {
            all.start.min(part.start)..all.end.max(part.end)
        });
        self.text.get(whole).filter(|text| !text.is_empty())
    }

    /// Row `ix`, with the number of its line where it begins one.
    fn render_row(&self, ix: usize, place: (u64, u64), t: &Tokens) -> AnyElement {
        let Some(row) = self.rows.get(ix) else {
            return div().into_any_element();
        };
        let (from, to) = (row.from as usize, row.to as usize);
        let goes_on = ix
            .checked_sub(1)
            .and_then(|before| self.rows.get(before))
            .is_some_and(|before| before.line == row.line);
        let own = self.text.get(from..to).unwrap_or_default();
        let before = self
            .text
            .get(..from)
            .and_then(|text| text.chars().next_back());
        let drawn = Rc::new(line(
            own,
            from,
            before.filter(|_| goes_on),
            self.classes_from(from),
            t,
        ));
        let styled = drawn.styled();
        let said: Said = {
            let (drawn, text) = (Rc::clone(&drawn), Arc::clone(&self.text));
            let selected = Rc::clone(&self.selected);
            Rc::new(move |range| {
                let own = drawn.own(range);
                let own = from + own.start..from + own.end;
                let said = text.get(own.clone()).unwrap_or_default().to_owned();
                selected.borrow_mut().insert(ix, own);
                said
            })
        };
        let over = text_select::overlay(
            Selectable {
                place: (place.0, kyubi_matrix::account::rows::RowKey(place.1), ix),
                order: text_select::order(ix, 0),
                text: drawn.text.clone(),
                layout: styled.layout().clone(),
                said,
                colour: t.link,
            },
            &self.picked,
        );
        let number = if goes_on {
            String::new()
        } else {
            row.line.to_string()
        };
        let said = match drawn.text.trim() {
            "" => "Blank line".into(),
            _ => drawn.text.clone(),
        };
        div()
            .id(("media-viewer-row", ix))
            .role(Role::Paragraph)
            .aria_label(said)
            .accessibility_id(format!("kyubi.media_viewer.row.{ix}"))
            .debug_selector(|| format!("media-viewer-row-{ix}"))
            .w_full()
            .h(scaled(ROW))
            .px(scaled(EDGE))
            .flex()
            .flex_row()
            .gap(scaled(EDGE))
            .child(
                div()
                    .flex_none()
                    // As wide as the last line's number, whose digits are all
                    // of one width.
                    .child(format!("{number:>width$}", width = digits(self.lines)))
                    .text_color(t.text_muted.opacity(t.fade(0.7))),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(styled)
                    .child(over),
            )
            .into_any_element()
    }
}

impl MediaViewer {
    /// The page that is shown.
    fn page_mut(&mut self) -> Option<&mut Page> {
        self.shown.page_mut()
    }

    /// Has the page of `text`, which was cut for another width or read for
    /// another theme, made for this window's.
    pub(super) fn keep_page(
        &mut self,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(page) = self.shown.page_mut() else {
            return;
        };
        let cells = Width::of(window).cells(page.lines);
        if page.cells != cells {
            page.cells = cells;
            let text = Arc::clone(&page.text);
            let cut = cx.background_spawn(async move { wrapped(&text, cells) });
            page.cutting = cx.spawn_in(window, async move |this, cx| {
                let rows = cut.await;
                let _closed = this.update_in(cx, |this, window, cx| {
                    let Some(page) = this.page_mut() else {
                        return;
                    };
                    // What was at the top stays there, and a selection is one
                    // of the rows that were.
                    let top = page.rows.get(page.top());
                    let from = top.map_or(0, |row| row.from);
                    let top = rows.partition_point(|row| row.from <= from);
                    page.rows = rows;
                    let top = top.saturating_sub(1);
                    page.scroll.scroll_to_item_strict(top, ScrollStrategy::Top);
                    page.selected.borrow_mut().clear();
                    TextSelection::clear(window, cx);
                    this.tell(cx);
                });
            });
        }
        let Some(rendered) = &mut page.document else {
            return;
        };
        if rendered.rem != window.rem_size() {
            rendered.rem = window.rem_size();
            rendered.list.remeasure();
        }
        let theme = document::theme(t);
        let was = rendered.theme;
        if (was.background, was.high_contrast) != (theme.background, theme.high_contrast) {
            rendered.theme = theme;
            let text = Arc::clone(&page.text);
            let read = cx.background_spawn(async move { document::read(&text, theme) });
            rendered.reading = cx.spawn(async move |this, cx| {
                let read = read.await.map(Rc::new);
                let _closed = this.update(cx, |this, cx| {
                    let page = this.page_mut();
                    if let Some(rendered) = page.and_then(|page| page.document.as_mut()) {
                        // The same blocks in other colours.
                        let count = |read: &Result<Rc<Document>, _>| {
                            read.as_ref().map_or(0, |document| document.len())
                        };
                        if count(&read) == count(&rendered.read) {
                            rendered.list.remeasure();
                        } else {
                            // One of the two was stopped by the time it took.
                            rendered.list = blocks_of(&read);
                        }
                        rendered.read = read;
                    }
                    this.tell(cx);
                });
            });
        }
    }

    /// `media_viewer::CopyText`: copies the whole file.
    pub(super) fn copy_file(&mut self, cx: &mut Context<'_, Self>) {
        let Some(text) = self.page_mut().map(|page| Arc::clone(&page.text)) else {
            return;
        };
        self.copy_as("File text", &text, cx);
    }

    /// The window's copy: of the selected text of the page. An image has
    /// none, and leaves it to what is under the viewer.
    pub(super) fn copy_selected(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(page) = self.page_mut() else {
            cx.propagate();
            return;
        };
        let text = if page.shown_document().is_some() {
            text_select::selected_text(window, cx)
        } else {
            page.selected().unwrap_or_default().to_owned()
        };
        if text.is_empty() {
            let _closed = self.workspace.update(cx, |ws, cx| {
                ws.say("Refused: no text is selected", cx);
            });
        } else {
            self.copy_as("Selected text", &text, cx);
        }
    }

    /// Puts `text` on the clipboard as the viewer's account, and says so.
    fn copy_as(&self, what: &str, text: &str, cx: &mut Context<'_, Self>) {
        let account = self.place.0;
        let _closed = self.workspace.update(cx, |ws, cx| {
            let from = ws.origin(account);
            let copied = clipboard::copy(text, from.as_ref(), cx);
            ws.status = Some(StatusLine::copied(what, copied));
            ws.data_revision += 1;
            cx.notify();
        });
    }

    /// `media_viewer::OpenLink`: opens a link of the document as the core
    /// says for the account's network policy, as a message's link is opened.
    pub(super) fn open_link(
        &mut self,
        action: &actions::OpenLink,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let found = self
            .page_mut()
            .and_then(|page| page.shown_document())
            .and_then(|(document, _)| document.link(action.link))
            .map(ToOwned::to_owned);
        let Some(href) = found else {
            return;
        };
        let (panel, account, row) = (self.panel, self.place.0, self.at.row);
        self.ask(
            move |ws, window, cx| ws.open_file_link(panel, account, row, href, window, cx),
            window,
            cx,
        );
    }

    /// The stage of the page.
    pub(super) fn render_page(&self, t: &Tokens, cx: &mut Context<'_, Self>) -> AnyElement {
        let (panel, row) = (self.panel.raw(), self.at.row.map_or(0, |row| row.0));
        let Some(page) = self.shown.page() else {
            return div().into_any_element();
        };
        let (empty, content, bar) = if let Some((document, list_state)) = page.shown_document() {
            let (document, picked) = (Rc::clone(document), page.picked.clone());
            let empty = document.len() == 0;
            let bar = crate::scroll::list_scroll_bar(list_state, px(BLOCK));
            let workspace = self.workspace.clone();
            let blocks = list(list_state.clone(), move |ix, _, cx| {
                let Some(ws) = workspace.upgrade() else {
                    return div().into_any_element();
                };
                ws.read(cx).render_document_item(
                    (&document, ix),
                    (panel, kyubi_matrix::account::rows::RowKey(row)),
                    &picked,
                    Rc::new(|link| Box::new(actions::OpenLink { link })),
                    &workspace,
                    cx,
                )
            });
            (
                empty,
                blocks.size_full().into_any_element(),
                bar.into_any_element(),
            )
        } else {
            let count = page.rows.len();
            let bar = div()
                .absolute()
                .inset_0()
                .child(crate::scroll::scroll_bar(&page.scroll));
            let scroll = page.scroll.clone();
            let rows = uniform_list(
                "media-viewer-rows",
                count,
                cx.processor(move |this, range: Range<usize>, _, cx| {
                    let Some(ws) = this.workspace.upgrade() else {
                        return Vec::new();
                    };
                    let t = ws.read(cx).tokens.clone();
                    let Some(page) = this.shown.page() else {
                        return Vec::new();
                    };
                    range
                        .map(|ix| page.render_row(ix, (panel, row), &t))
                        .collect()
                }),
            )
            .size_full()
            .track_scroll(&scroll)
            .font_family(code())
            .text_size(scaled(TEXT))
            .line_height(scaled(ROW));
            (
                page.rows.is_empty(),
                rows.into_any_element(),
                bar.into_any_element(),
            )
        };
        let empty = empty.then(|| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .text_color(t.text_muted)
                .child(if page.text.is_empty() {
                    "This file is empty"
                } else {
                    "Nothing of this document can be drawn. Its source has it all."
                })
        });
        let focus = self.focus.clone();
        div()
            .id("media-viewer-page")
            .debug_selector(|| "media-viewer-page".to_owned())
            .role(Role::Document)
            .aria_label("Text of the file")
            .accessibility_id("kyubi.media_viewer.text")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .bg(t.surface)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx);
            })
            .child(content)
            .children(empty)
            .child(bar)
            .into_any_element()
    }
}

impl Workspace {
    /// Opens `href`, a link of a file of message `row` in `panel`, which the
    /// viewer shows. One that opens in the app, or shows a setting (D710),
    /// closes the viewer first; the
    /// question about another is drawn over it.
    fn open_file_link(
        &mut self,
        panel: kyubi_core::layout::PanelId,
        account: usize,
        row: Option<kyubi_matrix::account::rows::RowKey>,
        href: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // As for a link of the message itself (D46).
        let pooled = self.message_rows(panel).is_some_and(|(_, _, rows)| {
            let row = rows.iter().find(|r| Some(r.key) == row);
            row.is_some_and(|row| row.pool.is_some())
        });
        if pooled {
            self.say(super::rich_rows::POOLED_LINK, cx);
            return;
        }
        match app_link::parse(&href) {
            // The settings would open behind the viewer (D710).
            Some(link @ AppLink::Setting { .. }) => {
                self.close_viewer(window, cx);
                self.open_app_link(&link, window, cx);
                return;
            }
            Some(AppLink::Unknown) => {
                self.say(super::link_opener::UNKNOWN_LINK, cx);
                return;
            }
            None => {}
        }
        let policy = self.panel_policy(account, cx);
        let panel = panel.raw();
        match link_action_for(&facts(&href), policy) {
            LinkAction::OpenInApp if super::rich_rows::names_a_person(&href) => {
                self.close_viewer(window, cx);
                self.show_linked_person(panel, account, href, window, cx);
            }
            LinkAction::OpenInApp => {
                self.close_viewer(window, cx);
                self.send_link(panel, account, href, false, window, cx);
            }
            LinkAction::Confirm { bypasses_proxy } => {
                let ask = LinkAsk::Open {
                    href,
                    bypasses_proxy,
                };
                self.ask_link(panel, ask, cx);
            }
            LinkAction::CopyOnly => self.ask_link(panel, LinkAsk::Copy { href }, cx),
            LinkAction::Refuse => self.say("Refused: this link is never opened", cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Row, Width, digits, wrapped};

    #[test]
    fn rows_are_the_bytes_of_their_part_of_the_file() {
        let text = "é狐 fn\n\n👩x\nlast";
        let rows = wrapped(text, 80);
        let shown: Vec<(&str, u32)> = rows
            .iter()
            .map(|Row { from, to, line }| {
                let own = text.get(*from as usize..*to as usize);
                (own.expect("whole characters"), *line)
            })
            .collect();
        assert_eq!(shown, [("é狐 fn", 1), ("", 2), ("👩x", 3), ("last", 4)]);
    }

    #[test]
    fn a_row_has_the_width_its_number_leaves() {
        assert_eq!([0, 1, 9, 10, 99_999].map(digits), [1, 1, 1, 2, 5]);
        let width = Width {
            all: 805.,
            advance: 10.,
        };
        assert_eq!(width.cells(5), 79);
        assert_eq!(width.cells(1_000), 76);
        let narrow = Width {
            all: -30.,
            advance: 10.,
        };
        assert_eq!(narrow.cells(5), 0);
    }
}
