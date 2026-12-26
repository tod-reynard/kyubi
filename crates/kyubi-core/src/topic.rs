// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which form of a room's topic is shown: none, the plain `topic`, or one of
//! the forms that `m.topic` lists (D950).
//!
//! Component 163 of [verification.md](../../../docs/verification.md),
//! properties TP-1 to TP-4. An `m.room.topic` event has the plain `topic`
//! and, since Matrix 1.15, a list of the same text in several forms, of which
//! a client should use the first that it understands.
//!
//! The shell reads the event and gives [`topic_shown`] whether each text is
//! blank and which kind each form is, never the text.
use vstd::prelude::*;

verus! {

/// TP-2. Whether a form of the list may be shown: kyubi understands its kind,
/// and it has text.
pub closed spec fn spec_may_be_shown(text: TopicText) -> bool {
    !(text.form is Other) && !text.blank
}

/// TP-2, TP-3. What is shown of a topic that is set, looking at the forms
/// from place `from` on: the first that may be shown, or `topic` when none is
/// left.
pub closed spec fn spec_shown_from(forms: Seq<TopicText>, from: int) -> TopicShown
    decreases forms.len() - from,
{
    if from < 0 || from >= forms.len() {
        TopicShown::Topic
    } else if spec_may_be_shown(forms[from]) {
        TopicShown::Form(from as usize)
    } else {
        spec_shown_from(forms, from + 1)
    }
}

/// TP-1 to TP-3. What is shown of a room's topic: nothing when `topic` is
/// blank, and otherwise what the list of forms gives.
pub closed spec fn spec_topic_shown(topic_blank: bool, forms: Seq<TopicText>) -> TopicShown {
    if topic_blank {
        TopicShown::Unset
    } else {
        spec_shown_from(forms, 0)
    }
}

/// The kind of a form of a topic, by its `mimetype`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TopicForm {
    /// Plain text: `text/plain`, or no `mimetype`.
    Plain,
    /// HTML: `text/html`.
    Html,
    /// Any other kind, which kyubi does not understand.
    Other,
}

/// One form of a topic: an entry of `m.text` in `m.topic`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TopicText {
    /// Its kind.
    pub form: TopicForm,
    /// Whether it has no text to show: its `body` is missing, is no string,
    /// or leaves nothing but white space where it is drawn.
    pub blank: bool,
}

/// What is shown of a room's topic.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TopicShown {
    /// The room has no topic.
    Unset,
    /// The plain `topic`.
    Topic,
    /// The form at this place of the list the shell gave.
    Form(usize),
}

/// Decides which form of a room's topic is shown, from whether the event's
/// `topic` is blank (missing, null, or without text) and the forms of its
/// `m.topic` in the event's order, none when it has none.
///
/// TP-1: a blank `topic` is no topic, whatever the forms hold, and nothing
/// else is. TP-2: otherwise the first form that is plain text or HTML and is
/// not blank. TP-3: `topic` when there is no such form. TP-4: no
/// precondition, no panic and no limit on the number of forms.
pub fn topic_shown(topic_blank: bool, forms: &[TopicText]) -> (shown: TopicShown)
    ensures
        shown == spec_topic_shown(topic_blank, forms@),
        // TP-1. No topic, exactly when `topic` is blank.
        shown is Unset <==> topic_blank,
        // TP-2. A form of the list: plain text or HTML with text in it, and
        // every form before it is of another kind or blank.
        shown matches TopicShown::Form(at) ==> {
            &&& at < forms@.len()
            &&& forms@[at as int].form is Plain || forms@[at as int].form is Html
            &&& !forms@[at as int].blank
            &&& forall|i: int|
                0 <= i < at ==> (#[trigger] forms@[i]).form is Other || forms@[i].blank
        },
        // TP-3. `topic`, exactly when it is set and no form can be shown.
        shown is Topic <==> !topic_blank && forall|i: int|
            0 <= i < forms@.len() ==> (#[trigger] forms@[i]).form is Other || forms@[i].blank,
{
    if topic_blank {
        return TopicShown::Unset;
    }
    let mut at = 0;
    while at < forms.len()
        invariant
            !topic_blank,
            at <= forms@.len(),
            spec_shown_from(forms@, 0) == spec_shown_from(forms@, at as int),
            forall|i: int| 0 <= i < at ==> (#[trigger] forms@[i]).form is Other || forms@[i].blank,
        decreases forms@.len() - at,
    {
        let text = forms[at];
        let understood = match text.form {
            TopicForm::Plain | TopicForm::Html => true,
            TopicForm::Other => false,
        };
        if understood && !text.blank {
            return TopicShown::Form(at);
        }
        at += 1;
    }
    TopicShown::Topic
}

/// TP-1 to TP-3 in values. The list of the example in Matrix 1.20 is HTML
/// and then plain text.
pub proof fn lemma_tp2_topics_by_example()
    ensures
        ({
            let html = TopicText { form: TopicForm::Html, blank: false };
            let plain = TopicText { form: TopicForm::Plain, blank: false };
            let other = TopicText { form: TopicForm::Other, blank: false };
            let no_html = TopicText { form: TopicForm::Html, blank: true };
            // The specification's example: its HTML.
            &&& spec_topic_shown(false, seq![html, plain]) == TopicShown::Form(
                0,
            )
            // The sender's order counts, and HTML is not preferred.
            &&& spec_topic_shown(false, seq![plain, html]) == TopicShown::Form(
                0,
            )
            // A kind that is not understood is passed over, and so is a form
            // without text.
            &&& spec_topic_shown(false, seq![other, plain]) == TopicShown::Form(1)
            &&& spec_topic_shown(false, seq![no_html, plain]) == TopicShown::Form(
                1,
            )
            // Nothing to show in the list, or no list: `topic`.
            &&& spec_topic_shown(false, seq![other, no_html]) == TopicShown::Topic
            &&& spec_topic_shown(false, seq![])
                == TopicShown::Topic
            // An empty `topic` is no topic, whatever the list holds.
            &&& spec_topic_shown(true, seq![html, plain]) == TopicShown::Unset
            &&& spec_topic_shown(true, seq![]) == TopicShown::Unset
        }),
{
    reveal_with_fuel(spec_shown_from, 3);
}

} // verus!
