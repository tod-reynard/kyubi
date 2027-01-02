// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use kyubi_core::rich_text::{Rgb, Theme};

use super::super::{Prepared, prepare};
use super::{Part, html_of};

const WHITE: Theme = Theme {
    background: Rgb {
        red: 255,
        green: 255,
        blue: 255,
    },
    high_contrast: false,
};

fn read(html: &str) -> Prepared {
    prepare(html, WHITE).expect("there is text in it")
}

/// The HTML of a copy of a whole message.
fn whole(html: &str) -> Option<String> {
    let parts: Vec<(usize, Part)> = read(html).parts().into_iter().map(|p| (0, p)).collect();
    html_of(&parts, false)
}

/// The HTML of a copy of the stretches that hold `texts`, each a part of the
/// block of its place.
fn stretches(html: &str, texts: &[(usize, &str)], revealed: bool) -> Option<String> {
    let rich = read(html);
    let parts: Vec<(usize, Part)> = texts
        .iter()
        .map(|(at, text)| {
            let drawn = &rich.drawn(revealed)[*at].text;
            let from = drawn.find(text).expect("the block holds it");
            let part = rich.part(*at, None, &(from..from + text.len()), revealed);
            (0, part.expect("the block is drawn"))
        })
        .collect();
    html_of(&parts, false)
}

/// What Markdown makes comes out as it went in, whole messages and every
/// container around their blocks.
#[test]
fn a_whole_message_keeps_its_formatting() {
    for html in [
        "<p>a <strong>bold</strong> and <em>slanted</em> word</p>",
        "<p><strong>bold <em>both</em></strong><em> slanted</em></p>",
        "<p><u>under</u> and <del>gone</del></p>",
        "<h2>Title</h2><p>text</p>",
        "<blockquote><p>said</p></blockquote><p>answer</p>",
        "<blockquote><p>one</p><blockquote><p>two</p></blockquote></blockquote>",
        "<ul><li>one</li><li>two<ul><li>deeper</li></ul></li><li>three</li></ul>",
        "<ol start=\"3\"><li>three</li><li>four</li></ol>",
        "<ul><li>item<ol><li>first</li><li>second</li></ol></li></ul>",
        "<pre><code class=\"language-rust\">let a = 1 &lt; 2;\nlet b;</code></pre>",
        "<p>above</p><hr><p>below</p>",
        "<table><tr><th>Bed</th><th>Who</th></tr><tr><td>1</td><td><strong>Hana</strong></td></tr></table>",
        "<p>see <a href=\"https://example.org/a\">the page</a> now</p>",
    ] {
        let got = whole(html);
        let bare = html.trim_start_matches("<p>").trim_end_matches("</p>");
        assert!(
            got.as_deref() == Some(html) || got.as_deref() == Some(bare),
            "{html}\n{got:?}"
        );
    }
}

/// Text with nothing formatted in it is no HTML, whatever it was written
/// as.
#[test]
fn plain_text_is_copied_plain() {
    for html in [
        "just words",
        "<p>one paragraph</p>",
        "<p>two</p><p>paragraphs</p>",
        "a line<br>and another",
        "https://example.org/a typed",
        "<a href=\"https://matrix.to/#/@carol:example.org\">Carol</a>: hi",
        "<font color=\"#ff0000\">coloured</font>",
    ] {
        assert_eq!(whole(html), None, "{html}");
    }
    let parts = [(0, read("<b>bold</b>").parts().remove(0))];
    assert!(html_of(&parts, false).is_some());
    assert_eq!(html_of(&parts, true), None, "asked for plain");
}

/// A part of one block keeps the formatting inside it, and is no heading,
/// item or quote.
#[test]
fn a_part_of_a_block_is_inline() {
    let list = "<ul><li>water the <b>young trees</b> first</li></ul>";
    assert_eq!(
        stretches(list, &[(0, "the young")], false).as_deref(),
        Some("the <strong>young</strong>")
    );
    let title = "<h1>A long title</h1>";
    assert_eq!(stretches(title, &[(0, "long")], false), None);
    assert_eq!(
        stretches(title, &[(0, "A long title")], false).as_deref(),
        Some("<h1>A long title</h1>")
    );
}

/// A selection over several blocks keeps what each stands in, and a list
/// goes on at the number of its first copied item.
#[test]
fn a_selection_over_blocks_keeps_their_containers() {
    let html = "<p>before</p><ol><li>one</li><li>two</li><li>three</li></ol>";
    assert_eq!(
        stretches(html, &[(2, "two"), (3, "thr")], false).as_deref(),
        Some("<ol start=\"2\"><li>two</li><li>thr</li></ol>")
    );
    let table = "<table><tr><th>a</th><th>b</th></tr><tr><td></td><td>d</td></tr></table>";
    assert_eq!(
        whole(table).as_deref(),
        Some(table),
        "an empty cell keeps its place"
    );
}

/// A masked spoiler is "(spoiler)" with nothing of it beside, and a link that
/// meets it has no address. A revealed one is copied as a spoiler.
#[test]
fn a_masked_spoiler_is_not_copied() {
    let html = "<p><b>The end</b>: <span data-mx-spoiler><i>the rain</i></span> and \
                <a href=\"https://example.org/the-rain\">a <span data-mx-spoiler>rainy</span> link</a></p>";
    let copied = whole(html).expect("the bold stays");
    assert!(!copied.contains("rain"), "{copied}");
    assert!(!copied.contains("<em>"), "{copied}");
    assert!(!copied.contains("href"), "{copied}");
    assert_eq!(copied.matches("(spoiler)").count(), 2, "{copied}");

    let rich = read(html);
    let text = rich.drawn(true)[0].text.clone();
    let part = rich.part(0, None, &(0..text.len()), true).expect("drawn");
    let revealed = html_of(&[(0, part)], false).expect("formatted");
    assert!(
        revealed.contains("<span data-mx-spoiler><em>the rain</em></span>"),
        "{revealed}"
    );
    assert!(
        revealed.contains("https://example.org/the-rain"),
        "{revealed}"
    );
}

/// No colour, picture, person or mark of Kyubi's goes along, and text is
/// escaped.
#[test]
fn nothing_else_goes_along() {
    let html = "<p><font color=\"#ff0000\"><b>red</b></font> \
                <a href=\"https://matrix.to/#/@carol:example.org\">Carol</a> \
                <img data-mx-emoticon src=\"mxc://example.org/abc\" alt=\":wave:\" height=\"32\"> \
                1 &lt; 2 &amp;&amp; \"x\"</p>";
    let copied = whole(html).expect("the bold stays");
    for no in [
        "ff0000",
        "matrix.to",
        "@carol",
        "mxc",
        "<img",
        "kyubi",
        "1 < 2",
    ] {
        assert!(!copied.contains(no), "{no}: {copied}");
    }
    assert!(copied.contains("<strong>red</strong>"), "{copied}");
    assert!(copied.contains("Carol"), "{copied}");
    assert!(copied.contains(":wave:"), "{copied}");
    assert!(
        copied.contains("1 &lt; 2 &amp;&amp; &quot;x&quot;"),
        "{copied}"
    );
}

/// What is copied, read again, is copied the same: nothing is lost or added
/// on the way through a program that keeps it.
#[test]
fn a_copy_of_a_copy_is_the_same() {
    for case in crate::html::corpus::cases() {
        let html = case.html.as_str();
        let Some(rich) = prepare(html, WHITE) else {
            continue;
        };
        let parts: Vec<(usize, Part)> = rich.parts().into_iter().map(|p| (0, p)).collect();
        let Some(once) = html_of(&parts, false) else {
            continue;
        };
        assert_eq!(
            whole(&once).as_deref(),
            Some(once.as_str()),
            "{}",
            case.name
        );
    }
}
