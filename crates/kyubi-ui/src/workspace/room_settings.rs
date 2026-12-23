// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An account's own room settings that could not be read (D146). They are
//! sealed, so the user cannot repair the file: the safest values apply to
//! the account's rooms (D147), the window says so, and
//! `workspace::DiscardUnreadRoomSettings` starts again without them.

use std::collections::BTreeSet;

use gpui::Context;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::room_settings::Discarded;
use kyubi_settings::store::FileId;
use tokio::sync::oneshot;

use super::Workspace;
use super::status::StatusLine;
use crate::settings::SettingsGlobal;

/// Said when an account's sealed room settings, or a part of them, are lost.
const LOST: &str = "An account's room settings could not all be read, so the safest values are \
                    in use. The command \u{201c}Discard unread room settings\u{201d} starts \
                    again without them.";

/// The accounts, by `acct-id`, whose sealed room settings could not be read
/// in full.
pub(super) fn lost(cx: &gpui::App) -> BTreeSet<String> {
    let Some(settings) = cx.try_global::<SettingsGlobal>() else {
        return BTreeSet::new();
    };
    let account = |id: &FileId| match id {
        FileId::Rooms(account) => Some(account.clone()),
        _ => None,
    };
    settings.0.unread_files().filter_map(account).collect()
}

impl Workspace {
    /// Says so when an account's room settings turn out to be lost, once for
    /// each. Its actor reads them after the window opened, so this runs
    /// whenever the settings change.
    pub(super) fn say_lost_rooms(&mut self, cx: &mut Context<'_, Self>) {
        let lost = lost(cx);
        if !lost.is_subset(&self.lost_rooms) {
            self.notice = Some(match self.notice.take() {
                None => StatusLine::failed(LOST),
                Some(said) if said.contains(LOST) => said,
                Some(said) => StatusLine::failed(format!("{LOST} {said}")),
            });
            cx.notify();
        }
        self.lost_rooms = lost;
    }

    /// `workspace::DiscardUnreadRoomSettings`: sets the room settings that
    /// could not be read aside, for each account of the window, so that its
    /// rooms take the account's values again. Settings that can be read in
    /// full stay, and so do ones that open when they are tried once more.
    pub(super) fn discard_lost_rooms(&mut self, cx: &mut Context<'_, Self>) {
        let lost = lost(cx);
        let mut answers = Vec::new();
        let mut asked = 0_usize;
        for model in self.accounts.iter().filter(|a| !a.removed) {
            if !lost.contains(&model.acct.to_string()) {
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
            let mut done = Vec::new();
            for answer in answers {
                if let Ok(Ok(discarded)) = answer.await {
                    done.push(discarded);
                }
            }
            let _updated = this.update(cx, |ws, cx| {
                ws.status = Some(if done.len() != asked {
                    StatusLine::failed("The room settings could not be discarded")
                } else if done.contains(&Discarded::SetAside) {
                    "Room settings discarded; rooms use their account's settings".into()
                } else {
                    "The room settings could be read this time and are in use again".into()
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
    struct Discarding(AcctId, Discarded);

    impl AccountHandle for Discarding {
        fn acct(&self) -> AcctId {
            self.0
        }

        fn command(&self, command: Command) -> Result<(), ActorGone> {
            if let Command::DiscardRoomSettings { done } = command {
                let _gone = done.send(Ok(self.1));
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
                ws.notice.as_deref().unwrap_or_default().to_owned(),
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
            model.handle = Arc::new(Discarding(acct, Discarded::SetAside));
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
        let once = said(&ws, cx).0;
        assert!(once.starts_with(LOST));
        give(cx, &acct, RoomsText::Unread);
        assert_eq!(said(&ws, cx).0, once, "said once");
        cx.dispatch_action(DiscardUnreadRoomSettings);
        assert!(said(&ws, cx).1.starts_with("Room settings discarded"));

        ws.update(cx, |ws, _| {
            let id = ws.accounts[0].acct;
            ws.accounts[0].handle = Arc::new(Discarding(id, Discarded::ReadAgain));
        });
        cx.dispatch_action(DiscardUnreadRoomSettings);
        assert!(said(&ws, cx).1.contains("in use again"));
        let _removed = std::fs::remove_dir_all(&dir);
    }
}
