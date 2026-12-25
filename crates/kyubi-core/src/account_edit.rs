// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Editing an account: whether it may be restarted for another connection or
//! a new Tor circuit, and with which policy it starts again; which of its
//! devices are signed out, and what the question warns of; and the course of a
//! deed on its server, the signing out of devices or the deactivation, from
//! the question to its end (D540 to D544).
//!
//! Component 121 of [verification.md](../../../docs/verification.md),
//! properties AE-1 to AE-13.
//!
//! **A restart.** The shell asks [`may_restart`], stops the account, writes
//! the registry where the answer says so, reads the account's entry back, and
//! asks [`after_stop`] whether the account starts with the policy it read, or
//! stays stopped.
//!
//! **A deed.** The shell asks [`way`] whether kyubi sends the request itself.
//! Only if it does is there a [`Course`]: [`begin`] gives it, with the question
//! open. The account's actor keeps it. It turns each of the user's moves and
//! the end of each request's call into a [`DeedInput`], calls [`step`], keeps
//! the course it gets back and carries out the [`DeedAction`], if there is
//! one, which names the deed. It feeds exactly one answer for each request,
//! also when the request could not be sent. A request leaves once: matrix-sdk's
//! own retries are off for it, since only the last answer would be told of.
//!
//! | Stage | Input | Next stage, action |
//! |---|---|---|
//! | `Asked` | `Confirm`, for a deactivation with the word typed | `Sent`, `Send` |
//! | `Password` | `PasswordGiven` | `SentWithPassword`, `SendWithPassword` |
//! | `Asked`, `Password` | `Cancel` | `Ended`, cancelled |
//! | `Sent`, `SentWithPassword` | `Answer`: the password is wanted | `Password`, after one was sent as wrong |
//! | | `Answer`: anything else | `Ended`, as that |
//!
//! Every other input changes nothing and gets no action. An ended deed stays
//! ended: another try is another deed, with its own question. No deed deletes
//! anything on this machine.
//!
//! The devices are numbers the shell gives them; no device ID, password or
//! user ID passes through here. What was typed for the word does, and is in no
//! `Debug` output.
use crate::egress::NetworkPolicy;
use crate::identity_reset::Authentication;
use crate::network::PolicyAnswer;
use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::utf8::encode_utf8;

verus! {

/// AE-2, AE-3. Whether a policy hides the machine's address from the
/// homeserver: the two Tor policies do. A proxy's is not anonymous.
pub closed spec fn spec_hides(policy: NetworkPolicy) -> bool {
    match policy {
        NetworkPolicy::Tor | NetworkPolicy::TorExternal => true,
        NetworkPolicy::Proxy | NetworkPolicy::Direct => false,
    }
}

/// AE-1. Whether a change asks for what the account has: the same policy, and
/// the same endpoint where the policy has one.
pub closed spec fn spec_unchanged(from: NetworkPolicy, to: NetworkPolicy, same: bool) -> bool {
    from == to && match to {
        NetworkPolicy::Tor | NetworkPolicy::Direct => true,
        NetworkPolicy::TorExternal | NetworkPolicy::Proxy => same,
    }
}

/// AE-1, AE-2. Whether an account may be restarted, and whether the registry
/// is written; otherwise the first reason against it.
pub closed spec fn spec_may_restart(
    from: NetworkPolicy,
    ask: RestartAsk,
    check: PolicyAnswer,
    busy: bool,
) -> RestartAnswer {
    if busy {
        RestartAnswer::Refused(RestartRefusal::Busy)
    } else {
        match ask {
            RestartAsk::NewCircuit => if !spec_hides(from) {
                RestartAnswer::Refused(RestartRefusal::NoTor)
            } else if !check.may_start {
                RestartAnswer::Refused(RestartRefusal::NotAllowed)
            } else {
                RestartAnswer::Restart { write: false }
            },
            RestartAsk::Change { to, same_endpoint } => if spec_unchanged(from, to, same_endpoint) {
                RestartAnswer::Refused(RestartRefusal::Unchanged)
            } else if !check.may_start {
                RestartAnswer::Refused(RestartRefusal::NotAllowed)
            } else {
                RestartAnswer::Restart { write: true }
            },
        }
    }
}

/// AE-3. Whether a restart asked for this policy. New circuits ask for none.
pub closed spec fn spec_asked_for(ask: RestartAsk, policy: NetworkPolicy) -> bool {
    match ask {
        RestartAsk::NewCircuit => false,
        RestartAsk::Change { to, .. } => to == policy,
    }
}

/// AE-3. How a stopped account goes on: with the policy the registry holds, if
/// that hides the address, or if it was asked for and written.
pub closed spec fn spec_after_stop(
    ask: RestartAsk,
    written: bool,
    holds: Option<NetworkPolicy>,
) -> AfterStop {
    match holds {
        Some(policy) => if spec_hides(policy) || (written && spec_asked_for(ask, policy)) {
            AfterStop::Start(policy)
        } else {
            AfterStop::StayStopped
        },
        None => AfterStop::StayStopped,
    }
}

/// AE-4. Whether a number is the own device's: any row that carries it is
/// marked as that, wherever it stands in the list.
pub closed spec fn spec_own(listed: Seq<ListedDevice>, number: u64) -> bool {
    exists|i: int| 0 <= i < listed.len() && (#[trigger] listed[i]).own && listed[i].number == number
}

/// The numbers of the listed rows, in their order.
pub closed spec fn spec_numbers(listed: Seq<ListedDevice>) -> Seq<u64> {
    listed.map_values(|row: ListedDevice| row.number)
}

/// AE-4 to AE-6. The devices to sign out, or the first reason why there are
/// none.
pub closed spec fn spec_devices(listed: Seq<ListedDevice>, which: SignOut) -> Result<
    Seq<u64>,
    NoDevices,
> {
    if !(exists|i: int| 0 <= i < listed.len() && (#[trigger] listed[i]).own) {
        Err(NoDevices::OwnMissing)
    } else {
        match which {
            SignOut::One(device) => if spec_own(listed, device) {
                Err(NoDevices::OwnChosen)
            } else if spec_numbers(listed).contains(device) {
                Ok(seq![device])
            } else {
                Err(NoDevices::NoneListed)
            },
            SignOut::Others => {
                let others = spec_numbers(listed).filter(|device: u64| !spec_own(listed, device));
                if others.len() == 0 {
                    Err(NoDevices::NoneListed)
                } else {
                    Ok(others)
                }
            },
        }
    }
}

/// AE-7. What the question about signing devices out warns of.
pub closed spec fn spec_sign_out_warnings(
    backup_complete: Option<bool>,
    this_verified: Option<bool>,
    recovery_key: Option<bool>,
) -> SignOutWarnings {
    SignOutWarnings {
        keys: backup_complete != Some(true),
        identity: this_verified != Some(true) && recovery_key != Some(true),
    }
}

/// AE-8. The bytes of the word: `deactivate`.
pub closed spec fn spec_word() -> Seq<u8> {
    seq![0x64u8, 0x65u8, 0x61u8, 0x63u8, 0x74u8, 0x69u8, 0x76u8, 0x61u8, 0x74u8, 0x65u8]
}

/// AE-8. A text without the spaces (U+0020) it begins with.
pub closed spec fn spec_trim_start(text: Seq<u8>) -> Seq<u8>
    decreases text.len(),
{
    if text.len() > 0 && text[0] == 0x20 {
        spec_trim_start(text.drop_first())
    } else {
        text
    }
}

/// AE-8. A text without the spaces (U+0020) it ends with.
pub closed spec fn spec_trim_end(text: Seq<u8>) -> Seq<u8>
    decreases text.len(),
{
    if text.len() > 0 && text.last() == 0x20 {
        spec_trim_end(text.drop_last())
    } else {
        text
    }
}

/// AE-8. Whether a typed text, as UTF-8 bytes, is the word once the spaces
/// around it are taken off.
pub closed spec fn spec_typed_word(text: Seq<u8>) -> bool {
    spec_trim_end(spec_trim_start(text)) == spec_word()
}

/// AE-8, by positions: the word begins at byte `at`, and every byte before and
/// behind it is a space.
pub open spec fn spec_word_at(text: Seq<u8>, at: int) -> bool {
    &&& 0 <= at
    &&& at + 10 <= text.len()
    &&& text[at] == 0x64 && text[at + 1] == 0x65 && text[at + 2] == 0x61 && text[at + 3] == 0x63
    &&& text[at + 4] == 0x74 && text[at + 5] == 0x69 && text[at + 6] == 0x76
    &&& text[at + 7] == 0x61 && text[at + 8] == 0x74 && text[at + 9] == 0x65
    &&& forall|i: int| 0 <= i < at || at + 10 <= i < text.len() ==> #[trigger] text[i] == 0x20
}

/// AE-8, by positions: whether a text holds the word and spaces around it, and
/// nothing else.
pub open spec fn spec_word_alone(text: Seq<u8>) -> bool {
    exists|at: int| #[trigger] spec_word_at(text, at)
}

/// AE-8. Whether an input is the user's agreement to a deed: a confirmation,
/// and for a deactivation one with the word typed.
pub closed spec fn spec_confirms(deed: Deed, input: DeedInput<'_>) -> bool {
    match input {
        DeedInput::Confirm { typed } => deed is SignOutDevices || spec_typed_word(
            encode_utf8(typed@),
        ),
        _ => false,
    }
}

/// AE-8, in the terms of the text: the same agreement, the word by positions.
pub open spec fn spec_agrees(deed: Deed, input: DeedInput<'_>) -> bool {
    match input {
        DeedInput::Confirm { typed } => match deed {
            Deed::SignOutDevices => true,
            Deed::Deactivate => spec_word_alone(encode_utf8(typed@)),
        },
        _ => false,
    }
}

/// AE-9 to AE-11. Where the end of a request's call leads: back to the user for
/// a password, wrong exactly if the request carried one, or to the end that it
/// is.
pub closed spec fn spec_answered(end: DeedEnd, with_password: bool) -> DeedStage {
    match end {
        DeedEnd::Done => DeedStage::Ended(DeedOutcome::Done),
        DeedEnd::Wants(Authentication::Password) => DeedStage::Password { wrong: with_password },
        DeedEnd::Wants(_) => DeedStage::Ended(DeedOutcome::NoWay),
        DeedEnd::Error { status, code } => if code is Other && status / 100 == 4 && status != 408 {
            DeedStage::Ended(DeedOutcome::Refused)
        } else {
            DeedStage::Ended(DeedOutcome::Unknown)
        },
        DeedEnd::NoAnswer => DeedStage::Ended(DeedOutcome::Unknown),
    }
}

/// AE-11, in literal terms: whether the end of a call says that the server
/// refused and did nothing.
pub open spec fn spec_refuses(end: DeedEnd) -> bool {
    match end {
        DeedEnd::Error { status, code } => 400 <= status <= 499 && status != 408 && !(
        code is UnknownToken) && !(code is UserDeactivated),
        _ => false,
    }
}

/// AE-11, in literal terms: whether the end of a call leaves open what the
/// server did.
pub open spec fn spec_unclear(end: DeedEnd) -> bool {
    match end {
        DeedEnd::NoAnswer => true,
        DeedEnd::Error { status, code } => status < 400 || status == 408 || status > 499
            || code is UnknownToken || code is UserDeactivated,
        _ => false,
    }
}

/// AE-8, AE-12. The course of a deed, from the open question on, where kyubi
/// sends the request itself, and none where it does not.
pub closed spec fn spec_begin(deed: Deed, way: Way) -> Option<Course> {
    if way is Here {
        Some(Course { deed, stage: DeedStage::Asked })
    } else {
        None
    }
}

/// AE-8 to AE-11. The whole rule: the next stage and the action, if any, of
/// one input to a deed. An input the stage does not wait for changes nothing.
pub closed spec fn spec_step(deed: Deed, stage: DeedStage, input: DeedInput<'_>) -> (
    DeedStage,
    Option<DeedAction>,
) {
    match stage {
        DeedStage::Asked => if spec_confirms(deed, input) {
            (DeedStage::Sent, Some(DeedAction::Send(deed)))
        } else if input is Cancel {
            (DeedStage::Ended(DeedOutcome::Cancelled), None)
        } else {
            (stage, None)
        },
        DeedStage::Password { .. } => match input {
            DeedInput::PasswordGiven => (
                DeedStage::SentWithPassword,
                Some(DeedAction::SendWithPassword(deed)),
            ),
            DeedInput::Cancel => (DeedStage::Ended(DeedOutcome::Cancelled), None),
            _ => (stage, None),
        },
        DeedStage::Sent | DeedStage::SentWithPassword => match input {
            DeedInput::Answer(end) => (spec_answered(end, stage is SentWithPassword), None),
            _ => (stage, None),
        },
        DeedStage::Ended(_) => (stage, None),
    }
}

/// AE-9. Whether a request is out at a stage.
pub open spec fn spec_out(stage: DeedStage) -> bool {
    stage is Sent || stage is SentWithPassword
}

/// AE-12. Where a deed on an account is done.
pub closed spec fn spec_way(oauth_session: bool, page_known: bool) -> Way {
    if !oauth_session {
        Way::Here
    } else if page_known {
        Way::Page
    } else {
        Way::NoPage
    }
}

/// The stage after a run of inputs, each answered by [`spec_step`], from the
/// open question on.
pub closed spec fn spec_run(deed: Deed, inputs: Seq<DeedInput<'_>>) -> DeedStage
    decreases inputs.len(),
{
    if inputs.len() == 0 {
        DeedStage::Asked
    } else {
        spec_step(deed, spec_run(deed, inputs.drop_last()), inputs.last()).0
    }
}

/// The action the `i`-th input of a run gets.
pub closed spec fn spec_action_at(deed: Deed, inputs: Seq<DeedInput<'_>>, i: int) -> Option<
    DeedAction,
> {
    spec_step(deed, spec_run(deed, inputs.take(i)), inputs[i]).1
}

/// AE-8. Whether input `k` of a run is the agreement that got the first
/// request, with none before it.
pub open spec fn spec_begun_at(deed: Deed, inputs: Seq<DeedInput<'_>>, k: int) -> bool {
    &&& 0 <= k < inputs.len()
    &&& spec_agrees(deed, inputs[k])
    &&& spec_action_at(deed, inputs, k) == Some(DeedAction::Send(deed))
    &&& forall|m: int| 0 <= m < k ==> #[trigger] spec_action_at(deed, inputs, m) is None
}

/// AE-9, AE-10. Whether input `m` of a run is the answer to the request that
/// input `i` got: the first answer after it.
pub open spec fn spec_answers(deed: Deed, inputs: Seq<DeedInput<'_>>, i: int, m: int) -> bool {
    &&& 0 <= i < m < inputs.len()
    &&& spec_action_at(deed, inputs, i) is Some
    &&& inputs[m] is Answer
    &&& forall|k: int| i < k < m ==> !(#[trigger] inputs[k] is Answer)
}

/// The word the user types before an account is deactivated, for the question
/// to name.
pub const DEACTIVATE_WORD: &str = "deactivate";

/// What the user asks an account's restart for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RestartAsk {
    /// New circuits, under the policy it has.
    NewCircuit,
    /// Another connection.
    Change {
        /// The policy asked for.
        to: NetworkPolicy,
        /// Whether the endpoint asked for is the one the account has. Read
        /// only of a policy that has one, `tor-external` or `proxy`.
        same_endpoint: bool,
    },
}

/// Why an account is not restarted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RestartRefusal {
    /// It is being restarted, moved, removed or edited already.
    Busy,
    /// A new circuit was asked for, and the account does not use Tor.
    NoTor,
    /// It has the connection asked for.
    Unchanged,
    /// It may not have the policy, or the endpoint, as `policy_check` says.
    NotAllowed,
}

/// Whether an account is restarted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RestartAnswer {
    /// It is stopped, and [`after_stop`] says how it goes on.
    Restart {
        /// Whether the registry is written between the two.
        write: bool,
    },
    /// Nothing happens: it goes on as it was.
    Refused(RestartRefusal),
}

/// How an account goes on that was stopped for a restart.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AfterStop {
    /// It starts from the registry's entry, which was read to hold this policy.
    Start(NetworkPolicy),
    /// It stays stopped, and the user is told why.
    StayStopped,
}

/// One row of the account's list of devices.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ListedDevice {
    /// The number the shell gave the device.
    pub number: u64,
    /// Whether the row names the device the account runs on.
    pub own: bool,
}

/// Which devices the user wants signed out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SignOut {
    /// This one.
    One(u64),
    /// Every listed one but the device the account runs on.
    Others,
}

/// Why no device is signed out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NoDevices {
    /// No row is marked as the device the account runs on, so no other one can
    /// be told from it.
    OwnMissing,
    /// The device chosen is the one the account runs on.
    OwnChosen,
    /// The device chosen is not in the list, or there is no other device.
    NoneListed,
}

/// What the question about signing devices out warns of.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SignOutWarnings {
    /// Messages may be lost whose keys only those devices hold.
    pub keys: bool,
    /// This device may lose the only way to be verified.
    pub identity: bool,
}

/// What is done to an account on its server.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Deed {
    /// Sign out devices of the account.
    SignOutDevices,
    /// Deactivate the account, for good.
    Deactivate,
}

/// One deed on its way, from the question to its end: what it is, and where it
/// stands. Only [`begin`] makes one, and [`step`] takes it and gives the next,
/// so it is no `Clone`: an old stage cannot be used a second time.
pub struct Course {
    /// What is done. It never changes.
    deed: Deed,
    /// Where it stands.
    stage: DeedStage,
}

impl Course {
    /// What is done.
    pub closed spec fn spec_deed(self) -> Deed {
        self.deed
    }

    /// Where it stands.
    pub closed spec fn spec_stage(self) -> DeedStage {
        self.stage
    }

    /// What is done, for the view.
    pub fn deed(&self) -> (r: Deed)
        ensures
            r == self.spec_deed(),
    {
        self.deed
    }

    /// Where it stands, for the view.
    pub fn stage(&self) -> (r: DeedStage)
        ensures
            r == self.spec_stage(),
    {
        self.stage
    }
}

/// Where a deed stands. It begins at `Asked`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeedStage {
    /// The question is open, and nothing is sent.
    Asked,
    /// The request is out, without a password.
    Sent,
    /// The server wants the account's password: the user gives it or cancels.
    Password {
        /// Whether one was sent already, and not taken.
        wrong: bool,
    },
    /// The request is out, with the password.
    SentWithPassword,
    /// It is over.
    Ended(DeedOutcome),
}

/// How a deed ended.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeedOutcome {
    /// The server did it.
    Done,
    /// The server refused it, and did nothing.
    Refused,
    /// The server wants the user to authenticate in a way kyubi does not
    /// offer, and did nothing.
    NoWay,
    /// No clear answer came: the server may have done it.
    Unknown,
    /// The user cancelled, and the server did nothing.
    Cancelled,
}

/// What happened: one of the user's moves, or the answer to a request.
#[derive(Clone, Copy)]
pub enum DeedInput<'a> {
    /// The user confirmed the question.
    Confirm {
        /// What they typed for the word, as they typed it. Read only of a
        /// deactivation.
        typed: &'a str,
    },
    /// The user gave a password. The actor holds it; the core never sees it.
    PasswordGiven,
    /// The user cancels.
    Cancel,
    /// How the call of the request that is out ended.
    Answer(DeedEnd),
}

/// What the actor must do.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeedAction {
    /// Send this deed's request once, without a password, and feed its
    /// [`DeedInput::Answer`].
    Send(Deed),
    /// Send it once with the password just given, and feed its
    /// [`DeedInput::Answer`].
    SendWithPassword(Deed),
}

/// The errcode of a Matrix error.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    /// `M_UNKNOWN_TOKEN`: the session is gone.
    UnknownToken,
    /// `M_USER_DEACTIVATED`: the account is gone.
    UserDeactivated,
    /// Any other.
    Other,
}

/// How the call of one request ended.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeedEnd {
    /// With the server's success.
    Done,
    /// With a challenge (401 with `flows`), and what completes it.
    Wants(Authentication),
    /// With a Matrix error, a body with an `errcode`.
    Error {
        /// Its HTTP status.
        status: u16,
        /// Its errcode.
        code: ErrorCode,
    },
    /// With anything else: the request could not be sent, no answer came, or
    /// one that is neither the endpoint's nor a Matrix error, such as a
    /// gateway's page.
    NoAnswer,
}

/// Where a deed on an account is done.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Here: kyubi asks and sends the request.
    Here,
    /// On the server's account page, whose address `add_account::login_page`
    /// says what to do with.
    Page,
    /// On the server's account page, whose address is not known: kyubi says so
    /// and sends nothing.
    NoPage,
}

/// Decides whether an account is restarted for a new circuit or another
/// connection. `from` is the policy it has, `check` what
/// [`policy_check`](crate::network::policy_check) answered for the policy and
/// the endpoint it would start with, the ones asked for or, for new circuits,
/// those it has, and `busy` whether it is being restarted, moved, removed or
/// edited.
///
/// - AE-1: refused exactly when the account is busy, when nothing would
///   change, or when it may not start so, which is `check.may_start` and no
///   other part of `check`. The registry is written exactly for a change.
/// - AE-2: new circuits only under a Tor policy, and without a write.
/// - AE-13: the function has no precondition and never panics.
pub fn may_restart(from: NetworkPolicy, ask: RestartAsk, check: PolicyAnswer, busy: bool) -> (r:
    RestartAnswer)
    ensures
        r == spec_may_restart(from, ask, check, busy),
        // AE-1, AE-2. It is restarted exactly when nothing speaks against it.
        r is Restart <==> !busy && check.may_start && match ask {
            RestartAsk::NewCircuit => from is Tor || from is TorExternal,
            RestartAsk::Change { to, same_endpoint } => {
                ||| to != from
                ||| (to is TorExternal || to is Proxy) && !same_endpoint
            },
        },
        r is Restart ==> (r == RestartAnswer::Restart { write: true } <==> ask is Change),
        // AE-1, AE-2. Each reason, in the order they are looked for.
        r == RestartAnswer::Refused(RestartRefusal::Busy) <==> busy,
        r == RestartAnswer::Refused(RestartRefusal::NoTor) <==> !busy && ask is NewCircuit && (
        from is Proxy || from is Direct),
        r == RestartAnswer::Refused(RestartRefusal::Unchanged) <==> !busy && match ask {
            RestartAsk::NewCircuit => false,
            RestartAsk::Change { to, same_endpoint } => {
                ||| to is Tor && from is Tor
                ||| to is Direct && from is Direct
                ||| to is TorExternal && from is TorExternal && same_endpoint
                ||| to is Proxy && from is Proxy && same_endpoint
            },
        },
        r == RestartAnswer::Refused(RestartRefusal::NotAllowed) ==> !check.may_start,
{
    if busy {
        return RestartAnswer::Refused(RestartRefusal::Busy);
    }
    let (refusal, write) = match ask {
        RestartAsk::NewCircuit => (
            if hides(from) {
                None
            } else {
                Some(RestartRefusal::NoTor)
            },
            false,
        ),
        RestartAsk::Change { to, same_endpoint } => (
            if unchanged(from, to, same_endpoint) {
                Some(RestartRefusal::Unchanged)
            } else {
                None
            },
            true,
        ),
    };
    match refusal {
        Some(why) => RestartAnswer::Refused(why),
        None if check.may_start => RestartAnswer::Restart { write },
        None => RestartAnswer::Refused(RestartRefusal::NotAllowed),
    }
}

/// Whether a policy hides the machine's address from the homeserver.
fn hides(policy: NetworkPolicy) -> (r: bool)
    ensures
        r == spec_hides(policy),
{
    match policy {
        NetworkPolicy::Tor | NetworkPolicy::TorExternal => true,
        NetworkPolicy::Proxy | NetworkPolicy::Direct => false,
    }
}

/// Whether a change asks for what the account has.
fn unchanged(from: NetworkPolicy, to: NetworkPolicy, same_endpoint: bool) -> (r: bool)
    ensures
        r == spec_unchanged(from, to, same_endpoint),
{
    match to {
        NetworkPolicy::Tor => matches!(from, NetworkPolicy::Tor),
        NetworkPolicy::Direct => matches!(from, NetworkPolicy::Direct),
        NetworkPolicy::TorExternal => same_endpoint && matches!(from, NetworkPolicy::TorExternal),
        NetworkPolicy::Proxy => same_endpoint && matches!(from, NetworkPolicy::Proxy),
    }
}

/// Says how an account goes on that [`may_restart`] let stop. `written` is
/// whether the registry took the change: `false` where the write failed, and
/// where nothing was to be written. `holds` is the policy of the account's
/// entry as it was read back after that, `None` where it could not be read or
/// there is no entry.
///
/// - AE-3: it starts with the policy the registry holds and no other, and only
///   if that hides the address, or if it is the one asked for and was written.
///   Otherwise it stays stopped. So an account that asked for a Tor policy or
///   for new circuits never starts with a policy that shows its address.
/// - AE-13: the function has no precondition and never panics.
pub fn after_stop(ask: RestartAsk, written: bool, holds: Option<NetworkPolicy>) -> (r: AfterStop)
    ensures
        r == spec_after_stop(ask, written, holds),
        r matches AfterStop::Start(policy) ==> holds == Some(policy),
        // AE-3. What shows the address is started only for who asked for it.
        r == AfterStop::Start(NetworkPolicy::Proxy) ==> match ask {
            RestartAsk::NewCircuit => false,
            RestartAsk::Change { to, .. } => written && to is Proxy,
        },
        r == AfterStop::Start(NetworkPolicy::Direct) ==> match ask {
            RestartAsk::NewCircuit => false,
            RestartAsk::Change { to, .. } => written && to is Direct,
        },
        // AE-3. When it stays stopped, for each policy the registry may hold.
        holds is None ==> r is StayStopped,
        holds == Some(NetworkPolicy::Tor) || holds == Some(NetworkPolicy::TorExternal) ==> !(
        r is StayStopped),
        holds == Some(NetworkPolicy::Proxy) ==> (r is StayStopped <==> match ask {
            RestartAsk::NewCircuit => true,
            RestartAsk::Change { to, .. } => !written || !(to is Proxy),
        }),
        holds == Some(NetworkPolicy::Direct) ==> (r is StayStopped <==> match ask {
            RestartAsk::NewCircuit => true,
            RestartAsk::Change { to, .. } => !written || !(to is Direct),
        }),
{
    match holds {
        Some(policy) if hides(policy) || (written && asked_for(ask, policy)) => AfterStop::Start(
            policy,
        ),
        Some(_) | None => AfterStop::StayStopped,
    }
}

/// Whether a restart asked for this policy.
fn asked_for(ask: RestartAsk, policy: NetworkPolicy) -> (r: bool)
    ensures
        r == spec_asked_for(ask, policy),
{
    match ask {
        RestartAsk::NewCircuit => false,
        // The same policy, whatever endpoint either has.
        RestartAsk::Change { to, .. } => unchanged(to, policy, true),
    }
}

/// Says which devices are signed out. `listed` are the rows of the list on
/// screen, each with the number the shell gave its device and whether that is
/// the one the account runs on. A server may name a device twice: a number that
/// any marked row carries is the own device's in every row.
///
/// - AE-4: the device the account runs on is never among them.
/// - AE-5: `One` gives that device alone, if it is listed and another one.
///   `Others` gives the device of every row but the own, in the list's order.
/// - AE-6: nothing is signed out when no row is marked, or when no device is
///   left; the answer is then the reason, never an empty list.
/// - AE-13: the function has no precondition and never panics.
///
/// # Errors
///
/// The first [`NoDevices`] reason that holds, as above.
pub fn devices_to_sign_out(listed: &[ListedDevice], which: SignOut) -> (r: Result<
    Vec<u64>,
    NoDevices,
>)
    ensures
        match r {
            Ok(devices) => spec_devices(listed@, which) == Ok::<Seq<u64>, NoDevices>(devices@),
            Err(why) => spec_devices(listed@, which) == Err::<Seq<u64>, NoDevices>(why),
        },
        // AE-4. Never a number that a marked row carries, and never without
        // such a row.
        r matches Ok(devices) ==> forall|i: int, k: int|
            0 <= i < devices@.len() && 0 <= k < listed@.len() && listed@[k].own
                ==> #[trigger] devices@[i] != (#[trigger] listed@[k]).number,
        r is Ok ==> exists|k: int| 0 <= k < listed@.len() && (#[trigger] listed@[k]).own,
        // AE-5. Only listed devices, at least one, and the ones asked for.
        r matches Ok(devices) ==> devices@.len() > 0 && forall|i: int|
            0 <= i < devices@.len() ==> exists|k: int|
                0 <= k < listed@.len() && (#[trigger] listed@[k]).number == #[trigger] devices@[i],
        r matches Ok(devices) ==> match which {
            SignOut::One(device) => devices@.len() == 1 && devices@[0] == device,
            SignOut::Others => forall|i: int|
                0 <= i < listed@.len() && (forall|k: int|
                    0 <= k < listed@.len() && (#[trigger] listed@[k]).own ==> listed@[k].number
                        != listed@[i].number) ==> devices@.contains((#[trigger] listed@[i]).number),
        },
        r matches Ok(devices) ==> ((forall|a: int, b: int|
            0 <= a < b < listed@.len() ==> (#[trigger] listed@[a]).number != (
            #[trigger] listed@[b]).number) ==> devices@.no_duplicates()),
        // AE-6. Each reason, in the order they are looked for.
        r == Err::<Vec<u64>, NoDevices>(NoDevices::OwnMissing) <==> forall|k: int|
            0 <= k < listed@.len() ==> !(#[trigger] listed@[k]).own,
        r == Err::<Vec<u64>, NoDevices>(NoDevices::OwnChosen) <==> match which {
            SignOut::One(device) => exists|k: int|
                0 <= k < listed@.len() && (#[trigger] listed@[k]).own && listed@[k].number
                    == device,
            SignOut::Others => false,
        },
        r == Err::<Vec<u64>, NoDevices>(NoDevices::NoneListed) <==> (exists|k: int|
            0 <= k < listed@.len() && (#[trigger] listed@[k]).own) && match which {
            SignOut::One(device) => forall|i: int|
                0 <= i < listed@.len() ==> (#[trigger] listed@[i]).number != device,
            SignOut::Others => forall|i: int|
                0 <= i < listed@.len() ==> exists|k: int|
                    0 <= k < listed@.len() && (#[trigger] listed@[k]).own && listed@[k].number == (
                    #[trigger] listed@[i]).number,
        },
{
    if !any_own(listed) {
        return Err(NoDevices::OwnMissing);
    }
    match which {
        SignOut::One(device) => if is_own(listed, device) {
            Err(NoDevices::OwnChosen)
        } else if is_listed(listed, device) {
            let one = vec![device];
            proof {
                assert(one@ =~= seq![device]);
            }
            Ok(one)
        } else {
            Err(NoDevices::NoneListed)
        },
        SignOut::Others => {
            let others = all_others(listed);
            proof {
                lemma_others(listed@);
                lemma_no_others(listed@);
            }
            if others.is_empty() {
                Err(NoDevices::NoneListed)
            } else {
                Ok(others)
            }
        },
    }
}

/// The numbers of the rows that are not the own device's, in the list's order.
spec fn spec_others(listed: Seq<ListedDevice>) -> Seq<u64> {
    spec_numbers(listed).filter(|device: u64| !spec_own(listed, device))
}

/// Whether any row carries a number.
spec fn spec_listed(listed: Seq<ListedDevice>, number: u64) -> bool {
    exists|k: int| 0 <= k < listed.len() && (#[trigger] listed[k]).number == number
}

/// Whether any row is marked as the own device.
fn any_own(listed: &[ListedDevice]) -> (r: bool)
    ensures
        r <==> exists|i: int| 0 <= i < listed@.len() && (#[trigger] listed@[i]).own,
{
    let mut i = 0;
    while i < listed.len()
        invariant
            0 <= i <= listed@.len(),
            forall|k: int| 0 <= k < i ==> !(#[trigger] listed@[k]).own,
        decreases listed@.len() - i,
    {
        if listed[i].own {
            return true;
        }
        i += 1;
    }
    false
}

/// Whether any marked row carries this number.
fn is_own(listed: &[ListedDevice], number: u64) -> (r: bool)
    ensures
        r == spec_own(listed@, number),
{
    let mut i = 0;
    while i < listed.len()
        invariant
            0 <= i <= listed@.len(),
            forall|k: int|
                0 <= k < i ==> !((#[trigger] listed@[k]).own && listed@[k].number == number),
        decreases listed@.len() - i,
    {
        if listed[i].own && listed[i].number == number {
            return true;
        }
        i += 1;
    }
    false
}

/// Whether any row carries this number.
fn is_listed(listed: &[ListedDevice], number: u64) -> (r: bool)
    ensures
        r == spec_numbers(listed@).contains(number),
        r == spec_listed(listed@, number),
{
    let mut i = 0;
    while i < listed.len()
        invariant
            0 <= i <= listed@.len(),
            forall|k: int| 0 <= k < i ==> (#[trigger] listed@[k]).number != number,
        decreases listed@.len() - i,
    {
        if listed[i].number == number {
            assert(spec_numbers(listed@)[i as int] == number);
            return true;
        }
        i += 1;
    }
    false
}

/// The number of every row that is not the own device's.
fn all_others(listed: &[ListedDevice]) -> (r: Vec<u64>)
    ensures
        r@ == spec_others(listed@),
{
    let ghost numbers = spec_numbers(listed@);
    let ghost other = |device: u64| !spec_own(listed@, device);
    let mut others = Vec::new();
    let mut i = 0;
    while i < listed.len()
        invariant
            0 <= i <= listed@.len(),
            numbers == spec_numbers(listed@),
            other == (|device: u64| !spec_own(listed@, device)),
            others@ == numbers.take(i as int).filter(other),
        decreases listed@.len() - i,
    {
        let number = listed[i].number;
        proof {
            reveal(Seq::filter);
            assert(numbers.take(i + 1).drop_last() =~= numbers.take(i as int));
        }
        if !is_own(listed, number) {
            others.push(number);
        }
        i += 1;
    }
    proof {
        assert(numbers.take(i as int) =~= numbers);
    }
    others
}

/// Says what the question about signing devices out warns of.
/// `backup_complete` is whether the account's key backup is on and complete
/// here, `this_verified` whether this device is verified, and `recovery_key`
/// whether the account has a recovery key, each `None` when it is not known.
///
/// AE-7: that messages may be lost unless the backup is known to keep them,
/// and that the way to verify this device may go unless it is known to be
/// verified or a recovery key is known to exist. What is not known counts as
/// the worse. AE-13: the function has no precondition and never panics.
pub fn sign_out_warnings(
    backup_complete: Option<bool>,
    this_verified: Option<bool>,
    recovery_key: Option<bool>,
) -> (r: SignOutWarnings)
    ensures
        r == spec_sign_out_warnings(backup_complete, this_verified, recovery_key),
        backup_complete == Some(true) ==> !r.keys,
        backup_complete == Some(false) ==> r.keys,
        backup_complete is None ==> r.keys,
        this_verified == Some(true) ==> !r.identity,
        recovery_key == Some(true) ==> !r.identity,
        this_verified == Some(false) && recovery_key == Some(false) ==> r.identity,
        this_verified == Some(false) && recovery_key is None ==> r.identity,
        this_verified is None && recovery_key == Some(false) ==> r.identity,
        this_verified is None && recovery_key is None ==> r.identity,
{
    SignOutWarnings {
        keys: !matches!(backup_complete, Some(true)),
        identity: !matches!(this_verified, Some(true)) && !matches!(recovery_key, Some(true)),
    }
}

/// Says whether what was typed is the word [`DEACTIVATE_WORD`], for the button
/// that confirms. [`step`] judges the text again by the same rule.
///
/// AE-8: spaces (U+0020) before and behind it do not count, and everything
/// else does: the letters are lower case, and no other white space is allowed.
/// AE-13: the function has no precondition and never panics.
pub fn typed_word(typed: &str) -> (r: bool)
    ensures
        r == spec_typed_word(encode_utf8(typed@)),
        r <==> spec_word_alone(encode_utf8(typed@)),
{
    let bytes = typed.as_bytes();
    proof {
        lemma_word_two_ways(bytes@);
    }
    let start = spaces_from(bytes, 0);
    if bytes.len() - start < 10 || !word_begins(bytes, start) {
        return false;
    }
    let end = spaces_from(bytes, start + 10);
    proof {
        if end == bytes@.len() {
            assert(spec_word_at(bytes@, start as int));
        }
    }
    end == bytes.len()
}

/// Where the spaces that begin at `from` end.
fn spaces_from(bytes: &[u8], from: usize) -> (end: usize)
    requires
        from <= bytes@.len(),
    ensures
        from <= end <= bytes@.len(),
        forall|i: int| from <= i < end ==> #[trigger] bytes@[i] == 0x20,
        end < bytes@.len() ==> bytes@[end as int] != 0x20,
{
    let mut end = from;
    while end < bytes.len() && bytes[end] == b' '
        invariant
            from <= end <= bytes@.len(),
            forall|i: int| from <= i < end ==> #[trigger] bytes@[i] == 0x20,
        decreases bytes@.len() - end,
    {
        end += 1;
    }
    end
}

/// Whether the word's ten bytes begin at `at`.
fn word_begins(bytes: &[u8], at: usize) -> (r: bool)
    requires
        at + 10 <= bytes@.len(),
    ensures
        r <==> {
            &&& bytes@[at + 0] == 0x64 && bytes@[at + 1] == 0x65 && bytes@[at + 2] == 0x61
            &&& bytes@[at + 3] == 0x63 && bytes@[at + 4] == 0x74 && bytes@[at + 5] == 0x69
            &&& bytes@[at + 6] == 0x76 && bytes@[at + 7] == 0x61 && bytes@[at + 8] == 0x74
            &&& bytes@[at + 9] == 0x65
        },
{
    bytes[at] == b'd' && bytes[at + 1] == b'e' && bytes[at + 2] == b'a' && bytes[at + 3] == b'c'
        && bytes[at + 4] == b't' && bytes[at + 5] == b'i' && bytes[at + 6] == b'v' && bytes[at + 7]
        == b'a' && bytes[at + 8] == b't' && bytes[at + 9] == b'e'
}

/// Begins a deed, with its question open and nothing sent. `way` is what
/// [`way`] said of the account.
///
/// AE-12: there is a course exactly where kyubi sends the request itself. AE-8:
/// it begins at the question. AE-13: the function has no precondition and never
/// panics.
pub fn begin(deed: Deed, way: Way) -> (r: Option<Course>)
    ensures
        r == spec_begin(deed, way),
        r is Some <==> way is Here,
        r matches Some(course) ==> course.spec_deed() == deed && course.spec_stage() is Asked,
{
    match way {
        Way::Here => Some(Course { deed, stage: DeedStage::Asked }),
        Way::Page | Way::NoPage => None,
    }
}

/// Decides what a deed does about one input: the course to keep and the action
/// to carry out, if there is one.
///
/// - AE-8: the first request answers only the user's confirmation of the open
///   question, for a deactivation only one with the word typed.
/// - AE-9: each request answers one move of the user's, and no second one
///   leaves while one is out. A cancel ends the deed at the question and at
///   the password. While a request is out it is ignored, since the server may
///   have acted. The deed never changes, and every action names it.
/// - AE-10: the deed ends as done only on the server's word, and as unknown
///   where none came. No stage turns one end into another.
/// - AE-11: a success is the end as done. A challenge that the password
///   completes wants one, and says that the last was wrong exactly when the
///   request carried one; any other challenge has no way here. A Matrix error
///   of the class 4xx is a refusal, but for 408, and for the two errcodes that
///   say that the session or the account is gone, which may be this request's
///   own doing. Everything else is unknown.
/// - AE-13: the function has no precondition and never panics.
pub fn step(course: Course, input: DeedInput<'_>) -> (r: (Course, Option<DeedAction>))
    ensures
        r.0.spec_deed() == course.spec_deed(),
        (r.0.spec_stage(), r.1) == spec_step(course.spec_deed(), course.spec_stage(), input),
        // AE-8. The two requests, each exactly at its move of the user's.
        r.1 == Some(DeedAction::Send(course.spec_deed())) <==> course.spec_stage() is Asked
            && spec_agrees(course.spec_deed(), input),
        r.1 == Some(DeedAction::SendWithPassword(course.spec_deed()))
            <==> course.spec_stage() is Password && input is PasswordGiven,
        // AE-9. No action is another deed's.
        r.1 is Some ==> r.1 == Some(DeedAction::Send(course.spec_deed())) || r.1 == Some(
            DeedAction::SendWithPassword(course.spec_deed()),
        ),
        // AE-9. A request is out from its action until its answer, whatever
        // else comes in between.
        r.0.spec_stage() is Sent <==> r.1 == Some(DeedAction::Send(course.spec_deed()))
            || course.spec_stage() is Sent && !(input is Answer),
        r.0.spec_stage() is SentWithPassword <==> r.1 == Some(
            DeedAction::SendWithPassword(course.spec_deed()),
        ) || course.spec_stage() is SentWithPassword && !(input is Answer),
        // AE-9. The question stays open until it is confirmed or cancelled.
        r.0.spec_stage() is Asked <==> course.spec_stage() is Asked && !(input is Cancel)
            && !spec_agrees(course.spec_deed(), input),
        // AE-9, AE-11. The user is asked for a password exactly when the server
        // wants one, and is told that the last was wrong exactly when one was
        // sent.
        r.0.spec_stage() == (DeedStage::Password { wrong: false }) <==> {
            ||| course.spec_stage() is Sent && input == DeedInput::Answer(
                DeedEnd::Wants(Authentication::Password),
            )
            ||| course.spec_stage() == (DeedStage::Password { wrong: false }) && !(
            input is PasswordGiven) && !(input is Cancel)
        },
        r.0.spec_stage() == (DeedStage::Password { wrong: true }) <==> {
            ||| course.spec_stage() is SentWithPassword && input == DeedInput::Answer(
                DeedEnd::Wants(Authentication::Password),
            )
            ||| course.spec_stage() == (DeedStage::Password { wrong: true }) && !(
            input is PasswordGiven) && !(input is Cancel)
        },
        // AE-9. It is cancelled exactly where nothing is out.
        r.0.spec_stage() == DeedStage::Ended(DeedOutcome::Cancelled) <==> {
            ||| (course.spec_stage() is Asked || course.spec_stage() is Password) && input is Cancel
            ||| course.spec_stage() == DeedStage::Ended(DeedOutcome::Cancelled)
        },
        // AE-10, AE-11. Every other end is exactly the answer that says it.
        r.0.spec_stage() == DeedStage::Ended(DeedOutcome::Done) <==> {
            ||| spec_out(course.spec_stage()) && input == DeedInput::Answer(DeedEnd::Done)
            ||| course.spec_stage() == DeedStage::Ended(DeedOutcome::Done)
        },
        r.0.spec_stage() == DeedStage::Ended(DeedOutcome::Refused) <==> {
            ||| spec_out(course.spec_stage()) && match input {
                DeedInput::Answer(end) => spec_refuses(end),
                _ => false,
            }
            ||| course.spec_stage() == DeedStage::Ended(DeedOutcome::Refused)
        },
        r.0.spec_stage() == DeedStage::Ended(DeedOutcome::NoWay) <==> {
            ||| spec_out(course.spec_stage()) && input == DeedInput::Answer(
                DeedEnd::Wants(Authentication::Approval),
            )
            ||| spec_out(course.spec_stage()) && input == DeedInput::Answer(
                DeedEnd::Wants(Authentication::Other),
            )
            ||| course.spec_stage() == DeedStage::Ended(DeedOutcome::NoWay)
        },
        r.0.spec_stage() == DeedStage::Ended(DeedOutcome::Unknown) <==> {
            ||| spec_out(course.spec_stage()) && match input {
                DeedInput::Answer(end) => spec_unclear(end),
                _ => false,
            }
            ||| course.spec_stage() == DeedStage::Ended(DeedOutcome::Unknown)
        },
{
    let deed = course.deed;
    let stage = course.stage;
    let (next, action) = match stage {
        DeedStage::Asked => match input {
            DeedInput::Confirm { typed } if agrees(deed, typed) => (
                DeedStage::Sent,
                Some(DeedAction::Send(deed)),
            ),
            DeedInput::Cancel => (DeedStage::Ended(DeedOutcome::Cancelled), None),
            DeedInput::Confirm { .. } | DeedInput::PasswordGiven | DeedInput::Answer(_) => (
                stage,
                None,
            ),
        },
        DeedStage::Password { .. } => match input {
            DeedInput::PasswordGiven => (
                DeedStage::SentWithPassword,
                Some(DeedAction::SendWithPassword(deed)),
            ),
            DeedInput::Cancel => (DeedStage::Ended(DeedOutcome::Cancelled), None),
            DeedInput::Confirm { .. } | DeedInput::Answer(_) => (stage, None),
        },
        DeedStage::Sent | DeedStage::SentWithPassword => match input {
            DeedInput::Answer(end) => (
                after_answer(end, matches!(stage, DeedStage::SentWithPassword)),
                None,
            ),
            // The server may have acted, so a cancel does not count.
            DeedInput::Confirm { .. } | DeedInput::PasswordGiven | DeedInput::Cancel => (
                stage,
                None,
            ),
        },
        DeedStage::Ended(_) => (stage, None),
    };
    let mut course = course;
    course.stage = next;
    (course, action)
}

/// Whether a confirmation with this text agrees to the deed.
fn agrees(deed: Deed, typed: &str) -> (r: bool)
    ensures
        r == spec_confirms(deed, DeedInput::Confirm { typed }),
        r == spec_agrees(deed, DeedInput::Confirm { typed }),
{
    match deed {
        Deed::SignOutDevices => true,
        Deed::Deactivate => typed_word(typed),
    }
}

/// Where the end of a request's call leads. `with_password` is whether the
/// request carried a password.
///
/// AE-11, as [`step`] says it. AE-13: the function has no precondition and never
/// panics.
fn after_answer(end: DeedEnd, with_password: bool) -> (r: DeedStage)
    ensures
        r == spec_answered(end, with_password),
        r == DeedStage::Ended(DeedOutcome::Done) <==> end is Done,
        r == (DeedStage::Password { wrong: false }) <==> end == DeedEnd::Wants(
            Authentication::Password,
        ) && !with_password,
        r == (DeedStage::Password { wrong: true }) <==> end == DeedEnd::Wants(
            Authentication::Password,
        ) && with_password,
        r == DeedStage::Ended(DeedOutcome::NoWay) <==> end == DeedEnd::Wants(
            Authentication::Approval,
        ) || end == DeedEnd::Wants(Authentication::Other),
        r == DeedStage::Ended(DeedOutcome::Refused) <==> spec_refuses(end),
        r == DeedStage::Ended(DeedOutcome::Unknown) <==> spec_unclear(end),
{
    match end {
        DeedEnd::Done => DeedStage::Ended(DeedOutcome::Done),
        DeedEnd::Wants(Authentication::Password) => DeedStage::Password { wrong: with_password },
        DeedEnd::Wants(Authentication::Approval | Authentication::Other) => DeedStage::Ended(
            DeedOutcome::NoWay,
        ),
        DeedEnd::Error { status, code: ErrorCode::Other } if status / 100 == 4 && status != 408 => {
            DeedStage::Ended(DeedOutcome::Refused)
        },
        DeedEnd::Error { .. } | DeedEnd::NoAnswer => DeedStage::Ended(DeedOutcome::Unknown),
    }
}

/// Says where a deed on an account is done. `oauth_session` is whether the
/// account logged in through OAuth, `page_known` whether its server named an
/// account page.
///
/// AE-12: an account with an OAuth session is never edited by a request of
/// kyubi's own, and any other always is. AE-13: the function has no
/// precondition and never panics.
pub fn way(oauth_session: bool, page_known: bool) -> (r: Way)
    ensures
        r == spec_way(oauth_session, page_known),
        r is Here <==> !oauth_session,
        r is Page <==> oauth_session && page_known,
        r is NoPage <==> oauth_session && !page_known,
{
    if !oauth_session {
        Way::Here
    } else if page_known {
        Way::Page
    } else {
        Way::NoPage
    }
}

/// Taking the spaces off the front leaves the text from its first other byte.
proof fn lemma_trim_start(text: Seq<u8>) -> (n: int)
    ensures
        0 <= n <= text.len(),
        spec_trim_start(text) == text.skip(n),
        forall|i: int| 0 <= i < n ==> #[trigger] text[i] == 0x20,
        n < text.len() ==> text[n] != 0x20,
    decreases text.len(),
{
    if text.len() > 0 && text[0] == 0x20 {
        let rest = text.drop_first();
        let n = lemma_trim_start(rest);
        assert forall|i: int| 0 <= i < n + 1 implies #[trigger] text[i] == 0x20 by {
            if i > 0 {
                assert(rest[i - 1] == text[i]);
            }
        }
        n + 1
    } else {
        0
    }
}

/// Taking the spaces off the end leaves the text up to its last other byte.
proof fn lemma_trim_end(text: Seq<u8>) -> (n: int)
    ensures
        0 <= n <= text.len(),
        spec_trim_end(text) == text.take(n),
        forall|i: int| n <= i < text.len() ==> #[trigger] text[i] == 0x20,
        n > 0 ==> text[n - 1] != 0x20,
    decreases text.len(),
{
    if text.len() > 0 && text.last() == 0x20 {
        let rest = text.drop_last();
        let n = lemma_trim_end(rest);
        assert forall|i: int| n <= i < text.len() implies #[trigger] text[i] == 0x20 by {
            if i < rest.len() {
                assert(rest[i] == text[i]);
            }
        }
        n
    } else {
        text.len() as int
    }
}

/// The two statements of AE-8's word are one: a text is the word once the
/// spaces are taken off exactly if it holds the word with spaces around it.
proof fn lemma_word_two_ways(text: Seq<u8>)
    ensures
        spec_typed_word(text) == spec_word_alone(text),
{
    let start = lemma_trim_start(text);
    let rest = text.skip(start);
    let len = lemma_trim_end(rest);
    let word = spec_word();
    if spec_typed_word(text) {
        assert forall|i: int| start + 10 <= i < text.len() implies #[trigger] text[i] == 0x20 by {
            assert(rest[i - start] == text[i]);
        }
        assert(spec_word_at(text, start));
    }
    if spec_word_alone(text) {
        let at = choose|at: int| #[trigger] spec_word_at(text, at);
        assert(rest[9] == text[at + 9]);
        assert(rest.take(len) =~= word);
    }
}

/// The bytes of a text of ASCII characters, and the two statements of the word
/// for it.
proof fn lemma_example(text: Seq<char>)
    requires
        forall|k: int| 0 <= k < text.len() ==> (#[trigger] text[k]) as u32 <= 0x7f,
    ensures
        encode_utf8(text).len() == text.len(),
        forall|k: int| 0 <= k < text.len() ==> #[trigger] encode_utf8(text)[k] == text[k] as u8,
        spec_typed_word(encode_utf8(text)) == spec_word_alone(encode_utf8(text)),
{
    vstd::utf8::is_ascii_chars_encode_utf8(text);
    lemma_word_two_ways(encode_utf8(text));
}

/// Filtering keeps the order: of two elements that stay, the first comes
/// first.
proof fn lemma_filter_order(all: Seq<u64>, stays: spec_fn(u64) -> bool, a: int, b: int) -> (r: (
    int,
    int,
))
    requires
        0 <= a < b < all.len(),
        stays(all[a]),
        stays(all[b]),
    ensures
        0 <= r.0 < r.1 < all.filter(stays).len(),
        all.filter(stays)[r.0] == all[a],
        all.filter(stays)[r.1] == all[b],
    decreases all.len(),
{
    reveal(Seq::filter);
    let front = all.drop_last();
    if b == all.len() - 1 {
        front.lemma_filter_contains(stays, a);
        let i = choose|i: int|
            0 <= i < front.filter(stays).len() && front.filter(stays)[i] == front[a];
        (i, all.filter(stays).len() - 1)
    } else {
        lemma_filter_order(front, stays, a, b)
    }
}

/// Filtering repeats nothing that is there once.
proof fn lemma_filter_no_duplicates(all: Seq<u64>, stays: spec_fn(u64) -> bool)
    requires
        all.no_duplicates(),
    ensures
        all.filter(stays).no_duplicates(),
    decreases all.len(),
{
    reveal(Seq::filter);
    if all.len() > 0 {
        let front = all.drop_last();
        lemma_filter_no_duplicates(front, stays);
        assert forall|i: int| 0 <= i < front.filter(stays).len() implies #[trigger] front.filter(
            stays,
        )[i] != all.last() by {
            front.lemma_filter_contains_rev(stays, front.filter(stays)[i]);
        }
    }
}

/// There is no other device exactly if a marked row carries the number of
/// every row.
proof fn lemma_no_others(listed: Seq<ListedDevice>)
    ensures
        spec_others(listed).len() == 0 <==> forall|i: int|
            0 <= i < listed.len() ==> exists|k: int|
                0 <= k < listed.len() && (#[trigger] listed[k]).own && listed[k].number == (
                #[trigger] listed[i]).number,
{
    lemma_others(listed);
    if spec_others(listed).len() > 0 {
        assert(spec_listed(listed, spec_others(listed)[0]));
    }
}

/// What the numbers of the other devices are, by positions.
proof fn lemma_others(listed: Seq<ListedDevice>)
    ensures
        forall|i: int|
            0 <= i < spec_others(listed).len() ==> !spec_own(
                listed,
                #[trigger] spec_others(listed)[i],
            ),
        forall|i: int|
            0 <= i < spec_others(listed).len() ==> spec_listed(
                listed,
                #[trigger] spec_others(listed)[i],
            ),
        forall|i: int|
            0 <= i < listed.len() && !spec_own(listed, listed[i].number) ==> spec_others(
                listed,
            ).contains((#[trigger] listed[i]).number),
        (forall|a: int, b: int|
            0 <= a < b < listed.len() ==> (#[trigger] listed[a]).number != (
            #[trigger] listed[b]).number) ==> spec_others(listed).no_duplicates(),
{
    let numbers = spec_numbers(listed);
    let other = |device: u64| !spec_own(listed, device);
    assert forall|i: int| 0 <= i < spec_others(listed).len() implies spec_listed(
        listed,
        #[trigger] spec_others(listed)[i],
    ) by {
        numbers.lemma_filter_contains_rev(other, spec_others(listed)[i]);
        let k = choose|k: int| 0 <= k < numbers.len() && numbers[k] == spec_others(listed)[i];
    }
    assert forall|i: int|
        0 <= i < listed.len() && !spec_own(listed, listed[i].number) implies spec_others(
        listed,
    ).contains((#[trigger] listed[i]).number) by {
        numbers.lemma_filter_contains(other, i);
    }
    if forall|a: int, b: int|
        0 <= a < b < listed.len() ==> (#[trigger] listed[a]).number != (
        #[trigger] listed[b]).number {
        lemma_filter_no_duplicates(numbers, other);
    }
}

/// The stage before input `j` of a run, or after the last one.
spec fn spec_before(deed: Deed, inputs: Seq<DeedInput<'_>>, j: int) -> DeedStage {
    spec_run(deed, inputs.take(j))
}

/// The run, one input at a time.
proof fn lemma_one_more(deed: Deed, inputs: Seq<DeedInput<'_>>, j: int)
    ensures
        spec_before(deed, inputs, 0) is Asked,
        spec_before(deed, inputs, inputs.len() as int) == spec_run(deed, inputs),
        0 <= j < inputs.len() ==> spec_before(deed, inputs, j + 1) == spec_step(
            deed,
            spec_before(deed, inputs, j),
            inputs[j],
        ).0,
{
    assert(inputs.take(inputs.len() as int) =~= inputs);
    if 0 <= j < inputs.len() {
        assert(inputs.take(j + 1).drop_last() =~= inputs.take(j));
    }
}

/// While the question is open nothing was sent, and at each stage that comes
/// of it but the end, the agreement was given.
proof fn lemma_begun(deed: Deed, inputs: Seq<DeedInput<'_>>, j: int)
    requires
        0 <= j <= inputs.len(),
    ensures
        spec_before(deed, inputs, j) is Asked ==> forall|m: int|
            0 <= m < j ==> #[trigger] spec_action_at(deed, inputs, m) is None,
        !(spec_before(deed, inputs, j) is Asked) && !(spec_before(deed, inputs, j) is Ended)
            ==> exists|k: int| k < j && #[trigger] spec_begun_at(deed, inputs, k),
    decreases j,
{
    lemma_one_more(deed, inputs, j - 1);
    if j > 0 {
        lemma_begun(deed, inputs, j - 1);
        if let DeedInput::Confirm { typed } = inputs[j - 1] {
            lemma_word_two_ways(encode_utf8(typed@));
        }
        if spec_before(deed, inputs, j - 1) is Asked && spec_before(deed, inputs, j) is Sent {
            assert(spec_begun_at(deed, inputs, j - 1));
        }
    }
}

/// Whether an input is an answer that ends a deed, and at this stage.
spec fn spec_ends_as(input: DeedInput<'_>, stage: DeedStage) -> bool {
    match input {
        DeedInput::Answer(end) => end != DeedEnd::Wants(Authentication::Password) && stage
            == spec_answered(end, false),
        _ => false,
    }
}

/// What became of the request that input `i` got, before input `j`: it is out
/// and unanswered, and `m` is `j`; or its answer is input `m`, which wants a
/// password, or ended the deed.
proof fn lemma_after_a_request(deed: Deed, inputs: Seq<DeedInput<'_>>, i: int, j: int) -> (m: int)
    requires
        0 <= i < j <= inputs.len(),
        spec_action_at(deed, inputs, i) is Some,
    ensures
        i < m <= j,
        forall|k: int| i < k < m ==> !(#[trigger] inputs[k] is Answer),
        m == j ==> spec_out(spec_before(deed, inputs, j)),
        m < j ==> spec_answers(deed, inputs, i, m) && {
            ||| inputs[m] == DeedInput::Answer(DeedEnd::Wants(Authentication::Password)) && !(
            spec_before(deed, inputs, j) is Asked)
            ||| spec_ends_as(inputs[m], spec_before(deed, inputs, j))
        },
    decreases j,
{
    lemma_one_more(deed, inputs, j - 1);
    if j == i + 1 {
        j
    } else {
        let m = lemma_after_a_request(deed, inputs, i, j - 1);
        if m == j - 1 && !(inputs[m] is Answer) {
            j
        } else {
            m
        }
    }
}

/// A request that is out was made by an input, and not answered since.
proof fn lemma_who_sent(deed: Deed, inputs: Seq<DeedInput<'_>>, j: int) -> (i: int)
    requires
        0 <= j <= inputs.len(),
        spec_out(spec_before(deed, inputs, j)),
    ensures
        0 <= i < j,
        spec_action_at(deed, inputs, i) is Some,
        forall|k: int| i < k < j ==> !(#[trigger] inputs[k] is Answer),
    decreases j,
{
    lemma_one_more(deed, inputs, j - 1);
    if spec_out(spec_before(deed, inputs, j - 1)) && j > 0 {
        lemma_who_sent(deed, inputs, j - 1)
    } else {
        j - 1
    }
}

/// A deed that is done was answered so.
proof fn lemma_who_said_done(deed: Deed, inputs: Seq<DeedInput<'_>>, j: int)
    requires
        0 <= j <= inputs.len(),
        spec_before(deed, inputs, j) == DeedStage::Ended(DeedOutcome::Done),
    ensures
        exists|i: int, m: int| #[trigger]
            spec_answers(deed, inputs, i, m) && inputs[m] == DeedInput::Answer(DeedEnd::Done),
    decreases j,
{
    lemma_one_more(deed, inputs, j - 1);
    if j > 0 {
        if spec_before(deed, inputs, j - 1) == DeedStage::Ended(DeedOutcome::Done) {
            lemma_who_said_done(deed, inputs, j - 1);
        } else {
            let i = lemma_who_sent(deed, inputs, j - 1);
            assert(spec_answers(deed, inputs, i, j - 1));
        }
    }
}

/// Whether one of the first `j` inputs of a run sent the password.
spec fn spec_password_sent(deed: Deed, inputs: Seq<DeedInput<'_>>, j: int) -> bool {
    exists|i: int|
        0 <= i < j && #[trigger] spec_action_at(deed, inputs, i) == Some(
            DeedAction::SendWithPassword(deed),
        )
}

/// What each stage but the end says of whether the password was sent.
proof fn lemma_password_sent(deed: Deed, inputs: Seq<DeedInput<'_>>, j: int)
    requires
        0 <= j <= inputs.len(),
    ensures
        match spec_before(deed, inputs, j) {
            DeedStage::Asked | DeedStage::Sent => !spec_password_sent(deed, inputs, j),
            DeedStage::Password { wrong } => wrong == spec_password_sent(deed, inputs, j),
            DeedStage::SentWithPassword => spec_password_sent(deed, inputs, j),
            DeedStage::Ended(_) => true,
        },
    decreases j,
{
    lemma_one_more(deed, inputs, j - 1);
    if j > 0 {
        lemma_password_sent(deed, inputs, j - 1);
        let sent = Some(DeedAction::SendWithPassword(deed));
        assert(spec_password_sent(deed, inputs, j) <==> spec_password_sent(deed, inputs, j - 1)
            || spec_action_at(deed, inputs, j - 1) == sent);
    }
}

/// AE-3, through both functions. A restart that was let begin: new circuits
/// bring the account back with the policy it had, which the registry still
/// holds; a change that was written, and is what the registry holds, starts it
/// with the policy asked for; and an account that asked for a Tor policy or for
/// new circuits never starts with a policy that shows its address, whether the
/// write failed or not and whatever the registry holds.
pub proof fn lemma_ae3_a_restart_never_goes_around_tor(
    from: NetworkPolicy,
    ask: RestartAsk,
    check: PolicyAnswer,
    written: bool,
    holds: Option<NetworkPolicy>,
)
    requires
        spec_may_restart(from, ask, check, false) is Restart,
    ensures
        ask is NewCircuit ==> spec_after_stop(ask, written, Some(from)) == AfterStop::Start(from),
        ask matches RestartAsk::Change { to, .. } ==> spec_after_stop(ask, true, Some(to))
            == AfterStop::Start(to),
        (match ask {
            RestartAsk::NewCircuit => true,
            RestartAsk::Change { to, .. } => to is Tor || to is TorExternal,
        }) ==> {
            ||| spec_after_stop(ask, written, holds) is StayStopped
            ||| spec_after_stop(ask, written, holds) == AfterStop::Start(NetworkPolicy::Tor)
            ||| spec_after_stop(ask, written, holds) == AfterStop::Start(NetworkPolicy::TorExternal)
        },
{
}

/// AE-1 to AE-3 in values, D541's and D542's cases. `yes` and `no` are answers
/// of `policy_check` that let the account start and that do not, whatever else
/// they say.
pub proof fn lemma_ae3_restarts_in_values(yes: PolicyAnswer, no: PolicyAnswer)
    requires
        yes.may_start,
        !no.may_start,
    ensures
        ({
            let tor = NetworkPolicy::Tor;
            let external = NetworkPolicy::TorExternal;
            let proxy = NetworkPolicy::Proxy;
            let direct = NetworkPolicy::Direct;
            let to_tor = RestartAsk::Change { to: tor, same_endpoint: true };
            let to_direct = RestartAsk::Change { to: direct, same_endpoint: true };
            let same_proxy = RestartAsk::Change { to: proxy, same_endpoint: true };
            let other_proxy = RestartAsk::Change { to: proxy, same_endpoint: false };
            let circuit = RestartAsk::NewCircuit;
            // From direct to Tor: written, and with a write that failed.
            &&& spec_may_restart(direct, to_tor, yes, false) == RestartAnswer::Restart {
                write: true,
            }
            &&& spec_may_restart(direct, to_tor, no, false) == RestartAnswer::Refused(
                RestartRefusal::NotAllowed,
            )
            &&& spec_after_stop(to_tor, true, Some(tor)) == AfterStop::Start(tor)
            &&& spec_after_stop(
                to_tor,
                false,
                Some(direct),
            ) is StayStopped
            // It is said to be written, and is not there.
            &&& spec_after_stop(to_tor, true, Some(direct)) is StayStopped
            &&& spec_after_stop(
                to_tor,
                true,
                None,
            ) is StayStopped
            // From Tor to direct: a write that failed leaves it on Tor.
            &&& spec_after_stop(to_direct, true, Some(direct)) == AfterStop::Start(direct)
            &&& spec_after_stop(to_direct, false, Some(tor)) == AfterStop::Start(
                tor,
            )
            // Another proxy is a change, the same one is none.
            &&& spec_may_restart(proxy, other_proxy, yes, false) == RestartAnswer::Restart {
                write: true,
            }
            &&& spec_may_restart(proxy, same_proxy, yes, false) == RestartAnswer::Refused(
                RestartRefusal::Unchanged,
            )
            &&& spec_after_stop(other_proxy, true, Some(proxy)) == AfterStop::Start(proxy)
            &&& spec_after_stop(
                other_proxy,
                false,
                Some(proxy),
            ) is StayStopped
            // New circuits.
            &&& spec_may_restart(external, circuit, yes, false) == RestartAnswer::Restart {
                write: false,
            }
            &&& spec_may_restart(tor, circuit, no, false) == RestartAnswer::Refused(
                RestartRefusal::NotAllowed,
            )
            &&& spec_may_restart(proxy, circuit, yes, false) == RestartAnswer::Refused(
                RestartRefusal::NoTor,
            )
            &&& spec_after_stop(circuit, false, Some(external)) == AfterStop::Start(external)
            &&& spec_after_stop(circuit, true, Some(proxy)) is StayStopped
        }),
{
}

/// AE-5. Signing out all others keeps the list's order: of two rows whose
/// numbers no marked row carries, the device listed first comes first.
pub proof fn lemma_ae5_others_keep_the_order(listed: Seq<ListedDevice>, own: int, a: int, b: int)
    requires
        0 <= own < listed.len(),
        listed[own].own,
        0 <= a < b < listed.len(),
        forall|k: int|
            0 <= k < listed.len() && (#[trigger] listed[k]).own ==> listed[k].number
                != listed[a].number && listed[k].number != listed[b].number,
    ensures
        spec_devices(listed, SignOut::Others) matches Ok(devices) && exists|i: int, j: int|
            0 <= i < j < devices.len() && #[trigger] devices[i] == listed[a].number
                && #[trigger] devices[j] == listed[b].number,
{
    let numbers = spec_numbers(listed);
    let other = |device: u64| !spec_own(listed, device);
    let _ = lemma_filter_order(numbers, other, a, b);
    // Names the answer, so that the lemma's two places are places in it.
    let devices = spec_devices(listed, SignOut::Others)->Ok_0;
}

/// AE-4 to AE-6 in values. `me` is a row marked as the own device, `row` any
/// other.
pub proof fn lemma_ae5_devices_in_values()
    ensures
        ({
            let me = |number: u64| ListedDevice { number, own: true };
            let row = |number: u64| ListedDevice { number, own: false };
            let list = seq![row(7), me(3), row(9), row(1)];
            // The own device twice, marked in its last row alone.
            let twice = seq![row(3), row(7), me(3)];
            &&& spec_devices(list, SignOut::Others) == Ok::<Seq<u64>, NoDevices>(seq![7, 9, 1])
            &&& spec_devices(list, SignOut::One(9)) == Ok::<Seq<u64>, NoDevices>(seq![9])
            &&& spec_devices(list, SignOut::One(3)) == Err::<Seq<u64>, NoDevices>(
                NoDevices::OwnChosen,
            )
            &&& spec_devices(list, SignOut::One(4)) == Err::<Seq<u64>, NoDevices>(
                NoDevices::NoneListed,
            )
            &&& spec_devices(twice, SignOut::Others) == Ok::<Seq<u64>, NoDevices>(seq![7])
            &&& spec_devices(twice, SignOut::One(3)) == Err::<Seq<u64>, NoDevices>(
                NoDevices::OwnChosen,
            )
            &&& spec_devices(seq![row(7), row(9)], SignOut::Others) == Err::<Seq<u64>, NoDevices>(
                NoDevices::OwnMissing,
            )
            &&& spec_devices(seq![row(7), row(9)], SignOut::One(9)) == Err::<Seq<u64>, NoDevices>(
                NoDevices::OwnMissing,
            )
            &&& spec_devices(seq![me(3)], SignOut::Others) == Err::<Seq<u64>, NoDevices>(
                NoDevices::NoneListed,
            )
            &&& spec_devices(seq![row(3), me(3)], SignOut::Others) == Err::<Seq<u64>, NoDevices>(
                NoDevices::NoneListed,
            )
        }),
{
    let me = |number: u64| ListedDevice { number, own: true };
    let row = |number: u64| ListedDevice { number, own: false };
    reveal_with_fuel(Seq::<u64>::filter, 5);
    assert(spec_others(seq![row(7), me(3), row(9), row(1)]) =~= seq![7, 9, 1]);
    assert(spec_others(seq![row(3), row(7), me(3)]) =~= seq![7]);
    assert(spec_others(seq![me(3)]) =~= seq![]);
}

/// AE-8. The word by example: with spaces around it, and nothing else that
/// looks like it.
pub proof fn lemma_ae8_the_word_by_example()
    ensures
        spec_typed_word(encode_utf8(DEACTIVATE_WORD@)),
        spec_typed_word(encode_utf8("deactivate"@)),
        spec_typed_word(encode_utf8("  deactivate "@)),
        !spec_typed_word(encode_utf8(""@)),
        !spec_typed_word(encode_utf8("  "@)),
        !spec_typed_word(encode_utf8("Deactivate"@)),
        !spec_typed_word(encode_utf8("deactivat"@)),
        !spec_typed_word(encode_utf8("deactivated"@)),
        !spec_typed_word(encode_utf8("de activate"@)),
        !spec_typed_word(encode_utf8("deactivate now"@)),
        !spec_typed_word(encode_utf8("deactivate\n"@)),
{
    reveal_strlit("deactivate");
    lemma_example("deactivate"@);
    assert(spec_word_at(encode_utf8("deactivate"@), 0));
    reveal_strlit("  deactivate ");
    lemma_example("  deactivate "@);
    assert(spec_word_at(encode_utf8("  deactivate "@), 2));
    reveal_strlit("");
    reveal_strlit("  ");
    lemma_example("  "@);
    reveal_strlit("Deactivate");
    lemma_example("Deactivate"@);
    reveal_strlit("deactivat");
    lemma_example("deactivat"@);
    reveal_strlit("deactivated");
    lemma_example("deactivated"@);
    reveal_strlit("de activate");
    lemma_example("de activate"@);
    reveal_strlit("deactivate now");
    lemma_example("deactivate now"@);
    reveal_strlit("deactivate\n");
    lemma_example("deactivate\n"@);
}

/// AE-8 to AE-10 in values: a deactivation from the question to its end, with
/// one wrong password, and a sign-out that needed none.
pub proof fn lemma_ae9_the_course_in_values(word: &str, other: &str)
    requires
        spec_word_alone(encode_utf8(word@)),
        !spec_word_alone(encode_utf8(other@)),
    ensures
        ({
            let ends = Deed::Deactivate;
            let asked = DeedStage::Asked;
            let sent = DeedStage::SentWithPassword;
            let first = DeedStage::Password { wrong: false };
            let again = DeedStage::Password { wrong: true };
            let wants = DeedEnd::Wants(Authentication::Password);
            &&& spec_step(ends, asked, DeedInput::Confirm { typed: other }) == (
                asked,
                None::<DeedAction>,
            )
            &&& spec_step(ends, asked, DeedInput::Confirm { typed: word }) == (
                DeedStage::Sent,
                Some(DeedAction::Send(ends)),
            )
            &&& spec_step(ends, DeedStage::Sent, DeedInput::Cancel) == (
                DeedStage::Sent,
                None::<DeedAction>,
            )
            &&& spec_step(ends, DeedStage::Sent, DeedInput::Answer(wants)) == (
                first,
                None::<DeedAction>,
            )
            &&& spec_step(ends, first, DeedInput::PasswordGiven) == (
                sent,
                Some(DeedAction::SendWithPassword(ends)),
            )
            &&& spec_step(ends, sent, DeedInput::PasswordGiven) == (sent, None::<DeedAction>)
            &&& spec_step(ends, sent, DeedInput::Answer(wants)) == (again, None::<DeedAction>)
            &&& spec_step(ends, again, DeedInput::PasswordGiven) == (
                sent,
                Some(DeedAction::SendWithPassword(ends)),
            )
            &&& spec_step(ends, sent, DeedInput::Answer(DeedEnd::Done)) == (
                DeedStage::Ended(DeedOutcome::Done),
                None::<DeedAction>,
            )
            // Devices: no word is asked for, and the first answer can be the
            // last.
            &&& spec_step(Deed::SignOutDevices, asked, DeedInput::Confirm { typed: other }) == (
                DeedStage::Sent,
                Some(DeedAction::Send(Deed::SignOutDevices)),
            )
            &&& spec_step(
                Deed::SignOutDevices,
                DeedStage::Sent,
                DeedInput::Answer(DeedEnd::NoAnswer),
            ) == (DeedStage::Ended(DeedOutcome::Unknown), None::<DeedAction>)
        }),
{
    lemma_word_two_ways(encode_utf8(word@));
    lemma_word_two_ways(encode_utf8(other@));
}

/// AE-8. Nothing is sent before the user agreed: over any run of inputs, when
/// an input gets an action, it or an earlier one is the agreement that got the
/// first request, with the word typed if the deed is a deactivation.
pub proof fn lemma_ae8_nothing_is_sent_before_the_agreement(
    deed: Deed,
    inputs: Seq<DeedInput<'_>>,
    j: int,
)
    requires
        0 <= j < inputs.len(),
        spec_action_at(deed, inputs, j) is Some,
    ensures
        exists|k: int| k <= j && #[trigger] spec_begun_at(deed, inputs, k),
{
    lemma_begun(deed, inputs, j);
    if let DeedInput::Confirm { typed } = inputs[j] {
        lemma_word_two_ways(encode_utf8(typed@));
    }
    if spec_before(deed, inputs, j) is Asked {
        assert(spec_begun_at(deed, inputs, j));
    }
}

/// AE-9. One request at a time: over any run, between two requests stands the
/// first one's answer, which wants a password, and the later one carries it.
pub proof fn lemma_ae9_one_request_at_a_time(deed: Deed, inputs: Seq<DeedInput<'_>>, i: int, j: int)
    requires
        0 <= i < j < inputs.len(),
        spec_action_at(deed, inputs, i) is Some,
        spec_action_at(deed, inputs, j) is Some,
    ensures
        spec_action_at(deed, inputs, j) == Some(DeedAction::SendWithPassword(deed)),
        exists|m: int|
            m < j && #[trigger] spec_answers(deed, inputs, i, m) && inputs[m] == DeedInput::Answer(
                DeedEnd::Wants(Authentication::Password),
            ),
{
    let _ = lemma_after_a_request(deed, inputs, i, j);
}

/// AE-9. A cancelled deed has done nothing: over any run that ends as
/// cancelled, every request that was made was answered, and the answer was
/// that a password is wanted.
pub proof fn lemma_ae9_a_cancelled_deed_did_nothing(deed: Deed, inputs: Seq<DeedInput<'_>>, i: int)
    requires
        spec_run(deed, inputs) == DeedStage::Ended(DeedOutcome::Cancelled),
        0 <= i < inputs.len(),
        spec_action_at(deed, inputs, i) is Some,
    ensures
        exists|m: int| #[trigger]
            spec_answers(deed, inputs, i, m) && inputs[m] == DeedInput::Answer(
                DeedEnd::Wants(Authentication::Password),
            ),
{
    lemma_one_more(deed, inputs, 0);
    let _ = lemma_after_a_request(deed, inputs, i, inputs.len() as int);
}

/// AE-10. A deed is done only on the server's word: over any run that ends as
/// done, the answer to one of its requests said so.
pub proof fn lemma_ae10_done_only_on_the_servers_word(deed: Deed, inputs: Seq<DeedInput<'_>>)
    requires
        spec_run(deed, inputs) == DeedStage::Ended(DeedOutcome::Done),
    ensures
        exists|i: int, m: int| #[trigger]
            spec_answers(deed, inputs, i, m) && inputs[m] == DeedInput::Answer(DeedEnd::Done),
{
    lemma_one_more(deed, inputs, 0);
    lemma_who_said_done(deed, inputs, inputs.len() as int);
}

/// AE-10. The answer decides, and nothing after it changes that: whatever
/// comes between a request and its answer, and after it, a deed ends as the
/// answer says, unless that wants a password. An unknown end stays unknown.
pub proof fn lemma_ae10_the_answer_decides(deed: Deed, inputs: Seq<DeedInput<'_>>, i: int, m: int)
    requires
        spec_answers(deed, inputs, i, m),
    ensures
        inputs[m] == DeedInput::Answer(DeedEnd::Done) ==> spec_run(deed, inputs)
            == DeedStage::Ended(DeedOutcome::Done),
        inputs[m] matches DeedInput::Answer(end) ==> (spec_refuses(end) ==> spec_run(deed, inputs)
            == DeedStage::Ended(DeedOutcome::Refused)),
        inputs[m] == DeedInput::Answer(DeedEnd::Wants(Authentication::Approval)) || inputs[m]
            == DeedInput::Answer(DeedEnd::Wants(Authentication::Other)) ==> spec_run(deed, inputs)
            == DeedStage::Ended(DeedOutcome::NoWay),
        inputs[m] matches DeedInput::Answer(end) ==> (spec_unclear(end) ==> spec_run(deed, inputs)
            == DeedStage::Ended(DeedOutcome::Unknown)),
{
    lemma_one_more(deed, inputs, 0);
    let _ = lemma_after_a_request(deed, inputs, i, inputs.len() as int);
}

/// AE-11. A password is called wrong only when one was sent, and always then:
/// over any run that waits for the user's password, the last one is said not to
/// have been taken exactly when a request of the run carried one.
pub proof fn lemma_ae11_wrong_exactly_when_one_was_sent(
    deed: Deed,
    inputs: Seq<DeedInput<'_>>,
    wrong: bool,
)
    requires
        spec_run(deed, inputs) == (DeedStage::Password { wrong }),
    ensures
        wrong <==> exists|i: int|
            0 <= i < inputs.len() && #[trigger] spec_action_at(deed, inputs, i) == Some(
                DeedAction::SendWithPassword(deed),
            ),
{
    lemma_one_more(deed, inputs, 0);
    lemma_password_sent(deed, inputs, inputs.len() as int);
}

/// AE-11 in values: the statuses at the edges, those that say nothing, the two
/// errcodes that are no refusal, and the challenges.
pub proof fn lemma_ae11_ends_in_values(with_password: bool)
    ensures
        ({
            let refused = DeedStage::Ended(DeedOutcome::Refused);
            let unknown = DeedStage::Ended(DeedOutcome::Unknown);
            let plain = |status: u16|
                spec_answered(DeedEnd::Error { status, code: ErrorCode::Other }, with_password);
            // 429: too many requests, so this one was not taken up.
            &&& plain(400) == refused && plain(401) == refused && plain(403) == refused
            &&& plain(404) == refused && plain(429) == refused && plain(499) == refused
            &&& plain(399) == unknown && plain(408) == unknown && plain(500) == unknown
            &&& plain(502) == unknown && plain(504) == unknown && plain(200) == unknown
            &&& spec_answered(
                DeedEnd::Error { status: 401, code: ErrorCode::UnknownToken },
                with_password,
            ) == unknown
            &&& spec_answered(
                DeedEnd::Error { status: 403, code: ErrorCode::UserDeactivated },
                with_password,
            ) == unknown
            &&& spec_answered(DeedEnd::NoAnswer, with_password) == unknown
            &&& spec_answered(DeedEnd::Wants(Authentication::Approval), with_password)
                == DeedStage::Ended(DeedOutcome::NoWay)
        }),
        spec_answered(DeedEnd::Wants(Authentication::Password), false) == (DeedStage::Password {
            wrong: false,
        }),
        spec_answered(DeedEnd::Wants(Authentication::Password), true) == (DeedStage::Password {
            wrong: true,
        }),
{
}

/// AE-12, through both functions: an account with an OAuth session gets no
/// course, whether its server's account page is known or not, and any other
/// does.
pub proof fn lemma_ae12_no_course_for_an_oauth_session(
    deed: Deed,
    oauth_session: bool,
    page_known: bool,
)
    ensures
        spec_begin(deed, spec_way(oauth_session, page_known)) is None <==> oauth_session,
{
}

} // verus!
