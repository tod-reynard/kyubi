// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where the rules and declarations of a style sheet stand, as CSS has them:
//! strings, comments and brackets are read as such.
//!
//! `simplecss` is less exact. Of `rect{fill:red .Bob{stroke:blue}}`, where a
//! `;` is missing, it gives `red .Bob` as a value, and a selector can be the
//! name of a layer. What it gives is used only where it stands here as well
//! (D1375; verification.md §232, *Not proved*). And it is given one rule at a
//! time, since what it does with one grows with the product of its parts.

use simplecss::Declaration;

/// A style sheet, read for where its parts stand.
pub(super) struct Sheet<'a> {
    /// The rules, each from its first character to its closing brace. At-rules
    /// are left out, which `simplecss` passes over.
    pub statements: Vec<&'a str>,
    /// Each declaration from its name to the end of its value, in order. It
    /// ends at a `;`, a `}`, its `!important` or the sheet's end.
    declarations: Vec<(usize, usize)>,
}

/// Where `part` begins in the `text` it is a part of.
pub(super) fn place(text: &str, part: &str) -> usize {
    part.as_ptr().addr().wrapping_sub(text.as_ptr().addr())
}

impl<'a> Sheet<'a> {
    /// Whether a declaration that `simplecss` read from the sheet `text` stands
    /// whole in it.
    pub(super) fn has(&self, text: &str, of: &Declaration<'_>) -> bool {
        let end = place(text, of.value).wrapping_add(of.value.len());
        self.declarations
            .binary_search(&(place(text, of.name), end))
            .is_ok()
    }

    /// Reads the sheet `text`.
    pub(super) fn read(text: &'a str) -> Self {
        let mut found = Self {
            statements: Vec::new(),
            declarations: Vec::new(),
        };
        // Whether a declaration may begin, where the one being read began, and
        // the end of what was last read of it.
        let mut may_begin = false;
        let mut begun = None;
        let mut end = 0;
        // Where the rule being read began, and how many braces are open.
        let mut statement = None;
        let mut braces = 0_usize;
        let mut brackets = 0_usize;
        let mut quote = None;
        let mut bytes = text.bytes().enumerate().peekable();
        while let Some((at, byte)) = bytes.next() {
            if quote.is_none() && byte == b'/' && bytes.next_if(|next| next.1 == b'*').is_some() {
                let mut star = false;
                for (_, inside) in bytes.by_ref() {
                    if star && inside == b'/' {
                        break;
                    }
                    star = inside == b'*';
                }
                continue;
            }
            if quote.is_none() && byte.is_ascii_whitespace() {
                continue;
            }
            let first = *statement.get_or_insert(at);
            if quote.is_none() && brackets == 0 {
                if matches!(byte, b';' | b'}' | b'!') {
                    found
                        .declarations
                        .extend(begun.take().map(|begun| (begun, end)));
                    may_begin = byte == b';';
                    if byte == b'}' {
                        braces = braces.saturating_sub(1);
                    }
                    if byte != b'!' && braces == 0 {
                        found.add(text.get(first..=at));
                        statement = None;
                    }
                    continue;
                }
                if byte == b'{' {
                    begun = None;
                    may_begin = true;
                    braces = braces.saturating_add(1);
                    continue;
                }
                // A `*` before the name is an old trick that `simplecss` passes
                // over.
                if may_begin && byte != b'*' {
                    begun = Some(at);
                    may_begin = false;
                }
            }
            end = at.saturating_add(1);
            match (quote, byte) {
                (_, b'\\') => {
                    if let Some((escaped, _)) = bytes.next() {
                        end = escaped.saturating_add(1);
                    }
                }
                (Some(open), _) if byte == open || byte == b'\n' => quote = None,
                (None, b'"' | b'\'') => quote = Some(byte),
                (None, b'(' | b'[') => brackets = brackets.saturating_add(1),
                (None, b')' | b']') => brackets = brackets.saturating_sub(1),
                _ => {}
            }
        }
        if quote.is_none() && brackets == 0 {
            found.declarations.extend(begun.map(|begun| (begun, end)));
        }
        found.add(statement.and_then(|first| text.get(first..)));
        found
    }

    fn add(&mut self, statement: Option<&'a str>) {
        self.statements
            .extend(statement.filter(|statement| !statement.starts_with('@')));
    }
}
