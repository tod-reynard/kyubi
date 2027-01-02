// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The invite dialog of a timeline panel and the notice of a failed invite
//! ([accounts-and-crypto.md, When the history share fails](../../../../docs/accounts-and-crypto.md#when-the-history-share-fails-q70);
//! D46, the owner's answer to Q70).
//!
//! `invite::Open` (`space i u` in a timeline, the button of a member list
//! and a room's menu) opens the dialog in the timeline of the room in focus,
//! through its account (D11), with a field for a name or a user ID and
//! focus in it. For a space, selected in the navigator or shown there
//! (`invite::OpenSpace`), it opens in the focused panel. Under the field
//! stand the people the account chats with
//! (`invite_people.rs`, D498): `enter` on one of them puts their user ID in
//! the field. Otherwise `enter` (`invite_dialog::Send`) has the core's parser read the text
//! (`kyubi_core::ids::UserId::parse`, through `Invitee::parse`); text it
//! refuses sends nothing and the dialog stays. Otherwise the account's actor
//! invites the user, sharing the room's history first (MSC4268,
//! `Command::Invite`); which invites are pending and what each command
//! sends is the core's `kyubi_core::invite` in the actor. A second field
//! takes a reason, which the person and everyone in the room can read
//! (D463); `tab` (`invite_dialog::NextField`) goes from one to the other.
//! `escape`
//! (`invite_dialog::Cancel`) closes the dialog.
//!
//! An invitation to a space goes the way of `/invite` (`acting.rs`), whose
//! question says which of the space's rooms can be shared ahead (D1104).
//!
//! An invite that failed waits, in the actor, for the user's choice: the
//! history share or the invite request failed, and matrix-sdk 0.20 reports
//! both as one error, so the notice cannot say which. Every timeline panel
//! of the invite's (account, room) shows each failed invite as a notice
//! with its two choices: `invite::RetryWithHistory` (`space i r`), which
//! shares the history again and invites, and `invite::SendWithoutHistory`
//! (`space i w`), whose text says the invitee may be unable to read the
//! room's earlier encrypted messages. Nothing happens until the user picks
//! one. Each action names the invite by its key (`{"invite": k}`, as the
//! notice's ID gives it); without one it acts on the panel's notice when
//! the panel shows exactly one, and otherwise asks for the key: the view
//! does not choose among several.
//! A notice goes when its invite is sent, or when the actor no longer
//! knows it; a choice is not sent again while its first send is out.
//!
//! The typed user ID is an identifier: it is never logged, its field
//! publishes no value to the accessibility tree
//! (`with_value_exposed(false)`), and the snapshot gives its length only.
//! The notice carries no user: the actor's event names the invite and the
//! room alone.

use std::collections::HashMap;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, IntoElement as _,
    ParentElement as _, Role, Subscription, Window,
};
use gpui_base::input::{InputAccessibility, InputEvent, InputState};
use kyubi_core::composer::EnterStep;
use kyubi_core::layout::OpenKind;
use kyubi_core::moderation::Act;
use kyubi_matrix::account::actor::{Command, Tab};
use kyubi_matrix::account::crypto::{CryptoError, CryptoOutcome, InviteKey, Invitee, reply};
use kyubi_matrix::account::moderation::ModerationCommand;
use kyubi_matrix::account::reach::OwnAsked;
use kyubi_matrix::account::rows::RoomKey;

use super::acting::{Target, Wanted};
use super::invite_people::{NOBODY, Suggestions};
use super::questions::Answer;
use super::reason_field::{LABEL, chars, reason_field, typed};
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::{PanelKind, Workspace};
use crate::views::ViewKind;

/// The invite actions (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument struct holds an integer"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    gpui::actions!(
        invite,
        [
            /// Open the invite dialog for the focused timeline's room, or
            /// the room or space selected in the navigator.
            Open,
            /// Open the invite dialog for the space the navigator shows.
            OpenSpace,
        ]
    );

    /// Send a failed invite again, sharing the room's history first.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = invite)]
    pub struct RetryWithHistory {
        /// The failed invite's key, as in its `.invite_failed.<k>` ID; the
        /// focused timeline's only failed invite when absent.
        #[serde(default)]
        pub invite: Option<u64>,
    }

    /// Send a failed invite without sharing the room's history: the
    /// invitee may be unable to read the room's earlier encrypted messages.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = invite)]
    pub struct SendWithoutHistory {
        /// The failed invite's key, as in its `.invite_failed.<k>` ID; the
        /// focused timeline's only failed invite when absent.
        #[serde(default)]
        pub invite: Option<u64>,
    }

    gpui::actions!(
        invite_dialog,
        [
            /// Invite the user the field names, or put the selected person
            /// in it.
            Send,
            /// Select the next person the invite dialog suggests.
            SelectNext,
            /// Select the previous person the invite dialog suggests.
            SelectPrev,
            /// Close the invite dialog without inviting.
            Cancel,
            /// Go from the user ID to the reason, or back.
            NextField,
        ]
    );

    /// Put a person the invite dialog suggests in its field.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = invite_dialog)]
    pub struct Take {
        /// The person's key in this run; the selected one when absent.
        #[serde(default)]
        pub user: Option<u64>,
    }
}

/// What the without-history choice says.
const WITHOUT_HISTORY: &str = "invite without history: the invitee may be unable to read the room's earlier encrypted messages";

/// What a failed invite's notice says.
const FAILED: &str =
    "An invite to this room was not sent: sharing the room's history or the invite itself failed";

/// What the status bar says once an invite went out and its reason did not.
const WITHOUT_REASON: &str = "Invited, but the reason could not be sent";

/// One panel's open dialog.
struct InviteDialog {
    account: usize,
    room: RoomKey,
    /// Whether the room is a space.
    space: bool,
    input: Entity<InputState>,
    /// Whom it suggests.
    people: Suggestions,
    /// Lists them again as the text changes.
    _changes: Subscription,
    /// The field for a reason.
    reason: Entity<InputState>,
    /// The question about an account of the user's own, with the user ID it
    /// was asked of: sending the same one again agrees to it (D821).
    own: Option<(String, OwnAsked)>,
    /// Whether its invite is out, waiting for the actor's answer.
    sending: bool,
}

impl InviteDialog {
    /// The question about an account of the user's own, while the field
    /// still names it.
    fn own(&self, cx: &gpui::App) -> Option<(&str, OwnAsked)> {
        let (text, asked) = self.own.as_ref()?;
        (self.input.read(cx).value().as_ref() == text.as_str()).then_some((text, *asked))
    }
}

/// A failed invite, waiting for the user's choice.
struct FailedInvite {
    account: usize,
    invite: InviteKey,
    room: RoomKey,
    /// Whether a choice for it is out, waiting for the actor's answer.
    sending: bool,
}

/// The two choices for a failed invite (Q70).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    /// `invite::RetryWithHistory`.
    Retry,
    /// `invite::SendWithoutHistory`.
    WithoutHistory,
}

/// The open invite dialogs and the failed invites.
#[derive(Default)]
pub(super) struct InvitesUi {
    /// The open dialogs, by `PanelId`.
    dialogs: HashMap<u64, InviteDialog>,
    /// The failed invites, oldest first.
    failed: Vec<FailedInvite>,
    /// Invites and choices in flight, for the idle signal.
    pending: usize,
}

impl InvitesUi {
    /// Whether panel `panel` has an invite dialog open.
    pub(super) fn is_open(&self, panel: u64) -> bool {
        self.dialogs.contains_key(&panel)
    }

    /// Invites and choices in flight.
    pub(super) const fn pending(&self) -> usize {
        self.pending
    }

    /// Whom panel `panel`'s dialog suggests.
    pub(super) fn people_mut(&mut self, panel: u64) -> Option<&mut Suggestions> {
        self.dialogs
            .get_mut(&panel)
            .map(|dialog| &mut dialog.people)
    }

    /// Panel `panel`'s field.
    pub(super) fn input(&self, panel: u64) -> Option<Entity<InputState>> {
        let dialog = self.dialogs.get(&panel)?;
        Some(dialog.input.clone())
    }

    /// The account and the room of panel `panel`'s dialog.
    pub(super) fn place(&self, panel: u64) -> Option<(usize, RoomKey)> {
        let dialog = self.dialogs.get(&panel)?;
        Some((dialog.account, dialog.room))
    }

    /// Notes a failed invite of `account`, once: the actor's event and the
    /// command's answer both report it.
    fn note_failed(&mut self, account: usize, invite: InviteKey, room: RoomKey) {
        if let Some(f) = self
            .failed
            .iter_mut()
            .find(|f| f.account == account && f.invite == invite)
        {
            f.room = room;
            f.sending = false;
        } else {
            self.failed.push(FailedInvite {
                account,
                invite,
                room,
                sending: false,
            });
        }
    }

    /// Forgets every failed invite of a removed account.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.failed.retain(|f| f.account != account);
    }

    /// Forgets failed invite `invite` of `account`.
    fn forget(&mut self, account: usize, invite: InviteKey) {
        self.failed
            .retain(|f| !(f.account == account && f.invite == invite));
    }
}

/// The view model of an open invite dialog. Nothing of the typed user ID
/// but its length.
#[derive(Debug)]
pub struct InviteSnap {
    /// The names of the people suggested.
    pub people: Vec<String>,
    /// The place of the selected one, from 1.
    pub selected: Option<usize>,
    /// How many characters the field holds.
    pub chars: usize,
    /// How many characters the reason has.
    pub reason_chars: usize,
    /// Whether it asks about an invite to another of the user's accounts.
    pub asks_own: bool,
    /// Whether its invite is out.
    pub sending: bool,
}

/// The view model of a failed invite's notice.
#[derive(Debug)]
pub struct FailedInviteSnap {
    /// The invite's key.
    pub invite: u64,
    /// Whether a choice for it is out.
    pub sending: bool,
}

impl Workspace {
    /// `invite::Open`: opens the invite dialog in the timeline of the room
    /// in focus, or for the space selected in the navigator, and focuses its
    /// field.
    pub(super) fn open_invite(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        use kyubi_matrix::account::rows::Membership;

        let Some((account, room)) = self.room_acted_on() else {
            self.refuse("Refused: choose a room or a space first", cx);
            return;
        };
        if self.membership_of(account, room) != Some(Membership::Joined) {
            self.refuse("Refused: only a member of a room can invite to it", cx);
            return;
        }
        let focused = self.panel_kind(self.layout.focused_panel());
        // A space's dialog needs no timeline beside the navigator.
        if focused == PanelKind::View(ViewKind::Navigator) && self.is_space(account, room) {
            self.open_invite_to((account, room), window, cx);
            return;
        }
        let timeline = PanelKind::Timeline(account, room);
        if focused != timeline {
            self.open_room(account, room, OpenKind::Target, window, cx);
        }
        let panel = self.layout.focused_panel();
        if self.panel_kind(panel) != timeline {
            return;
        }
        self.open_invite_to((account, room), window, cx);
    }

    /// `invite::OpenSpace`: as [`Self::open_invite`], for the space the
    /// navigator shows.
    pub(super) fn open_space_invite(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Tab::Space(space) = self.nav.tab {
            self.open_invite_to((self.nav.account, space), window, cx);
        } else {
            self.refuse("Refused: choose a space in the navigator", cx);
        }
    }

    /// Opens the dialog in the focused panel.
    fn open_invite_to(
        &mut self,
        (account, room): (usize, RoomKey),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel();
        // Only these draw the dialog.
        let view = match self.panel_kind(panel) {
            PanelKind::Timeline(..) => "timeline",
            PanelKind::View(ViewKind::Navigator) => "navigator",
            _ => {
                self.refuse(
                    "Refused: invite from a room's timeline or the navigator",
                    cx,
                );
                return;
            }
        };
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let p = panel.raw();
        let room_name = model.room_name(room);
        let space = self.is_space(account, room);
        let id = format!("kyubi.panel.{view}.{p}.invite.user");
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("Name or @name:server");
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_label(Some(
                        format!("Name or user ID to invite to {room_name}").into(),
                    ))
                    .with_accessibility_id(Some(id.into()))
                    .with_value_exposed(false),
            );
            state
        });
        let reason = reason_field(&format!("kyubi.panel.{view}.{p}.invite"), "", window, cx);
        let handle = input.read(cx).focus_handle(cx);
        let changes = cx.subscribe(&input, move |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.suggest_people(p, (account, room), cx);
            }
        });
        self.invites.dialogs.insert(
            p,
            InviteDialog {
                account,
                room,
                space,
                people: Suggestions::default(),
                _changes: changes,
                input,
                reason,
                own: None,
                sending: false,
            },
        );
        self.ask_invitable(p, account, room, cx);
        window.focus(&handle, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// `invite_dialog::Send`: invites the user the focused panel's dialog
    /// names, through the panel's account, if the core's parser reads the
    /// text as a user ID.
    pub(super) fn send_invite(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let p = panel.raw();
        let Some(dialog) = self.invites.dialogs.get(&p) else {
            return;
        };
        if dialog.sending {
            self.status = Some("Refused: the invite is being sent".into());
            cx.notify();
            return;
        }
        if let EnterStep::Accept { .. } = dialog.people.enter() {
            self.take_invitee(None, window, cx);
            return;
        }
        let text = dialog.input.read(cx).value().to_string();
        let Some(user) = Invitee::parse(&text) else {
            self.status = Some("Refused: that is not a user ID, such as @name:server".into());
            cx.notify();
            return;
        };
        let (account, room) = (dialog.account, dialog.room);
        if dialog.space {
            let reason = dialog.reason.read(cx).value().to_string();
            return self.invite_to_space(p, (account, room), &text, reason, window, cx);
        }
        let reason = typed(&dialog.reason, cx);
        let own = dialog.own(cx).map(|(_, asked)| asked);
        let (done, answer) = reply();
        let sent = self.accounts.get(account).is_some_and(|model| {
            model
                .handle
                .command(Command::Invite {
                    room,
                    user,
                    reason,
                    own,
                    done,
                })
                .is_ok()
        });
        if !sent {
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        if let Some(dialog) = self.invites.dialogs.get_mut(&p) {
            dialog.sending = true;
        }
        self.invites.pending += 1;
        self.notice = Some("Sending the invite…".into());
        cx.spawn_in(window, async move |this, cx| {
            let outcome: Result<CryptoOutcome, _> = answer.await;
            let _updated = this.in_place(cx, |this, window, cx| {
                this.invites.pending = this.invites.pending.saturating_sub(1);
                let mut own = None;
                let close = match outcome {
                    Ok(Ok(())) => {
                        this.status = None;
                        this.notice = Some("Invite sent".into());
                        true
                    }
                    Ok(Err(CryptoError::ReasonNotSent)) => {
                        this.status = Some(StatusLine::failed(WITHOUT_REASON));
                        true
                    }
                    Ok(Err(CryptoError::InviteFailed(invite))) => {
                        this.invites.note_failed(account, invite, room);
                        this.status = Some(
                            "The invite was not sent: the room's timeline shows what to do".into(),
                        );
                        true
                    }
                    // Asked in the dialog; nothing was sent. One closed
                    // meanwhile wants no answer.
                    Ok(Err(CryptoError::AsksOwn(asked))) => {
                        own = Some((text, asked));
                        this.status = None;
                        false
                    }
                    Ok(Err(e)) => {
                        this.status = Some(format!("Refused: {e}").into());
                        false
                    }
                    Err(_gone) => {
                        this.status = Some("Refused: the account is not connected".into());
                        false
                    }
                };
                // The dialog may be gone and the panel's number another's.
                let asked =
                    |d: &&mut InviteDialog| d.sending && (d.account, d.room) == (account, room);
                if let Some(dialog) = this.invites.dialogs.get_mut(&p).filter(asked) {
                    dialog.sending = false;
                    dialog.own = own;
                    if close {
                        this.close_invite(p, window, cx);
                    }
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        self.data_revision += 1;
        cx.notify();
    }

    /// Hands an invitation of `id` to a space to the acts on people, whose
    /// question names what can be shared with it.
    fn invite_to_space(
        &mut self,
        p: u64,
        (account, space): (usize, RoomKey),
        id: &str,
        reason: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (done, answer) = tokio::sync::oneshot::channel();
        let id = id.trim().to_owned();
        let command = Command::Moderation(ModerationCommand::Person {
            id: id.clone(),
            done,
        });
        let model = self.accounts.get(account).filter(|model| !model.removed);
        if model.is_none_or(|model| model.handle.command(command).is_err()) {
            return self.refuse("Refused: the account is not connected", cx);
        }
        self.invites.pending += 1;
        if let Some(dialog) = self.invites.dialogs.get_mut(&p) {
            dialog.sending = true;
        }
        self.data_revision += 1;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let user = answer.await.ok().flatten();
            let _updated = this.in_place(cx, |this, window, cx| {
                this.invites.pending = this.invites.pending.saturating_sub(1);
                this.data_revision += 1;
                cx.notify();
                // The user may have closed it, or gone to another panel, where
                // the question would open.
                let asked =
                    |d: &&mut InviteDialog| d.sending && (d.account, d.room) == (account, space);
                let Some(dialog) = this.invites.dialogs.get_mut(&p).filter(asked) else {
                    return;
                };
                dialog.sending = false;
                let Some(user) = user else {
                    return this.refuse("Refused: that is not a user ID", cx);
                };
                if this.layout.focused_panel().raw() != p {
                    return;
                }
                this.close_invite(p, window, cx);
                let wanted = Wanted {
                    account,
                    act: Act::Invite,
                    targets: vec![Target {
                        room: space,
                        user,
                        name: None,
                        id: Some(id),
                    }],
                    reason: reason.trim().to_owned(),
                    pattern: false,
                    yes: false,
                    choose: false,
                    answers: false,
                    dry: false,
                    delete: None,
                    typed: None,
                };
                this.act_on_people(wanted, window, cx);
            });
        })
        .detach();
    }

    /// `invite_dialog::NextField`: puts the keys in the other field of the
    /// focused panel's dialog.
    pub(super) fn next_invite_field(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let p = self.layout.focused_panel().raw();
        let Some(dialog) = self.invites.dialogs.get(&p) else {
            return;
        };
        let user = dialog.input.read(cx).focus_handle(cx);
        let handle = if user.is_focused(window) {
            dialog.reason.read(cx).focus_handle(cx)
        } else {
            user
        };
        window.focus(&handle, cx);
        cx.notify();
    }

    /// `invite_dialog::Cancel`: closes the focused panel's dialog.
    pub(super) fn cancel_invite(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let p = self.layout.focused_panel().raw();
        self.close_invite(p, window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Closes panel `p`'s dialog, giving focus back to the panel if the
    /// dialog had it.
    fn close_invite(&mut self, p: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.invites.dialogs.remove(&p).is_some() && self.layout.focused_panel().raw() == p {
            let panel = self.layout.focused_panel();
            let handle = self.handle_for(panel, cx);
            window.focus(&handle, cx);
        }
    }

    /// Whom panel `p`'s dialog suggests and what is typed there, while the
    /// dialog is still that of the account and room `at`.
    pub(super) fn suggesting(
        &mut self,
        p: u64,
        at: (usize, RoomKey),
        cx: &gpui::App,
    ) -> Option<(&mut Suggestions, String)> {
        let dialog = self.invites.dialogs.get_mut(&p)?;
        ((dialog.account, dialog.room) == at).then(|| {
            (
                &mut dialog.people,
                dialog.input.read(cx).value().to_string(),
            )
        })
    }

    /// Forgets the dialogs of panels that are gone. `live` lists the open
    /// panels' raw IDs.
    pub(super) fn keep_invites(&mut self, live: &[u64]) {
        self.invites.dialogs.retain(|raw, _| live.contains(raw));
    }

    /// `AccountEvent::InviteFailed` from account `account`'s actor.
    pub(super) fn invite_failed(
        &mut self,
        account: usize,
        invite: InviteKey,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        self.invites.note_failed(account, invite, room);
        self.data_revision += 1;
        cx.notify();
    }

    /// `invite::RetryWithHistory` and `SendWithoutHistory`: sends the user's
    /// choice for the failed invite `invite` names, or for the focused
    /// timeline's only one, through the invite's account.
    pub(super) fn choose_for_invite(
        &mut self,
        choice: Choice,
        invite: Option<u64>,
        cx: &mut Context<'_, Self>,
    ) {
        let PanelKind::Timeline(account, room) = self.panel_kind(self.layout.focused_panel())
        else {
            self.status = Some("Refused: choose in the room itself".into());
            cx.notify();
            return;
        };
        let here: Vec<usize> = self
            .invites
            .failed
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                f.account == account && f.room == room && invite.is_none_or(|k| f.invite.0 == k)
            })
            .map(|(at, _)| at)
            .collect();
        let refusal = match here.as_slice() {
            [_] => None,
            [] => Some("Refused: no failed invite here"),
            _ => Some("Refused: several invites failed here; name one by its key"),
        };
        let Some(failed) = here
            .first()
            .filter(|_| refusal.is_none())
            .and_then(|at| self.invites.failed.get_mut(*at))
        else {
            self.status = refusal.map(Into::into);
            cx.notify();
            return;
        };
        if failed.sending {
            self.status = Some("Refused: the invite is being sent".into());
            cx.notify();
            return;
        }
        let key = failed.invite;
        let (done, answer) = reply();
        let command = match choice {
            Choice::Retry => Command::RetryInvite { invite: key, done },
            Choice::WithoutHistory => Command::InviteWithoutHistory { invite: key, done },
        };
        let sent = self
            .accounts
            .get(account)
            .is_some_and(|model| model.handle.command(command).is_ok());
        if !sent {
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        failed.sending = true;
        self.invites.pending += 1;
        self.notice = Some("Sending the invite…".into());
        cx.spawn(async move |this, cx| {
            let outcome: Result<CryptoOutcome, _> = answer.await;
            let _updated = this.update(cx, |this, cx| {
                this.invites.pending = this.invites.pending.saturating_sub(1);
                match outcome {
                    Ok(Ok(())) => {
                        this.invites.forget(account, key);
                        this.status = None;
                        this.notice = Some("Invite sent".into());
                    }
                    Ok(Err(CryptoError::ReasonNotSent)) => {
                        this.invites.forget(account, key);
                        this.status = Some(StatusLine::failed(WITHOUT_REASON));
                    }
                    // Failed again: kept for the next choice.
                    Ok(Err(CryptoError::InviteFailed(again))) => {
                        this.invites.note_failed(account, again, room);
                        this.status = Some(StatusLine::failed("The invite failed again"));
                    }
                    // The actor has no such failed invite (it was sent,
                    // or the actor started again): nothing is left to
                    // choose for.
                    Ok(Err(CryptoError::UnknownInvite)) => {
                        this.invites.forget(account, key);
                        this.status = Some("Refused: the invite is not known".into());
                    }
                    Ok(Err(e)) => {
                        this.invites.note_failed(account, key, room);
                        this.status = Some(format!("Refused: {e}").into());
                    }
                    Err(_gone) => {
                        this.invites.note_failed(account, key, room);
                        this.status = Some("Refused: the account is not connected".into());
                    }
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        self.data_revision += 1;
        cx.notify();
    }

    /// Panel `p`'s invite dialog, while it is open.
    pub(super) fn render_invite(&self, p: u64, view: &str, cx: &gpui::App) -> Option<AnyElement> {
        let dialog = self.invites.dialogs.get(&p)?;
        let room_name = self.accounts.get(dialog.account)?.room_name(dialog.room);
        let text = if dialog.space {
            format!("Invite someone to {room_name}")
        } else {
            format!("Invite someone to {room_name}, sharing the room's history")
        };
        let id = format!("kyubi.panel.{view}.{p}.invite");
        // With a person selected the press only puts them in the field.
        let picks = matches!(dialog.people.enter(), EnterStep::Accept { .. });
        let (own, label) = dialog
            .own(cx)
            .filter(|_| !dialog.sending)
            .map(|(other, asked)| self.own_ask_line(&id, dialog.account, asked, Some(other)))
            .unzip();
        let label = label.map_or_else(|| text.clone(), |own| format!("{text}. {own}"));
        let answers = if dialog.sending {
            vec![Answer::plain("cancel", "Close".to_owned(), actions::Cancel)]
        } else if picks {
            vec![
                Answer::strong("send", "Choose".to_owned(), actions::Send),
                Answer::cancel(actions::Cancel),
            ]
        } else {
            vec![
                Answer::strong(
                    "send",
                    if own.is_some() {
                        "Invite my account"
                    } else {
                        "Invite"
                    }
                    .to_owned(),
                    actions::Send,
                ),
                Answer::cancel(actions::Cancel),
            ]
        };
        Some(
            self.question(Role::Dialog, &id, label)
                .child(crate::emoji::text(text))
                .child(self.add_field("Name or user ID", "InviteDialog", &dialog.input))
                .children(
                    (!dialog.sending)
                        .then(|| {
                            self.render_suggestions(
                                (p, view),
                                (dialog.account, dialog.room),
                                &dialog.people,
                            )
                        })
                        .flatten(),
                )
                .children(
                    dialog
                        .people
                        .finds_nobody(&dialog.input.read(cx).value())
                        .then(|| self.question_note(NOBODY)),
                )
                .child(self.add_field(LABEL, "InviteDialog", &dialog.reason))
                .children(own)
                .children(
                    dialog
                        .sending
                        .then(|| self.question_note("Waiting for the homeserver…")),
                )
                .child(self.answers(p, &id, answers, &[]))
                .into_any_element(),
        )
    }

    /// The notices of (account, room)'s failed invites, in panel `p`.
    pub(super) fn render_failed_invites(
        &self,
        p: u64,
        account: usize,
        room: RoomKey,
    ) -> Vec<AnyElement> {
        self.invites
            .failed
            .iter()
            .filter(|f| f.account == account && f.room == room)
            .map(|f| {
                let invite = Some(f.invite.0);
                let id = format!("kyubi.panel.timeline.{p}.invite_failed.{}", f.invite.0);
                let label =
                    format!("{FAILED}. Retry, sharing the room's history, or {WITHOUT_HISTORY}");
                let retry = Answer::strong(
                    "retry",
                    "Try again with the history".to_owned(),
                    actions::RetryWithHistory { invite },
                );
                let without = Answer::plain(
                    "without_history",
                    "Invite without it".to_owned(),
                    actions::SendWithoutHistory { invite },
                );
                self.question(Role::Alert, &id, label)
                    .child(FAILED)
                    .child(self.question_note(if f.sending {
                        "Waiting for the homeserver…"
                    } else {
                        "Without the history, the person may be unable to read the room's \
                         earlier encrypted messages."
                    }))
                    .when(!f.sending, |d| {
                        d.child(self.answers(p, &id, vec![retry, without], &[]))
                    })
                    .into_any_element()
            })
            .collect()
    }

    /// Panel `p`'s invite dialog, for its snapshot.
    pub(super) fn invite_snap(&self, p: u64, cx: &gpui::App) -> Option<InviteSnap> {
        let dialog = self.invites.dialogs.get(&p)?;
        let (people, selected) = dialog.people.snap();
        Some(InviteSnap {
            people,
            selected,
            chars: chars(&dialog.input, cx),
            reason_chars: chars(&dialog.reason, cx),
            asks_own: dialog.own(cx).is_some(),
            sending: dialog.sending,
        })
    }

    /// (account, room)'s failed invites, oldest first, for a timeline's
    /// snapshot.
    pub(super) fn failed_invites_snap(
        &self,
        account: usize,
        room: RoomKey,
    ) -> Vec<FailedInviteSnap> {
        self.invites
            .failed
            .iter()
            .filter(|f| f.account == account && f.room == room)
            .map(|f| FailedInviteSnap {
                invite: f.invite.0,
                sending: f.sending,
            })
            .collect()
    }

    /// Panel `panel`'s invite field, for a view test.
    #[cfg(test)]
    pub(super) fn invite_input(&self, panel: u64) -> Option<Entity<InputState>> {
        self.invites.dialogs.get(&panel).map(|d| d.input.clone())
    }

    /// Panel `panel`'s field for a reason, for a view test.
    #[cfg(test)]
    pub(super) fn invite_reason(&self, panel: u64) -> Option<Entity<InputState>> {
        self.invites.dialogs.get(&panel).map(|d| d.reason.clone())
    }
}

#[cfg(test)]
impl InvitesUi {
    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![("InvitesUi.dialogs", self.dialogs.keys().copied().collect())]
    }
}
