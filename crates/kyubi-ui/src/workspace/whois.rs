// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `/whois` ([D469](../../../../docs/architecture.md#decision-records)):
//! opens the profile of the person it names, as a click on their name does.
//! What that view asks a homeserver is its own rule (D440); this file asks
//! nobody anything.

use std::sync::Arc;

use gpui::{Context, Window};
use kyubi_feature_api::command_line::{Named, Parsed};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::mentions::{DraftText, MentionTo};
use kyubi_matrix::account::moderation::ModerationCommand;
use kyubi_matrix::account::rows::RoomKey;

use super::Workspace;
use super::people_commands::ask;
use super::staged::InPlace as _;
use super::status::StatusLine;

impl Workspace {
    /// Runs `/whois`, called `name`, typed as `body` in the focused panel of
    /// (`account`, `room`). The draft goes once the profile is open.
    pub(super) fn whois(
        &mut self,
        name: &str,
        (account, _): (usize, RoomKey),
        given: &Parsed,
        body: &DraftText,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(typed) = self.typed_in(body, window, cx) else {
            return;
        };
        let panel = self.layout.focused_panel().raw();
        let handle = self.accounts.get(account).filter(|model| !model.removed);
        let Some(handle) = handle.map(|model| Arc::clone(&model.handle)) else {
            return self.refuse("Refused: the account is not connected", cx);
        };
        let id = match given.named.first() {
            Some(Named::Mention(MentionTo::User(user))) => {
                let user = user.0;
                self.take_command(typed, window, cx);
                self.status = None;
                return self.open_person((Some(panel), Some(user)), false, window, cx);
            }
            Some(Named::Id(id)) => id.clone(),
            _ => {
                let why = "write that person's whole user ID, such as @carol:example.org";
                return self.refuse(format!("Refused: /{name}: {why}"), cx);
            }
        };
        let name = name.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let make = |done| Command::Moderation(ModerationCommand::Person { id, done });
            let found = ask(&handle, make).await;
            let _updated = this.in_place(cx, |this, window, cx| {
                match found {
                    // The user went on typing, or elsewhere.
                    Some(Some(_)) if !this.goes_on(&typed, window, cx) => this.went_on(&name, cx),
                    Some(Some(user)) => {
                        this.take_command(typed, window, cx);
                        this.status = None;
                        this.open_person((Some(panel), Some(user.0)), false, window, cx);
                    }
                    Some(None) => {
                        let why = format!("Refused: /{name}: that is no user ID");
                        this.status = Some(StatusLine::refused(why));
                    }
                    None => this.say("Refused: the account is not connected", cx),
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }
}
