// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The YAML editor, under D40's guarantee: an edit keeps the file's meaning
//! and every byte outside the edited entry, comments included, but a
//! replaced value may not keep the file's style
//! ([configuration.md, YAML specifics](../../../../docs/configuration.md#yaml-specifics)).
//!
//! kyubi writes every value's text itself. The reader's spans locate the
//! keys; yaml-edit's lossless lexer gives the tokens that bound each value
//! (flow brackets, comments, anchors, aliases and merge keys), because the
//! reader's value spans leave out a flow collection's closing bracket and
//! start a block sequence at varying places. Where the reader and the lexer
//! disagree, the edit is refused.
//!
//! - **Set of an existing key** replaces the value's text. An inline value
//!   gets an inline value; a block sequence or mapping replaced by a
//!   non-empty one of the same kind is written in block style at the old
//!   value's indentation; anything else is written inline after the colon.
//!   A scalar keeps the old value's quoting where it can.
//! - **Remove** deletes exactly the lines of the entry, and of the
//!   containers it leaves empty when they hold no comment. A container that
//!   stays and would be left with nothing gets `{}` after its colon, since
//!   `key: # comment` reads as null (Q8's spike).
//! - **A new key** is inserted as nested block mappings indented in the
//!   file's indentation unit, or inside a flow mapping in flow style.
//! - **Refused**: a path through an alias, an anchor or a merge key, a file
//!   with more than one document, and keys YAML writes in shapes this editor
//!   does not handle (complex keys, keys after `- ` or `? `).

use serde_json::Value;
use yaml_edit::SyntaxKind as K;

use crate::Registry;
use crate::edit::{DefaultStyle, EditError, Format, Plan, SettingEdit, plan};
use crate::read::FileKind;
use crate::tree::{Entry, Node, NodeValue};

/// YAML writes new keys as nested mappings and comments with `#`.
const FORMAT: Format = Format {
    style: DefaultStyle::Nested,
    comment_markers: &["#"],
};

/// The indentation unit when the file shows none.
const DEFAULT_UNIT: usize = 2;

/// One lexer token, by its byte range in the text.
#[derive(Debug, Clone, Copy)]
struct Tok {
    kind: K,
    start: usize,
    end: usize,
}

/// Where an entry's parts are in the text.
#[derive(Debug, Clone, Copy)]
struct Geo {
    /// The first byte of the key.
    key_start: usize,
    /// The byte after the colon.
    colon_end: usize,
    /// The value's first token, if the value is not empty.
    value_start: Option<usize>,
    /// The kind of the value's first token after any tag.
    content: Option<K>,
    /// The byte after the value's last character, comments excluded.
    value_end: usize,
    /// The value starts on the key's line.
    inline: bool,
}

impl Geo {
    fn is_flow_mapping(&self) -> bool {
        self.content == Some(K::LEFT_BRACE)
    }
}

/// How a scalar is quoted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Quote {
    Plain,
    Single,
    Double,
}

/// A text change: replace `range` with `with`.
#[derive(Debug)]
struct Splice {
    range: std::ops::Range<usize>,
    with: String,
}

/// The file, its tokens and its conventions.
struct Doc<'t> {
    text: &'t str,
    toks: Vec<Tok>,
    bom: usize,
    nl: &'static str,
}

fn is_trivia(kind: K) -> bool {
    matches!(
        kind,
        K::WHITESPACE | K::COMMENT | K::NEWLINE | K::INDENT | K::BOM
    )
}

fn is_scalar(kind: K) -> bool {
    matches!(kind, K::STRING | K::INT | K::FLOAT | K::BOOL | K::NULL)
}

impl<'t> Doc<'t> {
    fn new(text: &'t str) -> Result<Self, EditError> {
        let mut toks = Vec::new();
        let mut at = 0;
        for (kind, piece) in yaml_edit::lex(text) {
            toks.push(Tok {
                kind,
                start: at,
                end: at + piece.len(),
            });
            at += piece.len();
        }
        // The lexer is lossless; if its pieces do not add up to the text,
        // nothing it says can be trusted.
        if at != text.len() {
            return Err(EditError::Library);
        }
        Ok(Self {
            text,
            toks,
            bom: if text.starts_with('\u{feff}') { 3 } else { 0 },
            nl: if text.contains("\r\n") { "\r\n" } else { "\n" },
        })
    }

    /// The index of the token that starts at `offset`.
    fn tok_at(&self, offset: usize) -> Option<usize> {
        self.toks.binary_search_by(|t| t.start.cmp(&offset)).ok()
    }

    /// The index of the first token at or after index `from` that is not
    /// whitespace, a comment or a line break.
    fn next_sig(&self, from: usize) -> Option<usize> {
        (from..self.toks.len()).find(|&i| self.toks.get(i).is_some_and(|t| !is_trivia(t.kind)))
    }

    fn line_start(&self, offset: usize) -> usize {
        self.text
            .get(..offset)
            .and_then(|t| t.rfind('\n'))
            .map_or(0, |i| i + 1)
    }

    /// The byte after the line break that ends `offset`'s line, or the end.
    fn line_after(&self, offset: usize) -> usize {
        self.text
            .get(offset..)
            .and_then(|t| t.find('\n'))
            .map_or(self.text.len(), |i| offset + i + 1)
    }

    /// The column of `offset`, in bytes, not counting a BOM.
    fn column(&self, offset: usize) -> usize {
        let start = self.line_start(offset);
        let skip = if start == 0 { self.bom } else { 0 };
        offset.saturating_sub(start + skip)
    }

    /// Whether only spaces come before `offset` on its line.
    fn at_line_start(&self, offset: usize) -> bool {
        let start = self.line_start(offset)
            + if self.line_start(offset) == 0 {
                self.bom
            } else {
                0
            };
        self.text
            .get(start.min(offset)..offset)
            .is_some_and(|t| t.bytes().all(|b| b == b' '))
    }

    /// The end of the bracket that closes the one starting token `open`.
    fn matching_close(&self, open: usize) -> Option<usize> {
        let mut depth = 0usize;
        for t in self.toks.get(open..)? {
            match t.kind {
                K::LEFT_BRACKET | K::LEFT_BRACE => depth += 1,
                K::RIGHT_BRACKET | K::RIGHT_BRACE => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        return Some(t.end);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// The tokens in a byte range.
    fn toks_in(&self, range: std::ops::Range<usize>) -> impl Iterator<Item = &Tok> {
        self.toks
            .iter()
            .filter(move |t| t.start >= range.start && t.end <= range.end)
    }

    /// The end of the last token on a line that is not trivia, or `None`
    /// for a blank or comment-only line.
    fn line_content_end(&self, line: std::ops::Range<usize>) -> Option<usize> {
        self.toks_in(line)
            .filter(|t| !is_trivia(t.kind))
            .map(|t| t.end)
            .last()
    }

    /// Where an entry's key, colon and value are.
    fn geo(&self, entry: &Entry) -> Result<Geo, EditError> {
        let key = self
            .tok_at(entry.key_span.start)
            .ok_or(EditError::Library)?;
        let key_tok = *self.toks.get(key).ok_or(EditError::Library)?;
        if matches!(key_tok.kind, K::REFERENCE | K::ANCHOR | K::MERGE_KEY) {
            return Err(EditError::Alias);
        }
        if !is_scalar(key_tok.kind) || key_tok.end != entry.key_span.end {
            return Err(EditError::Unsupported);
        }
        let colon = (key + 1..self.toks.len())
            .find(|&i| self.toks.get(i).is_some_and(|t| t.kind != K::WHITESPACE))
            .ok_or(EditError::Unsupported)?;
        let colon_tok = *self.toks.get(colon).ok_or(EditError::Library)?;
        if colon_tok.kind != K::COLON {
            return Err(EditError::Unsupported);
        }
        let empty = matches!(entry.value.value, NodeValue::Null)
            && entry.value.span.start >= entry.value.span.end;
        let first = if empty {
            None
        } else {
            self.next_sig(colon + 1)
        };
        let Some(first) = first else {
            return Ok(Geo {
                key_start: key_tok.start,
                colon_end: colon_tok.end,
                value_start: None,
                content: None,
                value_end: colon_tok.end,
                inline: true,
            });
        };
        let first_tok = *self.toks.get(first).ok_or(EditError::Library)?;
        // The value's content: past a tag, which the value replaces with it.
        let mut content = first;
        while self
            .toks
            .get(content)
            .is_some_and(|t| matches!(t.kind, K::TAG | K::ANCHOR))
        {
            content = self.next_sig(content + 1).ok_or(EditError::Library)?;
        }
        let content_tok = *self.toks.get(content).ok_or(EditError::Library)?;
        if first_tok.start > entry.value.span.start.max(colon_tok.end) {
            return Err(EditError::Library);
        }
        let inline = !self
            .text
            .get(colon_tok.end..first_tok.start)
            .is_some_and(|t| t.contains('\n'));
        let mut end = node_end(&entry.value, key_tok.start).max(first_tok.end);
        if matches!(content_tok.kind, K::LEFT_BRACKET | K::LEFT_BRACE) {
            end = end.max(self.matching_close(content).ok_or(EditError::Library)?);
        } else {
            // A block collection ends where its last part ends, and a part
            // in flow style ends at its closing bracket, which no span
            // covers.
            match &entry.value.value {
                NodeValue::Object(children) => {
                    for child in children {
                        if let Ok(g) = self.geo(child) {
                            end = end.max(g.value_end);
                        }
                    }
                }
                NodeValue::Array(items) => {
                    for item in items {
                        if let Some(open) = self.tok_at(item.span.start)
                            && self
                                .toks
                                .get(open)
                                .is_some_and(|t| matches!(t.kind, K::LEFT_BRACKET | K::LEFT_BRACE))
                        {
                            end = end.max(self.matching_close(open).ok_or(EditError::Library)?);
                        }
                    }
                }
                _ => {}
            }
        }
        // Lines below that are indented deeper than the key belong to its
        // value; so does a compact sequence's `- ` at the key's own column.
        let column = self.column(key_tok.start);
        let compact = content_tok.kind == K::DASH;
        let mut line = self.line_after(end);
        while line < self.text.len() {
            let next = self.line_after(line);
            if let Some(content_end) = self.line_content_end(line..next) {
                let first_sig = self
                    .toks_in(line..next)
                    .find(|t| !is_trivia(t.kind))
                    .copied()
                    .ok_or(EditError::Library)?;
                let col = self.column(first_sig.start);
                if col > column || (compact && col == column && first_sig.kind == K::DASH) {
                    end = end.max(content_end);
                } else {
                    break;
                }
            }
            line = next;
        }
        // A block scalar's span ends with its line break; the value ends at
        // its last character.
        let trimmed = self
            .text
            .get(first_tok.start..end)
            .map_or(0, |t| t.len() - t.trim_end().len());
        Ok(Geo {
            key_start: key_tok.start,
            colon_end: colon_tok.end,
            value_start: Some(first_tok.start),
            content: Some(content_tok.kind),
            value_end: end - trimmed,
            inline,
        })
    }

    /// Refuses when an anchor, an alias or a merge key lies in `range`.
    fn no_alias_in(&self, range: std::ops::Range<usize>) -> Result<(), EditError> {
        if self
            .toks_in(range)
            .any(|t| matches!(t.kind, K::ANCHOR | K::REFERENCE | K::MERGE_KEY))
        {
            return Err(EditError::Alias);
        }
        Ok(())
    }

    /// The indentation unit: the smallest step from a key to the keys of
    /// the block mapping below it, or two spaces.
    fn unit(&self, root: &Node) -> usize {
        fn walk(doc: &Doc<'_>, node: &Node, min: &mut Option<usize>) {
            let Some(entries) = node.entries() else {
                return;
            };
            for e in entries {
                if let Some(children) = e.value.entries()
                    && let Some(child) = children.first()
                    && child.key_span.start > e.key_span.end
                    && doc.at_line_start(child.key_span.start)
                    && doc.at_line_start(e.key_span.start)
                {
                    let step = doc
                        .column(child.key_span.start)
                        .saturating_sub(doc.column(e.key_span.start));
                    if step > 0 {
                        *min = Some(min.map_or(step, |m: usize| m.min(step)));
                    }
                }
                walk(doc, &e.value, min);
            }
        }
        let mut min = None;
        walk(self, root, &mut min);
        min.unwrap_or(DEFAULT_UNIT)
    }

    /// The quoting of the first scalar in a range.
    fn quote_of(&self, range: std::ops::Range<usize>) -> Quote {
        self.toks_in(range)
            .find(|t| is_scalar(t.kind))
            .and_then(|t| self.text.get(t.start..t.end))
            .map_or(Quote::Double, |s| {
                if s.starts_with('"') {
                    Quote::Double
                } else if s.starts_with('\'') {
                    Quote::Single
                } else {
                    Quote::Plain
                }
            })
    }
}

/// The furthest end of a node's span and its descendants' spans, counting
/// only spans after `after` (an alias's target lies before it).
fn node_end(node: &Node, after: usize) -> usize {
    let own = if node.span.start >= after {
        node.span.end
    } else {
        0
    };
    let below = match &node.value {
        NodeValue::Array(items) => items.iter().map(|i| node_end(i, after)).max(),
        NodeValue::Object(entries) => entries
            .iter()
            .map(|e| {
                let key = if e.key_span.start >= after {
                    e.key_span.end
                } else {
                    0
                };
                key.max(node_end(&e.value, after))
            })
            .max(),
        _ => None,
    };
    own.max(below.unwrap_or(0))
}

/// Words YAML 1.1 or 1.2 reads as something other than a string.
fn reserved_word(s: &str) -> bool {
    matches!(
        s.to_ascii_lowercase().as_str(),
        "true" | "false" | "null" | "yes" | "no" | "on" | "off" | "y" | "n"
    )
}

/// A string YAML reads back as itself when written plain, in block and
/// flow context alike: a letter, then letters, digits, `_` and `-` (and
/// `.` in a key), and no word YAML reads as a boolean or null.
fn plain_safe(s: &str, key: bool) -> bool {
    let mut chars = s.chars();
    let first_ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || (key && c == '_'));
    first_ok
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || (key && c == '.'))
        && !reserved_word(s)
}

/// A YAML escape for a character outside its printable set.
fn escape(code: u32) -> String {
    if code <= 0xFFFF {
        format!("\\u{code:04X}")
    } else {
        format!("\\U{code:08X}")
    }
}

/// A YAML double-quoted scalar: every character outside YAML's printable
/// set, and `"` and `\`, escaped.
fn double_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        let code = u32::from(c);
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ' '..='~' => out.push(c),
            _ if (0xA0..=0xD7FF).contains(&code)
                || ((0xE000..=0xFFFD).contains(&code) && code != 0xFEFF)
                || (0x1_0000..=0x10_FFFF).contains(&code) =>
            {
                out.push(c);
            }
            _ => out.push_str(&escape(code)),
        }
    }
    out.push('"');
    out
}

fn scalar(s: &str, quote: Quote) -> String {
    match quote {
        Quote::Plain if plain_safe(s, false) => s.to_owned(),
        Quote::Single if s.chars().all(|c| (' '..='~').contains(&c)) => {
            format!("'{}'", s.replace('\'', "''"))
        }
        _ => double_quoted(s),
    }
}

fn key_text(key: &str) -> String {
    if plain_safe(key, true) {
        key.to_owned()
    } else {
        double_quoted(key)
    }
}

/// A value on one line: scalars, and collections in flow style.
fn inline(value: &Value, quote: Quote) -> Result<String, EditError> {
    Ok(match value {
        Value::Null => return Err(EditError::Unwritable),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => scalar(s, quote),
        Value::Array(items) => {
            let items: Result<Vec<String>, EditError> =
                items.iter().map(|i| inline(i, quote)).collect();
            format!("[{}]", items?.join(", "))
        }
        Value::Object(map) => {
            let entries: Result<Vec<String>, EditError> = map
                .iter()
                .map(|(k, v)| Ok(format!("{}: {}", key_text(k), inline(v, quote)?)))
                .collect();
            format!("{{{}}}", entries?.join(", "))
        }
    })
}

/// The entries from the root along an index path.
fn chain<'a>(root: &'a Node, path: &[usize]) -> Result<Vec<&'a Entry>, EditError> {
    let mut out = Vec::new();
    let mut node = root;
    for &i in path {
        let entry = node
            .entries()
            .and_then(|e| e.get(i))
            .ok_or(EditError::Ambiguous)?;
        out.push(entry);
        node = &entry.value;
    }
    Ok(out)
}

/// What the editor knows of one mapping on the path: the root or an
/// entry's value.
struct Mapping<'a> {
    /// The entry whose value it is; `None` for the root.
    entry: Option<(&'a Entry, Geo)>,
    /// Its entries as the reader gave them.
    entries: &'a [Entry],
    /// Its first significant token is `{`.
    flow: bool,
    /// Where that `{` is.
    open: usize,
    /// The bytes its entries are written in.
    region: std::ops::Range<usize>,
}

impl Doc<'_> {
    fn root_mapping<'a>(&self, root: &'a Node) -> Result<Mapping<'a>, EditError> {
        let first = self.next_sig(0).and_then(|i| self.toks.get(i));
        let flow = first.is_some_and(|t| t.kind == K::LEFT_BRACE);
        Ok(Mapping {
            entry: None,
            entries: root.entries().ok_or(EditError::Ambiguous)?,
            flow,
            open: first.map_or(0, |t| t.start),
            region: 0..self.text.len(),
        })
    }

    fn mapping<'a>(&self, entry: &'a Entry) -> Result<Mapping<'a>, EditError> {
        let geo = self.geo(entry)?;
        let start = geo.value_start.ok_or(EditError::Ambiguous)?;
        let open = self
            .toks_in(start..geo.value_end)
            .find(|t| !is_trivia(t.kind) && !matches!(t.kind, K::TAG | K::ANCHOR))
            .map_or(start, |t| t.start);
        let entries = entry.value.entries().ok_or(EditError::Ambiguous)?;
        // Every entry is written inside the mapping's text; one that is not
        // came through an alias.
        if entries
            .iter()
            .any(|e| !(start..geo.value_end).contains(&e.key_span.start))
        {
            return Err(EditError::Alias);
        }
        Ok(Mapping {
            entry: Some((entry, geo)),
            entries,
            flow: geo.is_flow_mapping(),
            open,
            region: start..geo.value_end,
        })
    }

    /// Refuses a mapping that holds a merge key itself, so that a removal
    /// or a new key never lets a merged value show through or hide.
    fn no_merge_in(&self, m: &Mapping<'_>) -> Result<(), EditError> {
        let explicit_column = m
            .entries
            .iter()
            .find(|e| {
                self.tok_at(e.key_span.start)
                    .and_then(|i| self.toks.get(i))
                    .is_some_and(|t| is_scalar(t.kind))
            })
            .map(|e| self.column(e.key_span.start));
        let direct = self
            .toks_in(m.region.clone())
            .filter(|t| t.kind == K::MERGE_KEY)
            .any(|t| m.flow || explicit_column.is_none_or(|c| self.column(t.start) == c));
        if direct {
            return Err(EditError::Alias);
        }
        Ok(())
    }

    /// Checks the path to an entry (`path` names it) or to a container:
    /// every key is a plain key of its mapping, nested inside its parent's
    /// text, with no anchor or alias on the way and no merge key in any
    /// mapping it passes. Returns the mappings from the root down, the last
    /// one being the value of the path's last entry when `into_last`.
    fn checked_path<'a>(
        &self,
        root: &'a Node,
        path: &[usize],
        into_last: bool,
    ) -> Result<Vec<Mapping<'a>>, EditError> {
        let entries = chain(root, path)?;
        let mut mappings = vec![self.root_mapping(root)?];
        for (depth, entry) in entries.iter().enumerate() {
            let parent = mappings.last().ok_or(EditError::Library)?;
            self.no_merge_in(parent)?;
            let geo = self.geo(entry)?;
            if geo.key_start < parent.region.start || geo.key_start >= parent.region.end.max(1) {
                return Err(EditError::Alias);
            }
            if !parent.flow && !self.at_line_start(geo.key_start) {
                return Err(EditError::Unsupported);
            }
            let last = depth + 1 == entries.len();
            if last && !into_last {
                break;
            }
            // A container's own anchor or alias sits before its first entry.
            let header_end = entry
                .value
                .entries()
                .and_then(|e| e.first())
                .map(|e| e.key_span.start)
                .filter(|&s| s > geo.key_start)
                .unwrap_or(geo.value_end);
            self.no_alias_in(geo.key_start..header_end)?;
            mappings.push(self.mapping(entry)?);
        }
        if into_last && let Some(m) = mappings.last() {
            self.no_merge_in(m)?;
        }
        Ok(mappings)
    }
}

/// Applies splices, which must not overlap, to `text`.
fn apply(text: &str, mut splices: Vec<Splice>) -> Result<String, EditError> {
    splices.sort_by_key(|s| std::cmp::Reverse(s.range.start));
    let mut out = text.to_owned();
    let mut limit = usize::MAX;
    for s in splices {
        if s.range.end > limit || s.range.start > s.range.end || s.range.end > out.len() {
            return Err(EditError::Library);
        }
        limit = s.range.start;
        out.replace_range(s.range, &s.with);
    }
    Ok(out)
}

impl Doc<'_> {
    fn replace(&self, root: &Node, at: &[usize], value: &Value) -> Result<Vec<Splice>, EditError> {
        self.checked_path(root, at, false)?;
        let entry = *chain(root, at)?.last().ok_or(EditError::Ambiguous)?;
        let geo = self.geo(entry)?;
        self.no_alias_in(geo.key_start..geo.value_end)?;
        let Some(start) = geo.value_start else {
            // `key:` with nothing after it: the value goes after the colon.
            return Ok(vec![Splice {
                range: geo.colon_end..geo.colon_end,
                with: format!(" {}", inline(value, Quote::Double)?),
            }]);
        };
        let quote = self.quote_of(start..geo.value_end);
        if geo.inline {
            return Ok(vec![Splice {
                range: start..geo.value_end,
                with: inline(value, quote)?,
            }]);
        }
        // A block value. The same kind, non-empty, stays a block at the old
        // value's indentation.
        let indent = " ".repeat(self.column(start));
        let block = match (geo.content, value) {
            (Some(K::DASH), Value::Array(items)) if !items.is_empty() => {
                let lines: Result<Vec<String>, EditError> = items
                    .iter()
                    .map(|i| Ok(format!("- {}", inline(i, quote)?)))
                    .collect();
                Some(lines?)
            }
            (Some(kind), Value::Object(map)) if kind != K::DASH && !map.is_empty() => {
                let lines: Result<Vec<String>, EditError> = map
                    .iter()
                    .map(|(k, v)| Ok(format!("{}: {}", key_text(k), inline(v, quote)?)))
                    .collect();
                Some(lines?)
            }
            _ => None,
        };
        if let Some(lines) = block {
            return Ok(vec![Splice {
                range: start..geo.value_end,
                with: lines.join(&format!("{}{indent}", self.nl)),
            }]);
        }
        // Anything else is written after the colon, before a comment on the
        // key's line, and the block's lines go.
        let key_line_end = self.line_after(geo.colon_end);
        let first_line = self.line_start(start);
        // The value's last line goes too when nothing but its line break
        // follows the value; a comment there stays, on a line of its own.
        let rest = geo.value_end..self.line_after(geo.value_end);
        let end = if self.toks_in(rest.clone()).any(|t| t.kind == K::COMMENT) {
            geo.value_end
        } else {
            rest.end
        };
        Ok(vec![
            Splice {
                range: geo.colon_end..geo.colon_end,
                with: format!(" {}", inline(value, quote)?),
            },
            Splice {
                range: first_line.max(key_line_end)..end,
                with: String::new(),
            },
        ])
    }

    fn remove(&self, root: &Node, at: &[usize]) -> Result<Vec<Splice>, EditError> {
        let mappings = self.checked_path(root, at, false)?;
        let entries = chain(root, at)?;
        let target = *entries.last().ok_or(EditError::Ambiguous)?;
        let target_geo = self.geo(target)?;
        self.no_alias_in(target_geo.key_start..target_geo.value_end)?;
        // The containers the removal empties go too, unless a comment is
        // written in them outside the entry below.
        let mut outer = entries.len() - 1;
        while outer > 0 {
            let container = mappings.get(outer).ok_or(EditError::Library)?;
            let (_, geo) = container.entry.ok_or(EditError::Library)?;
            let child = self.geo(entries.get(outer).copied().ok_or(EditError::Library)?)?;
            let commented = self.toks_in(geo.key_start..geo.value_end).any(|t| {
                t.kind == K::COMMENT && !(child.key_start..child.value_end).contains(&t.start)
            });
            if container.entries.len() != 1 || commented {
                break;
            }
            outer -= 1;
        }
        let removed = *entries.get(outer).ok_or(EditError::Library)?;
        let geo = self.geo(removed)?;
        self.no_alias_in(geo.key_start..geo.value_end)?;
        let parent = mappings.get(outer).ok_or(EditError::Library)?;
        let mut splices = Vec::new();
        if parent.flow {
            let index = at.get(outer).copied().ok_or(EditError::Library)?;
            let range = match (index.checked_sub(1), parent.entries.get(index + 1)) {
                (_, Some(next)) => geo.key_start..next.key_span.start,
                (Some(previous), None) => {
                    let previous = parent.entries.get(previous).ok_or(EditError::Library)?;
                    self.geo(previous)?.value_end..geo.value_end
                }
                (None, None) => geo.key_start..geo.value_end,
            };
            splices.push(Splice {
                range,
                with: String::new(),
            });
            return Ok(splices);
        }
        // Only a comment may follow the value on its last line.
        let last_line = geo.value_end..self.line_after(geo.value_end);
        if self
            .line_content_end(last_line.clone())
            .is_some_and(|e| e > geo.value_end)
        {
            return Err(EditError::Unsupported);
        }
        splices.push(Splice {
            range: self.line_start(geo.key_start)..last_line.end,
            with: String::new(),
        });
        // A block container left with nothing would read as null.
        if let Some((_, container)) = parent.entry
            && parent.entries.len() == 1
        {
            splices.push(Splice {
                range: container.colon_end..container.colon_end,
                with: " {}".to_owned(),
            });
        }
        Ok(splices)
    }

    fn insert(
        &self,
        root: &Node,
        container: &[usize],
        keys: &[String],
        value: &Value,
    ) -> Result<Vec<Splice>, EditError> {
        let mappings = self.checked_path(root, container, true)?;
        let m = mappings.last().ok_or(EditError::Library)?;
        let (first, rest) = keys.split_first().ok_or(EditError::Ambiguous)?;
        if m.flow {
            let mut text = inline(value, Quote::Double)?;
            for key in rest.iter().rev() {
                text = format!("{{{}: {text}}}", key_text(key));
            }
            let text = format!("{}: {text}", key_text(first));
            let at = match m.entries.last() {
                Some(last) => {
                    return Ok(vec![Splice {
                        range: self.geo(last)?.value_end..self.geo(last)?.value_end,
                        with: format!(", {text}"),
                    }]);
                }
                None => m.open + 1,
            };
            return Ok(vec![Splice {
                range: at..at,
                with: text,
            }]);
        }
        let unit = self.unit(root);
        let base = match m.entries.first() {
            Some(e) => self.column(e.key_span.start),
            None if m.entry.is_none() => 0,
            // A block mapping with no entries is null, which the reader
            // refuses before here.
            None => return Err(EditError::Ambiguous),
        };
        let mut lines = Vec::new();
        for (depth, key) in keys.iter().enumerate() {
            let mut line = format!("{}{}:", " ".repeat(base + depth * unit), key_text(key));
            if depth + 1 == keys.len() {
                line.push(' ');
                line.push_str(&inline(value, Quote::Double)?);
            }
            lines.push(line);
        }
        let body = lines.join(self.nl);
        let end = match m.entries.last() {
            Some(_) => m
                .entries
                .iter()
                .map(|e| self.geo(e).map(|g| g.value_end))
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .max()
                .ok_or(EditError::Library)?,
            None => self.text.len(),
        };
        let at = if m.entries.is_empty() {
            self.text.len()
        } else {
            self.line_after(end)
        };
        let ends_line = at == 0 || self.text.get(..at).is_some_and(|t| t.ends_with('\n'));
        let with = if ends_line {
            format!("{body}{}", self.nl)
        } else {
            format!("{}{body}", self.nl)
        };
        Ok(vec![Splice {
            range: at..at,
            with,
        }])
    }
}

/// Applies one edit to a YAML file under D40's guarantee. Refuses a file with
/// syntax errors or more than one document, and an edit through an anchor,
/// an alias or a merge key.
pub fn edit(
    text: &str,
    kind: FileKind,
    registry: &Registry,
    edit: &SettingEdit,
) -> Result<String, EditError> {
    edit_by(text, |tree| plan(tree, text, kind, registry, edit, FORMAT))
}

/// Changes a YAML file as `plan` says for its tree, as [`edit`] does.
pub(crate) fn edit_by(
    text: &str,
    plan: impl FnOnce(&Node) -> Result<Plan, EditError>,
) -> Result<String, EditError> {
    let parsed = super::parse(text).map_err(|_syntax| EditError::Syntax)?;
    if parsed.further_documents.is_some() {
        return Err(EditError::FurtherDocuments);
    }
    let root = parsed.root;
    let plan = plan(&root)?;
    let doc = Doc::new(text)?;
    let splices = match plan {
        Plan::Unchanged => return Ok(text.to_owned()),
        Plan::Replace { at, value } => doc.replace(&root, &at, &value)?,
        Plan::Remove { at, .. } => doc.remove(&root, &at)?,
        Plan::Insert {
            container,
            keys,
            value,
            ..
        } => doc.insert(&root, &container, &keys, &value)?,
    };
    let out = apply(text, splices)?;
    let reparsed = super::parse(&out).map_err(|_reparse| EditError::Library)?;
    if reparsed.further_documents.is_some() {
        return Err(EditError::Library);
    }
    Ok(out)
}
