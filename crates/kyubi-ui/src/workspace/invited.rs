// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The desktop notification of an invitation
//! ([D1248](../../../../docs/architecture.md#decision-records)).
//!
//! An account says once that it was invited to a room. Whether a notification
//! goes out, and whether it names anybody, is the core's answer
//! (`kyubi_core::invite_notice`, IN-1 to IN-3), over the settings, the mutes
//! and the quiet hours. An account has one notification of invitations at
//! most: the next one takes its place. Using it opens the Invites tab. The
//! tab and its number know nothing of any of this.

use gpui::{App, Context, Window};
use kyubi_core::inbox::{Tab, Turn};
use kyubi_core::invite_notice::{Invited, Inviters, Notice, invite_notice};
use kyubi_core::quiet::quiet_reason;
use kyubi_matrix::account::invited::Invitation;
use kyubi_settings::groups::{self, InviteNotices};
use kyubi_settings::store::{Context as SettingsContext, Place};

use super::Workspace;
use super::notifier::do_not_disturb;
use super::quiet::now;
use crate::notify;
use crate::settings::SettingsGlobal;

/// What a notification of one invitation that names nobody says.
const ONE: &str = "You were invited to a room";

/// What one of several says.
const SEVERAL: &str = "You were invited to several rooms";

/// What a notification of one invitation says: who invites, where it is named,
/// and the room, where that is and the room has a name.
fn words(sender: Option<&str>, room: Option<&str>) -> String {
    let sender = sender.filter(|name| !name.is_empty());
    let room = room.filter(|name| !name.is_empty());
    match (sender, room) {
        (None, _) => ONE.to_owned(),
        (Some(sender), None) => format!("{sender} invited you to a room"),
        (Some(sender), Some(room)) => format!("{sender} invited you to {room}"),
    }
}

impl Workspace {
    /// Takes an invitation that came to account `account`, and posts what the
    /// core answers.
    pub(super) fn invited(
        &mut self,
        account: usize,
        invitation: &Invitation,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(model) = self.accounts.get(account).filter(|model| !model.removed) else {
            return;
        };
        let room = invitation.room;
        let settings = &invitation.settings;
        let quiet = self.quiet_facts(account, room, invitation.hours, cx);
        let of = Invited {
            known: invitation.known,
            own: invitation.own && !settings.from_own_accounts,
            inviters: self.inviters(account, cx),
            enabled: settings.enabled,
            muted: model.muted_by_level
                || self.account_mute_holds(account)
                || self.room_is_muted(account, room),
            quiet_hours: quiet_reason(&quiet).is_some(),
            do_not_disturb: do_not_disturb(cx),
            content: settings.content,
            show_room: settings.show_room,
        };
        let row = self.notifier.invites.get(&account).copied();
        let (notice, row) = invite_notice(of, row, now(cx));
        if let Some(row) = row {
            self.notifier.invites.insert(account, row);
        }
        let (title, names_id) = match notice {
            Notice::Silent(_) => return,
            Notice::One { sender, room } => {
                let said = words(
                    sender.then_some(invitation.sender_name.as_str()),
                    room.then_some(invitation.room_name.as_str()),
                );
                (said, sender && !invitation.sender_named)
            }
            Notice::Several => (SEVERAL.to_owned(), false),
        };
        // Only the account's label, never its user ID (D96).
        let label = match self.accounts.get(account) {
            Some(model) if settings.show_account => model.label.clone(),
            _ => String::new(),
        };
        let place = (self.window.as_u64(), self.profile_number);
        let said = (title, label);
        let (tag, id) = self.notifier.post_invites(place, (account, room), said, cx);
        if names_id {
            // The desktop shows a user ID where there is no name; a snapshot
            // holds none (D25).
            self.notifier.said_without_names(ONE);
        }
        notify::route(tag, self.window, &cx.entity(), id, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// `notifications.messages.invites` of account `account`. Where it cannot be read
    /// nobody is told, as of a request to join.
    fn inviters(&self, account: usize, cx: &App) -> Inviters {
        let setting = |settings: &SettingsGlobal| {
            let acct = self.accounts.get(account)?.acct.to_string();
            let stack = settings.0.stack(&SettingsContext::Account {
                account: &acct,
                place: Place::Account,
            });
            stack.ok()?.group::<groups::Notifications>().ok()
        };
        let invites = match cx.try_global::<SettingsGlobal>() {
            Some(settings) => setting(settings).map_or(InviteNotices::None, |group| group.invites),
            None => InviteNotices::default(),
        };
        match invites {
            InviteNotices::All => Inviters::All,
            InviteNotices::Known => Inviters::Known,
            InviteNotices::None => Inviters::None,
        }
    }

    /// Shows the invitations, for a notification of them.
    pub(super) fn open_invites(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.turn_inbox(Turn::Tab(Tab::Invites), cx);
        self.open_inbox(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::words;

    /// A name that is missing is never an empty gap in the line.
    #[test]
    fn the_words_name_who_and_where_only_as_far_as_known() {
        assert_eq!(words(None, Some("Chess")), "You were invited to a room");
        assert_eq!(words(Some(""), Some("Chess")), "You were invited to a room");
        assert_eq!(words(Some("Ada"), None), "Ada invited you to a room");
        assert_eq!(words(Some("Ada"), Some("")), "Ada invited you to a room");
        assert_eq!(
            words(Some("Ada"), Some("Chess")),
            "Ada invited you to Chess"
        );
    }
}
