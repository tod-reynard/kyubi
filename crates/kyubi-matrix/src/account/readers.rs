// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Who has read up to a timeline's rows (D185,
//! [ui-and-keyboard.md, Read receipts](../../../../docs/ui-and-keyboard.md#read-receipts)),
//! and who reacted to them (D267).
//!
//! matrix-sdk-ui keeps, for each event of a timeline it tracks receipts in,
//! the users whose latest receipt stands there: one place for each user,
//! never the account's own. A room's timeline gets the unthreaded and the
//! `main` receipts and a thread's its own (`tests/readers.rs` pins both). It
//! names the users by ID alone, those who reacted too, so [`ReadBy`] reads
//! their names and avatars from the account's store and puts them on the
//! converted rows. Nothing here asks the homeserver anything, and nothing is
//! sent.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use matrix_sdk::Room;
use matrix_sdk::ruma::events::receipt::Receipt;
use matrix_sdk::ruma::{OwnedUserId, UserId};
use matrix_sdk_base::RoomMembersUpdate;
use matrix_sdk_ui::timeline::{EventTimelineItem, TimelineItem};
use tokio::sync::{broadcast, mpsc};
use tracing::Instrument as _;

use super::changes;
use super::reactions::Reacted;
use super::rows::{Keys, Person, RowContent, RowReader, RowThread, TimelineRow};
use super::threads::Roots;

/// The readers of one open timeline's rows, the people who reacted to them,
/// and the latest to reply in the threads they root.
pub(super) struct ReadBy {
    keys: Keys,
    /// The threads a room's own timeline shows; none in a thread's.
    roots: Option<Roots>,
    /// The people met so far, as the store last had them.
    people: Mutex<HashMap<OwnedUserId, Person>>,
}

impl ReadBy {
    pub(super) fn new(keys: Keys, roots: Option<Roots>) -> Self {
        Self {
            keys,
            roots,
            people: Mutex::default(),
        }
    }

    fn people(&self) -> MutexGuard<'_, HashMap<OwnedUserId, Person>> {
        self.people.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Who wrote the latest reply in the thread `item` roots.
    fn replier(&self, item: &TimelineItem) -> Option<OwnedUserId> {
        self.roots.as_ref()?.latest_replier(item)
    }

    /// Everybody the rows made from `items` name beside their senders: their
    /// readers, those who reacted, the latest to reply in their threads, and
    /// whom a change of the room is about.
    fn people_at<'a>(
        &self,
        items: impl IntoIterator<Item = &'a Arc<TimelineItem>>,
    ) -> HashSet<OwnedUserId> {
        items
            .into_iter()
            .flat_map(|item| {
                receipts(item)
                    .map(|(user, _)| user)
                    .chain(reacted(item))
                    .cloned()
                    .chain(self.replier(item))
                    .chain(changes::unnamed(item))
            })
            .collect()
    }

    /// Fills a converted row's readers, who reacted to it, and the name of
    /// who wrote the latest reply in its thread, from its item. Somebody
    /// whose profile was not read yet is left out until [`Self::learn`] has
    /// read it and the row is converted again.
    pub(super) fn attach(&self, item: &TimelineItem, row: &mut TimelineRow) {
        let people = self.people();
        row.readers = receipts(item)
            .filter_map(|(user, receipt)| {
                Some(RowReader {
                    person: people.get(user)?.clone(),
                    at: receipt.ts.map(|ts| u64::from(ts.0)),
                })
            })
            .collect();
        if let Some(event) = item.as_event() {
            // The row's reactions were made from the same event.
            let reacted = Reacted::to(event, None);
            for (reaction, (_, one)) in row.reactions.iter_mut().zip(reacted.shown()) {
                reaction.people = reacted
                    .people(&one)
                    .filter_map(|user| people.get(user).cloned())
                    .collect();
            }
        }
        if let RowContent::Change(change) = &mut row.content {
            Arc::make_mut(change).name(|id| people.get(<&UserId>::try_from(id).ok()?).cloned());
        }
        if let Some(RowThread::Root(summary)) = &mut row.thread
            && let Some(person) = self.replier(item).and_then(|user| people.get(&user))
        {
            // Nobody is named where the line names nobody.
            let latest = Arc::make_mut(summary).latest.as_mut();
            if let Some(latest) = latest.filter(|latest| latest.sender.is_some()) {
                latest.sender_name.clone_from(&person.name);
                latest.named_by_id = person.id.is_none();
                latest.face = person.face;
            }
        }
    }

    /// Reads from the store the profiles of the people at `items` that are
    /// not known yet. Answers whether it read any, so that the forwarder
    /// converts its rows again.
    pub(super) async fn learn<'a>(
        &self,
        room: &Room,
        items: impl IntoIterator<Item = &'a Arc<TimelineItem>>,
    ) -> bool {
        let unknown: HashSet<OwnedUserId> = {
            let mut here = self.people_at(items);
            let people = self.people();
            here.retain(|user| !people.contains_key(user));
            here
        };
        for user in &unknown {
            let person = person_in(room, &self.keys, user).await;
            self.people().insert(user.clone(), person);
        }
        !unknown.is_empty()
    }

    /// Reads again the profiles of the people at `items` that `changes` is
    /// about, and forgets everybody who stands at none of them any more,
    /// so that the work is bounded by what the timeline holds. Answers
    /// whether any profile differs.
    pub(super) async fn relearn<'a>(
        &self,
        room: &Room,
        items: impl IntoIterator<Item = &'a Arc<TimelineItem>>,
        changes: &Members,
    ) -> bool {
        let stale: Vec<OwnedUserId> = {
            let here = self.people_at(items);
            let mut people = self.people();
            people.retain(|user, _| here.contains(user));
            people
                .keys()
                .filter(|user| match changes {
                    Members::Some(users) => users.contains(*user),
                    Members::Any => true,
                })
                .cloned()
                .collect()
        };
        let mut changed = false;
        for user in stale {
            let person = person_in(room, &self.keys, &user).await;
            let before = self.people().insert(user, person.clone());
            changed |= before != Some(person);
        }
        changed
    }
}

/// The users whose receipts stand at `item`, with the receipts, in the
/// SDK's order.
fn receipts(item: &TimelineItem) -> impl Iterator<Item = (&OwnedUserId, &Receipt)> {
    item.as_event()
        .into_iter()
        .flat_map(EventTimelineItem::read_receipts)
}

/// Who sent a reaction to `item`, once for each.
fn reacted(item: &TimelineItem) -> impl Iterator<Item = &OwnedUserId> {
    item.as_event().into_iter().flat_map(|event| {
        event
            .reactions()
            .values()
            .flat_map(|senders| senders.keys())
    })
}

/// `user` as `room`'s member list in the account's store has them: by their
/// user ID alone where it has no name for them, or no member. It asks the
/// homeserver nothing.
pub(super) async fn person_in(room: &Room, keys: &Keys, user: &UserId) -> Person {
    // A store that fails to read leaves the person without a profile, as
    // the SDK's own rows do.
    let member = room.get_member_no_sync(user).await.ok().flatten();
    let name = member
        .as_ref()
        .and_then(|m| m.display_name())
        .map(ToOwned::to_owned);
    Person::new(
        keys,
        user,
        name,
        member.as_ref().and_then(|m| m.avatar_url()),
    )
}

/// The members of a room whose names or avatars may have changed.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Members {
    /// These.
    Some(BTreeSet<OwnedUserId>),
    /// Any of them: the whole member list was read, or changes were lost.
    Any,
}

impl Members {
    /// These and `more`.
    fn and(self, more: Self) -> Self {
        match (self, more) {
            (Self::Some(mut users), Self::Some(more)) => {
                users.extend(more);
                Self::Some(users)
            }
            _ => Self::Any,
        }
    }
}

/// The changes to a room's members, as `room_member_updates_sender` says them:
/// the member events of a sync, a profile that changed outside of one, and a
/// member list read whole.
///
/// That channel holds ten, so a task of its own takes them: a forwarder that
/// reads many profiles would lose some, and would then have to read every
/// profile again.
pub(super) struct MemberChanges(mpsc::UnboundedReceiver<Members>);

impl MemberChanges {
    /// Follows `room` from now on: subscribe before the first profile is
    /// read, so that no change falls between.
    pub(super) fn of(room: &Room) -> Self {
        let (changes, kept) = mpsc::unbounded_channel();
        let said = room.room_member_updates_sender.subscribe();
        tokio::spawn(follow(said, changes).in_current_span());
        Self(kept)
    }

    /// Every change since the last answer, as one; `None` once the client
    /// is gone. Dropping the future loses no change.
    async fn next(&mut self) -> Option<Members> {
        let mut change = self.0.recv().await?;
        while let Ok(more) = self.0.try_recv() {
            change = change.and(more);
        }
        Some(change)
    }
}

/// Passes on the changes to the room's members until nobody takes them or
/// the client is gone.
async fn follow(
    mut said: broadcast::Receiver<RoomMembersUpdate>,
    changes: mpsc::UnboundedSender<Members>,
) {
    loop {
        let update = tokio::select! {
            () = changes.closed() => return,
            update = said.recv() => update,
        };
        let change = match update {
            // Only the power levels changed, which no row shows.
            Ok(RoomMembersUpdate::Partial { user_ids, .. }) if user_ids.is_empty() => continue,
            Ok(RoomMembersUpdate::Partial { user_ids, .. }) => Members::Some(user_ids),
            Ok(RoomMembersUpdate::FullReload) | Err(broadcast::error::RecvError::Lagged(_)) => {
                Members::Any
            }
            Err(broadcast::error::RecvError::Closed) => return,
        };
        if changes.send(change).is_err() {
            return;
        }
    }
}

/// The next change to the room's members, and `None` once there are no more
/// to come; without a source, never.
pub(super) async fn next_members(changes: &mut Option<MemberChanges>) -> Option<Members> {
    match changes {
        Some(changes) => changes.next().await,
        None => std::future::pending().await,
    }
}
