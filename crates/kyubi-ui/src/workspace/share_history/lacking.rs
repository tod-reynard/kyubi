// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The notice of people who joined a room of a space the account invited
//! them to, and whom Kyubi has not sent the keys to all of its messages
//! ([D1105](../../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Sharing older messages](../../../../../docs/ui-and-keyboard.md#sharing-older-messages)).
//!
//! It stands over the room's composer, one notice for all of them.
//! `share_history::ShareMissing` shares with each as `share_history::Open`
//! does, but goes on by itself where the question would say nothing out of
//! the ordinary: this notice has said what goes. Where somebody's question
//! has a warning, it opens. `share_history::KeepMissing` takes the notice
//! away for these people.
//!
//! The account's actor says whom it names. This says what Kyubi knows, that
//! it did not send these keys: somebody else may have.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, IntoElement as _, ParentElement as _, Role, Styled as _, Window, div,
};
use kyubi_core::history_share::ShareYes;
use kyubi_matrix::account::actor::{AccountHandle, Command};
use kyubi_matrix::account::history_share::ahead::LackingKeys;
use kyubi_matrix::account::history_share::{HistoryCommand, ShareEnd, ShareOutcome};
use kyubi_matrix::account::rows::{RoomKey, UserKey};

use super::super::acting::counted;
use super::super::knocking_view::plain_name;
use super::super::labels::day;
use super::super::link_opener::LINK_WAITS;
use super::super::questions::Answer;
use super::super::share_history_view::unusual;
use super::super::staged::InPlace as _;
use super::{From, GONE, Whom, Workspace, actions, error_line, share};
use crate::theme::scaled;

/// How many people the notice names before it counts the rest.
const NAMED: usize = 5;

/// What stands under the notice's title.
const FOR_GOOD: &str = "You can share them now. You can't take that back.";

/// The people of each room, as the account's actor last told them.
#[derive(Default)]
pub(super) struct Lacking {
    people: HashMap<(usize, RoomKey), Vec<LackingKeys>>,
    /// The rooms whose keys are on their way to them.
    sharing: HashSet<(usize, RoomKey)>,
}

impl Lacking {
    fn at(&self, at: (usize, RoomKey)) -> &[LackingKeys] {
        self.people.get(&at).map_or(&[], Vec::as_slice)
    }

    pub(super) fn forget_account(&mut self, account: usize) {
        self.people.retain(|(a, _), _| *a != account);
        self.sharing.retain(|(a, _)| *a != account);
    }
}

/// The view model of the notice: nobody by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LackingKeysSnap {
    /// The people's interned keys.
    pub people: Vec<u64>,
    /// Whether the keys are on their way.
    pub sharing: bool,
}

/// What Kyubi has not sent somebody.
fn lacks(person: &LackingKeys) -> String {
    person.last_ms.and_then(day).map_or_else(
        || "older messages".to_owned(),
        |day| format!("messages since {day}"),
    )
}

/// What came of sharing with one person.
enum Went {
    Shared,
    /// The question has a warning first.
    Asks,
    Not(ShareOutcome),
    /// The account stopped.
    Gone,
}

/// Shares with `user`, whom the notice names. What is not out of the ordinary
/// is agreed to: the notice has said what goes, and to whom.
async fn share_named(handle: &Arc<dyn AccountHandle>, room: RoomKey, user: UserKey) -> Went {
    let mut outcome = share(handle, room, user, ShareYes::NotAsked).await;
    if let Some(Ok(ShareEnd::Ask(mentions))) = outcome {
        if !unusual(&mentions).is_empty() {
            return Went::Asks;
        }
        outcome = share(handle, room, user, ShareYes::Answered(mentions)).await;
    }
    match outcome {
        Some(Ok(ShareEnd::Sent { .. })) => Went::Shared,
        // Something changed between the two.
        Some(Ok(ShareEnd::Ask(_))) => Went::Asks,
        Some(outcome) => Went::Not(outcome),
        None => Went::Gone,
    }
}

impl Workspace {
    /// `AccountEvent::LackingKeys` from account `account`'s actor: everybody
    /// the notice of `room` names now.
    pub(in super::super) fn keys_lacking(
        &mut self,
        account: usize,
        room: RoomKey,
        people: Vec<LackingKeys>,
        cx: &mut Context<'_, Self>,
    ) {
        let lacking = &mut self.share_history.lacking;
        if people.is_empty() {
            lacking.people.remove(&(account, room));
        } else {
            lacking.people.insert((account, room), people);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Whether the focused timeline has the notice.
    pub(in super::super) fn has_lacking_keys(&self) -> bool {
        self.focused_timeline().is_some_and(|(_, account, room)| {
            !self.share_history.lacking.at((account, room)).is_empty()
        })
    }

    /// The people the focused timeline's notice names.
    fn lacking_here(
        &mut self,
        cx: &mut Context<'_, Self>,
    ) -> Option<((usize, RoomKey), Vec<UserKey>)> {
        let at = self
            .focused_timeline()
            .map(|(_, account, room)| (account, room));
        let lacking = &self.share_history.lacking;
        let people = |at| lacking.at(at).iter().map(|person| person.user).collect();
        let found = at.map(|at| (at, people(at)));
        let why = match found {
            Some((_, people)) if Vec::is_empty(&people) => {
                "Refused: nobody you invited lacks keys here, as far as Kyubi knows"
            }
            Some((at, _)) if lacking.sharing.contains(&at) => {
                "Refused: the older messages are being shared"
            }
            Some(found) => return Some(found),
            None => "Refused: choose from the room's timeline",
        };
        self.refuse(why, cx);
        None
    }

    /// `share_history::ShareMissing`.
    pub(super) fn share_missing(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if self.holds_the_keys() || self.question_waits(panel.raw()) {
            return self.refuse(LINK_WAITS, cx);
        }
        let Some((at, people)) = self.lacking_here(cx) else {
            return;
        };
        let (account, room) = at;
        let Some(handle) = self.handle_of(account) else {
            return self.refuse(format!("Refused: {GONE}"), cx);
        };
        let stand = Box::new(self.stand(panel, window, cx));
        self.share_history.lacking.sharing.insert(at);
        self.share_history.pending += 1;
        self.status = None;
        self.notice = None;
        self.data_revision += 1;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let mut shared = 0;
            let mut asks = None;
            let mut failed = None;
            for user in people {
                match share_named(&handle, room, user).await {
                    Went::Shared => shared += 1,
                    Went::Asks => asks = asks.or(Some(user)),
                    Went::Not(outcome) => failed = outcome.err(),
                    Went::Gone => break,
                }
            }
            let _updated = this.in_place(cx, |this, window, cx| {
                this.share_history.pending = this.share_history.pending.saturating_sub(1);
                this.share_history.lacking.sharing.remove(&at);
                this.data_revision += 1;
                cx.notify();
                if shared > 0 {
                    let who = counted(shared, "person", "people");
                    this.notice = Some(format!("Older messages shared with {who}").into());
                }
                if let Some(error) = failed {
                    this.status = Some(error_line("", error));
                }
                if let Some(user) = asks {
                    this.ask_to_share(at, Whom::User(user), From::Panel(stand), window, cx);
                }
            });
        })
        .detach();
    }

    /// `share_history::KeepMissing`.
    pub(super) fn keep_missing(&mut self, cx: &mut Context<'_, Self>) {
        let Some((at, people)) = self.lacking_here(cx) else {
            return;
        };
        let (account, room) = at;
        let sent = self.handle_of(account).is_some_and(|handle| {
            let command = Command::ShareHistory(HistoryCommand::KeepMissing { room, people });
            handle.command(command).is_ok()
        });
        if !sent {
            return self.refuse(format!("Refused: {GONE}"), cx);
        }
        self.share_history.lacking.people.remove(&at);
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// The notice of a room, for its timeline's snapshot.
    pub(in super::super) fn lacking_keys_snap(
        &self,
        account: usize,
        room: RoomKey,
    ) -> Option<LackingKeysSnap> {
        let lacking = &self.share_history.lacking;
        let people = lacking.at((account, room));
        (!people.is_empty()).then(|| LackingKeysSnap {
            people: people.iter().map(|person| person.user.0).collect(),
            sharing: lacking.sharing.contains(&(account, room)),
        })
    }

    /// The notice of (account, room), in panel `p`.
    pub(in super::super) fn render_lacking_keys(
        &self,
        p: u64,
        account: usize,
        room: RoomKey,
    ) -> Option<AnyElement> {
        let lacking = &self.share_history.lacking;
        let people = lacking.at((account, room));
        let first = people.first()?;
        let base = format!("kyubi.panel.timeline.{p}.lacking_keys");
        let name = |person: &LackingKeys| {
            let name = person.name.as_deref().and_then(plain_name);
            name.unwrap_or_else(|| "Somebody without a name".to_owned())
        };
        let model = self.accounts.get(account)?;
        let space = Self::timeline_entry(model, first.space)
            .filter(|_| people.iter().all(|person| person.space == first.space))
            .and_then(|entry| plain_name(&entry.name))
            .unwrap_or_else(|| "a space of yours".to_owned());
        let alone = people.len() == 1;
        let title = if alone {
            format!(
                "{}, whom you invited to {space}, has no keys from you to {} here",
                name(first),
                lacks(first)
            )
        } else {
            format!(
                "{} you invited to {space} have no keys from you to older messages here",
                counted(people.len(), "person", "people")
            )
        };
        let listed = people.iter().take(NAMED).enumerate().map(|(at, person)| {
            let id = self.sharing_id(&person.user_id, &format!("{base}-{at}"));
            if alone {
                return id;
            }
            let said = format!("{}: {}", name(person), lacks(person));
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(scaled(6.))
                .text_size(scaled(12.5))
                .child(crate::emoji::text(said))
                .child(id)
        });
        let more = people.len().saturating_sub(NAMED);
        let names: Vec<String> = people.iter().take(NAMED).map(name).collect();
        let sharing = lacking.sharing.contains(&(account, room));
        let label = if alone {
            format!("{title}. {FOR_GOOD}")
        } else {
            format!("{title}: {}. {FOR_GOOD}", names.join(", "))
        };
        let answers = vec![
            Answer::strong("share", "Share them".to_owned(), actions::ShareMissing),
            Answer::plain("not_now", "Not now".to_owned(), actions::KeepMissing),
        ];
        Some(
            self.question(Role::Alert, &base, label)
                .child(Self::sharing_title(title))
                .children(listed)
                .when(more > 0, |d| {
                    d.child(self.question_note(format!("and {more} more")))
                })
                .when(!sharing, |d| {
                    d.child(self.question_note(FOR_GOOD)).child(self.answers(
                        p,
                        &base,
                        answers,
                        &[],
                    ))
                })
                .when(sharing, |d| {
                    d.child(self.sharing_status(&base, "Sharing the keys…"))
                })
                .into_any_element(),
        )
    }
}
