// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The rich-text sanitizer's corpus test
//! ([verification.md, Property tests in the shell](../../../../docs/verification.md#property-tests-in-the-shell),
//! the row "Rich-text sanitizer"): real-shaped and hostile `formatted_body`
//! HTML through the actual parser ([`super::tokens`]) and the verified
//! sanitizer, as the timeline runs them.
//!
//! Every input is synthetic. The real shapes are what Matrix clients send:
//! the spec's suggested tags, a reply fallback, Matrix links and mentions,
//! spoilers and colours. The hostile ones are what a sanitizer of HTML is
//! usually attacked with: script and style, event handlers, `javascript:`,
//! `data:` and `file:` targets spelt several ways, remote images, foreign
//! (SVG and `MathML`) content, markup in entities and comments, and messages
//! past the nesting, span and text limits. The fuzzer's seeds
//! (`fuzz/seeds/formatted_body/`) run through the same checks.
//!
//! Each input is checked twice over. Against the properties the sanitizer
//! is proved to have (HS-1 to HS-8), restated here over the real parser's
//! output: every kept link has one of HS-2's schemes or is a Matrix link,
//! every image is an `mxc://` one, nothing is nested deeper than 32, the
//! spans and the text stay within their limits, each text run ends on a
//! character boundary, and the kept text is the text outside `mx-reply`,
//! `script` and `style`, all of it unless the result is marked as
//! shortened (HS-6). And against what the design says of that input: which
//! links and images survive, what text is kept, and whether it is
//! shortened. The second set is what the proofs cannot see, since they
//! hold of whatever tree the parser builds (verification.md §16, Not
//! proved).

use kyubi_core::rich_text::{HtmlToken, Kind, Limits, Rgb, RichToken, Theme, sanitize};

use super::tokens;

/// One input of the corpus and what the design says of it.
pub(crate) struct Case {
    /// What the input is, for a failure's message.
    pub(crate) name: &'static str,
    /// The `formatted_body`.
    pub(crate) html: String,
    /// The targets of the links kept, Matrix links included, in order.
    links: &'static [&'static str],
    /// The sources of the images kept, in order.
    images: &'static [&'static str],
    /// The text kept, where the input says it plainly.
    kept: Option<String>,
    /// Whether the result is marked as shortened.
    shortened: bool,
}

fn case(
    name: &'static str,
    html: &str,
    links: &'static [&'static str],
    kept: Option<&str>,
) -> Case {
    Case {
        name,
        html: html.to_owned(),
        links,
        images: &[],
        kept: kept.map(str::to_owned),
        shortened: false,
    }
}

/// The corpus, in the order its checks run.
pub(crate) fn cases() -> Vec<Case> {
    let mut cases = vec![
        // What clients send.
        case(
            "reply fallback",
            "<mx-reply><blockquote><a href=\"https://matrix.to/#/!room:example.org/$event:example.org\">\
             In reply to</a> <a href=\"https://matrix.to/#/@alice:example.org\">@alice:example.org</a>\
             <br>quoted text</blockquote></mx-reply>the answer",
            &[],
            Some("the answer"),
        ),
        case(
            "matrix links",
            "<a href=\"https://matrix.to/#/@alice:example.org\">Alice</a> and \
             <a href=\"matrix:r/room:example.org\">a room</a>",
            &[
                "https://matrix.to/#/@alice:example.org",
                "matrix:r/room:example.org",
            ],
            Some("Alice and a room"),
        ),
        case(
            "the five link schemes",
            "<a href=\"https://example.org/a\">a</a><a href=\"http://example.org/b\">b</a>\
             <a href=\"ftp://example.org/c\">c</a><a href=\"mailto:someone@example.org\">d</a>\
             <a href=\"magnet:?xt=urn:btih:0\">e</a>",
            &[
                "https://example.org/a",
                "http://example.org/b",
                "ftp://example.org/c",
                "mailto:someone@example.org",
                "magnet:?xt=urn:btih:0",
            ],
            Some("abcde"),
        ),
        case(
            "a scheme in upper case",
            "<A HREF=\"HTTPS://EXAMPLE.ORG/\">x</A>",
            &["HTTPS://EXAMPLE.ORG/"],
            Some("x"),
        ),
        case(
            "lists and a table",
            "<ol start=\"3\"><li>three</li><li>four</li></ol>\
             <table><tr><td>1</td><td>2</td></tr></table>",
            &[],
            Some("threefour12"),
        ),
        case(
            "unbalanced markup",
            "<b><i>x</b>y</i></p></div></span>",
            &[],
            Some("xy"),
        ),
        // Hostile targets: none of them is a link, and the text stays.
        case(
            "a javascript: link",
            "<a href=\"javascript:alert(1)\">click</a>",
            &[],
            Some("click"),
        ),
        case(
            "a javascript: link in mixed case",
            "<a href=\"JaVaScRiPt:alert(1)\">x</a>",
            &[],
            Some("x"),
        ),
        case(
            "a javascript: link split by a tab entity",
            "<a href=\"jav&#x09;ascript:alert(1)\">x</a>",
            &[],
            Some("x"),
        ),
        case(
            "a link behind a leading space",
            "<a href=\" https://example.org/\">x</a>",
            &[],
            Some("x"),
        ),
        case(
            "data:, vbscript: and file: links",
            "<a href=\"data:text/html;base64,PHNjcmlwdD4=\">d</a>\
             <a href=\"vbscript:msgbox(1)\">v</a><a href=\"file:///etc/passwd\">f</a>",
            &[],
            Some("dvf"),
        ),
        case(
            "a protocol-relative link",
            "<a href=\"//evil.example/\">x</a>",
            &[],
            Some("x"),
        ),
        case(
            "an unknown matrix: link",
            "<a href=\"matrix:x/nothing\">x</a>",
            &[],
            Some("x"),
        ),
        case(
            "event handlers and styles",
            "<a href=\"https://example.org/\" onclick=\"evil()\" style=\"color:red\">x</a>\
             <b onmouseover=\"evil()\">y</b>",
            &["https://example.org/"],
            Some("xy"),
        ),
        // Hostile elements.
        case(
            "script and style",
            "<script>alert(1)</script><style>p{color:red}</style>text",
            &[],
            Some("text"),
        ),
        case(
            "frames, objects and embeds",
            "<iframe src=\"https://example.org/\"></iframe>\
             <object data=\"https://example.org/x\"></object>\
             <embed src=\"https://example.org/y\">text",
            &[],
            Some("text"),
        ),
        case(
            "a form",
            "<form action=\"https://example.org/\"><input value=\"v\"><button>press</button></form>",
            &[],
            Some("press"),
        ),
        case(
            "markup in entities",
            "&lt;script&gt;alert(1)&lt;/script&gt;",
            &[],
            Some("<script>alert(1)</script>"),
        ),
        case(
            "markup in a comment",
            "a<!-- <script>alert(1)</script> -->b",
            &[],
            Some("ab"),
        ),
        case(
            "script and style inside SVG and MathML",
            "<svg><style>.a{fill:red}</style><script>alert(1)</script></svg>\
             <math><mtext>x</mtext><style>.b{}</style></math>hi",
            &[],
            Some("xhi"),
        ),
        case(
            "a javascript: link in SVG",
            "<svg><a xlink:href=\"javascript:alert(1)\"><text>t</text></a></svg>",
            &[],
            None,
        ),
        case(
            "a javascript: link in MathML",
            "<math><mi xlink:href=\"javascript:alert(1)\">m</mi></math>",
            &[],
            None,
        ),
        // Images: only an `mxc://` one is kept.
        case(
            "a remote image",
            "<img src=\"https://example.org/pixel.png\" alt=\"pixel\">",
            &[],
            Some(""),
        ),
        case(
            "an image with an error handler",
            "<img src=\"x\" onerror=\"alert(1)\">",
            &[],
            Some(""),
        ),
        // Past the limits.
        case(
            "forty levels of quotes",
            &format!(
                "{}deep{}",
                "<blockquote>".repeat(40),
                "</blockquote>".repeat(40)
            ),
            &[],
            Some("deep"),
        ),
        Case {
            shortened: true,
            ..case(
                "more text than an event holds",
                &"a".repeat(70_000),
                &[],
                Some("a".repeat(65_536).as_str()),
            )
        },
        Case {
            shortened: true,
            ..case(
                "more two-byte text than an event holds",
                &"\u{e9}".repeat(40_000),
                &[],
                Some("\u{e9}".repeat(32_768).as_str()),
            )
        },
        Case {
            shortened: true,
            ..case(
                "more spans than an event holds",
                &"<b>x</b>".repeat(5_000),
                &[],
                None,
            )
        },
    ];
    cases.push(Case {
        images: &["mxc://example.org/abcdef"],
        ..case(
            "an mxc image",
            "<img src=\"mxc://example.org/abcdef\" alt=\"a cat\">",
            &[],
            Some(""),
        )
    });
    // The fuzzer's seeds, against the proved properties alone.
    for (name, html) in [
        (
            "seed broken",
            include_str!("../../../../fuzz/seeds/formatted_body/broken"),
        ),
        (
            "seed code",
            include_str!("../../../../fuzz/seeds/formatted_body/code"),
        ),
        (
            "seed colour",
            include_str!("../../../../fuzz/seeds/formatted_body/colour"),
        ),
        (
            "seed heading",
            include_str!("../../../../fuzz/seeds/formatted_body/heading"),
        ),
        (
            "seed image",
            include_str!("../../../../fuzz/seeds/formatted_body/image"),
        ),
        (
            "seed inline",
            include_str!("../../../../fuzz/seeds/formatted_body/inline"),
        ),
        (
            "seed link",
            include_str!("../../../../fuzz/seeds/formatted_body/link"),
        ),
        (
            "seed lists",
            include_str!("../../../../fuzz/seeds/formatted_body/lists"),
        ),
        (
            "seed reply",
            include_str!("../../../../fuzz/seeds/formatted_body/reply"),
        ),
        (
            "seed script",
            include_str!("../../../../fuzz/seeds/formatted_body/script"),
        ),
        (
            "seed spoiler-math",
            include_str!("../../../../fuzz/seeds/formatted_body/spoiler-math"),
        ),
        (
            "seed table",
            include_str!("../../../../fuzz/seeds/formatted_body/table"),
        ),
    ] {
        cases.push(Case {
            name,
            html: html.to_owned(),
            links: &[],
            images: &[],
            kept: None,
            shortened: false,
        });
    }
    cases
}

/// Whether `name` is the name of a seed, whose links and images are not
/// listed.
fn is_seed(name: &str) -> bool {
    name.starts_with("seed ")
}

const WHITE: Rgb = Rgb {
    red: 255,
    green: 255,
    blue: 255,
};

/// What the sanitizer kept of one input, read from its tokens.
struct Seen {
    kept: String,
    links: Vec<String>,
    images: Vec<String>,
    shortened: bool,
}

/// Whether `kind` is an inline, which counts as a span (HS-5).
fn is_inline(kind: &Kind) -> bool {
    !matches!(
        kind,
        Kind::Paragraph
            | Kind::Heading(_)
            | Kind::Quote
            | Kind::BulletList
            | Kind::OrderedList { .. }
            | Kind::Item
            | Kind::CodeBlock
            | Kind::Table
            | Kind::Row
            | Kind::Cell { .. }
            | Kind::Caption
            | Kind::Details
            | Kind::Summary
    )
}

/// The input's text outside the elements dropped with their content.
fn visible_text(input: &[HtmlToken]) -> String {
    let mut out = String::new();
    let mut skipped = 0_usize;
    for token in input {
        match token {
            HtmlToken::Open { tag, .. } => {
                if skipped > 0 || matches!(tag.as_str(), "mx-reply" | "script" | "style") {
                    skipped += 1;
                }
            }
            HtmlToken::Close => skipped = skipped.saturating_sub(1),
            HtmlToken::Text(text) if skipped == 0 => out.push_str(text),
            HtmlToken::Text(_) => {}
        }
    }
    out
}

/// Runs `html` through the parser and the sanitizer under `theme`, checks
/// the proved properties on the result, and says what it kept.
fn run(name: &str, html: &str, theme: Theme) -> Seen {
    let input = tokens(html);
    let mut open = 0_usize;
    for token in &input {
        match token {
            HtmlToken::Open { .. } => open += 1,
            HtmlToken::Close => {
                assert!(
                    open > 0,
                    "{name}: the parser wrote a Close without its Open"
                );
                open -= 1;
            }
            HtmlToken::Text(_) => {}
        }
    }
    assert_eq!(open, 0, "{name}: the parser left an Open without its Close");

    let limits = Limits::standard();
    let rich = sanitize(&input, limits, theme);
    let mut seen = Seen {
        kept: String::new(),
        links: Vec::new(),
        images: Vec::new(),
        shortened: rich.shortened(),
    };
    let mut depth = 0_usize;
    let mut spans = 0_usize;
    let mut text = 0_usize;
    for token in rich.tokens() {
        match token {
            RichToken::Open { kind, .. } => {
                depth += 1;
                assert!(depth <= limits.max_depth, "{name}: nested deeper than 32");
                if is_inline(kind) {
                    spans += 1;
                }
                match kind {
                    Kind::Link { href } => {
                        let scheme = href.split(':').next().unwrap_or_default();
                        assert!(
                            ["https", "http", "ftp", "mailto", "magnet"]
                                .iter()
                                .any(|s| s.eq_ignore_ascii_case(scheme)),
                            "{name}: a link with another scheme was kept"
                        );
                        seen.links.push(href.clone());
                    }
                    Kind::MatrixLink { href } => {
                        assert!(
                            href.starts_with("matrix:") || href.starts_with("https://matrix.to/#/"),
                            "{name}: a Matrix link that is neither form"
                        );
                        seen.links.push(href.clone());
                    }
                    Kind::AppLink { href } => {
                        assert!(
                            href.to_ascii_lowercase().starts_with("kyubi://"),
                            "{name}: an app link of another scheme"
                        );
                        seen.links.push(href.clone());
                    }
                    Kind::Colour { .. } => {
                        assert!(
                            !theme.high_contrast,
                            "{name}: a colour was kept under high contrast"
                        );
                    }
                    _ => {}
                }
            }
            RichToken::Close => depth = depth.saturating_sub(1),
            RichToken::Text { source, len } => {
                spans += 1;
                text += len;
                let Some(HtmlToken::Text(source)) = input.get(*source) else {
                    panic!("{name}: a text run names no input text");
                };
                assert!(
                    source.is_char_boundary(*len),
                    "{name}: a text run ends inside a character"
                );
                seen.kept.push_str(source.get(..*len).unwrap_or_default());
            }
            RichToken::Break { .. } => spans += 1,
            RichToken::Rule { .. } => {}
            RichToken::Image { src, .. } => {
                spans += 1;
                assert!(src.starts_with("mxc://"), "{name}: a remote image was kept");
                seen.images.push(src.clone());
            }
        }
    }
    assert!(
        spans <= limits.max_spans,
        "{name}: more spans than the limit"
    );
    assert!(text <= limits.max_text, "{name}: more text than the limit");
    let visible = visible_text(&input);
    if seen.shortened {
        assert!(
            visible.starts_with(&seen.kept),
            "{name}: the kept text is not a start of the message's text"
        );
    } else {
        assert_eq!(
            seen.kept, visible,
            "{name}: the kept text is not the message's text"
        );
    }
    seen
}

#[test]
fn the_corpus_keeps_what_the_design_allows() {
    for case in cases() {
        let name = case.name;
        for high_contrast in [false, true] {
            let theme = Theme {
                background: WHITE,
                high_contrast,
            };
            let seen = run(name, &case.html, theme);
            assert_eq!(seen.shortened, case.shortened, "{name}: shortened");
            if is_seed(name) {
                continue;
            }
            assert_eq!(seen.links, case.links, "{name}: the links kept");
            assert_eq!(seen.images, case.images, "{name}: the images kept");
            if let Some(kept) = &case.kept {
                assert_eq!(&seen.kept, kept, "{name}: the text kept");
            }
        }
    }
}

/// A colour that lacks the contrast is moved until it has it, a named
/// colour and `font` are not read, and high contrast drops every colour
/// (HS-2, HS-7).
#[test]
fn colours_keep_their_contrast_or_go() {
    let colours = |html: &str, high_contrast: bool| -> Vec<Rgb> {
        let input = tokens(html);
        let rich = sanitize(
            &input,
            Limits::standard(),
            Theme {
                background: WHITE,
                high_contrast,
            },
        );
        rich.tokens()
            .iter()
            .filter_map(|token| match token {
                RichToken::Open {
                    kind: Kind::Colour { colour },
                    ..
                } => Some(*colour),
                _ => None,
            })
            .collect()
    };
    let white = colours("<span data-mx-color=\"#ffffff\">w</span>", false);
    assert_eq!(white.len(), 1, "a colour of the right form is kept");
    assert!(
        white.iter().all(|c| *c != WHITE),
        "white on white is moved toward black"
    );
    assert!(
        colours(
            "<span data-mx-color=\"red\">r</span><font color=\"#ff0000\">f</font>",
            false
        )
        .is_empty(),
        "a named colour and font are not read"
    );
    assert!(
        colours("<span data-mx-color=\"#ff0000\">r</span>", true).is_empty(),
        "high contrast keeps no colour"
    );
}

/// A spoiler is kept with its reason, and an empty reason is none (HS-2).
#[test]
fn spoilers_keep_their_reason() {
    let input =
        tokens("<span data-mx-spoiler=\"\">s</span><span data-mx-spoiler=\"plot\">t</span>");
    let rich = sanitize(
        &input,
        Limits::standard(),
        Theme {
            background: WHITE,
            high_contrast: false,
        },
    );
    let reasons: Vec<Option<String>> = rich
        .tokens()
        .iter()
        .filter_map(|token| match token {
            RichToken::Open {
                kind: Kind::Spoiler { reason },
                ..
            } => Some(reason.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(reasons, vec![None, Some("plot".to_owned())]);
}
