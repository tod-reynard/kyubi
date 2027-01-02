// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Two guards against acting as the wrong account: what an account may do
//! where it is read-only, and when a paste asks first.
//!
//! Component 102 of [verification.md](../../../docs/verification.md),
//! properties WA-1 to WA-8 (D350, D351). The shell
//!
//! - asks [`act_check`] before the account's actor carries out a command of the
//!   window, with what reading `writing.composer.read_only` gave, and does what the
//!   answer says;
//! - makes a [`CopyNote`] for each copy, asks [`CopyNote::check`] before a text
//!   is pasted into a composer, and tells it with [`CopyNote::allow`] that the
//!   user said yes.
//!
//! The guards refuse and ask, and never grant: an act that is allowed here
//! still passes the send-as check, and its own setting decides about a receipt
//! or a typing notice (SA-9, SA-10). For a receipt, [`receipt_goes`] takes this
//! guard's answer beside that setting.
//!
//! [`receipt_goes`]: crate::send::receipt_goes
use vstd::prelude::*;

use crate::key_pool::AcctId;
use crate::send::PrivacyRead;
#[cfg(verus_only)]
use crate::send::{
    ReceiptGoes, ReceiptRead, ReceiptSetting, lemma_sa9_receipts_in_values, spec_receipt_goes,
};

verus! {

/// WA-1. Whether other members see the act: it says something in a room or
/// changes one. Joining, leaving and verifying are not counted here, though
/// they show (D350), and a receipt and a typing notice are WA-2's.
pub open(crate) spec fn spec_speaks(act: Act) -> bool {
    match act {
        Act::Message
        | Act::Reaction
        | Act::Poll
        | Act::Pin
        | Act::Invite
        | Act::SpaceEdit
        | Act::NewRoom => true,
        Act::Join
        | Act::Leave
        | Act::Report
        | Act::Verify
        | Act::ReadReceipt
        | Act::Typing => false,
    }
}

/// WA-1, WA-3 and WA-4. Why an act that speaks is refused, by what reading
/// `writing.composer.read_only` gave: the setting is on, or it could not be read. None
/// where it is off, which is also its default and so the answer for an actor
/// without settings.
pub open(crate) spec fn spec_held_for(read: PrivacyRead) -> Option<ActRefusal> {
    match read {
        PrivacyRead::Value(true) => Some(ActRefusal::ReadOnly),
        PrivacyRead::Value(false) => None,
        PrivacyRead::Failed => Some(ActRefusal::Unread),
        PrivacyRead::Absent => None,
    }
}

/// WA-1 to WA-4. The answer for an act: where nothing is held back it is
/// allowed; elsewhere an act that speaks is refused, a read receipt is private
/// if one is sent at all, a typing notice is withheld, and any other act is
/// allowed.
pub open(crate) spec fn spec_act_answer(act: Act, read: PrivacyRead) -> ActAnswer {
    match spec_held_for(read) {
        None => ActAnswer::Allowed,
        Some(why) => if spec_speaks(act) {
            ActAnswer::Refused(why)
        } else if act is ReadReceipt {
            ActAnswer::Private
        } else if act is Typing {
            ActAnswer::Withheld
        } else {
            ActAnswer::Allowed
        },
    }
}

/// WA-6. Whether the setting asks about a paste from one place into another,
/// for two different accounts. A setting that could not be read asks as
/// `other-account` does.
pub closed spec fn spec_setting_asks(from: Place, into: Place, read: PasteRead) -> bool {
    match read {
        PasteRead::Value(PasteCheck::OtherAccount) => true,
        PasteRead::Value(PasteCheck::OtherProfile) => from.profile != into.profile,
        PasteRead::Value(PasteCheck::Never) => false,
        PasteRead::Failed => true,
    }
}

/// WA-5 and WA-6. Whether a paste asks first: the clipboard still holds the
/// copied text, the paste is another account's than the copy, that account has
/// not been allowed this copy, and the setting asks.
pub closed spec fn spec_paste_asks(
    from: Place,
    into: Place,
    allowed: bool,
    holds: bool,
    read: PasteRead,
) -> bool {
    &&& holds
    &&& into.account != from.account
    &&& !allowed
    &&& spec_setting_asks(from, into, read)
}

/// What an account is about to do, in a room or for itself.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// Send a message, a reply, a message in a thread or an attachment, or
    /// change or take back one that was sent.
    Message,
    /// React to a message.
    Reaction,
    /// Start a poll, vote in one or end one.
    Poll,
    /// Pin or unpin a message.
    Pin,
    /// Invite somebody.
    Invite,
    /// Change a space's list of rooms.
    SpaceEdit,
    /// Make a room or a direct chat.
    NewRoom,
    /// Join a room.
    Join,
    /// Leave a room, or decline an invitation.
    Leave,
    /// Report a message, a room or a person to the homeserver.
    Report,
    /// Verify a device or a person, and any step of it.
    Verify,
    /// Send a read receipt.
    ReadReceipt,
    /// Turn a typing notice on. Ending one is no act: it is never held back.
    Typing,
}

/// Why an act is refused.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActRefusal {
    /// `writing.composer.read_only` is on there.
    ReadOnly,
    /// `writing.composer.read_only` could not be read.
    Unread,
}

/// What becomes of an act.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActAnswer {
    /// This guard does not stand in its way. For a read receipt and a typing
    /// notice its own setting then decides (SA-9, SA-10).
    Allowed,
    /// The read receipt is private at most: a private one is sent where
    /// `privacy.activity.read_receipts` is `public` or `private`, and none where it is
    /// `none` or could not be read ([`crate::send::receipt_goes`], D522).
    Private,
    /// No typing notice is turned on, whatever `privacy.activity.typing_notices` says,
    /// and one that is on is ended.
    Withheld,
    /// The act is not done, and the user is told why.
    Refused(ActRefusal),
}

/// Where a composer or a copy stands: an account and the profile it belongs
/// to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// The profile: the shell's interned key of its name. Two profiles have
    /// one key exactly when they are one profile.
    pub profile: u64,
    /// The account.
    pub account: AcctId,
}

/// The values of `writing.composer.paste_check`, from the safest to the least safe.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PasteCheck {
    /// Ask before text copied as one account is pasted as another.
    OtherAccount,
    /// Ask when the two accounts are of different profiles.
    OtherProfile,
    /// Never ask.
    Never,
}

/// What reading `writing.composer.paste_check` for the composer's room gave.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PasteRead {
    /// The setting's resolved value.
    Value(PasteCheck),
    /// Nothing answered, or the value is none of the setting's three.
    Failed,
}

/// What becomes of a paste.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PasteAnswer {
    /// Paste the text.
    Paste,
    /// Ask the user first, naming both accounts.
    Ask,
}

/// What is remembered of one copy: where it was made, and which accounts the
/// user has allowed to paste it. The shell keeps one, for the last copy, and
/// makes a new one for the next.
pub struct CopyNote {
    pub(crate) from: Place,
    pub(crate) allowed: Vec<AcctId>,
}

/// Says what becomes of an act of an account. `read` is what reading
/// `writing.composer.read_only` gave for the act's room, or for the account where the
/// act has no room.
///
/// - WA-1: where the setting is on, messages, reactions, polls, pins,
///   invitations, changes to a space's list of rooms and new rooms are refused.
/// - WA-2: there a read receipt is private if its own setting sends one, which
///   [`crate::send::receipt_goes`] decides from this answer, and a typing
///   notice is withheld.
/// - WA-3: joining, leaving, reporting and verifying are always allowed, and
///   every act is where the setting is off or there are no settings.
/// - WA-4: a setting that cannot be read holds back what it does when it is on,
///   and the refusal says that it was not read.
/// - WA-8: the function has no precondition and never panics.
pub fn act_check(act: Act, read: PrivacyRead) -> (answer: ActAnswer)
    ensures
        answer == spec_act_answer(act, read),
        // WA-1 and WA-4. The acts refused, exactly, and when.
        answer is Refused <==> (act is Message || act is Reaction || act is Poll || act is Pin
            || act is Invite || act is SpaceEdit || act is NewRoom) && (read == PrivacyRead::Value(
            true,
        ) || read is Failed),
        // WA-1 and WA-4. The reason is the read's.
        answer == ActAnswer::Refused(ActRefusal::ReadOnly) ==> read == PrivacyRead::Value(true),
        answer == ActAnswer::Refused(ActRefusal::Unread) ==> read is Failed,
        // WA-2 and WA-4. Private is a receipt's answer and withheld a typing
        // notice's, and of nothing else.
        answer is Private <==> act is ReadReceipt && (read == PrivacyRead::Value(true)
            || read is Failed),
        answer is Withheld <==> act is Typing && (read == PrivacyRead::Value(true)
            || read is Failed),
        // WA-3. What is never held back, and where nothing is.
        act is Join || act is Leave || act is Report || act is Verify ==> answer is Allowed,
        read == PrivacyRead::Value(false) || read is Absent ==> answer is Allowed,
{
    let why = match read {
        PrivacyRead::Value(true) => ActRefusal::ReadOnly,
        PrivacyRead::Failed => ActRefusal::Unread,
        PrivacyRead::Value(false) | PrivacyRead::Absent => return ActAnswer::Allowed,
    };
    match act {
        Act::Message
        | Act::Reaction
        | Act::Poll
        | Act::Pin
        | Act::Invite
        | Act::SpaceEdit
        | Act::NewRoom => ActAnswer::Refused(why),
        Act::ReadReceipt => ActAnswer::Private,
        Act::Typing => ActAnswer::Withheld,
        Act::Join | Act::Leave | Act::Report | Act::Verify => ActAnswer::Allowed,
    }
}

impl CopyNote {
    /// WA-7. Where the copy was made.
    pub closed spec fn spec_source(&self) -> Place {
        self.from
    }

    /// WA-7. Whether the user has allowed this copy to be pasted as `acct`.
    pub closed spec fn spec_allows(&self, acct: AcctId) -> bool {
        self.allowed@.contains(acct)
    }

    /// WA-5 and WA-6. Whether a paste of this copy asks first.
    pub closed spec fn spec_asks(&self, into: Place, holds: bool, read: PasteRead) -> bool {
        spec_paste_asks(self.from, into, self.spec_allows(into.account), holds, read)
    }

    /// Notes a copy made at `from`.
    ///
    /// - WA-7: no account is allowed yet, whatever an earlier note allowed.
    /// - WA-8: the function has no precondition and never panics.
    pub fn new(from: Place) -> (note: CopyNote)
        ensures
            note.spec_source() == from,
            forall|acct: AcctId| !(#[trigger] note.spec_allows(acct)),
            // WA-7. In what it asks: under the safest value, about a paste of
            // the text as any other account.
            forall|into: Place|
                into.account != from.account ==> #[trigger] note.spec_asks(
                    into,
                    true,
                    PasteRead::Value(PasteCheck::OtherAccount),
                ),
    {
        CopyNote { from, allowed: Vec::new() }
    }

    /// Where the copy was made (WA-7), for the question to name.
    pub fn source(&self) -> (from: Place)
        ensures
            from == self.spec_source(),
    {
        self.from
    }

    /// Whether the user has allowed this copy to be pasted as `acct` (WA-7).
    fn allows(&self, acct: AcctId) -> (r: bool)
        ensures
            r == self.spec_allows(acct),
    {
        let mut at: usize = 0;
        while at < self.allowed.len()
            invariant
                at <= self.allowed@.len(),
                forall|i: int| 0 <= i < at ==> self.allowed@[i] != acct,
            decreases self.allowed@.len() - at,
        {
            if self.allowed[at].same(acct) {
                return true;
            }
            at += 1;
        }
        false
    }

    /// Says whether pasting at `into` asks first. `holds` says whether the
    /// clipboard still holds the text this note is of, and `read` what reading
    /// `writing.composer.paste_check` for the composer's room gave.
    ///
    /// - WA-5: it asks only while the clipboard holds the text, about another
    ///   account than the copy's, and one the user has not allowed this copy.
    /// - WA-6: then `other-account` and a setting that cannot be read always
    ///   ask, `other-profile` asks when the profiles differ, and `never` does
    ///   not ask.
    /// - WA-8: the function has no precondition and never panics.
    pub fn check(&self, into: Place, holds: bool, read: PasteRead) -> (answer: PasteAnswer)
        ensures
            answer is Ask <==> self.spec_asks(into, holds, read),
            // WA-5. Where nothing is asked, whatever the setting.
            !holds ==> answer is Paste,
            into.account == self.spec_source().account ==> answer is Paste,
            self.spec_allows(into.account) ==> answer is Paste,
            // WA-6. The setting's values, for the text pasted as another
            // account that is not allowed yet.
            holds && into.account != self.spec_source().account && !self.spec_allows(into.account)
                ==> {
                &&& read == PasteRead::Value(PasteCheck::OtherAccount) ==> answer is Ask
                &&& read is Failed ==> answer is Ask
                &&& read == PasteRead::Value(PasteCheck::OtherProfile) && into.profile
                    != self.spec_source().profile ==> answer is Ask
                &&& read == PasteRead::Value(PasteCheck::OtherProfile) && into.profile
                    == self.spec_source().profile ==> answer is Paste
                &&& read == PasteRead::Value(PasteCheck::Never) ==> answer is Paste
            },
    {
        let setting_asks = match read {
            PasteRead::Value(PasteCheck::OtherAccount) | PasteRead::Failed => true,
            PasteRead::Value(PasteCheck::OtherProfile) => self.from.profile != into.profile,
            PasteRead::Value(PasteCheck::Never) => false,
        };
        if holds && setting_asks && !into.account.same(self.from.account) && !self.allows(
            into.account,
        ) {
            PasteAnswer::Ask
        } else {
            PasteAnswer::Paste
        }
    }

    /// Records that the user said yes to pasting this copy at `into`. Only the
    /// account is kept: the yes holds in all of its rooms.
    ///
    /// - WA-7: that account is allowed from then on; no other account becomes
    ///   allowed or stops being so, and the copy's place stays.
    /// - WA-8: the function has no precondition and never panics.
    pub fn allow(&mut self, into: Place)
        ensures
            final(self).spec_source() == old(self).spec_source(),
            forall|acct: AcctId| #[trigger]
                final(self).spec_allows(acct) <==> acct == into.account || old(self).spec_allows(
                    acct,
                ),
            // WA-7. In what it asks: nothing more about that account, and
            // about any other what it asked before.
            forall|at: Place, holds: bool, read: PasteRead|
                at.account == into.account ==> !(#[trigger] final(self).spec_asks(at, holds, read)),
            forall|at: Place, holds: bool, read: PasteRead|
                at.account != into.account ==> (#[trigger] final(self).spec_asks(at, holds, read))
                    == old(self).spec_asks(at, holds, read),
    {
        broadcast use vstd::seq_lib::lemma_seq_contains_after_push;
        // A second yes for an account keeps the list as short as it was.

        if !self.allows(into.account) {
            self.allowed.push(into.account);
        }
    }
}

/// WA-2, with SA-9: what becomes of a read receipt under each read of
/// `privacy.activity.read_receipts` and of `writing.composer.read_only`. It is public only where
/// the first is `public` and the second is off or has no route to be read. A
/// read-only room makes a public receipt private and changes nothing else: it
/// never makes a receipt where the setting sends none.
pub proof fn lemma_wa2_read_only_makes_no_receipt(setting: ReceiptRead, read: PrivacyRead)
    ensures
        ({
            let goes = spec_receipt_goes(setting, spec_act_answer(Act::ReadReceipt, read));
            &&& goes is Public <==> setting == ReceiptRead::Value(ReceiptSetting::Public) && (read
                == PrivacyRead::Value(false) || read is Absent)
            &&& goes is Private <==> setting == ReceiptRead::Value(ReceiptSetting::Private) || (
            setting == ReceiptRead::Value(ReceiptSetting::Public) && (read == PrivacyRead::Value(
                true,
            ) || read is Failed))
            &&& goes == ReceiptGoes::Nowhere <==> setting == ReceiptRead::Value(
                ReceiptSetting::None,
            ) || setting is Failed || setting is Absent
        }),
{
    lemma_sa9_receipts_in_values();
}

/// WA-4. Failing closed, for each act: a setting that cannot be read refuses
/// what it refuses when it is on, and answers alike where nothing is refused;
/// and what it lets through unread, it lets through however it is read.
pub proof fn lemma_wa4_unread_holds_back_what_on_does(act: Act, read: PrivacyRead)
    ensures
        spec_act_answer(act, PrivacyRead::Failed) is Refused <==> spec_act_answer(
            act,
            PrivacyRead::Value(true),
        ) is Refused,
        !(spec_act_answer(act, PrivacyRead::Failed) is Refused) ==> spec_act_answer(
            act,
            PrivacyRead::Failed,
        ) == spec_act_answer(act, PrivacyRead::Value(true)),
        spec_act_answer(act, PrivacyRead::Failed) is Allowed ==> spec_act_answer(
            act,
            read,
        ) is Allowed,
{
}

/// WA-5 and WA-6, in values: a copy made in profile 1, pasted as the same
/// account, as another of that profile, and as one of profile 2, under each
/// value of the setting and an unread one. Then the paste in profile 2 once the
/// account is allowed, and once the clipboard holds something else.
pub proof fn lemma_wa6_pastes_in_values(copier: AcctId, other: AcctId)
    requires
        copier != other,
    ensures
        ({
            let from = Place { profile: 1, account: copier };
            let beside = Place { profile: 1, account: other };
            let across = Place { profile: 2, account: other };
            let other_account = PasteRead::Value(PasteCheck::OtherAccount);
            let other_profile = PasteRead::Value(PasteCheck::OtherProfile);
            let never = PasteRead::Value(PasteCheck::Never);
            &&& !spec_paste_asks(from, from, false, true, other_account)
            &&& spec_paste_asks(from, beside, false, true, other_account)
            &&& spec_paste_asks(from, across, false, true, other_account)
            &&& !spec_paste_asks(from, from, false, true, other_profile)
            &&& !spec_paste_asks(from, beside, false, true, other_profile)
            &&& spec_paste_asks(from, across, false, true, other_profile)
            &&& !spec_paste_asks(from, from, false, true, never)
            &&& !spec_paste_asks(from, beside, false, true, never)
            &&& !spec_paste_asks(from, across, false, true, never)
            &&& !spec_paste_asks(from, from, false, true, PasteRead::Failed)
            &&& spec_paste_asks(from, beside, false, true, PasteRead::Failed)
            &&& spec_paste_asks(from, across, false, true, PasteRead::Failed)
            &&& !spec_paste_asks(from, across, true, true, other_account)
            &&& !spec_paste_asks(from, across, false, false, other_account)
        }),
{
}

/// WA-6. The order of the setting's values, from the safest to the least safe:
/// each asks wherever the next one does, and a setting that cannot be read asks
/// wherever any value does.
pub proof fn lemma_wa6_a_safer_value_asks_no_less(
    from: Place,
    into: Place,
    allowed: bool,
    holds: bool,
    read: PasteRead,
)
    ensures
        spec_paste_asks(from, into, allowed, holds, PasteRead::Value(PasteCheck::Never))
            ==> spec_paste_asks(
            from,
            into,
            allowed,
            holds,
            PasteRead::Value(PasteCheck::OtherProfile),
        ),
        spec_paste_asks(from, into, allowed, holds, PasteRead::Value(PasteCheck::OtherProfile))
            ==> spec_paste_asks(
            from,
            into,
            allowed,
            holds,
            PasteRead::Value(PasteCheck::OtherAccount),
        ),
        spec_paste_asks(from, into, allowed, holds, read) ==> spec_paste_asks(
            from,
            into,
            allowed,
            holds,
            PasteRead::Failed,
        ),
{
}

} // verus!
