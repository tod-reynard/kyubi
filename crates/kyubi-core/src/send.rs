// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Sending-account checks: which panel's account may send a read receipt or
//! a typing notice, and whether an account's actor may send a message.
//!
//! Component 9 of [verification.md](../../../docs/verification.md),
//! properties SA-1 to SA-18. Two decisions keep an account from acting in
//! another account's name (D11), and both answers are capability tokens
//! (D15):
//!
//! - [`receipt_permit`]: a read receipt or a typing notice goes out only for
//!   the context of the focused panel, its account, its room and its thread
//!   or main timeline (D61), and only under the kind's condition: a read
//!   receipt while the panel's timeline is at its tail, the window is
//!   active and nothing lies over the panels (SA-18), a typing notice while the panel's composer has focus with a
//!   draft that is not empty. `kyubi-ui` builds a [`FocusFacts`] from the
//!   focused panel, asks, and hands the [`ReceiptPermit`] to the account's
//!   actor, which takes it by value. The actor then asks [`receipt_check`]
//!   with its own account, and only the [`OwnReceipt`] it answers with says
//!   what to send: a permit in the wrong actor's hands sends nothing
//!   (SA-16).
//! - [`send_check`]: an account's actor sends a message, reply, edit or
//!   reaction only when the command names the actor's own account, that
//!   account has joined the room, a relation's target event is of the same
//!   (account, room), and no confirmation is due under
//!   `writing.composer.confirm_send`. The actor's send path takes the [`SendPermit`]
//!   by value.
//!
//! What surrounds the two checks in an account's actor is decided here
//! too:
//!
//! - [`SendSession`] keeps whether the session has confirmed a send, asks
//!   [`send_check`] with what reading `writing.composer.confirm_send` gave
//!   ([`ConfirmRead`]), and refuses a send whose setting could not be read;
//! - [`receipt_goes`] says, from what reading `privacy.activity.read_receipts` gave
//!   ([`ReceiptRead`]) and what the read-only gate answered
//!   ([`crate::wrong_account::act_check`]), whether a read receipt is public,
//!   private or not sent at all (D522), and [`typing_step`], from what reading
//!   `privacy.activity.typing_notices` gave ([`PrivacyRead`]), which typing notice is
//!   ended and turned on. A setting that could not be read sends no receipt
//!   and no typing notice.
//!
//! When `kyubi-ui` asks for a permit is decided here as well:
//! [`ReceiptWatch::step`] reads the focus after every change and hands out
//! a read permit once for a context and its newest row, a typing permit
//! when the focused draft changed, and the account whose typing notice has
//! lost its permit and is to be ended. The end goes out as a
//! [`TypingStop`], which names its account as a permit does, and the actor
//! asks [`typing_end`] before it ends anything (SA-17).
//!
//! Which send waits behind a panel's confirmation is decided here too:
//! [`hold_send`] keeps the send that waits there and hands back the one that
//! arrives, as refused; with none waiting, the send that arrives waits
//! (SA-15, D70).
//!
//! A panel's account is the layout's interned account, by which `kyubi-ui`
//! finds the actor, and an actor's account is its `acct-id`'s number, as
//! the key pool names it. A panel's context carries both. Rooms and
//! threads are the shell's interned keys: nothing here holds a Matrix
//! identifier.
use crate::key_pool::AcctId;
#[cfg(verus_only)]
use crate::key_pool::lemma_acct_id_is_its_number;
use crate::layout::AcctRef;
use crate::wrong_account::ActAnswer;
#[cfg(verus_only)]
use crate::wrong_account::ActRefusal;
use vstd::prelude::*;

verus! {

/// SA-1, D61. Whether a request names the focused panel's context: its
/// account, its room, and its thread, or the main timeline. A read receipt
/// says which timeline was read, so a request for one names the thread a
/// thread panel shows and no thread for any other panel (D61). A typing
/// notice is the room's on the wire, and a request for one still names the
/// whole context of the panel whose composer is typed in.
pub closed spec fn spec_names(panel: PanelContext, asked: PanelContext, kind: ReceiptKind) -> bool {
    asked == panel
}

/// SA-2, SA-18. The condition of each kind over the focus state: a read
/// receipt while the focused panel's timeline is at its tail, the window is
/// active and nothing lies over the panels, and a typing notice while the focused panel's composer has focus
/// with a draft that is not empty.
pub closed spec fn spec_condition(focus: FocusFacts, kind: ReceiptKind) -> bool {
    match kind {
        ReceiptKind::Read => focus.at_tail && focus.window_active && !focus.covered,
        ReceiptKind::Typing => focus.composer_focused && focus.draft_nonempty,
    }
}

/// SA-1, SA-2. `receipt_allowed`: a receipt or typing notice may be sent
/// for a context exactly when a panel of one account and one room has
/// focus, the request names that panel's context, and the kind's condition
/// holds. A focused panel without one account and room allows none.
pub closed spec fn spec_receipt_allowed(
    focus: FocusFacts,
    asked: PanelContext,
    kind: ReceiptKind,
) -> bool {
    focus.panel matches Some(panel) && spec_names(panel, asked, kind) && spec_condition(focus, kind)
}

/// SA-5. Whether a command's relation stays in the command's own context: a
/// command without a relation does, and a reply, quote, edit or reaction
/// does exactly when its target event is of the command's (account, room).
pub closed spec fn spec_same_context(cmd: SendFacts) -> bool {
    match cmd.relation {
        None => true,
        Some(target) => target.account == cmd.account && target.room == cmd.room,
    }
}

/// SA-6. Whether `writing.composer.confirm_send` asks for a confirmation: always
/// under `always`, before the session's first confirmation under
/// `first-in-session`, never under `never`.
pub closed spec fn spec_confirmation_due(
    confirm: ConfirmSend,
    confirmed_this_session: bool,
) -> bool {
    confirm is Always || (confirm is FirstInSession && !confirmed_this_session)
}

/// SA-6. Whether the command carries the user's confirmation for its own
/// account. A confirmation that names another account counts for nothing.
pub closed spec fn spec_carries_confirmation(cmd: SendFacts) -> bool {
    cmd.confirmed_for == Some(cmd.account)
}

/// SA-4 to SA-6. The send-as check. A command whose `acct-id` is not the
/// actor's own is refused; then one for a room the account has not joined;
/// then one whose relation crosses contexts. A command that passes those
/// needs a confirmation when one is due and it carries none, and is
/// permitted otherwise, for its (account, room).
pub closed spec fn spec_send(
    cmd: SendFacts,
    actor: AcctId,
    joined: bool,
    confirm: ConfirmSend,
    confirmed_this_session: bool,
) -> SendModel {
    if cmd.account != actor {
        SendModel::Refused(Refusal::NotOwnAccount)
    } else if !joined {
        SendModel::Refused(Refusal::NotJoined)
    } else if !spec_same_context(cmd) {
        SendModel::Refused(Refusal::CrossContext)
    } else if spec_confirmation_due(confirm, confirmed_this_session) && !spec_carries_confirmation(
        cmd,
    ) {
        SendModel::NeedsConfirmation
    } else {
        SendModel::Permit(SendContext { account: cmd.account, room: cmd.room })
    }
}

/// SA-7. Whether a send permit is the answer the send-as check gave for the
/// facts it was issued under.
pub closed spec fn spec_send_permitted(issued: SendIssue, permit: SendContext) -> bool {
    spec_send(
        issued.cmd,
        issued.actor,
        issued.joined,
        issued.confirm,
        issued.confirmed_this_session,
    ) == SendModel::Permit(permit)
}

/// SA-9. Whether a boolean privacy setting counts as on: only when it was
/// read and its value is `true`. A read that failed and an actor without
/// settings give `false`, the safe end of `privacy.activity.typing_notices`.
pub closed spec fn spec_privacy_on(read: PrivacyRead) -> bool {
    read == PrivacyRead::Value(true)
}

/// SA-9, D522. The most that `privacy.activity.read_receipts` lets a read receipt do,
/// from what reading it gave. A setting that could not be read, or that an
/// actor has no route to read, counts as `none`, its safest value.
pub closed spec fn spec_receipt_asked(read: ReceiptRead) -> ReceiptGoes {
    match read {
        ReceiptRead::Value(ReceiptSetting::Public) => ReceiptGoes::Public,
        ReceiptRead::Value(ReceiptSetting::Private) => ReceiptGoes::Private,
        ReceiptRead::Value(ReceiptSetting::None) => ReceiptGoes::Nowhere,
        ReceiptRead::Failed => ReceiptGoes::Nowhere,
        ReceiptRead::Absent => ReceiptGoes::Nowhere,
    }
}

/// SA-9, WA-2. The most that the read-only gate's answer lets a read receipt
/// do. An act that is refused is not done, and nor is one that is withheld,
/// though the gate gives a receipt neither answer.
pub closed spec fn spec_receipt_let_through(act: ActAnswer) -> ReceiptGoes {
    match act {
        ActAnswer::Allowed => ReceiptGoes::Public,
        ActAnswer::Private => ReceiptGoes::Private,
        ActAnswer::Withheld => ReceiptGoes::Nowhere,
        ActAnswer::Refused(_) => ReceiptGoes::Nowhere,
    }
}

/// SA-9. Who learns of a read receipt, counted: nobody, the homeserver, or
/// the homeserver and the people in the room.
pub closed spec fn spec_receipt_reach(goes: ReceiptGoes) -> nat {
    match goes {
        ReceiptGoes::Nowhere => 0,
        ReceiptGoes::Private => 1,
        ReceiptGoes::Public => 2,
    }
}

/// SA-9, D522. Where a read receipt goes: as far as the setting asks and no
/// further than the gate lets it, whichever of the two reaches less.
pub closed spec fn spec_receipt_goes(read: ReceiptRead, act: ActAnswer) -> ReceiptGoes {
    let asked = spec_receipt_asked(read);
    let most = spec_receipt_let_through(act);
    if spec_receipt_reach(asked) <= spec_receipt_reach(most) {
        asked
    } else {
        most
    }
}

/// SA-10. What a typing permit does to the account's typing notice, which
/// is on in the room `on` or nowhere. A notice is turned on only under a
/// typing permit while `privacy.activity.typing_notices` counts as on (SA-9). The
/// notice that is on is ended unless it is the one turned on again: it is
/// in another room, or typing notices are not allowed.
pub closed spec fn spec_typing_step(
    on: Option<u64>,
    permit: ReceiptModel,
    read: PrivacyRead,
) -> TypingStep {
    let start = permit.kind is Typing && spec_privacy_on(read);
    TypingStep { stop: on is Some && !(start && on == Some(permit.context.room)), start }
}

/// SA-10. The room the account's typing notice is on in after a step: the
/// permit's room when the step turned one on, and none otherwise.
pub closed spec fn spec_typing_after(permit: ReceiptModel, step: TypingStep) -> Option<u64> {
    if step.start {
        Some(permit.context.room)
    } else {
        None
    }
}

/// SA-13. What a read receipt was handed out for, if the watch notes one
/// after a step: nothing while no read permit is issued for the focused
/// panel, and otherwise that panel's context and its newest row.
pub closed spec fn spec_read_after(focus: FocusFacts, newest: Option<u64>) -> Option<ReadMark> {
    match focus.panel {
        Some(panel) => if spec_receipt_allowed(focus, panel, ReceiptKind::Read) {
            Some(ReadMark { context: panel, newest })
        } else {
            None
        },
        None => None,
    }
}

/// SA-16. Whether an actor may spend a receipt permit: exactly when the
/// `acct-id` the permit names is the actor's own.
pub closed spec fn spec_own_receipt(permit: ReceiptModel, actor: AcctId) -> bool {
    permit.context.acct == actor
}

/// SA-17. What an actor does about its typing notice, which is on in the
/// room `on` or nowhere, when it is handed the end of one. An end that names
/// another account does nothing. An end that names the actor's own account
/// ends the notice that is on, whatever its room.
pub closed spec fn spec_typing_end(on: Option<u64>, stop: StopModel, actor: AcctId) -> TypingEnd {
    if stop.acct != actor {
        TypingEnd::NotOwnAccount
    } else if on is Some {
        TypingEnd::End
    } else {
        TypingEnd::NoneOn
    }
}

/// SA-14. The account and room a typing permit is issued for under a focus
/// state, if one is: the focused panel's.
pub closed spec fn spec_typing_here(focus: FocusFacts) -> Option<TypingOn> {
    match focus.panel {
        Some(panel) => if spec_receipt_allowed(focus, panel, ReceiptKind::Typing) {
            Some(TypingOn { account: panel.account, acct: panel.acct, room: panel.room })
        } else {
            None
        },
        None => None,
    }
}

/// SA-13, SA-14. One step of the watch: what it notes afterwards and what it
/// hands out. A read permit goes out when one is issued for a context and
/// newest row other than the one noted. The typing notice that is on is
/// ended when no typing permit is issued for its account and room. A typing
/// permit goes out when one is issued and the focused draft changed.
pub closed spec fn spec_watch_step(
    watch: WatchModel,
    focus: FocusFacts,
    newest: Option<u64>,
    draft_changed: bool,
) -> WatchStep {
    let read = spec_read_after(focus, newest);
    let here = spec_typing_here(focus);
    let stop = watch.typing is Some && watch.typing != here;
    let start = here is Some && draft_changed;
    WatchStep {
        watch: WatchModel {
            read,
            typing: if start {
                here
            } else if stop {
                None
            } else {
                watch.typing
            },
        },
        read: read is Some && read != watch.read,
        stop_typing: if stop {
            Some(StopModel { account: watch.typing->0.account, acct: watch.typing->0.acct })
        } else {
            None
        },
        typing: start,
    }
}

/// SA-4, SA-5. The reason the send-as check refuses a command before it
/// looks at any confirmation, if there is one: the wrong account, then the
/// room not joined, then a relation that crosses contexts.
pub closed spec fn spec_first_refusal(cmd: SendFacts, actor: AcctId, joined: bool) -> Option<
    Refusal,
> {
    if cmd.account != actor {
        Some(Refusal::NotOwnAccount)
    } else if !joined {
        Some(Refusal::NotJoined)
    } else if !spec_same_context(cmd) {
        Some(Refusal::CrossContext)
    } else {
        None
    }
}

/// SA-11. The `writing.composer.confirm_send` the check goes by, from what reading
/// the setting gave: the value read; `never`, the default the setting is
/// registered with, for an actor that has no settings at all; and none
/// when the read failed.
pub closed spec fn spec_confirm_of(read: ConfirmRead) -> Option<ConfirmSend> {
    match read {
        ConfirmRead::Value(confirm) => Some(confirm),
        ConfirmRead::Absent => Some(ConfirmSend::Never),
        ConfirmRead::Failed => None,
    }
}

/// SA-11. The send-as check of a session, over what reading
/// `writing.composer.confirm_send` gave. With a value to go by it is SA-4 to SA-6.
/// When the read failed, a command the check refuses anyway keeps that
/// refusal, and every other command is refused because the setting is
/// unread.
pub closed spec fn spec_session_send(
    cmd: SendFacts,
    actor: AcctId,
    joined: bool,
    read: ConfirmRead,
    confirmed: bool,
) -> SendModel {
    match spec_confirm_of(read) {
        Some(confirm) => spec_send(cmd, actor, joined, confirm, confirmed),
        None => match spec_first_refusal(cmd, actor, joined) {
            Some(refusal) => SendModel::Refused(refusal),
            None => SendModel::Refused(Refusal::SettingUnread),
        },
    }
}

/// SA-12. Whether the session has confirmed a send after a check: it had
/// already, or the check permitted a command that carried the user's
/// confirmation for its own account.
pub closed spec fn spec_confirmed_after(
    confirmed: bool,
    cmd: SendFacts,
    answer: SendModel,
) -> bool {
    confirmed || (answer is Permit && spec_carries_confirmation(cmd))
}

/// What a receipt permit is for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReceiptKind {
    /// A read receipt.
    Read,
    /// A typing notice.
    Typing,
}

/// The context of a panel that shows one room through one account: a
/// timeline, or a thread panel.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PanelContext {
    /// The panel's account, as the layout interns it: what `kyubi-ui` finds
    /// the account's actor by.
    pub account: AcctRef,
    /// The same account by its `acct-id`: what the actor knows itself by
    /// (SA-16).
    pub acct: AcctId,
    /// The panel's room, as an interned key.
    pub room: u64,
    /// The thread a thread panel shows, as an interned key, and `None` for
    /// a panel that shows the room's main timeline.
    pub thread: Option<u64>,
}

/// What `kyubi-ui` reports of the window's focus.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FocusFacts {
    /// The focused panel's context, and `None` when no panel has focus or
    /// the focused panel's context is not one account and one room: a
    /// navigator, a view that spans accounts.
    pub panel: Option<PanelContext>,
    /// Whether the focused panel's composer has focus.
    pub composer_focused: bool,
    /// Whether that composer's draft is not empty.
    pub draft_nonempty: bool,
    /// Whether the focused panel's timeline is at its tail.
    pub at_tail: bool,
    /// Whether the window is active.
    pub window_active: bool,
    /// Whether something lies over the panels, so that the user may not see
    /// a new row: a dialog, the palette, a menu that has the keys, the media
    /// viewer.
    pub covered: bool,
}

/// What a receipt permit names.
pub ghost struct ReceiptModel {
    /// The context the receipt or notice is for.
    pub context: PanelContext,
    /// Its kind.
    pub kind: ReceiptKind,
}

/// The permission to send one read receipt or one typing notice for a
/// context. Its fields are private and it cannot be copied: the only way to
/// one is [`receipt_permit`], and the actor's call takes it by value (SA-7).
/// Outside this crate it says only which account it is for. The actor learns
/// what to send from the [`OwnReceipt`] that [`receipt_check`] turns it into
/// (SA-16).
pub struct ReceiptPermit {
    /// The context the receipt or notice is for.
    context: PanelContext,
    /// Its kind.
    kind: ReceiptKind,
    /// The focus state the permit was issued under. It is ghost state,
    /// erased from the built code; the underscore tells rustc the field is
    /// unread there on purpose.
    _issued: Ghost<FocusFacts>,
}

impl View for ReceiptPermit {
    type V = ReceiptModel;

    closed spec fn view(&self) -> ReceiptModel {
        ReceiptModel { context: self.context, kind: self.kind }
    }
}

impl ReceiptPermit {
    /// The focus state this permit was issued under.
    pub closed spec fn issued_under(self) -> FocusFacts {
        self._issued@
    }

    /// SA-7. The permit's context was the focused panel's, and its kind's
    /// condition held, in the focus state the permit was issued under.
    #[verifier::type_invariant]
    spec fn issued_for_the_focused_panel(self) -> bool {
        spec_receipt_allowed(self._issued@, self@.context, self@.kind)
    }

    /// The account that sends the receipt or notice, as the layout interns
    /// it: whose actor the permit is handed to.
    ///
    /// SA-7: the permit satisfies its invariant.
    pub fn account(&self) -> (account: AcctRef)
        ensures
            account == self@.context.account,
            spec_receipt_allowed(self.issued_under(), self@.context, self@.kind),
    {
        proof {
            use_type_invariant(self);
        }
        self.context.account
    }

    /// The room the receipt or notice is for.
    pub(crate) fn room(&self) -> (room: u64)
        ensures
            room == self@.context.room,
            spec_receipt_allowed(self.issued_under(), self@.context, self@.kind),
    {
        proof {
            use_type_invariant(self);
        }
        self.context.room
    }

    /// The thread a read receipt marks read, and `None` for the room's main
    /// timeline (D61).
    pub(crate) fn thread(&self) -> (thread: Option<u64>)
        ensures
            thread == self@.context.thread,
            spec_receipt_allowed(self.issued_under(), self@.context, self@.kind),
    {
        proof {
            use_type_invariant(self);
        }
        self.context.thread
    }

    /// Whether the permit is for a read receipt or a typing notice.
    pub(crate) fn kind(&self) -> (kind: ReceiptKind)
        ensures
            kind == self@.kind,
            spec_receipt_allowed(self.issued_under(), self@.context, self@.kind),
    {
        proof {
            use_type_invariant(self);
        }
        self.kind
    }
}

/// A receipt permit in the hands of the account it names: what the actor's
/// calls for a read receipt and a typing notice take (SA-16). Its fields are
/// private and it cannot be copied: the only way to one is
/// [`receipt_check`].
pub struct OwnReceipt {
    /// The permit it was made from.
    permit: ReceiptPermit,
    /// The actor's own account. It is ghost state, erased from the built
    /// code; the underscore tells rustc the field is unread there on
    /// purpose.
    _actor: Ghost<AcctId>,
}

impl View for OwnReceipt {
    type V = ReceiptModel;

    closed spec fn view(&self) -> ReceiptModel {
        self.permit@
    }
}

impl OwnReceipt {
    /// The focus state the permit was issued under.
    pub closed spec fn issued_under(self) -> FocusFacts {
        self.permit.issued_under()
    }

    /// The account whose actor holds the permit.
    pub closed spec fn held_by(self) -> AcctId {
        self._actor@
    }

    /// SA-16. The permit names the account of the actor that holds it.
    #[verifier::type_invariant]
    spec fn of_the_account_it_names(self) -> bool {
        self@.context.acct == self._actor@
    }

    /// The room the receipt or notice is for.
    ///
    /// SA-7, SA-16: the permit was issued for the focused panel, and that
    /// panel's account is the actor's own.
    pub fn room(&self) -> (room: u64)
        ensures
            room == self@.context.room,
            spec_receipt_allowed(self.issued_under(), self@.context, self@.kind),
            self@.context.acct == self.held_by(),
    {
        proof {
            use_type_invariant(self);
        }
        self.permit.room()
    }

    /// The thread a read receipt marks read, and `None` for the room's main
    /// timeline (D61).
    pub fn thread(&self) -> (thread: Option<u64>)
        ensures
            thread == self@.context.thread,
            spec_receipt_allowed(self.issued_under(), self@.context, self@.kind),
            self@.context.acct == self.held_by(),
    {
        proof {
            use_type_invariant(self);
        }
        self.permit.thread()
    }

    /// Whether the permit is for a read receipt or a typing notice.
    pub fn kind(&self) -> (kind: ReceiptKind)
        ensures
            kind == self@.kind,
            spec_receipt_allowed(self.issued_under(), self@.context, self@.kind),
            self@.context.acct == self.held_by(),
    {
        proof {
            use_type_invariant(self);
        }
        self.permit.kind()
    }
}

/// What a [`TypingStop`] names.
pub ghost struct StopModel {
    /// The account, as the layout interns it.
    pub account: AcctRef,
    /// The account's `acct-id`.
    pub acct: AcctId,
}

/// The end of an account's typing notice, for the account's actor to carry
/// out (SA-14, SA-17). Its fields are private and it cannot be copied: only
/// [`ReceiptWatch::step`] makes one, and [`typing_end`] takes it by value.
pub struct TypingStop {
    /// The account, as the layout interns it.
    account: AcctRef,
    /// The account's `acct-id`.
    acct: AcctId,
}

impl View for TypingStop {
    type V = StopModel;

    closed spec fn view(&self) -> StopModel {
        StopModel { account: self.account, acct: self.acct }
    }
}

impl TypingStop {
    /// The account whose notice is ended, as the layout interns it: whose
    /// actor the end is handed to.
    pub fn account(&self) -> (account: AcctRef)
        ensures
            account == self@.account,
    {
        self.account
    }
}

/// What an actor does when it is handed the end of a typing notice (SA-17).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TypingEnd {
    /// End the notice that is on.
    End,
    /// The account has no notice on: there is nothing to end.
    NoneOn,
    /// The end names another account: nothing is sent.
    NotOwnAccount,
}

/// An (account, room) as an account's actor names it: the account by its
/// `acct-id` and the room by the actor's interned key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SendContext {
    /// The account.
    pub account: AcctId,
    /// The room, as an interned key.
    pub room: u64,
}

/// A send command as the send-as check reads it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SendFacts {
    /// The `acct-id` the command carries: the composer's account.
    pub account: AcctId,
    /// The room the command sends to.
    pub room: u64,
    /// For a reply, quote, edit or reaction, the context its target event was
    /// looked up in; `None` for a command without a relation. The shell looks
    /// a target up by its row in the command's own account and room, so there
    /// SA-5 holds by that lookup, and the check refuses only a caller that
    /// takes the target from elsewhere.
    pub relation: Option<SendContext>,
    /// The account the user's confirmation named, when the command carries
    /// one.
    pub confirmed_for: Option<AcctId>,
}

/// The resolved `writing.composer.confirm_send`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConfirmSend {
    /// `never`: no confirmation.
    Never,
    /// `first-in-session`: a confirmation before the session's first send.
    FirstInSession,
    /// `always`: a confirmation before every send.
    Always,
}

/// Why the send-as check refuses a command.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The command's `acct-id` is not the actor's own.
    NotOwnAccount,
    /// The account has not joined the room.
    NotJoined,
    /// The relation's target event is of another context.
    CrossContext,
    /// `writing.composer.confirm_send` could not be read for the room, so whether
    /// the send needs a confirmation is not known. Only [`SendSession`]
    /// gives this reason.
    SettingUnread,
}

/// What reading `writing.composer.confirm_send` for a command's room gave.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConfirmRead {
    /// The read succeeded: the setting's resolved value.
    Value(ConfirmSend),
    /// There are settings and the read failed: nothing answered, or the
    /// value is none of the setting's three.
    Failed,
    /// The actor has no settings to read: it was started without a
    /// settings route.
    Absent,
}

/// What reading a boolean privacy setting for a room gave:
/// `privacy.activity.typing_notices`, or `writing.composer.read_only` for
/// [`crate::wrong_account::act_check`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PrivacyRead {
    /// The read succeeded: the setting's resolved value.
    Value(bool),
    /// There are settings and the read failed: nothing answered, or the
    /// value is no boolean.
    Failed,
    /// The actor has no settings to read: it was started without a
    /// settings route.
    Absent,
}

/// The values of `privacy.activity.read_receipts`, from the safest to the least safe
/// (D522).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReceiptSetting {
    /// `none`: no receipt is sent.
    None,
    /// `private`: a receipt goes to the homeserver, which shows it to nobody
    /// else.
    Private,
    /// `public`: the people in the room see it too.
    Public,
}

/// What reading `privacy.activity.read_receipts` for a receipt's room or thread gave.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReceiptRead {
    /// The read succeeded: the setting's resolved value.
    Value(ReceiptSetting),
    /// There are settings and the read failed: nothing answered, or the
    /// value is none of the setting's three.
    Failed,
    /// The actor has no settings to read: it was started without a
    /// settings route.
    Absent,
}

/// What becomes of a read receipt (SA-9).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReceiptGoes {
    /// Nothing leaves the machine for it, and the flag that marks a room
    /// unread is left alone too. The shell keeps on this computer how far was
    /// read (D522).
    Nowhere,
    /// It is sent as a private receipt.
    Private,
    /// It is sent as a public receipt.
    Public,
}

/// The context and newest row a read receipt was handed out for (SA-13).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ReadMark {
    /// The focused panel's context.
    pub context: PanelContext,
    /// The panel's newest row, as an interned key, or none for a panel
    /// without rows.
    pub newest: Option<u64>,
}

/// The account and room a typing notice is on for (SA-14).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TypingOn {
    /// The account whose actor turned the notice on.
    pub account: AcctRef,
    /// That account's `acct-id`.
    pub acct: AcctId,
    /// The room, as an interned key.
    pub room: u64,
}

/// What a [`ReceiptWatch`] notes, as the specification reads it.
pub ghost struct WatchModel {
    /// What the last read receipt was handed out for.
    pub read: Option<ReadMark>,
    /// The account and room whose typing notice is on.
    pub typing: Option<TypingOn>,
}

/// One step of a [`ReceiptWatch`], as the specification reads it.
pub ghost struct WatchStep {
    /// What the watch notes afterwards.
    pub watch: WatchModel,
    /// Whether a read permit is handed out.
    pub read: bool,
    /// The account whose typing notice is ended first.
    pub stop_typing: Option<StopModel>,
    /// Whether a typing permit is handed out.
    pub typing: bool,
}

/// What `kyubi-ui` does after a step of its [`ReceiptWatch`], in this
/// order.
pub struct ReceiptAsks {
    /// A read permit to hand to the actor of the account it names.
    pub read: Option<ReceiptPermit>,
    /// The end of a typing notice, to hand to the actor of the account it
    /// names.
    pub stop_typing: Option<TypingStop>,
    /// A typing permit to hand to the actor of the account it names.
    pub typing: Option<ReceiptPermit>,
}

/// What a window remembers of the receipts and typing notices it asked for:
/// the read receipt it handed out last, and the typing notice that is on
/// (SA-13, SA-14). Its fields are private: a watch starts from
/// [`ReceiptWatch::idle`] and changes only by its own steps.
pub struct ReceiptWatch {
    /// What the last read receipt was handed out for.
    read: Option<ReadMark>,
    /// The account and room whose typing notice is on.
    typing: Option<TypingOn>,
}

impl View for ReceiptWatch {
    type V = WatchModel;

    closed spec fn view(&self) -> WatchModel {
        WatchModel { read: self.read, typing: self.typing }
    }
}

/// What a typing permit does to the account's typing notice (SA-10).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TypingStep {
    /// End the notice that is on, before anything else.
    pub stop: bool,
    /// Turn the notice on in the permit's room.
    pub start: bool,
}

/// Whether a session has confirmed a send, for `writing.composer.confirm_send =
/// first-in-session` (SA-6, SA-12). Its field is private: a session starts
/// from [`SendSession::unconfirmed`], and only a check that permits a
/// confirmed command changes it.
pub struct SendSession {
    /// Whether the session has confirmed a send.
    confirmed: bool,
}

impl View for SendSession {
    type V = bool;

    closed spec fn view(&self) -> bool {
        self.confirmed
    }
}

/// The send-as check's answer, as the specification reads it.
pub ghost enum SendModel {
    /// The command may be sent, for this (account, room).
    Permit(SendContext),
    /// The user has to confirm the send first.
    NeedsConfirmation,
    /// The command is refused.
    Refused(Refusal),
}

/// The facts a send permit was issued under.
pub ghost struct SendIssue {
    /// The command.
    pub cmd: SendFacts,
    /// The actor's own account.
    pub actor: AcctId,
    /// Whether that account had joined the room.
    pub joined: bool,
    /// The resolved `writing.composer.confirm_send`.
    pub confirm: ConfirmSend,
    /// Whether the session had confirmed a send already.
    pub confirmed_this_session: bool,
}

/// The permission to send one message, reply, edit or reaction to a room
/// through an account. Its fields are private and it cannot be copied: the
/// only way to one is [`send_check`], and the actor's send path takes it by
/// value (SA-7).
pub struct SendPermit {
    /// The account that sends.
    account: AcctId,
    /// The room it sends to.
    room: u64,
    /// The facts the permit was issued under. It is ghost state, erased
    /// from the built code; the underscore tells rustc the field is unread
    /// there on purpose.
    _issued: Ghost<SendIssue>,
}

impl View for SendPermit {
    type V = SendContext;

    closed spec fn view(&self) -> SendContext {
        SendContext { account: self.account, room: self.room }
    }
}

impl SendPermit {
    /// The facts this permit was issued under.
    pub closed spec fn issued_under(self) -> SendIssue {
        self._issued@
    }

    /// SA-7. The send-as check permitted this (account, room) under the
    /// facts the permit was issued under.
    #[verifier::type_invariant]
    spec fn issued_by_the_check(self) -> bool {
        spec_send_permitted(self._issued@, self@)
    }

    /// The account that sends. The actor that takes the permit checks that
    /// this is its own account.
    ///
    /// SA-7: the permit satisfies its invariant.
    pub fn account(&self) -> (account: AcctId)
        ensures
            account == self@.account,
            spec_send_permitted(self.issued_under(), self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.account
    }

    /// The room the account sends to.
    pub fn room(&self) -> (room: u64)
        ensures
            room == self@.room,
            spec_send_permitted(self.issued_under(), self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.room
    }
}

/// The send-as check's answer.
pub enum SendAnswer {
    /// The command may be sent: the permit for its (account, room).
    Permit(SendPermit),
    /// The user has to confirm the send first, in a dialog that names the
    /// account.
    NeedsConfirmation,
    /// The command is refused.
    Refused(Refusal),
}

impl View for SendAnswer {
    type V = SendModel;

    open spec fn view(&self) -> SendModel {
        match self {
            SendAnswer::Permit(permit) => SendModel::Permit(permit@),
            SendAnswer::NeedsConfirmation => SendModel::NeedsConfirmation,
            SendAnswer::Refused(refusal) => SendModel::Refused(*refusal),
        }
    }
}

/// Whether two threads, or two main timelines, are the same.
fn same_thread(left: Option<u64>, right: Option<u64>) -> (same: bool)
    ensures
        same == (left == right),
{
    match (left, right) {
        (None, None) => true,
        (Some(l), Some(r)) => l == r,
        _ => false,
    }
}

/// Decides whether a read receipt or a typing notice may be sent for the
/// context `asked`, given what `kyubi-ui` reports of the window's focus.
///
/// - SA-1: a permit is issued exactly when `asked` is the focused panel's
///   context, account, room and thread or main timeline (D61), and the
///   kind's condition holds. It names that context and that kind. A focused
///   panel without one account and room gets none.
/// - SA-2: a typing permit exactly when that panel's composer has focus
///   with a draft that is not empty; a read-receipt permit exactly when its
///   timeline is at its tail, the window is active and nothing lies over the
///   panels.
/// - SA-18: so nothing is marked read by itself while something lies over
///   the panels. That changes no typing permit.
/// - SA-3: so for one focus state at most one context, and one account, can
///   get a permit.
/// - SA-8: the function has no precondition and never panics.
pub fn receipt_permit(focus: FocusFacts, asked: PanelContext, kind: ReceiptKind) -> (permit: Option<
    ReceiptPermit,
>)
    ensures
        permit is Some <==> spec_receipt_allowed(focus, asked, kind),
        // SA-1. Only the focused panel's own context.
        permit is Some ==> focus.panel == Some(asked),
        permit matches Some(issued) ==> issued@.context == asked && issued@.kind == kind
            && issued.issued_under() == focus,
        focus.panel is None ==> permit is None,
        // SA-2. The kind's condition.
        kind is Read ==> (permit is Some <==> focus.panel == Some(asked) && focus.at_tail
            && focus.window_active && !focus.covered),
        kind is Typing ==> (permit is Some <==> focus.panel == Some(asked) && focus.composer_focused
            && focus.draft_nonempty),
{
    let named = match focus.panel {
        None => false,
        Some(panel) => same_context(panel, asked),
    };
    let condition = match kind {
        ReceiptKind::Read => focus.at_tail && focus.window_active && !focus.covered,
        ReceiptKind::Typing => focus.composer_focused && focus.draft_nonempty,
    };
    if named && condition {
        Some(ReceiptPermit { context: asked, kind, _issued: Ghost(focus) })
    } else {
        None
    }
}

/// Decides whether an actor may spend a receipt permit it was handed:
/// `actor` is the actor's own account. The actor asks before it does
/// anything else with the permit.
///
/// - SA-16: the answer is the permit to send by exactly when the `acct-id`
///   the permit names is the actor's own, whatever its kind, its room and
///   the layout's name for its account. It allows what the permit allows and
///   nothing else. Otherwise there is none, the permit is spent, and the
///   actor sends nothing.
/// - SA-8: the function has no precondition and never panics.
pub fn receipt_check(permit: ReceiptPermit, actor: AcctId) -> (own: Option<OwnReceipt>)
    ensures
        own is Some <==> spec_own_receipt(permit@, actor),
        // SA-16. Exactly the account the permit names.
        own is Some <==> permit@.context.acct == actor,
        own matches Some(o) ==> o@ == permit@ && o.issued_under() == permit.issued_under()
            && o.held_by() == actor,
        // SA-16. What is sent is sent by the focused panel's account.
        own is Some <==> (permit.issued_under().panel matches Some(panel) && panel.acct == actor),
{
    proof {
        use_type_invariant(&permit);
    }
    if permit.context.acct.same(actor) {
        Some(OwnReceipt { permit, _actor: Ghost(actor) })
    } else {
        None
    }
}

/// Decides what an actor does when it is handed the end of a typing notice.
/// `on` is the room the account's notice is on in, as an interned key, or
/// none, and `actor` is the actor's own account.
///
/// - SA-17: an end that names another account ends nothing, and nothing is
///   sent. One that names the actor's own ends the notice that is on,
///   whatever its room, and does nothing when none is.
/// - SA-8: the function has no precondition and never panics.
#[expect(
    clippy::needless_pass_by_value,
    reason = "the stop is spent, so that one end ends one notice"
)]
pub fn typing_end(on: Option<u64>, stop: TypingStop, actor: AcctId) -> (end: TypingEnd)
    ensures
        end == spec_typing_end(on, stop@, actor),
        end is NotOwnAccount <==> stop@.acct != actor,
        end is End <==> stop@.acct == actor && on is Some,
        end is NoneOn <==> stop@.acct == actor && on is None,
{
    if !stop.acct.same(actor) {
        return TypingEnd::NotOwnAccount;
    }
    match on {
        Some(_) => TypingEnd::End,
        None => TypingEnd::NoneOn,
    }
}

/// Decides whether an account's actor may send a command: a message, or a
/// reply, quote, edit or reaction with the context of its target event.
/// `actor` is the actor's own account, `joined` whether that account has
/// joined the command's room, `confirm` the resolved `writing.composer.confirm_send`
/// and `confirmed_this_session` whether the session has confirmed a send
/// already.
///
/// - SA-4: the answer is a permit exactly when the command's `acct-id` is
///   the actor's own, the account has joined the room, a relation stays in
///   the command's context, and no confirmation is due. The permit names
///   that account and room.
/// - SA-5: a relation whose target event is of another (account, room) is
///   refused.
/// - SA-6: under `always`, or under `first-in-session` before the session's
///   first confirmation, the answer is `NeedsConfirmation` unless the
///   command carries the user's confirmation for its own account. A refusal
///   comes before a confirmation: the user is never asked to confirm a send
///   that would be refused.
/// - SA-8: the function has no precondition and never panics.
pub fn send_check(
    cmd: SendFacts,
    actor: AcctId,
    joined: bool,
    confirm: ConfirmSend,
    confirmed_this_session: bool,
) -> (answer: SendAnswer)
    ensures
        answer@ == spec_send(cmd, actor, joined, confirm, confirmed_this_session),
        // SA-4. Binding.
        answer matches SendAnswer::Permit(permit) ==> permit@.account == actor && permit@.account
            == cmd.account && permit@.room == cmd.room && joined,
        cmd.account != actor ==> answer@ == SendModel::Refused(Refusal::NotOwnAccount),
        cmd.account == actor && !joined ==> answer@ == SendModel::Refused(Refusal::NotJoined),
        // SA-5. No cross-context relation.
        cmd.relation matches Some(target) && (target.account != cmd.account || target.room
            != cmd.room) ==> answer is Refused,
        // SA-6. Confirmation.
        (confirm is Always || (confirm is FirstInSession && !confirmed_this_session))
            && cmd.confirmed_for != Some(cmd.account) ==> !(answer is Permit),
        confirm is Never ==> !(answer is NeedsConfirmation),
{
    proof {
        lemma_acct_id_is_its_number(cmd.account, actor);
    }
    if cmd.account.raw() != actor.raw() {
        return SendAnswer::Refused(Refusal::NotOwnAccount);
    }
    if !joined {
        return SendAnswer::Refused(Refusal::NotJoined);
    }
    let same_context = match cmd.relation {
        None => true,
        Some(target) => {
            proof {
                lemma_acct_id_is_its_number(target.account, cmd.account);
            }
            target.account.raw() == cmd.account.raw() && target.room == cmd.room
        },
    };
    if !same_context {
        return SendAnswer::Refused(Refusal::CrossContext);
    }
    let due = match confirm {
        ConfirmSend::Always => true,
        ConfirmSend::FirstInSession => !confirmed_this_session,
        ConfirmSend::Never => false,
    };
    let carried = match cmd.confirmed_for {
        None => false,
        Some(named) => {
            proof {
                lemma_acct_id_is_its_number(named, cmd.account);
            }
            named.raw() == cmd.account.raw()
        },
    };
    if due && !carried {
        return SendAnswer::NeedsConfirmation;
    }
    SendAnswer::Permit(
        SendPermit {
            account: cmd.account,
            room: cmd.room,
            _issued: Ghost(SendIssue { cmd, actor, joined, confirm, confirmed_this_session }),
        },
    )
}

/// The reason the send-as check refuses a command before any confirmation.
fn first_refusal(cmd: SendFacts, actor: AcctId, joined: bool) -> (refusal: Option<Refusal>)
    ensures
        refusal == spec_first_refusal(cmd, actor, joined),
{
    proof {
        lemma_acct_id_is_its_number(cmd.account, actor);
    }
    if cmd.account.raw() != actor.raw() {
        return Some(Refusal::NotOwnAccount);
    }
    if !joined {
        return Some(Refusal::NotJoined);
    }
    let same_context = match cmd.relation {
        None => true,
        Some(target) => {
            proof {
                lemma_acct_id_is_its_number(target.account, cmd.account);
            }
            target.account.raw() == cmd.account.raw() && target.room == cmd.room
        },
    };
    if same_context {
        None
    } else {
        Some(Refusal::CrossContext)
    }
}

impl SendSession {
    /// A session that has confirmed no send.
    pub fn unconfirmed() -> (session: SendSession)
        ensures
            !session@,
    {
        SendSession { confirmed: false }
    }

    /// Decides whether the session's actor may send a command, as
    /// [`send_check`] does, from what reading `writing.composer.confirm_send` for
    /// the command's room gave, and notes a confirmation.
    ///
    /// - SA-11: with a value read, the answer is [`send_check`]'s for that
    ///   value and for whether the session has confirmed a send. An actor
    ///   without settings goes by `never`, the setting's registered
    ///   default. When the read failed nothing is permitted and no
    ///   confirmation is asked: a command the check refuses anyway keeps
    ///   its reason, and every other command is refused with
    ///   `SettingUnread`.
    /// - SA-12: the session has confirmed a send after the check exactly
    ///   when it had before, or the answer is a permit for a command that
    ///   carried the user's confirmation for its own account. A refused
    ///   command, one that still needs its confirmation and one that
    ///   carried none change nothing.
    /// - SA-8: the function has no precondition and never panics.
    pub fn check(
        &mut self,
        cmd: SendFacts,
        actor: AcctId,
        joined: bool,
        read: ConfirmRead,
    ) -> (answer: SendAnswer)
        ensures
            answer@ == spec_session_send(cmd, actor, joined, read, old(self)@),
            final(self)@ == spec_confirmed_after(old(self)@, cmd, answer@),
            // SA-11. An unread setting permits nothing and asks nothing.
            read is Failed ==> answer is Refused,
            read matches ConfirmRead::Value(confirm) ==> answer@ == spec_send(
                cmd,
                actor,
                joined,
                confirm,
                old(self)@,
            ),
            read is Absent ==> answer@ == spec_send(
                cmd,
                actor,
                joined,
                ConfirmSend::Never,
                old(self)@,
            ),
            // SA-4. A permit still binds the actor's own account and room.
            answer matches SendAnswer::Permit(permit) ==> permit@.account == actor && permit@.room
                == cmd.room && joined,
            // SA-12. Confirmed only by a permit for a confirmed command.
            final(self)@ <==> old(self)@ || (answer is Permit && cmd.confirmed_for == Some(
                cmd.account,
            )),
    {
        let confirm = match read {
            ConfirmRead::Value(confirm) => confirm,
            ConfirmRead::Absent => ConfirmSend::Never,
            ConfirmRead::Failed => {
                return match first_refusal(cmd, actor, joined) {
                    Some(refusal) => SendAnswer::Refused(refusal),
                    None => SendAnswer::Refused(Refusal::SettingUnread),
                };
            },
        };
        let answer = send_check(cmd, actor, joined, confirm, self.confirmed);
        let carried = match cmd.confirmed_for {
            None => false,
            Some(named) => {
                proof {
                    lemma_acct_id_is_its_number(named, cmd.account);
                }
                named.raw() == cmd.account.raw()
            },
        };
        if carried && matches!(answer, SendAnswer::Permit(_)) {
            self.confirmed = true;
        }
        answer
    }

    /// Whether the session has confirmed a send.
    pub fn confirmed(&self) -> (confirmed: bool)
        ensures
            confirmed == self@,
    {
        self.confirmed
    }
}

/// Whether two contexts are the same.
fn same_context(left: PanelContext, right: PanelContext) -> (same: bool)
    ensures
        same == (left == right),
{
    left.account.same(right.account) && left.acct.same(right.acct) && left.room == right.room
        && same_thread(left.thread, right.thread)
}

impl ReceiptWatch {
    /// A watch that has handed out nothing.
    pub fn idle() -> (watch: ReceiptWatch)
        ensures
            watch@ == (WatchModel { read: None, typing: None }),
    {
        ReceiptWatch { read: None, typing: None }
    }

    /// Decides what `kyubi-ui` asks of the account actors after a change of
    /// focus, rows, window activation or draft. `focus` is what it reports
    /// of the window's focus, `newest` the focused panel's newest row, and
    /// `draft_changed` whether the focused panel's draft changed since the
    /// last step.
    ///
    /// - SA-13: a read permit is handed out exactly when one is issued for
    ///   the focused panel (SA-1, SA-2) and the watch does not note that
    ///   panel's context with that newest row as handed out already. While
    ///   none is issued the watch notes nothing, so a refocus, a
    ///   reactivation and a new row each ask again, and a step that repeats
    ///   the last one's focus and newest row asks for no second receipt.
    /// - SA-18: while something lies over the panels no read permit is handed
    ///   out and nothing is noted, so the first step after it is gone asks,
    ///   as after a reactivation.
    /// - SA-14: a typing permit is handed out exactly when one is issued
    ///   and the focused draft changed. The account whose typing notice is
    ///   on is named to end it exactly when no typing permit is issued for
    ///   that account and room. So after every step the notice the watch
    ///   notes as on, if any, is one a typing permit is issued for in that
    ///   step's focus: no notice outlives its permit, and at most one is
    ///   on.
    /// - SA-8: the function has no precondition and never panics.
    pub fn step(&mut self, focus: FocusFacts, newest: Option<u64>, draft_changed: bool) -> (asks:
        ReceiptAsks)
        ensures
            final(self)@ == spec_watch_step(old(self)@, focus, newest, draft_changed).watch,
            asks.read is Some == spec_watch_step(old(self)@, focus, newest, draft_changed).read,
            asks.stop_typing is Some <==> spec_watch_step(
                old(self)@,
                focus,
                newest,
                draft_changed,
            ).stop_typing is Some,
            asks.stop_typing matches Some(stop) ==> spec_watch_step(
                old(self)@,
                focus,
                newest,
                draft_changed,
            ).stop_typing == Some(stop@),
            asks.typing is Some == spec_watch_step(old(self)@, focus, newest, draft_changed).typing,
            // SA-13. A read permit is the focused panel's, and is new.
            asks.read matches Some(permit) ==> focus.panel == Some(permit@.context)
                && permit@.kind is Read && old(self)@.read != Some(
                ReadMark { context: permit@.context, newest },
            ),
            // SA-18. Nothing covered is marked read, or noted as read.
            focus.covered ==> asks.read is None && final(self)@.read is None,
            // SA-14. A typing permit is the focused panel's, after a change
            // of its draft.
            asks.typing matches Some(permit) ==> focus.panel == Some(permit@.context)
                && permit@.kind is Typing && draft_changed,
            // SA-14, SA-17. An end names the account whose notice was on.
            asks.stop_typing matches Some(stop) ==> old(self)@.typing matches Some(on)
                && stop@.account == on.account && stop@.acct == on.acct,
            // SA-14. The notice noted as on has its permit.
            final(self)@.typing is Some ==> final(self)@.typing == spec_typing_here(focus),
    {
        let read_permit = match focus.panel {
            Some(panel) => receipt_permit(focus, panel, ReceiptKind::Read),
            None => None,
        };
        let typing_permit = match focus.panel {
            Some(panel) => receipt_permit(focus, panel, ReceiptKind::Typing),
            None => None,
        };
        // The read receipt: once for a context and its newest row.
        let read = if let (Some(permit), Some(panel)) = (read_permit, focus.panel) {
            let noted = match self.read {
                Some(mark) => same_context(mark.context, panel) && same_thread(mark.newest, newest),
                None => false,
            };
            self.read = Some(ReadMark { context: panel, newest });
            if noted {
                None
            } else {
                Some(permit)
            }
        } else {
            self.read = None;
            None
        };
        // The typing notice: ended where its permit is gone, and turned on
        // by a change of the focused draft.
        let here = match (&typing_permit, focus.panel) {
            (Some(_), Some(panel)) => Some(
                TypingOn { account: panel.account, acct: panel.acct, room: panel.room },
            ),
            _ => None,
        };
        let stop_typing = match self.typing {
            Some(on) => {
                let kept = match here {
                    Some(now) => on.account.same(now.account) && on.acct.same(now.acct) && on.room
                        == now.room,
                    None => false,
                };
                if kept {
                    None
                } else {
                    self.typing = None;
                    Some(TypingStop { account: on.account, acct: on.acct })
                }
            },
            None => None,
        };
        let typing = if draft_changed {
            if typing_permit.is_some() {
                self.typing = here;
            }
            typing_permit
        } else {
            None
        };
        ReceiptAsks { read, stop_typing, typing }
    }

    /// Notes that the read permit of the last step was not taken: the
    /// account's actor is gone. The next step that issues one hands it out
    /// again.
    pub fn read_not_taken(&mut self)
        ensures
            final(self)@ == (WatchModel { read: None, typing: old(self)@.typing }),
    {
        self.read = None;
    }

    /// Notes that the typing permit of the last step was not taken, so no
    /// notice was turned on.
    pub fn typing_not_taken(&mut self)
        ensures
            final(self)@ == (WatchModel { read: old(self)@.read, typing: None }),
    {
        self.typing = None;
    }
}

/// Decides where a read receipt goes, from what reading
/// `privacy.activity.read_receipts` for its room or thread gave, and from what
/// [`crate::wrong_account::act_check`] answered there for
/// [`crate::wrong_account::Act::ReadReceipt`].
///
/// - SA-9: public exactly when the setting was read as `public` and the gate
///   allows the receipt. Private when it was read as `private`, or as
///   `public` where the gate asks for a private one. Nothing is sent when it
///   was read as `none`, could not be read or has no route to be read,
///   whatever the gate says, and nothing when the gate refuses or withholds
///   the act, which it does to no receipt (WA-1, WA-2).
/// - SA-8: the function has no precondition and never panics.
pub fn receipt_goes(read: ReceiptRead, act: ActAnswer) -> (goes: ReceiptGoes)
    ensures
        goes == spec_receipt_goes(read, act),
        // Each answer, exactly when.
        goes is Public <==> read == ReceiptRead::Value(ReceiptSetting::Public) && act is Allowed,
        goes is Private <==> (read == ReceiptRead::Value(ReceiptSetting::Private) && (act is Allowed
            || act is Private)) || (read == ReceiptRead::Value(ReceiptSetting::Public)
            && act is Private),
        goes is Nowhere <==> read == ReceiptRead::Value(ReceiptSetting::None) || read is Failed
            || read is Absent || act is Withheld || act is Refused,
{
    match (read, act) {
        (_, ActAnswer::Withheld | ActAnswer::Refused(_))
        | (
            ReceiptRead::Value(ReceiptSetting::None)
            | ReceiptRead::Failed
            | ReceiptRead::Absent,
            _,
        ) => ReceiptGoes::Nowhere,
        (ReceiptRead::Value(ReceiptSetting::Private), _)
        | (ReceiptRead::Value(ReceiptSetting::Public), ActAnswer::Private) => ReceiptGoes::Private,
        (ReceiptRead::Value(ReceiptSetting::Public), ActAnswer::Allowed) => ReceiptGoes::Public,
    }
}

/// Decides what a typing permit does to the account's typing notice. `on`
/// is the room the notice is on in, as an interned key, or none; `read` is
/// what reading `privacy.activity.typing_notices` for the permit's room gave.
///
/// - SA-10: a notice is turned on exactly when the permit is a typing
///   permit and the setting was read and is `true` (SA-9), and then in the
///   permit's room. The notice that is on is ended first, unless it is in
///   that same room and is turned on again. So an account has at most one
///   typing notice on, none is turned on without a typing permit, and none
///   stays on once typing notices are off or their setting is unread.
/// - SA-16: the permit is one [`receipt_check`] gave this account's actor.
/// - SA-8: the function has no precondition and never panics.
pub fn typing_step(on: Option<u64>, permit: &OwnReceipt, read: PrivacyRead) -> (step: TypingStep)
    ensures
        step == spec_typing_step(on, permit@, read),
        step.start <==> permit@.kind is Typing && read == PrivacyRead::Value(true),
        step.stop <==> on is Some && !(step.start && on == Some(permit@.context.room)),
        // The notice on afterwards is in the permit's room, or nowhere.
        spec_typing_after(permit@, step) == (if step.start {
            Some(permit@.context.room)
        } else {
            None::<u64>
        }),
{
    let allowed = match read {
        PrivacyRead::Value(value) => value,
        PrivacyRead::Failed | PrivacyRead::Absent => false,
    };
    let permit = &permit.permit;
    let start = allowed && matches!(permit.kind, ReceiptKind::Typing);
    let stop = match on {
        None => false,
        Some(room) => !(start && room == permit.context.room),
    };
    TypingStep { stop, start }
}

/// SA-15. What a panel holds behind its confirmation once a send arrives
/// that has to wait (D70): the send that waits there already stays, and the
/// one that arrived is refused; with none waiting, the one that arrived
/// waits and nothing is refused.
pub closed spec fn spec_hold_send<T>(waiting: Option<T>, arriving: T) -> Held<T> {
    match waiting {
        Some(first) => Held { waits: first, refused: Some(arriving) },
        None => Held { waits: arriving, refused: None },
    }
}

/// SA-15. The send that waits behind a panel's confirmation after a run of
/// sends arrived there, each of which had to wait, and none was answered:
/// what [`spec_hold_send`] leaves waiting, one arrival after another.
pub closed spec fn spec_waits_after<T>(waiting: Option<T>, arrivals: Seq<T>) -> Option<T>
    decreases arrivals.len(),
{
    if arrivals.len() == 0 {
        waiting
    } else {
        Some(spec_hold_send(spec_waits_after(waiting, arrivals.drop_last()), arrivals.last()).waits)
    }
}

/// What a panel holds behind its confirmation after a send arrived that has
/// to wait for the user.
pub struct Held<T> {
    /// The send that waits now.
    pub waits: T,
    /// The send that arrived while another waited. It is refused: the panel
    /// does not hold it, never sends it, and says why in the status line.
    pub refused: Option<T>,
}

/// Decides which send waits behind a panel's confirmation when `arriving`
/// has to wait for the user (SA-6) and `waiting` is the send that waits
/// there already, if one does. The sends are the shell's own values and are
/// not read.
///
/// SA-15 (D70): one send waits a panel, and a send that waits is never
/// replaced. While one waits, the send that arrives is refused and handed
/// back, for the panel to say so in its status line, and the one that
/// waited stays: the confirmation the user is reading does not change, and
/// answering it confirms or cancels that send and no other. With none
/// waiting, the send that arrives waits and nothing is refused. The
/// function has no precondition and never panics.
pub fn hold_send<T>(waiting: Option<T>, arriving: T) -> (held: Held<T>)
    ensures
        held == spec_hold_send(waiting, arriving),
        // The send that waits stays, and the one that arrives is refused.
        waiting matches Some(first) ==> held.waits == first && held.refused == Some(arriving),
        // With none waiting, the send that arrives waits.
        waiting is None ==> held.waits == arriving && held.refused is None,
        // A send is refused exactly while another waits.
        held.refused is Some <==> waiting is Some,
{
    match waiting {
        Some(first) => Held { waits: first, refused: Some(arriving) },
        None => Held { waits: arriving, refused: None },
    }
}

/// SA-15. One send waits, and a send that arrives never takes its place
/// (D70): while one waits it stays and the arriving send is refused, and
/// with none waiting the arriving send waits and nothing is refused. Every
/// send given is handed back, as the one that waits or as the one refused,
/// and none is made up.
pub proof fn lemma_sa15_the_send_that_waits_stays<T>(waiting: Option<T>, first: T, second: T)
    ensures
        spec_hold_send(Some(first), second) == (Held { waits: first, refused: Some(second) }),
        spec_hold_send(None::<T>, first) == (Held { waits: first, refused: None::<T> }),
        spec_hold_send(waiting, first).refused is Some <==> waiting is Some,
        waiting matches Some(held) ==> spec_hold_send(waiting, first).waits == held,
        spec_hold_send(waiting, first).waits == first || spec_hold_send(waiting, first).refused
            == Some(first),
        spec_hold_send(Some(spec_hold_send(waiting, first).waits), second).waits == spec_hold_send(
            waiting,
            first,
        ).waits,
        spec_hold_send(Some(spec_hold_send(waiting, first).waits), second).refused == Some(second),
{
}

/// SA-15. Over any run of sends that arrive at a panel and have to wait,
/// with none answered meanwhile: the send that waited at the beginning
/// still waits at the end; with none waiting at the beginning, the first
/// send of the run waits at the end; and every later send of the run was
/// refused when it arrived, because one was waiting then.
pub proof fn lemma_sa15_the_first_send_waits_through_any_run<T>(
    waiting: Option<T>,
    arrivals: Seq<T>,
)
    ensures
        waiting matches Some(first) ==> spec_waits_after(waiting, arrivals) == Some(first),
        waiting is None && arrivals.len() > 0 ==> spec_waits_after(waiting, arrivals) == Some(
            arrivals[0],
        ),
        waiting is None && arrivals.len() == 0 ==> spec_waits_after(waiting, arrivals) is None,
        forall|i: int|
            0 <= i < arrivals.len() && (i > 0 || waiting is Some) ==> (#[trigger] spec_hold_send(
                spec_waits_after(waiting, arrivals.take(i)),
                arrivals[i],
            )).refused == Some(arrivals[i]),
{
    lemma_sa15_what_waits_after_a_run(waiting, arrivals);
    assert forall|i: int| 0 <= i < arrivals.len() && (i > 0 || waiting is Some) implies (
    #[trigger] spec_hold_send(spec_waits_after(waiting, arrivals.take(i)), arrivals[i])).refused
        == Some(arrivals[i]) by {
        lemma_sa15_what_waits_after_a_run(waiting, arrivals.take(i));
    }
}

/// SA-15, by induction over the run: what waits after it is the send that
/// waited at its beginning, or with none the run's first send, or none for
/// an empty run with none waiting.
proof fn lemma_sa15_what_waits_after_a_run<T>(waiting: Option<T>, arrivals: Seq<T>)
    ensures
        spec_waits_after(waiting, arrivals) == (if waiting is Some {
            waiting
        } else if arrivals.len() == 0 {
            None::<T>
        } else {
            Some(arrivals[0])
        }),
    decreases arrivals.len(),
{
    if arrivals.len() > 0 {
        lemma_sa15_what_waits_after_a_run(waiting, arrivals.drop_last());
    }
}

/// SA-1. Focused account only: a receipt or typing notice is allowed
/// exactly for the context of the focused panel, under the kind's
/// condition, and a focus state without a panel of one account and room
/// allows none.
pub proof fn lemma_sa1_focused_context_only(
    focus: FocusFacts,
    asked: PanelContext,
    kind: ReceiptKind,
)
    ensures
        spec_receipt_allowed(focus, asked, kind) <==> focus.panel == Some(asked) && spec_condition(
            focus,
            kind,
        ),
        spec_receipt_allowed(focus, asked, kind) ==> (focus.panel matches Some(panel)
            && panel.account == asked.account && panel.acct == asked.acct && panel.room
            == asked.room && panel.thread == asked.thread),
        focus.panel is None ==> !spec_receipt_allowed(focus, asked, kind),
{
}

/// SA-2. Conditions: a typing notice exactly while the focused panel's
/// composer has focus with a draft that is not empty, and a read receipt
/// exactly while its timeline is at its tail, the window is active and
/// nothing lies over the panels. Neither condition reads the other's facts.
pub proof fn lemma_sa2_conditions(focus: FocusFacts, asked: PanelContext)
    ensures
        spec_condition(focus, ReceiptKind::Typing) <==> focus.composer_focused
            && focus.draft_nonempty,
        spec_condition(focus, ReceiptKind::Read) <==> focus.at_tail && focus.window_active
            && !focus.covered,
        spec_receipt_allowed(focus, asked, ReceiptKind::Typing) <==> focus.panel == Some(asked)
            && focus.composer_focused && focus.draft_nonempty,
        spec_receipt_allowed(focus, asked, ReceiptKind::Read) <==> focus.panel == Some(asked)
            && focus.at_tail && focus.window_active && !focus.covered,
{
}

/// SA-18. Something over the panels holds read receipts back as an inactive
/// window does, and does nothing else: a covered window and an inactive one
/// take the same step of the watch, whatever else holds, and what lies over
/// the panels alone changes no typing permit, starts no notice and ends
/// none.
pub proof fn lemma_sa18_covered_is_as_inactive(
    watch: WatchModel,
    focus: FocusFacts,
    newest: Option<u64>,
    changed: bool,
)
    ensures
        spec_watch_step(watch, FocusFacts { covered: true, ..focus }, newest, changed)
            == spec_watch_step(
            watch,
            FocusFacts { window_active: false, ..focus },
            newest,
            changed,
        ),
        ({
            let under = spec_watch_step(
                watch,
                FocusFacts { covered: true, ..focus },
                newest,
                changed,
            );
            let bare = spec_watch_step(
                watch,
                FocusFacts { covered: false, ..focus },
                newest,
                changed,
            );
            &&& under.typing == bare.typing
            &&& under.stop_typing == bare.stop_typing
            &&& under.watch.typing == bare.watch.typing
        }),
{
}

/// SA-18 in a run. A timeline at its tail in an active window, row 7 its
/// newest and marked read. A dialog opens over it, a row 8 arrives, and the
/// dialog closes: 8 is asked about when it closes and not before. With no
/// row in between, 7 is asked about again then, as after a reactivation.
pub proof fn lemma_sa18_a_row_that_comes_under_a_dialog(panel: PanelContext)
    ensures
        ({
            let open = FocusFacts {
                panel: Some(panel),
                composer_focused: false,
                draft_nonempty: false,
                at_tail: true,
                window_active: true,
                covered: false,
            };
            let under = FocusFacts { covered: true, ..open };
            let start = WatchModel { read: None, typing: None };
            let seen = spec_watch_step(start, open, Some(7), false);
            let opened = spec_watch_step(seen.watch, under, Some(7), false);
            let arrived = spec_watch_step(opened.watch, under, Some(8), false);
            &&& seen.read
            &&& !opened.read
            &&& !arrived.read
            &&& spec_watch_step(arrived.watch, open, Some(8), false).read
            &&& spec_watch_step(opened.watch, open, Some(7), false).read
        }),
{
}

/// SA-3. One account: for any focus state, at most one context, and so at
/// most one account, can receive a permit, whatever the kinds asked for.
pub proof fn lemma_sa3_one_account(
    focus: FocusFacts,
    first: PanelContext,
    first_kind: ReceiptKind,
    second: PanelContext,
    second_kind: ReceiptKind,
)
    ensures
        spec_receipt_allowed(focus, first, first_kind) && spec_receipt_allowed(
            focus,
            second,
            second_kind,
        ) ==> first == second && first.account == second.account && first.acct == second.acct,
{
}

/// D61. A read receipt names the thread on screen: while a thread panel has
/// focus, no read receipt is allowed for the room's main timeline or for
/// another thread, and while a panel on the main timeline has focus, none
/// is allowed for any thread.
pub proof fn lemma_sa1_read_receipt_names_the_thread(
    focus: FocusFacts,
    asked: PanelContext,
    kind: ReceiptKind,
)
    ensures
        focus.panel matches Some(panel) && panel.thread != asked.thread ==> !spec_receipt_allowed(
            focus,
            asked,
            kind,
        ),
        focus.panel matches Some(panel) && panel.thread is Some && asked.thread is None
            ==> !spec_receipt_allowed(focus, asked, ReceiptKind::Read),
        focus.panel matches Some(panel) && panel.thread is None && asked.thread is Some
            ==> !spec_receipt_allowed(focus, asked, ReceiptKind::Read),
{
}

/// SA-4. Binding: the send-as check permits a command exactly when its
/// `acct-id` is the actor's own, the account has joined the room, a
/// relation stays in the command's context, and no confirmation is due and
/// missing. The permit names the actor's account and the command's room.
pub proof fn lemma_sa4_binding(
    cmd: SendFacts,
    actor: AcctId,
    joined: bool,
    confirm: ConfirmSend,
    confirmed_this_session: bool,
)
    ensures
        spec_send(cmd, actor, joined, confirm, confirmed_this_session) is Permit <==> cmd.account
            == actor && joined && spec_same_context(cmd) && !(spec_confirmation_due(
            confirm,
            confirmed_this_session,
        ) && !spec_carries_confirmation(cmd)),
        spec_send(cmd, actor, joined, confirm, confirmed_this_session) matches SendModel::Permit(
            context,
        ) ==> context.account == actor && context.account == cmd.account && context.room
            == cmd.room,
        cmd.account != actor ==> spec_send(cmd, actor, joined, confirm, confirmed_this_session)
            == SendModel::Refused(Refusal::NotOwnAccount),
        cmd.account == actor && !joined ==> spec_send(
            cmd,
            actor,
            joined,
            confirm,
            confirmed_this_session,
        ) == SendModel::Refused(Refusal::NotJoined),
{
}

/// SA-5. No cross-context relation: a reply, quote, edit or reaction whose
/// target event is of another (account, room) than the command's is
/// refused, whatever else holds, and a relation in the command's own
/// context is never the reason for a refusal.
pub proof fn lemma_sa5_no_cross_context_relation(
    cmd: SendFacts,
    actor: AcctId,
    joined: bool,
    confirm: ConfirmSend,
    confirmed_this_session: bool,
)
    ensures
        spec_same_context(cmd) <==> (cmd.relation matches Some(target) ==> target.account
            == cmd.account && target.room == cmd.room),
        !spec_same_context(cmd) ==> spec_send(
            cmd,
            actor,
            joined,
            confirm,
            confirmed_this_session,
        ) is Refused,
        spec_same_context(cmd) ==> spec_send(cmd, actor, joined, confirm, confirmed_this_session)
            != SendModel::Refused(Refusal::CrossContext),
{
}

/// SA-6. Confirmation: under `always`, and under `first-in-session` before
/// the session's first confirmation, a command that would otherwise be
/// permitted needs a confirmation unless it carries the user's confirmation
/// for its own account; under `never` none is ever asked for. A command
/// that is refused is refused whatever it carries.
pub proof fn lemma_sa6_confirmation(
    cmd: SendFacts,
    actor: AcctId,
    joined: bool,
    confirm: ConfirmSend,
    confirmed_this_session: bool,
)
    ensures
        spec_confirmation_due(confirm, confirmed_this_session) <==> confirm is Always || (
        confirm is FirstInSession && !confirmed_this_session),
        spec_carries_confirmation(cmd) <==> cmd.confirmed_for == Some(cmd.account),
        spec_send(cmd, actor, joined, confirm, confirmed_this_session) is NeedsConfirmation
            <==> cmd.account == actor && joined && spec_same_context(cmd) && spec_confirmation_due(
            confirm,
            confirmed_this_session,
        ) && !spec_carries_confirmation(cmd),
        spec_confirmation_due(confirm, confirmed_this_session) && !spec_carries_confirmation(cmd)
            ==> !(spec_send(cmd, actor, joined, confirm, confirmed_this_session) is Permit),
        !(spec_send(
            cmd,
            actor,
            joined,
            ConfirmSend::Never,
            confirmed_this_session,
        ) is NeedsConfirmation),
{
}

/// SA-9. Unread privacy settings: a boolean privacy setting counts as on
/// only for the value `true`, and for no other outcome of a read.
pub proof fn lemma_sa9_only_a_read_true_is_on(read: PrivacyRead)
    ensures
        spec_privacy_on(read) <==> read == PrivacyRead::Value(true),
        !spec_privacy_on(PrivacyRead::Failed),
        !spec_privacy_on(PrivacyRead::Absent),
        !spec_privacy_on(PrivacyRead::Value(false)),
{
}

/// SA-9, in values: D522's three settings and the two outcomes without a
/// value, in a room where the gate allows the receipt and in a read-only one,
/// where it asks for a private one.
pub proof fn lemma_sa9_receipts_in_values()
    ensures
        ({
            let none = ReceiptRead::Value(ReceiptSetting::None);
            let private = ReceiptRead::Value(ReceiptSetting::Private);
            let public = ReceiptRead::Value(ReceiptSetting::Public);
            &&& spec_receipt_goes(none, ActAnswer::Allowed) == ReceiptGoes::Nowhere
            &&& spec_receipt_goes(private, ActAnswer::Allowed) == ReceiptGoes::Private
            &&& spec_receipt_goes(public, ActAnswer::Allowed) == ReceiptGoes::Public
            &&& spec_receipt_goes(ReceiptRead::Failed, ActAnswer::Allowed) == ReceiptGoes::Nowhere
            &&& spec_receipt_goes(ReceiptRead::Absent, ActAnswer::Allowed) == ReceiptGoes::Nowhere
            &&& spec_receipt_goes(none, ActAnswer::Private) == ReceiptGoes::Nowhere
            &&& spec_receipt_goes(private, ActAnswer::Private) == ReceiptGoes::Private
            &&& spec_receipt_goes(public, ActAnswer::Private) == ReceiptGoes::Private
            &&& spec_receipt_goes(ReceiptRead::Failed, ActAnswer::Private) == ReceiptGoes::Nowhere
            &&& spec_receipt_goes(ReceiptRead::Absent, ActAnswer::Private) == ReceiptGoes::Nowhere
        }),
{
}

/// SA-9. A safer setting never sends more, and nor does a stricter gate:
/// under any answer of the gate, a receipt reaches no further under `none`
/// than under `private`, nor under `private` than under `public`; a setting
/// that was not read reaches as far as `none` does, which is nobody; and
/// under any setting, a receipt the gate wants private reaches no further
/// than one it allows, and one it withholds or refuses reaches nobody.
pub proof fn lemma_sa9_safer_never_sends_more(read: ReceiptRead, act: ActAnswer, why: ActRefusal)
    ensures
// How far each answer reaches.

        spec_receipt_reach(ReceiptGoes::Nowhere) == 0,
        spec_receipt_reach(ReceiptGoes::Nowhere) < spec_receipt_reach(ReceiptGoes::Private),
        spec_receipt_reach(ReceiptGoes::Private) < spec_receipt_reach(ReceiptGoes::Public),
        // The setting, under the gate's answer `act`.
        spec_receipt_reach(spec_receipt_goes(ReceiptRead::Value(ReceiptSetting::None), act)) == 0,
        spec_receipt_reach(spec_receipt_goes(ReceiptRead::Failed, act)) == 0,
        spec_receipt_reach(spec_receipt_goes(ReceiptRead::Absent, act)) == 0,
        spec_receipt_reach(spec_receipt_goes(ReceiptRead::Value(ReceiptSetting::Private), act))
            <= spec_receipt_reach(
            spec_receipt_goes(ReceiptRead::Value(ReceiptSetting::Public), act),
        ),
        // The gate, under the setting `read`.
        spec_receipt_reach(spec_receipt_goes(read, ActAnswer::Private)) <= spec_receipt_reach(
            spec_receipt_goes(read, ActAnswer::Allowed),
        ),
        spec_receipt_reach(spec_receipt_goes(read, ActAnswer::Withheld)) == 0,
        spec_receipt_reach(spec_receipt_goes(read, ActAnswer::Refused(why))) == 0,
{
}

/// SA-10. The typing notice follows its permit: a step turns a notice on
/// only under a typing permit with the setting read as `true`, ends the
/// notice that is on unless it is turned on again in the same room, and
/// leaves at most the permit's room with a notice. A step whose setting is
/// off or unread leaves none on.
pub proof fn lemma_sa10_typing_follows_the_permit(
    on: Option<u64>,
    permit: ReceiptModel,
    read: PrivacyRead,
)
    ensures
        spec_typing_step(on, permit, read).start <==> permit.kind is Typing && spec_privacy_on(
            read,
        ),
        spec_typing_step(on, permit, read).stop <==> on is Some && !(spec_typing_step(
            on,
            permit,
            read,
        ).start && on == Some(permit.context.room)),
        on matches Some(room) && room != permit.context.room ==> spec_typing_step(
            on,
            permit,
            read,
        ).stop,
        !spec_privacy_on(read) ==> spec_typing_after(
            permit,
            spec_typing_step(on, permit, read),
        ) is None && (on is Some ==> spec_typing_step(on, permit, read).stop),
        spec_typing_after(permit, spec_typing_step(on, permit, read)) matches Some(room) ==> room
            == permit.context.room && permit.kind is Typing,
{
}

/// SA-11. An unread `writing.composer.confirm_send`: when the read failed the
/// session's check permits nothing and asks for no confirmation, and its
/// reason is the check's own refusal where there is one. With a value it is
/// the send-as check, and an actor without settings goes by `never`.
pub proof fn lemma_sa11_an_unread_setting_permits_nothing(
    cmd: SendFacts,
    actor: AcctId,
    joined: bool,
    read: ConfirmRead,
    confirmed: bool,
)
    ensures
        read is Failed ==> spec_session_send(cmd, actor, joined, read, confirmed) is Refused,
        read is Failed ==> (spec_session_send(cmd, actor, joined, read, confirmed)
            == SendModel::Refused(Refusal::SettingUnread) <==> cmd.account == actor && joined
            && spec_same_context(cmd)),
        read matches ConfirmRead::Value(confirm) ==> spec_session_send(
            cmd,
            actor,
            joined,
            read,
            confirmed,
        ) == spec_send(cmd, actor, joined, confirm, confirmed),
        read is Absent ==> spec_session_send(cmd, actor, joined, read, confirmed) == spec_send(
            cmd,
            actor,
            joined,
            ConfirmSend::Never,
            confirmed,
        ),
        !(read is Failed) ==> spec_session_send(cmd, actor, joined, read, confirmed)
            != SendModel::Refused(Refusal::SettingUnread),
        spec_send(cmd, actor, joined, ConfirmSend::Never, confirmed) != SendModel::Refused(
            Refusal::SettingUnread,
        ),
        spec_first_refusal(cmd, actor, joined) matches Some(refusal) ==> spec_session_send(
            cmd,
            actor,
            joined,
            read,
            confirmed,
        ) == SendModel::Refused(refusal),
{
}

/// SA-12. The session's confirmation: it is set only by a permit for a
/// command that carried the user's confirmation for its own account, and
/// never taken back. Under `first-in-session` such a permit is the last
/// time the session is asked: no later command needs a confirmation.
pub proof fn lemma_sa12_confirmed_by_a_permitted_confirmation(
    confirmed: bool,
    cmd: SendFacts,
    answer: SendModel,
    later: SendFacts,
    actor: AcctId,
    joined: bool,
)
    ensures
        spec_confirmed_after(confirmed, cmd, answer) <==> confirmed || (answer is Permit
            && cmd.confirmed_for == Some(cmd.account)),
        confirmed ==> spec_confirmed_after(confirmed, cmd, answer),
        !(answer is Permit) ==> spec_confirmed_after(confirmed, cmd, answer) == confirmed,
        cmd.confirmed_for != Some(cmd.account) ==> spec_confirmed_after(confirmed, cmd, answer)
            == confirmed,
        spec_confirmed_after(confirmed, cmd, answer) ==> !(spec_session_send(
            later,
            actor,
            joined,
            ConfirmRead::Value(ConfirmSend::FirstInSession),
            spec_confirmed_after(confirmed, cmd, answer),
        ) is NeedsConfirmation),
{
}

/// SA-13. Read receipts are asked once: a step hands out a read permit
/// exactly when one is issued for the focused panel and its context and
/// newest row are not the ones noted; a second step with the same focus
/// and newest row hands out none; and a step under which none is issued
/// leaves nothing noted, so the next one that issues hands out again.
pub proof fn lemma_sa13_a_read_receipt_is_asked_once(
    watch: WatchModel,
    focus: FocusFacts,
    newest: Option<u64>,
    changed: bool,
    again: bool,
)
    ensures
        spec_watch_step(watch, focus, newest, changed).read <==> (focus.panel matches Some(panel)
            && spec_receipt_allowed(focus, panel, ReceiptKind::Read) && watch.read != Some(
            ReadMark { context: panel, newest },
        )),
        !spec_watch_step(
            spec_watch_step(watch, focus, newest, changed).watch,
            focus,
            newest,
            again,
        ).read,
        spec_read_after(focus, newest) is None ==> spec_watch_step(
            watch,
            focus,
            newest,
            changed,
        ).watch.read is None,
        watch.read is None && spec_read_after(focus, newest) is Some ==> spec_watch_step(
            watch,
            focus,
            newest,
            changed,
        ).read,
{
}

/// SA-14. No typing notice outlives its permit: a typing permit is handed
/// out exactly when one is issued and the focused draft changed; the
/// notice that is on is ended exactly when no typing permit is issued for
/// its account and room; and the notice noted after a step, if any, is the
/// one a typing permit is issued for under that step's focus.
pub proof fn lemma_sa14_no_typing_notice_outlives_its_permit(
    watch: WatchModel,
    focus: FocusFacts,
    newest: Option<u64>,
    changed: bool,
)
    ensures
        spec_watch_step(watch, focus, newest, changed).typing <==> (focus.panel matches Some(panel)
            && spec_receipt_allowed(focus, panel, ReceiptKind::Typing) && changed),
        spec_watch_step(watch, focus, newest, changed).stop_typing is Some <==> watch.typing is Some
            && watch.typing != spec_typing_here(focus),
        spec_watch_step(watch, focus, newest, changed).stop_typing matches Some(stop)
            ==> watch.typing matches Some(on) && on.account == stop.account && on.acct == stop.acct,
        spec_watch_step(watch, focus, newest, changed).watch.typing is Some ==> spec_watch_step(
            watch,
            focus,
            newest,
            changed,
        ).watch.typing == spec_typing_here(focus),
        spec_typing_here(focus) is None ==> spec_watch_step(
            watch,
            focus,
            newest,
            changed,
        ).watch.typing is None,
        spec_typing_here(focus) matches Some(here) ==> focus.panel matches Some(panel)
            && here.account == panel.account && here.acct == panel.acct && here.room == panel.room
            && focus.composer_focused && focus.draft_nonempty,
{
}

/// SA-7. Tokens: what holding a permit says. A receipt permit's context was
/// the focused panel's, under its kind's condition, in the focus state it
/// was issued under; a send permit's account was the actor's own and the
/// command's, joined to the room, under the facts it was issued under.
pub proof fn lemma_sa7_permits_record_their_facts(
    focus: FocusFacts,
    receipt: ReceiptModel,
    issued: SendIssue,
    send: SendContext,
)
    ensures
        spec_receipt_allowed(focus, receipt.context, receipt.kind) ==> focus.panel == Some(
            receipt.context,
        ) && spec_condition(focus, receipt.kind),
        spec_send_permitted(issued, send) ==> send.account == issued.actor && send.account
            == issued.cmd.account && send.room == issued.cmd.room && issued.joined
            && spec_same_context(issued.cmd),
{
}

/// SA-16. A permit is spent by the account it names and by no other, in
/// values. Two accounts have a room 7 of their own, since room keys are an
/// account's. A read receipt or a typing notice for room 7 of the account
/// `own` is sent by the actor of `own`; in the hands of the actor of `other`
/// it sends nothing, also when the layout's name for the account, by which
/// `kyubi-ui` found the actor, is the same. Under the focus state a permit
/// was issued in, the one actor that may spend it is the focused panel's.
pub proof fn lemma_sa16_a_permit_in_the_wrong_hands_sends_nothing(
    account: AcctRef,
    own: AcctId,
    other: AcctId,
    kind: ReceiptKind,
    focus: FocusFacts,
    permit: ReceiptModel,
    actor: AcctId,
)
    requires
        own != other,
    ensures
        ({
            let room_7 = |acct: AcctId|
                ReceiptModel {
                    context: PanelContext { account, acct, room: 7, thread: None },
                    kind,
                };
            &&& spec_own_receipt(room_7(own), own)
            &&& spec_own_receipt(room_7(other), other)
            &&& !spec_own_receipt(room_7(own), other)
            &&& !spec_own_receipt(room_7(other), own)
        }),
        !(spec_own_receipt(permit, own) && spec_own_receipt(permit, other)),
        spec_receipt_allowed(focus, permit.context, permit.kind) ==> (spec_own_receipt(
            permit,
            actor,
        ) <==> (focus.panel matches Some(panel) && panel.acct == actor)),
{
}

/// SA-17. The end of a typing notice, in values: the account `own` types in
/// its room 7, and the actor of `own` ends the notice, once. The actor of
/// `other` ends nothing, whether it has a notice on in its own room 7 or
/// none.
pub proof fn lemma_sa17_an_end_in_the_wrong_hands_ends_nothing(
    account: AcctRef,
    own: AcctId,
    other: AcctId,
    room: u64,
)
    requires
        own != other,
    ensures
        ({
            let stop = StopModel { account, acct: own };
            &&& spec_typing_end(Some(7), stop, own) == TypingEnd::End
            &&& spec_typing_end(Some(room), stop, own) == TypingEnd::End
            &&& spec_typing_end(None, stop, own) == TypingEnd::NoneOn
            &&& spec_typing_end(Some(7), stop, other) == TypingEnd::NotOwnAccount
            &&& spec_typing_end(None, stop, other) == TypingEnd::NotOwnAccount
        }),
{
}

/// SA-14, SA-16, SA-17. The start and the end of a typing notice reach one
/// actor. A step hands out a typing permit for `panel`; a later step, with
/// none in between, hands out an end. The actor that may carry out the end
/// is the one that could spend the permit, and no other, whatever either is
/// asked.
pub proof fn lemma_sa17_who_may_start_a_notice_may_end_it(
    watch: WatchModel,
    focus: FocusFacts,
    panel: PanelContext,
    newest: Option<u64>,
    later: FocusFacts,
    later_newest: Option<u64>,
    changed: bool,
    actor: AcctId,
)
    requires
        spec_receipt_allowed(focus, panel, ReceiptKind::Typing),
    ensures
        ({
            let first = spec_watch_step(watch, focus, newest, true);
            let next = spec_watch_step(first.watch, later, later_newest, changed);
            let permit = ReceiptModel { context: panel, kind: ReceiptKind::Typing };
            &&& first.typing
            &&& next.stop_typing matches Some(stop) ==> {
                &&& spec_typing_end(Some(panel.room), stop, actor) is End <==> spec_own_receipt(
                    permit,
                    actor,
                )
                &&& spec_typing_end(Some(panel.room), stop, actor) is End <==> actor == panel.acct
            }
        }),
{
}

} // verus!
