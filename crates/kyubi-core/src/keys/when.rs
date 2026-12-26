// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The operating system in the `when` of a user's key binding: what is left
//! of a condition once the system kyubi runs on is known (D531).
//!
//! Component 120 of [verification.md](../../../../docs/verification.md),
//! properties KW-1 to KW-6.
//!
//! GPUI 0.3 parses a condition into a predicate and asks it about the stack
//! of key contexts on the path to the focus, outermost first
//! (`KeyBindingContextPredicate`, `src/keymap/context.rs`). A context holds
//! names and values that views gave it, so a term about the system would hold
//! only where an element carries it. The shell therefore converts GPUI's
//! predicate into a [`When`], in which the terms about the system are
//! [`When::Os`] and every other leaf is a place in a list the shell keeps;
//! [`settle`] puts the answers in; and the shell converts what is left back.
//!
//! [`spec_holds`] is GPUI's `eval_inner`, over contexts of which nothing is
//! known but which leaves hold in each. The shell calls [`double_equals`] on
//! the text before GPUI's parser sees it, since that parser knows `==` alone.
use super::chords::System;
use vstd::prelude::*;

verus! {

/// KW-1. Whether a condition holds, as GPUI's `eval_inner` decides it, with
/// the answer about the system the same everywhere.
///
/// A context is the set of the leaves that hold in it. `contexts` is the part
/// of the stack the condition is asked about, outermost first, and `all` the
/// whole of it: GPUI asks about `contexts` and `all` where the one is a
/// beginning of the other. As in GPUI:
///
/// - nothing holds where there is no context;
/// - a leaf is read in the last context;
/// - `!` holds when its condition holds at no depth of `all`;
/// - `A > B` takes the first context, before the last one, up to which `A`
///   holds, and asks `B` about the contexts after it as a stack of their
///   own. If `B` fails there, no other context is tried.
pub closed spec fn spec_holds(
    cond: When,
    os: System,
    contexts: Seq<Set<usize>>,
    all: Seq<Set<usize>>,
) -> bool
    decreases cond,
{
    contexts.len() > 0 && match cond {
        When::Os { system, is } => (system == os) == is,
        When::Atom(at) => contexts.last().contains(at),
        When::Not(inner) => forall|i: int|
            0 <= i < all.len() ==> !spec_holds(*inner, os, #[trigger] all.take(i + 1), all),
        When::And(left, right) => spec_holds(*left, os, contexts, all) && spec_holds(
            *right,
            os,
            contexts,
            all,
        ),
        When::Or(left, right) => spec_holds(*left, os, contexts, all) || spec_holds(
            *right,
            os,
            contexts,
            all,
        ),
        When::Under(parent, child) => exists|i: int|
            {
                &&& 0 <= i < contexts.len() - 1
                &&& spec_holds(*parent, os, #[trigger] contexts.take(i + 1), all)
                &&& forall|j: int|
                    0 <= j < i ==> !spec_holds(*parent, os, #[trigger] contexts.take(j + 1), all)
                &&& spec_holds(*child, os, contexts.skip(i + 1), contexts.skip(i + 1))
            },
    }
}

/// KW-1. The deepest place of a stack, `depth` or before it, at which a
/// condition holds: GPUI's `depth_of`, which asks from the whole stack down
/// to none of it. GPUI prefers the binding that holds deepest.
pub closed spec fn spec_depth(cond: When, os: System, stack: Seq<Set<usize>>, depth: int) -> Option<
    int,
>
    decreases depth + 1,
{
    if depth < 0 {
        None
    } else if spec_holds(cond, os, stack.take(depth), stack) {
        Some(depth)
    } else {
        spec_depth(cond, os, stack, depth - 1)
    }
}

/// KW-3, KW-4. What a condition comes to on one system, that system alone
/// looked at. A side of `>` that is settled to hold always refuses the whole
/// condition, wherever in it the `>` stands.
pub closed spec fn spec_settled_on(cond: When, os: System) -> Settled
    decreases cond,
{
    match cond {
        When::Os { system, is } => if (system == os) == is {
            Settled::Always
        } else {
            Settled::Never
        },
        When::Atom(_) => Settled::When(cond),
        When::Not(inner) => match spec_settled_on(*inner, os) {
            Settled::Always => Settled::Never,
            Settled::Never => Settled::Always,
            Settled::When(w) => Settled::When(When::Not(Box::new(w))),
            Settled::BesideArrow => Settled::BesideArrow,
        },
        When::And(left, right) => match (spec_settled_on(*left, os), spec_settled_on(*right, os)) {
            (Settled::BesideArrow, _) | (_, Settled::BesideArrow) => Settled::BesideArrow,
            (Settled::Never, _) | (_, Settled::Never) => Settled::Never,
            (Settled::Always, other) => other,
            (other, Settled::Always) => other,
            (Settled::When(l), Settled::When(r)) => Settled::When(
                When::And(Box::new(l), Box::new(r)),
            ),
        },
        When::Or(left, right) => match (spec_settled_on(*left, os), spec_settled_on(*right, os)) {
            (Settled::BesideArrow, _) | (_, Settled::BesideArrow) => Settled::BesideArrow,
            (Settled::Always, _) | (_, Settled::Always) => Settled::Always,
            (Settled::Never, other) => other,
            (other, Settled::Never) => other,
            (Settled::When(l), Settled::When(r)) => Settled::When(
                When::Or(Box::new(l), Box::new(r)),
            ),
        },
        When::Under(parent, child) => match (
            spec_settled_on(*parent, os),
            spec_settled_on(*child, os),
        ) {
            (Settled::BesideArrow, _) | (_, Settled::BesideArrow) => Settled::BesideArrow,
            (Settled::Always, _) | (_, Settled::Always) => Settled::BesideArrow,
            (Settled::Never, _) | (_, Settled::Never) => Settled::Never,
            (Settled::When(p), Settled::When(c)) => Settled::When(
                When::Under(Box::new(p), Box::new(c)),
            ),
        },
    }
}

/// KW-3, KW-4. What a condition comes to: refused when any system refuses it,
/// and else what it comes to on the system kyubi runs on.
pub closed spec fn spec_settle(cond: When, os: System) -> Settled {
    if spec_settled_on(cond, System::Linux) is BesideArrow || spec_settled_on(
        cond,
        System::MacOs,
    ) is BesideArrow || spec_settled_on(cond, System::Windows) is BesideArrow {
        Settled::BesideArrow
    } else {
        spec_settled_on(cond, os)
    }
}

/// KW-3. Whether the system alone decides a condition, whatever the leaves
/// say, and to `answer`: with `true` that it holds, with `false` that it does
/// not. `A > B` never holds always, since nothing is inside of anything where
/// the stack has one context.
pub closed spec fn spec_decided(cond: When, os: System, answer: bool) -> bool
    decreases cond,
{
    match cond {
        When::Os { system, is } => answer == ((system == os) == is),
        When::Atom(_) => false,
        When::Not(inner) => spec_decided(*inner, os, !answer),
        When::And(left, right) => if answer {
            spec_decided(*left, os, true) && spec_decided(*right, os, true)
        } else {
            spec_decided(*left, os, false) || spec_decided(*right, os, false)
        },
        When::Or(left, right) => if answer {
            spec_decided(*left, os, true) || spec_decided(*right, os, true)
        } else {
            spec_decided(*left, os, false) && spec_decided(*right, os, false)
        },
        When::Under(parent, child) => !answer && (spec_decided(*parent, os, false) || spec_decided(
            *child,
            os,
            false,
        )),
    }
}

/// KW-4. Whether some `>` of a condition, at any depth of it, has a side
/// that the system alone decides to hold on `os`.
pub closed spec fn spec_beside_arrow(cond: When, os: System) -> bool
    decreases cond,
{
    match cond {
        When::Os { .. } | When::Atom(_) => false,
        When::Not(inner) => spec_beside_arrow(*inner, os),
        When::And(left, right) | When::Or(left, right) => spec_beside_arrow(*left, os)
            || spec_beside_arrow(*right, os),
        When::Under(parent, child) => {
            ||| spec_decided(*parent, os, true)
            ||| spec_decided(*child, os, true)
            ||| spec_beside_arrow(*parent, os)
            ||| spec_beside_arrow(*child, os)
        },
    }
}

/// KW-2. Whether a condition has a term about the system.
pub closed spec fn spec_asks_system(cond: When) -> bool
    decreases cond,
{
    match cond {
        When::Os { .. } => true,
        When::Atom(_) => false,
        When::Not(inner) => spec_asks_system(*inner),
        When::And(left, right) | When::Or(left, right) | When::Under(left, right) => {
            spec_asks_system(*left) || spec_asks_system(*right)
        },
    }
}

/// KW-2. Whether a condition has the leaf at a place of the shell's list.
pub closed spec fn spec_has_leaf(cond: When, at: usize) -> bool
    decreases cond,
{
    match cond {
        When::Os { .. } => false,
        When::Atom(place) => place == at,
        When::Not(inner) => spec_has_leaf(*inner, at),
        When::And(left, right) | When::Or(left, right) | When::Under(left, right) => {
            spec_has_leaf(*left, at) || spec_has_leaf(*right, at)
        },
    }
}

/// KW-5. Whether an `=` stands alone: no other `=` is next to it, and no `!`
/// is before it.
pub closed spec fn spec_lone(text: Seq<char>, at: int) -> bool {
    &&& 0 <= at < text.len()
    &&& text[at] == '='
    &&& at == 0 || (text[at - 1] != '=' && text[at - 1] != '!')
    &&& at + 1 == text.len() || text[at + 1] != '='
}

/// KW-5. The first `upto` characters of a text with each lone `=` doubled.
pub closed spec fn spec_doubled(text: Seq<char>, upto: int) -> Seq<char>
    decreases upto,
{
    if upto <= 0 {
        Seq::empty()
    } else if spec_lone(text, upto - 1) {
        spec_doubled(text, upto - 1) + seq!['=', '=']
    } else {
        spec_doubled(text, upto - 1).push(text[upto - 1])
    }
}

/// KW-5. How many lone `=` the first `upto` characters of a text have: how
/// far the character after them moves.
pub closed spec fn spec_lones(text: Seq<char>, upto: int) -> int
    decreases upto,
{
    if upto <= 0 {
        0
    } else {
        spec_lones(text, upto - 1) + if spec_lone(text, upto - 1) {
            1int
        } else {
            0
        }
    }
}

/// A condition on where a key binding holds, as GPUI parsed it.
#[derive(PartialEq, Eq)]
pub enum When {
    /// A term about the operating system: `os=linux` (`is` is true) or
    /// `os!=linux` (`is` is false).
    Os {
        /// The system it names.
        system: System,
        /// Whether it asks for that system, or for any other.
        is: bool,
    },
    /// Any other leaf (`Timeline`, `mode=switcher`, `mode!=switcher`), by its
    /// place in the shell's list of them.
    Atom(usize),
    /// `!A`.
    Not(Box<When>),
    /// `A && B`.
    And(Box<When>, Box<When>),
    /// `A || B`.
    Or(Box<When>, Box<When>),
    /// `A > B`: B somewhere inside an A. GPUI's `Descendant`.
    Under(Box<When>, Box<When>),
}

/// What a condition comes to on the system kyubi runs on.
#[derive(PartialEq, Eq)]
pub enum Settled {
    /// It always holds here: the entry is bound without a condition.
    Always,
    /// It never holds here: the entry is not bound.
    Never,
    /// It is this condition, which has no term about the system.
    When(When),
    /// A side of `>` is about the system alone and holds on some system. The
    /// entry is an error, on every system.
    BesideArrow,
}

/// What the system alone makes of a condition, the condition left aside.
enum Verdict {
    /// It always holds.
    Always,
    /// It never holds.
    Never,
    /// Its leaves decide.
    Open,
    /// A side of a `>` in it always holds.
    BesideArrow,
}

/// Whether two systems are the same one.
fn same_system(a: System, b: System) -> (same: bool)
    ensures
        same == (a == b),
{
    matches!(
        (a, b),
        (System::Linux, System::Linux) | (System::MacOs, System::MacOs) | (System::Windows, System::Windows)
    )
}

/// What the system `os` alone makes of a condition: which answer
/// [`settled_on`] would give, with nothing built.
fn verdict(cond: &When, os: System) -> (found: Verdict)
    ensures
        found is Always <==> spec_settled_on(*cond, os) is Always,
        found is Never <==> spec_settled_on(*cond, os) is Never,
        found is Open <==> spec_settled_on(*cond, os) is When,
        found is BesideArrow <==> spec_settled_on(*cond, os) is BesideArrow,
    decreases cond,
{
    match cond {
        When::Os { system, is } => if same_system(*system, os) == *is {
            Verdict::Always
        } else {
            Verdict::Never
        },
        When::Atom(_) => Verdict::Open,
        When::Not(inner) => match verdict(inner, os) {
            Verdict::Always => Verdict::Never,
            Verdict::Never => Verdict::Always,
            other => other,
        },
        When::And(left, right) => match (verdict(left, os), verdict(right, os)) {
            (Verdict::BesideArrow, _) | (_, Verdict::BesideArrow) => Verdict::BesideArrow,
            (Verdict::Never, _) | (_, Verdict::Never) => Verdict::Never,
            (Verdict::Always, Verdict::Always) => Verdict::Always,
            _ => Verdict::Open,
        },
        When::Or(left, right) => match (verdict(left, os), verdict(right, os)) {
            (Verdict::BesideArrow, _) | (_, Verdict::BesideArrow) => Verdict::BesideArrow,
            (Verdict::Always, _) | (_, Verdict::Always) => Verdict::Always,
            (Verdict::Never, Verdict::Never) => Verdict::Never,
            _ => Verdict::Open,
        },
        When::Under(parent, child) => match (verdict(parent, os), verdict(child, os)) {
            (Verdict::BesideArrow | Verdict::Always, _)
            | (_, Verdict::BesideArrow | Verdict::Always) => Verdict::BesideArrow,
            (Verdict::Never, _) | (_, Verdict::Never) => Verdict::Never,
            _ => Verdict::Open,
        },
    }
}

/// What a condition comes to on the system `os`, that system alone looked at.
fn settled_on(cond: When, os: System) -> (settled: Settled)
    ensures
        settled == spec_settled_on(cond, os),
    decreases cond,
{
    match cond {
        When::Os { system, is } => if same_system(system, os) == is {
            Settled::Always
        } else {
            Settled::Never
        },
        When::Atom(at) => Settled::When(When::Atom(at)),
        When::Not(inner) => match settled_on(*inner, os) {
            Settled::Always => Settled::Never,
            Settled::Never => Settled::Always,
            Settled::When(left) => Settled::When(When::Not(Box::new(left))),
            Settled::BesideArrow => Settled::BesideArrow,
        },
        When::And(left, right) => match (settled_on(*left, os), settled_on(*right, os)) {
            (Settled::BesideArrow, _) | (_, Settled::BesideArrow) => Settled::BesideArrow,
            (Settled::Never, _) | (_, Settled::Never) => Settled::Never,
            (Settled::Always, other) | (other, Settled::Always) => other,
            (Settled::When(l), Settled::When(r)) => Settled::When(
                When::And(Box::new(l), Box::new(r)),
            ),
        },
        When::Or(left, right) => match (settled_on(*left, os), settled_on(*right, os)) {
            (Settled::BesideArrow, _) | (_, Settled::BesideArrow) => Settled::BesideArrow,
            (Settled::Always, _) | (_, Settled::Always) => Settled::Always,
            (Settled::Never, other) | (other, Settled::Never) => other,
            (Settled::When(l), Settled::When(r)) => Settled::When(
                When::Or(Box::new(l), Box::new(r)),
            ),
        },
        When::Under(parent, child) => match (settled_on(*parent, os), settled_on(*child, os)) {
            (Settled::BesideArrow | Settled::Always, _)
            | (_, Settled::BesideArrow | Settled::Always) => Settled::BesideArrow,
            (Settled::Never, _) | (_, Settled::Never) => Settled::Never,
            (Settled::When(p), Settled::When(c)) => Settled::When(
                When::Under(Box::new(p), Box::new(c)),
            ),
        },
    }
}

/// Settles what a condition says of the operating system.
///
/// - KW-1: what is left holds at every depth of every stack exactly where
///   the condition does, `Always` and `Never` included.
/// - KW-2: what is left has no term about the system and no leaf the
///   condition had not. A condition without such a term comes back as it was.
/// - KW-3: `Always` and `Never` are given exactly when the system alone
///   decides the condition.
/// - KW-4: `BesideArrow` is given exactly when some `>` in the condition has
///   a side that some system alone decides to hold. The answer is the same
///   on every system, and it does not matter what stands beside the `>`: the
///   whole of `os=linux && (os=linux > Input)` is refused on macOS too.
/// - KW-6: the function has no precondition and never panics.
pub fn settle(cond: When, os: System) -> (settled: Settled)
    ensures
        settled == spec_settle(cond, os),
        // KW-4, KW-3. In terms of the condition's parts.
        settled is BesideArrow <==> spec_beside_arrow(cond, System::Linux) || spec_beside_arrow(
            cond,
            System::MacOs,
        ) || spec_beside_arrow(cond, System::Windows),
        !(settled is BesideArrow) ==> (settled is Always <==> spec_decided(cond, os, true)),
        !(settled is BesideArrow) ==> (settled is Never <==> spec_decided(cond, os, false)),
        // KW-2. What the caller converts back.
        settled matches Settled::When(left) ==> !spec_asks_system(left),
        settled matches Settled::When(left) ==> forall|at: usize| #[trigger]
            spec_has_leaf(left, at) ==> spec_has_leaf(cond, at),
{
    proof {
        lemma_settled_by_the_parts(cond, System::Linux);
        lemma_settled_by_the_parts(cond, System::MacOs);
        lemma_settled_by_the_parts(cond, System::Windows);
        if let Settled::When(left) = spec_settled_on(cond, os) {
            assert forall|at: usize| #[trigger] spec_has_leaf(left, at) implies spec_has_leaf(
                cond,
                at,
            ) by {
                lemma_leaves_are_the_conditions(cond, os, at);
            }
        }
    }
    let refused = matches!(verdict(&cond, System::Linux), Verdict::BesideArrow)
        || matches!(
        verdict(&cond, System::MacOs),
        Verdict::BesideArrow
    )
        || matches!(verdict(&cond, System::Windows), Verdict::BesideArrow);
    if refused {
        Settled::BesideArrow
    } else {
        settled_on(cond, os)
    }
}

/// Whether the `=` at a place stands alone.
fn is_lone(text: &[char], at: usize) -> (lone: bool)
    requires
        at < text@.len(),
    ensures
        lone == spec_lone(text@, at as int),
        lone ==> text@[at as int] == '=',
{
    text[at] == '=' && (at == 0 || (text[at - 1] != '=' && text[at - 1] != '!')) && (at + 1
        == text.len() || text[at + 1] != '=')
}

/// Makes `=` mean `==` in the text of a condition (D531), for GPUI's parser.
///
/// - KW-5: every `=` with no `=` beside it and no `!` before it is doubled,
///   and nothing else changes.
/// - KW-6: the function has no precondition and never panics.
pub fn double_equals(text: &[char]) -> (doubled: Vec<char>)
    ensures
        doubled@ == spec_doubled(text@, text@.len() as int),
        // KW-5. By places: each character moves by the lone `=` before it,
        // and a lone one is followed by its double.
        doubled@.len() == text@.len() + spec_lones(text@, text@.len() as int),
        forall|i: int|
            #![trigger text@[i]]
            0 <= i < text@.len() ==> {
                let to = i + spec_lones(text@, i);
                &&& 0 <= to < doubled@.len()
                &&& doubled@[to] == text@[i]
                &&& spec_lone(text@, i) ==> to + 1 < doubled@.len() && doubled@[to + 1] == '='
            },
{
    // What a lone `=` is speaks of the characters beside it, for which the
    // clause by places would be asked again, and so on.
    hide(spec_lone);
    let mut doubled: Vec<char> = Vec::with_capacity(text.len());
    let mut at = 0;
    while at < text.len()
        invariant
            at <= text@.len(),
            doubled@ == spec_doubled(text@, at as int),
        decreases text@.len() - at,
    {
        doubled.push(text[at]);
        if is_lone(text, at) {
            doubled.push('=');
        }
        at += 1;
    }
    proof {
        let n = text@.len() as int;
        lemma_doubled_shape(text@, n);
        assert forall|i: int| 0 <= i < n implies {
            let to = i + #[trigger] spec_lones(text@, i);
            &&& 0 <= to < doubled@.len()
            &&& doubled@[to] == text@[i]
            &&& spec_lone(text@, i) ==> to + 1 < doubled@.len() && doubled@[to + 1] == '='
        } by {
            lemma_doubled_by_places(text@, n, i);
        }
    }
    doubled
}

/// KW-2, KW-3, KW-4. What a condition comes to on one system, in terms of its
/// parts.
proof fn lemma_settled_by_the_parts(cond: When, os: System)
    ensures
        ({
            let settled = spec_settled_on(cond, os);
            &&& settled is BesideArrow <==> spec_beside_arrow(cond, os)
            &&& !(settled is BesideArrow) ==> (settled is Always <==> spec_decided(cond, os, true))
            &&& !(settled is BesideArrow) ==> (settled is Never <==> spec_decided(cond, os, false))
            &&& settled matches Settled::When(left) ==> !spec_asks_system(left)
            &&& !spec_asks_system(cond) ==> settled == Settled::When(cond)
        }),
    decreases cond,
{
    match cond {
        When::Os { .. } | When::Atom(_) => {},
        When::Not(inner) => lemma_settled_by_the_parts(*inner, os),
        When::And(left, right) | When::Or(left, right) | When::Under(left, right) => {
            lemma_settled_by_the_parts(*left, os);
            lemma_settled_by_the_parts(*right, os);
        },
    }
}

/// KW-2. A leaf of what is left is a leaf of the condition.
proof fn lemma_leaves_are_the_conditions(cond: When, os: System, at: usize)
    ensures
        spec_settled_on(cond, os) matches Settled::When(left) ==> (spec_has_leaf(left, at)
            ==> spec_has_leaf(cond, at)),
    decreases cond,
{
    match cond {
        When::Os { .. } | When::Atom(_) => {},
        When::Not(inner) => lemma_leaves_are_the_conditions(*inner, os, at),
        When::And(left, right) | When::Or(left, right) | When::Under(left, right) => {
            lemma_leaves_are_the_conditions(*left, os, at);
            lemma_leaves_are_the_conditions(*right, os, at);
        },
    }
}

/// KW-3. What is left of a condition has a leaf, and it is the condition's.
proof fn lemma_what_is_left_has_a_leaf(cond: When, os: System) -> (at: usize)
    requires
        spec_settled_on(cond, os) is When,
    ensures
        spec_has_leaf(cond, at),
    decreases cond,
{
    match cond {
        When::Os { .. } => 0,
        When::Atom(at) => at,
        When::Not(inner) => lemma_what_is_left_has_a_leaf(*inner, os),
        When::And(left, right) | When::Or(left, right) | When::Under(left, right) => {
            if spec_settled_on(*left, os) is When {
                lemma_what_is_left_has_a_leaf(*left, os)
            } else {
                lemma_what_is_left_has_a_leaf(*right, os)
            }
        },
    }
}

/// Whether what a condition comes to on `os` answers as the condition does
/// about one part of a stack, `any` system asked of what is left.
spec fn answers_alike(
    cond: When,
    os: System,
    any: System,
    contexts: Seq<Set<usize>>,
    all: Seq<Set<usize>>,
) -> bool {
    match spec_settled_on(cond, os) {
        Settled::When(left) => spec_holds(left, any, contexts, all) == spec_holds(
            cond,
            os,
            contexts,
            all,
        ),
        Settled::Always => spec_holds(cond, os, contexts, all) <==> contexts.len() > 0,
        Settled::Never => !spec_holds(cond, os, contexts, all),
        Settled::BesideArrow => true,
    }
}

/// KW-1. The induction over a condition: `!` asks about every beginning of
/// the whole stack, and `>` about every beginning and every end of the part.
proof fn lemma_answers_alike(
    cond: When,
    os: System,
    any: System,
    contexts: Seq<Set<usize>>,
    all: Seq<Set<usize>>,
)
    requires
        contexts.len() > 0 ==> all.len() > 0,
    ensures
        answers_alike(cond, os, any, contexts, all),
    decreases cond,
{
    match cond {
        When::Os { .. } | When::Atom(_) => {},
        When::Not(inner) => {
            assert forall|i: int| 0 <= i < all.len() implies answers_alike(
                *inner,
                os,
                any,
                #[trigger] all.take(i + 1),
                all,
            ) by {
                lemma_answers_alike(*inner, os, any, all.take(i + 1), all);
            }
            if all.len() > 0 {
                assert(all.take(0int + 1).len() == 1);
            }
        },
        When::And(left, right) | When::Or(left, right) => {
            lemma_answers_alike(*left, os, any, contexts, all);
            lemma_answers_alike(*right, os, any, contexts, all);
        },
        When::Under(parent, child) => {
            assert forall|i: int| 0 <= i < contexts.len() implies answers_alike(
                *parent,
                os,
                any,
                #[trigger] contexts.take(i + 1),
                all,
            ) by {
                lemma_answers_alike(*parent, os, any, contexts.take(i + 1), all);
            }
            assert forall|i: int| 0 <= i < contexts.len() implies answers_alike(
                *child,
                os,
                any,
                #[trigger] contexts.skip(i + 1),
                contexts.skip(i + 1),
            ) by {
                let inside = contexts.skip(i + 1);
                lemma_answers_alike(*child, os, any, inside, inside);
            }
        },
    }
}

/// KW-1. The deepest place at which a condition holds, from a depth down.
proof fn lemma_depths_alike(cond: When, os: System, stack: Seq<Set<usize>>, depth: int)
    requires
        depth <= stack.len(),
    ensures
        match spec_settle(cond, os) {
            Settled::When(left) => spec_depth(cond, os, stack, depth) == spec_depth(
                left,
                os,
                stack,
                depth,
            ),
            Settled::Always => depth > 0 ==> spec_depth(cond, os, stack, depth) == Some(depth),
            Settled::Never => spec_depth(cond, os, stack, depth) is None,
            Settled::BesideArrow => true,
        },
    decreases depth + 1,
{
    if depth >= 0 {
        lemma_answers_alike(cond, os, os, stack.take(depth), stack);
        lemma_depths_alike(cond, os, stack, depth - 1);
    }
}

/// KW-5. The doubled beginning of a text, up to `upto`: its length, its last
/// character, and that each `=` in it has what keeps it from being lone,
/// which may be the character that comes next.
proof fn lemma_doubled_shape(text: Seq<char>, upto: int)
    requires
        0 <= upto <= text.len(),
    ensures
        ({
            let doubled = spec_doubled(text, upto);
            &&& spec_lones(text, upto) >= 0
            &&& doubled.len() == upto + spec_lones(text, upto)
            &&& upto > 0 ==> doubled.len() > 0 && doubled.last() == text[upto - 1]
            &&& forall|k: int|
                0 <= k < doubled.len() && #[trigger] doubled[k] == '=' ==> {
                    ||| k > 0 && (doubled[k - 1] == '=' || doubled[k - 1] == '!')
                    ||| k + 1 < doubled.len() && doubled[k + 1] == '='
                    ||| k + 1 == doubled.len() && upto < text.len() && text[upto] == '='
                }
        }),
    decreases upto,
{
    if upto > 0 {
        lemma_doubled_shape(text, upto - 1);
    }
}

/// KW-5. Where a character of a text stands in the doubled text.
proof fn lemma_doubled_by_places(text: Seq<char>, upto: int, i: int)
    requires
        0 <= i < upto <= text.len(),
    ensures
        ({
            let doubled = spec_doubled(text, upto);
            let to = i + spec_lones(text, i);
            &&& 0 <= to < doubled.len()
            &&& doubled[to] == text[i]
            &&& spec_lone(text, i) ==> to + 1 < doubled.len() && doubled[to + 1] == '='
        }),
    decreases upto,
{
    lemma_doubled_shape(text, upto - 1);
    if i < upto - 1 {
        lemma_doubled_by_places(text, upto - 1, i);
    }
}

/// KW-5. A text without a lone `=` stays as it is.
proof fn lemma_nothing_to_double(text: Seq<char>, upto: int)
    requires
        0 <= upto <= text.len(),
        forall|k: int| !spec_lone(text, k),
    ensures
        spec_doubled(text, upto) =~= text.take(upto),
    decreases upto,
{
    if upto > 0 {
        lemma_nothing_to_double(text, upto - 1);
    }
}

/// KW-1. What is left after [`settle`] answers as the condition does,
/// wherever GPUI asks: about every beginning of every stack, none of it and
/// all of it included. `Always` holds wherever there is a context, and
/// `Never` nowhere.
pub proof fn lemma_kw1_what_is_left_answers_alike(
    cond: When,
    os: System,
    stack: Seq<Set<usize>>,
    depth: int,
)
    requires
        0 <= depth <= stack.len(),
    ensures
        match spec_settle(cond, os) {
            // The system is no longer asked, so any stands for it.
            Settled::When(left) => forall|any: System| #[trigger]
                spec_holds(left, any, stack.take(depth), stack) == spec_holds(
                    cond,
                    os,
                    stack.take(depth),
                    stack,
                ),
            Settled::Always => spec_holds(cond, os, stack.take(depth), stack) <==> depth > 0,
            Settled::Never => !spec_holds(cond, os, stack.take(depth), stack),
            Settled::BesideArrow => true,
        },
{
    let contexts = stack.take(depth);
    assert forall|any: System| #[trigger] answers_alike(cond, os, any, contexts, stack) by {
        lemma_answers_alike(cond, os, any, contexts, stack);
    }
    assert(answers_alike(cond, os, os, contexts, stack));
    if let Settled::When(left) = spec_settle(cond, os) {
        assert forall|any: System| #[trigger]
            spec_holds(left, any, contexts, stack) == spec_holds(cond, os, contexts, stack) by {
            assert(answers_alike(cond, os, any, contexts, stack));
        }
    }
}

/// KW-1. So a binding keeps its place among the others: the depth GPUI ranks
/// it by is the condition's. An `Always` ranks by the whole stack, as GPUI
/// ranks a binding without a condition, and a `Never` by none. GPUI matches
/// a binding without a condition on a stack of no contexts too, where no
/// condition holds.
pub proof fn lemma_kw1_the_depth_is_the_same(cond: When, os: System, stack: Seq<Set<usize>>)
    ensures
        ({
            let depth = spec_depth(cond, os, stack, stack.len() as int);
            match spec_settle(cond, os) {
                Settled::When(left) => depth == spec_depth(left, os, stack, stack.len() as int),
                Settled::Always => stack.len() > 0 ==> depth == Some(stack.len() as int),
                Settled::Never => depth is None,
                Settled::BesideArrow => true,
            }
        }),
{
    lemma_depths_alike(cond, os, stack, stack.len() as int);
}

/// KW-1, in values. The model answers as GPUI 0.3 does in the tests of its
/// `context.rs`, with 0 for `parent` (or `editor`), 1 for `child` (or
/// `workspace`) and 2 for any other name.
pub proof fn lemma_kw1_the_model_is_gpuis(os: System)
    ensures
        ({
            let a = set![0usize];
            let b = set![1usize];
            let c = set![2usize];
            let under = When::Under(Box::new(When::Atom(0)), Box::new(When::Atom(1)));
            let twice = When::Under(Box::new(When::Atom(1)), Box::new(When::Atom(1)));
            let not = When::Not(Box::new(When::Atom(0)));
            let not_and = When::And(Box::new(not), Box::new(When::Atom(1)));
            let not_under = When::Not(Box::new(under));
            let on = |cond: When, stack: Seq<Set<usize>>| spec_holds(cond, os, stack, stack);
            // `test_child_operator`.
            &&& on(under, seq![a, b])
            &&& on(under, seq![c, a, b])
            &&& !on(under, seq![c, b])
            &&& on(under, seq![a, c, b])
            &&& !on(under, seq![])
            &&& !on(under, seq![b])
            &&& !on(under, seq![a])
            &&& !on(twice, seq![b])
            &&& on(twice, seq![b, b])
            // `test_not_operator`.
            &&& on(not, seq![b])
            &&& !on(not, seq![a])
            &&& !on(not, seq![a, b])
            &&& !on(not, seq![b, a])
            &&& on(not_and, seq![b])
            &&& !on(not_and, seq![a, b])
            &&& on(not_under, seq![a])
            &&& on(not_under, seq![b])
            &&& !on(
                not_under,
                seq![a, b],
            )
            // `!` looks at the whole stack, also where it is asked about a
            // beginning of it: `!child > child` does not hold in a `child`,
            // as the stack has one.
            &&& !on(
                When::Under(Box::new(When::Not(Box::new(When::Atom(1)))), Box::new(When::Atom(1))),
                seq![a, b],
            )
            // The first `parent` decides, and what is inside it is asked as
            // a stack of its own, in which `!parent` sees no `parent`.
            &&& on(When::Under(Box::new(When::Atom(0)), Box::new(not)), seq![a, b])
            &&& !on(When::Under(Box::new(When::Atom(0)), Box::new(not)), seq![a, a, b])
        }),
{
    reveal_with_fuel(spec_holds, 5);
    let a = set![0usize];
    let b = set![1usize];
    let c = set![2usize];
    // The part of a stack `>` asks its left side about ends in a `parent` (or
    // a `child`), and what is inside it is the stack the examples say.
    assert(seq![a].take(0int + 1) =~= seq![a]);
    assert(seq![a, b].take(0int + 1).last() == a);
    assert(seq![a, b].take(1int + 1) =~= seq![a, b]);
    assert(seq![b, b].take(0int + 1).last() == b);
    assert(seq![b, a].take(1int + 1).last() == a);
    assert(seq![c, a, b].take(1int + 1).last() == a);
    assert(seq![a, c, b].take(0int + 1).last() == a);
    assert(seq![a, a, b].take(0int + 1).last() == a);
    assert(seq![a, a, b].skip(0int + 1) =~= seq![a, b]);
}

/// KW-2. A condition without a term about the system comes back as it was,
/// on every system.
pub proof fn lemma_kw2_nothing_about_the_system_changes_nothing(cond: When, os: System)
    requires
        !spec_asks_system(cond),
    ensures
        spec_settle(cond, os) == Settled::When(cond),
{
    lemma_settled_by_the_parts(cond, System::Linux);
    lemma_settled_by_the_parts(cond, System::MacOs);
    lemma_settled_by_the_parts(cond, System::Windows);
}

/// KW-3. A condition that speaks of nothing but the system, and refuses no
/// `>`, is settled whole: `Always` or `Never`.
pub proof fn lemma_kw3_the_system_alone_leaves_nothing(cond: When, os: System)
    requires
        forall|at: usize| !#[trigger] spec_has_leaf(cond, at),
    ensures
        !(spec_settle(cond, os) is When),
{
    if spec_settle(cond, os) is When {
        lemma_what_is_left_has_a_leaf(cond, os);
    }
}

/// KW-4. A file accepted on one system is accepted on all: the refusal does
/// not depend on where kyubi runs.
pub proof fn lemma_kw4_refused_on_every_system_or_on_none(cond: When, a: System, b: System)
    ensures
        spec_settle(cond, a) is BesideArrow <==> spec_settle(cond, b) is BesideArrow,
{
}

/// KW-3, KW-4, in values: the examples of ui-and-keyboard.md ("User keymap
/// files") and of D531, with 0 for `Timeline` (or `Workspace`) and 1 for
/// `Input`.
pub proof fn lemma_kw3_the_examples_of_the_design(os: System)
    ensures
        ({
            let term = |system: System, is: bool| When::Os { system, is };
            let timeline = When::Atom(0);
            let input = When::Atom(1);
            let and = |a: When, b: When| When::And(Box::new(a), Box::new(b));
            let or = |a: When, b: When| When::Or(Box::new(a), Box::new(b));
            let under = |a: When, b: When| When::Under(Box::new(a), Box::new(b));
            let not = |a: When| When::Not(Box::new(a));
            // `Workspace && os=macos`.
            let on_macos = and(timeline, term(System::MacOs, true));
            &&& spec_settle(on_macos, System::MacOs) == Settled::When(timeline)
            &&& spec_settle(on_macos, System::Linux) is Never
            &&& spec_settle(
                on_macos,
                System::Windows,
            ) is Never
            // `os != macos` and `!(os=macos)`.
            &&& spec_settle(term(System::MacOs, false), System::Linux) is Always
            &&& spec_settle(term(System::MacOs, false), System::MacOs) is Never
            &&& spec_settle(not(term(System::MacOs, true)), System::Windows) is Always
            &&& spec_settle(
                not(term(System::MacOs, true)),
                System::MacOs,
            ) is Never
            // `Timeline || os=windows`.
            &&& spec_settle(or(timeline, term(System::Windows, true)), System::Windows) is Always
            &&& spec_settle(or(timeline, term(System::Windows, true)), System::Linux)
                == Settled::When(timeline)
            // `!(Timeline && os=linux)`.
            &&& spec_settle(not(and(timeline, term(System::Linux, true))), System::Linux)
                == Settled::When(not(timeline))
            &&& spec_settle(
                not(and(timeline, term(System::Linux, true))),
                System::MacOs,
            ) is Always
            // `(Timeline && os=macos) > Input`.
            &&& spec_settle(under(on_macos, input), System::MacOs) == Settled::When(
                under(timeline, input),
            )
            &&& spec_settle(
                under(on_macos, input),
                System::Linux,
            ) is Never
            // The same on every system.
            // `os=macos > Input`, `Timeline > os=macos` and
            // `Timeline > !(os=macos)`.
            &&& spec_settle(under(term(System::MacOs, true), input), os) is BesideArrow
            &&& spec_settle(under(timeline, term(System::MacOs, true)), os) is BesideArrow
            &&& spec_settle(
                under(timeline, not(term(System::MacOs, true))),
                os,
            ) is BesideArrow
            // `(Timeline || os=linux) > Input`.
            &&& spec_settle(
                under(or(timeline, term(System::Linux, true)), input),
                os,
            ) is BesideArrow
            // `os=linux && (os=linux > Input)`: no system but Linux
            // would keep the `>`.
            &&& spec_settle(
                and(term(System::Linux, true), under(term(System::Linux, true), input)),
                os,
            ) is BesideArrow
            // `os=macos && (os=linux > Input)` and
            // `os=linux || (os=linux > Input)`: what the `>` is joined
            // to does not matter.
            &&& spec_settle(
                and(term(System::MacOs, true), under(term(System::Linux, true), input)),
                os,
            ) is BesideArrow
            &&& spec_settle(
                or(term(System::Linux, true), under(term(System::Linux, true), input)),
                os,
            ) is BesideArrow
            // `(os=linux && os=macos) > Input`: the side holds nowhere, so
            // nothing is refused and nothing is bound.
            &&& spec_settle(
                under(and(term(System::Linux, true), term(System::MacOs, true)), input),
                os,
            ) is Never
        }),
{
    reveal_with_fuel(spec_settled_on, 5);
}

/// KW-5. No lone `=` is left, so doubling again changes nothing.
pub proof fn lemma_kw5_once_is_enough(text: Seq<char>, at: int)
    ensures
        ({
            let doubled = spec_doubled(text, text.len() as int);
            &&& !spec_lone(doubled, at)
            &&& spec_doubled(doubled, doubled.len() as int) == doubled
        }),
{
    let doubled = spec_doubled(text, text.len() as int);
    lemma_doubled_shape(text, text.len() as int);
    lemma_nothing_to_double(doubled, doubled.len() as int);
}

/// KW-5, in values: `o=m`, `o==m`, `o!=m`, `o = m`, `=`, `===` and
/// `a=b=c`.
pub proof fn lemma_kw5_by_example()
    ensures
        ({
            let of = |text: Seq<char>| spec_doubled(text, text.len() as int);
            &&& of(seq!['o', '=', 'm']) == seq!['o', '=', '=', 'm']
            &&& of(seq!['o', '=', '=', 'm']) == seq!['o', '=', '=', 'm']
            &&& of(seq!['o', '!', '=', 'm']) == seq!['o', '!', '=', 'm']
            &&& of(seq!['o', ' ', '=', ' ', 'm']) == seq!['o', ' ', '=', '=', ' ', 'm']
            &&& of(seq!['=']) == seq!['=', '=']
            &&& of(seq!['=', '=', '=']) == seq!['=', '=', '=']
            &&& of(seq!['a', '=', 'b', '=', 'c']) == seq!['a', '=', '=', 'b', '=', '=', 'c']
            &&& of(seq!['T', '>', 'I']) == seq!['T', '>', 'I']
        }),
{
    reveal_with_fuel(spec_doubled, 6);
}

} // verus!
