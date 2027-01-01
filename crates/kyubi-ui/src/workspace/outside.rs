// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a link from outside Kyubi opens, once the user has said that it is
//! to open and as which account
//! ([D711](../../../../docs/architecture.md#decision-records)): what a click
//! on it in one of that account's rooms does. The question is the stage's
//! (`crate::stage`, `outside.rs`), and so is the one about joining a room.

use gpui::{Context, Window};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::links::{LinkCommand, LinkTarget, link_reply};
use kyubi_matrix::account::person::PersonIn;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;
use tokio::sync::oneshot;

use super::Workspace;
use super::link_opener::LINK_DONE;
use super::rich_rows::names_a_person;
use super::staged::InPlace as _;
use crate::accounts::Text;

/// Said where the account has stopped or left the window.
const NOT_CONNECTED: &str = "Refused: the account is not connected";

impl Workspace {
    /// The accounts the window has, in their order.
    pub(crate) fn accounts_to_ask(&self) -> Vec<AcctId> {
        let live = self.accounts.iter().filter(|a| !a.removed);
        live.map(|a| a.acct).collect()
    }

    fn live_account(&self, acct: AcctId) -> Option<usize> {
        self.accounts
            .iter()
            .position(|a| !a.removed && a.acct == acct)
    }

    /// What `acct` is called, drawn and in a label.
    pub(crate) fn account_called(&self, acct: AcctId) -> Text {
        match self.live_account(acct) {
            Some(index) => self.account_title(index),
            None => "an account that is gone".to_owned().into(),
        }
    }

    /// Opens the `matrix:` link `href` as `acct`, which the user chose for it.
    /// With `confirmed` they agreed to join the room, too.
    pub(crate) fn follow_from_outside(
        &mut self,
        acct: AcctId,
        href: String,
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(account) = self.live_account(acct) else {
            return self.say(NOT_CONNECTED, cx);
        };
        if names_a_person(&href) {
            return self.person_from_outside(account, href, window, cx);
        }
        let (done, answer) = link_reply();
        let command = Command::Links(LinkCommand::Open {
            href: href.clone(),
            confirmed,
            reason: None,
            // Asked only of a chat, which no link from outside starts.
            own: None,
            done,
        });
        if !self.tell_account(account, command) {
            return self.say(NOT_CONNECTED, cx);
        }
        let asked = self.asked_at(self.layout.focused_panel());
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.in_place(cx, |this, window, cx| {
                let there = this.still_asking(asked);
                match outcome {
                    Ok(Ok(LinkTarget::Room { room, event })) if there => {
                        this.status = None;
                        this.open_room_later(account, room, OpenKind::Target, window, cx);
                        this.go_to_linked(account, room, event, window, cx);
                    }
                    // The user went elsewhere while the answer was under way.
                    // What they agreed to is done all the same.
                    Ok(Ok(LinkTarget::Room { .. })) => {
                        if confirmed {
                            this.status = Some(LINK_DONE.into());
                        }
                    }
                    Ok(Ok(LinkTarget::AskJoin)) => {
                        if let Some(stage) = this.stage() {
                            window.defer(cx, move |window, cx| {
                                let _gone = stage.update(cx, |stage, cx| {
                                    stage.ask_join_from_outside(acct, href, there, window, cx);
                                });
                            });
                        }
                    }
                    // A link to a person never comes here.
                    Ok(Ok(LinkTarget::AskChat { .. })) => {}
                    Ok(Err(e)) => this.status = Some(format!("Refused: {e}").into()),
                    Err(_gone) => this.status = Some(NOT_CONNECTED.into()),
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    fn tell_account(&self, account: usize, command: Command) -> bool {
        self.accounts
            .get(account)
            .is_some_and(|model| model.handle.command(command).is_ok())
    }

    /// Shows the person `href` names (D714).
    fn person_from_outside(
        &mut self,
        account: usize,
        href: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(room) = self.room_to_meet_in(account) else {
            return self.say("Refused: the account has no room to show a person from", cx);
        };
        let (done, answer) = oneshot::channel();
        let command = Command::Links(LinkCommand::Person { href, done });
        if !self.tell_account(account, command) {
            return self.say(NOT_CONNECTED, cx);
        }
        let from = self.layout.focused_panel();
        let asked = self.asked_at(from);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.in_place(cx, |this, window, cx| match outcome {
                Ok(Ok(_)) if !this.still_asking(asked) => {}
                Ok(Ok(user)) => {
                    this.status = None;
                    this.show_person((account, PersonIn { room, user }), from, false, window, cx);
                    cx.notify();
                }
                Ok(Err(e)) => this.say(format!("Refused: {e}"), cx),
                Err(_gone) => this.say(NOT_CONNECTED, cx),
            });
        })
        .detach();
    }

    /// The room that a person from outside is shown in the view of, since a
    /// profile is always one of a room: the one in the focused panel, or else
    /// the first the account lists.
    fn room_to_meet_in(&self, account: usize) -> Option<RoomKey> {
        let here = self.panel_room(self.layout.focused_panel());
        let here = here
            .filter(|(whose, _)| *whose == account)
            .map(|(_, room)| room);
        let rooms = &self.accounts.get(account)?.rooms;
        here.into_iter()
            .chain(rooms.iter().filter(|r| !r.space).map(|r| r.room))
            .find(|room| !self.not_joined_yet(account, *room))
    }
}
