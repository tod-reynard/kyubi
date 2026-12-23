// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How an identifier's characters are drawn (component 48, IE-1 to IE-6),
//! from the sentences of
//! [D124 and D130](../../../../docs/architecture.md#decision-records) and not
//! from the specification functions: printable ASCII (`U+0020` to `U+007E`)
//! as it is, and every other character as `U+` and its code point in
//! uppercase hexadecimal of at least four digits.

use kyubi_core::id_escape::escape_identifier;
use proptest::prelude::*;

/// The pieces by the standard library: what is drawn, whether it is an
/// escape, and what it stands for.
fn wanted(id: &str) -> Vec<(String, bool, String)> {
    let mut pieces: Vec<(String, bool, String)> = Vec::new();
    for c in id.chars() {
        if c == ' ' || c.is_ascii_graphic() {
            if let Some((drawn, false, original)) = pieces.last_mut() {
                drawn.push(c);
                original.push(c);
            } else {
                pieces.push((c.to_string(), false, c.to_string()));
            }
        } else {
            let drawn = format!("U+{:04X}", u32::from(c));
            pieces.push((drawn, true, c.to_string()));
        }
    }
    pieces
}

fn check(id: &str) {
    let pieces: Vec<(String, bool, String)> = escape_identifier(id)
        .into_iter()
        .map(|p| (p.drawn, p.escaped, p.original))
        .collect();
    assert_eq!(pieces, wanted(id), "of {id:?}");
    // What is drawn, with the escapes' style, tells the identifier.
    let read: String = pieces
        .iter()
        .map(|(drawn, escaped, _)| {
            let code = drawn.strip_prefix("U+").filter(|_| *escaped);
            code.map_or_else(
                || drawn.clone(),
                |hex| {
                    let code = u32::from_str_radix(hex, 16).expect("hexadecimal digits");
                    char::from_u32(code).expect("a character").to_string()
                },
            )
        })
        .collect();
    assert_eq!(read, id);
    assert!(
        pieces
            .iter()
            .all(|(drawn, ..)| drawn.bytes().all(|b| (0x20..=0x7e).contains(&b)))
    );
}

#[test]
fn the_designs_examples() {
    let drawn =
        |id: &str| -> String { escape_identifier(id).into_iter().map(|p| p.drawn).collect() };
    assert_eq!(drawn("#r\u{43e}\u{43e}m:server"), "#rU+043EU+043Em:server");
    assert_eq!(drawn("\u{1f600}"), "U+1F600");
    assert_eq!(drawn("a\tb\u{7f}"), "aU+0009bU+007F");
    assert_eq!(drawn("@a b\\:c.org"), "@a b\\:c.org");
    // The same text drawn, and not the same identifier: the style differs.
    assert_eq!(drawn("U+043E"), drawn("\u{43e}"));
    assert!(!escape_identifier("U+043E")[0].escaped);
    assert!(escape_identifier("\u{43e}")[0].escaped);
    assert!(escape_identifier("").is_empty());
}

/// Every character up to `U+2FFF`, and those round each change of width,
/// alone, doubled and between printable ones.
#[test]
fn every_edge_of_the_ranges() {
    let edges = [
        0xd7ff, 0xe000, 0xfffd, 0xffff, 0x1_0000, 0x1_0001, 0xf_ffff, 0x10_0000, 0x10_ffff,
    ];
    for code in (0..0x3000).chain(edges) {
        let c = char::from_u32(code).expect("no surrogate is listed");
        for id in [
            format!("{c}"),
            format!("{c}{c}"),
            format!("a{c}~"),
            format!("{c} {c}"),
        ] {
            check(&id);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2_000, .. ProptestConfig::default() })]

    #[test]
    fn mixed_scripts_and_controls(
        id in proptest::collection::vec(
            prop_oneof![
                4 => proptest::char::range(' ', '~'),
                1 => proptest::char::range('\0', '\u{9f}'),
                1 => proptest::char::range('\u{400}', '\u{4ff}'),
                1 => any::<char>(),
            ],
            0..40,
        ),
    ) {
        check(&id.into_iter().collect::<String>());
    }
}
