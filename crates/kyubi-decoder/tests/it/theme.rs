// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Drawings in the reader's colours (D933), and what the process says of a
//! drawing's file (D932).

use kyubi_decoder::{Drawing, Palette, Rgb, Says};

const LIGHT: Palette = Palette {
    dark: false,
    text: [10, 11, 12],
    canvas: [250, 251, 252],
    gray_text: [100, 101, 102],
    link: [1, 2, 200],
    accent: [200, 80, 1],
    accent_text: [254, 253, 252],
    button: [230, 231, 232],
    border: [180, 181, 182],
    mark: [255, 240, 100],
};

const DARK: Palette = Palette {
    dark: true,
    text: [240, 241, 242],
    canvas: [20, 21, 22],
    gray_text: [150, 151, 152],
    link: [120, 170, 255],
    accent: [255, 160, 90],
    accent_text: [5, 6, 7],
    button: [50, 51, 52],
    border: [90, 91, 92],
    mark: [90, 80, 10],
};

const RED: Rgb = [255, 0, 0];
const BLUE: Rgb = [0, 0, 255];
const BLACK: Rgb = [0; 3];

#[expect(clippy::disallowed_methods, reason = "the test made the file")]
fn draw(palette: &Palette, file: &str) -> Drawing {
    kyubi_decoder::draw(40, palette, file.as_bytes()).expect("it is drawn")
}

#[expect(clippy::disallowed_methods, reason = "the test made the file")]
fn draw_large(palette: &Palette, file: &str) -> Drawing {
    kyubi_decoder::draw(600, palette, file.as_bytes()).expect("it is drawn")
}

/// A square that is filled by what `inside` says of the shape in it.
fn svg(root: &str, inside: &str) -> String {
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\" {root}>{inside}</svg>")
}

fn filled(value: &str) -> String {
    svg("", &format!("<path d=\"M0 0H10V10H0Z\" fill=\"{value}\"/>"))
}

/// The colour in the middle, or `None` where nothing is drawn.
fn middle(drawing: &Drawing) -> Option<Rgb> {
    let [red, green, blue, alpha] = drawing.image.get_pixel(20, 20).0;
    (alpha == 255).then_some([red, green, blue])
}

fn shows(file: &str) -> (Option<Rgb>, Option<Rgb>, bool) {
    let [light, dark] = [&LIGHT, &DARK].map(|palette| draw(palette, file));
    assert_eq!(light.says.follows_theme, dark.says.follows_theme, "{file}");
    (middle(&light), middle(&dark), light.says.follows_theme)
}

#[test]
fn a_name_of_the_theme_is_its_colour() {
    for (name, light, dark) in [
        ("currentColor", LIGHT.text, DARK.text),
        ("CanvasText", LIGHT.text, DARK.text),
        ("buttontext", LIGHT.text, DARK.text),
        ("Canvas", LIGHT.canvas, DARK.canvas),
        ("GrayText", LIGHT.gray_text, DARK.gray_text),
        ("LINKTEXT", LIGHT.link, DARK.link),
        ("AccentColor", LIGHT.accent, DARK.accent),
        ("Highlight", LIGHT.accent, DARK.accent),
        ("AccentColorText", LIGHT.accent_text, DARK.accent_text),
        ("ButtonFace", LIGHT.button, DARK.button),
        ("ButtonBorder", LIGHT.border, DARK.border),
        ("Mark", LIGHT.mark, DARK.mark),
        ("light-dark(red, blue)", RED, BLUE),
        (
            "light-dark(rgb(255, 0, 0), var(--dark, #0000ff))",
            RED,
            BLUE,
        ),
        (
            "light-dark(Canvas, light-dark(red, blue))",
            LIGHT.canvas,
            BLUE,
        ),
        (" Light-Dark( red ,blue ) ", RED, BLUE),
    ] {
        assert_eq!(
            shows(&filled(name)),
            (Some(light), Some(dark), true),
            "{name}"
        );
    }
}

/// What names nothing of the theme's looks the same in every one.
#[test]
fn any_other_colour_stays() {
    for (value, colour) in [
        ("red", RED),
        ("#00f", BLUE),
        ("rgb(0, 0, 255)", BLUE),
        ("var(--line, red)", RED),
        ("var(--line, var(--other, rgb(0, 0, 255)))", BLUE),
        ("url(#Canvas) blue", BLUE),
        ("CanvasTextile", BLACK),
    ] {
        assert_eq!(
            shows(&filled(value)),
            (Some(colour), Some(colour), false),
            "{value}"
        );
    }
}

/// The places that hold colours, and those that only look as if.
#[test]
fn colours_are_filled_in_where_they_stand() {
    let shape = "<path class=\"a Mark\" d=\"M0 0H10V10H0Z\"/>";
    let styled = |sheet: &str| svg("", &format!("<style>{sheet}</style>{shape}"));
    for (file, light, dark) in [
        (
            svg(
                "",
                "<path d=\"M0 0H10V10H0Z\" style=\"font-family: &quot;a;b&quot;; fill: CanvasText\"/>",
            ),
            LIGHT.text,
            DARK.text,
        ),
        (
            styled(".Mark { stroke: none; fill: Canvas }"),
            LIGHT.canvas,
            DARK.canvas,
        ),
        (
            styled("/* a { */ .a{fill:light-dark(red,blue)!important}"),
            RED,
            BLUE,
        ),
        (
            styled("<![CDATA[ g > .a, .a { fill: LinkText } ]]>"),
            LIGHT.link,
            DARK.link,
        ),
        (
            styled(
                ".a { fill: red } @media (prefers-color-scheme: dark) { b { fill: red } .a { fill: blue } }",
            ),
            RED,
            BLUE,
        ),
        (
            styled(
                "<![CDATA[@media screen and (prefers-color-scheme:light) { .a { fill: red } } \
                 @media (prefers-color-scheme:dark){.a{fill:blue}}]]>",
            ),
            RED,
            BLUE,
        ),
        (
            styled(
                "@media print { .a { fill: Mark } } .a { fill: Canvas } \
                 @media print and (prefers-color-scheme: dark) { .a { fill: red } }",
            ),
            LIGHT.canvas,
            DARK.canvas,
        ),
        (
            svg(
                "color=\"red\"",
                "<path d=\"M0 0H10V10H0Z\" fill=\"Canvas\"/><path d=\"M0 0H10V10H0Z\" fill=\"currentColor\"/>",
            ),
            RED,
            RED,
        ),
    ] {
        assert_eq!(shows(&file), (Some(light), Some(dark), true), "{file}");
    }
    // A name in a selector, in a text or in another property is none.
    for file in [
        styled(".Mark { font-family: Canvas; fill: red }"),
        svg(
            "id=\"Canvas\"",
            "<title>CanvasText</title><path d=\"M0 0H10V10H0Z\" fill=\"red\"/>",
        ),
    ] {
        assert_eq!(shows(&file), (Some(RED), Some(RED), false), "{file}");
    }
}

/// A drawing whose `currentColor` is a colour of its own does not follow the
/// theme, and nor is anything of the theme's drawn in it.
#[test]
fn current_color_can_be_the_files_own() {
    let shape = "<path d=\"M0 0H10V10H0Z\" fill=\"currentColor\"/>";
    for file in [
        svg("color=\"blue\"", shape),
        svg("style=\"color: blue\"", shape),
        svg("", &format!("<style>svg{{color:blue}}</style>{shape}")),
    ] {
        assert_eq!(shows(&file), (Some(BLUE), Some(BLUE), false), "{file}");
    }
    // Beside a colour elsewhere it is black, on the ground it was made for.
    let mixed = svg("", &format!("<g color=\"red\"/>{shape}"));
    assert_eq!(shows(&mixed), (Some(BLACK), Some(BLACK), false));
}

/// The ground that the file asks for behind all of it, as Mermaid writes it.
#[test]
fn a_ground_of_its_own_is_drawn() {
    for (style, light, dark, follows) in [
        ("max-width: 9px; background-color: red;", RED, RED, false),
        ("background: #0000ff", BLUE, BLUE, false),
        ("background: Canvas", LIGHT.canvas, DARK.canvas, true),
    ] {
        let file = svg(&format!("style=\"{style}\""), "");
        assert_eq!(shows(&file), (Some(light), Some(dark), follows), "{style}");
    }
    for style in [
        "background: transparent",
        "background: none",
        "background: url(#a)",
        "background: no colour",
        "background-colour: red",
    ] {
        let file = svg(&format!("style=\"{style}\""), "");
        assert_eq!(shows(&file), (None, None, false), "{style}");
    }
}

#[test]
fn the_process_says_what_the_file_says_of_its_size_and_text() {
    let says = |file: &str| draw(&LIGHT, file).says;
    let named = |own_side, missing_text| Says {
        own_side,
        follows_theme: false,
        missing_text,
    };
    let html = "<foreignObject width=\"9\" height=\"9\"><p xmlns=\"http://www.w3.org/1999/xhtml\" \
                style=\"color: red\">Fox</p></foreignObject>";
    assert_eq!(says(&svg("", "")), named(10, false));
    assert_eq!(
        says(&svg("width=\"24\" height=\"300.4\"", "")),
        named(300, false)
    );
    assert_eq!(says(&svg("width=\"100%\"", html)), named(10, true));
    assert_eq!(says(&svg("width=\"1e30\"", "")).own_side, u32::MAX);
    let instead = format!("<switch>{html}<text>Fox</text></switch>");
    assert_eq!(says(&svg("", &instead)), named(10, false));
    let empty = "<foreignObject width=\"9\" height=\"9\"> </foreignObject>";
    assert_eq!(says(&svg("", empty)), named(10, false));
}

/// What Mermaid 12.4.1 writes of a small flowchart, as
/// docs/for-bot-authors.md advises it: with its labels as text, and the dark
/// theme's style sheet added for readers with a dark theme.
#[test]
fn a_flowchart_of_mermaid_is_read_in_either_theme() {
    let file = include_str!("../samples/mermaid-flowchart.svg");
    let [light, dark] = [&LIGHT, &DARK].map(|palette| draw_large(palette, file));
    let says = |drawing: &Drawing| (drawing.says.follows_theme, drawing.says.missing_text);
    assert_eq!([says(&light), says(&dark)], [(true, false); 2]);
    // Its boxes are filled light or dark, and the words in them stand out.
    for (drawing, fill) in [(&light, [236, 236, 255]), (&dark, [31, 32, 32])] {
        let pixels = || drawing.image.pixels().map(|pixel| pixel.0);
        let [red, green, blue] = fill;
        assert!(pixels().filter(|p| *p == [red, green, blue, 255]).count() > 5000);
        let bright = |[red, ..]: [u8; 4]| red > 128;
        let apart = pixels().filter(|p| p[3] == 255 && bright(*p) != (red > 128));
        assert!(apart.count() > 300);
    }
}

/// By default Mermaid writes labels as web pages, which are not drawn.
#[test]
fn a_flowchart_with_labels_as_pages_says_that_text_is_missing() {
    let file = include_str!("../samples/mermaid-flowchart-html-labels.svg");
    assert!(draw_large(&LIGHT, file).says.missing_text);
}

/// Text that no rule fits is left alone, and none of it takes long.
#[test]
fn a_broken_or_deep_value_ends() {
    let deep = |inner: &str| format!("{}{inner}{}", "light-dark(".repeat(9000), ")".repeat(9000));
    for value in [
        deep("red"),
        "var(".repeat(9000),
        "light-dark(red,".repeat(9000),
        "url(".repeat(9000),
        "/*".repeat(9000),
        "'".repeat(9001),
        "é#,)(;".repeat(9000),
    ] {
        let style = format!("fill:{value}");
        let from = std::time::Instant::now();
        draw(&DARK, &filled(&value));
        let file = |sheet: &str| {
            svg(
                &format!("style=\"{style}\""),
                &format!("<style>{sheet}</style>"),
            )
        };
        for sheet in [
            format!(".a{{{style}"),
            format!("@media (prefers-color-scheme: dark) {{ .a {{ {style} }}"),
            format!("{style}}}}}{{{{{style}"),
        ] {
            draw(&DARK, &file(&sheet));
        }
        let took = from.elapsed();
        assert!(took < std::time::Duration::from_secs(5), "{took:?}");
    }
}
