// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi_core::rich_text` (component 16 of verification.md, HS-1
//! to HS-8), kept in the shell that will consume it because the verified
//! core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! They check that the specification says what was meant, on token lists
//! written by hand: the allowlist, the attributes that survive, the nesting
//! and size limits, the text kept in order and the colour rule, the last
//! against WCAG's formula in floating point. The corpus of real and hostile
//! HTML through the actual parser, and the fuzzed trees, wait for the
//! parser, which the shell does not hold yet (TODO.md).

use std::fmt::Write as _;

use kyubi_core::ids::MatrixUri;
use kyubi_core::rich_text::{
    HtmlAttr, HtmlToken, Kind, Limits, Rgb, RichText, RichToken, Theme, sanitize,
};

const WHITE: Rgb = Rgb {
    red: 255,
    green: 255,
    blue: 255,
};
fn light() -> Theme {
    Theme {
        background: WHITE,
        high_contrast: false,
    }
}

fn dark() -> Theme {
    Theme {
        background: Rgb {
            red: 0x1e,
            green: 0x1e,
            blue: 0x2e,
        },
        high_contrast: false,
    }
}

fn open(tag: &str) -> HtmlToken {
    open_with(tag, &[])
}

fn open_with(tag: &str, attrs: &[(&str, &str)]) -> HtmlToken {
    HtmlToken::Open {
        tag: tag.to_owned(),
        attrs: attrs
            .iter()
            .map(|(name, value)| HtmlAttr {
                name: (*name).to_owned(),
                value: (*value).to_owned(),
            })
            .collect(),
    }
}

fn close() -> HtmlToken {
    HtmlToken::Close
}

fn text(run: &str) -> HtmlToken {
    HtmlToken::Text(run.to_owned())
}

/// An element with its content: `Open`, the content, `Close`.
fn element(tag: &str, attrs: &[(&str, &str)], content: Vec<HtmlToken>) -> Vec<HtmlToken> {
    let mut tokens = vec![open_with(tag, attrs)];
    tokens.extend(content);
    tokens.push(close());
    tokens
}

fn hex(colour: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", colour.red, colour.green, colour.blue)
}

fn name(kind: &Kind) -> String {
    match kind {
        Kind::Paragraph => "p".to_owned(),
        Kind::Heading(level) => format!("h{level}"),
        Kind::Quote => "quote".to_owned(),
        Kind::BulletList => "ul".to_owned(),
        Kind::OrderedList { start } => match start {
            Some(start) => format!("ol({start})"),
            None => "ol".to_owned(),
        },
        Kind::Item => "li".to_owned(),
        Kind::CodeBlock => "pre".to_owned(),
        Kind::Table => "table".to_owned(),
        Kind::Row => "tr".to_owned(),
        Kind::Cell { header } => if *header { "th" } else { "td" }.to_owned(),
        Kind::Caption => "caption".to_owned(),
        Kind::Details => "details".to_owned(),
        Kind::Summary => "summary".to_owned(),
        Kind::Bold => "b".to_owned(),
        Kind::Italic => "i".to_owned(),
        Kind::Underline => "u".to_owned(),
        Kind::Strike => "s".to_owned(),
        Kind::Code { language } => match language {
            Some(language) => format!("code({language})"),
            None => "code".to_owned(),
        },
        Kind::Superscript => "sup".to_owned(),
        Kind::Subscript => "sub".to_owned(),
        Kind::Link { href } => format!("a({href})"),
        Kind::MatrixLink { href } => format!("matrix({href})"),
        Kind::AppLink { href } => format!("app({href})"),
        Kind::Colour { colour } => format!("colour({})", hex(*colour)),
        Kind::Spoiler { reason } => match reason {
            Some(reason) => format!("spoiler({reason})"),
            None => "spoiler".to_owned(),
        },
    }
}

/// The output written out: `kind[...]` for a node, a text run as its kept
/// bytes of the input text it names.
fn show(input: &[HtmlToken], rich: &RichText) -> String {
    let mut out = String::new();
    for token in rich.tokens() {
        match token {
            RichToken::Open { kind, .. } => {
                out.push_str(&name(kind));
                out.push('[');
            }
            RichToken::Close => out.push(']'),
            RichToken::Text { source, len } => match &input[*source] {
                HtmlToken::Text(run) => out.push_str(
                    run.get(..*len)
                        .expect("a text run ends on a character boundary"),
                ),
                HtmlToken::Open { .. } | HtmlToken::Close => {
                    panic!("a text run names an input text")
                }
            },
            RichToken::Break { .. } => out.push_str("<br>"),
            RichToken::Rule { .. } => out.push_str("<hr>"),
            RichToken::Image { src, alt, .. } => {
                write!(out, "<img {src} {}>", alt.as_deref().unwrap_or("-"))
                    .expect("a String takes it");
            }
        }
    }
    out
}

fn sanitized(input: &[HtmlToken]) -> String {
    show(input, &sanitize(input, Limits::standard(), light()))
}

/// The text of the output alone.
fn shown_text(input: &[HtmlToken], rich: &RichText) -> String {
    let mut out = String::new();
    for token in rich.tokens() {
        if let RichToken::Text { source, len } = token
            && let HtmlToken::Text(run) = &input[*source]
        {
            out.push_str(run.get(..*len).expect("a character boundary"));
        }
    }
    out
}

/// Several runs of tokens, one after another.
fn join(parts: Vec<Vec<HtmlToken>>) -> Vec<HtmlToken> {
    parts.into_iter().flatten().collect()
}

/// HS-1: the allowlist's tags become nodes; `mx-reply`, `script` and
/// `style` go with their content; any other tag goes and its text stays.
#[test]
fn tags_follow_the_allowlist() {
    let mut input = element(
        "p",
        &[],
        join(vec![
            vec![text("Hello ")],
            element("b", &[], vec![text("world")]),
        ]),
    );
    input.extend(element("script", &[], vec![text("alert(1)")]));
    input.extend(element(
        "mx-reply",
        &[],
        element("blockquote", &[], vec![text("In reply to")]),
    ));
    input.extend(element("style", &[], vec![text("p { color: red }")]));
    input.extend(element("font", &[("color", "red")], vec![text(" kept")]));
    input.extend(element("marquee", &[], element("i", &[], vec![text("!")])));
    assert_eq!(sanitized(&input), "p[Hello b[world]] kepti[!]");
}

/// HS-1: every tag of the allowlist, by the node it makes.
#[test]
fn every_allowed_tag_makes_its_node() {
    for (tag, shown) in [
        ("del", "s[x]"),
        ("s", "s[x]"),
        ("h1", "h1[x]"),
        ("h6", "h6[x]"),
        ("blockquote", "quote[x]"),
        ("p", "p[x]"),
        ("div", "p[x]"),
        ("ul", "ul[x]"),
        ("ol", "ol[x]"),
        ("li", "li[x]"),
        ("sup", "sup[x]"),
        ("sub", "sub[x]"),
        ("b", "b[x]"),
        ("strong", "b[x]"),
        ("i", "i[x]"),
        ("em", "i[x]"),
        ("u", "u[x]"),
        ("code", "code[x]"),
        ("pre", "pre[x]"),
        ("table", "table[x]"),
        ("tr", "tr[x]"),
        ("th", "th[x]"),
        ("td", "td[x]"),
        ("caption", "caption[x]"),
        ("details", "details[x]"),
        ("summary", "summary[x]"),
        ("br", "<br>x"),
        ("hr", "<hr>x"),
        // Kept without a node of their own, or without their attribute.
        ("thead", "x"),
        ("tbody", "x"),
        ("a", "x"),
        ("span", "x"),
        ("img", "x"),
        // Compared as the parser gives them, in lower case.
        ("B", "x"),
        ("h7", "x"),
    ] {
        assert_eq!(
            sanitized(&element(tag, &[], vec![text("x")])),
            shown,
            "{tag}"
        );
    }
}

/// HS-2, HS-3: a link keeps its target only for `https`, `http`, `ftp`,
/// `mailto` and `magnet`, in any ASCII case and at the very start. A
/// `matrix:` target the Matrix link parser refuses is no link, and a
/// `matrix.to` one it refuses is an ordinary link.
#[test]
fn links_keep_only_allowed_schemes() {
    for (href, kept) in [
        ("https://example.org/a?b#c", true),
        ("http://example.org", true),
        ("HTTPS://EXAMPLE.ORG", true),
        ("ftp://example.org/file", true),
        ("mailto:someone@example.org", true),
        ("magnet:?xt=urn:btih:abc", true),
        ("https://matrix.to/#/+group:example.org", true),
        ("https://matrix.to/#/!room:example.org/not-an-event", true),
        ("https://matrix.to/", true),
        ("matrix:x/room:example.org", false),
        ("matrix:u/no-server-name", false),
        ("matrix:", false),
        ("javascript:alert(1)", false),
        (" https://example.org", false),
        ("data:text/html,x", false),
        ("file:///etc/passwd", false),
        ("//example.org", false),
        ("https", false),
        ("", false),
    ] {
        let shown = sanitized(&element("a", &[("href", href)], vec![text("x")]));
        if kept {
            assert_eq!(shown, format!("a({href})[x]"));
        } else {
            assert_eq!(shown, "x", "{href}");
        }
    }
}

/// HS-3: an `a` becomes a Matrix link exactly when the Matrix link parser
/// of `kyubi_core::ids` accepts its target, as a `matrix:` URI or as an
/// `https://matrix.to/#/` link, and it keeps the target unchanged.
#[test]
fn matrix_links_come_from_the_parser() {
    for href in [
        "matrix:u/alice:example.org",
        "matrix:r/room:example.org?action=join",
        "matrix:roomid/room:example.org/e/event?via=example.org",
        "MATRIX:u/alice:example.org#fragment",
        "https://matrix.to/#/@alice:example.org",
        "https://matrix.to/#/%23room:example.org",
        "https://matrix.to/#/#room:example.org",
        "https://matrix.to/#/!room:example.org/$event?via=example.org",
    ] {
        assert!(MatrixUri::parse_link(href).is_some(), "{href}");
        let shown = sanitized(&element("a", &[("href", href)], vec![text("x")]));
        assert_eq!(shown, format!("matrix({href})[x]"));
    }
    // A Matrix link counts as a span, as a link does (HS-5).
    let link = element(
        "a",
        &[("href", "matrix:u/alice:example.org")],
        vec![text("x")],
    );
    let limits = Limits::standard();
    let rich = sanitize(&link, limits, light());
    assert!(!rich.shortened());
    assert_eq!(rich.tokens().len(), 3);
}

/// HS-2: an image keeps only an `mxc://` source, so a remote one leaves
/// nothing to fetch; a list's start and a code's language are kept only in
/// their plain forms.
#[test]
fn only_listed_attributes_survive() {
    assert_eq!(
        sanitized(&element(
            "img",
            &[
                ("src", "mxc://example.org/abc"),
                ("alt", "A cat"),
                ("onerror", "x")
            ],
            vec![]
        )),
        "<img mxc://example.org/abc A cat>"
    );
    for src in [
        "https://example.org/a.png",
        "mxc://",
        "MXC://example.org/abc",
        "",
    ] {
        assert_eq!(
            sanitized(&element("img", &[("src", src)], vec![])),
            "",
            "{src}"
        );
    }
    for (start, shown) in [
        ("3", "ol(3)[x]"),
        ("0", "ol(0)[x]"),
        ("999999999", "ol(999999999)[x]"),
        ("1000000000", "ol[x]"),
        ("-1", "ol[x]"),
        ("3a", "ol[x]"),
        ("", "ol[x]"),
    ] {
        assert_eq!(
            sanitized(&element("ol", &[("start", start)], vec![text("x")])),
            shown
        );
    }
    for (class, shown) in [
        ("language-rust", "code(rust)[x]"),
        ("language-c++", "code(c++)[x]"),
        ("language-", "code[x]"),
        ("language-a b", "code(a)[x]"),
        ("language-rust hljs", "code(rust)[x]"),
        ("hljs language-rust", "code(rust)[x]"),
        ("language-go\tx", "code(go)[x]"),
        ("LANGUAGE-Rust", "code(Rust)[x]"),
        ("rust", "code[x]"),
        ("language-<script>", "code[x]"),
    ] {
        assert_eq!(
            sanitized(&element("code", &[("class", class)], vec![text("x")])),
            shown
        );
    }
    assert_eq!(
        sanitized(&element(
            "span",
            &[("data-mx-spoiler", "plot")],
            vec![text("x")]
        )),
        "spoiler(plot)[x]"
    );
    assert_eq!(
        sanitized(&element(
            "span",
            &[("data-mx-spoiler", "")],
            vec![text("x")]
        )),
        "spoiler[x]"
    );
}

/// HS-4: no node is deeper than the limit; what is nested deeper keeps its
/// text in its parent, in order, and every node is closed. The last level
/// is kept for a spoiler, so other elements stop one level above it.
#[test]
fn nesting_stops_at_the_limit() {
    let mut input = Vec::new();
    for _ in 0..40 {
        input.push(open("b"));
        input.push(text("x"));
    }
    for _ in 0..40 {
        input.push(close());
    }
    let rich = sanitize(&input, Limits::standard(), light());
    let mut depth = 0_usize;
    let mut deepest = 0_usize;
    for token in rich.tokens() {
        match token {
            RichToken::Open { .. } => {
                depth += 1;
                deepest = deepest.max(depth);
            }
            RichToken::Close => depth -= 1,
            RichToken::Text { .. }
            | RichToken::Break { .. }
            | RichToken::Rule { .. }
            | RichToken::Image { .. } => {}
        }
    }
    assert_eq!(deepest, 31);
    assert_eq!(depth, 0);
    assert_eq!(shown_text(&input, &rich), "x".repeat(40));
    assert!(!rich.shortened());
}

/// HS-4 and HS-9: a spoiler below the other elements' last level still
/// opens, at the last level, and its text is drawn inside it; a spoiler
/// deeper still is flattened into it.
#[test]
fn a_spoiler_keeps_the_last_level() {
    let mut inner = element("span", &[("data-mx-spoiler", "")], vec![text("secret")]);
    for _ in 0..40 {
        inner = element("b", &[], inner);
    }
    let shown = format!("{}spoiler[secret]{}", "b[".repeat(31), "]".repeat(31));
    assert_eq!(sanitized(&inner), shown);

    let mut nested = element("span", &[("data-mx-spoiler", "")], vec![text("deep")]);
    for _ in 0..5 {
        nested = element("span", &[("data-mx-spoiler", "")], nested);
    }
    for _ in 0..40 {
        nested = element("b", &[], nested);
    }
    let shown = format!("{}spoiler[deep]{}", "b[".repeat(31), "]".repeat(31));
    assert_eq!(sanitized(&nested), shown);
}

/// HS-8: a hostile nesting costs no stack, an element left open is closed,
/// and a `Close` without its `Open` is passed over.
#[test]
fn hostile_and_unbalanced_input_is_taken() {
    let mut deep = Vec::new();
    for _ in 0..100_000 {
        deep.push(open("blockquote"));
    }
    deep.push(text("bottom"));
    let rich = sanitize(&deep, Limits::standard(), light());
    assert_eq!(shown_text(&deep, &rich), "bottom");
    assert_eq!(rich.tokens().len(), 31 + 1 + 31);

    let unbalanced = vec![close(), close(), open("p"), text("a"), open("i"), text("b")];
    assert_eq!(sanitized(&unbalanced), "p[ai[b]]");
    assert_eq!(sanitized(&[open("script"), text("never closed")]), "");
    assert!(sanitize(&[], Limits::standard(), light()).is_empty());
    assert!(sanitize(&[text("")], Limits::standard(), light()).is_empty());
}

/// HS-5: the output holds at most `max_spans` spans; the run stops at the
/// span that would pass the limit and says so.
#[test]
fn spans_stop_at_the_limit() {
    let limits = Limits {
        max_depth: 32,
        max_spans: 3,
        max_text: 1_000,
    };
    let input = join(vec![
        vec![open("p"), text("one "), open("b"), text("two")],
        vec![close(), text(" three"), text(" four"), close()],
    ]);
    let rich = sanitize(&input, limits, light());
    // The paragraph is a block and no span: `one `, the bold and `two` are
    // the three.
    assert_eq!(show(&input, &rich), "p[one b[two]]");
    assert!(rich.shortened());

    let roomy = Limits {
        max_spans: 5,
        ..limits
    };
    let rich = sanitize(&input, roomy, light());
    assert_eq!(show(&input, &rich), "p[one b[two] three four]");
    assert!(!rich.shortened());
}

/// HS-5: the output holds at most `max_text` bytes of text, and a text is
/// cut only on a character boundary, as late as the limit allows.
#[test]
fn text_is_cut_on_a_character_boundary() {
    let input = [text("héllo "), text("wörld 🍵")];
    for (max_text, shown, shortened) in [
        (0, "", true),
        (1, "h", true),
        (2, "h", true),
        (3, "hé", true),
        (7, "héllo ", true),
        (8, "héllo w", true),
        (9, "héllo w", true),
        (10, "héllo wö", true),
        (14, "héllo wörld ", true),
        (17, "héllo wörld ", true),
        (18, "héllo wörld 🍵", false),
        (100, "héllo wörld 🍵", false),
    ] {
        let limits = Limits {
            max_depth: 32,
            max_spans: 100,
            max_text,
        };
        let rich = sanitize(&input, limits, light());
        assert_eq!(show(&input, &rich), shown, "{max_text}");
        assert_eq!(rich.shortened(), shortened, "{max_text}");
        assert!(shown.len() <= max_text);
    }
}

/// HS-6: the output's text is the input's text in order, less the content
/// of the elements dropped with it.
#[test]
fn text_is_kept_in_order() {
    let input = join(vec![
        vec![text("a")],
        element("h1", &[], vec![text("b")]),
        element("unknown", &[], vec![text("c")]),
        element("style", &[], element("b", &[], vec![text("no")])),
        element(
            "table",
            &[],
            element("tbody", &[], element("tr", &[], vec![text("d")])),
        ),
        vec![text("e"), close(), text("f")],
    ]);
    let rich = sanitize(&input, Limits::standard(), light());
    assert_eq!(shown_text(&input, &rich), "abcdef");
    assert_eq!(show(&input, &rich), "ah1[b]ctable[tr[d]]ef");
}

/// WCAG 2's contrast ratio in floating point, apart from the core's
/// integer table.
fn contrast(a: Rgb, b: Rgb) -> f64 {
    fn linear(channel: u8) -> f64 {
        let value = f64::from(channel) / 255.0;
        if value <= 0.040_45 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }
    fn luminance(colour: Rgb) -> f64 {
        0.2126 * linear(colour.red) + 0.7152 * linear(colour.green) + 0.0722 * linear(colour.blue)
    }
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The text colour a span keeps, if it keeps one.
fn span_colour(attrs: &[(&str, &str)], theme: Theme) -> Option<Rgb> {
    let input = element("span", attrs, vec![text("x")]);
    let rich = sanitize(&input, Limits::standard(), theme);
    rich.tokens().iter().find_map(|token| match token {
        RichToken::Open {
            kind: Kind::Colour { colour },
            ..
        } => Some(*colour),
        RichToken::Open { .. }
        | RichToken::Close
        | RichToken::Text { .. }
        | RichToken::Break { .. }
        | RichToken::Rule { .. }
        | RichToken::Image { .. } => None,
    })
}

/// HS-7: a kept colour reaches 4.5:1 against the theme's background, for
/// a sweep of colours on a light and a dark theme, and a colour that
/// already does is left as it is. The bound is 4.49 here: the core's table
/// rounds to ten-thousandths.
#[test]
fn kept_colours_are_readable() {
    for theme in [light(), dark()] {
        for red in (0..=255_u8).step_by(51) {
            for green in (0..=255_u8).step_by(51) {
                for blue in (0..=255_u8).step_by(51) {
                    let colour = Rgb { red, green, blue };
                    let value = hex(colour);
                    let text = span_colour(&[("data-mx-color", value.as_str())], theme)
                        .expect("a valid colour is kept");
                    assert!(contrast(text, theme.background) >= 4.49, "{value}");
                    if contrast(colour, theme.background) >= 4.51 {
                        assert_eq!(text, colour, "{value} was readable");
                    }
                }
            }
        }
    }
}

/// HS-2, HS-7: a colour survives only as `#RRGGBB`, only as a text colour,
/// and not under a high-contrast theme.
#[test]
fn colours_need_their_form_and_a_plain_theme() {
    for value in [
        "red", "#fff", "#ffffff ", "ffffff", "#gggggg", "#FFFFFFF", "",
    ] {
        assert_eq!(
            span_colour(&[("data-mx-color", value)], light()),
            None,
            "{value}"
        );
    }
    assert!(span_colour(&[("data-mx-color", "#AbCdEf")], light()).is_some());
    // A background colour is not kept, alone or beside a text colour.
    assert_eq!(
        sanitized(&element(
            "span",
            &[("data-mx-bg-color", "#000000")],
            vec![text("x")]
        )),
        "x"
    );
    assert_eq!(
        sanitized(&element(
            "span",
            &[
                ("data-mx-color", "#000000"),
                ("data-mx-bg-color", "#000000")
            ],
            vec![text("x")]
        )),
        "colour(#000000)[x]"
    );
    let high = Theme {
        high_contrast: true,
        ..light()
    };
    assert_eq!(span_colour(&[("data-mx-color", "#336699")], high), None);
    // A spoiler stays one under any theme, and its colour is not read.
    let spoiler = element(
        "span",
        &[("data-mx-spoiler", ""), ("data-mx-color", "#336699")],
        vec![text("x")],
    );
    assert_eq!(
        show(&spoiler, &sanitize(&spoiler, Limits::standard(), high)),
        "spoiler[x]"
    );
    assert_eq!(sanitized(&spoiler), "spoiler[x]");
}

/// Representative `formatted_body` samples through the actual parser and
/// the sanitizer, as the timeline runs them, pinned as one insta snapshot
/// (testing-and-automation.md, 6. Snapshot tests). A change to the parser,
/// the allowlist or the limits shows here as a diff the commit justifies.
/// The samples are synthetic, the same shapes as the `formatted_body` fuzz
/// target's seeds.
#[test]
fn formatted_body_samples_render_as_pinned() {
    let samples: [(&str, &str); 12] = [
        (
            "inline",
            "<b>bold</b> <i>it</i> <s>gone</s> <u>under</u> <code>x</code>",
        ),
        (
            "link",
            "<a href=\"https://matrix.to/#/@alice:example.org\">Alice</a> and \
             <a href=\"matrix:r/somewhere:example.org\">a room</a>",
        ),
        (
            "reply",
            "<mx-reply><blockquote><a href=\"https://matrix.to/#/!r:example.org/$e:example.org\">\
             In reply to</a> quoted</blockquote></mx-reply>the reply",
        ),
        (
            "colour",
            "<font color=\"#ff0000\">red</font> <span data-mx-color=\"#00ff00\" \
             data-mx-bg-color=\"#000000\">green</span>",
        ),
        (
            "code",
            "<pre><code class=\"language-rust\">fn main() {}</code></pre>",
        ),
        (
            "lists",
            "<ol start=\"3\"><li>three</li><li>four<ul><li>nested</li></ul></li></ol>",
        ),
        (
            "table",
            "<table><thead><tr><th>a</th></tr></thead><tbody><tr><td>1</td></tr></tbody></table>",
        ),
        (
            "image",
            "<img src=\"mxc://example.org/abc\" alt=\"a cat\" width=\"32\" height=\"32\">",
        ),
        (
            "heading",
            "<h1>one</h1><h6>six</h6><hr><p>para<br>line</p>\
             <details><summary>s</summary>d</details>",
        ),
        (
            "spoiler",
            "<span data-mx-spoiler=\"why\">secret</span> <span data-mx-maths=\"x^2\">x</span>",
        ),
        (
            "broken",
            "<b><i>unclosed <p>para <table><td>cell</b> &amp; &lt;tag&gt;",
        ),
        (
            "script",
            "<script>alert(1)</script><style>p{}</style>\
             <iframe src=\"https://example.org\"></iframe>text",
        ),
    ];
    let mut out = String::new();
    for (name, html) in samples {
        let input = crate::html::tokens(html);
        for (theme_name, theme) in [("light", light()), ("dark", dark())] {
            let rich = sanitize(&input, Limits::standard(), theme);
            writeln!(out, "{name} {theme_name}: {}", show(&input, &rich))
                .expect("a String takes it");
        }
    }
    insta::assert_snapshot!(out);
}

/// What `kyubi_matrix::markdown` sends for a draft comes back through this
/// parser and sanitizer whole (D180): each draft's `formatted_body`, and
/// what a timeline keeps of it.
#[test]
fn sent_markdown_renders_as_pinned() {
    let drafts = [
        ("inline", "**b** *i* __u__ ~~s~~ `c` ||secret||"),
        ("small", "-# small *print*"),
        ("blocks", "# title\n> quoted\nanswer\n\n---"),
        ("lists", "3. three\n4. four\n   - nested"),
        ("code", "```rust\nfn main() {}\n```"),
        ("table", "| a | b |\n|---|---|\n| 1 | 2 |"),
        ("link", "[text](https://example.org/a?b=1&c=2)"),
        ("literal", "**a** <script>1 < 2</script> &amp;"),
    ];
    let mut out = String::new();
    for (name, draft) in drafts {
        let html = kyubi_matrix::markdown::render(draft)
            .expect("a short draft")
            .html
            .expect("a formatted draft");
        let input = crate::html::tokens(&html);
        let rich = sanitize(&input, Limits::standard(), light());
        writeln!(out, "{name}: {html}\n  {}", show(&input, &rich)).expect("a String takes it");
    }
    insta::assert_snapshot!(out);
}
