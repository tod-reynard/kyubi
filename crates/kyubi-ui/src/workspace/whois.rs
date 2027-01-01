// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `/whois` ([D469](../../../../docs/architecture.md#decision-records)):
//! opens the profile of the person it names, as a click on their name or on a
//! link to them does. What that view asks a homeserver is its own rule (D440),
//! and it asks the profile's other accounts about nobody the panel's own
//! account has not met (PV-39, D714). This file asks nobody anything.

use std::sync::Arc;

use gpui::{Context, Window};
use kyubi_core::ids::{MatrixUri, UserId};
use kyubi_feature_api::command_line::{Named, Parsed};
use kyubi_matrix::account::actor::{AccountHandle, Command};
use kyubi_matrix::account::links::LinkCommand;
use kyubi_matrix::account::mentions::{DraftText, MentionTo};
use kyubi_matrix::account::rows::UserKey;

use super::Workspace;
use super::people_commands::ask;
use super::staged::InPlace as _;
use super::status::StatusLine;

/// Whom the command names, or why they have no profile here. The account
/// need not know them.
async fn named(handle: &Arc<dyn AccountHandle>, whom: Whom) -> Result<UserKey, String> {
    let href = match whom {
        Whom::Known(user) => return Ok(user),
        Whom::Link(href) => href,
    };
    let make = |done| Command::Links(LinkCommand::Person { href, done });
    let answer = ask(handle, make).await;
    answer
        .ok_or("the account is not connected")?
        .map_err(|why| why.to_string())
}

/// One person, as the command names them.
enum Whom {
    Known(UserKey),
    /// By a link to them, made from their whole user ID.
    Link(String),
}

impl Whom {
    fn of(named: &Named) -> Option<Self> {
        match named {
            Named::Mention(MentionTo::User(user)) => Some(Self::Known(*user)),
            Named::Id(id) => {
                let user = UserId::parse(id).ok()?;
                Some(Self::Link(MatrixUri::of_user(&user).format_matrix_to()))
            }
            Named::Mention(_) | Named::Pattern(_) => None,
        }
    }
}

impl Workspace {
    /// Runs `/whois`, called `name`, typed as `body` in the focused panel of
    /// `account`. The draft goes once the profile is open.
    pub(super) fn whois(
        &mut self,
        name: &str,
        account: usize,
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
        let Some(whom) = given.named.first().and_then(Whom::of) else {
            let why = "write that person's whole user ID, such as @carol:example.org";
            return self.refuse(format!("Refused: /{name}: {why}"), cx);
        };
        let name = name.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let found = named(&handle, whom).await;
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
