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
//! cancelled, and a search that is paused, cancelled or cut off deletes
//! nothing. One that could not read a room asks before it deletes what
//! another try finds there ([`Workspace::look_again`]).

use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::{Context, Window};
use kyubi_core::cleanup::{Acted, Came, Wrote, follow};
use kyubi_core::moderation::Act;
use kyubi_core::sweep::{Range, range};
use kyubi_core::tasks::Item;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::deleting::{Found, Outcome, Search, Told, Who};
use kyubi_matrix::account::moderation::{Answer, ModerationCommand};
use kyubi_matrix::account::rows::{RoomKey, UserKey};
use kyubi_matrix::reason::Reason;

use super::Workspace;
use super::acting::{Target, answer_text};
use super::delete_command::now_ms;
use super::deleting::{self, Left, messages_of};
use super::room_commands::Which;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::tasks::job::{Doing, Job, Ready};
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

    /// What the account looks for in `rooms`.
    pub(super) fn search(&self, rooms: Vec<RoomKey>) -> Search {
        Search {
            rooms,
            who: self.people.iter().copied().map(Who::User).collect(),
            range: self.range,
            types: Vec::new(),
        }
    }

    /// Those of `found` that go: of whom the act reached, in the room where
    /// it did.
    pub(super) fn takes(&self, found: &[Found]) -> Vec<Found> {
        let wrote: Vec<Wrote> = found
            .iter()
            .map(|found| Wrote {
                room: found.room.0,
                user: found.by.0,
            })
            .collect();
        follow(self.act, true, &self.acted, &wrote)
            .into_iter()
            .filter_map(|at| found.get(at).cloned())
            .collect()
    }
}

impl Workspace {
    /// Looks for the messages of whom the act reached and has them deleted.
    /// The user agreed to both in the question about the act. `paused` is
    /// that they paused the act as it ended: then nothing is asked of the
    /// homeserver until they go on. Whether there is anybody to look for and
    /// the account looks.
    pub(super) fn clean_up(
        &mut self,
        wanted: CleanUp,
        paused: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if wanted.rooms.is_empty() {
            return false;
        }
        let wanted = Rc::new(wanted);
        let search = wanted.search(wanted.rooms.clone());
        let (ready, stop) = Ready::new();
        if paused {
            ready.hold();
        }
        let mut wish = stop.clone();
        let (told, mut come) = tokio::sync::mpsc::unbounded_channel();
        let command = Command::Moderation(ModerationCommand::FindMessages { search, stop, told });
        if !self.sent_to(wanted.account, command) {
            self.status = Some(StatusLine::failed(
                "Their messages are not deleted: the account is not connected",
            ));
            cx.notify();
            return false;
        }
        let steps = wanted.rooms.iter();
        let job = Job {
            account: Some(wanted.account),
            what: What::LookFor(Rc::clone(&wanted)),
            steps: steps.map(|room| About::Room(Which::Room(*room))).collect(),
            ready,
        };
        self.deleting.raise();
        let task = self.run_job_in(job, window, cx, async move |doing, this, cx| {
            let mut outcome = None;
            while let Some(told) = doing.wait(come.recv(), cx).await {
                if let Told::Over(found) = told {
                    outcome = Some(found);
                }
            }
            // What was found waits while the user has it paused, and goes
            // nowhere once they cancelled it or it was cut off.
            let goes = wish.may_go().await;
            let _updated = this.in_place(cx, |this, window, cx| {
                this.deleting.lower();
                if goes {
                    this.looked_for(doing, &wanted, outcome, window, cx);
                } else {
                    doing.over(this, cx);
                }
                this.data_revision += 1;
                cx.notify();
            });
        });
        if paused {
            self.hold_task(task, cx);
        }
        true
    }

    /// Looks again in `rooms`, which the task `before` did not read, and asks
    /// before anything of it is deleted: the act is some time ago.
    pub(super) fn look_again(
        &mut self,
        before: u64,
        cleaning: &Rc<CleanUp>,
        rooms: Vec<RoomKey>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let reason = cleaning.reason.as_ref().map_or("", Reason::text);
        let wanted = deleting::Wanted {
            account: cleaning.account,
            of: deleting::Of::After(Rc::clone(cleaning), rooms),
            reason: reason.to_owned(),
            yes: false,
            dry: false,
            typed: None,
        };
        self.delete_the_rest(before, wanted, window, cx);
    }

    /// The search of `task` is over. `None` is an account that stopped
    /// meanwhile.
    fn looked_for(
        &mut self,
        doing: &Doing,
        wanted: &CleanUp,
        outcome: Option<Outcome>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(outcome) = outcome else {
            doing.over(self, cx);
            self.status = Some(StatusLine::failed(
                "Their messages are not deleted: the account stopped",
            ));
            return;
        };
        for (at, room) in wanted.rooms.iter().enumerate() {
            let missed = outcome.missed.iter().find(|(missed, _)| missed == room);
            let (item, why) = missed.map_or((Item::Done, None), |(_, failure)| {
                (Item::Failed, Some(answer_text(Answer::Failed(*failure))))
            });
            doing.heard(self, at, (item, why), cx);
        }
        doing.over(self, cx);
        let (messages, refused): (Vec<_>, Vec<_>) =
            messages_of(wanted.takes(&outcome.found), outcome.senders)
                .into_iter()
                .partition(|message| message.refused.is_none());
        let left = Left {
            refused: refused.len(),
            unread: outcome.missed.len(),
        };
        if messages.is_empty() {
            self.status = Some(if left.unread > 0 {
                StatusLine::failed("Their messages could not be looked for; see Tasks")
            } else if left.refused > 0 {
                StatusLine::refused("Refused: you may not delete their messages")
            } else {
                "They wrote nothing there in that time".into()
            });
            return;
        }
        let reason = wanted.reason.clone();
        if !self.delete_agreed(wanted.account, (messages, left), reason, window, cx) {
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
        past("30m").unwrap();
        past("soon").unwrap_err();
        past("").unwrap_err();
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
