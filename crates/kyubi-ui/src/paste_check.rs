// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which account the text on the clipboard was copied as, so that pasting it
//! as another account can ask first (D351,
//! [accounts-and-crypto.md, Never sending from the wrong account](../../docs/accounts-and-crypto.md#never-sending-from-the-wrong-account)).
//!
//! One note is kept for the whole process, since the clipboard is one for
//! all windows: the last copy's account and profile, and a hash of its text
//! keyed at random for this run. The text is not kept, nothing but the text
//! goes on the clipboard, and nothing here is logged or written to disk.
//! When to ask is the core's (`CopyNote`, WA-5 to WA-8).

use std::borrow::Cow;
use std::hash::{BuildHasher as _, RandomState};

use gpui::{App, Global};
use kyubi_core::key_pool;
use kyubi_core::wrong_account::{CopyNote, PasteAnswer, PasteCheck, PasteRead, Place};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups;

/// The setting that says when a paste asks.
pub const PASTE_CHECK: &str = "writing.composer.paste_check";

/// The account a copy is made as, or a paste goes to, with its profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    /// The account.
    pub acct: AcctId,
    /// The profile it belongs to.
    pub profile: String,
}

/// The note of the last copy.
struct Last {
    /// Its number: no two copies of a run have the same.
    number: u64,
    /// The keyed hash of its text.
    hash: u64,
    note: CopyNote,
}

/// What the process remembers of the last copy.
#[derive(Default)]
struct Kept {
    key: RandomState,
    /// The profiles named so far; the core knows each by its place here.
    profiles: Vec<String>,
    /// How many copies were noted, those by no account included.
    copies: u64,
    last: Option<Last>,
}

impl Global for Kept {}

/// A paste that has to ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asked {
    /// The copy asked about. A yes counts for it and for no later one.
    copy: u64,
    /// The account it was made as.
    from: u128,
}

impl Asked {
    /// Whether the copy was made as `acct`.
    #[must_use]
    pub fn is_from(self, acct: AcctId) -> bool {
        self.from == acct.as_u128()
    }
}

impl Kept {
    fn place(&mut self, origin: &Origin) -> Place {
        let known = self.profiles.iter().position(|p| *p == origin.profile);
        let at = known.unwrap_or_else(|| {
            self.profiles.push(origin.profile.clone());
            self.profiles.len() - 1
        });
        Place {
            profile: at as u64,
            account: key_pool::AcctId::new(origin.acct.as_u128()),
        }
    }

    /// The note, where the clipboard still holds its text.
    fn holding(&mut self, text: &str) -> Option<&mut Last> {
        let hash = self.key.hash_one(read_back(text).as_ref());
        self.last.as_mut().filter(|last| last.hash == hash)
    }
}

/// `text` as GPUI gives it when it is read from the clipboard: on Windows,
/// and on Wayland where a connection of Kyubi's own made the copy, a line
/// end of two characters comes back as one.
pub(crate) fn read_back(text: &str) -> Cow<'_, str> {
    if text.contains("\r\n") {
        Cow::Owned(text.replace("\r\n", "\n"))
    } else {
        Cow::Borrowed(text)
    }
}

/// Notes that `text` was put on the clipboard as `from`, or by no account.
pub fn note(text: &str, from: Option<&Origin>, cx: &mut App) {
    let kept = cx.default_global::<Kept>();
    kept.copies += 1;
    kept.last = from.map(|origin| {
        let place = kept.place(origin);
        Last {
            number: kept.copies,
            hash: kept.key.hash_one(read_back(text).as_ref()),
            note: CopyNote::new(place),
        }
    });
}

/// How many copies this run has noted: a number that changes tells that one
/// was made meanwhile.
pub fn noted(cx: &mut App) -> u64 {
    cx.default_global::<Kept>().copies
}

/// Whether pasting `text` as `into` asks first. `setting` is what
/// `writing.composer.paste_check` resolved to for the room, if it did.
pub fn check(
    text: &str,
    into: &Origin,
    setting: Option<&serde_json::Value>,
    cx: &mut App,
) -> Option<Asked> {
    let read = read(setting);
    let kept = cx.default_global::<Kept>();
    let place = kept.place(into);
    let last = kept.holding(text)?;
    match last.note.check(place, true, read) {
        PasteAnswer::Paste => None,
        PasteAnswer::Ask => Some(Asked {
            copy: last.number,
            from: last.note.source().account.raw(),
        }),
    }
}

/// The user said yes to pasting what `asked` is about as `into`. False when
/// the clipboard no longer holds it, or was copied to again since: a yes is
/// for the text the question was about.
pub fn allow(text: &str, asked: Asked, into: &Origin, cx: &mut App) -> bool {
    let kept = cx.default_global::<Kept>();
    let place = kept.place(into);
    match kept.holding(text) {
        Some(last) if last.number == asked.copy => {
            last.note.allow(place);
            true
        }
        _ => false,
    }
}

/// The setting as the core takes it: a value that did not resolve, or is
/// none of the setting's, was not read (WA-6).
fn read(setting: Option<&serde_json::Value>) -> PasteRead {
    match setting.and_then(|v| serde_json::from_value(v.clone()).ok()) {
        Some(groups::PasteCheck::OtherAccount) => PasteRead::Value(PasteCheck::OtherAccount),
        Some(groups::PasteCheck::OtherProfile) => PasteRead::Value(PasteCheck::OtherProfile),
        Some(groups::PasteCheck::Never) => PasteRead::Value(PasteCheck::Never),
        None => PasteRead::Failed,
    }
}
