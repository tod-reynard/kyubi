// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What an invitation to a space shares ahead of the space's rooms, in the
//! question before it goes out
//! ([D1104, D1106](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Sharing older messages](../../../../docs/ui-and-keyboard.md#sharing-older-messages)).
//!
//! Before the question about an invitation to a space opens (`acting.rs`),
//! the account's actor says which rooms can go along. Where there are any,
//! the question names their number with a box to tick
//! (`share_ahead::ToggleAll`), lists them once the user wants to choose
//! (`share_ahead::ShowRooms`, then `share_ahead::ToggleRoom`), and asks what
//! happens with messages that are written before the person joins
//! (`share_ahead::Choose`), which starts with the setting
//! `security.encryption.share_after_join`. The choice goes with the invitation
//! itself: the actor sends nothing of a room before the homeserver took the
//! invitation.
//!
//! No person, room or space is in a log line, and none by name in the
//! snapshot.

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui::{App, Context, InteractiveElement, ScrollStrategy, UniformListScrollHandle, Window};
use kyubi_core::history_ahead::AfterJoin;
use kyubi_core::moderation::Act;
use kyubi_core::navigator::Step;
use kyubi_core::tasks::Item;
use kyubi_matrix::account::actor::{AccountHandle, Command};
use kyubi_matrix::account::history_share::HistoryCommand;
use kyubi_matrix::account::history_share::ahead::{AheadChoice, AheadPlan, AheadRun, AheadStep};
use kyubi_matrix::account::rows::{RoomKey, UserKey};
use kyubi_settings::groups::ShareAfterJoin;
use kyubi_settings::store::{Context as SettingsContext, Place};

use super::acting::Target;
use super::people_commands::ask;
use super::room_commands::Which;
use super::status::StatusLine;
use super::tasks::{About, What, with_ways};
use super::{Workspace, move_in};
use crate::settings::SettingsGlobal;

/// The actions about what goes along with an invitation (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold plain values"
    )]

    use gpui::Action;
    use kyubi_settings::groups::ShareAfterJoin;
    use schemars::JsonSchema;
    use serde::Deserialize;

    gpui::actions!(
        share_ahead,
        [
            /// Share the older messages of all the rooms with the
            /// invitation, or of none.
            ToggleAll,
            /// List the rooms whose older messages go with the invitation,
            /// to choose among them, or put the list away.
            ShowRooms,
            /// Go to the next room of the list.
            NextRoom,
            /// Go to the previous room of the list.
            PrevRoom,
            /// Go to the next choice of what happens with messages written
            /// before the person joins.
            NextChoice,
            /// Go to the previous choice of what happens with messages
            /// written before the person joins.
            PrevChoice,
        ]
    );

    /// Take a room's older messages in, or leave them out.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = share_ahead)]
    pub struct ToggleRoom {
        /// The room's place in the list, from 0; the selected one when
        /// absent.
        #[serde(default)]
        pub at: Option<usize>,
    }

    /// Choose what happens with messages written before the person joins.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = share_ahead)]
    pub struct Choose {
        /// `ask`, `with-my-next-message`, `when-they-join` or `never`.
        pub after: ShareAfterJoin,
    }
}

/// Listens to the actions above on the workspace's root.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &mut Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(|this, _: &actions::ToggleAll, _, cx| {
        this.change_ahead(cx, |ahead| {
            let all = ahead.ticked() == ahead.rooms.len();
            for (_, ticked) in &mut ahead.rooms {
                *ticked = !all;
            }
        });
    }))
    .on_action(cx.listener(|this, _: &actions::ShowRooms, _, cx| {
        this.change_ahead(cx, |ahead| ahead.open = !ahead.open);
    }))
    .on_action(cx.listener(|this, _: &actions::NextRoom, _, cx| {
        this.change_ahead(cx, |ahead| ahead.step_room(Step::Next));
    }))
    .on_action(cx.listener(|this, _: &actions::PrevRoom, _, cx| {
        this.change_ahead(cx, |ahead| ahead.step_room(Step::Prev));
    }))
    .on_action(cx.listener(|this, a: &actions::ToggleRoom, _, cx| {
        let named = a.at;
        this.change_ahead(cx, |ahead| ahead.toggle(named));
    }))
    .on_action(cx.listener(|this, _: &actions::NextChoice, _, cx| {
        this.change_ahead(cx, |ahead| ahead.step_choice(Step::Next));
    }))
    .on_action(cx.listener(|this, _: &actions::PrevChoice, _, cx| {
        this.change_ahead(cx, |ahead| ahead.step_choice(Step::Prev));
    }))
    .on_action(cx.listener(|this, a: &actions::Choose, _, cx| {
        let after = a.after;
        this.change_ahead(cx, |ahead| ahead.after = after);
    }))
}

/// The choices, in the order they are offered: the default first.
pub(super) const CHOICES: [ShareAfterJoin; 4] = [
    ShareAfterJoin::Ask,
    ShareAfterJoin::WithMyNextMessage,
    ShareAfterJoin::WhenTheyJoin,
    ShareAfterJoin::Never,
];

/// A choice by the name its setting has.
pub(super) const fn choice_name(after: ShareAfterJoin) -> &'static str {
    match after {
        ShareAfterJoin::Ask => "ask",
        ShareAfterJoin::WithMyNextMessage => "with-my-next-message",
        ShareAfterJoin::WhenTheyJoin => "when-they-join",
        ShareAfterJoin::Never => "never",
    }
}

const fn core_choice(after: ShareAfterJoin) -> AfterJoin {
    match after {
        ShareAfterJoin::Ask => AfterJoin::Ask,
        ShareAfterJoin::WithMyNextMessage => AfterJoin::WithMyNextMessage,
        ShareAfterJoin::WhenTheyJoin => AfterJoin::WhenTheyJoin,
        ShareAfterJoin::Never => AfterJoin::Never,
    }
}

/// Whether rooms could share something, but with nobody, since none of the
/// people has an identity.
fn nobody_to_share_with(plans: &[AheadPlan]) -> bool {
    let mut open = plans.iter().filter(|plan| !plan.rooms.is_empty());
    let mut people = plans.iter().flat_map(|plan| &plan.people);
    open.any(|plan| !plan.people.is_empty()) && people.all(|(_, identity)| identity.is_none())
}

/// What an invitation shares ahead, as its question shows it.
pub(super) struct Ahead {
    plans: Vec<AheadPlan>,
    /// The rooms of all plans, each once, and whether each is ticked.
    pub(super) rooms: Vec<(RoomKey, bool)>,
    /// What happens to messages that come later.
    pub(super) after: ShareAfterJoin,
    /// Whether the rooms are listed.
    pub(super) open: bool,
    /// The room the keys are on.
    pub(super) selected: usize,
    pub(super) scroll: UniformListScrollHandle,
}

impl Ahead {
    /// What the question shows of `plans`; none where no room can go along,
    /// or to nobody.
    fn of(plans: Vec<AheadPlan>, after: ShareAfterJoin) -> Option<Self> {
        let gets = |plan: &AheadPlan| plan.people.iter().any(|(_, identity)| identity.is_some());
        let plans: Vec<AheadPlan> = plans
            .into_iter()
            .filter(|plan| !plan.rooms.is_empty() && gets(plan))
            .collect();
        let mut seen = BTreeSet::new();
        let rooms: Vec<(RoomKey, bool)> = plans
            .iter()
            .flat_map(|plan| &plan.rooms)
            .filter(|room| seen.insert(room.0))
            .map(|room| (*room, true))
            .collect();
        (!rooms.is_empty()).then(|| Self {
            plans,
            rooms,
            after,
            open: false,
            selected: 0,
            scroll: UniformListScrollHandle::new(),
        })
    }

    pub(super) fn ticked(&self) -> usize {
        self.rooms.iter().filter(|(_, ticked)| *ticked).count()
    }

    /// How many more rooms there are, which can't go along.
    pub(super) fn left_out(&self) -> usize {
        self.plans.iter().map(|plan| plan.left_out).sum()
    }

    /// How many of the people get nothing, for want of an identity.
    pub(super) fn without_identity(&self) -> usize {
        let people = self.plans.iter().flat_map(|plan| &plan.people);
        let without: BTreeSet<u64> = people
            .filter(|(_, identity)| identity.is_none())
            .map(|(person, _)| person.0)
            .collect();
        without.len()
    }

    /// What goes with the invitations. A room that is not ticked is named as
    /// well: its own notice asks later (D1105).
    pub(super) fn choices(&self) -> Vec<Arc<AheadChoice>> {
        let ticked = |room: &RoomKey| self.rooms.contains(&(*room, true));
        self.plans
            .iter()
            .map(|plan| {
                Arc::new(AheadChoice {
                    space: plan.space,
                    rooms: plan.rooms.iter().map(|r| (*r, ticked(r))).collect(),
                    after_join: core_choice(self.after),
                    people: plan
                        .people
                        .iter()
                        .filter_map(|(person, identity)| Some((*person, (*identity)?)))
                        .collect(),
                })
            })
            .collect()
    }

    fn step_room(&mut self, step: Step) {
        if !self.open {
            return;
        }
        if let Some(to) = move_in(Some(self.selected), self.rooms.len(), step) {
            self.selected = to;
            self.scroll.scroll_to_item(to, ScrollStrategy::Nearest);
        }
    }

    fn toggle(&mut self, named: Option<usize>) {
        let at = named.unwrap_or(self.selected);
        if let Some((_, ticked)) = self.rooms.get_mut(at) {
            *ticked = !*ticked;
            self.selected = at;
        }
    }

    fn step_choice(&mut self, step: Step) {
        let at = CHOICES.iter().position(|choice| *choice == self.after);
        let to = move_in(at, CHOICES.len(), step).and_then(|to| CHOICES.get(to));
        if let Some(after) = to {
            self.after = *after;
        }
    }
}

/// The view model of what goes with an invitation: no room by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AheadSnap {
    /// The rooms by their interned keys, and whether each is ticked.
    pub rooms: Vec<(u64, bool)>,
    /// Whether they are listed, to choose among them.
    pub listed: bool,
    /// The place of the room the keys are on, while they are listed.
    pub selected: Option<usize>,
    /// `ask`, `with-my-next-message`, `when-they-join` or `never`.
    pub after: &'static str,
    /// How many more rooms there are, which can't go along.
    pub left_out: usize,
    /// How many of the people get nothing, for want of an identity.
    pub without_identity: usize,
}

impl Ahead {
    pub(super) fn snap(&self) -> AheadSnap {
        AheadSnap {
            rooms: self.rooms.iter().map(|(room, on)| (room.0, *on)).collect(),
            listed: self.open,
            selected: self.open.then_some(self.selected),
            after: choice_name(self.after),
            left_out: self.left_out(),
            without_identity: self.without_identity(),
        }
    }
}

/// How a room of a run stands, and why where nothing went.
fn step_of(step: AheadStep) -> (Item, Option<String>) {
    let (item, why) = match step {
        AheadStep::Shared(_) => return (Item::Done, None),
        AheadStep::Later => (
            Item::Failed,
            "Not now; Kyubi tries again by itself for seven days after the invitation",
        ),
        AheadStep::Never => (
            Item::Refused,
            "Too many older messages, or the homeserver takes no file as large",
        ),
        AheadStep::Stopped => (Item::NotSent, "You stopped it"),
    };
    (item, Some(why.to_owned()))
}

/// What an account does by default with messages written before somebody it
/// invited to a space joins. A value that cannot be read is the default.
fn default_choice(acct: &str, cx: &App) -> ShareAfterJoin {
    let place = SettingsContext::Account {
        account: acct,
        place: Place::Account,
    };
    cx.try_global::<SettingsGlobal>()
        .and_then(|settings| {
            let stack = settings.0.stack(&place).ok()?;
            stack.get("security.encryption.share_after_join").ok()
        })
        .and_then(|read| serde_json::from_value(read.value).ok())
        .unwrap_or_default()
}

impl Workspace {
    /// The spaces that `act` on `targets` is an invitation to.
    pub(super) fn spaces_invited_to(
        &self,
        account: usize,
        act: Act,
        targets: &[Target],
    ) -> Vec<RoomKey> {
        let Some(model) = self.accounts.get(account).filter(|_| act == Act::Invite) else {
            return Vec::new();
        };
        let rooms: BTreeSet<u64> = targets.iter().map(|target| target.room.0).collect();
        rooms
            .into_iter()
            .map(RoomKey)
            .filter(|room| Self::timeline_entry(model, *room).is_some_and(|entry| entry.space))
            .collect()
    }

    /// Asks the account what an invitation of `people` to `spaces` can share
    /// ahead, for the question `id`, which then goes on, `straight` where
    /// nothing else needs it.
    pub(super) fn look_ahead(
        &mut self,
        (id, straight): (u64, bool),
        account: usize,
        (spaces, people): (Vec<RoomKey>, Vec<UserKey>),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let model = self.accounts.get(account).filter(|model| !model.removed);
        let handle: Option<Arc<dyn AccountHandle>> = model.map(|m| Arc::clone(&m.handle));
        let after = model.map_or_else(ShareAfterJoin::default, |model| {
            default_choice(&model.acct.to_string(), cx)
        });
        self.acting.raise();
        cx.spawn_in(window, async move |this, cx| {
            let plans = match handle {
                Some(handle) => {
                    ask(&handle, |done| {
                        Command::ShareHistory(HistoryCommand::AheadRooms {
                            spaces,
                            people,
                            done,
                        })
                    })
                    .await
                }
                None => None,
            };
            // An account that did not answer says so to the invitation too.
            let plans = plans.unwrap_or_default();
            let no_identity = nobody_to_share_with(&plans);
            let ahead = (Ahead::of(plans, after), no_identity);
            let _updated = this.update_in(cx, |this, window, cx| {
                this.acting.lower();
                this.looked_ahead((id, straight), ahead, window, cx);
            });
        })
        .detach();
    }

    /// `AccountEvent::SharingAhead` from account `account`'s actor: lists it
    /// among the background tasks, which pause and stop it.
    pub(super) fn shares_ahead(
        &mut self,
        account: usize,
        run: AheadRun,
        cx: &mut Context<'_, Self>,
    ) {
        let AheadRun {
            space,
            people,
            rooms,
            mut stopper,
            mut steps,
        } = run;
        let Some(mut ways) = stopper.ways() else {
            return;
        };
        let abouts = rooms.into_iter().map(|room| About::Room(Which::Room(room)));
        let what = What::Ahead { space, people };
        let task = self.begin_task(Some(account), what, abouts.collect(), Some(stopper), cx);
        cx.spawn(async move |this, cx| {
            loop {
                let next = with_ways(&mut ways, steps.recv(), |new| {
                    let _updated = this.update(cx, |this, cx| this.task_ways(task, &new, cx));
                });
                let Some((at, step)) = next.await else {
                    break;
                };
                let (item, why) = step_of(step);
                let _updated = this.update(cx, |this, cx| this.task_heard(task, at, item, why, cx));
            }
            let _updated = this.update(cx, |this, cx| this.task_gone(task, cx));
        })
        .detach();
    }

    /// `AccountEvent::AheadNotNoted` from account `account`'s actor.
    pub(super) fn ahead_not_noted(&mut self, account: usize, space: RoomKey) {
        let model = self.accounts.get(account);
        let name = model
            .and_then(|model| Self::timeline_entry(model, space))
            .map_or_else(|| "the space".to_owned(), |entry| entry.name.clone());
        self.status = Some(StatusLine::failed(format!(
            "The invitation to {name} went out, but none of its rooms' older messages: Kyubi has \
             too many such invitations to keep track of"
        )));
    }

    /// Changes what goes with the invitation that the focused panel's
    /// question is about.
    fn change_ahead(&mut self, cx: &mut Context<'_, Self>, change: impl FnOnce(&mut Ahead)) {
        let panel = self.layout.focused_panel().raw();
        if let Some(ahead) = self.acting.ahead_to_choose(panel) {
            change(ahead);
            self.status = None;
            self.data_revision += 1;
            cx.notify();
        } else {
            self.refuse("Refused: no invitation to a space waits for this", cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(space: u64, rooms: &[u64], people: &[(u64, Option<u64>)]) -> AheadPlan {
        AheadPlan {
            space: RoomKey(space),
            rooms: rooms.iter().copied().map(RoomKey).collect(),
            left_out: 0,
            people: people.iter().map(|(p, i)| (UserKey(*p), *i)).collect(),
        }
    }

    /// Without a room, or without a person who can get keys, the question
    /// says nothing of it.
    #[test]
    fn a_plan_that_shares_nothing_is_not_shown() {
        let ask = ShareAfterJoin::Ask;
        for plans in [
            vec![],
            vec![plan(1, &[], &[(1, Some(1))])],
            vec![plan(1, &[2], &[(1, None)])],
        ] {
            assert!(Ahead::of(plans, ask).is_none());
        }
    }

    /// A room of two spaces has one box, which counts for both; one that is
    /// left out stays in the choice, for its notice.
    #[test]
    fn the_choice_names_each_space_with_its_rooms() {
        let people = [(1, Some(7)), (2, None)];
        let plans = vec![plan(1, &[3, 4], &people), plan(2, &[4, 5], &people)];
        let mut ahead = Ahead::of(plans, ShareAfterJoin::Never).expect("rooms to share");
        assert_eq!(ahead.ticked(), 3);
        assert_eq!(ahead.without_identity(), 1);
        ahead.toggle(Some(1));
        let choices = ahead.choices();
        let rooms: Vec<Vec<(RoomKey, bool)>> = choices.iter().map(|c| c.rooms.clone()).collect();
        assert_eq!(
            rooms,
            [
                [(RoomKey(3), true), (RoomKey(4), false)],
                [(RoomKey(4), false), (RoomKey(5), true)]
            ]
        );
        for choice in &choices {
            assert_eq!(choice.people, [(UserKey(1), 7)]);
            assert_eq!(choice.after_join, AfterJoin::Never);
        }
    }

    /// Every choice of the setting is offered, by the name the setting has.
    #[test]
    fn each_choice_is_offered_by_its_name() {
        for choice in CHOICES {
            let name = serde_json::to_value(choice).expect("a word");
            assert_eq!(name, choice_name(choice));
        }
        let all = schemars::schema_for!(ShareAfterJoin);
        let text = serde_json::to_string(&all).expect("a schema");
        assert_eq!(text.matches("\"const\"").count(), CHOICES.len(), "{text}");
    }
}
