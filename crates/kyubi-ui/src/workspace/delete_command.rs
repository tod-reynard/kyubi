// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `/delete` ([D467](../../../../docs/architecture.md#decision-records)):
//! its words become a search for messages, which `deleting.rs` carries out
//! and asks about. Nothing is sent from this file.
//!
//! The draft stays in the composer until something was found, so a command
//! that finds nothing can be put right.

use std::sync::Arc;

use gpui::{Context, Window};
use kyubi_core::sweep::{Range, RangeProblem, range};
use kyubi_feature_api::command_line::{Named, Parsed};
use kyubi_matrix::account::actor::{AccountHandle, Command};
use kyubi_matrix::account::deleting::{Search, Who};
use kyubi_matrix::account::mentions::{DraftText, MentionTo};
use kyubi_matrix::account::moderation::ModerationCommand;
use kyubi_matrix::account::rows::RoomKey;

use super::Workspace;
use super::command_table::{ALL, DRY_RUN, LAST, PAST, REASON, TYPE, YES};
use super::deleting::{Of, Wanted};
use super::link_opener::LINK_WAITS;
use super::people_commands::ask;
use super::staged::InPlace as _;
use super::status::StatusLine;

/// Why `/delete` cannot tell how far back it goes.
const fn range_text(problem: RangeProblem) -> &'static str {
    match problem {
        RangeProblem::Missing => {
            "say how far back: --past with a time such as 2h, --last with a number, or --all"
        }
        RangeProblem::Both => "--all is everything, and goes with neither --past nor --last",
        RangeProblem::BadPast => "--past takes a time such as 30s, 5m, 2h, 1d or 1w",
        RangeProblem::BadLast => "--last takes a number of messages, 1 or more",
    }
}

/// How far back the command goes from `now_ms`.
fn range_given(given: &Parsed, now_ms: u64) -> Result<Range, &'static str> {
    range(given.text(PAST), given.text(LAST), given.has(ALL), now_ms).map_err(range_text)
}

/// The time by this machine's clock, in milliseconds since 1970.
pub(super) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|since| u64::try_from(since.as_millis()).ok())
        .unwrap_or_default()
}

/// Whose messages the command names. A whole user ID need not be of anybody
/// in the room: who left keeps their messages there.
async fn whose(handle: &Arc<dyn AccountHandle>, named: Vec<Named>) -> Result<Vec<Who>, String> {
    let mut who = Vec::new();
    for named in named {
        who.push(match named {
            Named::Mention(MentionTo::User(user)) => Who::User(user),
            Named::Mention(_) => return Err("one of those is no person".to_owned()),
            Named::Pattern(pattern) => Who::Pattern(pattern),
            Named::Id(id) => {
                let make = |done| Command::Moderation(ModerationCommand::Person { id, done });
                let user = ask(handle, make)
                    .await
                    .ok_or("the account is not connected")?;
                Who::User(user.ok_or("one of those is no user ID")?)
            }
        });
    }
    Ok(who)
}

impl Workspace {
    /// Carries out `/delete`, typed as `body` behind /`name` in the focused
    /// panel, which is bound to (`account`, `room`).
    pub(super) fn run_delete_command(
        &mut self,
        name: &str,
        (account, room): (usize, RoomKey),
        given: &Parsed,
        body: &DraftText,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.question_waits(self.layout.focused_panel().raw()) {
            return self.refuse(LINK_WAITS, cx);
        }
        let Some(typed) = self.typed_in(body, window, cx) else {
            return;
        };
        let range = match range_given(given, now_ms()) {
            Ok(range) => range,
            Err(why) => return self.refuse(format!("Refused: /{name}: {why}"), cx),
        };
        let Some((rooms, _)) = self.rooms_given(account, room, given, true) else {
            return self.refuse(
                format!("Refused: /{name}: this account is in no room of one of those addresses"),
                cx,
            );
        };
        let Some(handle) = self
            .accounts
            .get(account)
            .filter(|model| !model.removed)
            .map(|model| Arc::clone(&model.handle))
        else {
            return self.refuse("Refused: the account is not connected", cx);
        };
        let types = given.texts(TYPE).into_iter().map(str::to_owned).collect();
        let reason = given.text(REASON).unwrap_or(given.rest.text.as_str());
        let reason = reason.trim().to_owned();
        let (yes, dry) = (given.has(YES), given.has(DRY_RUN));
        let named = given.named.clone();
        let name = name.to_owned();
        let turn = self.people_commands.begin();
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let who = whose(&handle, named).await;
            let _updated = this.in_place(cx, |this, window, cx| {
                if !this.people_commands.end(turn) {
                    return;
                }
                this.data_revision += 1;
                cx.notify();
                match who {
                    Ok(_) if !this.goes_on(&typed, window, cx) => this.went_on(&name, cx),
                    Ok(who) => {
                        let search = Search {
                            rooms,
                            who,
                            range,
                            types,
                        };
                        let wanted = Wanted {
                            account,
                            of: Of::Described(search),
                            reason,
                            yes,
                            dry,
                            typed: Some(typed),
                        };
                        this.delete_messages(wanted, window, cx);
                    }
                    Err(why) => {
                        this.status = Some(StatusLine::refused(format!("Refused: /{name}: {why}")));
                    }
                }
            });
        })
        .detach();
    }
}
