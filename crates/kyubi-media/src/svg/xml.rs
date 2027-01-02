// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An SVG's text, made ready for `roxmltree`: its entities are put in and its
//! document type is taken out, and what the parser would do with its
//! attributes and namespaces is counted beforehand.
//!
//! `roxmltree` compares each attribute with every other of its element, and
//! copies all namespaces that hold for each element that declares one. A file
//! of a few megabytes, made for that, would keep it busy for hours, and a few
//! entities would take all memory.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use super::{MOST_BYTES, MOST_GROWTH, MOST_STEPS};

/// A file that may be given to the parser.
pub(super) struct Read<'a> {
    /// The file with its entities put in and without a document type.
    pub text: Cow<'a, str>,
    pub has_document_type: bool,
    /// Each namespace that is declared anywhere, with the attribute's name,
    /// once.
    pub spaces: Vec<(String, String)>,
}

/// Reads `bytes`. `None` where they are too large, no UTF-8, not well-formed as
/// far as is seen here, or ask for too much.
pub(super) fn read(bytes: &[u8]) -> Option<Read<'_>> {
    if bytes.len() > MOST_BYTES {
        return None;
    }
    let file = std::str::from_utf8(bytes).ok()?;
    let (text, has_document_type) = with_entities(file)?;
    let spaces = spaces(&text)?;
    Some(Read {
        text,
        has_document_type,
        spaces,
    })
}

/// A piece of an XML text.
enum Piece<'a> {
    /// A comment, a processing instruction or a CDATA section, in which nothing
    /// is read.
    Closed,
    /// The document type, and its entities: `None` for one that this module
    /// does not put in.
    DocumentType(HashMap<&'a str, Option<&'a str>>),
    Tag,
    Text,
}

/// The first piece of `rest`, and how long it is. `None` for one that doesn't
/// end.
fn piece(rest: &str) -> Option<(Piece<'_>, usize)> {
    let until = |end: &str| rest.find(end).map(|at| at + end.len());
    if !rest.starts_with('<') {
        return Some((Piece::Text, rest.find('<').unwrap_or(rest.len())));
    }
    if rest.starts_with("<!--") {
        let end = rest.get(4..)?.find("-->")?;
        return Some((Piece::Closed, end + 7));
    }
    if rest.starts_with("<![CDATA[") {
        return Some((Piece::Closed, until("]]>")?));
    }
    if rest.starts_with("<?") {
        return Some((Piece::Closed, until("?>")?));
    }
    if rest.starts_with("<!DOCTYPE") {
        let (entities, length) = document_type(rest)?;
        return Some((Piece::DocumentType(entities), length));
    }
    Some((Piece::Tag, end_of_tag(rest)?))
}

/// The length of a tag or declaration at the start of `rest`: a `>` in quotes
/// does not end it.
fn end_of_tag(rest: &str) -> Option<usize> {
    let mut quote = None;
    for (at, byte) in rest.bytes().enumerate() {
        match (quote, byte) {
            (Some(open), _) if byte == open => quote = None,
            (None, b'"' | b'\'') => quote = Some(byte),
            (None, b'>') => return Some(at + 1),
            _ => {}
        }
    }
    None
}

/// The entities of the document type at the start of `rest`, and its length.
fn document_type(rest: &str) -> Option<(HashMap<&str, Option<&str>>, usize)> {
    let mut entities = HashMap::new();
    let mut at = {
        let mut quote = None;
        let end = rest.bytes().position(|byte| {
            if quote.is_some() {
                quote = quote.filter(|open| *open != byte);
                return false;
            }
            quote = Some(byte).filter(|byte| matches!(byte, b'"' | b'\''));
            matches!(byte, b'[' | b'>')
        })?;
        if rest.as_bytes().get(end) == Some(&b'>') {
            return Some((entities, end + 1));
        }
        end + 1
    };
    loop {
        let here = rest.get(at..)?;
        let inside = here.trim_ascii_start();
        at += here.len() - inside.len();
        if let Some(after) = inside.strip_prefix(']') {
            let close = after.trim_ascii_start();
            let end = rest.len() - close.strip_prefix('>')?.len();
            return Some((entities, end));
        }
        let length = if inside.starts_with("<!--") || inside.starts_with("<?") {
            piece(inside)?.1
        } else if inside.starts_with("<!") {
            end_of_tag(inside)?
        } else {
            // A reference to a parameter, or nothing XML knows.
            return None;
        };
        if let Some((name, value)) = inside.get(..length).and_then(entity) {
            // The first declaration of a name is the one that counts.
            entities.entry(name).or_insert(value);
        }
        at += length;
    }
}

/// The name and the value of an entity's declaration. There is no value for one
/// that is another file, and for one that holds markup or another entity, by
/// which a file can grow without end. Drawing programs write addresses alone.
fn entity(declaration: &str) -> Option<(&str, Option<&str>)> {
    let inside = declaration.strip_prefix("<!ENTITY")?;
    let inside = inside.strip_suffix('>')?.trim_ascii();
    let (name, value) = inside.split_once(|c: char| c.is_ascii_whitespace())?;
    let value = value.trim_ascii_start();
    let value = ['"', '\''].into_iter().find_map(|quote| {
        let value = value.strip_prefix(quote)?.strip_suffix(quote)?;
        (!value.contains(['<', '&', '%', quote])).then_some(value)
    });
    Some((name, value))
}

/// `file` without its document type and with the entities of that put in, and
/// whether it has one.
fn with_entities(file: &str) -> Option<(Cow<'_, str>, bool)> {
    if !file.contains("<!DOCTYPE") {
        return Some((Cow::Borrowed(file), false));
    }
    let mut out = String::with_capacity(file.len());
    let mut entities = None;
    let mut rest = file;
    while !rest.is_empty() {
        let (piece, length) = piece(rest)?;
        let (this, after) = rest.split_at_checked(length)?;
        rest = after;
        match piece {
            Piece::DocumentType(found) => {
                if entities.replace(found).is_some() {
                    return None;
                }
            }
            Piece::Closed => out.push_str(this),
            Piece::Tag | Piece::Text => match &entities {
                Some(entities) if !entities.is_empty() => put_in(&mut out, this, entities)?,
                _ => out.push_str(this),
            },
        }
        if out.len() > MOST_GROWTH {
            return None;
        }
    }
    Some((Cow::Owned(out), entities.is_some()))
}

/// Writes `text` with its entities replaced. What XML itself names stays.
fn put_in(out: &mut String, text: &str, entities: &HashMap<&str, Option<&str>>) -> Option<()> {
    let mut parts = text.split('&');
    out.push_str(parts.next()?);
    for part in parts {
        let (name, after) = part.split_once(';')?;
        if let Some(value) = entities.get(name) {
            for c in (*value)?.chars() {
                match c {
                    '"' => out.push_str("&quot;"),
                    '\'' => out.push_str("&apos;"),
                    '>' => out.push_str("&gt;"),
                    c => out.push(c),
                }
            }
        } else {
            out.push('&');
            out.push_str(name);
            out.push(';');
        }
        out.push_str(after);
        if out.len() > MOST_GROWTH {
            return None;
        }
    }
    Some(())
}

/// The namespaces that `text` declares. `None` where the parser would have too
/// much to do with them, or with the attributes of an element.
fn spaces(text: &str) -> Option<Vec<(String, String)>> {
    let mut found: HashSet<(&str, &str)> = HashSet::new();
    let mut declared = 0_u64;
    let mut compared = 0_u64;
    let mut rest = text;
    while !rest.is_empty() {
        let (piece, length) = piece(rest)?;
        let (this, after) = rest.split_at_checked(length)?;
        rest = after;
        if !matches!(piece, Piece::Tag) {
            continue;
        }
        let mut count = 0_u64;
        let mut inside = this;
        // Each attribute is a name, a `=` and a value in quotes.
        while let Some((name, value)) = inside.split_once('=') {
            count += 1;
            let value = value.trim_ascii_start();
            let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let (value, after) = value.get(1..)?.split_once(quote)?;
            inside = after;
            let name = name.trim_ascii_end();
            let name = name
                .rsplit(|c: char| c.is_ascii_whitespace())
                .next()
                .unwrap_or_default();
            if name == "xmlns" || name.starts_with("xmlns:") {
                declared += 1;
                found.insert((name, value));
            }
        }
        compared = compared.saturating_add(count.saturating_mul(count));
        if compared > MOST_STEPS {
            return None;
        }
        let each = (found.len() as u64).saturating_pow(2);
        if declared.saturating_mul(each) > MOST_STEPS {
            return None;
        }
    }
    let mut found: Vec<_> = found
        .into_iter()
        .map(|(name, space)| (name.to_owned(), space.to_owned()))
        .collect();
    found.sort_unstable();
    Some(found)
}

/// Whether the first element's name is `svg`, by reading no further than that.
/// It may be damaged, and in an encoding that is not read.
pub(super) fn begins_as_svg(bytes: &[u8]) -> bool {
    let bytes = bytes.get(..MOST_BYTES).unwrap_or(bytes);
    let wide = |unit: fn([u8; 2]) -> u16| {
        let units = bytes.as_chunks().0.iter().copied().map(unit);
        char::decode_utf16(units)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect::<String>()
    };
    let text = match bytes {
        [0xff, 0xfe, ..] | [b'<', 0, ..] => Cow::Owned(wide(u16::from_le_bytes)),
        [0xfe, 0xff, ..] | [0, b'<', ..] => Cow::Owned(wide(u16::from_be_bytes)),
        _ => String::from_utf8_lossy(bytes),
    };
    let mut rest = text.trim_start_matches('\u{feff}').trim_ascii_start();
    loop {
        let Some(tag) = rest.strip_prefix('<') else {
            return false;
        };
        let (is_type, named) = match tag.strip_prefix("!DOCTYPE") {
            Some(named) => (true, named.trim_ascii_start()),
            None => (false, tag),
        };
        let name = named
            .split(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/' | '['))
            .next()
            .unwrap_or_default();
        let is_svg = name.rsplit(':').next() == Some("svg");
        if is_svg {
            return true;
        }
        match piece(rest) {
            Some((Piece::DocumentType(_), length)) if is_type => {
                rest = rest.get(length..).unwrap_or_default();
            }
            Some((Piece::Closed, length)) if !rest.starts_with("<![") => {
                rest = rest.get(length..).unwrap_or_default();
            }
            _ => return false,
        }
        rest = rest.trim_ascii_start();
    }
}
