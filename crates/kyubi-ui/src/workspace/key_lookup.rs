// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `timeline::LookForKey`: asks the account's own key backup for the key of
//! a message that cannot be decrypted, because the user asks for it
//! ([D773](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#timelineevent)).
//! The account asks (`kyubi_matrix::key_pool`), and the status line says
//! how it ended. A key that came reaches the message through the account's
//! own store, like any other.

use gpui::Context;
use kyubi_core::key_pool::pool_eligible;
use kyubi_core::sync_restart::restart_due;
use kyubi_matrix::account::actor::{Command, ShownIn};
use kyubi_matrix::account::rows::{RowContent, TimelineRow};
use kyubi_matrix::key_pool::KeyLookup;
use tokio::sync::oneshot;

use super::Workspace;
use super::focused_row::{PanelRow, Shows};
use super::status::StatusLine;

/// The action over a message that cannot be decrypted.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument struct holds integers"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Look in the key backup for the key of an undecryptable message.
    /// With no arguments, of the selected message.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = timeline)]
    pub struct LookForKey {
        /// The panel's ID, as the snapshot gives it; the focused panel when
        /// absent.
        #[serde(default)]
        pub panel: Option<u64>,
        /// The key of the message's row, as the snapshot gives it; the
        /// selected row when absent.
        #[serde(default)]
        pub row: Option<u64>,
    }
}

/// What the status line says while the backup is asked.
const LOOKING: &str = "Looking for the key in this account's backup…";

/// Whether a key from the backup could decrypt `row`.
pub(super) fn lacks_key(row: &TimelineRow) -> bool {
    let utd = row.source.as_deref().and_then(|source| source.utd);
    row.content == RowContent::Undecryptable && utd.is_none_or(|utd| pool_eligible(utd.reason()))
}

/// What the status line says once the request has ended.
fn told(answer: KeyLookup) -> StatusLine {
    match answer {
        KeyLookup::KeyCame => {
            "The backup had a key. If the message still can't be read, that key does not open it"
                .into()
        }
        KeyLookup::ReadableAlready => "This account can read the message already".into(),
        KeyLookup::NotInBackup => {
            StatusLine::failed("The backup has no key for this message; another device may add it")
        }
        KeyLookup::NoBackup => StatusLine::failed(
            "This device can't use a key backup yet: verify it or enter the recovery key",
        ),
        KeyLookup::Failed => StatusLine::failed("The key backup could not be asked"),
        KeyLookup::NoKeyHelps => StatusLine::refused(NO_KEY_HELPS),
        KeyLookup::NoSuchRow => "Refused: no such message".into(),
    }
}

/// Said of a message that is refused for another reason than a missing key.
const NO_KEY_HELPS: &str = "Refused: a key would not make this message readable";

impl Workspace {
    /// `timeline::LookForKey`.
    pub(super) fn look_for_key(
        &mut self,
        action: &actions::LookForKey,
        cx: &mut Context<'_, Self>,
    ) {
        let found = match self.find_keyless(action) {
            Ok(found) => found,
            Err(why) => return self.refuse(why, cx),
        };
        let (done, answer) = oneshot::channel();
        let command = Command::LookForKey {
            room: found.at.room,
            shown_in: match found.at.shows {
                Shows::Room => ShownIn::Room,
                Shows::Thread(thread) => ShownIn::Thread(thread),
                Shows::Event(focus) => ShownIn::Event(focus),
            },
            row: found.row,
            done,
        };
        let model = self.accounts.get(found.at.account);
        if model.is_none_or(|model| model.handle.command(command).is_err()) {
            self.refuse("Refused: the account is not connected", cx);
            return;
        }
        self.status = Some(LOOKING.into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            // Dropped where the account stopped meanwhile.
            let answer = answer.await.unwrap_or(KeyLookup::Failed);
            let _gone = this.update(cx, |ws, cx| {
                ws.status = Some(told(answer));
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether `timeline::LookForKey` has something to do in the focused
    /// panel.
    pub(super) fn key_can_be_looked_for(&self) -> bool {
        self.find_keyless(&actions::LookForKey::default()).is_ok()
    }

    /// The message whose key `action` asks for.
    fn find_keyless(&self, action: &actions::LookForKey) -> Result<PanelRow, &'static str> {
        let found = self.message_row(action.panel, action.row)?;
        let row = self.row_at(found).ok_or("Refused: no such message")?;
        if row.content != RowContent::Undecryptable {
            return Err("Refused: this message is not waiting for a key");
        }
        if !lacks_key(row) {
            return Err(NO_KEY_HELPS);
        }
        let model = self.accounts.get(found.at.account);
        if !model.is_some_and(|model| restart_due(model.state)) {
            return Err("Refused: the account is not running");
        }
        Ok(found)
    }
}
