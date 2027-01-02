// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The links that somebody typed as plain text: web addresses (D266), links
//! to something in Kyubi (D710), and `matrix:` URIs, user IDs and room
//! aliases (D269).
//!
//! Where one stands and where it leads is the core's
//! (`kyubi_core::message_text`, MT-1 to MT-16, and `kyubi_core::app_link`,
//! KL-5 to KL-7). This gives the core the
//! text's code points and turns its places, which count characters, into
//! byte ranges of the same text. A timeline draws the stretches as links and
//! a composer colours them; nothing here opens or fetches one.

use std::ops::Range;

use kyubi_core::app_link::app_links;
use kyubi_core::message_text::{addresses, matrix_names, name_target};

/// A stretch of a text that is a link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedLink {
    /// Its bytes in the text.
    pub range: Range<usize>,
    /// Where it leads: the stretch itself, or the `matrix.to` link of the
    /// user or the room it names.
    pub href: String,
}

/// The links typed in `text`, in its order and apart from each other.
#[must_use]
pub fn typed_links(text: &str) -> Vec<TypedLink> {
    // Every form holds one, and most messages hold none.
    if !text.contains(':') {
        return Vec::new();
    }
    let codes: Vec<u32> = text.chars().map(u32::from).collect();
    let mut itself = addresses(&codes);
    let apps = app_links(&codes, &itself);
    itself.extend(apps);
    let names = matrix_names(&codes, &itself);
    let starts: Vec<usize> = text
        .char_indices()
        .map(|(at, _)| at)
        .chain([text.len()])
        .collect();
    let bytes = |from: usize, to: usize| Some(*starts.get(from)?..*starts.get(to)?);
    let itself = itself.iter().filter_map(|found| {
        let range = bytes(found.from, found.to)?;
        let href = text.get(range.clone())?.to_owned();
        Some(TypedLink { range, href })
    });
    let names = names.iter().filter_map(|found| {
        let range = bytes(found.from, found.to)?;
        // None where one of the core's parsers refuses the name: it stays
        // text.
        let href = name_target(text.get(range.clone())?, found.kind)?;
        Some(TypedLink { range, href })
    });
    let mut links: Vec<TypedLink> = itself.chain(names).collect();
    links.sort_unstable_by_key(|link| link.range.start);
    links
}

#[cfg(test)]
mod tests {
    use super::typed_links;

    /// The stretches of `text` that are links, each with where it leads.
    fn links(text: &str) -> Vec<(&str, String)> {
        typed_links(text)
            .into_iter()
            .map(|link| (text.get(link.range).expect("whole characters"), link.href))
            .collect()
    }

    fn led(pairs: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
        pairs
            .iter()
            .map(|(text, href)| (*text, (*href).to_owned()))
            .collect()
    }

    /// Each form of a link is found where it stands, whatever stands around
    /// it, and leads to what it reads.
    #[test]
    fn every_form_is_a_link() {
        assert_eq!(
            links(
                "\u{1f98a} ask @mika:example.org in #garden:example.org, see \
                 https://example.org/#/@sora:example.org or \
                 (matrix:r/garden:example.org?action=join). Try \
                 kyubi://settings/appearance.colours.theme."
            ),
            led(&[
                ("@mika:example.org", "https://matrix.to/#/@mika:example.org"),
                (
                    "#garden:example.org",
                    "https://matrix.to/#/%23garden:example.org"
                ),
                (
                    "https://example.org/#/@sora:example.org",
                    "https://example.org/#/@sora:example.org"
                ),
                (
                    "matrix:r/garden:example.org?action=join",
                    "matrix:r/garden:example.org?action=join"
                ),
                (
                    "kyubi://settings/appearance.colours.theme",
                    "kyubi://settings/appearance.colours.theme"
                ),
            ])
        );
        assert_eq!(
            links("部屋は#庭:example.orgです。"),
            led(&[(
                "#庭:example.org",
                "https://matrix.to/#/%23%E5%BA%AD:example.org"
            )])
        );
    }

    /// What only looks like one stays text.
    #[test]
    fn what_names_nothing_is_no_link() {
        for text in [
            "mika@example.org:80",
            "#todo:fix, #3:4.5, 5:30",
            "@mika #garden",
            "see you @5:30p.m.",
            "matrix: the server",
            "@mika:example.org:99999",
            "kyubi: a client",
            "kyubi://settings",
            "kyubi:settings/appearance.colours.theme",
            "",
        ] {
            assert_eq!(links(text), Vec::new(), "{text}");
        }
    }
}
