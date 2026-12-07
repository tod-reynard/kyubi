// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Keymap conflict findings: what the conflict checker reports of a keymap,
//! and how severe each finding is.
//!
//! Properties KT-12 to KT-18 of component 15 of
//! [verification.md](../../../../docs/verification.md), from the table under
//! [Conflict detection](../../../../docs/ui-and-keyboard.md#conflict-detection).
//! Two predicates cannot be compared by reading them, so the checker asks
//! GPUI's matcher about the key-context stacks kyubi's views produce. For
//! each stack and each keystroke sequence of the keymap, as GPUI parsed it,
//! the shell converts the matcher's answer to a [`Probe`]: the bindings that
//! match, in the matcher's order, with the depth each matches at; whether
//! the sequence is also the start of a longer binding; and what the shell
//! knows of the stack and the sequence. [`conflict_findings`] classifies
//! the probes (D15).
//!
//! Two spellings of one keystroke are one sequence to the matcher, and two
//! predicates that match one panel match one stack, so both meet in one
//! probe, where comparing bindings as text (RG-11) does not see them.
//!
//! What the loader finds of one entry by itself (an unknown action, a
//! deprecated name, a chord the operating system reserves) is not read
//! from probes: [`finding_severity`] gives those findings their severity.
use vstd::prelude::*;

verus! {

/// KT-12. The severity of a finding of a kind, for the keymap it is a
/// finding of: the table of ui-and-keyboard.md, its first column for what
/// kyubi ships and its second for the user's file. `None` where the table
/// has no entry: only a binding of the user's overrides a default.
pub closed spec fn spec_finding_severity(kind: FindingKind, owner: Owner) -> Option<Severity> {
    match (kind, owner) {
        (FindingKind::Override, Owner::Shipped) => None,
        (FindingKind::Override, Owner::User) => Some(Severity::Info),
        (FindingKind::Unhandled, _) => Some(Severity::Warning),
        (FindingKind::UnknownAction, _) => Some(Severity::Error),
        (_, Owner::Shipped) => Some(Severity::Error),
        (_, Owner::User) => Some(Severity::Warning),
    }
}

/// The layer of the binding at a place of the keymap, and `None` for a
/// place the keymap does not hold.
pub closed spec fn spec_layer(bindings: Seq<BindingSeen>, place: usize) -> Option<Layer> {
    if place < bindings.len() {
        Some(bindings[place as int].layer)
    } else {
        None
    }
}

/// KT-13. Whose a binding is: what kyubi ships, for a default and for a
/// feature module's binding; the user's, for one of the user's file; and
/// nobody's, for a binding of the component library and for a place the
/// keymap does not hold. A binding that is nobody's makes no finding.
pub closed spec fn spec_owner(bindings: Seq<BindingSeen>, place: usize) -> Option<Owner> {
    match spec_layer(bindings, place) {
        Some(Layer::Defaults) | Some(Layer::Module) => Some(Owner::Shipped),
        Some(Layer::User) => Some(Owner::User),
        _ => None,
    }
}

/// KT-13. Whether two bindings that match one sequence in one stack clash:
/// they are of one owner, match at one depth, and have different actions.
pub closed spec fn spec_clashes(bindings: Seq<BindingSeen>, one: Match, other: Match) -> bool {
    &&& spec_owner(bindings, one.binding) is Some
    &&& spec_owner(bindings, one.binding) == spec_owner(bindings, other.binding)
    &&& one.depth == other.depth
    &&& bindings[one.binding as int].action != bindings[other.binding as int].action
}

/// KT-13. The first place from `from` on, before `at`, whose match clashes
/// with the match at `at`.
pub closed spec fn spec_clash_with(
    bindings: Seq<BindingSeen>,
    matched: Seq<Match>,
    at: int,
    from: int,
) -> Option<int>
    decreases at - from,
{
    if from < 0 || from >= at || at >= matched.len() {
        None
    } else if spec_clashes(bindings, matched[from], matched[at]) {
        Some(from)
    } else {
        spec_clash_with(bindings, matched, at, from + 1)
    }
}

/// KT-14. Whether the match at `at` is overridden by the first match: it
/// is a binding of the keymap that is not the user's, with another action
/// than the first match's.
pub closed spec fn spec_overridden(
    bindings: Seq<BindingSeen>,
    matched: Seq<Match>,
    at: int,
) -> bool {
    &&& 1 <= at < matched.len()
    &&& spec_layer(bindings, matched[at].binding) matches Some(layer) && !(layer is User)
    &&& bindings[matched[at].binding as int].action != bindings[matched[0].binding as int].action
}

/// KT-14. The first place from `from` on whose match the first match
/// overrides.
pub closed spec fn spec_override_of(
    bindings: Seq<BindingSeen>,
    matched: Seq<Match>,
    from: int,
) -> Option<int>
    decreases matched.len() - from,
{
    if from < 1 || from >= matched.len() {
        None
    } else if spec_overridden(bindings, matched, from) {
        Some(from)
    } else {
        spec_override_of(bindings, matched, from + 1)
    }
}

/// KT-15. Whether one of the first `upto` matches is a binding of `owner`.
pub closed spec fn spec_match_owned(
    bindings: Seq<BindingSeen>,
    matched: Seq<Match>,
    owner: Owner,
    upto: int,
) -> bool
    decreases upto,
{
    if upto <= 0 || upto > matched.len() {
        false
    } else {
        spec_owner(bindings, matched[upto - 1].binding) == Some(owner) || spec_match_owned(
            bindings,
            matched,
            owner,
            upto - 1,
        )
    }
}

/// KT-15. Whether one of the first `upto` longer bindings is a binding of
/// `owner`.
pub closed spec fn spec_longer_owned(
    bindings: Seq<BindingSeen>,
    longer: Seq<usize>,
    owner: Owner,
    upto: int,
) -> bool
    decreases upto,
{
    if upto <= 0 || upto > longer.len() {
        false
    } else {
        spec_owner(bindings, longer[upto - 1]) == Some(owner) || spec_longer_owned(
            bindings,
            longer,
            owner,
            upto - 1,
        )
    }
}

/// KT-15. Whose the ambiguity of a probe is: the user's when a binding of
/// the user's is among the matches or the longer bindings, otherwise that
/// of what kyubi ships when one of its bindings is among them, and
/// nobody's when all are the component library's.
pub closed spec fn spec_ambiguity_owner(bindings: Seq<BindingSeen>, probe: Probe) -> Option<Owner> {
    let matched = probe.matched@;
    let longer = probe.longer@;
    if spec_match_owned(bindings, matched, Owner::User, matched.len() as int) || spec_longer_owned(
        bindings,
        longer,
        Owner::User,
        longer.len() as int,
    ) {
        Some(Owner::User)
    } else if spec_match_owned(bindings, matched, Owner::Shipped, matched.len() as int)
        || spec_longer_owned(bindings, longer, Owner::Shipped, longer.len() as int) {
        Some(Owner::Shipped)
    } else {
        None
    }
}

/// KT-17. Whether one of the first `upto` matches is the binding at `place`
/// with a view that handles its action.
pub closed spec fn spec_handled_in(matched: Seq<Match>, place: usize, upto: int) -> bool
    decreases upto,
{
    if upto <= 0 || upto > matched.len() {
        false
    } else {
        (matched[upto - 1].binding == place && matched[upto - 1].handled) || spec_handled_in(
            matched,
            place,
            upto - 1,
        )
    }
}

/// KT-17. Whether the binding at `place` matches in one of the first `upto`
/// probes with a view that handles its action.
pub closed spec fn spec_handled(probes: Seq<Probe>, place: usize, upto: int) -> bool
    decreases upto,
{
    if upto <= 0 || upto > probes.len() {
        false
    } else {
        spec_handled_in(probes[upto - 1].matched@, place, probes[upto - 1].matched@.len() as int)
            || spec_handled(probes, place, upto - 1)
    }
}

/// KT-13. The clash at a site: the match at `at` of a probe clashes with a
/// match before it. The finding is of that match's owner and names the
/// first match it clashes with.
pub closed spec fn spec_clash_at(
    bindings: Seq<BindingSeen>,
    probe: Probe,
    number: int,
    at: int,
) -> Option<Finding> {
    let matched = probe.matched@;
    if 0 <= at < matched.len() {
        match (
            spec_owner(bindings, matched[at].binding),
            spec_clash_with(bindings, matched, at, 0),
        ) {
            (Some(owner), Some(with)) => Some(
                Finding {
                    kind: FindingKind::Clash,
                    owner,
                    probe: Some(number as usize),
                    binding: matched[at].binding,
                    other: Some(matched[with].binding),
                },
            ),
            _ => None,
        }
    } else {
        None
    }
}

/// KT-14. The override at a probe: its first match is a binding of the
/// user's, and a later match is overridden by it. The finding is the
/// user's and names the first match overridden.
pub closed spec fn spec_override_at(
    bindings: Seq<BindingSeen>,
    probe: Probe,
    number: int,
) -> Option<Finding> {
    let matched = probe.matched@;
    if matched.len() > 0 && spec_layer(bindings, matched[0].binding) == Some(Layer::User) {
        match spec_override_of(bindings, matched, 1) {
            Some(at) => Some(
                Finding {
                    kind: FindingKind::Override,
                    owner: Owner::User,
                    probe: Some(number as usize),
                    binding: matched[0].binding,
                    other: Some(matched[at].binding),
                },
            ),
            None => None,
        }
    } else {
        None
    }
}

/// KT-15. The ambiguity at a probe: its sequence is complete, since a
/// binding of the keymap matches it, and it is also the start of a longer
/// binding, as the matcher says. The finding names the first match and,
/// where the shell gave one that the keymap holds, the first longer
/// binding.
pub closed spec fn spec_ambiguous_at(
    bindings: Seq<BindingSeen>,
    probe: Probe,
    number: int,
) -> Option<Finding> {
    let matched = probe.matched@;
    let longer = probe.longer@;
    if probe.pending && matched.len() > 0 && spec_layer(bindings, matched[0].binding) is Some {
        match spec_ambiguity_owner(bindings, probe) {
            Some(owner) => Some(
                Finding {
                    kind: FindingKind::Ambiguous,
                    owner,
                    probe: Some(number as usize),
                    binding: matched[0].binding,
                    other: if longer.len() > 0 && spec_layer(bindings, longer[0]) is Some {
                        Some(longer[0])
                    } else {
                        None
                    },
                },
            ),
            None => None,
        }
    } else {
        None
    }
}

/// KT-16. The finding of a binding that is reachable in a text input: the
/// stack holds `Input`, the sequence starts with a printable keystroke (for
/// [`FindingKind::PrintableInText`]) or has two keystrokes or more (for
/// [`FindingKind::SequenceInText`]), and the match at `at` is somebody's.
pub closed spec fn spec_in_text_at(
    bindings: Seq<BindingSeen>,
    probe: Probe,
    number: int,
    kind: FindingKind,
    at: int,
) -> Option<Finding> {
    let matched = probe.matched@;
    let applies = match kind {
        FindingKind::PrintableInText => probe.in_text && probe.printable_first,
        FindingKind::SequenceInText => probe.in_text && probe.strokes >= 2,
        _ => false,
    };
    if applies && 0 <= at < matched.len() {
        match spec_owner(bindings, matched[at].binding) {
            Some(owner) => Some(
                Finding {
                    kind,
                    owner,
                    probe: Some(number as usize),
                    binding: matched[at].binding,
                    other: None,
                },
            ),
            None => None,
        }
    } else {
        None
    }
}

/// KT-17. The finding of a binding no view handles: the binding at `place`
/// is somebody's, and in no probe does it match with a view that handles
/// its action. A binding that matches in no probe at all is one.
pub closed spec fn spec_unhandled_at(
    bindings: Seq<BindingSeen>,
    probes: Seq<Probe>,
    place: int,
) -> Option<Finding> {
    if 0 <= place < bindings.len() && !spec_handled(probes, place as usize, probes.len() as int) {
        match spec_owner(bindings, place as usize) {
            Some(owner) => Some(
                Finding {
                    kind: FindingKind::Unhandled,
                    owner,
                    probe: None,
                    binding: place as usize,
                    other: None,
                },
            ),
            None => None,
        }
    } else {
        None
    }
}

/// KT-18. The finding at a site, if there is one. A site is a kind with a
/// probe and a place: for a clash and for a binding in a text input the
/// place of a match of the probe; for an override and an ambiguity the
/// probe alone, with place 0; for a binding no view handles the place of
/// the binding in the keymap, with probe 0. No other site has a finding.
pub closed spec fn spec_finding_at(
    bindings: Seq<BindingSeen>,
    probes: Seq<Probe>,
    site: Site,
) -> Option<Finding> {
    if site.kind is Unhandled {
        if site.probe == 0 {
            spec_unhandled_at(bindings, probes, site.at)
        } else {
            None
        }
    } else if 0 <= site.probe < probes.len() {
        let probe = probes[site.probe];
        match site.kind {
            FindingKind::Clash => spec_clash_at(bindings, probe, site.probe, site.at),
            FindingKind::Override => if site.at == 0 {
                spec_override_at(bindings, probe, site.probe)
            } else {
                None
            },
            FindingKind::Ambiguous => if site.at == 0 {
                spec_ambiguous_at(bindings, probe, site.probe)
            } else {
                None
            },
            FindingKind::PrintableInText | FindingKind::SequenceInText => spec_in_text_at(
                bindings,
                probe,
                site.probe,
                site.kind,
                site.at,
            ),
            _ => None,
        }
    } else {
        None
    }
}

/// KT-18. The findings at the sites of one kind and probe with a place
/// below `upto`, in the order of the places.
pub closed spec fn spec_site_findings(
    bindings: Seq<BindingSeen>,
    probes: Seq<Probe>,
    kind: FindingKind,
    probe: int,
    upto: int,
) -> Seq<Finding>
    decreases upto,
{
    if upto <= 0 {
        Seq::empty()
    } else {
        let before = spec_site_findings(bindings, probes, kind, probe, upto - 1);
        match spec_finding_at(bindings, probes, Site { kind, probe, at: upto - 1 }) {
            Some(finding) => before.push(finding),
            None => before,
        }
    }
}

/// KT-18. The findings of one probe: its clashes by the place of the match,
/// then its override, then its ambiguity, then its matches that are
/// reachable in text by a printable first keystroke, then those reachable
/// in text by a sequence.
pub closed spec fn spec_probe_findings(
    bindings: Seq<BindingSeen>,
    probes: Seq<Probe>,
    probe: int,
) -> Seq<Finding> {
    let matches = if 0 <= probe < probes.len() {
        probes[probe].matched@.len() as int
    } else {
        0
    };
    spec_site_findings(bindings, probes, FindingKind::Clash, probe, matches) + spec_site_findings(
        bindings,
        probes,
        FindingKind::Override,
        probe,
        1,
    ) + spec_site_findings(bindings, probes, FindingKind::Ambiguous, probe, 1) + spec_site_findings(
        bindings,
        probes,
        FindingKind::PrintableInText,
        probe,
        matches,
    ) + spec_site_findings(bindings, probes, FindingKind::SequenceInText, probe, matches)
}

/// The findings of one probe before those of the sequence kind: its
/// clashes, its override, its ambiguity and its printable kind.
closed spec fn spec_probe_head(bindings: Seq<BindingSeen>, probes: Seq<Probe>, probe: int) -> Seq<
    Finding,
> {
    let matches = if 0 <= probe < probes.len() {
        probes[probe].matched@.len() as int
    } else {
        0
    };
    spec_site_findings(bindings, probes, FindingKind::Clash, probe, matches) + spec_site_findings(
        bindings,
        probes,
        FindingKind::Override,
        probe,
        1,
    ) + spec_site_findings(bindings, probes, FindingKind::Ambiguous, probe, 1) + spec_site_findings(
        bindings,
        probes,
        FindingKind::PrintableInText,
        probe,
        matches,
    )
}

/// KT-18. The findings of the first `upto` probes, probe by probe.
pub closed spec fn spec_probes_findings(
    bindings: Seq<BindingSeen>,
    probes: Seq<Probe>,
    upto: int,
) -> Seq<Finding>
    decreases upto,
{
    if upto <= 0 {
        Seq::empty()
    } else {
        spec_probes_findings(bindings, probes, upto - 1) + spec_probe_findings(
            bindings,
            probes,
            upto - 1,
        )
    }
}

/// KT-18. The findings of a keymap: those of its probes in the probes'
/// order, then the bindings no view handles in the keymap's order.
pub closed spec fn spec_conflict_findings(bindings: Seq<BindingSeen>, probes: Seq<Probe>) -> Seq<
    Finding,
> {
    spec_probes_findings(bindings, probes, probes.len() as int) + spec_site_findings(
        bindings,
        probes,
        FindingKind::Unhandled,
        0,
        bindings.len() as int,
    )
}

/// Where a finding can be: a kind with a probe and a place (KT-18).
pub ghost struct Site {
    /// The kind of finding.
    pub kind: FindingKind,
    /// The place of the probe among the probes.
    pub probe: int,
    /// The place of the match in the probe, or of the binding in the
    /// keymap.
    pub at: int,
}

/// The layer a binding of the keymap comes from, in the order the layers
/// are bound in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// The component library's own bindings, as they stood after its
    /// `init`.
    Components,
    /// Kyubi's default keymap.
    Defaults,
    /// A feature module's fragment.
    Module,
    /// The user's keymap file, a profile's included.
    User,
}

/// Whose a finding is: the column of the design's table it is read in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// What kyubi ships: the defaults and the feature modules.
    Shipped,
    /// The user's keymap file.
    User,
}

/// How severe a finding is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// Worth knowing.
    Info,
    /// Likely a mistake.
    Warning,
    /// Not to ship: the test of the shipped keymap fails on it.
    Error,
}

/// The kinds of finding, the rows of the design's table.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FindingKind {
    /// Two bindings of one owner for the same keys in the same stack, at
    /// the same depth, with different actions.
    Clash,
    /// A binding of the user's that wins over a binding that is not.
    Override,
    /// A sequence that is both complete and the start of a longer binding,
    /// which arms the one-second timeout.
    Ambiguous,
    /// A binding whose first keystroke is printable, reachable in a stack
    /// that holds `Input`.
    PrintableInText,
    /// A binding of two keystrokes or more, reachable in a stack that holds
    /// `Input`.
    SequenceInText,
    /// An unknown action, or arguments the action's schema refuses. The
    /// loader finds it.
    UnknownAction,
    /// A deprecated action name. The loader finds it.
    Deprecated,
    /// A chord the operating system reserves. The loader finds it.
    Reserved,
    /// A binding that no view handles in any stack it matches in.
    Unhandled,
}

/// A binding of the keymap, as the checker reads it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct BindingSeen {
    /// The layer it comes from.
    pub layer: Layer,
    /// The shell's number for its action with its arguments: two bindings
    /// have one number exactly when their actions are equal.
    pub action: u64,
}

/// One binding that matches a probe's sequence in its stack.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Match {
    /// The binding's place in the keymap.
    pub binding: usize,
    /// The depth in the stack at which the binding's predicate matches.
    pub depth: usize,
    /// Whether a view that produces the stack handles the binding's action
    /// there.
    pub handled: bool,
}

/// What the matcher says of one keystroke sequence in one key-context
/// stack, with what the shell knows of the two.
pub struct Probe {
    /// Whether the stack holds `Input`.
    pub in_text: bool,
    /// Whether the sequence's first keystroke is a printable key without
    /// `ctrl`, `alt` or `cmd`.
    pub printable_first: bool,
    /// How many keystrokes the sequence has.
    pub strokes: usize,
    /// The bindings that match the sequence in the stack, in the matcher's
    /// order: the one that wins first.
    pub matched: Vec<Match>,
    /// Whether the sequence is also the start of a longer binding, as the
    /// matcher says.
    pub pending: bool,
    /// The places of the longer bindings the sequence starts, where the
    /// shell knows them.
    pub longer: Vec<usize>,
}

/// One finding of the conflict checker.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Finding {
    /// The kind.
    pub kind: FindingKind,
    /// Whose it is; [`finding_severity`] gives its severity.
    pub owner: Owner,
    /// The place of the probe it was found in, and `None` for a finding
    /// that is not about one probe.
    pub probe: Option<usize>,
    /// The place in the keymap of the binding it is shown on.
    pub binding: usize,
    /// The place of the other binding that takes part, where one does.
    pub other: Option<usize>,
}

/// Decides the severity of a finding of a kind, for the keymap it is a
/// finding of. The loader asks it for what it finds of one entry, and the
/// views for each [`Finding`].
///
/// - KT-12: the answer is the design's table: an error for what kyubi
///   ships and a warning for the user's file, except that an unknown action
///   is an error for both, a binding no view handles a warning for both,
///   and an override an information for the user's file and nothing for
///   what kyubi ships.
/// - KT-8: the function has no precondition and never panics.
pub fn finding_severity(kind: FindingKind, owner: Owner) -> (severity: Option<Severity>)
    ensures
        severity == spec_finding_severity(kind, owner),
        // KT-12. Only an override of what kyubi ships has no severity.
        severity is None <==> kind is Override && owner is Shipped,
{
    match (kind, owner) {
        (FindingKind::Override, Owner::Shipped) => None,
        (FindingKind::Override, Owner::User) => Some(Severity::Info),
        (FindingKind::Unhandled, _) => Some(Severity::Warning),
        (FindingKind::UnknownAction, _) | (_, Owner::Shipped) => Some(Severity::Error),
        (_, Owner::User) => Some(Severity::Warning),
    }
}

/// The layer of the binding at a place of the keymap.
fn layer_of(bindings: &[BindingSeen], place: usize) -> (layer: Option<Layer>)
    ensures
        layer == spec_layer(bindings@, place),
{
    if place < bindings.len() {
        Some(bindings[place].layer)
    } else {
        None
    }
}

/// Whose the binding at a place of the keymap is.
fn owner_of(bindings: &[BindingSeen], place: usize) -> (owner: Option<Owner>)
    ensures
        owner == spec_owner(bindings@, place),
{
    match layer_of(bindings, place) {
        Some(Layer::Defaults | Layer::Module) => Some(Owner::Shipped),
        Some(Layer::User) => Some(Owner::User),
        _ => None,
    }
}

/// Whether two matches clash.
fn clashes(bindings: &[BindingSeen], one: Match, other: Match) -> (clash: bool)
    ensures
        clash == spec_clashes(bindings@, one, other),
{
    match (owner_of(bindings, one.binding), owner_of(bindings, other.binding)) {
        (Some(mine), Some(theirs)) => owners_equal(mine, theirs) && one.depth == other.depth
            && bindings[one.binding].action != bindings[other.binding].action,
        _ => false,
    }
}

/// Whether two owners are the same.
fn owners_equal(one: Owner, other: Owner) -> (same: bool)
    ensures
        same == (one == other),
{
    matches!((one, other), (Owner::Shipped, Owner::Shipped) | (Owner::User, Owner::User))
}

/// The first place before `at` whose match clashes with the match at `at`.
fn first_clash(bindings: &[BindingSeen], matched: &[Match], at: usize) -> (with: Option<usize>)
    requires
        at < matched@.len(),
    ensures
        with matches Some(place) ==> spec_clash_with(bindings@, matched@, at as int, 0) == Some(
            place as int,
        ),
        with is None ==> spec_clash_with(bindings@, matched@, at as int, 0) is None,
{
    let mut with: usize = 0;
    while with < at
        invariant
            with <= at,
            at < matched@.len(),
            spec_clash_with(bindings@, matched@, at as int, with as int) == spec_clash_with(
                bindings@,
                matched@,
                at as int,
                0,
            ),
        decreases at - with,
    {
        if clashes(bindings, matched[with], matched[at]) {
            return Some(with);
        }
        with += 1;
    }
    None
}

/// The clash at a site of a probe.
fn clash_at(bindings: &[BindingSeen], probe: &Probe, number: usize, at: usize) -> (finding: Option<
    Finding,
>)
    ensures
        finding == spec_clash_at(bindings@, *probe, number as int, at as int),
{
    let matched = probe.matched.as_slice();
    if at >= matched.len() {
        return None;
    }
    proof {
        lemma_clash_with(bindings@, matched@, at as int, 0);
    }
    match (owner_of(bindings, matched[at].binding), first_clash(bindings, matched, at)) {
        (Some(owner), Some(with)) => Some(
            Finding {
                kind: FindingKind::Clash,
                owner,
                probe: Some(number),
                binding: matched[at].binding,
                other: Some(matched[with].binding),
            },
        ),
        _ => None,
    }
}

/// The override at a probe.
fn override_at(bindings: &[BindingSeen], probe: &Probe, number: usize) -> (finding: Option<Finding>)
    ensures
        finding == spec_override_at(bindings@, *probe, number as int),
{
    let matched = probe.matched.as_slice();
    if matched.is_empty() {
        return None;
    }
    let first = matched[0].binding;
    if !matches!(layer_of(bindings, first), Some(Layer::User)) {
        return None;
    }
    let mut at: usize = 1;
    while at < matched.len()
        invariant
            matched@ == probe.matched@,
            1 <= at <= matched@.len(),
            first == matched@[0].binding,
            first < bindings@.len(),
            spec_layer(bindings@, first) == Some(Layer::User),
            spec_override_of(bindings@, matched@, at as int) == spec_override_of(
                bindings@,
                matched@,
                1,
            ),
        decreases matched.len() - at,
    {
        let other = matched[at].binding;
        let overridden = match layer_of(bindings, other) {
            Some(Layer::User) | None => false,
            Some(_) => bindings[other].action != bindings[first].action,
        };
        if overridden {
            return Some(
                Finding {
                    kind: FindingKind::Override,
                    owner: Owner::User,
                    probe: Some(number),
                    binding: first,
                    other: Some(other),
                },
            );
        }
        at += 1;
    }
    None
}

/// Whether the binding at a place of the keymap is `owner`'s.
fn owned_by(bindings: &[BindingSeen], place: usize, owner: Owner) -> (owned: bool)
    ensures
        owned == (spec_owner(bindings@, place) == Some(owner)),
{
    match owner_of(bindings, place) {
        Some(theirs) => owners_equal(theirs, owner),
        None => false,
    }
}

/// Whether a binding of `owner` is among a probe's matches.
fn match_owned(bindings: &[BindingSeen], matched: &[Match], owner: Owner) -> (owned: bool)
    ensures
        owned == spec_match_owned(bindings@, matched@, owner, matched@.len() as int),
{
    let mut at: usize = 0;
    let mut owned = false;
    while at < matched.len()
        invariant
            at <= matched@.len(),
            owned == spec_match_owned(bindings@, matched@, owner, at as int),
        decreases matched.len() - at,
    {
        if owned_by(bindings, matched[at].binding, owner) {
            owned = true;
        }
        at += 1;
    }
    owned
}

/// Whether a binding of `owner` is among a probe's longer bindings.
fn longer_owned(bindings: &[BindingSeen], longer: &[usize], owner: Owner) -> (owned: bool)
    ensures
        owned == spec_longer_owned(bindings@, longer@, owner, longer@.len() as int),
{
    let mut at: usize = 0;
    let mut owned = false;
    while at < longer.len()
        invariant
            at <= longer@.len(),
            owned == spec_longer_owned(bindings@, longer@, owner, at as int),
        decreases longer.len() - at,
    {
        if owned_by(bindings, longer[at], owner) {
            owned = true;
        }
        at += 1;
    }
    owned
}

/// The ambiguity at a probe.
fn ambiguous_at(bindings: &[BindingSeen], probe: &Probe, number: usize) -> (finding: Option<
    Finding,
>)
    ensures
        finding == spec_ambiguous_at(bindings@, *probe, number as int),
{
    let matched = probe.matched.as_slice();
    let longer = probe.longer.as_slice();
    if !probe.pending || matched.is_empty() || layer_of(bindings, matched[0].binding).is_none() {
        return None;
    }
    let owner = if match_owned(bindings, matched, Owner::User) || longer_owned(
        bindings,
        longer,
        Owner::User,
    ) {
        Owner::User
    } else if match_owned(bindings, matched, Owner::Shipped) || longer_owned(
        bindings,
        longer,
        Owner::Shipped,
    ) {
        Owner::Shipped
    } else {
        return None;
    };
    let other = if !longer.is_empty() && layer_of(bindings, longer[0]).is_some() {
        Some(longer[0])
    } else {
        None
    };
    Some(
        Finding {
            kind: FindingKind::Ambiguous,
            owner,
            probe: Some(number),
            binding: matched[0].binding,
            other,
        },
    )
}

/// The finding of a match that is reachable in a text input, of a kind.
fn in_text_at(
    bindings: &[BindingSeen],
    probe: &Probe,
    number: usize,
    kind: FindingKind,
    at: usize,
) -> (finding: Option<Finding>)
    ensures
        finding == spec_in_text_at(bindings@, *probe, number as int, kind, at as int),
{
    let matched = probe.matched.as_slice();
    let applies = match kind {
        FindingKind::PrintableInText => probe.in_text && probe.printable_first,
        FindingKind::SequenceInText => probe.in_text && probe.strokes >= 2,
        _ => false,
    };
    if !applies || at >= matched.len() {
        return None;
    }
    if let Some(owner) = owner_of(bindings, matched[at].binding) {
        return Some(
            Finding { kind, owner, probe: Some(number), binding: matched[at].binding, other: None },
        );
    }
    None
}

/// Whether the binding at `place` matches in some probe with a view that
/// handles its action.
fn handled(probes: &[Probe], place: usize) -> (found: bool)
    ensures
        found == spec_handled(probes@, place, probes@.len() as int),
{
    let mut number: usize = 0;
    let mut found = false;
    while number < probes.len()
        invariant
            number <= probes@.len(),
            found == spec_handled(probes@, place, number as int),
        decreases probes.len() - number,
    {
        let matched = probes[number].matched.as_slice();
        let mut at: usize = 0;
        while at < matched.len()
            invariant
                number < probes@.len(),
                matched@ == probes@[number as int].matched@,
                at <= matched@.len(),
                found == (spec_handled(probes@, place, number as int) || spec_handled_in(
                    matched@,
                    place,
                    at as int,
                )),
            decreases matched.len() - at,
        {
            if matched[at].binding == place && matched[at].handled {
                found = true;
            }
            at += 1;
        }
        number += 1;
    }
    found
}

/// The finding of a binding no view handles.
fn unhandled_at(bindings: &[BindingSeen], probes: &[Probe], place: usize) -> (finding: Option<
    Finding,
>)
    ensures
        finding == spec_unhandled_at(bindings@, probes@, place as int),
{
    if place >= bindings.len() || handled(probes, place) {
        return None;
    }
    if let Some(owner) = owner_of(bindings, place) {
        return Some(
            Finding {
                kind: FindingKind::Unhandled,
                owner,
                probe: None,
                binding: place,
                other: None,
            },
        );
    }
    None
}

/// Adds the findings of one probe.
fn probe_findings(
    bindings: &[BindingSeen],
    probes: &[Probe],
    number: usize,
    found: &mut Vec<Finding>,
)
    requires
        number < probes@.len(),
    ensures
        final(found)@ == old(found)@ + spec_probe_findings(bindings@, probes@, number as int),
{
    let ghost start = found@;
    let probe = &probes[number];
    let matches = probe.matched.len();
    let mut at: usize = 0;
    while at < matches
        invariant
            number < probes@.len(),
            *probe == probes@[number as int],
            matches == probe.matched@.len(),
            at <= matches,
            found@ == start + spec_site_findings(
                bindings@,
                probes@,
                FindingKind::Clash,
                number as int,
                at as int,
            ),
        decreases matches - at,
    {
        if let Some(finding) = clash_at(bindings, probe, number, at) {
            found.push(finding);
        }
        at += 1;
    }
    let ghost clashes = found@;
    proof {
        lemma_one_site(bindings@, probes@, FindingKind::Override, number as int);
    }
    if let Some(finding) = override_at(bindings, probe, number) {
        found.push(finding);
    }
    proof {
        assert(found@ =~= clashes + spec_site_findings(
            bindings@,
            probes@,
            FindingKind::Override,
            number as int,
            1,
        ));
    }
    let ghost overrides = found@;
    proof {
        lemma_one_site(bindings@, probes@, FindingKind::Ambiguous, number as int);
    }
    if let Some(finding) = ambiguous_at(bindings, probe, number) {
        found.push(finding);
    }
    proof {
        assert(found@ =~= overrides + spec_site_findings(
            bindings@,
            probes@,
            FindingKind::Ambiguous,
            number as int,
            1,
        ));
    }
    let ghost ambiguities = found@;
    let mut at: usize = 0;
    while at < matches
        invariant
            number < probes@.len(),
            *probe == probes@[number as int],
            matches == probe.matched@.len(),
            at <= matches,
            found@ == ambiguities + spec_site_findings(
                bindings@,
                probes@,
                FindingKind::PrintableInText,
                number as int,
                at as int,
            ),
        decreases matches - at,
    {
        if let Some(finding) = in_text_at(
            bindings,
            probe,
            number,
            FindingKind::PrintableInText,
            at,
        ) {
            found.push(finding);
        }
        at += 1;
    }
    proof {
        lemma_probe_findings_join(
            bindings@,
            probes@,
            number as int,
            start,
            clashes,
            overrides,
            ambiguities,
            found@,
        );
    }
    let mut at: usize = 0;
    while at < matches
        invariant
            number < probes@.len(),
            *probe == probes@[number as int],
            matches == probe.matched@.len(),
            at <= matches,
            found@ == start + (spec_probe_head(bindings@, probes@, number as int)
                + spec_site_findings(
                bindings@,
                probes@,
                FindingKind::SequenceInText,
                number as int,
                at as int,
            )),
        decreases matches - at,
    {
        if let Some(finding) = in_text_at(
            bindings,
            probe,
            number,
            FindingKind::SequenceInText,
            at,
        ) {
            found.push(finding);
        }
        at += 1;
    }
}

/// Decides what the conflict checker reports of a keymap, from its
/// bindings and the matcher's answers. `bindings` is the keymap in the
/// order it is bound in, and each probe is the matcher's answer for one
/// keystroke sequence, as GPUI parsed it, in one key-context stack a view
/// can produce. A place in a probe that the keymap does not hold names no
/// binding and makes no finding.
///
/// - KT-13: two bindings of one owner that match one probe at one depth
///   with different actions are a clash, reported on the later one.
/// - KT-14: a binding of the user's that wins a probe over a binding that
///   is not the user's, with another action, is an override.
/// - KT-15: a probe whose sequence is complete and also the start of a
///   longer binding is an ambiguity.
/// - KT-16: a binding that matches in a stack that holds `Input` is
///   reported when its first keystroke is printable, and when it has two
///   keystrokes or more.
/// - KT-17: a binding that matches in no probe with a view that handles its
///   action is reported.
/// - KT-18: the answer holds exactly these findings, probe by probe and
///   then the unhandled bindings, and depends on nothing else. A finding
///   that only the component library's bindings take part in is not made.
/// - KT-8: the function has no precondition and never panics.
pub fn conflict_findings(bindings: &[BindingSeen], probes: &[Probe]) -> (found: Vec<Finding>)
    ensures
        found@ == spec_conflict_findings(bindings@, probes@),
{
    let mut found: Vec<Finding> = Vec::new();
    let mut number: usize = 0;
    while number < probes.len()
        invariant
            number <= probes@.len(),
            found@ == spec_probes_findings(bindings@, probes@, number as int),
        decreases probes.len() - number,
    {
        probe_findings(bindings, probes, number, &mut found);
        number += 1;
    }
    proof {
        assert(found@ =~= found@ + spec_site_findings(
            bindings@,
            probes@,
            FindingKind::Unhandled,
            0,
            0,
        ));
    }
    let mut place: usize = 0;
    while place < bindings.len()
        invariant
            place <= bindings@.len(),
            found@ == spec_probes_findings(bindings@, probes@, probes@.len() as int)
                + spec_site_findings(bindings@, probes@, FindingKind::Unhandled, 0, place as int),
        decreases bindings.len() - place,
    {
        if let Some(finding) = unhandled_at(bindings, probes, place) {
            found.push(finding);
        }
        place += 1;
    }
    found
}

/// KT-12. The severities, as the design's table gives them: every finding
/// of what kyubi ships is an error, except a binding no view handles, which
/// is a warning, and an override, which what kyubi ships never has; every
/// finding of the user's file is a warning, except an unknown action, which
/// is an error and whose entry is skipped, and an override, which is an
/// information.
pub proof fn lemma_kt12_the_severities_are_the_designs_table(kind: FindingKind)
    ensures
        spec_finding_severity(FindingKind::Clash, Owner::Shipped) == Some(Severity::Error),
        spec_finding_severity(FindingKind::Clash, Owner::User) == Some(Severity::Warning),
        spec_finding_severity(FindingKind::Override, Owner::Shipped) is None,
        spec_finding_severity(FindingKind::Override, Owner::User) == Some(Severity::Info),
        spec_finding_severity(FindingKind::Ambiguous, Owner::Shipped) == Some(Severity::Error),
        spec_finding_severity(FindingKind::Ambiguous, Owner::User) == Some(Severity::Warning),
        spec_finding_severity(FindingKind::PrintableInText, Owner::Shipped) == Some(
            Severity::Error,
        ),
        spec_finding_severity(FindingKind::PrintableInText, Owner::User) == Some(Severity::Warning),
        spec_finding_severity(FindingKind::SequenceInText, Owner::Shipped) == Some(Severity::Error),
        spec_finding_severity(FindingKind::SequenceInText, Owner::User) == Some(Severity::Warning),
        spec_finding_severity(FindingKind::UnknownAction, Owner::Shipped) == Some(Severity::Error),
        spec_finding_severity(FindingKind::UnknownAction, Owner::User) == Some(Severity::Error),
        spec_finding_severity(FindingKind::Deprecated, Owner::Shipped) == Some(Severity::Error),
        spec_finding_severity(FindingKind::Deprecated, Owner::User) == Some(Severity::Warning),
        spec_finding_severity(FindingKind::Reserved, Owner::Shipped) == Some(Severity::Error),
        spec_finding_severity(FindingKind::Reserved, Owner::User) == Some(Severity::Warning),
        spec_finding_severity(FindingKind::Unhandled, Owner::Shipped) == Some(Severity::Warning),
        spec_finding_severity(FindingKind::Unhandled, Owner::User) == Some(Severity::Warning),
        // An error of the user's file is an unknown action alone.
        spec_finding_severity(kind, Owner::User) == Some(Severity::Error)
            <==> kind is UnknownAction,
{
}

/// KT-13. A clash: the site of a match has one exactly when the match is
/// somebody's and a match before it is of the same owner, at the same
/// depth, with another action. The finding is of that owner, is shown on
/// the later binding and names the first match it clashes with. A binding
/// of the component library clashes with nothing, and a default with a
/// module's binding as with another default.
pub proof fn lemma_kt13_a_clash_is_two_bindings_of_one_owner_at_one_depth(
    bindings: Seq<BindingSeen>,
    probes: Seq<Probe>,
    probe: int,
    at: int,
)
    requires
        0 <= probe < probes.len(),
        0 <= at < probes[probe].matched@.len(),
    ensures
        ({
            let matched = probes[probe].matched@;
            let site = Site { kind: FindingKind::Clash, probe, at };
            &&& spec_finding_at(bindings, probes, site) is Some <==> exists|with: int|
                0 <= with < at && spec_clashes(bindings, #[trigger] matched[with], matched[at])
            &&& spec_finding_at(bindings, probes, site) matches Some(finding) ==> {
                &&& finding.kind is Clash
                &&& Some(finding.owner) == spec_owner(bindings, matched[at].binding)
                &&& finding.probe == Some(probe as usize)
                &&& finding.binding == matched[at].binding
                &&& exists|with: int|
                    0 <= with < at && spec_clashes(bindings, #[trigger] matched[with], matched[at])
                        && finding.other == Some(matched[with].binding) && forall|earlier: int|
                        0 <= earlier < with ==> !spec_clashes(
                            bindings,
                            #[trigger] matched[earlier],
                            matched[at],
                        )
            }
        }),
        // What a clash is, and whose a binding is.
        forall|one: Match, other: Match| #[trigger]
            spec_clashes(bindings, one, other) <==> spec_owner(bindings, one.binding) is Some
                && spec_owner(bindings, one.binding) == spec_owner(bindings, other.binding)
                && one.depth == other.depth && bindings[one.binding as int].action
                != bindings[other.binding as int].action,
        forall|place: usize| #[trigger]
            spec_owner(bindings, place) == (if place >= bindings.len() {
                None
            } else if bindings[place as int].layer is User {
                Some(Owner::User)
            } else if bindings[place as int].layer is Components {
                None
            } else {
                Some(Owner::Shipped)
            }),
{
    lemma_clash_with(bindings, probes[probe].matched@, at, 0);
}

/// KT-14. An override: a probe has one exactly when its first match is a
/// binding of the user's and a later match is a binding of the keymap that
/// is not the user's, with another action. The finding is the user's, is
/// shown on the user's binding and names the first match it overrides. A
/// default that wins over a binding of the component library is none.
pub proof fn lemma_kt14_an_override_is_a_user_binding_that_wins(
    bindings: Seq<BindingSeen>,
    probes: Seq<Probe>,
    probe: int,
)
    requires
        0 <= probe < probes.len(),
    ensures
        ({
            let matched = probes[probe].matched@;
            let site = Site { kind: FindingKind::Override, probe, at: 0 };
            &&& spec_finding_at(bindings, probes, site) is Some <==> matched.len() > 0
                && spec_layer(bindings, matched[0].binding) == Some(Layer::User) && exists|at: int|
             #[trigger]
                spec_overridden(bindings, matched, at)
            &&& spec_finding_at(bindings, probes, site) matches Some(finding) ==> {
                &&& finding.kind is Override
                &&& finding.owner is User
                &&& finding.probe == Some(probe as usize)
                &&& finding.binding == matched[0].binding
                &&& exists|at: int| #[trigger]
                    spec_overridden(bindings, matched, at) && finding.other == Some(
                        matched[at].binding,
                    ) && forall|earlier: int|
                        earlier < at ==> !#[trigger] spec_overridden(bindings, matched, earlier)
            }
            &&& forall|at: int| #[trigger]
                spec_overridden(bindings, matched, at) <==> 1 <= at < matched.len() && (spec_layer(
                    bindings,
                    matched[at].binding,
                ) matches Some(layer) && !(layer is User))
                    && bindings[matched[at].binding as int].action
                    != bindings[matched[0].binding as int].action
        }),
{
    lemma_override_of(bindings, probes[probe].matched@, 1);
}

/// KT-15. An ambiguity: a probe has one exactly when the matcher says its
/// sequence is also the start of a longer binding, its first match is a
/// binding of the keymap, and one of its matches or longer bindings is
/// somebody's. The finding is the user's when a binding of the user's is
/// among them and otherwise that of what kyubi ships; it is shown on the
/// first match.
pub proof fn lemma_kt15_an_ambiguity_is_a_complete_sequence_that_is_a_prefix(
    bindings: Seq<BindingSeen>,
    probes: Seq<Probe>,
    probe: int,
)
    requires
        0 <= probe < probes.len(),
    ensures
        ({
            let matched = probes[probe].matched@;
            let longer = probes[probe].longer@;
            let site = Site { kind: FindingKind::Ambiguous, probe, at: 0 };
            let users = (exists|at: int|
                0 <= at < matched.len() && spec_owner(bindings, (#[trigger] matched[at]).binding)
                    == Some(Owner::User)) || (exists|at: int|
                0 <= at < longer.len() && spec_owner(bindings, #[trigger] longer[at]) == Some(
                    Owner::User,
                ));
            let shipped = (exists|at: int|
                0 <= at < matched.len() && spec_owner(bindings, (#[trigger] matched[at]).binding)
                    == Some(Owner::Shipped)) || (exists|at: int|
                0 <= at < longer.len() && spec_owner(bindings, #[trigger] longer[at]) == Some(
                    Owner::Shipped,
                ));
            &&& spec_finding_at(bindings, probes, site) is Some <==> probes[probe].pending
                && matched.len() > 0 && spec_layer(bindings, matched[0].binding) is Some && (users
                || shipped)
            &&& spec_finding_at(bindings, probes, site) matches Some(finding) ==> {
                &&& finding.kind is Ambiguous
                &&& finding.owner is User <==> users
                &&& finding.probe == Some(probe as usize)
                &&& finding.binding == matched[0].binding
                &&& finding.other matches Some(other) ==> longer.len() > 0 && other == longer[0]
            }
        }),
{
    let matched = probes[probe].matched@;
    let longer = probes[probe].longer@;
    lemma_match_owned(bindings, matched, Owner::User, matched.len() as int);
    lemma_match_owned(bindings, matched, Owner::Shipped, matched.len() as int);
    lemma_longer_owned(bindings, longer, Owner::User, longer.len() as int);
    lemma_longer_owned(bindings, longer, Owner::Shipped, longer.len() as int);
}

/// KT-16. In a text input: the site of a match has a finding of the
/// printable kind exactly when the stack holds `Input`, the sequence's
/// first keystroke is printable and the match is somebody's, and one of the
/// sequence kind exactly when the stack holds `Input`, the sequence has two
/// keystrokes or more and the match is somebody's. Each is of the match's
/// owner and is shown on its binding. A binding may have both.
pub proof fn lemma_kt16_a_binding_reachable_in_text_is_found(
    bindings: Seq<BindingSeen>,
    probes: Seq<Probe>,
    probe: int,
    at: int,
)
    requires
        0 <= probe < probes.len(),
        0 <= at < probes[probe].matched@.len(),
    ensures
        ({
            let asked = probes[probe];
            let binding = asked.matched@[at].binding;
            let printable = spec_finding_at(
                bindings,
                probes,
                Site { kind: FindingKind::PrintableInText, probe, at },
            );
            let sequence = spec_finding_at(
                bindings,
                probes,
                Site { kind: FindingKind::SequenceInText, probe, at },
            );
            &&& printable is Some <==> asked.in_text && asked.printable_first && spec_owner(
                bindings,
                binding,
            ) is Some
            &&& sequence is Some <==> asked.in_text && asked.strokes >= 2 && spec_owner(
                bindings,
                binding,
            ) is Some
            &&& printable matches Some(finding) ==> finding == (Finding {
                kind: FindingKind::PrintableInText,
                owner: spec_owner(bindings, binding)->Some_0,
                probe: Some(probe as usize),
                binding,
                other: None,
            })
            &&& sequence matches Some(finding) ==> finding == (Finding {
                kind: FindingKind::SequenceInText,
                owner: spec_owner(bindings, binding)->Some_0,
                probe: Some(probe as usize),
                binding,
                other: None,
            })
        }),
{
}

/// KT-17. A binding no view handles: the site of a binding of the keymap
/// has a finding exactly when the binding is somebody's and no probe has it
/// among its matches with a view that handles its action, which holds of a
/// binding that matches in no probe at all. The finding is of the
/// binding's owner and is about no one probe.
pub proof fn lemma_kt17_a_binding_no_view_handles_is_found(
    bindings: Seq<BindingSeen>,
    probes: Seq<Probe>,
    place: int,
)
    requires
        0 <= place < bindings.len(),
    ensures
        ({
            let site = Site { kind: FindingKind::Unhandled, probe: 0, at: place };
            let handled = exists|probe: int, at: int|
                0 <= probe < probes.len() && 0 <= at < probes[probe].matched@.len() && (
                #[trigger] probes[probe].matched@[at]).binding == place
                    && probes[probe].matched@[at].handled;
            &&& spec_finding_at(bindings, probes, site) is Some <==> spec_owner(
                bindings,
                place as usize,
            ) is Some && !handled
            &&& spec_finding_at(bindings, probes, site) matches Some(finding) ==> finding == (
            Finding {
                kind: FindingKind::Unhandled,
                owner: spec_owner(bindings, place as usize)->Some_0,
                probe: None,
                binding: place as usize,
                other: None,
            })
        }),
{
    // A place is a `usize`: `spec_unhandled_at` reads the binding at
    // `place as usize`, which is `place` only for a place a `usize` holds.
    // Past `usize::MAX` the two readings differ: TODO.md, "A length bound
    // for MB-1, MB-2 and KT-17".
    lemma_handled(probes, place as usize, probes.len() as int);
}

/// KT-18. Exactly the findings of the sites: a finding is in the answer
/// exactly when some site has it, and only the sites of a probe's matches,
/// of a probe and of a binding of the keymap have one. So nothing is
/// reported but a clash, an override, an ambiguity, a binding reachable in
/// text and a binding no view handles, each where its rule holds, and each
/// that holds is reported.
pub proof fn lemma_kt18_the_findings_are_exactly_those_of_the_sites(
    bindings: Seq<BindingSeen>,
    probes: Seq<Probe>,
    finding: Finding,
    site: Site,
)
    ensures
        spec_conflict_findings(bindings, probes).contains(finding) <==> exists|somewhere: Site|
         #[trigger]
            spec_finding_at(bindings, probes, somewhere) == Some(finding),
        spec_finding_at(bindings, probes, site) matches Some(found) ==> {
            &&& found.kind == site.kind
            &&& !(site.kind is UnknownAction) && !(site.kind is Deprecated) && !(
            site.kind is Reserved)
            &&& site.kind is Unhandled ==> site.probe == 0 && 0 <= site.at < bindings.len()
            &&& !(site.kind is Unhandled) ==> 0 <= site.probe < probes.len()
            &&& site.kind is Clash || site.kind is PrintableInText || site.kind is SequenceInText
                ==> 0 <= site.at < probes[site.probe].matched@.len()
            &&& site.kind is Override || site.kind is Ambiguous ==> site.at == 0
        },
{
    broadcast use vstd::seq_lib::lemma_seq_concat_contains_all_elements;

    lemma_probes_have(bindings, probes, probes.len() as int, finding);
    lemma_site_findings(
        bindings,
        probes,
        FindingKind::Unhandled,
        0,
        bindings.len() as int,
        finding,
    );
    if exists|somewhere: Site| #[trigger]
        spec_finding_at(bindings, probes, somewhere) == Some(finding) {
        let somewhere = choose|somewhere: Site| #[trigger]
            spec_finding_at(bindings, probes, somewhere) == Some(finding);
        if somewhere.kind is Unhandled {
            assert(somewhere == Site { kind: FindingKind::Unhandled, probe: 0, at: somewhere.at });
        }
    }
}

/// Where the first clash with the match at `at` from place `from` on is:
/// before `at`, with a match that clashes and no clash before it from
/// `from` on; and when there is none, no match from `from` on before `at`
/// clashes.
proof fn lemma_clash_with(bindings: Seq<BindingSeen>, matched: Seq<Match>, at: int, from: int)
    requires
        0 <= from,
        0 <= at < matched.len(),
    ensures
        spec_clash_with(bindings, matched, at, from) matches Some(with) ==> from <= with < at
            && spec_clashes(bindings, matched[with], matched[at]) && forall|earlier: int|
            from <= earlier < with ==> !spec_clashes(
                bindings,
                #[trigger] matched[earlier],
                matched[at],
            ),
        spec_clash_with(bindings, matched, at, from) is None ==> forall|with: int|
            from <= with < at ==> !spec_clashes(bindings, #[trigger] matched[with], matched[at]),
    decreases at - from,
{
    if from < at {
        lemma_clash_with(bindings, matched, at, from + 1);
    }
}

/// Where the first override from place `from` on is: a place whose match
/// is overridden, with none overridden before it from `from` on; and when
/// there is none, no match from `from` on is overridden.
proof fn lemma_override_of(bindings: Seq<BindingSeen>, matched: Seq<Match>, from: int)
    requires
        1 <= from,
    ensures
        spec_override_of(bindings, matched, from) matches Some(at) ==> from <= at < matched.len()
            && spec_overridden(bindings, matched, at) && forall|earlier: int|
            from <= earlier < at ==> !#[trigger] spec_overridden(bindings, matched, earlier),
        spec_override_of(bindings, matched, from) is None ==> forall|at: int|
            from <= at ==> !#[trigger] spec_overridden(bindings, matched, at),
    decreases matched.len() - from,
{
    if from < matched.len() {
        lemma_override_of(bindings, matched, from + 1);
    }
}

/// One of the first `upto` matches is a binding of `owner` exactly when
/// some match before `upto` is.
proof fn lemma_match_owned(bindings: Seq<BindingSeen>, matched: Seq<Match>, owner: Owner, upto: int)
    requires
        0 <= upto <= matched.len(),
    ensures
        spec_match_owned(bindings, matched, owner, upto) <==> exists|at: int|
            0 <= at < upto && spec_owner(bindings, (#[trigger] matched[at]).binding) == Some(owner),
    decreases upto,
{
    if upto > 0 {
        lemma_match_owned(bindings, matched, owner, upto - 1);
    }
}

/// One of the first `upto` longer bindings is a binding of `owner` exactly
/// when some longer binding before `upto` is.
proof fn lemma_longer_owned(bindings: Seq<BindingSeen>, longer: Seq<usize>, owner: Owner, upto: int)
    requires
        0 <= upto <= longer.len(),
    ensures
        spec_longer_owned(bindings, longer, owner, upto) <==> exists|at: int|
            0 <= at < upto && spec_owner(bindings, #[trigger] longer[at]) == Some(owner),
    decreases upto,
{
    if upto > 0 {
        lemma_longer_owned(bindings, longer, owner, upto - 1);
    }
}

/// The binding at `place` is among the first `upto` matches with a view
/// that handles its action exactly when some match before `upto` is it.
proof fn lemma_handled_in(matched: Seq<Match>, place: usize, upto: int)
    requires
        0 <= upto <= matched.len(),
    ensures
        spec_handled_in(matched, place, upto) <==> exists|at: int|
            0 <= at < upto && (#[trigger] matched[at]).binding == place && matched[at].handled,
    decreases upto,
{
    if upto > 0 {
        lemma_handled_in(matched, place, upto - 1);
    }
}

/// The binding at `place` matches in one of the first `upto` probes with a
/// view that handles its action exactly when some match of such a probe is
/// it, with a view that handles it.
proof fn lemma_handled(probes: Seq<Probe>, place: usize, upto: int)
    requires
        0 <= upto <= probes.len(),
    ensures
        spec_handled(probes, place, upto) <==> exists|probe: int, at: int|
            0 <= probe < upto && 0 <= at < probes[probe].matched@.len() && (
            #[trigger] probes[probe].matched@[at]).binding == place
                && probes[probe].matched@[at].handled,
    decreases upto,
{
    if upto > 0 {
        lemma_handled(probes, place, upto - 1);
        lemma_handled_in(probes[upto - 1].matched@, place, probes[upto - 1].matched@.len() as int);
    }
}

/// The findings at the sites of one kind and probe below place 1: the
/// finding at place 0, if there is one.
proof fn lemma_one_site(
    bindings: Seq<BindingSeen>,
    probes: Seq<Probe>,
    kind: FindingKind,
    probe: int,
)
    ensures
        spec_site_findings(bindings, probes, kind, probe, 1) == match spec_finding_at(
            bindings,
            probes,
            Site { kind, probe, at: 0 },
        ) {
            Some(finding) => Seq::<Finding>::empty().push(finding),
            None => Seq::<Finding>::empty(),
        },
{
    assert(spec_site_findings(bindings, probes, kind, probe, 0) == Seq::<Finding>::empty());
}

/// The findings of one probe up to its printable kind, as `probe_findings`
/// adds them part by part, before any of the sequence kind.
proof fn lemma_probe_findings_join(
    bindings: Seq<BindingSeen>,
    probes: Seq<Probe>,
    number: int,
    start: Seq<Finding>,
    clashes: Seq<Finding>,
    overrides: Seq<Finding>,
    ambiguities: Seq<Finding>,
    printable: Seq<Finding>,
)
    requires
        0 <= number < probes.len(),
        clashes == start + spec_site_findings(
            bindings,
            probes,
            FindingKind::Clash,
            number,
            probes[number].matched@.len() as int,
        ),
        overrides == clashes + spec_site_findings(
            bindings,
            probes,
            FindingKind::Override,
            number,
            1,
        ),
        ambiguities == overrides + spec_site_findings(
            bindings,
            probes,
            FindingKind::Ambiguous,
            number,
            1,
        ),
        printable == ambiguities + spec_site_findings(
            bindings,
            probes,
            FindingKind::PrintableInText,
            number,
            probes[number].matched@.len() as int,
        ),
    ensures
        printable == start + (spec_probe_head(bindings, probes, number) + spec_site_findings(
            bindings,
            probes,
            FindingKind::SequenceInText,
            number,
            0,
        )),
{
    let n = probes[number].matched@.len() as int;
    let a = spec_site_findings(bindings, probes, FindingKind::Clash, number, n);
    let b = spec_site_findings(bindings, probes, FindingKind::Override, number, 1);
    let c = spec_site_findings(bindings, probes, FindingKind::Ambiguous, number, 1);
    let d = spec_site_findings(bindings, probes, FindingKind::PrintableInText, number, n);
    let none = spec_site_findings(bindings, probes, FindingKind::SequenceInText, number, 0);
    vstd::seq_lib::lemma_concat_associative(start, a, b);
    vstd::seq_lib::lemma_concat_associative(start, a + b, c);
    vstd::seq_lib::lemma_concat_associative(start, a + b + c, d);
    assert(none =~= Seq::<Finding>::empty());
    assert(a + b + c + d + none =~= a + b + c + d);
}

/// The findings at the sites of one kind and probe below `upto` are
/// exactly the findings at those sites.
proof fn lemma_site_findings(
    bindings: Seq<BindingSeen>,
    probes: Seq<Probe>,
    kind: FindingKind,
    probe: int,
    upto: int,
    finding: Finding,
)
    requires
        0 <= upto,
    ensures
        spec_site_findings(bindings, probes, kind, probe, upto).contains(finding) <==> exists|
            at: int,
        |
            0 <= at < upto && #[trigger] spec_finding_at(bindings, probes, Site { kind, probe, at })
                == Some(finding),
    decreases upto,
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if upto > 0 {
        lemma_site_findings(bindings, probes, kind, probe, upto - 1, finding);
    }
}

/// The findings of one probe are exactly the findings at its sites.
proof fn lemma_probe_has(
    bindings: Seq<BindingSeen>,
    probes: Seq<Probe>,
    probe: int,
    finding: Finding,
)
    requires
        0 <= probe < probes.len(),
    ensures
        spec_probe_findings(bindings, probes, probe).contains(finding) <==> exists|site: Site|
            site.probe == probe && !(site.kind is Unhandled) && #[trigger] spec_finding_at(
                bindings,
                probes,
                site,
            ) == Some(finding),
{
    broadcast use vstd::seq_lib::lemma_seq_concat_contains_all_elements;

    let n = probes[probe].matched@.len() as int;
    lemma_site_findings(bindings, probes, FindingKind::Clash, probe, n, finding);
    lemma_site_findings(bindings, probes, FindingKind::Override, probe, 1, finding);
    lemma_site_findings(bindings, probes, FindingKind::Ambiguous, probe, 1, finding);
    lemma_site_findings(bindings, probes, FindingKind::PrintableInText, probe, n, finding);
    lemma_site_findings(bindings, probes, FindingKind::SequenceInText, probe, n, finding);
    if exists|site: Site|
        site.probe == probe && !(site.kind is Unhandled) && #[trigger] spec_finding_at(
            bindings,
            probes,
            site,
        ) == Some(finding) {
        let site = choose|site: Site|
            site.probe == probe && !(site.kind is Unhandled) && #[trigger] spec_finding_at(
                bindings,
                probes,
                site,
            ) == Some(finding);
        assert(site == Site { kind: site.kind, probe, at: site.at });
    }
}

/// The findings of the first `upto` probes are exactly the findings at the
/// sites of those probes.
proof fn lemma_probes_have(
    bindings: Seq<BindingSeen>,
    probes: Seq<Probe>,
    upto: int,
    finding: Finding,
)
    requires
        0 <= upto <= probes.len(),
    ensures
        spec_probes_findings(bindings, probes, upto).contains(finding) <==> exists|site: Site|
            0 <= site.probe < upto && !(site.kind is Unhandled) && #[trigger] spec_finding_at(
                bindings,
                probes,
                site,
            ) == Some(finding),
    decreases upto,
{
    broadcast use vstd::seq_lib::lemma_seq_concat_contains_all_elements;

    if upto > 0 {
        lemma_probes_have(bindings, probes, upto - 1, finding);
        lemma_probe_has(bindings, probes, upto - 1, finding);
    }
}

} // verus!
