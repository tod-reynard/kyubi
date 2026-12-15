// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a `do` answers: which text of the status line is the answer of the
//! action the automation endpoint just dispatched, and what the endpoint
//! says of it.
//!
//! Component 19 of [verification.md](../../../docs/verification.md),
//! properties AG-9 to AG-12. The endpoint's `do` dispatches one action and
//! answers `Refused` or `Failed`, with the status line's text, when that
//! action itself was refused or did not succeed: never for an earlier
//! action's text, for a text that reports a success, or for an answer that
//! comes later
//! ([testing-and-automation.md](../../../docs/testing-and-automation.md#subcommands)).
//!
//! The workspace keeps a [`StatusMark`] beside the status line's text: what
//! the text says of the action behind it (its [`TextKind`], which the code
//! that sets the text states) and whether the text was there before the last
//! `do` was dispatched. The shell asks here (D15):
//!
//! - [`StatusMark::new`] wherever a text is set, each time, also when the
//!   text is the one the line holds already;
//! - [`StatusMark::before_do`] when the endpoint is about to dispatch an
//!   action, in the same update and before the dispatch;
//! - [`do_answer`] once for each `do`, with the mark the line holds after
//!   the update that dispatched the action has ended and before the
//!   endpoint's handler awaits anything;
//! - [`after_edits`] next, with the workspace's edit revision as it was
//!   before the dispatch and as it is at that moment.
//!
//! Which kind a text has is not decided here, and nothing here holds a text.
use vstd::prelude::*;

verus! {

/// AG-9. The mark of a text that is being set: its kind, and not there
/// before the last `do`.
pub closed spec fn spec_new(kind: TextKind) -> StatusMark {
    StatusMark { kind, earlier: false }
}

/// AG-9. The mark once a `do` is about to be dispatched: the kind it had,
/// and there before the last `do`.
pub closed spec fn spec_before_do(mark: StatusMark) -> StatusMark {
    StatusMark { kind: mark.kind, earlier: true }
}

/// AG-10. What a `do` answers of the action it dispatched, from the mark the
/// status line holds: the refusal or the failure of a text set since the
/// dispatch began, and otherwise only that the action was dispatched.
pub closed spec fn spec_do_answer(status: Option<StatusMark>) -> DoAnswer {
    match status {
        None => DoAnswer::Dispatched,
        Some(mark) => if mark.earlier {
            DoAnswer::Dispatched
        } else {
            match mark.kind {
                TextKind::Said => DoAnswer::Dispatched,
                TextKind::Refused => DoAnswer::Refused,
                TextKind::Failed => DoAnswer::Failed,
            }
        },
    }
}

/// AG-11. The answer once the edit revision is looked at: the answer as it
/// was when the revision did not move, and otherwise only that the action
/// was dispatched.
pub closed spec fn spec_after_edits(
    answer: DoAnswer,
    edits_before: u64,
    edits_now: u64,
) -> DoAnswer {
    if edits_before == edits_now {
        answer
    } else {
        DoAnswer::Dispatched
    }
}

/// What a status text says of the action behind it. The code that sets the
/// text states it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextKind {
    /// A result, or a state the window is in.
    Said,
    /// The action was refused.
    Refused,
    /// The action was taken and did not succeed.
    Failed,
}

/// What the workspace keeps beside the status line's text: the text's kind,
/// and whether the text was there before the last `do` was dispatched. Only
/// [`StatusMark::new`] makes one, for a text that is being set, and only
/// [`StatusMark::before_do`] changes one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct StatusMark {
    /// What the text says of the action behind it.
    pub(crate) kind: TextKind,
    /// Whether the text was there before the last `do` was dispatched.
    pub(crate) earlier: bool,
}

/// What a `do` answers of the action it dispatched.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DoAnswer {
    /// Nothing of the action is reported: it was dispatched. The endpoint's
    /// reply says so, and whether the edit revision moved.
    Dispatched,
    /// The action was refused: the endpoint answers `Refused` with the
    /// status line's text.
    Refused,
    /// The action was taken and did not succeed: the endpoint answers
    /// `Failed` with the status line's text.
    Failed,
}

impl StatusMark {
    /// What the text says of the action behind it.
    pub closed spec fn text_kind(self) -> TextKind {
        self.kind
    }

    /// Whether the text was there before the last `do` was dispatched.
    pub closed spec fn is_earlier(self) -> bool {
        self.earlier
    }

    /// The mark of a text that is being set, whose kind is `kind`. The shell
    /// makes one wherever it sets the status line's text, each time, also
    /// when the line already holds the same words.
    ///
    /// AG-9: the mark has the kind given and is not an earlier action's,
    /// whatever the line held before. AG-12: no precondition and no panic.
    pub fn new(kind: TextKind) -> (mark: StatusMark)
        ensures
            mark == spec_new(kind),
            mark.text_kind() == kind,
            !mark.is_earlier(),
    {
        StatusMark { kind, earlier: false }
    }

    /// The mark once the endpoint is about to dispatch an action. The shell
    /// asks in the update that dispatches the action, before the dispatch,
    /// of the mark the line holds then.
    ///
    /// AG-9: the text is an earlier action's from now on, and keeps its
    /// kind. Asked again of the same text, at the next `do`, it answers the
    /// same mark: nothing makes an earlier text new. AG-12: no precondition
    /// and no panic.
    #[must_use]
    pub fn before_do(self) -> (passed: StatusMark)
        ensures
            passed == spec_before_do(self),
            passed.text_kind() == self.text_kind(),
            passed.is_earlier(),
    {
        StatusMark { kind: self.kind, earlier: true }
    }
}

/// Decides what a `do` answers of the action it dispatched. `status` is the
/// mark beside the status line's text, or none when the line holds no text,
/// as the workspace holds it once the update that dispatched the action has
/// ended and before the endpoint's handler awaits anything.
///
/// AG-10: the answer is `Refused` exactly when the line holds a text that
/// was set since the dispatch began and is a refusal, and `Failed` exactly
/// when it holds one set since then that is a failure. No text, an earlier
/// action's text and a text that says something answer `Dispatched`. AG-12:
/// no precondition and no panic.
pub fn do_answer(status: Option<StatusMark>) -> (answer: DoAnswer)
    ensures
        answer == spec_do_answer(status),
        // AG-10. This action was refused.
        answer is Refused <==> (status matches Some(mark) && !mark.is_earlier()
            && mark.text_kind() is Refused),
        // AG-10. This action did not succeed.
        answer is Failed <==> (status matches Some(mark) && !mark.is_earlier()
            && mark.text_kind() is Failed),
        // AG-10. Never an earlier action's text, whatever its kind.
        status matches Some(mark) && mark.is_earlier() ==> answer is Dispatched,
        // AG-10. Never a text that says something, a success among them.
        status matches Some(mark) && mark.text_kind() is Said ==> answer is Dispatched,
        // AG-10. Nothing in the line answers nothing.
        status is None ==> answer is Dispatched,
{
    match status {
        Some(mark) if !mark.earlier => match mark.kind {
            TextKind::Said => DoAnswer::Dispatched,
            TextKind::Refused => DoAnswer::Refused,
            TextKind::Failed => DoAnswer::Failed,
        },
        Some(_) | None => DoAnswer::Dispatched,
    }
}

/// Decides what is left of a `do`'s answer once the workspace's edit
/// revision is looked at. `answer` is [`do_answer`]'s, `edits_before` the
/// revision as the workspace held it in the update that dispatched the
/// action, before the dispatch, and `edits_now` the revision at the moment
/// `do_answer` was asked. The shell moves the revision when an edit of the
/// layout succeeds and when a focus move moves the focus.
///
/// AG-11: when the revision did not move the answer stands, and when it
/// moved the answer is `Dispatched`, so an action that moved it is not
/// answered as refused or failed. No document states this rule: it is the
/// endpoint's as built, kept apart here for the owner to confirm. AG-12: no
/// precondition and no panic.
pub fn after_edits(answer: DoAnswer, edits_before: u64, edits_now: u64) -> (kept: DoAnswer)
    ensures
        kept == spec_after_edits(answer, edits_before, edits_now),
        // AG-11. The revision stood: the answer stands.
        edits_before == edits_now ==> kept == answer,
        // AG-11. The revision moved: neither a refusal nor a failure.
        edits_before != edits_now ==> kept is Dispatched,
{
    if edits_before == edits_now {
        answer
    } else {
        DoAnswer::Dispatched
    }
}

/// AG-10, the design's sentence in values: a `do` answers `Refused` or
/// `Failed` "when this action itself was refused or did not succeed", and
/// "never an earlier action's text" or "a success". A text set since the
/// dispatch began answers by its kind; the same text once a `do` has been
/// dispatched after it answers nothing, of whichever kind; and neither does
/// a line that holds no text.
pub proof fn lemma_ag10_cases()
    ensures
        spec_do_answer(Some(spec_new(TextKind::Refused))) == DoAnswer::Refused,
        spec_do_answer(Some(spec_new(TextKind::Failed))) == DoAnswer::Failed,
        spec_do_answer(Some(spec_new(TextKind::Said))) == DoAnswer::Dispatched,
        spec_do_answer(Some(spec_before_do(spec_new(TextKind::Refused)))) == DoAnswer::Dispatched,
        spec_do_answer(Some(spec_before_do(spec_new(TextKind::Failed)))) == DoAnswer::Dispatched,
        spec_do_answer(Some(spec_before_do(spec_new(TextKind::Said)))) == DoAnswer::Dispatched,
        spec_do_answer(None) == DoAnswer::Dispatched,
{
}

/// AG-9. An earlier action's text never answers. Once a `do` has been
/// dispatched after a text was set, the text answers nothing, whatever its
/// kind and whatever it was before; it keeps its kind; and it stays an
/// earlier action's however many more `do`s are dispatched.
pub proof fn lemma_ag9_an_earlier_text_never_answers(mark: StatusMark)
    ensures
        spec_before_do(mark).is_earlier(),
        spec_before_do(mark).text_kind() == mark.text_kind(),
        spec_before_do(spec_before_do(mark)) == spec_before_do(mark),
        spec_do_answer(Some(spec_before_do(mark))) == DoAnswer::Dispatched,
{
}

/// AG-9. A text that is set answers for itself. Its mark is new and of its
/// kind, and the mark the line held before plays no part, since
/// `spec_new` is not given it: the same refusal set a second time answers
/// a second time. Set since the dispatch began, it answers by its kind
/// alone; and what it answers differs from what it answers once a `do` has
/// been dispatched after it, except where it only says something.
pub proof fn lemma_ag9_a_text_set_again_answers_again(kind: TextKind)
    ensures
        !spec_new(kind).is_earlier(),
        spec_new(kind).text_kind() == kind,
        spec_do_answer(Some(spec_new(kind))) is Refused <==> kind is Refused,
        spec_do_answer(Some(spec_new(kind))) is Failed <==> kind is Failed,
        spec_do_answer(Some(spec_new(kind))) is Dispatched <==> kind is Said,
        spec_do_answer(Some(spec_before_do(spec_new(kind)))) == spec_do_answer(Some(spec_new(kind)))
            <==> kind is Said,
{
}

/// AG-11, in values: with the edit revision where it was, each answer
/// stands; with the revision moved, each is `Dispatched`, a failure as much
/// as a refusal; a revision that went down has moved too; and what the
/// endpoint answers of a refusal set since the dispatch began, with the
/// revision where it was and moved.
pub proof fn lemma_ag11_cases()
    ensures
        spec_after_edits(DoAnswer::Refused, 4, 4) == DoAnswer::Refused,
        spec_after_edits(DoAnswer::Failed, 4, 4) == DoAnswer::Failed,
        spec_after_edits(DoAnswer::Dispatched, 4, 4) == DoAnswer::Dispatched,
        spec_after_edits(DoAnswer::Refused, 4, 5) == DoAnswer::Dispatched,
        spec_after_edits(DoAnswer::Failed, 4, 5) == DoAnswer::Dispatched,
        spec_after_edits(DoAnswer::Dispatched, 4, 5) == DoAnswer::Dispatched,
        spec_after_edits(DoAnswer::Refused, 5, 4) == DoAnswer::Dispatched,
        spec_after_edits(DoAnswer::Failed, 0, 0) == DoAnswer::Failed,
        spec_after_edits(spec_do_answer(Some(spec_new(TextKind::Refused))), 7, 7)
            == DoAnswer::Refused,
        spec_after_edits(spec_do_answer(Some(spec_new(TextKind::Refused))), 7, 8)
            == DoAnswer::Dispatched,
{
}

/// AG-11. An edit only takes an answer away. Looking at the edit revision
/// never makes a refusal or a failure of an answer that was neither, never
/// turns one into the other, and changes nothing when the revision is where
/// it was.
pub proof fn lemma_ag11_an_edit_only_takes_an_answer_away(
    answer: DoAnswer,
    edits_before: u64,
    edits_now: u64,
)
    ensures
        spec_after_edits(answer, edits_before, edits_now) == answer || spec_after_edits(
            answer,
            edits_before,
            edits_now,
        ) is Dispatched,
        spec_after_edits(DoAnswer::Dispatched, edits_before, edits_now) is Dispatched,
        spec_after_edits(answer, edits_before, edits_before) == answer,
{
}

} // verus!
