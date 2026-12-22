// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The rename dialog's stage: when the user may submit a name, and when
//! sending it anyway counts as a confirmation.
//!
//! Component 5 of [verification.md](../../../../../docs/verification.md),
//! properties DN-14 to DN-16. "Kyubi sets a name only after the user has
//! seen" the spec's warning that device names are public, and sends "a
//! flagged name only when the user confirmed that very name"
//! ([privacy-and-security.md](../../../../../docs/privacy-and-security.md#user-agent-and-device-display-names)).
//! Both are facts about what the dialog showed before, so the dialog's stage
//! is kept here, where the shell cannot set it.
//!
//! A [`NameDialog`] opens at the warning. [`NameDialog::go_on`] passes it.
//! From then on [`NameDialog::ask`] answers a [`NameAsk`] for the field's
//! text, one at a time: the dialog waits until [`NameDialog::flagged`] takes
//! back the flag [`super::typed_permit`] answered, or [`NameDialog::failed`]
//! says that the rename came to nothing. A rename that was carried out
//! closes the dialog, and the shell drops the value.
//!
//! The shell draws what [`NameDialog::stage`] says: the warning at every
//! stage, the field past it, and the alert that names what the name holds
//! while it is flagged. The core holds no field and draws nothing: that the
//! warning was on the screen when the user went on is the shell's.
#[cfg(verus_only)]
use super::AskModel;
use super::{FlagModel, NameAsk, NameFlag};
use crate::key_pool::AcctId;
use vstd::prelude::*;

verus! {

/// Where a rename dialog is, as the specification reads it.
pub ghost enum StageModel {
    /// The warning, before any name.
    Warning,
    /// The field, ready for a name.
    Naming,
    /// This name was submitted and flagged by this entry of the avoid list,
    /// and the dialog shows so.
    Flagged {
        /// The name that was flagged.
        name: Seq<char>,
        /// The entry that flagged it.
        entry: usize,
    },
    /// This name was submitted, and its answer has not come.
    Sending {
        /// The name that was submitted.
        name: Seq<char>,
    },
}

/// A rename dialog as the specification reads it.
pub ghost struct DialogModel {
    /// The account whose device it renames.
    pub acct: AcctId,
    /// Where it is.
    pub stage: StageModel,
}

/// What can happen to a rename dialog: one for each function that changes
/// it.
pub ghost enum DialogEvent {
    /// The user goes on past the warning ([`NameDialog::go_on`]).
    GoOn,
    /// A generated name is put in the field ([`NameDialog::offer`]).
    Offer,
    /// The user submits the field's text ([`NameDialog::ask`]).
    Ask {
        /// The field's text.
        typed: Seq<char>,
        /// Whether the user chose to send it anyway.
        anyway: bool,
    },
    /// A flag comes back ([`NameDialog::flagged`]).
    Flag(FlagModel),
    /// The rename came to nothing for another reason
    /// ([`NameDialog::failed`]).
    Failed,
}

/// DN-14, DN-15. The ask a submitted text gives: none at the warning and
/// none while an answer is waited for; and otherwise one for the text as
/// typed, confirmed exactly when the user chose to send it anyway and the
/// dialog shows this very text flagged.
pub closed spec fn spec_ask(dialog: DialogModel, typed: Seq<char>, anyway: bool) -> Option<
    AskModel,
> {
    match dialog.stage {
        StageModel::Warning | StageModel::Sending { .. } => None,
        StageModel::Naming => Some(AskModel { acct: dialog.acct, name: typed, confirmed: false }),
        StageModel::Flagged { name, .. } => Some(
            AskModel { acct: dialog.acct, name: typed, confirmed: anyway && name == typed },
        ),
    }
}

/// DN-14 to DN-16. The dialog after an event. An event that does not fit the
/// stage changes nothing.
pub closed spec fn spec_dialog_after(dialog: DialogModel, event: DialogEvent) -> DialogModel {
    let stage = match event {
        DialogEvent::GoOn => match dialog.stage {
            StageModel::Warning => StageModel::Naming,
            _ => dialog.stage,
        },
        DialogEvent::Offer => match dialog.stage {
            StageModel::Naming | StageModel::Flagged { .. } => StageModel::Naming,
            _ => dialog.stage,
        },
        DialogEvent::Ask { typed, anyway } => match spec_ask(dialog, typed, anyway) {
            Some(ask) => StageModel::Sending { name: ask.name },
            None => dialog.stage,
        },
        DialogEvent::Flag(flag) => match dialog.stage {
            StageModel::Sending { name } => if flag.acct == dialog.acct && flag.name == name {
                StageModel::Flagged { name, entry: flag.entry }
            } else {
                dialog.stage
            },
            _ => dialog.stage,
        },
        DialogEvent::Failed => match dialog.stage {
            StageModel::Sending { .. } => StageModel::Naming,
            _ => dialog.stage,
        },
    };
    DialogModel { acct: dialog.acct, stage }
}

/// A dialog opened for `acct` and carried through `events`, in order.
pub closed spec fn spec_dialog_run(acct: AcctId, events: Seq<DialogEvent>) -> DialogModel
    decreases events.len(),
{
    if events.len() == 0 {
        DialogModel { acct, stage: StageModel::Warning }
    } else {
        spec_dialog_after(spec_dialog_run(acct, events.drop_last()), events.last())
    }
}

/// Where a rename dialog is, for the view to draw.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DialogStage {
    /// The warning that device names are public, and no field.
    Warning,
    /// The field, ready for a name.
    Naming,
    /// The submitted name holds the entry at this position of the avoid
    /// list, and the dialog says so.
    Flagged(usize),
    /// A name was submitted, and its answer has not come.
    Sending,
}

/// Where a dialog is, with the names it has to remember.
enum Stage {
    Warning,
    Naming,
    Flagged(NameFlag),
    Sending(String),
}

/// One rename dialog. It cannot be copied, and its stage is private: it
/// changes only by the functions below.
pub struct NameDialog {
    acct: AcctId,
    stage: Stage,
}

impl View for NameDialog {
    type V = DialogModel;

    closed spec fn view(&self) -> DialogModel {
        DialogModel {
            acct: self.acct,
            stage: match self.stage {
                Stage::Warning => StageModel::Warning,
                Stage::Naming => StageModel::Naming,
                Stage::Flagged(flag) => StageModel::Flagged {
                    name: flag@.name,
                    entry: flag@.entry,
                },
                Stage::Sending(name) => StageModel::Sending { name: name@ },
            },
        }
    }
}

impl NameDialog {
    /// DN-14. Opens the dialog that renames the device of `acct`, at its
    /// warning.
    pub fn open(acct: AcctId) -> (dialog: NameDialog)
        ensures
            dialog@.acct == acct,
            dialog@.stage is Warning,
            dialog@ == spec_dialog_run(acct, Seq::empty()),
    {
        NameDialog { acct, stage: Stage::Warning }
    }

    /// Where the dialog is, for the view to draw. The entry of `Flagged` is
    /// that of the flag [`super::typed_permit`] answered.
    pub fn stage(&self) -> (stage: DialogStage)
        ensures
            stage is Warning <==> self@.stage is Warning,
            stage is Naming <==> self@.stage is Naming,
            stage is Sending <==> self@.stage is Sending,
            stage is Flagged <==> self@.stage is Flagged,
            stage matches DialogStage::Flagged(entry) ==> (self@.stage matches StageModel::Flagged {
                entry: shown,
                ..
            } && entry == shown),
    {
        DialogStage::Warning
    }

    /// DN-14. The user goes on past the warning, and the dialog takes names
    /// from now on. Answers whether it stood at the warning; past it nothing
    /// changes.
    pub fn go_on(&mut self) -> (passed: bool)
        ensures
            final(self)@ == spec_dialog_after(old(self)@, DialogEvent::GoOn),
            final(self)@.acct == old(self)@.acct,
            passed <==> old(self)@.stage is Warning,
            passed ==> final(self)@.stage is Naming,
            !passed ==> final(self)@ == old(self)@,
    {
        false
    }

    /// DN-16. A generated name is to be put in the field. Answers whether it
    /// may be: past the warning, and not while an answer is waited for. A
    /// flag the dialog showed is gone, whatever the generated name is.
    pub fn offer(&mut self) -> (taken: bool)
        ensures
            final(self)@ == spec_dialog_after(old(self)@, DialogEvent::Offer),
            final(self)@.acct == old(self)@.acct,
            taken <==> old(self)@.stage is Naming || old(self)@.stage is Flagged,
            taken ==> final(self)@.stage is Naming,
            !taken ==> final(self)@ == old(self)@,
    {
        false
    }

    /// The user submits the field's text, `typed`. `anyway` says that the
    /// user chose to send it although it is flagged.
    ///
    /// - DN-14: at the warning there is no ask.
    /// - DN-15: the ask is for the text as typed, and it is confirmed
    ///   exactly when the user chose to send it anyway and the dialog shows
    ///   this very text flagged. A text changed since is asked about like
    ///   any other.
    /// - DN-16: while an answer is waited for there is no other ask.
    ///   `None` changes nothing.
    pub fn ask(&mut self, typed: String, anyway: bool) -> (ask: Option<NameAsk>)
        ensures
            final(self)@ == spec_dialog_after(
                old(self)@,
                DialogEvent::Ask { typed: typed@, anyway },
            ),
            match ask {
                Some(made) => spec_ask(old(self)@, typed@, anyway) == Some(made@),
                None => spec_ask(old(self)@, typed@, anyway) is None,
            },
            final(self)@.acct == old(self)@.acct,
            ask is None <==> old(self)@.stage is Warning || old(self)@.stage is Sending,
            ask is None ==> final(self)@ == old(self)@,
            ask matches Some(made) ==> {
                &&& made@.acct == old(self)@.acct
                &&& made@.name == typed@
                &&& made@.confirmed <==> anyway && (old(self)@.stage matches StageModel::Flagged {
                    name,
                    ..
                } && name == typed@)
                &&& final(self)@.stage == (StageModel::Sending { name: typed@ })
            },
    {
        let _ = (typed, anyway);
        None
    }

    /// DN-15. Takes back the flag an ask was answered with. Answers whether
    /// it is the one the dialog waits for: a flag for this dialog's account
    /// and the very text it submitted. The dialog then shows it. Any other
    /// flag, one that comes late from another dialog among them, changes
    /// nothing.
    pub fn flagged(&mut self, flag: NameFlag) -> (shown: bool)
        ensures
            final(self)@ == spec_dialog_after(old(self)@, DialogEvent::Flag(flag@)),
            final(self)@.acct == old(self)@.acct,
            shown <==> flag@.acct == old(self)@.acct && old(self)@.stage == (StageModel::Sending {
                name: flag@.name,
            }),
            shown ==> final(self)@.stage == (StageModel::Flagged {
                name: flag@.name,
                entry: flag@.entry,
            }),
            !shown ==> final(self)@ == old(self)@,
    {
        let _ = flag;
        false
    }

    /// DN-16. The rename came to nothing for a reason that is no flag: the
    /// name is empty, blank or too long, or the request failed. Answers
    /// whether the dialog waited for an answer; it then takes names again.
    pub fn failed(&mut self) -> (back: bool)
        ensures
            final(self)@ == spec_dialog_after(old(self)@, DialogEvent::Failed),
            final(self)@.acct == old(self)@.acct,
            back <==> old(self)@.stage is Sending,
            back ==> final(self)@.stage is Naming,
            !back ==> final(self)@ == old(self)@,
    {
        false
    }
}

/// DN-14. No name before the warning is passed. Whatever happens to a dialog,
/// as long as the user has not gone on past the warning it stands at the
/// warning and no text gives an ask. Once the user has, the first text does.
pub proof fn lemma_dn14_no_name_before_the_warning(
    acct: AcctId,
    events: Seq<DialogEvent>,
    typed: Seq<char>,
    anyway: bool,
)
    ensures
        (forall|i: int| 0 <= i < events.len() ==> !(#[trigger] events[i] is GoOn)) ==> {
            &&& spec_dialog_run(acct, events).stage is Warning
            &&& spec_ask(spec_dialog_run(acct, events), typed, anyway) is None
        },
        spec_ask(spec_dialog_run(acct, seq![DialogEvent::GoOn]), typed, anyway) == Some(
            AskModel { acct, name: typed, confirmed: false },
        ),
{
}

/// DN-15. What a confirmed ask says of the dialog's past. The user chose to
/// send the text anyway; this very text had been submitted in this dialog;
/// after that the flag of this very text, for this dialog's account, came
/// back; and since the flag nothing else was submitted and no generated name
/// was put in the field.
pub proof fn lemma_dn15_a_confirmed_name_was_shown_flagged(
    acct: AcctId,
    events: Seq<DialogEvent>,
    typed: Seq<char>,
    anyway: bool,
)
    requires
        spec_ask(spec_dialog_run(acct, events), typed, anyway) matches Some(ask) && ask.confirmed,
    ensures
        anyway,
        exists|submitted: int, shown: int|
            #![trigger events[submitted], events[shown]]
            {
                &&& 0 <= submitted < shown < events.len()
                &&& events[submitted] matches DialogEvent::Ask { typed: text, .. } && text == typed
                &&& events[shown] matches DialogEvent::Flag(flag) && flag.acct == acct && flag.name
                    == typed
                &&& forall|later: int|
                    shown < later < events.len() ==> !(#[trigger] events[later] is Ask) && !(
                    events[later] is Offer)
            },
{
}

/// DN-15, DN-16 in values: which walks through the dialog end in a
/// confirmed name. `one` and `two` are different names, and `flag` flags
/// `one` for the dialog's account.
///
/// - Submitted, flagged, sent anyway: confirmed. Submitted again without
///   "anyway": not.
/// - Flagged, changed to `two`, sent anyway: `two` is asked about, and not
///   confirmed.
/// - Flagged, a generated name put in the field, `one` typed again and sent
///   anyway: not confirmed.
/// - Sent anyway without a flag: not confirmed.
/// - A second submit while the first is waited for: no ask.
/// - A flag of `two`, or one for another account, while `one` is waited
///   for: the dialog still waits.
/// - A failed rename: the next submit is not confirmed.
pub proof fn lemma_dn15_walks_through_the_dialog(
    acct: AcctId,
    other: AcctId,
    one: Seq<char>,
    two: Seq<char>,
    entry: usize,
)
    requires
        one != two,
        acct != other,
    ensures
        ({
            let submit = DialogEvent::Ask { typed: one, anyway: false };
            let flag = DialogEvent::Flag(FlagModel { acct, name: one, entry });
            let waiting = spec_dialog_run(acct, seq![DialogEvent::GoOn, submit]);
            let shown = spec_dialog_after(waiting, flag);
            let offered = spec_dialog_after(shown, DialogEvent::Offer);
            let failed = spec_dialog_after(waiting, DialogEvent::Failed);
            let asked = |name: Seq<char>, confirmed: bool| Some(AskModel { acct, name, confirmed });
            &&& spec_ask(shown, one, true) == asked(one, true)
            &&& spec_ask(shown, one, false) == asked(one, false)
            &&& spec_ask(shown, two, true) == asked(two, false)
            &&& spec_ask(offered, one, true) == asked(one, false)
            &&& spec_ask(spec_dialog_run(acct, seq![DialogEvent::GoOn]), one, true) == asked(
                one,
                false,
            )
            &&& spec_ask(waiting, one, true) is None && spec_ask(waiting, two, false) is None
            &&& spec_dialog_after(waiting, DialogEvent::Flag(FlagModel { acct, name: two, entry }))
                == waiting
            &&& spec_dialog_after(
                waiting,
                DialogEvent::Flag(FlagModel { acct: other, name: one, entry }),
            ) == waiting
            &&& spec_ask(failed, one, true) == asked(one, false)
        }),
{
}

} // verus!
