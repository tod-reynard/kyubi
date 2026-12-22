// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An account's own room settings that could not be read (D146). They are
//! sealed, so the user cannot repair the file: the safest values apply to
//! the account's rooms (D147), the window says so, and
//! `workspace::DiscardUnreadRoomSettings` starts again without them.

use std::collections::BTreeMap;

use gpui::Context;
use kyubi_matrix::account::actor::Command;
use kyubi_settings::store::FileId;
use tokio::sync::oneshot;

use super::Workspace;
use super::status::StatusLine;
use crate::settings::SettingsGlobal;

/// Said when an account's sealed room settings are lost.
const LOST: &str = "An account's room settings could not be read, so its rooms use the safest \
                    values. The command \u{201c}Discard unread room settings\u{201d} starts again \
                    without them.";

/// Said when only some of them are, such as a value of a newer kyubi.
const SOME_LOST: &str = "Some of an account's room settings could not be read, so the safest \
                         values are in use for them.";

/// The accounts, by `acct-id`, whose sealed room settings could not be read,
/// and whether none of them could.
fn lost(cx: &gpui::App) -> BTreeMap<String, bool> {
    let Some(settings) = cx.try_global::<SettingsGlobal>() else {
        return BTreeMap::new();
    };
    settings
        .0
        .unread_files()
        .filter_map(|id| match id {
            FileId::Rooms(account) => Some(account),
            _ => None,
        })
        .filter_map(|account| {
            let file = settings.0.rooms(account)?;
            Some((account.clone(), file.read.unread.file))
        })
        .collect()
}

impl Workspace {
    /// Says so when an account's room settings turn out to be lost, once for
    /// each. Its actor reads them after the window opened, so this runs
    /// whenever the settings change.
    pub(super) fn say_lost_rooms(&mut self, cx: &mut Context<'_, Self>) {
        let lost = lost(cx);
        let new = |(account, whole): &(&String, &bool)| {
            self.lost_rooms.get(*account).copied() != Some(**whole)
        };
        // The one the user can act on comes first.
        let text = lost
            .iter()
            .filter(new)
            .max_by_key(|(_, whole)| **whole)
            .map(|(_, whole)| if *whole { LOST } else { SOME_LOST });
        if let Some(text) = text {
            self.notice = Some(match self.notice.take() {
                None => text.into(),
                Some(said) if said.contains(text) => said,
                Some(said) => format!("{text} {said}").into(),
            });
            cx.notify();
        }
        self.lost_rooms = lost;
    }

    /// `workspace::DiscardUnreadRoomSettings`: sets the room settings that
    /// could not be read aside, for each account of the window, so that its
    /// rooms take the account's values again. Ones that can be read stay.
    pub(super) fn discard_lost_rooms(&mut self, cx: &mut Context<'_, Self>) {
        let lost = lost(cx);
        let mut answers = Vec::new();
        let mut asked = 0_usize;
        for model in self.accounts.iter().filter(|a| !a.removed) {
            if lost.get(&model.acct.to_string()) != Some(&true) {
                continue;
            }
            asked += 1;
            let (done, answer) = oneshot::channel();
            if model
                .handle
                .command(Command::DiscardRoomSettings { done })
                .is_ok()
            {
                answers.push(answer);
            }
        }
        if asked == 0 {
            self.refuse("Refused: no account's room settings are unread", cx);
            return;
        }
        cx.spawn(async move |this, cx| {
            let mut discarded = 0_usize;
            for answer in answers {
                if matches!(answer.await, Ok(Ok(()))) {
                    discarded += 1;
                }
            }
            let _updated = this.update(cx, |ws, cx| {
                ws.status = Some(if discarded == asked {
                    "Room settings discarded; rooms use their account's settings".into()
                } else {
                    StatusLine::failed("The room settings could not be discarded")
                });
                ws.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{BorrowAppContext as _, Entity, TestAppContext, VisualTestContext};
    use kyubi_matrix::account::actor::{AccountHandle, ActorGone};
    use kyubi_matrix::storage::AcctId;
    use kyubi_settings::rooms::RoomsText;
    use kyubi_settings::schema::FileFormat;
    use kyubi_settings::store::{Options, Settings};

    use super::super::preset_tests::account_one;
    use super::*;
    use crate::actions::DiscardUnreadRoomSettings;

    /// An actor that discards its room settings when told to.
    struct Discarding(AcctId);

    impl AccountHandle for Discarding {
        fn acct(&self) -> AcctId {
            self.0
        }

        fn command(&self, command: Command) -> Result<(), ActorGone> {
            if let Command::DiscardRoomSettings { done } = command {
                let _gone = done.send(Ok(()));
            }
            Ok(())
        }

        fn busy(&self) -> usize {
            0
        }
    }

    fn give(cx: &mut VisualTestContext, account: &str, rooms: RoomsText) {
        cx.update(|_, cx| {
            cx.update_global::<SettingsGlobal, _>(|settings, _| {
                settings.0.set_rooms(account, rooms).expect("taken");
            });
        });
        cx.run_until_parked();
    }

    /// The notice and the status line.
    fn said(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (String, String) {
        cx.run_until_parked();
        cx.update(|_, cx| {
            let ws = ws.read(cx);
            (
                ws.notice.clone().unwrap_or_default().to_string(),
                ws.status
                    .as_ref()
                    .map_or_else(String::new, |s| s.text().to_string()),
            )
        })
    }

    #[gpui::test]
    fn lost_room_settings_are_said_and_discarded_when_asked(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("kyubi-lost-rooms-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the config directory");
        let settings = Settings::load(Options {
            config: dir.clone(),
            machine_policy: None,
            env: kyubi_core::network::EnvFindings {
                whonix_workstation_file: false,
                whonix_marker_file: false,
                tails_version_file: false,
                tor_socks_vars: false,
            },
            new_file_format: FileFormat::Jsonc,
        })
        .expect("the settings load");
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(SettingsGlobal(settings));
        });
        let (ws, cx) = cx.add_window_view(Workspace::new);
        let acct = AcctId::new_random();
        ws.update(cx, |ws, _| {
            let mut model = account_one();
            model.acct = acct;
            model.handle = Arc::new(Discarding(acct));
            ws.accounts.push(model);
        });
        let acct = acct.to_string();
        let before = said(&ws, cx).0;

        give(cx, &acct, RoomsText::Missing);
        assert_eq!(said(&ws, cx).0, before, "nothing is lost");
        cx.dispatch_action(DiscardUnreadRoomSettings);
        assert!(said(&ws, cx).1.starts_with("Refused"));

        let part = r#"{ "rooms": { "!r:example.org": { "privacy.receipts.public": 3 } } }"#;
        give(cx, &acct, RoomsText::Text(part.to_owned()));
        assert!(said(&ws, cx).0.starts_with(SOME_LOST));
        cx.dispatch_action(DiscardUnreadRoomSettings);
        assert!(
            said(&ws, cx).1.starts_with("Refused"),
            "the rest can be read"
        );

        give(cx, &acct, RoomsText::Unread);
        let once = said(&ws, cx).0;
        assert!(once.starts_with(LOST));
        give(cx, &acct, RoomsText::Unread);
        assert_eq!(said(&ws, cx).0, once, "said once");
        cx.dispatch_action(DiscardUnreadRoomSettings);
        assert!(said(&ws, cx).1.starts_with("Room settings discarded"));
        let _removed = std::fs::remove_dir_all(&dir);
    }
}
