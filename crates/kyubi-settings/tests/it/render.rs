// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Shared shaping of a generated model: which entries of a section are
//! written flat and which nested, and a supply of numbered comments.

use serde_json::Value;

use crate::lossless::{KeyStyle, Layout, ModelSection};

/// A value or a nested object of the rendered tree.
#[derive(Debug, Clone)]
pub(crate) enum Item {
    Value(Value),
    Object(Vec<(String, Item)>),
}

/// Hands out comments where the layout says so, each with a unique text.
pub(crate) struct Comments<'a> {
    layout: &'a Layout,
    next: usize,
}

impl<'a> Comments<'a> {
    pub(crate) fn new(layout: &'a Layout) -> Self {
        Self { layout, next: 0 }
    }

    /// `Some("c<n>")` when this comment position gets a comment.
    pub(crate) fn take(&mut self) -> Option<String> {
        let n = self.next;
        self.next += 1;
        let on = self
            .layout
            .comments
            .get(n % self.layout.comments.len().max(1))
            .copied()
            .unwrap_or(false);
        on.then(|| format!("c{n}"))
    }
}

/// The style of a section's entries that share a first segment.
pub(crate) fn style(layout: &Layout, section: usize, first: &str) -> KeyStyle {
    let seed = first.bytes().fold(section * 31, |h, b| {
        h.wrapping_mul(17).wrapping_add(b as usize)
    });
    layout
        .styles
        .get(seed % layout.styles.len().max(1))
        .copied()
        .unwrap_or(KeyStyle::Flat)
}

/// A section's entries as a tree: flat keys, or nested objects per first
/// segment, keeping the model's order of first appearance.
pub(crate) fn shape(
    section_index: usize,
    section: &ModelSection,
    layout: &Layout,
) -> Vec<(String, Item)> {
    let mut out: Vec<(String, Item)> = Vec::new();
    for (key, value) in &section.entries {
        let segments: Vec<&str> = key.split('.').collect();
        let first = segments.first().copied().unwrap_or_default();
        if style(layout, section_index, first) == KeyStyle::Flat {
            out.push(((*key).to_owned(), Item::Value(value.clone())));
            continue;
        }
        insert(&mut out, &segments, value.clone());
    }
    out
}

fn insert(items: &mut Vec<(String, Item)>, segments: &[&str], value: Value) {
    let Some((first, rest)) = segments.split_first() else {
        return;
    };
    if rest.is_empty() {
        items.push(((*first).to_owned(), Item::Value(value)));
        return;
    }
    let pos = items
        .iter()
        .position(|(k, i)| k == first && matches!(i, Item::Object(_)));
    let index = pos.unwrap_or_else(|| {
        items.push(((*first).to_owned(), Item::Object(Vec::new())));
        items.len() - 1
    });
    if let Some((_, Item::Object(children))) = items.get_mut(index) {
        insert(children, rest, value);
    }
}
