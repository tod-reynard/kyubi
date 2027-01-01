// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Accepting and declining an invitation, leaving a room and withdrawing a
//! request to join ([D280](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Invitations and leaving](../../../../docs/ui-and-keyboard.md#invitations-and-leaving)).
//!
//! Each action is about the room the focused timeline panel shows, or the
//! room selected in the navigator, through that panel's own account (D11).
//! It goes to the account's actor as an ask, and the core answers it there
//! against the membership the client holds at that moment
//! (`kyubi_core::membership`): this file decides nothing of its own. What a
//! menu or a page offers is the core's `offers`.
//!
//! The panel of a room the account is invited to shows the invitation in
//! the place of the timeline (`membership_view.rs`). The room's timeline is
//! asked for once the account has joined, and the panel then shows it.
//!
//! `room::Leave` asks first, in the panel it came from. The question says
//! what is lost, from the facts the actor read for it (JL-7). A space is
//! left from its browser, whose question lists the rooms under it, so
//! leaving one opens that.
//!
//! `room::DeclineWithReason` opens the same question about an invitation,
//! with the keys in its field for a reason (D463). Without a reason an
//! invitation is declined at once.
//!
//! No room name, user or reason is logged or named in a status line.

use std::collections::{HashMap, HashSet};

use gpui::{App, Context, Entity, InteractiveElement, ScrollHandle, Window};
use gpui_base::input::InputState;
use kyubi_core::membership::{LeaveNotice, Offers, offers};
use kyubi_matrix::account::actor::{Command, Tab};
use kyubi_matrix::account::membership::{
    ChangeMembership, Invitation, MembershipAsk, MembershipChange, MembershipError,
    membership_reply,
};
use kyubi_matrix::account::person::PersonIn;
use kyubi_matrix::account::rows::{Membership, RoomKey};
use kyubi_matrix::account::spaces::space_reply;
use kyubi_matrix::reason::Reason;

use super::create_join::Arriving;
use super::link_opener::LINK_WAITS;
use super::membership_view::marked;
use super::people::label_of;
use super::person::Whom;
use super::reason_field::{chars, reason_field, typed};
use super::sender_facts::known_in_short;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::{PanelKind, Workspace};
use crate::views::ViewKind;

/// The actions about the account's membership of a room (D25).
pub mod actions {
    gpui::actions!(
        room,
        [
            /// Accept the invitation to the room shown or selected, as the
            /// account it was sent to.
            AcceptInvitation,
            /// Decline the invitation to the room shown or selected.
            DeclineInvitation,
            /// Decline the invitation to the room shown or selected, after
            /// saying why in a question.
            DeclineWithReason,
            /// Withdraw the request to join the room shown or selected.
            WithdrawRequest,
            /// Join the room shown, or that of the inbox's selected row,
            /// again after somebody removed the account from it.
            JoinAgain,
            /// Leave the room shown or selected, after a question. A space
            /// is left from its browser, which lists its rooms.
            Leave,
            /// Leave the space whose tab the navigator shows, after a
            /// question that lists its rooms.
            LeaveSpace,
        ]
    );

    /// The answers to the question before a room is left.
    pub mod leave_question {
        gpui::actions!(
            leave_room,
            [
                /// Leave the room the question names, or decline its
                /// invitation.
                Confirm,
                /// Close the question and change nothing.
                Cancel,
            ]
        );
    }
}

/// Listens to the actions above on the workspace's root.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &mut Context<'_, Workspace>) -> E {
    use actions::leave_question as question;
    root.on_action(
        cx.listener(|this, _: &actions::AcceptInvitation, window, cx| {
            this.ask_membership(MembershipAsk::Accept, window, cx);
        }),
    )
    .on_action(
        cx.listener(|this, _: &actions::DeclineInvitation, window, cx| {
            this.ask_membership(MembershipAsk::Decline, window, cx);
        }),
    )
    .on_action(
        cx.listener(|this, _: &actions::DeclineWithReason, window, cx| {
            this.ask_why_decline(window, cx);
        }),
    )
    .on_action(
        cx.listener(|this, _: &actions::WithdrawRequest, window, cx| {
            this.ask_membership(MembershipAsk::Withdraw, window, cx);
        }),
    )
    .on_action(cx.listener(|this, _: &actions::JoinAgain, window, cx| {
        this.join_again(window, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Leave, window, cx| {
        this.ask_membership(MembershipAsk::Leave, window, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::LeaveSpace, window, cx| {
        this.leave_shown_space(window, cx);
    }))
    .on_action(cx.listener(|this, _: &question::Confirm, window, cx| {
        this.confirm_leave(window, cx);
    }))
    .on_action(cx.listener(|this, _: &question::Cancel, window, cx| {
        this.keys_from_reason(window, cx);
        this.cancel_leave_room(cx);
    }))
}

/// A room as one account sees it.
type AccountRoom = (usize, RoomKey);

/// How far a leave question has come.
#[derive(Clone, Copy)]
pub(super) enum Question {
    /// The account's actor is reading what the question says.
    Reading,
    /// It waits for the user.
    Asked {
        /// What it warns of, and whether the room's members could be read;
        /// none for an invitation, whose loss needs no words.
        notice: Option<(LeaveNotice, bool)>,
    },
    /// The user agreed, and the request is out.
    Leaving,
}

/// The question before a room is left or its invitation declined.
pub(super) struct Leaving {
    /// The panel it is drawn in, by its `PanelId`.
    pub(super) panel: u64,
    pub(super) at: AccountRoom,
    /// `Leave` or `Decline`.
    pub(super) ask: MembershipAsk,
    pub(super) state: Question,
    /// The field for a reason.
    pub(super) reason: Entity<InputState>,
}

impl Leaving {
    /// The field for a reason, unless the request is out.
    pub(super) const fn field(&self) -> Option<&Entity<InputState>> {
        match self.state {
            Question::Reading | Question::Asked { .. } => Some(&self.reason),
            Question::Leaving => None,
        }
    }
}

/// A read of an invitation that is out. What changes meanwhile is read once
/// more after its answer: with a read for each change, a busy account would
/// pile them up.
#[derive(Clone, Copy)]
struct Read {
    number: u64,
    again: bool,
}

/// What the window keeps of invitations and of rooms being left.
#[derive(Default)]
pub(super) struct MembershipUi {
    /// The invitations of the rooms panels show, as last read; `None` while
    /// one is being read, or where it could not be.
    invitations: HashMap<AccountRoom, Option<Invitation>>,
    /// The one read of each of them that is out.
    reads: HashMap<AccountRoom, Read>,
    /// How many reads went out. It never starts again, so an answer to a
    /// page that was closed is not taken for one to the page opened since.
    read_count: u64,
    /// Whether a list of all invitations is shown, as the inbox's is.
    listing: bool,
    /// Those of the list to read again when their account's turn comes.
    stale: HashSet<AccountRoom>,
    /// Where the page of each panel that shows one is scrolled to, by the
    /// panel's `PanelId`: one that goes on to another room starts at the top.
    scrolls: HashMap<(u64, AccountRoom), ScrollHandle>,
    /// The asks sent and not answered.
    pending: HashMap<AccountRoom, MembershipAsk>,
    /// Rooms a panel shows whose timeline waits for the account to join.
    waiting: HashSet<AccountRoom>,
    /// The leave question, while one is open.
    leaving: Option<Leaving>,
    /// The rooms panels show.
    shown: HashSet<AccountRoom>,
}

/// What a row of a list of invitations says.
pub(super) struct InvitationWords {
    /// The sender's name, for the row and its label.
    pub(super) sender: String,
    /// Whether that is a name they gave themselves.
    pub(super) named: bool,
    /// Their user ID, whole. It is drawn and stands in no label and no
    /// snapshot (D92).
    pub(super) user_id: String,
    /// What this device knows of them, on one line.
    pub(super) known: String,
    /// The start of the reason they gave, on one line.
    pub(super) reason: Option<String>,
}

impl InvitationWords {
    /// The row's second line for its label and its snapshot: without the
    /// user ID.
    pub(super) fn said(&self) -> String {
        let mut said = format!("from {}. {}", self.sender, self.known);
        if let Some(reason) = &self.reason {
            said.push_str(". ");
            said.push_str(reason);
        }
        said
    }
}

impl MembershipUi {
    /// Asks sent and not answered, for the idle signal.
    pub(super) fn pending(&self) -> usize {
        self.pending.len()
    }

    /// The ask about `at` that is out, if one is.
    pub(super) fn sent(&self, at: AccountRoom) -> Option<MembershipAsk> {
        self.pending.get(&at).copied()
    }

    /// The invitation to `at`, once it was read.
    pub(super) fn invitation(&self, at: AccountRoom) -> Option<&Invitation> {
        self.invitations.get(&at)?.as_ref()
    }

    /// The scroll position of the page of `at` in panel `panel`, once the
    /// panel was reconciled.
    pub(super) fn scroll_of(&self, panel: u64, at: AccountRoom) -> Option<&ScrollHandle> {
        self.scrolls.get(&(panel, at))
    }

    /// The leave question drawn in panel `panel`.
    pub(super) fn question(&self, panel: u64) -> Option<&Leaving> {
        self.leaving.as_ref().filter(|q| q.panel == panel)
    }

    /// Forgets the leave question, whose panel is gone with its workspace.
    pub(super) fn forget_question(&mut self) {
        self.leaving = None;
    }

    /// Forgets the removed account `account`.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.invitations.retain(|(a, _), _| *a != account);
        self.reads.retain(|(a, _), _| *a != account);
        self.waiting.retain(|(a, _)| *a != account);
        self.stale.retain(|(a, _)| *a != account);
        self.shown.retain(|(a, _)| *a != account);
        self.scrolls.retain(|(_, (a, _)), _| *a != account);
        if self.leaving.as_ref().is_some_and(|q| q.at.0 == account) {
            self.leaving = None;
        }
    }

    /// The panels the state names, for the workspace walk's check.
    #[cfg(test)]
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![(
            "membership.leaving",
            self.leaving.iter().map(|q| q.panel).collect(),
        )]
    }
}

/// The view model of an invitation's page. Of the inviter and their reason
/// it says only that they are there.
#[derive(Debug)]
pub struct InvitationSnap {
    /// `invited`, `asked` for the account's own request to join, or `gone`
    /// once neither is there any more.
    pub kind: &'static str,
    /// Whether it is to a space; false until the invitation was read.
    pub space: bool,
    /// Whether the page names who sent it.
    pub inviter: bool,
    /// How many characters of their reason are shown.
    pub reason_chars: usize,
    /// What became of the account's request to join, by name (D741).
    pub answered: Option<&'static str>,
    /// Whether the account has verified them, by `Verified::name`; none until
    /// the invitation was read.
    pub verified: Option<&'static str>,
    /// Whether the invitation says that the room is encrypted.
    pub encrypted: bool,
    /// The rooms the profile's accounts share with them, as far as they
    /// know; none before the invited account said who they are.
    pub rooms: CommonSnap,
    /// The same for spaces.
    pub spaces: CommonSnap,
    /// `accept`, `decline` or `withdraw` while that is out.
    pub sending: Option<&'static str>,
}

/// How many rooms, or spaces, a page says are shared, and which it lists.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct CommonSnap {
    /// How many there are.
    pub all: usize,
    /// Those listed: the window's number for each, and the positions of the
    /// accounts in it, from 1.
    pub listed: Vec<(u64, Vec<usize>)>,
}

/// The view model of a leave question.
#[derive(Debug)]
pub struct LeavingSnap {
    /// The room's interned key.
    pub room: u64,
    /// `leave` or `decline`.
    pub ask: &'static str,
    /// `reading`, `asked` or `leaving`.
    pub state: &'static str,
    /// Each thing it warns of, by name (`membership_view::warnings`).
    pub warnings: Vec<&'static str>,
    /// How many characters the reason has.
    pub reason_chars: usize,
}

/// What a sent ask's outcome says in the window bar.
fn done_text(ask: MembershipAsk, change: MembershipChange) -> &'static str {
    match (ask, change) {
        (_, MembershipChange::Joined { space: true }) => "Joined the space",
        (_, MembershipChange::Joined { space: false }) => "Joined the room",
        (MembershipAsk::Decline, _) => "Invitation declined",
        (MembershipAsk::Withdraw, _) => "Request to join withdrawn",
        (MembershipAsk::Leave | MembershipAsk::Accept, _) => "Left the room",
    }
}

/// What an ask that changed nothing says.
fn failed_text(ask: MembershipAsk, error: MembershipError) -> String {
    let what = match ask {
        MembershipAsk::Accept => "The invitation was not accepted",
        MembershipAsk::Decline => "The invitation was not declined",
        MembershipAsk::Leave => "The room was not left",
        MembershipAsk::Withdraw => "The request was not withdrawn",
    };
    match error {
        MembershipError::Unclear => format!("No answer came back: {error}"),
        _ => format!("{what}: {error}"),
    }
}

impl Workspace {
    /// The account's membership of `room` as its room list has it; `None`
    /// for a room the list does not hold.
    pub(super) fn membership_of(&self, account: usize, room: RoomKey) -> Option<Membership> {
        let model = self.accounts.get(account)?;
        Self::timeline_entry(model, room).map(|entry| entry.membership)
    }

    /// The asks the core offers for `room`.
    pub(super) fn offers_for(&self, account: usize, room: RoomKey) -> Offers {
        offers(self.membership_of(account, room))
    }

    /// Whether the account has yet to join `room`, so that a panel of it
    /// shows the invitation, or the request to join, and no timeline.
    pub(super) fn not_joined_yet(&self, account: usize, room: RoomKey) -> bool {
        let offered = self.offers_for(account, room);
        offered.accept || offered.withdraw || self.invitation_gone(account, room)
    }

    /// Whether the invitation a panel showed was taken back, or answered
    /// from another device: the account's list has no such room any more.
    pub(super) fn invitation_gone(&self, account: usize, room: RoomKey) -> bool {
        self.membership.waiting.contains(&(account, room))
            && self.membership_of(account, room).is_none()
            && !self.is_other_ban((account, room))
    }

    /// Keeps `room`'s timeline for when the account has joined, where it
    /// has not yet, or was banned without ever being in it (D439). Whether
    /// it is kept.
    pub(super) fn timeline_waits(&mut self, account: usize, room: RoomKey) -> bool {
        let waits = self.not_joined_yet(account, room) || self.is_other_ban((account, room));
        if waits {
            self.membership.waiting.insert((account, room));
        }
        waits
    }

    /// Asks for the timelines of the rooms `account` has joined since a
    /// panel showed their invitations.
    pub(super) fn settle_joined(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        let joined: Vec<RoomKey> = self
            .membership
            .waiting
            .iter()
            .filter(|(a, _)| *a == account)
            .map(|(_, room)| *room)
            .filter(|room| self.membership_of(account, *room) == Some(Membership::Joined))
            .collect();
        for room in joined {
            self.membership.waiting.remove(&(account, room));
            self.ask_timeline(account, room, cx);
            // Before, only the members the invitation names were known.
            self.reread_open_list(account, room, cx);
        }
    }

    /// Forgets what is kept of rooms no panel shows any more, and reads the
    /// invitations of those that came. `live` lists the open panels' raw
    /// IDs.
    pub(super) fn keep_membership(&mut self, live: &[u64], cx: &mut Context<'_, Self>) {
        if self
            .membership
            .leaving
            .as_ref()
            .is_some_and(|q| !live.contains(&q.panel))
        {
            self.membership.leaving = None;
        }
        let timelines: Vec<(u64, AccountRoom)> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|panel| match self.panel_kind(panel) {
                PanelKind::Timeline(account, room) => Some((panel.raw(), (account, room))),
                _ => None,
            })
            .collect();
        let shown: HashSet<AccountRoom> = timelines.iter().map(|(_, at)| *at).collect();
        // Also one whose timeline was asked for before the account's list
        // said that it has yet to join, as a restore does.
        self.membership.waiting = shown
            .iter()
            .copied()
            .filter(|(account, room)| {
                self.membership.waiting.contains(&(*account, *room))
                    || self.not_joined_yet(*account, *room)
                    || self.is_other_ban((*account, *room))
            })
            .collect();
        let pages: HashSet<(u64, AccountRoom)> = timelines
            .into_iter()
            .filter(|(_, at)| self.membership.waiting.contains(at))
            .collect();
        self.membership
            .scrolls
            .retain(|page, _| pages.contains(page));
        for page in pages {
            self.membership.scrolls.entry(page).or_default();
        }
        let invited: Vec<AccountRoom> = shown
            .iter()
            .copied()
            .filter(|(account, room)| self.offers_for(*account, *room).accept)
            .collect();
        let mut kept: HashSet<AccountRoom> = invited.iter().copied().collect();
        if self.membership.listing {
            kept.extend(self.all_invitations());
        }
        self.membership
            .invitations
            .retain(|at, _| kept.contains(at));
        self.membership.reads.retain(|at, _| kept.contains(at));
        for at in invited {
            if !self.membership.invitations.contains_key(&at) {
                self.read_invitation(at, cx);
            }
        }
        self.membership.shown = shown;
        self.read_listed(cx);
    }

    /// The rooms the window's accounts are invited to, in the order of their
    /// lists.
    fn all_invitations(&self) -> Vec<AccountRoom> {
        let accounts = self.accounts.iter().enumerate();
        accounts
            .flat_map(|(account, model)| {
                let rooms = model.rooms.iter().map(move |entry| (account, entry.room));
                rooms.filter(|(account, room)| self.offers_for(*account, *room).accept)
            })
            .collect()
    }

    /// Says whether a list of every invitation is shown. While one is, each
    /// is read once from its account's own store, one after another in each
    /// account; opening the list again reads them again.
    pub(super) fn list_invitations(&mut self, listing: bool, cx: &mut Context<'_, Self>) {
        if self.membership.listing == listing {
            return;
        }
        self.membership.listing = listing;
        self.membership.stale.clear();
        let shown = &self.membership.shown;
        self.membership
            .invitations
            .retain(|at, _| shown.contains(at));
        self.membership.reads.retain(|at, _| shown.contains(at));
        self.read_listed(cx);
    }

    /// Reads the next listed invitation of each account that reads none.
    fn read_listed(&mut self, cx: &mut Context<'_, Self>) {
        if !self.membership.listing {
            return;
        }
        let mut busy: HashSet<usize> = self.membership.reads.keys().map(|(a, _)| *a).collect();
        let all = self.all_invitations();
        self.membership.stale.retain(|at| all.contains(at));
        for at in all {
            let wanted = !self.membership.invitations.contains_key(&at)
                || self.membership.stale.contains(&at);
            if wanted && busy.insert(at.0) {
                self.membership.stale.remove(&at);
                self.read_invitation(at, cx);
            }
        }
    }

    /// What a row of a list of invitations says of the one to `room`; `None`
    /// until it was read.
    pub(super) fn invitation_words(
        &self,
        account: usize,
        room: RoomKey,
    ) -> Option<InvitationWords> {
        let read = self.membership.invitation((account, room))?;
        Some(InvitationWords {
            sender: label_of(&read.inviter),
            named: read.inviter.display_name().is_some(),
            user_id: read.inviter.user_id().to_owned(),
            known: known_in_short(read),
            reason: read.listed_reason.as_ref().map(marked),
        })
    }

    /// Whoever sent the invitation to `at`, once it was read, as a person
    /// view shows them.
    pub(super) fn sender_of(&self, at: AccountRoom) -> Option<Whom> {
        let read = self.membership.invitation(at)?;
        let user = read.inviter.user;
        Some((at.0, PersonIn { room: at.1, user }))
    }

    /// Whoever sent an invitation that a panel shows the page of.
    pub(super) fn invitation_senders(&self) -> HashSet<Whom> {
        let pages = self.membership.scrolls.keys();
        pages.filter_map(|(_, at)| self.sender_of(*at)).collect()
    }

    /// Reads the shown invitations of `account` again after its rooms
    /// changed: another member may have sent a newer one, and one that could
    /// not be read may be readable now.
    pub(super) fn read_invitations_again(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        let shown: Vec<AccountRoom> = self
            .membership
            .invitations
            .keys()
            .copied()
            .filter(|at| self.membership.shown.contains(at))
            .filter(|(a, room)| *a == account && self.offers_for(*a, *room).accept)
            .collect();
        for at in shown {
            self.read_invitation(at, cx);
        }
        // The list may name an invitation before the store has it, so one of
        // which nothing could be read is read again, too.
        for (at, out) in &mut self.membership.reads {
            out.again |= at.0 == account;
        }
        let unread = self.membership.invitations.iter().filter(|(at, read)| {
            at.0 == account && read.is_none() && !self.membership.reads.contains_key(at)
        });
        self.membership.stale.extend(unread.map(|(at, _)| *at));
        self.read_listed(cx);
    }

    /// Reads every invitation of `account` that is shown or listed again
    /// after somebody's identity changed, so that none goes on saying that
    /// its sender is verified.
    pub(super) fn identities_changed(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        if self.membership.listing {
            let read = self.membership.invitations.keys().copied();
            let listed = read.filter(|at| at.0 == account && !self.membership.shown.contains(at));
            let listed: Vec<AccountRoom> = listed.collect();
            self.membership.stale.extend(listed);
        }
        self.read_invitations_again(account, cx);
    }

    /// Reads the invitation to `at` from its account's store, one read at a
    /// time. What was read before stands until the answer comes.
    fn read_invitation(&mut self, at: AccountRoom, cx: &mut Context<'_, Self>) {
        let (account, room) = at;
        self.membership.invitations.entry(at).or_insert(None);
        if let Some(out) = self.membership.reads.get_mut(&at) {
            out.again = true;
            return;
        }
        let (done, answer) = space_reply();
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        if model
            .handle
            .command(Command::ReadInvitation { room, done })
            .is_err()
        {
            return;
        }
        self.membership.read_count += 1;
        let number = self.membership.read_count;
        let read = Read {
            number,
            again: false,
        };
        self.membership.reads.insert(at, read);
        cx.spawn(async move |this, cx| {
            let read = answer.await.ok().flatten();
            let _updated = this.update(cx, |this, cx| {
                this.invitation_read(at, number, read, cx);
            });
        })
        .detach();
    }

    /// Takes the answer to read `number` of the invitation to `at`, unless
    /// its page was closed since, and reads it again if something changed
    /// meanwhile.
    fn invitation_read(
        &mut self,
        at: AccountRoom,
        number: u64,
        read: Option<Invitation>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(out) = self.membership.reads.get(&at).copied() else {
            return;
        };
        if out.number != number {
            return;
        }
        self.membership.reads.remove(&at);
        let again = out.again && (read.is_none() || self.membership.shown.contains(&at));
        if let Some(kept) = self.membership.invitations.get_mut(&at)
            && *kept != read
        {
            *kept = read;
            self.data_revision += 1;
            cx.notify();
        }
        if again {
            self.read_invitation(at, cx);
        }
        self.read_listed(cx);
    }

    /// The room the actions are about: the focused timeline's, or the
    /// navigator's selected row, or the inbox's selected invitation, and
    /// whether that is a joined space.
    fn membership_target(&self) -> Option<(usize, RoomKey, bool)> {
        match self.panel_kind(self.layout.focused_panel()) {
            PanelKind::Timeline(account, room) => Some((account, room, false)),
            // The preview of a room the account is invited to.
            PanelKind::Event(account, room, focus) if self.focused.preview(focus).is_some() => {
                Some((account, room, false))
            }
            PanelKind::View(ViewKind::Navigator) => {
                let row = self.nav_rows().into_iter().nth(self.nav.selection)?;
                Some((self.nav.account, row.room, row.space))
            }
            PanelKind::View(ViewKind::Notifications) => {
                let line = self.inbox_line().filter(|line| line.is_invitation())?;
                let (account, room) = line.place()?;
                Some((account, room, false))
            }
            _ => None,
        }
    }

    /// What the core offers for the room the actions are about; a joined
    /// space can be left, and so can what is ticked in the navigator, listed
    /// now or not.
    pub(super) fn membership_offers(&self) -> Offers {
        let one = match self.membership_target() {
            // A preview draws no question, and a leave always asks one.
            Some((account, room, false)) if self.previewed().is_some() => Offers {
                leave: false,
                ..self.offers_for(account, room)
            },
            Some((account, room, false)) => self.offers_for(account, room),
            Some((_, _, true)) => offers(Some(Membership::Joined)),
            None => offers(None),
        };
        let navigator = matches!(
            self.panel_kind(self.layout.focused_panel()),
            PanelKind::View(ViewKind::Navigator)
        );
        Offers {
            leave: one.leave || navigator && self.alone.is_none() && self.entries_ticked(),
            ..one
        }
    }

    /// The actions of namespace `room`: sends `ask` about the room they
    /// are about. A leave comes back as the question first.
    pub(super) fn ask_membership(
        &mut self,
        ask: MembershipAsk,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let in_inbox = matches!(
            self.panel_kind(self.layout.focused_panel()),
            PanelKind::View(ViewKind::Notifications)
        );
        // A list that moved since it was drawn has another invitation there.
        if in_inbox && let Err(refused) = self.chosen_line() {
            self.status = Some(StatusLine::refused(refused));
            cx.notify();
            return;
        }
        let selected = matches!(
            self.panel_kind(self.layout.focused_panel()),
            PanelKind::View(ViewKind::Navigator)
        );
        if ask == MembershipAsk::Leave {
            let panel = self.layout.focused_panel().raw();
            if self.room_commands.asks(panel) {
                self.refuse(LINK_WAITS, cx);
                return;
            }
            // The ticks may all be of rooms the list does not show now.
            if selected && self.acts_on_ticks() {
                self.ask_to_leave_ticked(window, cx);
                return;
            }
        }
        let Some((account, room, space)) = self.membership_target() else {
            self.status = Some(StatusLine::refused(
                "Refused: choose a room in the navigator or an invitation in the inbox, or go to one",
            ));
            cx.notify();
            return;
        };
        if ask == MembershipAsk::Leave && self.previewed().is_some() {
            self.status = Some(StatusLine::refused("Refused: go to the room first"));
            cx.notify();
            return;
        }
        // A leave is asked about by name first. Any other ask goes out at
        // once, so it has to be about the entry the user chose.
        if selected && ask != MembershipAsk::Leave && std::mem::take(&mut self.navigator.strayed) {
            self.status = Some(StatusLine::refused(
                "Refused: the room you selected has left the list. Check which one is selected \
                 now, and ask again",
            ));
            cx.notify();
            return;
        }
        if space {
            if ask == MembershipAsk::Leave {
                self.leave_space_of(account, room, window, cx);
            } else {
                self.status = Some(StatusLine::refused(
                    "Refused: the account has joined this space",
                ));
                cx.notify();
            }
            return;
        }
        let at = (account, room);
        if !self.send_membership(at, ask, (false, None), window, cx) {
            return;
        }
        if ask == MembershipAsk::Leave {
            self.ask_before(at, ask, Question::Reading, window, cx);
        }
    }

    /// Opens the question about `ask` in the focused panel.
    fn ask_before(
        &mut self,
        at: AccountRoom,
        ask: MembershipAsk,
        state: Question,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel().raw();
        let base = format!("kyubi.panel.{}.{panel}.leaving", self.focused_view());
        self.membership.leaving = Some(Leaving {
            panel,
            at,
            ask,
            state,
            reason: reason_field(&base, "", window, cx),
        });
        // On an invitation's page it stands at the end, which a long page
        // may have out of sight.
        if let Some(page) = self.membership.scroll_of(panel, at) {
            page.scroll_to_bottom();
        }
        // The question takes the keys from the composer, the filter or the
        // member list.
        self.activate_sidebar(panel, false);
        self.sync_focus(window, cx);
    }

    /// `room::DeclineWithReason`: asks why before the invitation is
    /// declined, by the room's name.
    fn ask_why_decline(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        cx.notify();
        if self.previewed().is_some() {
            self.status = Some(StatusLine::refused(
                "Refused: go to the invitation itself to give a reason",
            ));
            return;
        }
        let invited = self
            .membership_target()
            .filter(|(account, room, space)| !space && self.offers_for(*account, *room).decline);
        let Some((account, room, _)) = invited else {
            self.status = Some(StatusLine::refused(
                "Refused: the account is not invited to this room",
            ));
            return;
        };
        if self.membership.pending.contains_key(&(account, room)) {
            self.status = Some(StatusLine::refused(
                "Refused: the homeserver has not answered yet",
            ));
            return;
        }
        let asked = Question::Asked { notice: None };
        self.ask_before((account, room), MembershipAsk::Decline, asked, window, cx);
        self.focus_reason(window, cx);
        self.data_revision += 1;
    }

    /// `room::LeaveSpace`: opens the leave question of the space whose tab
    /// the navigator shows.
    pub(super) fn leave_shown_space(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Tab::Space(space) = self.nav.tab else {
            self.status = Some(StatusLine::refused(
                "Refused: choose a space in the navigator",
            ));
            cx.notify();
            return;
        };
        self.leave_space_of(self.nav.account, space, window, cx);
    }

    /// `leave_room::Confirm`: leaves the room the focused panel's question
    /// names, or declines its invitation, with the reason typed.
    pub(super) fn confirm_leave(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        let Some((at, ask, why)) = self
            .membership
            .question(panel)
            .filter(|q| matches!(q.state, Question::Asked { .. }))
            .map(|q| (q.at, q.ask, typed(&q.reason, cx)))
        else {
            self.status = Some(StatusLine::refused("Refused: no question is waiting"));
            cx.notify();
            return;
        };
        if self.send_membership(at, ask, (true, why), window, cx)
            && let Some(question) = self.membership.leaving.as_mut()
        {
            question.state = Question::Leaving;
            // The keys go back to the question, whose field is gone.
            self.sync_focus(window, cx);
        }
    }

    /// `leave_room::Cancel`: closes the question. A leave that is already
    /// out goes on, and the window bar says how it went.
    pub(super) fn cancel_leave_room(&mut self, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        if self.membership.question(panel).is_some() {
            self.membership.leaving = None;
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Sends one ask to the room's own account, with whether the user agreed
    /// to a question and the reason they gave there. Whether it went out.
    fn send_membership(
        &mut self,
        at: AccountRoom,
        ask: MembershipAsk,
        (confirmed, reason): (bool, Option<Reason>),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        cx.notify();
        if self.membership.pending.contains_key(&at) {
            self.status = Some(StatusLine::refused(
                "Refused: the homeserver has not answered yet",
            ));
            return false;
        }
        let (account, room) = at;
        let (done, answer) = membership_reply();
        let command = Command::ChangeMembership(ChangeMembership {
            room,
            ask,
            confirmed,
            stop: None,
            reason,
            done,
        });
        if self
            .accounts
            .get(account)
            .is_none_or(|model| model.handle.command(command).is_err())
        {
            self.status = Some(StatusLine::refused("Refused: the account is not connected"));
            return false;
        }
        self.status = None;
        self.notice = None;
        self.membership.pending.insert(at, ask);
        self.data_revision += 1;
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.in_place(cx, |this, window, cx| {
                this.membership.pending.remove(&at);
                this.membership_changed(at, ask, outcome.ok(), window, cx);
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        true
    }

    /// What came of an ask; `None` where the account stopped before it
    /// answered.
    fn membership_changed(
        &mut self,
        at: AccountRoom,
        ask: MembershipAsk,
        outcome: Option<Result<MembershipChange, MembershipError>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let asked = self
            .membership
            .leaving
            .as_mut()
            .filter(|question| question.at == at);
        if let Some(Ok(MembershipChange::Asks {
            notice,
            members_known,
        })) = outcome
        {
            // A question the user closed meanwhile stays closed.
            if let Some(question) = asked {
                question.state = Question::Asked {
                    notice: Some((notice, members_known)),
                };
            }
            return;
        }
        if asked.is_some() {
            // It may close while its field has the keys.
            self.keys_from_reason(window, cx);
            self.membership.leaving = None;
        }
        let change = match outcome {
            Some(Ok(change)) => change,
            Some(Err(error)) => {
                self.status = Some(StatusLine::failed(failed_text(ask, error)));
                return;
            }
            None => {
                self.status = Some(StatusLine::failed("The account is not connected"));
                return;
            }
        };
        self.notice = Some(done_text(ask, change).into());
        match change {
            MembershipChange::Left => self.close_room(at, window, cx),
            // A space has no timeline: its panel gives way to its tab.
            MembershipChange::Joined { space: true } => {
                self.close_room(at, window, cx);
                self.navigator.arriving = Some(Arriving::new(at.0, at.1, true));
                self.settle_arrival(cx);
            }
            MembershipChange::Joined { space: false } => {
                self.preview_joined(at.0, at.1, window, cx);
            }
            MembershipChange::Asks { .. } => {}
        }
    }

    /// Closes every panel of `at`, whose room the account is no longer in
    /// (D280). The keys stay where the user has them, unless a panel that
    /// closed had them.
    pub(super) fn close_room(
        &mut self,
        (account, room): AccountRoom,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panels: Vec<_> = self
            .layout
            .panels()
            .into_iter()
            .filter(|panel| {
                matches!(
                    self.panel_kind(*panel),
                    PanelKind::Timeline(a, r)
                    | PanelKind::Thread(a, r, _)
                    | PanelKind::ThreadList(a, r)
                    | PanelKind::Event(a, r, _)
                    | PanelKind::Members(a, r)
                    | PanelKind::Manage(a, r)
                    | PanelKind::Source(a, r, _)
                    if a == account && r == room
                )
            })
            .collect();
        if panels.is_empty() {
            return;
        }
        let held = panels
            .iter()
            .any(|panel| self.holds_focus(panel.raw(), window, cx));
        let keys = window.focused(cx).filter(|_| !held);
        let (status, notice) = (self.status.take(), self.notice.take());
        for panel in panels {
            self.edit(window, cx, |l| l.close(panel));
        }
        (self.status, self.notice) = (self.status.take().or(status), notice);
        if let Some(keys) = keys {
            window.focus(&keys, cx);
        }
    }

    /// The invitation page's view model, for the snapshot of a timeline
    /// panel that shows one.
    pub(super) fn invitation_snap(&self, account: usize, room: RoomKey) -> Option<InvitationSnap> {
        if !self.not_joined_yet(account, room) {
            return None;
        }
        let offered = self.offers_for(account, room);
        let read = self.membership.invitation((account, room));
        let common = self.common_with_sender((account, room));
        Some(InvitationSnap {
            kind: match (offered.accept, offered.withdraw) {
                (true, _) => "invited",
                (false, true) => "asked",
                (false, false) => "gone",
            },
            space: read.is_some_and(|i| i.space),
            inviter: read.is_some(),
            reason_chars: read
                .and_then(|i| i.reason.as_ref())
                .map_or(0, |reason| reason.text.chars().count()),
            answered: self.answered_name(account, room),
            verified: read.map(|i| i.verified.name()),
            encrypted: read.is_some_and(|i| i.encrypted),
            rooms: common.as_ref().map_or_default(|c| c.rooms.snap()),
            spaces: common.as_ref().map_or_default(|c| c.spaces.snap()),
            sending: self
                .membership
                .sent((account, room))
                .map(MembershipAsk::name),
        })
    }

    /// The leave question of panel `panel`, for its snapshot.
    pub(super) fn leaving_snap(&self, panel: u64, cx: &App) -> Option<LeavingSnap> {
        let question = self.membership.question(panel)?;
        let (state, warnings) = match question.state {
            Question::Reading => ("reading", Vec::new()),
            Question::Asked { notice } => (
                "asked",
                notice
                    .into_iter()
                    .flat_map(|(notice, known)| super::membership_view::warnings(notice, known))
                    .map(|(name, _)| name)
                    .collect(),
            ),
            Question::Leaving => ("leaving", Vec::new()),
        };
        Some(LeavingSnap {
            room: question.at.1.0,
            ask: question.ask.name(),
            state,
            warnings,
            reason_chars: chars(&question.reason, cx),
        })
    }
}
