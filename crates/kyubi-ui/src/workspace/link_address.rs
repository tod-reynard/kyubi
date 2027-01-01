// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The address of a link and the site its text names, read for the core's
//! `link_browser` (D902; EX-5, parsing).
//!
//! An address is shown, judged and opened in the one form the URL library
//! writes it in: a browser and a reader who take the same text apart
//! differently, over a backslash or a control character in it, would
//! otherwise be told of one site and led to another.

use std::ops::Range;

use kyubi_core::egress::LinkFacts;
use kyubi_core::link_browser::names_another_site;
use kyubi_core::text_file::{CharShown, char_shown};
use url::Url;

use super::link_opener::facts;

/// A link's address.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Address {
    /// As the URL library writes it.
    text: String,
    /// Its host, in [`Self::text`]; empty where it has none.
    host: Range<usize>,
    /// Whether it holds a user name or a password, which can pass for the
    /// site: `https://bank.example@other.example/`.
    credentials: bool,
}

// The address may hold a Matrix identifier.
impl std::fmt::Debug for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Address")
    }
}

impl Address {
    /// Reads `href`. `None` where it is no whole address.
    pub(super) fn read(href: &str) -> Option<Self> {
        let url = Url::parse(href).ok()?;
        let credentials = !url.username().is_empty() || url.password().is_some();
        let host = url.host_str().map_or(0..0, |_| {
            url[..url::Position::BeforeHost].len()..url[..url::Position::AfterHost].len()
        });
        Some(Self {
            text: url.into(),
            host,
            credentials,
        })
    }

    /// The whole address.
    pub(super) fn as_str(&self) -> &str {
        &self.text
    }

    /// Where its host stands in it.
    pub(super) fn host_range(&self) -> Range<usize> {
        self.host.clone()
    }

    /// Its host.
    fn host(&self) -> &str {
        self.text.get(self.host.clone()).unwrap_or_default()
    }

    /// What the core reads of it.
    pub(super) fn facts(&self) -> LinkFacts {
        facts(&self.text)
    }

    /// Whether it passes for another site's (LB-10), and the site `text`,
    /// what the message shows for the link, names where that is the reason.
    pub(super) fn doubt(&self, text: Option<&str>) -> (bool, Option<String>) {
        let named = text.map_or_default(|text| self.named_in(text));
        let another = |named: &String| names_another_site(Some(named), self.host(), false);
        let says = named.into_iter().find(another);
        let doubtful = names_another_site(says.as_deref(), self.host(), self.credentials);
        (doubtful, says)
    }

    /// The hosts that `text` names: in each address with a scheme or a
    /// leading `www.`, whatever stands before it, or where there is none and
    /// the text is one word, in that, if it reads as a host or as an address
    /// without its scheme. What is not drawn is left out first, so that it
    /// can hide no address in a text that a reader takes for one.
    fn named_in(&self, text: &str) -> Vec<String> {
        let drawn = |c: &char| c.is_whitespace() || char_shown(*c, None) != CharShown::Named;
        let text: String = text.chars().filter(drawn).collect();
        let whole: Vec<String> = text.split_whitespace().filter_map(address_in).collect();
        if !whole.is_empty() {
            return whole;
        }
        let edge = |c: char| !c.is_alphanumeric();
        let mut words = text.split_whitespace().map(|word| word.trim_matches(edge));
        let mut words = words.by_ref().filter(|word| !word.is_empty());
        let (Some(only), None) = (words.next(), words.next()) else {
            return Vec::new();
        };
        if !reads_as_host(only) || self.names_file(only) {
            return Vec::new();
        }
        host_of(only).into_iter().collect()
    }

    /// Whether `word` is the name of a file, and not of a site, going by
    /// how it ends. Where the ending is a country's too, the address must
    /// name that file.
    fn names_file(&self, word: &str) -> bool {
        let Some((_, end)) = word.rsplit_once('.') else {
            return false;
        };
        let end = end.to_ascii_lowercase();
        let after = self.text.get(self.host.end..).unwrap_or_default();
        FILE_ENDINGS.contains(&end.as_str())
            || (FILE_OR_SITE.contains(&end.as_str())
                && after
                    .split(['/', '?', '#', '&', '='])
                    .any(|part| part == word))
    }
}

/// Endings of file names that no site's name has
/// (<https://data.iana.org/TLD/tlds-alpha-by-domain.txt>, read 2026-12-25).
const FILE_ENDINGS: [&str; 31] = [
    "bash", "bat", "cfg", "conf", "cpp", "css", "csv", "exe", "gif", "htm", "html", "ini", "jpeg",
    "jpg", "js", "json", "jsx", "lock", "log", "nix", "pdf", "php", "png", "rb", "sql", "svg",
    "toml", "ts", "txt", "xml", "yml",
];

/// Endings that files and sites both have.
const FILE_OR_SITE: [&str; 10] = [
    "ai", "cc", "java", "md", "mov", "pl", "py", "rs", "sh", "zip",
];

/// The host of the first address in `word` that begins with a scheme of the
/// web or with `www.` and can be read. What follows it is part of it, as the
/// page an archive keeps is.
fn address_in(word: &str) -> Option<String> {
    word.char_indices().find_map(|(at, _)| {
        let rest = word.get(at..)?;
        let before = word.get(..at)?.chars().next_back();
        let bare = begins(rest, "www.") && !before.is_some_and(char::is_alphanumeric);
        (has_scheme(rest) || bare)
            .then(|| host_of(trimmed(rest)))
            .flatten()
    })
}

/// Whether `text` begins with `start`, in letters of either case.
fn begins(text: &str, start: &str) -> bool {
    text.get(..start.len())
        .is_some_and(|begin| begin.eq_ignore_ascii_case(start))
}

/// Whether `text` begins with a scheme of the web. The URL library reads one
/// slash as two, and a backslash as a slash.
fn has_scheme(text: &str) -> bool {
    ["http:/", "https:/", "http:\\", "https:\\"]
        .iter()
        .any(|start| begins(text, start))
}

/// `address` without the brackets and the punctuation after it.
fn trimmed(address: &str) -> &str {
    address.trim_end_matches(|c: char| {
        matches!(
            c,
            '(' | ')'
                | '<'
                | '>'
                | '['
                | ']'
                | '{'
                | '}'
                | '"'
                | '\''
                | ','
                | ';'
                | ':'
                | '!'
                | '.'
                | '?'
                | '\u{2018}'..='\u{201f}' | '\u{2026}' | '\u{ab}' | '\u{bb}'
        )
    })
}

/// Whether `word` begins as a site's name does, up to its port or path.
fn reads_as_host(word: &str) -> bool {
    let host = word.split(['/', '?', '#', ':']).next().unwrap_or_default();
    let labels: Vec<&str> = host.split('.').collect();
    let four_numbers = labels.len() == 4 && labels.iter().all(|label| label.parse::<u8>().is_ok());
    let named = labels.len() > 1
        && labels.iter().all(|label| {
            !label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || c == '-')
        })
        && labels.last().is_some_and(|last| {
            last.to_ascii_lowercase().starts_with("xn--")
                || (last.chars().count() > 1 && last.chars().all(char::is_alphabetic))
        });
    four_numbers || named
}

/// The host of `word`, an address with its scheme or without, as the URL
/// library writes it.
fn host_of(word: &str) -> Option<String> {
    let read = |text: &str| Some(Url::parse(text).ok()?.host_str()?.to_owned());
    if has_scheme(word) {
        read(word)
    } else {
        read(&format!("https://{word}"))
    }
}

#[cfg(test)]
mod tests {
    use super::Address;

    fn read(href: &str) -> Address {
        Address::read(href).expect("an address")
    }

    /// What is shown, judged and opened is one text, whatever the message
    /// had: two ways to read one text are how a link is passed off.
    #[test]
    fn an_address_is_as_the_url_library_writes_it() {
        for (href, text, host) in [
            (
                "HTTPS://Example.ORG\\@other.example",
                "https://example.org/@other.example",
                "example.org",
            ),
            (
                "https://b\u{fc}cher.example/\u{202e}x",
                "https://xn--bcher-kva.example/%E2%80%AEx",
                "xn--bcher-kva.example",
            ),
            (
                " https://a.example/\n b",
                "https://a.example/%20b",
                "a.example",
            ),
            ("mailto:ann@a.example", "mailto:ann@a.example", ""),
        ] {
            let address = read(href);
            assert_eq!((address.as_str(), address.host()), (text, host));
            assert!(address.as_str().is_ascii(), "{text}");
        }
        for href in [
            "",
            "page.html",
            "https://",
            "\\\\server\\share",
            "//a.example",
        ] {
            assert!(Address::read(href).is_none(), "{href}");
        }
    }

    /// The text of a link raises doubt where it names another site, in any
    /// of the ways a text names one, and not where it names a file or
    /// nothing at all.
    #[test]
    fn a_text_that_names_another_site_raises_doubt() {
        let link = read("https://other.example/files/main.rs?at=1");
        for (text, says) in [
            ("bank.example", Some("bank.example")),
            ("Bank.Example.", Some("bank.example")),
            ("(bank.example/login)", Some("bank.example")),
            ("https://bank.example/a b", Some("bank.example")),
            ("log in at www.bank.example now", Some("www.bank.example")),
            ("b\u{fc}cher.example", Some("xn--bcher-kva.example")),
            ("192.0.2.7", Some("192.0.2.7")),
            ("lib.rs", Some("lib.rs")),
            ("other.example", None),
            ("www.other.example/elsewhere", None),
            ("main.rs", None),
            ("index.js", None),
            ("the page", None),
            ("see bank.example for more", None),
            ("e.g.", None),
            // Whatever stands before or in an address, drawn or not.
            ("\u{1f512}https://bank.example", Some("bank.example")),
            ("\u{1f512} bank.example", Some("bank.example")),
            ("\u{2060}https://bank.example", Some("bank.example")),
            ("https://ba\u{200b}nk.example", Some("bank.example")),
            ("-https://bank.example/", Some("bank.example")),
            ("xhttps://bank.example/", Some("bank.example")),
            ("https:\\\\bank.example", Some("bank.example")),
            ("http:// https://bank.example", Some("bank.example")),
            ("https://|https://bank.example", Some("bank.example")),
            (
                "https://other.example https://bank.example",
                Some("bank.example"),
            ),
            ("\u{202e}elpmaxe.knab", Some("elpmaxe.knab")),
            ("https://other.example/https://bank.example", None),
            ("awww.nice", Some("awww.nice")),
            ("oh awww.nice", None),
            ("v1.2.3", None),
            ("", None),
        ] {
            let doubt = link.doubt(Some(text));
            assert_eq!(doubt, (says.is_some(), says.map(str::to_owned)), "{text}");
        }
        assert_eq!(link.doubt(None), (false, None));
        let hidden = read("https://bank.example@other.example/");
        assert_eq!(hidden.doubt(Some("the page")), (true, None));
        assert!(hidden.credentials);
    }
}
