// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Deleting what people wrote once they were removed or banned
//! ([D1261](../../../../docs/architecture.md#decision-records)).
//!
//! The question about the act has the choice how far back (`acting.rs`).
//! Once the requests about the people are over, [`Workspace::clean_up`] has
//! the account look for their messages, as a background task, and has those
//! deleted that the core names (`kyubi_core::cleanup::follow`): of whom the
//! act reached, in the room where it did. Both tasks can be paused and
//! cancelled, and a search that is cancelled deletes nothing.

use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::{Context, Window};
use kyubi_core::cleanup::{Acted, Came, Wrote, follow};
use kyubi_core::moderation::Act;
use kyubi_core::sweep::{Range, range};
use kyubi_core::tasks::{Item, Phase};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::deleting::{Outcome, Search, Told, Who};
use kyubi_matrix::account::moderation::{Answer, ModerationCommand, stopper};
use kyubi_matrix::account::rows::{RoomKey, UserKey};
use kyubi_matrix::reason::Reason;

use super::Workspace;
use super::acting::{Target, answer_text};
use super::delete_command::now_ms;
use super::deleting::messages_of;
use super::room_commands::Which;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::tasks::{About, What};

/// The span back from now that `text` names, or what it has to be.
pub(super) fn past(text: &str) -> Result<Range, &'static str> {
    range(Some(text), None, false, now_ms())
        .map_err(|_bad| "takes a time such as 30s, 5m, 2h, 1d or 1w")
}

/// A choice of the question.
pub(super) struct Span<'a> {
    /// As it is typed; none deletes nothing.
    pub(super) past: Option<&'a str>,
    /// What its button says.
    pub(super) name: String,
    /// How the question speaks of it.
    pub(super) words: String,
}

/// The choices, with `chosen` among them where a command named another.
pub(super) fn spans(chosen: Option<&str>) -> Vec<Span<'_>> {
    let named = |past, name: &str, words: &str| Span {
        past,
        name: name.to_owned(),
        words: words.to_owned(),
    };
    let mut spans = vec![
        named(None, "None", ""),
        named(Some("1h"), "Last hour", "in the last hour"),
        named(Some("1d"), "Last day", "in the last day"),
        named(Some("1w"), "Last week", "in the last week"),
    ];
    if let Some(chosen) = chosen
        && !spans.iter().any(|span| span.past == Some(chosen))
    {
        spans.push(Span {
            past: Some(chosen),
            name: format!("Last {chosen}"),
            words: format!("in the last {chosen}"),
        });
    }
    spans
}

/// What came of an act, as the core hears it.
const fn came(answer: Option<Answer>) -> Came {
    match answer {
        Some(Answer::Done) => Came::Done,
        Some(Answer::Refused(refusal)) => Came::Refused(refusal),
        Some(Answer::Ready | Answer::Asks(_) | Answer::AsksOwn(_) | Answer::Failed(_)) | None => {
            Came::Not
        }
    }
}

/// Whose messages are looked for, and what came of the act on them.
pub(super) struct CleanUp {
    account: usize,
    act: Act,
    acted: Vec<Acted>,
    /// Those the act reached, each once.
    people: Vec<UserKey>,
    /// The rooms it reached somebody in, each once.
    rooms: Vec<RoomKey>,
    range: Range,
    reason: Option<Reason>,
}

impl CleanUp {
    /// After `act`, whose answers about each person are in `acted`.
    pub(super) fn new<'a>(
        (account, act): (usize, Act),
        acted: impl Iterator<Item = (&'a Target, Option<Answer>)>,
        range: Range,
        reason: Option<Reason>,
    ) -> Self {
        let acted: Vec<Acted> = acted
            .map(|(target, answer)| Acted {
                room: target.room.0,
                user: target.user.0,
                came: came(answer),
            })
            .collect();
        // Nobody is looked for in a room where nothing of theirs would go.
        let wrote: Vec<Wrote> = acted
            .iter()
            .map(|pair| Wrote {
                room: pair.room,
                user: pair.user,
            })
            .collect();
        let (mut people, mut rooms) = (BTreeSet::new(), Vec::new());
        for at in follow(act, true, &acted, &wrote) {
            if let Some(reached) = wrote.get(at) {
                people.insert(reached.user);
                if !rooms.contains(&RoomKey(reached.room)) {
                    rooms.push(RoomKey(reached.room));
                }
            }
        }
        Self {
            account,
            act,
            acted,
            people: people.into_iter().map(UserKey).collect(),
            rooms,
            range,
            reason,
        }
    }

    /// How many people's messages are looked for.
    pub(super) const fn people(&self) -> usize {
        self.people.len()
    }
}

impl Workspace {
    /// Looks for the messages of whom the act reached and has them deleted.
    /// The user agreed to both in the question about the act.
    pub(super) fn clean_up(
        &mut self,
        wanted: CleanUp,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !wanted.rooms.is_empty() {
            let rooms = wanted.rooms.clone();
            self.look_for(&Rc::new(wanted), rooms, window, cx);
        }
    }

    /// Looks again in `rooms`, which the task `before` could not read.
    pub(super) fn look_again(
        &mut self,
        before: u64,
        wanted: &Rc<CleanUp>,
        rooms: Vec<RoomKey>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.look_for(wanted, rooms, window, cx) {
            self.drop_task(before, cx);
        }
    }

    /// Whether the account looks in `rooms` for what `wanted` names.
    fn look_for(
        &mut self,
        wanted: &Rc<CleanUp>,
        rooms: Vec<RoomKey>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let search = Search {
            rooms: rooms.clone(),
            who: wanted.people.iter().copied().map(Who::User).collect(),
            range: wanted.range,
            types: Vec::new(),
        };
        let (stopper, stop) = stopper();
        let (told, mut come) = tokio::sync::mpsc::unbounded_channel();
        let command = Command::Moderation(ModerationCommand::FindMessages { search, stop, told });
        if !self.sent_to(wanted.account, command) {
            self.status = Some(StatusLine::failed(
                "Their messages are not deleted: the account is not connected",
            ));
            cx.notify();
            return false;
        }
        let steps = rooms.iter().map(|room| About::Room(Which::Room(*room)));
        let what = What::LookFor(Rc::clone(wanted));
        let task = self.begin_task(
            Some(wanted.account),
            what,
            steps.collect(),
            Some(stopper),
            cx,
        );
        self.deleting.raise();
        let wanted = Rc::clone(wanted);
        cx.spawn_in(window, async move |this, cx| {
            let mut outcome = None;
            while let Some(told) = come.recv().await {
                if let Told::Over(found) = told {
                    outcome = Some(found);
                }
            }
            let _updated = this.in_place(cx, |this, window, cx| {
                this.deleting.lower();
                this.looked_for(task, &wanted, &rooms, outcome, window, cx);
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        true
    }

    /// The search of `task` in `rooms` is over. `None` is an account that
    /// stopped meanwhile.
    fn looked_for(
        &mut self,
        task: u64,
        wanted: &CleanUp,
        rooms: &[RoomKey],
        outcome: Option<Outcome>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Whoever cancels it wants nothing deleted, also of what was found
        // until then.
        let cancelled = self
            .tasks
            .task(task)
            .is_none_or(|task| task.phase() == Phase::Ending);
        let Some(outcome) = outcome.filter(|_| !cancelled) else {
            self.task_gone(task, cx);
            if !cancelled {
                self.status = Some(StatusLine::failed(
                    "Their messages are not deleted: the account stopped",
                ));
            }
            return;
        };
        for (at, room) in rooms.iter().enumerate() {
            let missed = outcome.missed.iter().find(|(missed, _)| missed == room);
            let (item, why) = missed.map_or((Item::Done, None), |(_, failure)| {
                (Item::Failed, Some(answer_text(Answer::Failed(*failure))))
            });
            self.task_heard(task, at, item, why, cx);
        }
        self.task_gone(task, cx);
        let wrote: Vec<Wrote> = outcome
            .found
            .iter()
            .map(|found| Wrote {
                room: found.room.0,
                user: found.by.0,
            })
            .collect();
        let goes = follow(wanted.act, true, &wanted.acted, &wrote);
        let found = goes
            .into_iter()
            .filter_map(|at| outcome.found.get(at).cloned())
            .collect::<Vec<_>>();
        let messages = messages_of(found, outcome.senders);
        let refused = messages.iter().filter(|m| m.refused.is_some()).count();
        let messages: Vec<_> = messages
            .into_iter()
            .filter(|m| m.refused.is_none())
            .collect();
        let missed = outcome.missed.len();
        if messages.is_empty() {
            self.status = Some(if missed > 0 {
                StatusLine::failed("Their messages could not be looked for; see Tasks")
            } else if refused > 0 {
                StatusLine::refused("Refused: you may not delete their messages")
            } else {
                "They wrote nothing there in that time".into()
            });
            return;
        }
        if !self.delete_agreed(wanted.account, messages, wanted.reason.clone(), window, cx) {
            self.status = Some(StatusLine::failed(
                "Their messages are not deleted: the account is not connected",
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use kyubi_matrix::account::moderation::Failure;

    use super::*;

    #[test]
    fn a_span_that_a_command_named_is_among_the_choices() {
        let pasts = |chosen| {
            let spans = spans(chosen);
            spans
                .iter()
                .map(|s| s.past.map(str::to_owned))
                .collect::<Vec<_>>()
        };
        assert_eq!(pasts(None), pasts(Some("1d")));
        assert_eq!(pasts(Some("30m")).last(), Some(&Some("30m".to_owned())));
        assert!(past("30m").is_ok());
        assert!(past("soon").is_err());
        assert!(past("").is_err());
    }

    /// Nobody is looked for in a room where the act failed or was held back.
    #[test]
    fn only_whom_the_act_reached_is_looked_for() {
        let target = |room, user| Target {
            room: RoomKey(room),
            user: UserKey(user),
            name: None,
            id: None,
        };
        let (a, b, c) = (target(1, 1), target(2, 1), target(3, 2));
        let acted = [
            (&a, Some(Answer::Done)),
            (&b, Some(Answer::Failed(Failure::NotAllowed))),
            (&c, None),
        ];
        let range = past("1h").expect("a span");
        let wanted = CleanUp::new((0, Act::Ban), acted.into_iter(), range, None);
        assert_eq!(wanted.rooms, [RoomKey(1)]);
        assert_eq!(wanted.people(), 1);
    }
}
