// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A message's rich text in a timeline row
//! ([ui-and-keyboard.md, Rich text](../../../../docs/ui-and-keyboard.md#rich-text-formatted_body-to-kyubis-span-model)).
//!
//! A row whose event carries an HTML `formatted_body` is drawn from it:
//! [`crate::html::tokens`] parses it, `kyubi_core::rich_text::sanitize`
//! decides what is kept (HS-1 to HS-8), and this module draws the answer as
//! blocks of styled text, slicing each text run where the core proved a
//! character boundary. When the sanitizer keeps nothing, or there is no
//! `formatted_body`, the row shows `body` as plain text.
//!
//! A `MatrixLink` node is drawn as a mention and a `Link` node as a link,
//! and a click on either runs [`actions::OpenLink`], which asks the core's
//! `link_action_for` with the panel's network policy (LA-1 to LA-11). On
//! `OpenInApp` the panel's account finds what the Matrix link names
//! (`kyubi_matrix::account::links`); every other answer is the link
//! opener's (`link_opener.rs`). An image shows its `alt` text only: nothing
//! is fetched.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use gpui::{
    AnyElement, Context, FontStyle, FontWeight, HighlightStyle, Hsla, InteractiveText, IntoElement,
    ParentElement, Rgba, SharedString, StrikethroughStyle, StyledText, UnderlineStyle, Window, div,
    prelude::*, px,
};
use kyubi_core::egress::{LinkAction, link_action_for};
use kyubi_core::layout::OpenKind;
use kyubi_core::rich_text::{HtmlToken, Kind, Limits, Rgb, RichToken, Theme, sanitize};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::focused::FocusTarget;
use kyubi_matrix::account::links::{LinkCommand, LinkTarget, LinkedEvent, link_reply};
use kyubi_matrix::account::rows::{RoomKey, RowKey, TimelineRow};

use super::link_opener::{LinkAsk, facts};
use super::{PanelKind, Workspace};
use crate::theme::Tokens;

/// The rich-text actions: core timeline actions.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument struct holds integers"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Open a link of a message as the core says for the panel's network
    /// policy: a Matrix link in the app, through the panel's account; a web
    /// link in the browser after a confirmation, or only copied. With no
    /// arguments, the first link of the selected message.
    #[derive(Clone, PartialEq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = timeline)]
    pub struct OpenLink {
        /// The timeline panel's ID, as the snapshot gives it; the focused
        /// panel when absent. A click names the panel it was in.
        #[serde(default)]
        pub panel: Option<u64>,
        /// The row's key, as the snapshot gives it; the selected row when
        /// absent.
        #[serde(default)]
        pub row: Option<u64>,
        /// The link's place among the row's links, from 0.
        #[serde(default)]
        pub link: usize,
    }
}

/// How a block is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Text,
    Heading,
    Quote,
    Code,
    Rule,
}

/// The inline styles in force over a stretch of text.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Inline {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    code: bool,
    link: bool,
    mention: bool,
    spoiler: bool,
    colour: Option<Rgb>,
}

/// One block of drawn text.
struct Block {
    kind: BlockKind,
    indent: usize,
    text: String,
    styles: Vec<(Range<usize>, Inline)>,
    /// The links in the text, with their place in [`Prepared::links`].
    links: Vec<(Range<usize>, usize)>,
}

impl Block {
    fn new(kind: BlockKind, indent: usize) -> Self {
        Self {
            kind,
            indent,
            text: String::new(),
            styles: Vec::new(),
            links: Vec::new(),
        }
    }
}

/// A message's rich text, ready to draw.
pub(super) struct Prepared {
    blocks: Vec<Block>,
    /// The targets of the links, Matrix links and others, in document
    /// order.
    links: Vec<String>,
    shortened: bool,
}

/// What a node open on the walk's stack is.
enum Open {
    /// A block, and whether it is a quote or a code block.
    Block { quote: bool, code: bool },
    /// An ordered or bullet list, with its next number.
    List(Option<u64>),
    /// An inline with the styles in force before it.
    Inline(Inline),
    /// A link: the styles before it, the link's start in the current
    /// block's text, and its place in [`Prepared::links`].
    Link(Inline, usize, usize),
}

/// Turns the sanitizer's tokens into blocks. Branches only on what the core
/// decided: every kind it kept is drawn.
fn prepare_tokens(input: &[HtmlToken], rich: &[RichToken], shortened: bool) -> Prepared {
    let mut blocks = Vec::new();
    let mut links = Vec::new();
    let mut stack: Vec<Open> = Vec::new();
    let mut inline = Inline::default();
    let mut quote = 0_usize;
    let mut code = false;
    let mut current = Block::new(BlockKind::Text, 0);
    // The marker of a list item, put before the item's first text.
    let mut marker: Option<String> = None;

    let indent = |stack: &[Open], quote: usize| {
        quote + stack.iter().filter(|o| matches!(o, Open::List(_))).count()
    };
    let finish = |current: &mut Block, blocks: &mut Vec<Block>, kind: BlockKind, indent: usize| {
        let done = std::mem::replace(current, Block::new(kind, indent));
        if !done.text.is_empty() || done.kind == BlockKind::Rule {
            blocks.push(done);
        }
    };
    let push_text =
        |current: &mut Block, marker: &mut Option<String>, text: &str, inline: Inline| {
            if let Some(m) = marker.take() {
                current.text.push_str(&m);
            }
            let start = current.text.len();
            current.text.push_str(text);
            current.styles.push((start..current.text.len(), inline));
        };

    for token in rich {
        match token {
            RichToken::Open { kind, .. } => {
                let block_kind = match kind {
                    Kind::Heading(_) => Some(BlockKind::Heading),
                    Kind::CodeBlock => Some(BlockKind::Code),
                    Kind::Quote => Some(BlockKind::Quote),
                    Kind::Paragraph
                    | Kind::Item
                    | Kind::Table
                    | Kind::Row
                    | Kind::Caption
                    | Kind::Details
                    | Kind::Summary
                    | Kind::BulletList
                    | Kind::OrderedList { .. } => Some(BlockKind::Text),
                    _ => None,
                };
                if let Some(block_kind) = block_kind {
                    match kind {
                        Kind::Quote => quote += 1,
                        Kind::CodeBlock => code = true,
                        _ => {}
                    }
                    let block_kind = if quote > 0 && block_kind == BlockKind::Text {
                        BlockKind::Quote
                    } else if code {
                        BlockKind::Code
                    } else {
                        block_kind
                    };
                    let list = match kind {
                        Kind::BulletList => Some(Open::List(None)),
                        Kind::OrderedList { start } => Some(Open::List(Some(start.unwrap_or(1)))),
                        _ => None,
                    };
                    if matches!(kind, Kind::Item) {
                        marker = Some(
                            match stack.iter_mut().rev().find_map(|o| match o {
                                Open::List(next) => Some(next),
                                _ => None,
                            }) {
                                Some(Some(n)) => {
                                    let m = format!("{n}. ");
                                    *n = n.saturating_add(1);
                                    m
                                }
                                _ => "\u{2022} ".to_owned(),
                            },
                        );
                    }
                    let level = indent(&stack, quote);
                    finish(&mut current, &mut blocks, block_kind, level);
                    stack.push(list.unwrap_or(Open::Block {
                        quote: matches!(kind, Kind::Quote),
                        code: matches!(kind, Kind::CodeBlock),
                    }));
                    continue;
                }
                if let Kind::Cell { .. } = kind {
                    if !current.text.is_empty() {
                        current.text.push_str(" \u{2502} ");
                    }
                    stack.push(Open::Inline(inline));
                    continue;
                }
                let before = inline;
                match kind {
                    Kind::Bold => inline.bold = true,
                    Kind::Italic => inline.italic = true,
                    Kind::Underline => inline.underline = true,
                    Kind::Strike => inline.strike = true,
                    Kind::Code { .. } => inline.code = true,
                    Kind::Link { .. } => inline.link = true,
                    Kind::Colour { colour } => inline.colour = Some(*colour),
                    Kind::Spoiler { .. } => inline.spoiler = true,
                    _ => {}
                }
                let href = match kind {
                    Kind::MatrixLink { href } => {
                        inline.mention = true;
                        Some(href)
                    }
                    Kind::Link { href } => Some(href),
                    _ => None,
                };
                if let Some(href) = href {
                    links.push(href.clone());
                    let start = current.text.len() + marker.as_ref().map_or(0, String::len);
                    stack.push(Open::Link(before, start, links.len() - 1));
                } else {
                    stack.push(Open::Inline(before));
                }
            }
            RichToken::Close => match stack.pop() {
                Some(Open::Inline(before)) => inline = before,
                Some(Open::Link(before, start, place)) => {
                    inline = before;
                    let end = current.text.len();
                    if end > start {
                        current.links.push((start..end, place));
                    }
                }
                Some(closed @ (Open::Block { .. } | Open::List(_))) => {
                    if let Open::Block { quote: q, code: c } = closed {
                        quote -= usize::from(q);
                        code &= !c;
                    }
                    let level = indent(&stack, quote);
                    let kind = if quote > 0 {
                        BlockKind::Quote
                    } else if code {
                        BlockKind::Code
                    } else {
                        BlockKind::Text
                    };
                    finish(&mut current, &mut blocks, kind, level);
                }
                None => {}
            },
            RichToken::Text { source, len } => {
                let text = match input.get(*source) {
                    Some(HtmlToken::Text(text)) => text.get(..*len).unwrap_or(""),
                    _ => "",
                };
                push_text(&mut current, &mut marker, text, inline);
            }
            RichToken::Break { .. } => current.text.push('\n'),
            RichToken::Rule { .. } => {
                let level = indent(&stack, quote);
                finish(&mut current, &mut blocks, BlockKind::Rule, level);
                finish(&mut current, &mut blocks, BlockKind::Text, level);
            }
            RichToken::Image { alt, .. } => {
                let shown = match alt {
                    Some(alt) => format!("[image: {alt}]"),
                    None => "[image]".to_owned(),
                };
                push_text(&mut current, &mut marker, &shown, inline);
            }
        }
    }
    let level = indent(&stack, quote);
    finish(&mut current, &mut blocks, BlockKind::Text, level);
    Prepared {
        blocks,
        links,
        shortened,
    }
}

/// The parsed and sanitized rich text of one HTML body, against one
/// background, or `None` when the sanitizer keeps nothing.
pub(super) fn prepare(html: &str, background: Rgb) -> Option<Prepared> {
    let input = crate::html::tokens(html);
    let rich = sanitize(
        &input,
        Limits::standard(),
        Theme {
            background,
            high_contrast: false,
        },
    );
    if rich.is_empty() {
        return None;
    }
    Some(prepare_tokens(&input, rich.tokens(), rich.shortened()))
}

/// A cache entry: the HTML it was made from, which keeps the key's address
/// in use, and what it made.
type Cached = (Arc<str>, Option<Arc<Prepared>>);

thread_local! {
    /// Prepared bodies, by the address of the row's HTML, so a frame does
    /// not parse every drawn row again. GPUI draws on one thread.
    static PREPARED: RefCell<HashMap<(usize, [u8; 3]), Cached>> =
        RefCell::new(HashMap::new());
}

/// The prepared body of `html`, from the cache when it is there.
fn prepared(html: &Arc<str>, background: Rgb) -> Option<Arc<Prepared>> {
    let key = (
        Arc::as_ptr(html).cast::<u8>() as usize,
        [background.red, background.green, background.blue],
    );
    PREPARED.with_borrow_mut(|cache| {
        if let Some((_, done)) = cache.get(&key) {
            return done.clone();
        }
        // Rows that are gone hold the cache's copy alone.
        if cache.len() > 1024 {
            cache.retain(|_, (held, _)| Arc::strong_count(held) > 1);
        }
        let done = prepare(html, background).map(Arc::new);
        cache.insert(key, (Arc::clone(html), done.clone()));
        done
    })
}

/// The theme's background as the sanitizer reads it.
fn background(t: &Tokens) -> Rgb {
    let rgba: Rgba = t.bg.into();
    let channel = |c: f32| {
        // Rounded and clamped into 0..=255 first, so the cast keeps it.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the value is clamped to 0..=255 before the cast"
        )]
        let byte = (c * 255.0).round().clamp(0.0, 255.0) as u8;
        byte
    };
    Rgb {
        red: channel(rgba.r),
        green: channel(rgba.g),
        blue: channel(rgba.b),
    }
}

/// The colour a kept `Rgb` is drawn in.
fn hsla(colour: Rgb) -> Hsla {
    Rgba {
        r: f32::from(colour.red) / 255.0,
        g: f32::from(colour.green) / 255.0,
        b: f32::from(colour.blue) / 255.0,
        a: 1.0,
    }
    .into()
}

fn highlight(inline: Inline, t: &Tokens) -> HighlightStyle {
    let mut style = HighlightStyle::default();
    if inline.bold {
        style.font_weight = Some(FontWeight::BOLD);
    }
    if inline.italic {
        style.font_style = Some(FontStyle::Italic);
    }
    if inline.underline || inline.link {
        style.underline = Some(UnderlineStyle {
            thickness: px(1.),
            ..UnderlineStyle::default()
        });
    }
    if inline.strike {
        style.strikethrough = Some(StrikethroughStyle {
            thickness: px(1.),
            ..StrikethroughStyle::default()
        });
    }
    if inline.code {
        style.background_color = Some(t.accent_bg);
    }
    if let Some(colour) = inline.colour {
        style.color = Some(hsla(colour));
    }
    if inline.link || inline.mention {
        style.color = Some(t.accent);
    }
    if inline.mention {
        style.background_color = Some(t.accent_bg);
    }
    if inline.spoiler {
        // Hidden: the text in the colour of its own background.
        style.color = Some(t.muted);
        style.background_color = Some(t.muted);
    }
    style
}

impl Workspace {
    /// What a timeline row of panel `p` shows of its message: its rich text
    /// when it has some the sanitizer keeps, or else `text`.
    pub(super) fn render_body(&self, p: u64, row: &TimelineRow, text: String) -> AnyElement {
        let t = &self.tokens;
        let html = row.source.as_ref().and_then(|s| s.html.as_ref());
        let Some(rich) = html.and_then(|html| prepared(html, background(t))) else {
            return div().child(text).into_any_element();
        };
        let key = row.key;
        let mut column = div().flex().flex_col().min_w_0();
        for (at, block) in rich.blocks.iter().enumerate() {
            let left = px(16.0 * f32::from(u16::try_from(block.indent).unwrap_or(u16::MAX)));
            if block.kind == BlockKind::Rule {
                column = column.child(div().my_1().ml(left).h(px(1.)).bg(t.border));
                continue;
            }
            let styled = StyledText::new(SharedString::from(block.text.clone())).with_highlights(
                block
                    .styles
                    .iter()
                    .map(|(r, s)| (r.clone(), highlight(*s, t))),
            );
            let ranges: Vec<Range<usize>> = block.links.iter().map(|(r, _)| r.clone()).collect();
            let places: Vec<usize> = block.links.iter().map(|(_, place)| *place).collect();
            let interactive = InteractiveText::new(
                SharedString::from(format!("rich-{p}-{}-{at}", key.0)),
                styled,
            )
            .on_click(ranges, move |ix, window, cx| {
                if let Some(&link) = places.get(ix) {
                    window.dispatch_action(
                        Box::new(actions::OpenLink {
                            panel: Some(p),
                            row: Some(key.0),
                            link,
                        }),
                        cx,
                    );
                }
            });
            let mut line = div().ml(left).child(interactive);
            line = match block.kind {
                BlockKind::Heading => line.font_weight(FontWeight::BOLD),
                BlockKind::Quote => line.pl_2().border_l_2().border_color(t.border),
                BlockKind::Code => line.p_1().bg(t.accent_bg),
                BlockKind::Text | BlockKind::Rule => line,
            };
            column = column.child(line);
        }
        if rich.shortened {
            column = column.child(
                div()
                    .text_sm()
                    .text_color(t.muted)
                    .child("Message shortened"),
            );
        }
        column.into_any_element()
    }

    /// `timeline::OpenLink`: does with a link of a message of a timeline
    /// panel what the core's `link_action_for` answers for the panel's
    /// network policy (LA-1 to LA-11): a Matrix link opens in the app
    /// through the panel's account; a link to confirm or to copy waits
    /// behind the link opener's question; a refused link opens nothing.
    pub(super) fn open_link(
        &mut self,
        action: &actions::OpenLink,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (panel, account, href) = match self.find_link(action) {
            Ok(found) => found,
            Err(why) => {
                self.status = Some(why.into());
                cx.notify();
                return;
            }
        };
        let policy = self.panel_policy(account, cx);
        match link_action_for(&facts(&href), policy) {
            LinkAction::OpenInApp => self.send_link(panel, account, href, false, window, cx),
            LinkAction::Confirm { bypasses_proxy } => self.ask_link(
                panel,
                LinkAsk::Open {
                    href,
                    bypasses_proxy,
                },
                cx,
            ),
            LinkAction::CopyOnly => self.ask_link(panel, LinkAsk::Copy { href }, cx),
            LinkAction::Refuse => {
                self.status = Some("Refused: this link is never opened".into());
                cx.notify();
            }
        }
    }

    /// The timeline panel, account and target of the link `action` names.
    fn find_link(&self, action: &actions::OpenLink) -> Result<(u64, usize, String), &'static str> {
        let panel = match action.panel {
            Some(raw) => self
                .layout
                .panels()
                .into_iter()
                .find(|p| p.raw() == raw)
                .ok_or("Refused: no such panel")?,
            None => self.layout.focused_panel(),
        };
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return Err("Refused: the focused panel is no timeline");
        };
        let row = match action.row {
            Some(row) => Some(RowKey(row)),
            None => self
                .timeline_ui
                .get(&panel.raw())
                .and_then(|ui| ui.selected),
        }
        .ok_or("Refused: no message selected")?;
        let model = self
            .accounts
            .get(account)
            .ok_or("Refused: no such account")?;
        let html = model
            .timelines
            .get(&room)
            .and_then(|rows| rows.iter().find(|r| r.key == row))
            .ok_or("Refused: no such message")?
            .source
            .as_ref()
            .and_then(|s| s.html.clone())
            .ok_or("Refused: the message has no links")?;
        let rich =
            prepared(&html, background(&self.tokens)).ok_or("Refused: the message has no links")?;
        let href = rich
            .links
            .get(action.link)
            .ok_or("Refused: the message has no such link")?;
        Ok((panel.raw(), account, href.clone()))
    }

    /// Asks `account`'s actor what the Matrix link `href` names, from
    /// timeline panel `panel`, and carries out the core's answer: opens the
    /// room and goes to the event the link names, or asks the user before a
    /// join or a chat. With `confirmed`, the user agreed to the join or the
    /// chat this link asked about (LA-9).
    pub(super) fn send_link(
        &mut self,
        panel: u64,
        account: usize,
        href: String,
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (done, answer) = link_reply();
        let command = LinkCommand::Open {
            href: href.clone(),
            confirmed,
            done,
        };
        if model.handle.command(Command::Links(command)).is_err() {
            self.status = Some("Refused: the account has stopped".into());
            cx.notify();
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.update_in(cx, |this, window, cx| {
                match outcome {
                    Ok(Ok(LinkTarget::Room { room, event })) => {
                        this.status = None;
                        this.open_room(account, room, OpenKind::Target, window, cx);
                        this.go_to_linked(account, room, event, window, cx);
                    }
                    Ok(Ok(LinkTarget::AskJoin)) => this.ask_link(panel, LinkAsk::Join { href }, cx),
                    Ok(Ok(LinkTarget::AskChat)) => this.ask_link(panel, LinkAsk::Chat { href }, cx),
                    Ok(Err(e)) => this.status = Some(format!("Refused: {e}").into()),
                    Err(_gone) => this.status = Some("Refused: the account has stopped".into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// After a link opened (`account`, `room`) in the focused panel: selects
    /// the event it names where the room's timeline has loaded it, and
    /// opens it in an event panel beside the timeline where it has not
    /// (D68), as `timeline::GoToPinned` does.
    fn go_to_linked(
        &mut self,
        account: usize,
        room: RoomKey,
        event: Option<LinkedEvent>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let at = self.layout.focused_panel();
        match event {
            None => {}
            Some(LinkedEvent::Row(row)) => {
                if !self.select_key(at, row, cx) {
                    self.status = Some("Refused: the timeline lists no such row".into());
                }
            }
            Some(LinkedEvent::NotLoaded(key)) => {
                self.open_focused(at, account, room, FocusTarget::Link(key), window, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use kyubi_core::rich_text::Rgb;

    use super::{BlockKind, prepare};

    const WHITE: Rgb = Rgb {
        red: 255,
        green: 255,
        blue: 255,
    };

    fn texts(html: &str) -> Vec<(String, usize)> {
        prepare(html, WHITE)
            .map_or_default(|p| p.blocks.into_iter().map(|b| (b.text, b.indent)).collect())
    }

    #[test]
    fn paragraphs_and_lists_become_blocks() {
        assert_eq!(
            texts("<p>one</p><ol start=\"3\"><li>a</li><li>b</li></ol><ul><li>c</li></ul>"),
            vec![
                ("one".to_owned(), 0),
                ("3. a".to_owned(), 1),
                ("4. b".to_owned(), 1),
                ("\u{2022} c".to_owned(), 1),
            ]
        );
    }

    #[test]
    fn inline_text_stays_in_its_block() {
        assert_eq!(
            texts("a <b>bold</b> and <i>it</i><br>next"),
            vec![("a bold and it\nnext".to_owned(), 0)]
        );
    }

    #[test]
    fn a_matrix_link_is_found_with_its_range() {
        let rich = prepare(
            "see <a href=\"https://matrix.to/#/%23room:example.org\">the room</a>!",
            WHITE,
        )
        .expect("kept");
        assert_eq!(
            rich.links,
            vec!["https://matrix.to/#/%23room:example.org".to_owned()]
        );
        let block = rich.blocks.first().expect("one block");
        assert_eq!(block.links, vec![(4..12, 0)]);
        assert_eq!(block.text.get(4..12), Some("the room"));
    }

    #[test]
    fn an_ordinary_link_is_found_after_a_matrix_link() {
        let rich = prepare(
            "<a href=\"https://matrix.to/#/@alice:example.org\">Alice</a> and <a href=\"https://example.org\">x</a>",
            WHITE,
        )
        .expect("kept");
        assert_eq!(
            rich.links,
            vec![
                "https://matrix.to/#/@alice:example.org".to_owned(),
                "https://example.org".to_owned()
            ]
        );
        let block = rich.blocks.first().expect("one block");
        assert_eq!(block.links, vec![(0..5, 0), (10..11, 1)]);
    }

    #[test]
    fn a_rule_and_a_code_block_keep_their_kinds() {
        let rich = prepare("<pre><code>let x;</code></pre><hr>after", WHITE).expect("kept");
        let kinds: Vec<_> = rich.blocks.iter().map(|b| b.kind).collect();
        assert!(kinds == vec![BlockKind::Code, BlockKind::Rule, BlockKind::Text]);
    }

    #[test]
    fn nothing_kept_falls_back_to_the_body() {
        assert!(prepare("<mx-reply>quoted</mx-reply>", WHITE).is_none());
    }
}
