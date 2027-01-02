// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What drafts are sent as, and where their markup stands.

use proptest::prelude::*;

use super::{
    HtmlToken, MAX_FORMATTED, Mark, NO_NAME, Named, Outgoing, SpoilerTooLong, emoji_text,
    hidden_with, marks, marks_with, render, render_with, typed_with,
};

fn sent(draft: &str) -> Outgoing {
    render(draft).expect("the draft is short")
}

/// The `formatted_body` of a draft that has one.
fn html(draft: &str) -> String {
    sent(draft).html.expect("the draft has formatting")
}

/// A draft the Markdown changes nothing of goes out as it was typed, with no
/// `formatted_body`.
#[test]
fn plain_text_is_sent_alone() {
    for draft in [
        "hello",
        "two\nlines",
        "two\n\nparagraphs\n\n\nand a gap",
        "snake_case_name and 2 * 3 * 4 and a|b",
        "see https://example.org/_a_/__b__c and www.example.org",
        "write to someone@example.org",
        "a < b && c > d",
        "<b>typed HTML</b>",
        "[1]: https://example.org",
        "#channel, +1, :) and ~5",
        "",
        " ",
        "-",
        "#",
        ">",
    ] {
        assert_eq!(sent(draft), Outgoing::plain(draft), "{draft:?}");
    }
}

#[test]
fn inline_formatting_is_sent() {
    assert_eq!(
        html("**bold** *it* _it_ ~~gone~~ __under__ `x < y`"),
        "<strong>bold</strong> <em>it</em> <em>it</em> <del>gone</del> <u>under</u> \
         <code>x &lt; y</code>"
    );
    assert_eq!(html("***both***"), "<em><strong>both</strong></em>");
    // The body is the draft, which reads well as plain text.
    assert_eq!(sent("**bold**").body, "**bold**");
}

#[test]
fn a_line_break_in_the_draft_breaks_the_line() {
    assert_eq!(html("*a*\nb"), "<em>a</em><br>b");
    assert_eq!(html("*a*\n\nb"), "<p><em>a</em></p><p>b</p>");
}

#[test]
fn small_text_is_a_line_in_sub() {
    assert_eq!(html("-# small"), "<p><sub>small</sub></p>");
    assert_eq!(
        html("text\n-# small **b**\n-# more\nend"),
        "<p>text</p><p><sub>small <strong>b</strong></sub></p><p><sub>more</sub></p><p>end</p>"
    );
}

#[test]
fn blocks_are_sent() {
    assert_eq!(html("# One\n###### Six"), "<h1>One</h1><h6>Six</h6>");
    assert_eq!(
        html("- a\n- b\n  - c"),
        "<ul><li>a</li><li>b<ul><li>c</li></ul></li></ul>"
    );
    assert_eq!(html("1. a\n2. b"), "<ol><li>a</li><li>b</li></ol>");
    assert_eq!(
        html("3. a\n4. b"),
        "<ol start=\"3\"><li>a</li><li>b</li></ol>"
    );
    assert_eq!(
        html("- a\n\n- b"),
        "<ul><li><p>a</p></li><li><p>b</p></li></ul>"
    );
    assert_eq!(
        html("```rust\nfn x() {}\n\n  y\n```"),
        "<pre><code class=\"language-rust\">fn x() {}\n\n  y</code></pre>"
    );
    // A drawing (D932) goes out as an ordinary code block, never as markup.
    assert_eq!(
        html("```svg\n<svg><path/></svg>\n```"),
        "<pre><code class=\"language-svg\">&lt;svg&gt;&lt;path/&gt;&lt;/svg&gt;</code></pre>"
    );
    assert_eq!(html("```\n**x**\n```"), "<pre><code>**x**</code></pre>");
    assert_eq!(html("a\n\n---\nb"), "<p>a</p><hr><p>b</p>");
    // A line of dashes makes no heading of the text above it.
    assert_eq!(html("a\n---"), "<p>a</p><hr>");
    assert_eq!(
        html("| a | b |\n|---|---|\n| 1 | **2** |"),
        "<table><tr><th>a</th><th>b</th></tr>\
         <tr><td>1</td><td><strong>2</strong></td></tr></table>"
    );
}

/// A code block may be closed at the end of its last line, and one with more
/// than a language after its opening fence keeps that as its first line.
#[test]
fn a_code_block_is_read_as_a_chat_reads_it() {
    let code = "<p>a</p><pre><code class=\"language-rust\">fn x() {}</code></pre><p>b</p>";
    assert_eq!(html("a\n```rust\nfn x() {}```\nb"), code);
    assert_eq!(html("a\n```rust\nfn x() {}\n```\nb"), code);
    assert_eq!(
        html("```let x;\nlet y;\n```"),
        "<pre><code>let x;\nlet y;</code></pre>"
    );
    assert_eq!(
        marked("```\na```\n*b*"),
        [
            ("```\na```", Mark::Code),
            ("*b*", Mark::Italic),
            ("*", Mark::Markup),
            ("*", Mark::Markup),
        ]
    );
}

/// A row's cells past the table's columns are kept in its last one.
#[test]
fn a_table_loses_no_cell() {
    assert_eq!(
        html("| a |\n|---|\n| b | c |"),
        "<table><tr><th>a</th></tr><tr><td>b | c |</td></tr></table>"
    );
}

/// The line under a quotation is the answer to it, not a part of it.
#[test]
fn a_quotation_ends_with_its_lines() {
    let quoted = "<blockquote><p>they said<br>so</p></blockquote><p>I say</p>";
    assert_eq!(html("> they said\n> so\nI say"), quoted);
    assert_eq!(html("> they said\n> so\n\nI say"), quoted);
    // Code keeps its lines as they are.
    assert_eq!(
        html("```\n> a\nb\n```"),
        "<pre><code>&gt; a\nb</code></pre>"
    );
}

#[test]
fn links_keep_only_the_targets_kyubi_opens() {
    assert_eq!(
        html("[a \"b\"](https://example.org/?x=1&y=\"2\")"),
        "<a href=\"https://example.org/?x=1&amp;y=&quot;2&quot;\">a &quot;b&quot;</a>"
    );
    assert_eq!(
        html("[a](https://example.org/?x=1&y=2)"),
        "<a href=\"https://example.org/?x=1&amp;y=2\">a</a>"
    );
    assert_eq!(
        html("*a* https://example.org"),
        "<em>a</em> <a href=\"https://example.org\">https://example.org</a>"
    );
    // A target the sanitizer drops stays readable.
    assert_eq!(html("[*a*](javascript:x)"), "[<em>a</em>](javascript:x)");
    assert_eq!(html("[a](notes.txt) *b*"), "[a](notes.txt) <em>b</em>");
    assert_eq!(
        html("![cat](https://example.org/c.png)"),
        "<a href=\"https://example.org/c.png\">cat</a>"
    );
}

#[test]
fn typed_html_is_text() {
    assert_eq!(
        html("x <b onclick=\"y\">z</b> *a*"),
        "x &lt;b onclick=&quot;y&quot;&gt;z&lt;/b&gt; <em>a</em>"
    );
    assert_eq!(
        html("<div>\n**x**\n</div>\n\n*a*"),
        "<p>&lt;div&gt;<br>**x**<br>&lt;/div&gt;</p><p><em>a</em></p>"
    );
}

/// Escapes and entities change the text, so the draft is sent formatted.
#[test]
fn an_escape_is_sent_as_what_it_stands_for() {
    assert_eq!(html(r"\*not italic\*"), "*not italic*");
    assert_eq!(html("&copy; 2026"), "© 2026");
}

/// Nothing of what a draft hides is in its plain `body`.
#[test]
fn a_spoiler_is_hidden_in_the_body_too() {
    let message = sent("He is ||his **father**||!");
    assert_eq!(
        message.html.as_deref(),
        Some("He is <span data-mx-spoiler>his <strong>father</strong></span>!")
    );
    assert_eq!(message.body, "He is [Spoiler]!");
    assert_eq!(sent("||a\nb||").body, "[Spoiler]");
    assert_eq!(sent("`||a||` ||b||").body, "||a|| [Spoiler]");
    // The bars of a code span hide nothing.
    assert_eq!(sent("`||a||`").body, "`||a||`");
    assert_eq!(sent(r"\||a\||").body, r"\||a\||");
}

/// The rest of such a message keeps its lines, quotations, lists and links.
#[test]
fn the_body_beside_a_spoiler_reads_as_the_message() {
    let draft = "# Top\n> they\n> - ||a||\n> - b\nme [x](https://example.org)\n\n3. c\n4. d\n\n\
                 ```\ne\n\nf\n```\n| g | h |\n|---|---|\n| ||i|| | j |";
    assert_eq!(
        sent(draft).body,
        "Top\n> they\n> - [Spoiler]\n> - b\nme x (https://example.org)\n3. c\n4. d\n\
         e\n\nf\ng | h\n[Spoiler] | j"
    );
}

/// A draft too long to be sent twice over goes out as it was typed, and one
/// that hides something does not go out.
#[test]
fn a_draft_too_long_for_formatting() {
    let long = format!("**a** {}", "word ".repeat(MAX_FORMATTED / 8));
    assert_eq!(sent(&long), Outgoing::plain(&long));
    assert_eq!(render(&format!("{long} ||b||")), Err(SpoilerTooLong));
}

/// The colours say what is sent: a draft past a limit has none, whichever
/// limit it is, and a refused one keeps them.
#[test]
fn a_draft_sent_as_typed_has_no_colours() {
    for long in [
        format!("**a** {}", "word ".repeat(MAX_FORMATTED / 8)),
        "**b** ".repeat(1_400),
        format!("{}*x*", "a\n".repeat(2_100)),
        // JSON writes each line end as two bytes.
        format!("*a*\n{}", "abc\n".repeat(MAX_FORMATTED / 9)),
    ] {
        assert_eq!(sent(&long), Outgoing::plain(&long));
        assert_eq!(marks(&long), []);
        let hiding = format!("||b|| {long}");
        assert_eq!(render(&hiding), Err(SpoilerTooLong));
        assert_ne!(marks(&hiding), Vec::new());
    }
}

/// A spoiler that ends in an address is closed by its bars, which are no
/// part of the address.
#[test]
fn a_spoiler_may_end_in_an_address() {
    let link = "<a href=\"https://e.org/x\">https://e.org/x</a>";
    for (draft, body, html) in [
        (
            "||https://e.org/x||",
            "[Spoiler]",
            format!("<span data-mx-spoiler>{link}</span>"),
        ),
        (
            "a ||see https://e.org/x|| b",
            "a [Spoiler] b",
            format!("a <span data-mx-spoiler>see {link}</span> b"),
        ),
        (
            "||https://e.org/x|| and ||two||",
            "[Spoiler] and [Spoiler]",
            format!("<span data-mx-spoiler>{link}</span> and <span data-mx-spoiler>two</span>"),
        ),
        (
            "||https://e.org/x||||https://e.org/x||",
            "[Spoiler][Spoiler]",
            format!("<span data-mx-spoiler>{link}</span><span data-mx-spoiler>{link}</span>"),
        ),
        (
            "||**https://e.org/x**||",
            "[Spoiler]",
            format!("<span data-mx-spoiler><strong>{link}</strong></span>"),
        ),
    ] {
        assert_eq!(
            sent(draft),
            Outgoing {
                body: body.to_owned(),
                html: Some(html),
            },
            "{draft:?}"
        );
    }
    for draft in ["||www.e.org||", "||me@e.org||", "||www.e.org/a?b||"] {
        assert_eq!(sent(draft).body, "[Spoiler]", "{draft:?}");
    }
    assert_eq!(
        marked("é ||https://e.org|| *b*"),
        [
            ("||https://e.org||", Mark::Spoiler),
            ("||", Mark::Markup),
            ("||", Mark::Markup),
            ("https://e.org", Mark::Link),
            ("*b*", Mark::Italic),
            ("*", Mark::Markup),
            ("*", Mark::Markup),
        ]
    );
    // Bars in an address in parentheses or in code are a part of it.
    assert_eq!(
        html("[a](https://e.org/a||b) `https://e.org/a||b`"),
        "<a href=\"https://e.org/a||b\">a</a> <code>https://e.org/a||b</code>"
    );
    // And the ones that hide nothing are sent as typed.
    assert_eq!(sent("https://e.org/a||b").body, "https://e.org/a||b");
}

/// What looks like an address in angle brackets and is none is text, and
/// keeps its brackets.
#[test]
fn a_path_in_angle_brackets_is_text() {
    for draft in [
        "Option<io::Error> is returned",
        "Result<http::Error>",
        "<secret:thing>",
    ] {
        assert_eq!(sent(draft), Outgoing::plain(draft));
        assert_eq!(marks(draft), []);
    }
    assert_eq!(
        html("a Vec<foo::Bar> *b*"),
        "a Vec&lt;foo::Bar&gt; <em>b</em>"
    );
    assert_eq!(
        html("<https://e.org> *b*"),
        "<a href=\"https://e.org\">https://e.org</a> <em>b</em>"
    );
    // A dropped target is no link, and is not coloured as one.
    assert_eq!(marks("[a](notes.txt)"), []);
}

/// No line defines a link for another to name.
#[test]
fn nothing_defines_a_link_by_reference() {
    let draft = "see [x][1] and [1]\n\n[1]: https://e.org\n[2]: https://e.org 'title'";
    assert_eq!(sent(draft), Outgoing::plain(draft));
    assert_eq!(
        html("[a\\]b]\n\n[a\\]b]: https://e.org"),
        "<p>[a]b]</p><p>[a]b]: <a href=\"https://e.org\">https://e.org</a></p>"
    );
    assert_eq!(
        html("[1] *a*\n\n[1]: javascript:x"),
        "<p>[1] <em>a</em></p><p>[1]: javascript:x</p>"
    );
}

/// Nothing is put into a code block or typed HTML, wherever it starts.
#[test]
fn code_in_a_list_keeps_its_lines() {
    assert_eq!(
        html("- ```\n  > a\n  b\n  ```"),
        "<ul><li><pre><code>&gt; a\nb</code></pre></li></ul>"
    );
    assert_eq!(
        html("<pre>\n> a\nb\n</pre>\n\n*c*"),
        "<p>&lt;pre&gt;<br>&gt; a<br>b<br>&lt;/pre&gt;</p><p><em>c</em></p>"
    );
    assert_eq!(
        html("- ```\n  a\nb ```\n*c*"),
        "<ul><li><pre><code>a</code></pre></li></ul><p>b ```<br><em>c</em></p>"
    );
}

/// Blocks nested deeper than the sanitizer keeps still stand apart.
#[test]
fn text_nested_too_deep_stays_apart() {
    let list: Vec<String> = (0..20)
        .map(|n| format!("{}- item{n}\n", "  ".repeat(n)))
        .collect();
    let html = html(&list.concat());
    for n in 0..19 {
        assert!(!html.contains(&format!("item{n}item")), "{html}");
    }
    let quoted = "> ".repeat(33);
    let body = sent(&format!("{quoted}alpha ||x||\n{quoted}\n{quoted}beta")).body;
    assert!(body.contains("alpha [Spoiler]\n"), "{body}");
}

/// Deep nesting costs no stack, and stays within what the sanitizer keeps.
#[test]
fn deep_nesting_is_flattened() {
    let _sent = sent(&format!("{}a", "> ".repeat(5_000)));
    let html = html(&format!("{}a", "> ".repeat(100)));
    assert!(html.matches("<blockquote>").count() <= 32, "{html}");
    let _marks = marks(&format!("{}a", "*_".repeat(5_000)));
}

/// The marks of a draft, as the text each covers.
fn marked(draft: &str) -> Vec<(&str, Mark)> {
    marks(draft)
        .into_iter()
        .map(|(range, mark)| (draft.get(range).expect("a mark is text"), mark))
        .collect()
}

#[test]
fn marks_stand_at_their_text() {
    assert_eq!(
        marked("é **bü *c*** `d`"),
        [
            ("**bü *c***", Mark::Bold),
            ("**", Mark::Markup),
            ("**", Mark::Markup),
            ("*c*", Mark::Italic),
            ("*", Mark::Markup),
            ("*", Mark::Markup),
            ("`d`", Mark::Code),
            ("`", Mark::Markup),
            ("`", Mark::Markup),
        ]
    );
    assert_eq!(
        marked("||a||\n-# b"),
        [
            ("||a||", Mark::Spoiler),
            ("||", Mark::Markup),
            ("||", Mark::Markup),
            ("-# b", Mark::Small),
            ("-# ", Mark::Markup),
        ]
    );
    assert_eq!(
        marked("[x](https://example.org)"),
        [
            ("[x](https://example.org)", Mark::Link),
            ("[", Mark::Markup),
            ("](https://example.org)", Mark::Markup),
        ]
    );
    assert_eq!(marked("nothing here"), []);
}

/// The blank line the parser is given after a quotation moves no mark.
#[test]
fn marks_after_a_quotation_stand_at_their_text() {
    for end in ["\n", "\r\n", "\r"] {
        let draft = format!("> a{end}b **c**{end}> d{end}*e*");
        assert_eq!(
            marked(&draft)
                .into_iter()
                .filter(|(_, mark)| *mark != Mark::Markup)
                .collect::<Vec<_>>(),
            [
                ("> a", Mark::Quote),
                ("**c**", Mark::Bold),
                ("> d", Mark::Quote),
                ("*e*", Mark::Italic),
            ],
            "{end:?}"
        );
    }
}

/// Drafts of markup and words, no two words the same, so that where each
/// ended up can be told.
fn drafts() -> impl Strategy<Value = String> {
    let markup = prop::sample::select(vec![
        "*",
        "**",
        "_",
        "__",
        "~~",
        "`",
        "```",
        "```\n",
        "||",
        "|",
        "|---|\n",
        "-# ",
        "# ",
        "> ",
        "- ",
        "1. ",
        "[",
        "](",
        "](https://example.org)",
        "!",
        ")",
        "<",
        "<b>",
        "<div>\n",
        "\\",
        "&",
        "&amp;",
        "---",
        " ",
        " ",
        "    ",
        "\n",
        "\n",
        "\n\n",
        "\r\n",
        "\t",
        "é",
        "🦊",
        "https://example.org/a_b",
        "https://example.org/",
        "www.example.org/",
        "<io::",
        "<https://example.org/",
        ">",
        "[1]",
        "[1]: ",
    ]);
    let piece = prop_oneof![markup.prop_map(Some), Just(None)];
    prop::collection::vec(piece, 0..40).prop_map(|pieces| {
        pieces
            .into_iter()
            .enumerate()
            .map(|(n, piece)| piece.map_or_else(|| format!("w{n}x"), str::to_owned))
            .collect()
    })
}

/// The words of [`drafts`] in a text.
fn words(text: &str) -> Vec<&str> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .flat_map(|run| run.split_inclusive('x'))
        .filter(|word| {
            word.strip_prefix('w')
                .and_then(|word| word.strip_suffix('x'))
                .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4_000))]

    /// What is inside a spoiler of the `formatted_body` is nowhere in the
    /// `body`.
    #[test]
    fn a_body_never_holds_what_a_spoiler_hides(draft in drafts()) {
        let message = sent(&draft);
        let Some(html) = message.html else {
            prop_assert_eq!(&message.body, &draft);
            return Ok(());
        };
        let mut depth = 0usize;
        let mut hidden = Vec::new();
        for part in html.split_inclusive("span>").flat_map(|p| p.split("<span data-mx-spoiler>").enumerate()) {
            let (n, part) = part;
            depth += usize::from(n > 0);
            if depth > 0 {
                hidden.extend(words(part));
            }
            if part.ends_with("</span>") {
                depth -= 1;
            }
        }
        prop_assert_eq!(depth, 0, "{}", html);
        let body = words(&message.body);
        if html.contains("data-mx-spoiler") {
            for word in &hidden {
                prop_assert!(!body.contains(word), "{} shows {}", message.body, word);
            }
        } else {
            prop_assert_eq!(&message.body, &draft);
        }
    }

    /// No word of a draft is lost on the way to the `formatted_body`.
    #[test]
    fn a_formatted_body_holds_every_word(draft in drafts()) {
        if let Some(html) = sent(&draft).html {
            let kept = words(&html);
            for word in words(&draft) {
                prop_assert!(kept.contains(&word), "{:?} lost {} in {}", draft, word, html);
            }
        }
    }

    /// A word between two bars on one line, with nothing around it that the
    /// bars could belong to instead, is hidden whatever stands beside it.
    #[test]
    fn a_word_between_bars_is_hidden(
        before in "([a-z][a-z ]{0,6})?",
        hidden in "(https://e\\.org/|www\\.e\\.org/|<io::|\\*\\*|[a-z]{1,4} )?secret(\\*\\*|>|/|\\?|\\.|=)?",
        after in "( [a-z]{1,4}| https://e\\.org/| \\|\\|b\\|\\||\n[a-z]{1,4})?",
    ) {
        let message = sent(&format!("{before} ||{hidden}||{after}"));
        prop_assert!(!message.body.contains("secret"), "{}", message.body);
        prop_assert!(message.body.contains("[Spoiler]"), "{}", message.body);
    }

    /// Every mark covers whole characters of the draft.
    #[test]
    fn every_mark_covers_text(draft in drafts()) {
        for (range, _) in marks(&draft) {
            prop_assert!(draft.get(range).is_some_and(|text| !text.is_empty()));
        }
    }
}

const CAROL: &str = "https://matrix.to/#/@carol:example.org";

/// `draft` without its `{` and `}`, and a mention where each pair stood;
/// `@room` has no link.
fn mentioning(draft: &str) -> (String, Vec<Named>) {
    let mut text = String::new();
    let mut named = Vec::new();
    let mut start = 0;
    for c in draft.chars() {
        match c {
            '{' => start = text.len(),
            '}' => {
                let range = start..text.len();
                let href = (text.get(range.clone()) != Some("@room")).then(|| CAROL.to_owned());
                named.push(Named { range, href });
            }
            c => text.push(c),
        }
    }
    (text, named)
}

fn sent_with(draft: &str) -> Outgoing {
    let (text, named) = mentioning(draft);
    render_with(&text, &named).expect("the draft is short")
}

#[test]
fn a_mention_goes_out_as_a_link() {
    let carol = |name: &str| format!("<a href=\"{CAROL}\">{name}</a>");
    let sent = sent_with("hi {@Carol}, 2 * 3");
    assert_eq!(sent.body, "hi @Carol, 2 * 3");
    assert_eq!(sent.html, Some(format!("hi {}, 2 * 3", carol("@Carol"))));
    // Around it Markdown is read, and in it is not.
    assert_eq!(
        sent_with("**{@*Ca*_rol_}** and {@<b>}").html,
        Some(format!(
            "<strong>{}</strong> and {}",
            carol("@*Ca*_rol_"),
            carol("@&lt;b&gt;")
        ))
    );
    assert_eq!(
        sent_with("{@Carol}\n{@Carol}").html,
        Some(format!("{0}<br>{0}", carol("@Carol")))
    );
}

/// The room has no link, so a message that mentions it alone stays plain.
#[test]
fn the_whole_room_is_text() {
    assert_eq!(sent_with("hi {@room}"), Outgoing::plain("hi @room"));
    assert_eq!(
        sent_with("*hi* {@room}").html.as_deref(),
        Some("<em>hi</em> @room")
    );
}

/// In code, in a link and in an address a mention is its text.
#[test]
fn a_mention_makes_no_link_where_none_may_stand() {
    for (draft, html) in [
        ("`{@Carol}`", "<code>@Carol</code>"),
        ("```\n{@Carol}\n```", "<pre><code>@Carol</code></pre>"),
        (
            "[to {@Carol}](https://example.org/)",
            "<a href=\"https://example.org/\">to @Carol</a>",
        ),
        (
            "*see* https://example.org/{@Carol}",
            "<em>see</em> <a href=\"https://example.org/@Carol\">https://example.org/@Carol</a>",
        ),
    ] {
        assert_eq!(sent_with(draft).html.as_deref(), Some(html), "{draft}");
    }
}

#[test]
fn a_hidden_text_leaves_the_mentions_beside_it_in_the_body() {
    let sent = sent_with("{@Carol} ||{@Carol} did it||");
    assert_eq!(sent.body, "@Carol [Spoiler]");
    assert!(
        sent.html
            .is_some_and(|html| html.matches(CAROL).count() == 2)
    );
}

const CAT: &str = "mxc://example.org/cat";

/// `draft` as sent, with `:cat:` in it wherever it stands a custom emoji.
fn sent_with_cat(draft: &str) -> Outgoing {
    let named = draft.match_indices(":cat:").map(|(at, cat)| Named {
        range: at..at + cat.len(),
        href: Some(CAT.to_owned()),
    });
    render_with(draft, &named.collect::<Vec<_>>()).expect("the draft is short")
}

/// A custom emoji goes out as the picture the specification gives, and by
/// its name in the plain text and where no picture may stand (D512).
#[test]
fn a_custom_emoji_goes_out_as_its_picture() {
    let cat =
        format!("<img data-mx-emoticon src=\"{CAT}\" alt=\":cat:\" title=\":cat:\" height=\"32\">");
    for (draft, html) in [
        (":cat:", cat.clone()),
        ("a :cat: b", format!("a {cat} b")),
        ("**:cat:**:cat:", format!("<strong>{cat}</strong>{cat}")),
        ("`:cat:`", "<code>:cat:</code>".to_owned()),
    ] {
        let sent = sent_with_cat(draft);
        assert_eq!(sent.body, draft);
        assert_eq!(sent.html, Some(html), "{draft}");
    }
    let hidden = sent_with_cat(":cat: ||:cat: did it||");
    assert_eq!(hidden.body, ":cat: [Spoiler]");
    // An address the homeserver could not have given is text.
    let named = [Named {
        range: 0..5,
        href: Some("mxc://".to_owned()),
    }];
    let sent = render_with(":cat:", &named).expect("short");
    assert!(sent.html.is_none_or(|html| !html.contains("<img")));
}

/// What stands for a received custom emoji: its title, or else its alt, as
/// one short line between colons; nothing for any other image.
#[test]
fn a_custom_emoji_is_named_by_its_title_or_alt() {
    let text = |html: &str| match crate::html::tokens(html).first() {
        Some(HtmlToken::Open { attrs, .. }) => emoji_text(attrs),
        _ => None,
    };
    for (html, name) in [
        ("<img data-mx-emoticon title=':cat:' alt='dog'>", ":cat:"),
        ("<img data-mx-emoticon='' title=' ' alt='dog'>", ":dog:"),
        ("<img DATA-MX-EMOTICON title='a\n b'>", ":a b:"),
        ("<img data-mx-emoticon>", NO_NAME),
    ] {
        assert_eq!(text(html).as_deref(), Some(name), "{html}");
    }
    assert_eq!(text("<img title='cat' alt='cat'>"), None);
    let long = format!("<img data-mx-emoticon title='{}'>", "a".repeat(5000));
    assert_eq!(text(&long).map(|t| t.chars().count()), Some(102));
}

/// Without Markdown a mention is still a link, and the rest is text.
#[test]
fn a_typed_message_links_its_mentions_alone() {
    let (text, named) = mentioning("**a** {@Carol}\n<b>");
    assert_eq!(
        typed_with(&text, &named),
        Outgoing {
            body: text.clone(),
            html: Some(format!("**a** <a href=\"{CAROL}\">@Carol</a><br>&lt;b&gt;")),
        }
    );
    assert_eq!(typed_with("**a**", &[]), Outgoing::plain("**a**"));
    let long = format!("@Carol {}", "word ".repeat(20_000));
    let named = [Named {
        range: 0..6,
        href: Some(CAROL.to_owned()),
    }];
    assert_eq!(typed_with(&long, &named), Outgoing::plain(&long));
}

#[test]
fn the_marks_stand_around_a_mention() {
    let (text, named) = mentioning("a {@Carol} **b {@Carol}** *c*");
    assert_eq!(text, "a @Carol **b @Carol** *c*");
    let marks = marks_with(&text, &named);
    assert!(marks.contains(&(9..21, Mark::Bold)), "{marks:?}");
    assert!(marks.contains(&(19..21, Mark::Markup)), "{marks:?}");
    assert!(marks.contains(&(22..25, Mark::Italic)), "{marks:?}");
}

/// Mentions that are not in the draft, or not in order, are text.
#[test]
fn a_mention_out_of_place_is_text() {
    let named = |range| Named {
        range,
        href: Some(CAROL.to_owned()),
    };
    for mentions in [
        vec![named(3..99)],
        vec![named(2..2)],
        vec![named(1..2), named(0..1)],
        vec![named(0..4), named(2..6)],
    ] {
        let sent = render_with("abcdef", &mentions).expect("short");
        assert_eq!(sent.body, "abcdef");
        let links = sent.html.map_or(0, |html| html.matches("<a ").count());
        assert!(links <= 1, "{mentions:?}");
    }
}

proptest! {
    /// Whatever stands around and in a mention, the message holds its text
    /// and every mark is a stretch of the draft.
    #[test]
    fn a_mention_leaves_the_message_whole(
        before in "[a *_`|>\\[\n\u{f0000}]{0,12}",
        name in "@[a *_`|<é]{1,8}",
        after in "[a *_`|>\\]\n]{0,12}",
    ) {
        let text = format!("{before}{name}{after}");
        let named = [Named {
            range: before.len()..before.len() + name.len(),
            href: Some(CAROL.to_owned()),
        }];
        if let Ok(sent) = render_with(&text, &named) {
            let hidden = sent.body.contains("[Spoiler]");
            prop_assert!(hidden || sent.body == text);
            let html = sent.html.unwrap_or_default().replace("&lt;", "<");
            prop_assert!(html.contains(&name) || html.is_empty() || name.contains("  "));
        }
        for (range, _) in marks_with(&text, &named) {
            prop_assert!(text.get(range).is_some_and(|t| !t.is_empty()));
        }
    }
}

/// `/spoiler` hides the whole message, which is no Markdown: with what it is
/// about in the HTML and in the plain text, where nothing hidden stands.
#[test]
fn a_hidden_message_tells_its_reason_alone() {
    let sent = hidden_with("the *butler*\ndid <it>", &[], "a \"book\"").expect("short");
    assert_eq!(sent.body, "[Spoiler for a \"book\"]");
    let html = sent.html.expect("formatted");
    assert_eq!(
        html,
        "<span data-mx-spoiler=\"a &quot;book&quot;\">the *butler*<br>did &lt;it&gt;</span>"
    );
    let sent = hidden_with("the end", &[], "").expect("short");
    assert_eq!(sent.body, "[Spoiler]");
    assert_eq!(
        sent.html.as_deref(),
        Some("<span data-mx-spoiler>the end</span>")
    );
    // Its mention is hidden with it.
    let (text, named) = mentioning("by {@Carol}");
    let sent = hidden_with(&text, &named, "").expect("short");
    assert_eq!(sent.body, "[Spoiler]");
    assert!(sent.html.expect("formatted").contains("@Carol</a>"));
    // What cannot go out hidden does not go out.
    for text in ["a".repeat(80_000), " \n ".to_owned()] {
        assert_eq!(hidden_with(&text, &[], ""), Err(SpoilerTooLong));
    }
}

/// A link to something in Kyubi goes out as the text it was typed as (D710):
/// another client may drop a target of a scheme it does not know, and with
/// it the address.
#[test]
fn a_link_into_kyubi_keeps_its_address() {
    for draft in [
        "try kyubi://settings/appearance.colours.theme",
        "try <kyubi://settings/appearance.colours.theme>",
        "try [this](kyubi://settings/appearance.colours.theme)",
        "**try** [this](kyubi://settings/appearance.colours.theme)",
    ] {
        let message = sent(draft);
        assert!(
            message
                .body
                .contains("kyubi://settings/appearance.colours.theme")
        );
        if let Some(html) = &message.html {
            assert!(!html.contains("<a"), "{html}");
            assert!(
                html.contains("kyubi://settings/appearance.colours.theme"),
                "{html}"
            );
        }
    }
}
