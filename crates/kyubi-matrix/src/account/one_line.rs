// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A formatted message on one line, for the line over a reply
//! ([D696](../../../../docs/architecture.md#decision-records);
//! [verification.md §184](../../../../docs/verification.md#184-a-message-on-one-line)).
//!
//! The core's sanitizer says what of a message's HTML may be shown, and its
//! `rich_line` what of that a line has, in which style, and what a spoiler
//! covers (OL-1 to OL-8). Here the HTML is parsed for both, so that the two
//! always read the same message, and the answer becomes [`Run`]s: words with
//! one space where the message has any white space, the short code of each
//! custom emoji beside the key of its picture, and words for what a line
//! can't show. The window draws them as they are and holds no HTML for it.
//!
//! What a message says is content: no `Debug` output holds it.

use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasher as _, RandomState};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use kyubi_core::ids::{MatrixUri, UriKind};
use kyubi_core::rich_line::{LinePart, LineShows, LineStyle, rich_line};
use kyubi_core::rich_text::{HtmlToken, Kind, Limits, Rgb, RichToken, Theme, sanitize};

use super::previews::PreviewKey;
use super::rows::RowEmoji;
use crate::markdown::emoji_text;

/// The most characters of an image's description, or of a custom emoji's
/// name, on a line.
const DESCRIPTION: usize = 64;

/// The most nodes a message may have that is put on a line. The sanitizer
/// keeps 4,096 spans, so no message that is drawn whole comes near it.
const MOST_NODES: usize = 32_768;

/// The longest a message may take to parse, where its HTML has more than
/// [`SHORT`] bytes.
const PARSES: Duration = Duration::from_secs(1);

/// HTML of so few bytes is parsed to its end: [`MOST_NODES`] bounds what that
/// costs, and a computer that stood still for a second loses no line by it.
const SHORT: usize = 4096;

/// The most lines [`Lines`] keeps.
const KEPT: usize = 512;

/// What a table is on a line.
const TABLE: &str = "[table]";

/// What follows where the line leaves the rest out.
const MORE: &str = "\u{2026}";

/// The colours the sanitizer judges a sender's by, all of which a line
/// drops.
const NO_COLOURS: Theme = Theme {
    background: Rgb {
        red: 0,
        green: 0,
        blue: 0,
    },
    high_contrast: true,
};

/// How a [`Run`] is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a style of its own, and any of them go together"
)]
pub struct RunStyle {
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Struck through.
    pub strike: bool,
    /// Code, in its face.
    pub code: bool,
    /// The name of a person, a room or a message that a link names.
    pub mention: bool,
    /// Covered: nothing on the line opens it.
    pub spoiler: bool,
}

impl From<LineStyle> for RunStyle {
    fn from(style: LineStyle) -> Self {
        Self {
            bold: style.bold,
            italic: style.italic,
            strike: style.strike,
            code: style.code,
            mention: style.mention.is_some(),
            spoiler: style.spoiler,
        }
    }
}

/// A stretch of a line in one style.
#[derive(Clone, PartialEq, Eq)]
pub struct Run {
    /// What it says; for a custom emoji its `:name:`.
    pub text: Arc<str>,
    /// How it is drawn.
    pub style: RunStyle,
    /// The picture of a custom emoji, which may stand in its name's place.
    pub picture: Option<RowEmoji>,
}

impl std::fmt::Debug for Run {
    /// Without the text, which is message content.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Run")
            .field("style", &self.style)
            .field("picture", &self.picture)
            .finish_non_exhaustive()
    }
}

/// What a message's HTML comes to on one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum OneLine {
    /// These, at least one.
    Runs(Arc<[Run]>),
    /// Its plain body: the HTML has nothing to draw.
    Body,
    /// Words that say there is a message: its content is all left out, or
    /// it is too large to be read for a line.
    LeftOut,
}

/// A line as it is written.
#[derive(Default)]
struct Writer {
    runs: Vec<(String, RunStyle, Option<RowEmoji>)>,
    /// White space came since the last word, in these styles.
    space: Option<RunStyle>,
}

impl Writer {
    fn push(&mut self, text: &str, style: RunStyle, picture: Option<RowEmoji>) {
        if let Some(space) = self.space.take()
            && !self.runs.is_empty()
        {
            self.join(" ", space);
        }
        if picture.is_some() {
            self.runs.push((text.to_owned(), style, picture));
        } else {
            self.join(text, style);
        }
    }

    /// Adds `text` to the last run, if that has the same style.
    fn join(&mut self, text: &str, style: RunStyle) {
        match self.runs.last_mut() {
            Some((last, of, None)) if *of == style => last.push_str(text),
            _ => self.runs.push((text.to_owned(), style, None)),
        }
    }

    /// Adds `text` with one space for each run of white space in it.
    fn words(&mut self, text: &str, style: RunStyle) {
        let mut rest = text;
        while let Some(first) = rest.chars().next() {
            let blank = first.is_whitespace();
            let end = rest
                .find(|c: char| c.is_whitespace() != blank)
                .unwrap_or(rest.len());
            let (stretch, after) = rest.split_at(end);
            if blank {
                self.gap(style);
            } else {
                self.push(stretch, style, None);
            }
            rest = after;
        }
    }

    /// White space, of which the first says how it is drawn. One in the
    /// clear beside a covered one is in the clear.
    fn gap(&mut self, style: RunStyle) {
        match &mut self.space {
            Some(space) => space.spoiler &= style.spoiler,
            None => self.space = Some(style),
        }
    }
}

/// `text` as far as a line has room for a description.
fn described(text: &str) -> String {
    let mut chars = text.chars();
    let mut start: String = chars.by_ref().take(DESCRIPTION).collect();
    if chars.next().is_some() {
        start.push_str(MORE);
    }
    start
}

/// Whether `href`, of a link in the Matrix scheme, names a person.
fn names_a_person(href: &str) -> bool {
    MatrixUri::parse_link(href).is_some_and(|uri| matches!(uri.kind(), UriKind::User))
}

/// The lines an account made last, so that a message costs its parse once and
/// not again for every reply to it whenever a room's rows are made anew. They
/// are kept by a hash of the HTML under keys of this process, 128 bits in
/// all, instead of the HTML itself.
#[derive(Default)]
pub(super) struct Lines {
    keys: [RandomState; 2],
    made: Mutex<Made>,
}

#[derive(Default)]
struct Made {
    lines: HashMap<[u64; 2], OneLine>,
    /// The lines' keys, the oldest first.
    order: VecDeque<[u64; 2]>,
}

impl Lines {
    fn made(&self) -> MutexGuard<'_, Made> {
        self.made.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// As [`one_line`], for the one `picture` of the account. Nothing is
    /// locked while HTML is parsed.
    pub(super) fn line(&self, html: &str, picture: impl Fn(&str) -> Option<PreviewKey>) -> OneLine {
        let key = self.keys.each_ref().map(|keys| keys.hash_one(html));
        if let Some(line) = self.made().lines.get(&key) {
            return line.clone();
        }
        let line = one_line(html, picture);
        let mut made = self.made();
        if made.lines.insert(key, line.clone()).is_none() {
            made.order.push_back(key);
        }
        if made.order.len() > KEPT
            && let Some(oldest) = made.order.pop_front()
        {
            made.lines.remove(&oldest);
        }
        line
    }
}

/// `html`, a message's formatted body, parsed; nothing where that costs more
/// than any message that is drawn whole.
pub(super) fn tokens_of(html: &str) -> Option<Vec<HtmlToken>> {
    let now = Instant::now();
    let until = if html.len() > SHORT {
        now + PARSES
    } else {
        now + Duration::from_hours(1)
    };
    crate::html::tokens_within(html, MOST_NODES, until)
}

/// `html`, a message's formatted body, on one line. `picture` gives the key
/// that a custom emoji's picture at an address is asked for by, or none where
/// the message itself shows no pictures.
pub(super) fn one_line(html: &str, picture: impl Fn(&str) -> Option<PreviewKey>) -> OneLine {
    let Some(input) = tokens_of(html) else {
        return OneLine::LeftOut;
    };
    let rich = sanitize(&input, Limits::standard(), NO_COLOURS);
    let line = rich_line(&input, &rich);
    match line.shows() {
        LineShows::Body => return OneLine::Body,
        LineShows::LeftOut => return OneLine::LeftOut,
        LineShows::Parts => {}
    }
    let mut out = Writer::default();
    // The mention whose name has begun.
    let mut named = None;
    for part in line.parts() {
        match part {
            LinePart::Text { source, len, style } => {
                let Some(HtmlToken::Text(text)) = input.get(*source) else {
                    continue;
                };
                let text = text.get(..*len).unwrap_or_default();
                // Clients write a mention as the display name, with or
                // without the sign, as in the message (D266).
                if style.mention.is_some() && style.mention != named && !text.trim().is_empty() {
                    named = style.mention;
                    let link = named.and_then(|at| rich.tokens().get(at));
                    if let Some(RichToken::Open {
                        kind: Kind::MatrixLink { href },
                        ..
                    }) = link
                        && names_a_person(href)
                        && !text.trim_start().starts_with('@')
                        && text != href
                    {
                        if text.starts_with(char::is_whitespace) {
                            out.gap((*style).into());
                        }
                        out.push("@", (*style).into(), None);
                        out.words(text.trim_start(), (*style).into());
                        continue;
                    }
                }
                out.words(text, (*style).into());
            }
            LinePart::Image { at, style } => {
                let Some(RichToken::Image { source, src, alt }) = rich.tokens().get(*at) else {
                    continue;
                };
                let emoji = match input.get(*source) {
                    Some(HtmlToken::Open { attrs, .. }) => emoji_text(attrs),
                    _ => None,
                };
                let style = RunStyle::from(*style);
                match (emoji, alt) {
                    (Some(name), _) => {
                        // Nothing covered is asked for.
                        let preview = (!style.spoiler).then(|| picture(src)).flatten();
                        let picture = preview.map(|preview| RowEmoji {
                            uri: Arc::from(src.as_str()),
                            preview,
                        });
                        out.push(&described(&name), style, picture);
                    }
                    (None, Some(alt)) => {
                        out.words(&format!("[image: {}]", described(alt)), style);
                    }
                    (None, None) => out.words("[image]", style),
                }
            }
            LinePart::Table { style } => out.push(TABLE, (*style).into(), None),
            LinePart::Space { spoiler } => out.gap(RunStyle {
                spoiler: *spoiler,
                ..RunStyle::default()
            }),
        }
    }
    if line.cut() {
        out.push(MORE, RunStyle::default(), None);
    }
    let runs = out.runs.into_iter();
    let runs: Arc<[Run]> = runs
        .map(|(text, style, picture)| Run {
            text: text.into(),
            style,
            picture,
        })
        .collect();
    if runs.is_empty() {
        OneLine::LeftOut
    } else {
        OneLine::Runs(runs)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fmt::Write as _;

    use super::{KEPT, Lines, OneLine, one_line};
    use crate::account::previews::PreviewKey;

    /// The line, with each run's styles before it, and its `:name:` in
    /// angles where a picture may stand for it.
    fn line(html: &str) -> String {
        let runs = match one_line(html, |_| Some(PreviewKey(7))) {
            OneLine::Runs(runs) => runs,
            other => return format!("{other:?}"),
        };
        let mut out = String::new();
        for run in runs.iter() {
            let s = run.style;
            let marks = [
                (s.bold, 'b'),
                (s.italic, 'i'),
                (s.strike, 's'),
                (s.code, 'c'),
                (s.mention, 'm'),
                (s.spoiler, 'X'),
            ];
            let marks: String = marks.iter().filter(|(on, _)| *on).map(|(_, c)| c).collect();
            let text = if run.picture.is_some() {
                format!("<{}>", run.text)
            } else {
                run.text.to_string()
            };
            if marks.is_empty() {
                out.push_str(&text);
            } else {
                let _infallible = write!(out, "{{{marks}:{text}}}");
            }
        }
        out
    }

    #[test]
    fn formatting_that_fits_a_line_is_kept() {
        assert_eq!(
            line("a <b>bold <i>both</i></b> <del>gone</del> <code>x  y</code>"),
            "a {b:bold }{bi:both} {s:gone} {c:x y}"
        );
    }

    #[test]
    fn a_custom_emoji_is_its_picture_with_its_name() {
        let emoji = r#"<img data-mx-emoticon src="mxc://example.org/a" alt=":wave:">"#;
        assert_eq!(line(&format!("hi {emoji}{emoji}!")), "hi <:wave:><:wave:>!");
        // One that a spoiler covers is not to be asked for.
        let covered = format!("<span data-mx-spoiler>{emoji}</span> hi");
        assert_eq!(line(&covered), "{X::wave:} hi");
    }

    #[test]
    fn a_picture_that_is_no_emoji_is_its_description() {
        let image = r#"<img src="mxc://example.org/a" alt="A  cat">"#;
        assert_eq!(line(image), "[image: A cat]");
        assert_eq!(line(r#"<img src="mxc://example.org/a">"#), "[image]");
        let long = format!(
            r#"<img src="mxc://example.org/a" alt="{}">"#,
            "x".repeat(900)
        );
        assert_eq!(line(&long), format!("[image: {}\u{2026}]", "x".repeat(64)));
    }

    #[test]
    fn blocks_become_words_with_one_space() {
        assert_eq!(
            line("<h1>Plan</h1>\n\n<ul>\n<li>one</li>\n<li>two</li>\n</ul>\n<p>a<br>b</p>"),
            "Plan one two a b"
        );
        assert_eq!(
            line("<table><tr><td>1</td></tr></table>then"),
            "[table] then"
        );
        assert_eq!(line("<pre><code>let a;\nlet b;</code></pre>"), "{c:let a;}");
    }

    #[test]
    fn what_is_quoted_or_folded_away_is_left_out() {
        assert_eq!(line("<blockquote>theirs</blockquote>mine"), "mine");
        assert_eq!(line("<mx-reply>theirs</mx-reply>mine"), "mine");
        assert_eq!(
            line("<details><summary>More</summary>the butler</details>"),
            "More"
        );
        assert_eq!(line("<details>the butler</details>"), "LeftOut");
        assert_eq!(line("<blockquote>theirs</blockquote>"), "LeftOut");
        assert_eq!(line("<p> </p>"), "Body");
    }

    #[test]
    fn a_spoiler_covers_its_own_words() {
        assert_eq!(
            line("it was <span data-mx-spoiler>the <b>old</b> butler</span> again"),
            "it was {X:the }{bX:old}{X: butler} again"
        );
        assert_eq!(
            line("<div data-mx-spoiler>no</div><p><span data-mx-spoiler>a </span> b</p>"),
            line("<p>no</p><p><span data-mx-spoiler>a </span> b</p>")
        );
    }

    #[test]
    fn a_mention_is_a_name_with_its_sign() {
        let to = |id: &str, name: &str| format!(r#"<a href="https://matrix.to/#/{id}">{name}</a>"#);
        assert_eq!(line(&to("@ada:example.org", "Ada")), "{m:@Ada}");
        assert_eq!(line(&to("@ada:example.org", "@Ada")), "{m:@Ada}");
        assert_eq!(line(&to("%23tea:example.org", "#tea")), "{m:#tea}");
        let both = format!(
            "{}{}",
            to("@ada:example.org", "Ada"),
            to("@bo:example.org", "Bo")
        );
        assert_eq!(line(&both), "{m:@Ada@Bo}");
        // Any other link is a text like the rest.
        assert_eq!(line(r#"<a href="https://example.org">here</a>"#), "here");
    }

    #[test]
    fn a_long_message_is_cut_and_says_so() {
        let said = line(&"word ".repeat(1000));
        assert!(said.len() < 600 && said.ends_with('\u{2026}'));
        // A tree larger than any message that is drawn whole.
        assert_eq!(line(&"<b>x</b>".repeat(20_000)), "LeftOut");
    }

    /// An element left open is made anew in every paragraph after it, with
    /// all its attributes.
    #[test]
    fn copies_of_one_attribute_are_not_written_out() {
        let long = "a".repeat(32 * 1024);
        let html = format!(r#"<p><b title="{long}">x{}"#, "<p>x".repeat(7000));
        assert_eq!(line(&html), "LeftOut");
        assert_eq!(line(&format!(r#"<p><b title="{long}">x"#)), "{b:x}");
    }

    #[test]
    fn a_line_is_made_once() {
        let made = Cell::new(0);
        let lines = Lines::default();
        let line = |n: usize| {
            let html = format!(r#"<img data-mx-emoticon src="mxc://example.org/{n}" alt="a">"#);
            lines.line(&html, |_| {
                made.set(made.get() + 1);
                Some(PreviewKey(1))
            })
        };
        assert_eq!(line(0), line(0));
        assert_eq!(made.get(), 1);
        for n in 0..=KEPT {
            let _line = line(n);
        }
        assert_eq!(made.get(), KEPT + 1);
        assert_eq!(lines.made().lines.len(), KEPT, "the oldest went");
        let _line = line(0);
        assert_eq!(made.get(), KEPT + 2);
    }

    #[test]
    fn no_debug_output_holds_the_words() {
        let line = one_line("the <b>butler</b>", |_| None);
        assert!(!format!("{line:?}").contains("butler"));
    }
}
