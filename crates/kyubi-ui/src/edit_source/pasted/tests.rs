// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use kyubi_core::rich_paste::Found;

use super::read;

const READ: Found = Found::Read {
    formatted: true,
    faithful: true,
};

/// The Markdown of `html`, which has formatting, and whether it is blocks.
fn markdown(html: &str) -> (String, bool) {
    let (found, pasted) = read(html);
    assert!(found == READ, "{html}\n{pasted:?}");
    (pasted.markdown, pasted.blocks)
}

/// That `html` gives `expected`.
fn gives(html: &str, expected: &str) {
    assert_eq!(markdown(html).0, expected, "{html}");
}

fn is_plain(html: &str) -> bool {
    let plain = Found::Read {
        formatted: false,
        faithful: false,
    };
    read(html).0 == plain
}

/// What every kind of formatting is written as.
#[test]
fn formatting_becomes_markdown() {
    for (html, expected) in [
        ("a <b>bold</b> word", "a **bold** word"),
        (
            "<i>one</i> <u>two</u> <s>three</s>",
            "*one* __two__ ~~three~~",
        ),
        ("run <code>ls -l</code> now", "run `ls -l` now"),
        ("run <kbd>Ctrl</kbd>", "run `Ctrl`"),
        ("<h2>Title</h2><p>text</p>", "## Title\n\ntext"),
        ("<blockquote><p>a</p><p>b</p></blockquote>", "> a\n>\n> b"),
        ("<ul><li>a</li><li>b</li></ul>", "- a\n- b"),
        ("<ol start=3><li>a<li>b</ol>", "3. a\n4. b"),
        ("<p>a</p><hr><p>b</p>", "a\n\n---\n\nb"),
        (
            "<pre><code class=\"language-rust\">let a;\nlet b;\n</code></pre>",
            "```rust\nlet a;\nlet b;\n```",
        ),
        (
            "see <a href=\"https://example.org/a\">the page</a>",
            "see [the page](https://example.org/a)",
        ),
        (
            "<table><tr><td>a<td>b<tr><td>1<td></table>",
            "| a | b |\n| --- | --- |\n| 1 |  |",
        ),
        ("<span data-mx-spoiler>rain</span> x", "||rain|| x"),
        ("<span data-mx-spoiler=\"end\">rain</span> x", "||rain|| x"),
    ] {
        gives(html, expected);
    }
}

/// Only one line of text goes in where the caret is.
#[test]
fn a_single_line_is_no_block() {
    for (html, blocks) in [
        ("a <b>bold</b> word", false),
        ("<p>a <b>bold</b> word</p>\n", false),
        ("<div>a <b>bold</b> word</div>", false),
        ("<b>two</b><br>lines", true),
        ("<p><b>two</b></p><p>paragraphs</p>", true),
        ("<h1>title</h1>", true),
        ("<ul><li>one</li></ul>", true),
        ("<p><sub>small</sub></p>", true),
    ] {
        assert_eq!(markdown(html).1, blocks, "{html}");
    }
}

/// HTML that formats nothing, and a code editor's, is pasted as its plain
/// text.
#[test]
fn what_formats_nothing_is_plain() {
    for html in [
        "",
        "just text",
        "<p>two</p><p>paragraphs</p>",
        "<span style=\"color: red; font-size: 20px\">red</span>",
        "<a href=\"https://example.org/a\">https://example.org/a</a>",
        "<meta charset='utf-8'><div style=\"font-family: mono; white-space: pre;\"><div>\
         <span style=\"font-weight: bold\">fn</span> main</div></div>",
        "<html><head><meta charset=\"utf-8\"></head><body><pre style=\"color:#111\"><b>fn</b> main\n\
         </pre></body></html>",
        "<table><tr><td>one cell</td></tr></table>",
    ] {
        assert!(is_plain(html), "{html}: {:?}", read(html).1);
    }
}

/// What browsers and office programs write.
#[test]
fn what_other_programs_write_is_understood() {
    for (html, expected) in [
        // Google Docs: a `b` that is not bold around everything, its
        // formatting in styles, and a list beside the item it belongs to.
        (
            "<meta charset='utf-8'><b style=\"font-weight:normal;\" id=\"docs-internal-guid-1\">\
             <h1 dir=\"ltr\"><span style=\"font-weight:700;\">Title</span></h1>\
             <p dir=\"ltr\"><span style=\"font-weight:400;\">some </span>\
             <span style=\"font-weight:700;font-style:italic;\">words </span>\
             <span style=\"font-weight:400;\">here</span></p>\
             <ul><li dir=\"ltr\"><p role=\"presentation\"><span>one</span></p></li>\
             <ul><li dir=\"ltr\"><p><span>deeper</span></p></li></ul>\
             <li dir=\"ltr\"><p><span>two</span></p></li></ul></b>\
             <br class=\"Apple-interchange-newline\">",
            "# Title\n\nsome ***words*** here\n\n- one\n  - deeper\n- two",
        ),
        // LibreOffice and Word: a whole page with its head.
        (
            "<!DOCTYPE html>\n<html>\n<head>\n<title>a name</title>\n<style>p { margin: 0 }</style>\n\
             </head>\n<body lang=\"en\"><!--StartFragment-->\n<p class=MsoNormal><b>One<o:p></o:p></b></p>\n\
             \n<p>two\nlines</p>\n<!--EndFragment--></body>\n</html>",
            "**One**\n\ntwo lines",
        ),
        // A link that a browser underlines, and no-break spaces.
        (
            "<span>a&nbsp;</span><a style=\"text-decoration: underline\" \
             href=\"https://example.org/\"><span style=\"text-decoration: underline\">b</span></a>\
             <span class=\"Apple-converted-space\">&nbsp;</span>c",
            "a [b](https://example.org/) c",
        ),
        // A chat that puts each line in a `div`.
        (
            "<div>one <b>bold</b></div><div>two</div><div><br></div><div>three</div>",
            "one **bold**\ntwo\n\nthree",
        ),
        // One word in several pieces.
        ("<b>bo</b><b>ld</b>er", "**bold**er"),
        ("<b>bold </b>word", "**bold** word"),
        ("<i>a</i><b><i>b</i></b>", "*a**b***"),
        ("<b><p>a</p><p>b</p></b>", "**a**\n\n**b**"),
        ("<p>x<b> </b>y <i>z</i></p>", "x y *z*"),
        (
            "<b>see <a href=\"https://example.org/\">it</a> now</b>",
            "**see [it](https://example.org/) now**",
        ),
        // A page of code with its colours.
        (
            "<p>Run</p><div class=\"highlight\"><pre><span class=\"c\">ls</span> -l\n</pre></div>",
            "Run\n\n```\nls -l\n```",
        ),
    ] {
        gives(html, expected);
    }
}

/// Marks that were text stay text.
#[test]
fn text_that_looks_like_markdown_is_escaped() {
    for (html, expected) in [
        ("<b>a</b> *b* c_d", "**a** \\*b\\* c\\_d"),
        ("<p>1. no list</p><p><b>x</b></p>", "1\\. no list\n\n**x**"),
        ("<p># no title</p><p><b>x</b></p>", "\\# no title\n\n**x**"),
        ("<b>2 * 3</b> and 4 * 5", "**2 * 3** and 4 * 5"),
        ("<b>a</b> &lt;b&gt; &amp;amp;", "**a** \\<b\\> \\&amp;"),
        ("<b>a</b> ||b||", "**a** \\|\\|b\\|\\|"),
    ] {
        gives(html, expected);
    }
}

/// A part that no Markdown gives is its text, and the rest keeps its
/// formatting.
#[test]
fn what_markdown_cannot_say_is_text() {
    let html = "<p><b>kept</b></p><p>a<u>b</u>c <b>\u{201c}x\u{201d}</b>y</p>";
    let (text, _) = markdown(html);
    assert!(text.starts_with("**kept**\n\n"), "{text}");
    assert!(text.contains('x') && text.contains('y'), "{text}");
}

/// Nothing of the HTML but its text, its formatting and the addresses of its
/// links comes through, whatever is in it.
#[test]
fn a_strangers_html_leaves_only_text() {
    let html = "<b>x</b><script>alert(1)</script><style>b{}</style><title>t</title>\
                <img src=\"https://example.org/track.png\" alt=\"a cat\">\
                <img src=\"https://example.org/pixel.png\">\
                <img data-mx-emoticon src=\"mxc://example.org/abc\" alt=\":wave:\">\
                <iframe src=\"https://example.org/\">f</iframe><button>Copy</button>\
                <span style=\"display:none\">hidden</span>\
                <a href=\"javascript:alert(1)\">js</a> <a href=\"/relative\">rel</a>\
                <a href=\"https://matrix.to/#/@carol:example.org\">Carol</a>\
                <form action=\"https://example.org/\"><input value=\"v\"></form>\
                <mx-reply>quoted</mx-reply><!-- comment --><font color=\"#ff0000\">red</font>";
    let (text, _) = markdown(html);
    for no in [
        "alert",
        "b{}",
        "track",
        "pixel",
        "mxc",
        "iframe",
        "hidden",
        "relative",
        "matrix.to",
        "@carol",
        "quoted",
        "comment",
        "ff0000",
        "http",
        "Copy",
    ] {
        assert!(!text.contains(no), "{no}: {text}");
    }
    for yes in ["**x**", "a cat", ":wave:", "js", "rel", "Carol", "red"] {
        assert!(text.contains(yes), "{yes}: {text}");
    }
}

/// Text a page hides from its reader is not pasted, however it says so.
#[test]
fn hidden_text_is_left_out() {
    for how in [
        "hidden",
        "hidden=until-found",
        "style=\"display:none\"",
        "style=\"display: none !important\"",
        "style=\"DISPLAY:NONE!important;color:red\"",
        "style=\"visibility:hidden\"",
        "style=\"visibility:collapse\"",
        "style=\"opacity:0\"",
        "style=\"opacity: 0.0\"",
        "style=\"font-size:0\"",
        "style=\"font-size:0px !important\"",
    ] {
        gives(&format!("<b>make</b><span {how}> more</span>"), "**make**");
    }
    gives("<b>make</b><datalist><option>more</datalist>", "**make**");
    // Mail sets no size around its columns and one again in each.
    gives(
        "<div style=\"font-size:0px\">gap<span style=\"font-size:13px\"><b>text</b></span></div>",
        "**text**",
    );
    gives(
        "<span style=\"font-weight:700 !important;opacity:0.5;font-size:0.9em\">loud</span>",
        "**loud**",
    );
}

/// HTML past a limit is refused in good time.
#[test]
fn a_bomb_is_refused() {
    let start = std::time::Instant::now();
    let deep = "<b>".repeat(60_000);
    let wide = format!(
        "<table><tr>{}</tr>{}</table>",
        "<td>a".repeat(5_000),
        "<tr><td>b</tr>".repeat(5_000)
    );
    let open = format!("{}{}", "<font size=1>".repeat(300), "<p>x".repeat(9_000));
    for html in ["a".repeat(600_000), deep, wide, open] {
        let (found, pasted) = read(&html);
        assert!(found != READ || pasted.markdown.len() < 1_000_000);
    }
    let bold = format!("<b>x</b>{}", "a".repeat(super::MOST_BYTES));
    assert_eq!(read(&bold).0, Found::Refused, "too long");
    let late = std::time::Instant::now();
    assert_eq!(super::read_until("<p><b>x</b>", late).0, Found::Refused);
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

/// What the composer sends of it reads as the HTML did: every body the
/// parser's own tests have, which real clients wrote, too.
#[test]
fn every_body_is_written_or_refused() {
    for case in crate::html::corpus::cases() {
        let (found, pasted) = read(&case.html);
        if found != READ {
            continue;
        }
        let again = kyubi_matrix::markdown::render(&pasted.markdown).expect("short");
        let html = again.html.unwrap_or(again.body);
        let (found, twice) = read(&html);
        if found == READ {
            assert_eq!(twice.markdown, pasted.markdown, "{}", case.name);
        }
    }
}
