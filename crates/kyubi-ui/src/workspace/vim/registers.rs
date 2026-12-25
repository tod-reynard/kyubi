// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An account's registers (D562): what was yanked and deleted in its
//! composers, in memory until the account or kyubi goes. Which register a
//! command writes and reads is `kyubi_core::vim`'s ([`stores`], [`source`]).
//!
//! [`stores`]: kyubi_core::vim::stores

use std::collections::BTreeMap;
use std::hash::{BuildHasher as _, RandomState};

use gpui_base::input::InputContent;
use kyubi_core::vim::{self, Source, Stores};

use super::text::Text;

/// What a register holds: a text with its mentions, as characters or as
/// whole lines.
#[derive(Clone, Default)]
pub(super) struct Register {
    pub(super) text: Text,
    pub(super) lines: bool,
}

impl Register {
    /// What another program or a copy put on the clipboard. Lines are what
    /// ends in a break, as Vim takes it.
    pub(super) fn copied(held: &str) -> Self {
        let text = held.replace("\r\n", "\n").replace('\r', "\n");
        let (text, lines) = match text.strip_suffix('\n') {
            Some(whole) => (whole.to_owned(), true),
            None => (text, false),
        };
        Self {
            text: Text::new(InputContent::new(text)),
            lines,
        }
    }

    /// The text for the clipboard, where whole lines end in a break.
    pub(super) fn for_clipboard(&self) -> String {
        let mut text = self.text.content().text().to_string();
        if self.lines {
            text.push('\n');
        }
        text
    }
}

/// One account's registers.
#[derive(Default)]
pub(super) struct Registers {
    /// `a` to `z`.
    named: BTreeMap<char, Register>,
    /// `0`, the last yank.
    zero: Option<Register>,
    unnamed: Option<Register>,
    /// The hash, keyed at random, of what the clipboard held when the
    /// unnamed register was last written: none if it held no text.
    seen: Option<u64>,
    key: RandomState,
}

impl Registers {
    /// Where a put that names `register`, or none, reads while the clipboard
    /// holds `held`.
    pub(super) fn source(&self, register: Option<char>, held: Option<&str>) -> Source {
        let now = held.map(|text| self.key.hash_one(text));
        vim::source(register, now.is_some() && now != self.seen)
    }

    /// What `source` holds. The clipboard is the caller's to read.
    pub(super) fn read(&self, source: Source) -> Register {
        let found = match source {
            Source::Unnamed => self.unnamed.as_ref(),
            Source::Named('0') => self.zero.as_ref(),
            Source::Named(name) => self.named.get(&name),
            Source::Clipboard | Source::Nothing => None,
        };
        found.cloned().unwrap_or_default()
    }

    /// Notes that the clipboard, already written if it was to be, holds
    /// `held` as `stores` is carried out.
    pub(super) fn sees(&mut self, stores: Stores, held: Option<&str>) {
        if stores.unnamed {
            self.seen = held.map(|text| self.key.hash_one(text));
        }
    }

    /// Keeps `register` where `stores` says.
    pub(super) fn keep(&mut self, stores: Stores, register: Register) {
        if let Some(name) = stores.named {
            self.named.insert(name, register.clone());
        }
        if stores.zero {
            self.zero = Some(register.clone());
        }
        if stores.unnamed {
            self.unnamed = Some(register);
        }
    }
}
