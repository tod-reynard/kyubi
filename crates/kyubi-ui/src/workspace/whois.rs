// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `/whois` ([D469](../../../../docs/architecture.md#decision-records)):
//! opens the profile of the person it names, as a click on their name does.
//! What that view asks a homeserver is its own rule (D440); this file asks
//! nobody anything but the account's own server who is in the room.

use std::sync::Arc;

use gpui::{Context, Window};
use kyubi_feature_api::command_line::{Named, Parsed};
use kyubi_matrix::account::actor::AccountHandle;
use kyubi_matrix::account::members::{Member, Membership};
use kyubi_matrix::account::mentions::{DraftText, MentionTo};
use kyubi_matrix::account::rows::{RoomKey, UserKey};

use super::Workspace;
use super::people_commands::everybody_in;
use super::staged::InPlace as _;
use super::status::StatusLine;

/// Whom the command names, or why their profile is not opened. Only somebody
/// who is in `room` is: the view asks the profile's other accounts about the
/// rooms they share with that person, which would tell their homeservers of a
/// stranger nobody of the profile has met.
async fn in_the_room(
    handle: &Arc<dyn AccountHandle>,
    room: RoomKey,
    whom: &Named,
) -> Result<UserKey, &'static str> {
    let members = everybody_in(handle, room)
        .await
        .ok_or("the members of this room could not be read")?;
    let named = |member: &&Member| match whom {
        Named::Mention(MentionTo::User(user)) => member.user == *user,
        Named::Id(id) => member.user_id == *id,
        Named::Mention(_) | Named::Pattern(_) => false,
    };
    members
        .iter()
        .find(named)
        .filter(|member| member.membership == Membership::Joined)
        .map(|member| member.user)
        .ok_or("that person is not in this room")
}

impl Workspace {
    /// Runs `/whois`, called `name`, typed as `body` in the focused panel of
    /// (`account`, `room`). The draft goes once the profile is open.
    pub(super) fn whois(
        &mut self,
        name: &str,
        (account, room): (usize, RoomKey),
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
        let whom = given.named.first();
        let Some(whom @ (Named::Mention(MentionTo::User(_)) | Named::Id(_))) = whom else {
            let why = "write that person's whole user ID, such as @carol:example.org";
            return self.refuse(format!("Refused: /{name}: {why}"), cx);
        };
        let whom = whom.clone();
        let name = name.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let found = in_the_room(&handle, room, &whom).await;
            let _updated = this.in_place(cx, |this, window, cx| {
                match found {
                    // The user went on typing, or elsewhere.
                    Ok(_) if !this.goes_on(&typed, window, cx) => this.went_on(&name, cx),
                    Ok(user) => {
                        this.take_command(typed, window, cx);
                        this.status = None;
                        this.open_person((Some(panel), Some(user.0)), false, window, cx);
                    }
                    Err(why) => {
                        this.status = Some(StatusLine::refused(format!("Refused: /{name}: {why}")));
                    }
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }
}
