// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Sending-account checks: which panel's account may send a read receipt or
//! a typing notice, and whether an account's actor may send a message.
//!
//! Component 9 of [verification.md](../../../docs/verification.md),
//! properties SA-1 to SA-12. Two decisions keep an account from acting in
//! another account's name (D11), and both answers are capability tokens
//! (D15):
//!
//! - [`receipt_permit`]: a read receipt or a typing notice goes out only for
//!   the context of the focused panel, its account, its room and its thread
//!   or main timeline (D61), and only under the kind's condition: a read
//!   receipt while the panel's timeline is at its tail and the window is
//!   active, a typing notice while the panel's composer has focus with a
//!   draft that is not empty. `kyubi-ui` builds a [`FocusFacts`] from the
//!   focused panel, asks, and hands the [`ReceiptPermit`] to the account's
//!   actor, which takes it by value.
//! - [`send_check`]: an account's actor sends a message, reply, edit or
//!   reaction only when the command names the actor's own account, that
//!   account has joined the room, a relation's target event is of the same
//!   (account, room), and no confirmation is due under
//!   `composer.confirm_send`. The actor's send path takes the [`SendPermit`]
//!   by value.
//!
//! What surrounds the two checks in an account's actor is decided here
//! too:
//!
//! - [`SendSession`] keeps whether the session has confirmed a send, asks
//!   [`send_check`] with what reading `composer.confirm_send` gave
//!   ([`ConfirmRead`]), and refuses a send whose setting could not be read;
//! - [`receipt_public`] and [`typing_step`] say, from what reading
//!   `privacy.receipts.public` and `privacy.typing.send` gave
//!   ([`PrivacyRead`]), whether a read receipt is public and which typing
//!   notice is ended and turned on. A setting that could not be read gives
//!   the private receipt and no typing notice.
//!
//! A panel's account is the layout's interned account, and an actor's
//! account is its `acct-id`'s number, as the key pool names it. Rooms and
//! threads are the shell's interned keys: nothing here holds a Matrix
//! identifier.
use crate::key_pool::AcctId;
#[cfg(verus_only)]
use crate::key_pool::lemma_acct_id_is_its_number;
use crate::layout::AcctRef;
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

/// SA-2. The condition of each kind over the focus state: a read receipt
/// while the focused panel's timeline is at its tail and the window is
/// active, and a typing notice while the focused panel's composer has focus
/// with a draft that is not empty.
pub closed spec fn spec_condition(focus: FocusFacts, kind: ReceiptKind) -> bool {
    match kind {
        ReceiptKind::Read => focus.at_tail && focus.window_active,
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

/// SA-6. Whether `composer.confirm_send` asks for a confirmation: always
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
/// settings give `false`, the safe end of both settings this reads.
pub closed spec fn spec_privacy_on(read: PrivacyRead) -> bool {
    read == PrivacyRead::Value(true)
}

/// SA-10. What a typing permit does to the account's typing notice, which
/// is on in the room `on` or nowhere. A notice is turned on only under a
/// typing permit while `privacy.typing.send` counts as on (SA-9). The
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

/// SA-11. The `composer.confirm_send` the check goes by, from what reading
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
/// `composer.confirm_send` gave. With a value to go by it is SA-4 to SA-6.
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
    /// The panel's account.
    pub account: AcctRef,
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

    /// The account that sends the receipt or notice.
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
    pub fn room(&self) -> (room: u64)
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
    pub fn thread(&self) -> (thread: Option<u64>)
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
    pub fn kind(&self) -> (kind: ReceiptKind)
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
    /// For a reply, quote, edit or reaction, the context of its target
    /// event; `None` for a command without a relation.
    pub relation: Option<SendContext>,
    /// The account the user's confirmation named, when the command carries
    /// one.
    pub confirmed_for: Option<AcctId>,
}

/// The resolved `composer.confirm_send`.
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
    /// `composer.confirm_send` could not be read for the room, so whether
    /// the send needs a confirmation is not known. Only [`SendSession`]
    /// gives this reason.
    SettingUnread,
}

/// What reading `composer.confirm_send` for a command's room gave.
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
/// `privacy.receipts.public` or `privacy.typing.send`.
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

/// What a typing permit does to the account's typing notice (SA-10).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TypingStep {
    /// End the notice that is on, before anything else.
    pub stop: bool,
    /// Turn the notice on in the permit's room.
    pub start: bool,
}

/// Whether a session has confirmed a send, for `composer.confirm_send =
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
    /// The resolved `composer.confirm_send`.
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
///   timeline is at its tail and the window is active.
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
            && focus.window_active),
        kind is Typing ==> (permit is Some <==> focus.panel == Some(asked) && focus.composer_focused
            && focus.draft_nonempty),
{
    let named = match focus.panel {
        None => false,
        Some(panel) => panel.account.same(asked.account) && panel.room == asked.room && same_thread(
            panel.thread,
            asked.thread,
        ),
    };
    let condition = match kind {
        ReceiptKind::Read => focus.at_tail && focus.window_active,
        ReceiptKind::Typing => focus.composer_focused && focus.draft_nonempty,
    };
    if named && condition {
        Some(ReceiptPermit { context: asked, kind, _issued: Ghost(focus) })
    } else {
        None
    }
}

/// Decides whether an account's actor may send a command: a message, or a
/// reply, quote, edit or reaction with the context of its target event.
/// `actor` is the actor's own account, `joined` whether that account has
/// joined the command's room, `confirm` the resolved `composer.confirm_send`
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
    /// [`send_check`] does, from what reading `composer.confirm_send` for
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

/// Decides whether a read receipt is public, from what reading
/// `privacy.receipts.public` for its room gave.
///
/// SA-9: public exactly when the setting was read and is `true`. A read
/// that failed and an actor without settings give the private receipt, the
/// safe end of the setting. SA-8: no precondition and no panic.
pub fn receipt_public(read: PrivacyRead) -> (public: bool)
    ensures
        public == spec_privacy_on(read),
        public <==> read == PrivacyRead::Value(true),
{
    match read {
        PrivacyRead::Value(value) => value,
        PrivacyRead::Failed | PrivacyRead::Absent => false,
    }
}

/// Decides what a typing permit does to the account's typing notice. `on`
/// is the room the notice is on in, as an interned key, or none; `read` is
/// what reading `privacy.typing.send` for the permit's room gave.
///
/// - SA-10: a notice is turned on exactly when the permit is a typing
///   permit and the setting was read and is `true` (SA-9), and then in the
///   permit's room. The notice that is on is ended first, unless it is in
///   that same room and is turned on again. So an account has at most one
///   typing notice on, none is turned on without a typing permit, and none
///   stays on once typing notices are off or their setting is unread.
/// - SA-8: the function has no precondition and never panics.
pub fn typing_step(on: Option<u64>, permit: &ReceiptPermit, read: PrivacyRead) -> (step: TypingStep)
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
    let start = allowed && matches!(permit.kind, ReceiptKind::Typing);
    let stop = match on {
        None => false,
        Some(room) => !(start && room == permit.context.room),
    };
    TypingStep { stop, start }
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
            && panel.account == asked.account && panel.room == asked.room && panel.thread
            == asked.thread),
        focus.panel is None ==> !spec_receipt_allowed(focus, asked, kind),
{
}

/// SA-2. Conditions: a typing notice exactly while the focused panel's
/// composer has focus with a draft that is not empty, and a read receipt
/// exactly while its timeline is at its tail and the window is active.
/// Neither condition reads the other's facts.
pub proof fn lemma_sa2_conditions(focus: FocusFacts, asked: PanelContext)
    ensures
        spec_condition(focus, ReceiptKind::Typing) <==> focus.composer_focused
            && focus.draft_nonempty,
        spec_condition(focus, ReceiptKind::Read) <==> focus.at_tail && focus.window_active,
        spec_receipt_allowed(focus, asked, ReceiptKind::Typing) <==> focus.panel == Some(asked)
            && focus.composer_focused && focus.draft_nonempty,
        spec_receipt_allowed(focus, asked, ReceiptKind::Read) <==> focus.panel == Some(asked)
            && focus.at_tail && focus.window_active,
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
        ) ==> first == second && first.account == second.account,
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

/// SA-11. An unread `composer.confirm_send`: when the read failed the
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

} // verus!
