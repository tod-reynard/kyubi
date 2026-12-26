// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The rename dialog's stage: when the user may submit a name, when sending
//! it anyway counts as a confirmation, and when the user has asked to take
//! the name away.
//!
//! Component 5 of [verification.md](../../../../../docs/verification.md),
//! properties DN-14 to DN-16, DN-18 and the dialog's part of DN-19. "Kyubi
//! sets a name only after the user has seen" the spec's warning that device
//! names are public, and sends "a flagged name only when the user confirmed
//! that very name"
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
//! Taking the name away is another act (D545). [`NameDialog::propose_removal`]
//! and an `ask` with nothing in the field both lead to a question, and
//! only its answer, [`NameDialog::confirm_removal`], gives a [`RemovalAsk`].
//! [`NameDialog::keep_name`] goes back to the field. The dialog waits for the
//! removal at a stage of its own, which a rename's answers do not leave;
//! [`NameDialog::removal_failed`] says that it came to nothing.
//!
//! The shell draws what [`NameDialog::stage`] says: the warning at every
//! stage, the field past it, and the alert that names what the name holds
//! while it is flagged. The core holds no field and draws nothing: that the
//! warning was on the screen when the user went on is the shell's.
#[cfg(verus_only)]
use super::AskModel;
use super::{FlagModel, NameAsk, NameFlag, RemovalAsk};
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
    /// The question whether to take the name away, not answered yet.
    Question,
    /// The user confirmed that the name is taken away, and the end of it has
    /// not come.
    Removing,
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
    /// The user wants the name taken away ([`NameDialog::propose_removal`]).
    ProposeRemoval,
    /// The user answers the question by keeping the name
    /// ([`NameDialog::keep_name`]).
    KeepName,
    /// The user answers the question by confirming the removal
    /// ([`NameDialog::confirm_removal`]).
    ConfirmRemoval,
    /// The removal came to nothing ([`NameDialog::removal_failed`]).
    RemovalFailed,
}

/// DN-14, DN-18. Whether the dialog stands at the field: past the warning,
/// with nothing waited for and no question open. A flagged name is shown at
/// the field.
pub closed spec fn spec_at_the_field(dialog: DialogModel) -> bool {
    dialog.stage is Naming || dialog.stage is Flagged
}

/// DN-14, DN-15, DN-18. The ask a submitted text gives: none at the warning,
/// none while an answer is waited for, none at the question about a removal
/// and none for the empty text; and otherwise one for the text as typed,
/// confirmed exactly when the user chose to send it anyway and the dialog
/// shows this very text flagged.
pub closed spec fn spec_ask(dialog: DialogModel, typed: Seq<char>, anyway: bool) -> Option<
    AskModel,
> {
    if typed.len() == 0 {
        None
    } else {
        match dialog.stage {
            StageModel::Warning | StageModel::Sending { .. } => None,
            StageModel::Question | StageModel::Removing => None,
            StageModel::Naming => Some(
                AskModel { acct: dialog.acct, name: typed, confirmed: false },
            ),
            StageModel::Flagged { name, .. } => Some(
                AskModel { acct: dialog.acct, name: typed, confirmed: anyway && name == typed },
            ),
        }
    }
}

/// DN-14 to DN-16, DN-18, DN-19. The dialog after an event. An event that does not fit the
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
            None => if typed.len() == 0 && spec_at_the_field(dialog) {
                StageModel::Question
            } else {
                dialog.stage
            },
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
        DialogEvent::ProposeRemoval => if spec_at_the_field(dialog) {
            StageModel::Question
        } else {
            dialog.stage
        },
        DialogEvent::KeepName => match dialog.stage {
            StageModel::Question => StageModel::Naming,
            _ => dialog.stage,
        },
        DialogEvent::ConfirmRemoval => match dialog.stage {
            StageModel::Question => StageModel::Removing,
            _ => dialog.stage,
        },
        DialogEvent::RemovalFailed => match dialog.stage {
            StageModel::Removing => StageModel::Naming,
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
    /// The question whether to take the name away.
    Question,
    /// The name is being taken away, and the end of it has not come.
    Removing,
}

/// Where a dialog is, with the names it has to remember.
enum Stage {
    Warning,
    Naming,
    Flagged(NameFlag),
    Sending(String),
    Question,
    Removing,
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
                Stage::Question => StageModel::Question,
                Stage::Removing => StageModel::Removing,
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
            stage is Question <==> self@.stage is Question,
            stage is Removing <==> self@.stage is Removing,
            stage matches DialogStage::Flagged(entry) ==> (self@.stage matches StageModel::Flagged {
                entry: shown,
                ..
            } && entry == shown),
    {
        match &self.stage {
            Stage::Warning => DialogStage::Warning,
            Stage::Naming => DialogStage::Naming,
            Stage::Flagged(flag) => DialogStage::Flagged(flag.entry),
            Stage::Sending(_) => DialogStage::Sending,
            Stage::Question => DialogStage::Question,
            Stage::Removing => DialogStage::Removing,
        }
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
        let passed = matches!(self.stage, Stage::Warning);
        if passed {
            self.stage = Stage::Naming;
        }
        passed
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
        let taken = matches!(self.stage, Stage::Naming | Stage::Flagged(_));
        if taken {
            self.stage = Stage::Naming;
        }
        taken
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
    /// - DN-18: the empty text gives no ask. At the field, a flagged name
    ///   shown or not, it leads to the question about a removal. At that
    ///   question no text gives an ask, the empty one least of all, and the
    ///   question stays open.
    ///
    /// `None` changes nothing else.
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
            ask is None <==> old(self)@.stage is Warning || old(self)@.stage is Sending || old(
                self,
            )@.stage is Question || old(self)@.stage is Removing || typed@.len() == 0,
            // DN-18. Nothing in the field leads to the question, and only from
            // the field.
            typed@.len() == 0 && (old(self)@.stage is Naming || old(self)@.stage is Flagged)
                ==> final(self)@.stage is Question,
            ask is None && !(typed@.len() == 0 && (old(self)@.stage is Naming || old(
                self,
            )@.stage is Flagged)) ==> final(self)@ == old(self)@,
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
        let confirmed = match &self.stage {
            Stage::Warning | Stage::Sending(_) | Stage::Question | Stage::Removing => return None,
            Stage::Naming => false,
            Stage::Flagged(flag) => anyway && flag.name == typed,
        };
        if typed.is_empty() {
            self.stage = Stage::Question;
            return None;
        }
        self.stage = Stage::Sending(typed.clone());
        Some(NameAsk { acct: self.acct, name: typed, confirmed })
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
        let shown = match &self.stage {
            Stage::Sending(name) => flag.acct.same(self.acct) && flag.name == *name,
            Stage::Warning
            | Stage::Naming
            | Stage::Flagged(_)
            | Stage::Question
            | Stage::Removing => false,
        };
        if shown {
            self.stage = Stage::Flagged(flag);
        }
        shown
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
        let back = matches!(self.stage, Stage::Sending(_));
        if back {
            self.stage = Stage::Naming;
        }
        back
    }

    /// DN-18. The user wants the name taken away. Answers whether the
    /// question about it was opened: at the field alone, a flagged name shown
    /// or not. That flag is then gone. Nothing is asked of the account.
    pub fn propose_removal(&mut self) -> (opened: bool)
        ensures
            final(self)@ == spec_dialog_after(old(self)@, DialogEvent::ProposeRemoval),
            final(self)@.acct == old(self)@.acct,
            opened <==> old(self)@.stage is Naming || old(self)@.stage is Flagged,
            opened ==> final(self)@.stage is Question,
            !opened ==> final(self)@ == old(self)@,
    {
        let opened = matches!(self.stage, Stage::Naming | Stage::Flagged(_));
        if opened {
            self.stage = Stage::Question;
        }
        opened
    }

    /// DN-18. The user answers the question by keeping the name. Answers
    /// whether the question was open; the dialog then takes names again.
    pub fn keep_name(&mut self) -> (back: bool)
        ensures
            final(self)@ == spec_dialog_after(old(self)@, DialogEvent::KeepName),
            final(self)@.acct == old(self)@.acct,
            back <==> old(self)@.stage is Question,
            back ==> final(self)@.stage is Naming,
            !back ==> final(self)@ == old(self)@,
    {
        let back = matches!(self.stage, Stage::Question);
        if back {
            self.stage = Stage::Naming;
        }
        back
    }

    /// DN-19. The user answers the question by confirming that the name is
    /// taken away. This is the only way to a [`RemovalAsk`]: one, for the
    /// dialog's account, exactly when the question is open. The dialog then
    /// waits for the end of the removal. `None` changes nothing.
    pub fn confirm_removal(&mut self) -> (ask: Option<RemovalAsk>)
        ensures
            final(self)@ == spec_dialog_after(old(self)@, DialogEvent::ConfirmRemoval),
            final(self)@.acct == old(self)@.acct,
            ask is Some <==> old(self)@.stage is Question,
            ask matches Some(made) ==> made.spec_acct() == old(self)@.acct
                && final(self)@.stage is Removing,
            ask is None ==> final(self)@ == old(self)@,
    {
        if matches!(self.stage, Stage::Question) {
            self.stage = Stage::Removing;
            Some(RemovalAsk { acct: self.acct })
        } else {
            None
        }
    }

    /// DN-19. The removal came to nothing: the name still stands, nothing was
    /// sent, or it is not known. Answers whether the dialog waited for a
    /// removal's end; it then takes names again. While it waits for a
    /// rename's answer this changes nothing, as [`NameDialog::failed`] and
    /// [`NameDialog::flagged`] change nothing while it waits for a removal's.
    pub fn removal_failed(&mut self) -> (back: bool)
        ensures
            final(self)@ == spec_dialog_after(old(self)@, DialogEvent::RemovalFailed),
            final(self)@.acct == old(self)@.acct,
            back <==> old(self)@.stage is Removing,
            back ==> final(self)@.stage is Naming,
            !back ==> final(self)@ == old(self)@,
    {
        let back = matches!(self.stage, Stage::Removing);
        if back {
            self.stage = Stage::Naming;
        }
        back
    }
}

/// DN-14. No name before the warning is passed. Whatever happens to a dialog,
/// as long as the user has not gone on past the warning it stands at the
/// warning and no text gives an ask. Once the user has, the first text does,
/// unless it is the empty one (DN-18).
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
        typed.len() > 0 ==> spec_ask(spec_dialog_run(acct, seq![DialogEvent::GoOn]), typed, anyway)
            == Some(AskModel { acct, name: typed, confirmed: false }),
{
    if forall|i: int| 0 <= i < events.len() ==> !(#[trigger] events[i] is GoOn) {
        lemma_the_warning_stays(acct, events);
    }
    lemma_one_event_more(acct, Seq::empty(), DialogEvent::GoOn);
    assert(Seq::<DialogEvent>::empty().push(DialogEvent::GoOn) =~= seq![DialogEvent::GoOn]);
}

/// A dialog carried through one event more is that event's effect on the
/// dialog before.
proof fn lemma_one_event_more(acct: AcctId, events: Seq<DialogEvent>, event: DialogEvent)
    ensures
        spec_dialog_run(acct, Seq::empty()) == (DialogModel { acct, stage: StageModel::Warning }),
        spec_dialog_run(acct, events.push(event)) == spec_dialog_after(
            spec_dialog_run(acct, events),
            event,
        ),
{
    assert(events.push(event).drop_last() =~= events);
}

/// A dialog stands at its warning for as long as nobody goes on past it.
proof fn lemma_the_warning_stays(acct: AcctId, events: Seq<DialogEvent>)
    requires
        forall|i: int| 0 <= i < events.len() ==> !(#[trigger] events[i] is GoOn),
    ensures
        spec_dialog_run(acct, events).stage is Warning,
    decreases events.len(),
{
    if events.len() > 0 {
        lemma_the_warning_stays(acct, events.drop_last());
    }
}

/// Whether `name` was submitted among these events.
spec fn spec_was_submitted(events: Seq<DialogEvent>, name: Seq<char>) -> bool {
    exists|i: int|
        0 <= i < events.len() && (#[trigger] events[i] matches DialogEvent::Ask { typed, .. }
            && typed == name)
}

/// Whether the event at place `shown` is the flag of `name` for `acct`,
/// `name` was submitted before it, and after it nothing was submitted and no
/// generated name was put in the field.
spec fn spec_shown_flagged(
    acct: AcctId,
    events: Seq<DialogEvent>,
    name: Seq<char>,
    shown: int,
) -> bool {
    &&& 0 <= shown < events.len()
    &&& events[shown] matches DialogEvent::Flag(flag) && flag.acct == acct && flag.name == name
    &&& spec_was_submitted(events.take(shown), name)
    &&& forall|later: int|
        shown < later < events.len() ==> !(#[trigger] events[later] is Ask) && !(
        events[later] is Offer)
}

/// What a dialog's stage says of its past: a name it waits for was
/// submitted, and a name it shows flagged was submitted, then flagged, and
/// not replaced since.
proof fn lemma_what_a_stage_says_of_the_past(acct: AcctId, events: Seq<DialogEvent>)
    ensures
        spec_dialog_run(acct, events).acct == acct,
        spec_dialog_run(acct, events).stage matches StageModel::Sending { name }
            ==> spec_was_submitted(events, name),
        spec_dialog_run(acct, events).stage matches StageModel::Flagged { name, .. } ==> exists|
            shown: int,
        |
            spec_shown_flagged(acct, events, name, shown),
    decreases events.len(),
{
    if events.len() > 0 {
        let past = events.drop_last();
        let place = events.len() - 1;
        lemma_what_a_stage_says_of_the_past(acct, past);
        let before = spec_dialog_run(acct, past).stage;
        match spec_dialog_run(acct, events).stage {
            StageModel::Sending { name } => {
                if before is Sending {
                    let i = choose|i: int|
                        0 <= i < past.len() && (#[trigger] past[i] matches DialogEvent::Ask {
                            typed,
                            ..
                        } && typed == name);
                    assert(events[i] == past[i]);
                } else {
                    assert(events[place] is Ask);
                }
            },
            StageModel::Flagged { name, .. } => {
                if before is Flagged {
                    let shown = choose|shown: int| spec_shown_flagged(acct, past, name, shown);
                    assert(events.take(shown) =~= past.take(shown));
                    assert forall|later: int| shown < later < events.len() implies !(
                    #[trigger] events[later] is Ask) && !(events[later] is Offer) by {
                        if later < place {
                            assert(events[later] == past[later]);
                        }
                    }
                    assert(spec_shown_flagged(acct, events, name, shown));
                } else {
                    assert(events.take(place) =~= past);
                    assert(spec_shown_flagged(acct, events, name, place));
                }
            },
            StageModel::Warning | StageModel::Naming => {},
            StageModel::Question | StageModel::Removing => {},
        }
    }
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
    lemma_what_a_stage_says_of_the_past(acct, events);
    let shown = choose|shown: int| spec_shown_flagged(acct, events, typed, shown);
    let earlier = events.take(shown);
    let submitted = choose|i: int|
        0 <= i < earlier.len() && (#[trigger] earlier[i] matches DialogEvent::Ask {
            typed: text,
            ..
        } && text == typed);
    assert(events[submitted] == earlier[submitted]);
}

/// DN-15, DN-16 in values: which walks through the dialog end in a
/// confirmed name. `one` and `two` are different names, neither of them
/// empty, and `flag` flags `one` for the dialog's account.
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
        one.len() > 0,
        two.len() > 0,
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
    let submit = DialogEvent::Ask { typed: one, anyway: false };
    let open = Seq::<DialogEvent>::empty();
    lemma_one_event_more(acct, open, DialogEvent::GoOn);
    lemma_one_event_more(acct, open.push(DialogEvent::GoOn), submit);
    assert(open.push(DialogEvent::GoOn) =~= seq![DialogEvent::GoOn]);
    assert(open.push(DialogEvent::GoOn).push(submit) =~= seq![DialogEvent::GoOn, submit]);
}

/// DN-18 in values: the ways to the question, and what leaves it. `one` is a
/// name that is not empty, and was flagged in one of the walks. `typed` and
/// `anyway` are any submit, and `event` is anything at all.
///
/// - From the field, and from a flagged name shown there, both the empty
///   text, sent anyway or not, and the user's wish lead to the question, and
///   neither is an ask. From the warning and from a rename that is waited for
///   neither leads anywhere.
/// - At the question no submit is an ask, a repeated empty one among them,
///   and nothing but its two answers changes anything: no text, no generated
///   name, no late flag and no late failure.
/// - Going back leads to the field, and a flag that was shown before the
///   question is gone: the same text sent anyway is not confirmed.
pub proof fn lemma_dn18_ways_through_the_question(
    acct: AcctId,
    one: Seq<char>,
    entry: usize,
    typed: Seq<char>,
    anyway: bool,
    event: DialogEvent,
)
    requires
        one.len() > 0,
    ensures
        ({
            let nothing = DialogEvent::Ask { typed: Seq::<char>::empty(), anyway };
            let wish = DialogEvent::ProposeRemoval;
            let warning = DialogModel { acct, stage: StageModel::Warning };
            let field = DialogModel { acct, stage: StageModel::Naming };
            let waiting = DialogModel { acct, stage: StageModel::Sending { name: one } };
            let flagged = DialogModel { acct, stage: StageModel::Flagged { name: one, entry } };
            let question = DialogModel { acct, stage: StageModel::Question };
            &&& spec_dialog_after(field, nothing) == question
            &&& spec_dialog_after(field, wish) == question
            &&& spec_dialog_after(flagged, nothing) == question
            &&& spec_dialog_after(flagged, wish) == question
            &&& spec_ask(field, Seq::<char>::empty(), anyway) is None
            &&& spec_ask(flagged, Seq::<char>::empty(), anyway) is None
            &&& spec_dialog_after(warning, nothing) == warning
            &&& spec_dialog_after(warning, wish) == warning
            &&& spec_dialog_after(waiting, nothing) == waiting
            &&& spec_dialog_after(waiting, wish) == waiting
            &&& spec_ask(question, typed, anyway) is None
            &&& !(event is KeepName) && !(event is ConfirmRemoval) ==> spec_dialog_after(
                question,
                event,
            ) == question
            &&& spec_dialog_after(question, DialogEvent::KeepName) == field
            &&& spec_ask(
                spec_dialog_after(spec_dialog_after(flagged, wish), DialogEvent::KeepName),
                one,
                true,
            ) == Some(AskModel { acct, name: one, confirmed: false })
        }),
{
}

/// DN-18, DN-19 in values: a removal and a rename are not taken for each
/// other. `dialog` and `event` are any.
///
/// - Only a confirmation, and only at the question, has the dialog wait for a
///   removal. At every other stage a confirmation changes nothing.
/// - While it waits, only the removal's own failure changes anything, and
///   leads to the field: no flag, no failure of a rename, no submit, no
///   second confirmation.
/// - A removal's failure changes nothing while a rename is waited for.
pub proof fn lemma_dn19_only_the_answer_removes(dialog: DialogModel, event: DialogEvent)
    ensures
        ({
            let after = spec_dialog_after(dialog, event);
            &&& after.acct == dialog.acct
            &&& after.stage is Removing <==> {
                ||| dialog.stage is Question && event is ConfirmRemoval
                ||| dialog.stage is Removing && !(event is RemovalFailed)
            }
            &&& event is ConfirmRemoval && !(dialog.stage is Question) ==> after == dialog
            &&& dialog.stage is Removing && !(event is RemovalFailed) ==> after == dialog
            &&& dialog.stage is Removing && event is RemovalFailed ==> after.stage is Naming
            &&& dialog.stage is Sending && event is RemovalFailed ==> after == dialog
        }),
{
}

/// Whether the user went on past the warning at place `on` and wished for the
/// removal at `asked`, later, and has answered nothing since.
spec fn spec_asked_about(events: Seq<DialogEvent>, on: int, asked: int) -> bool {
    &&& 0 <= on < asked < events.len()
    &&& events[on] is GoOn
    &&& events[asked] is ProposeRemoval || (events[asked] matches DialogEvent::Ask { typed, .. }
        && typed.len() == 0)
    &&& forall|later: int|
        asked < later < events.len() ==> !(#[trigger] events[later] is KeepName) && !(
        events[later] is ConfirmRemoval)
}

/// Whether the user confirmed the removal at place `confirmed`, at the open
/// question, and it has not failed since.
spec fn spec_confirmed_at(acct: AcctId, events: Seq<DialogEvent>, confirmed: int) -> bool {
    &&& 0 <= confirmed < events.len()
    &&& events[confirmed] is ConfirmRemoval
    &&& spec_dialog_run(acct, events.take(confirmed)).stage is Question
    &&& forall|later: int|
        confirmed < later < events.len() ==> !(#[trigger] events[later] is RemovalFailed)
}

/// What a dialog's stage says of its past, as far as a removal goes: past the
/// warning the user went on, an open question was asked for, and a removal
/// that is waited for was confirmed.
proof fn lemma_what_a_question_says_of_the_past(acct: AcctId, events: Seq<DialogEvent>)
    ensures
        !(spec_dialog_run(acct, events).stage is Warning) ==> exists|on: int|
            0 <= on < events.len() && #[trigger] events[on] is GoOn,
        spec_dialog_run(acct, events).stage is Question ==> exists|on: int, asked: int|
            spec_asked_about(events, on, asked),
        spec_dialog_run(acct, events).stage is Removing ==> exists|confirmed: int|
            spec_confirmed_at(acct, events, confirmed),
    decreases events.len(),
{
    if events.len() > 0 {
        let past = events.drop_last();
        let place = events.len() - 1;
        lemma_what_a_question_says_of_the_past(acct, past);
        assert(forall|i: int| 0 <= i < place ==> #[trigger] events[i] == past[i]);
        let before = spec_dialog_run(acct, past).stage;
        let after = spec_dialog_run(acct, events).stage;
        if !(before is Warning) {
            let on = choose|on: int| 0 <= on < past.len() && #[trigger] past[on] is GoOn;
            if after is Question {
                if before is Question {
                    let (on, asked) = choose|on: int, asked: int| spec_asked_about(past, on, asked);
                    assert(spec_asked_about(events, on, asked));
                } else {
                    assert(spec_asked_about(events, on, place));
                }
            }
            if after is Removing {
                if before is Removing {
                    let confirmed = choose|confirmed: int| spec_confirmed_at(acct, past, confirmed);
                    assert(events.take(confirmed) =~= past.take(confirmed));
                    assert(spec_confirmed_at(acct, events, confirmed));
                } else {
                    assert(spec_confirmed_at(acct, events, place));
                }
            }
        }
    }
}

/// DN-18, DN-19. What an open question, and a removal that is waited for, say
/// of the dialog's past, whatever happened to it.
///
/// - The question is open: the user went on past the warning; later they
///   asked for the removal or submitted the empty text; and they have
///   answered nothing since.
/// - A removal is waited for: the user confirmed it while the question was
///   open, and it has not failed since.
pub proof fn lemma_dn19_a_removal_was_asked_about(acct: AcctId, events: Seq<DialogEvent>)
    ensures
        spec_dialog_run(acct, events).stage is Question ==> exists|on: int, asked: int|
            #![trigger events[on], events[asked]]
            {
                &&& 0 <= on < asked < events.len()
                &&& events[on] is GoOn
                &&& events[asked] is ProposeRemoval || (events[asked] matches DialogEvent::Ask {
                    typed,
                    ..
                } && typed.len() == 0)
                &&& forall|later: int|
                    asked < later < events.len() ==> !(#[trigger] events[later] is KeepName) && !(
                    events[later] is ConfirmRemoval)
            },
        spec_dialog_run(acct, events).stage is Removing ==> exists|confirmed: int|
            {
                &&& 0 <= confirmed < events.len()
                &&& #[trigger] events[confirmed] is ConfirmRemoval
                &&& spec_dialog_run(acct, events.take(confirmed)).stage is Question
                &&& forall|later: int|
                    confirmed < later < events.len() ==> !(
                    #[trigger] events[later] is RemovalFailed)
            },
{
    lemma_what_a_question_says_of_the_past(acct, events);
}

} // verus!
