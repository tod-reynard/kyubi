// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The keys when another tab is shown: which part of the tab gone to has
//! them, so that whoever was typing types on and whoever was reading reads
//! on (D964).
//!
//! Component 178 of [verification.md](../../../docs/verification.md),
//! properties TK-1 to TK-6. The shell reads which part had the keys in the
//! tab that is left ([`keys_left`] says whether an earlier one counts
//! instead), and gives them to the part that [`keys_given`] names.
use vstd::prelude::*;

verus! {

/// The part of a conversation, a room's or a thread's tab, that has the keys.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TabKeys {
    /// The composer, where keys write.
    Typing,
    /// The composer, where keys are commands: a mode of Vim's other than
    /// Insert and Replace.
    Commands,
    /// The messages.
    Messages,
    /// The list at the side of the messages, members or threads alike.
    List,
}

/// What of these a tab has.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TabParts {
    /// Whether it is a conversation: it has messages.
    pub messages: bool,
    /// Whether it has a composer that may be written in.
    pub composer: bool,
    /// Whether it holds a list at the side of the messages.
    pub list: bool,
}

/// TK-1 to TK-4. The part of a tab that gets the keys, where `left` had them
/// before and `modes` says that Vim's keys are on; `None` leaves the keys to
/// the tab's own rule, since it is no conversation.
pub open spec fn spec_keys_given(left: Option<TabKeys>, modes: bool, tab: TabParts) -> Option<
    TabKeys,
> {
    if !tab.messages {
        None
    } else if left == Some(TabKeys::Messages) {
        Some(TabKeys::Messages)
    } else if left == Some(TabKeys::List) && tab.list {
        Some(TabKeys::List)
    } else if !tab.composer {
        Some(TabKeys::Messages)
    } else if modes && left != Some(TabKeys::Typing) {
        Some(TabKeys::Commands)
    } else {
        Some(TabKeys::Typing)
    }
}

/// TK-5. The part that had the keys, for the tab gone to next: what has them
/// `now` in the tab that is left, or what had them before that tab was gone
/// to (`before`), where the tab could not give them to its composer and the
/// user has not gone to its list since.
pub open spec fn spec_keys_left(
    now: Option<TabKeys>,
    before: Option<TabKeys>,
    tab: TabParts,
) -> Option<TabKeys> {
    if tab.messages && tab.composer || now == Some(TabKeys::List) || before is None {
        now
    } else {
        before
    }
}

/// TK-1 to TK-4. Which part of the tab `tab`, now shown, gets the keys.
/// `left` had them in the tab before it, by [`keys_left`]; `modes` says that
/// Vim's keys are on. `None` leaves them to the tab's own rule.
pub fn keys_given(left: Option<TabKeys>, modes: bool, tab: TabParts) -> (given: Option<TabKeys>)
    ensures
        given == spec_keys_given(left, modes, tab),
        // TK-1: a conversation gives them to a part it has, and another tab
        // to none.
        given is Some <==> tab.messages,
        given matches Some(TabKeys::Typing | TabKeys::Commands) ==> tab.composer,
        given == Some(TabKeys::List) ==> tab.list,
        // TK-2: the same part gets them, where the tab has it.
        tab.messages && left == Some(TabKeys::Messages) ==> given == left,
        tab.messages && tab.list && left == Some(TabKeys::List) ==> given == left,
        tab.messages && tab.composer && left == Some(TabKeys::Typing) ==> given == left,
        tab.messages && tab.composer && modes && left == Some(TabKeys::Commands) ==> given == left,
        // TK-3: with nothing to go by, the composer does.
        tab.messages && tab.composer && left is None ==> given == Some(
            if modes {
                TabKeys::Commands
            } else {
                TabKeys::Typing
            },
        ),
        // Nor does it with a list this tab does not have.
        tab.messages && tab.composer && !tab.list && left == Some(TabKeys::List) ==> given == Some(
            if modes {
                TabKeys::Commands
            } else {
                TabKeys::Typing
            },
        ),
        // And where nobody can write, the messages have them.
        tab.messages && !tab.composer && left != Some(TabKeys::List) ==> given == Some(
            TabKeys::Messages,
        ),
        tab.messages && !tab.composer && !tab.list ==> given == Some(TabKeys::Messages),
        // TK-4: without Vim's keys no key in the composer is a command.
        !modes ==> given != Some(TabKeys::Commands),
        tab.messages && tab.composer && !modes && left == Some(TabKeys::Commands) ==> given == Some(
            TabKeys::Typing,
        ),
{
    if !tab.messages {
        return None;
    }
    match left {
        Some(TabKeys::Messages) => Some(TabKeys::Messages),
        Some(TabKeys::List) if tab.list => Some(TabKeys::List),
        _ if !tab.composer => Some(TabKeys::Messages),
        Some(TabKeys::Typing) => Some(TabKeys::Typing),
        _ => Some(
            if modes {
                TabKeys::Commands
            } else {
                TabKeys::Typing
            },
        ),
    }
}

/// TK-5. Which part had the keys, for the tab gone to next. `now` has them
/// in the tab `tab` that is left, `None` where no part of a conversation
/// does; `before` is what this function answered when `tab` was gone to, or
/// `None` where the user came to it another way.
pub fn keys_left(now: Option<TabKeys>, before: Option<TabKeys>, tab: TabParts) -> (left: Option<
    TabKeys,
>)
    ensures
        left == spec_keys_left(now, before, tab),
        // What the user did in a conversation they can write in counts, also
        // where it lacks the list they came from; and so does what nothing
        // went before.
        tab.messages && tab.composer ==> left == now,
        before is None ==> left == now,
        now == Some(TabKeys::List) ==> left == now,
        // A tab that is no conversation does not change it.
        !tab.messages && now is None && before is Some ==> left == before,
{
    if tab.messages && tab.composer {
        return now;
    }
    match (now, before) {
        (Some(TabKeys::List), _) | (_, None) => now,
        _ => before,
    }
}

/// TK-6. Whoever types, goes to a tab that is no conversation or may not be
/// written in, and on to a conversation, types there; and whoever reads the
/// messages reads on, whatever the tabs between have.
pub proof fn lemma_tk6_through_a_tab_without_it(
    left: TabKeys,
    modes: bool,
    between: TabParts,
    to: TabParts,
)
    requires
        to.messages,
        to.composer,
        modes || left != TabKeys::Commands,
        left != TabKeys::List,
        !(between.messages && between.composer),
    ensures
        ({
            let there = spec_keys_given(Some(left), modes, between);
            let on = spec_keys_left(there, Some(left), between);
            spec_keys_given(on, modes, to) == Some(left)
        }),
{
}

/// TK-6. Going on to a tab and back to one that has the same parts leaves the
/// keys where they were.
pub proof fn lemma_tk6_there_and_back(left: TabKeys, modes: bool, a: TabParts, b: TabParts)
    requires
        a == b,
        a.messages,
        spec_keys_given(Some(left), modes, a) == Some(left),
    ensures
        spec_keys_given(
            spec_keys_left(spec_keys_given(Some(left), modes, b), Some(left), b),
            modes,
            a,
        ) == Some(left),
{
}

} // verus!
