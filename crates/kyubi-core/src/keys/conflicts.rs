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

/// KT-15. Whether one of the first `upto` longer bindings is a binding the
/// keymap holds that was bound after the binding at `after`.
pub closed spec fn spec_longer_after(
    bindings: Seq<BindingSeen>,
    longer: Seq<usize>,
    after: usize,
    upto: int,
) -> bool
    decreases upto,
{
    if upto <= 0 || upto > longer.len() {
        false
    } else {
        (spec_layer(bindings, longer[upto - 1]) is Some && longer[upto - 1] > after)
            || spec_longer_after(bindings, longer, after, upto - 1)
    }
}

/// KT-15. Whether one of the first `upto` places of `list` is a binding of
/// `owner` bound after the binding at `after`.
pub closed spec fn spec_owned_after(
    bindings: Seq<BindingSeen>,
    list: Seq<usize>,
    owner: Owner,
    after: usize,
    upto: int,
) -> bool
    decreases upto,
{
    if upto <= 0 || upto > list.len() {
        false
    } else {
        (spec_owner(bindings, list[upto - 1]) == Some(owner) && list[upto - 1] > after)
            || spec_owned_after(bindings, list, owner, after, upto - 1)
    }
}

/// KT-15. Whether no longer binding of `longer` can have set GPUI's flag,
/// though the flag is set: the probe has a first match, and `longer` holds
/// no binding of the keymap bound after it. GPUI sets the flag only for a
/// longer binding bound after the binding that wins, so a binding of
/// `longer` bound before the first match did not set it (the
/// verus-auditor's first finding on the second amendment). The binding
/// that set the flag is then one that a `false` or `unbind` entry disables
/// at its full length, bound after the first match, which only `extending`
/// names.
pub closed spec fn spec_flag_only(bindings: Seq<BindingSeen>, probe: Probe) -> bool {
    &&& probe.pending
    &&& probe.matched@.len() > 0
    &&& !spec_longer_after(
        bindings,
        probe.longer@,
        probe.matched@[0].binding,
        probe.longer@.len() as int,
    )
}

/// KT-15. Whose the ambiguity of a probe is: the user's when a binding of
/// the user's is among the matches or the longer bindings, or, where only
/// the flag shows the ambiguity ([`spec_flag_only`]), among the bindings
/// that extend the sequence and were bound after the first match;
/// otherwise that of what kyubi ships when one of its bindings is among
/// those; and nobody's when all are the component library's. `extending`
/// counts only where the flag alone shows the ambiguity, since elsewhere it
/// may name a binding disabled at its full length that takes no part
/// (amended 2026-12-19, for the verus-auditor's first finding on the freeze
/// and its second on the amendment), and then only its bindings bound after
/// the first match, since GPUI's flag is set only by those: one bound
/// before it, and left out of `longer`, is disabled at its full length and
/// takes no part either (amended again 2026-12-19, for the fourth audit's
/// second finding and the independent test's keymap of the user's dead
/// `g g` before the component library's `g` and `g g`).
pub closed spec fn spec_ambiguity_owner(bindings: Seq<BindingSeen>, probe: Probe) -> Option<Owner> {
    let matched = probe.matched@;
    let longer = probe.longer@;
    let extending = probe.extending@;
    let flag_only = spec_flag_only(bindings, probe);
    if spec_match_owned(bindings, matched, Owner::User, matched.len() as int) || spec_longer_owned(
        bindings,
        longer,
        Owner::User,
        longer.len() as int,
    ) || (flag_only && spec_owned_after(
        bindings,
        extending,
        Owner::User,
        matched[0].binding,
        extending.len() as int,
    )) {
        Some(Owner::User)
    } else if spec_match_owned(bindings, matched, Owner::Shipped, matched.len() as int)
        || spec_longer_owned(bindings, longer, Owner::Shipped, longer.len() as int) || (flag_only
        && spec_owned_after(
        bindings,
        extending,
        Owner::Shipped,
        matched[0].binding,
        extending.len() as int,
    )) {
        Some(Owner::Shipped)
    } else {
        None
    }
}

/// KT-15. The first place of `list` from `from` on whose binding is
/// `owner`'s. Since the amendment of KT-15 that counts only the bindings of
/// `extending` bound after the first match (2026-12-19), no specification
/// function reads it; [`spec_first_owned_after`] took its place.
pub closed spec fn spec_first_owned(
    bindings: Seq<BindingSeen>,
    list: Seq<usize>,
    owner: Owner,
    from: int,
) -> Option<usize>
    decreases list.len() - from,
{
    if from < 0 || from >= list.len() {
        None
    } else if spec_owner(bindings, list[from]) == Some(owner) {
        Some(list[from])
    } else {
        spec_first_owned(bindings, list, owner, from + 1)
    }
}

/// KT-15. The first place of `list` from `from` on whose binding is
/// `owner`'s and was bound after the binding at `after`.
pub closed spec fn spec_first_owned_after(
    bindings: Seq<BindingSeen>,
    list: Seq<usize>,
    owner: Owner,
    after: usize,
    from: int,
) -> Option<usize>
    decreases list.len() - from,
{
    if from < 0 || from >= list.len() {
        None
    } else if spec_owner(bindings, list[from]) == Some(owner) && list[from] > after {
        Some(list[from])
    } else {
        spec_first_owned_after(bindings, list, owner, after, from + 1)
    }
}

/// KT-15. The other binding an ambiguity of `owner` names: where only the
/// flag shows the ambiguity ([`spec_flag_only`]), the first binding of
/// `owner`'s in `extending` (which is in the keymap's order) bound after
/// the first match, so that a finding of the user's points at a binding
/// of the user's that may have set the flag (the verus-auditor's third
/// finding on the amendment; the probe cannot say which still holds it,
/// since a later `false` may have cleared it: Q381), and never at one
/// bound before the first match, which GPUI
/// skips when it sets the flag (the fourth audit's second finding), and
/// none when `owner` has no such binding; otherwise the first longer
/// binding where the keymap holds it; otherwise none.
pub closed spec fn spec_ambiguity_other(
    bindings: Seq<BindingSeen>,
    probe: Probe,
    owner: Owner,
) -> Option<usize> {
    let longer = probe.longer@;
    if spec_flag_only(bindings, probe) {
        spec_first_owned_after(bindings, probe.extending@, owner, probe.matched@[0].binding, 0)
    } else if longer.len() > 0 && spec_layer(bindings, longer[0]) is Some {
        Some(longer[0])
    } else {
        None
    }
}

/// KT-15. Whether one of the first `upto` longer bindings is a binding the
/// keymap holds, whoever's it is.
pub closed spec fn spec_longer_held(
    bindings: Seq<BindingSeen>,
    longer: Seq<usize>,
    upto: int,
) -> bool
    decreases upto,
{
    if upto <= 0 || upto > longer.len() {
        false
    } else {
        spec_layer(bindings, longer[upto - 1]) is Some || spec_longer_held(
            bindings,
            longer,
            upto - 1,
        )
    }
}

/// KT-15. Whether the sequence of a probe is also the start of a longer
/// binding in its stack: the matcher's flag says so, or a binding the
/// keymap holds is among the longer bindings the shell gave. The flag alone
/// is not enough: `gpui-pre` 0.3.14 sets it only for a longer binding bound
/// after the binding that wins (`Keymap::resolve_bindings_for_input`). For
/// one bound before it GPUI runs the short binding at once, so the longer
/// one can never be typed, and only
/// `Keymap::possible_next_bindings_for_input` lists it.
pub closed spec fn spec_prefix(bindings: Seq<BindingSeen>, probe: Probe) -> bool {
    probe.pending || spec_longer_held(bindings, probe.longer@, probe.longer@.len() as int)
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

/// KT-17. Whether `place` is one of the first `upto` places of a list.
pub closed spec fn spec_listed(list: Seq<usize>, place: usize, upto: int) -> bool
    decreases upto,
{
    if upto <= 0 || upto > list.len() {
        false
    } else {
        list[upto - 1] == place || spec_listed(list, place, upto - 1)
    }
}

/// KT-17. Whether one of the first `upto` matches is the binding at
/// `place`, whether a view handles its action or not.
pub closed spec fn spec_matched_in(matched: Seq<Match>, place: usize, upto: int) -> bool
    decreases upto,
{
    if upto <= 0 || upto > matched.len() {
        false
    } else {
        matched[upto - 1].binding == place || spec_matched_in(matched, place, upto - 1)
    }
}

/// KT-17. Whether the binding at `place` is among the matches of one of
/// the first `upto` probes.
pub closed spec fn spec_matched(probes: Seq<Probe>, place: usize, upto: int) -> bool
    decreases upto,
{
    if upto <= 0 || upto > probes.len() {
        false
    } else {
        spec_matched_in(probes[upto - 1].matched@, place, probes[upto - 1].matched@.len() as int)
            || spec_matched(probes, place, upto - 1)
    }
}

/// KT-17. Whether the binding at `place` is among the bindings complete for
/// the sequence of one of the first `upto` probes.
pub closed spec fn spec_complete(probes: Seq<Probe>, place: usize, upto: int) -> bool
    decreases upto,
{
    if upto <= 0 || upto > probes.len() {
        false
    } else {
        spec_listed(probes[upto - 1].complete@, place, probes[upto - 1].complete@.len() as int)
            || spec_complete(probes, place, upto - 1)
    }
}

/// KT-17. Whether the binding at `place` is disabled wherever it applies:
/// some probe has it among the bindings complete for its sequence, and no
/// probe has it among its matches, so a `false` or `unbind` entry took it
/// out in every stack it applies in (amended 2026-12-19, for the
/// verus-auditor's second finding).
pub closed spec fn spec_disabled(probes: Seq<Probe>, place: usize) -> bool {
    spec_complete(probes, place, probes.len() as int) && !spec_matched(
        probes,
        place,
        probes.len() as int,
    )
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
/// binding ([`spec_prefix`]), whichever of the two was bound first. The
/// finding is shown on the first match and names the other binding of
/// [`spec_ambiguity_other`].
pub closed spec fn spec_ambiguous_at(
    bindings: Seq<BindingSeen>,
    probe: Probe,
    number: int,
) -> Option<Finding> {
    let matched = probe.matched@;
    if spec_prefix(bindings, probe) && matched.len() > 0 && spec_layer(
        bindings,
        matched[0].binding,
    ) is Some {
        match spec_ambiguity_owner(bindings, probe) {
            Some(owner) => Some(
                Finding {
                    kind: FindingKind::Ambiguous,
                    owner,
                    probe: Some(number as usize),
                    binding: matched[0].binding,
                    other: spec_ambiguity_other(bindings, probe, owner),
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
/// is somebody's, is not a `false` or `unbind` entry, is not disabled
/// wherever it applies ([`spec_disabled`]), and in no probe does it match
/// with a view that handles its action. A binding that matches in no probe
/// and is complete in none, as one with a misspelt context, is one.
pub closed spec fn spec_unhandled_at(
    bindings: Seq<BindingSeen>,
    probes: Seq<Probe>,
    place: int,
) -> Option<Finding> {
    if 0 <= place < bindings.len() && !bindings[place].disables && !spec_handled(
        probes,
        place as usize,
        probes.len() as int,
    ) && !spec_disabled(probes, place as usize) {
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
    /// The user's keymap file, a profile's included (a reading until
    /// Q366 is answered: a profile's binding over one of the user's file
    /// at one depth is then a clash, not an override).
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
    /// A sequence that is both complete and the start of a longer binding.
    /// Where the longer binding was bound after the complete one, it arms
    /// the one-second timeout; where before, the longer one can never be
    /// typed.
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
    /// Whether the entry is a `false` or an `unbind` entry (GPUI's
    /// `zed::NoAction` or `zed::Unbind`), which runs nothing and disables
    /// other bindings. Such an entry is never a match, never among a
    /// probe's lists, and makes no finding of its own.
    pub disables: bool,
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
    /// The matcher's own flag (`Keymap::bindings_for_input`), that the
    /// sequence is also the start of a longer binding. `gpui-pre` 0.3.14
    /// sets it only for a longer binding bound after the binding that wins,
    /// and then arms the one-second timeout.
    pub pending: bool,
    /// The places of the longer bindings the sequence starts in the stack:
    /// every binding `Keymap::possible_next_bindings_for_input` gives for
    /// the sequence, which lists one bound before the binding that wins as
    /// well. It leaves out one that a `false` or `unbind` entry disables at
    /// its full length.
    pub longer: Vec<usize>,
    /// The places of the bindings complete for the sequence in the stack,
    /// before the matcher takes out what `false` and `unbind` entries
    /// disable: each binding of the keymap that is not such an entry, whose
    /// keystrokes are the sequence, and whose predicate matches the stack
    /// (or which has none). A place here that is not among `matched` is a
    /// binding disabled in this stack.
    pub complete: Vec<usize>,
    /// The places of the bindings that extend the sequence in the stack,
    /// before anything is disabled: each binding of the keymap that is not
    /// a `false` or `unbind` entry, whose keystrokes start with the
    /// sequence and are longer, and whose predicate matches the stack (or
    /// which has none). The bindings that set `pending` are among those
    /// of them bound after the binding that wins, less any whose flag a
    /// later `false` or `unbind` entry of the same keystrokes cleared,
    /// which the probe does not record (Q381). The places are in
    /// the keymap's order, each once, since the ambiguity names the first
    /// of its owner's bound after the first match.
    pub extending: Vec<usize>,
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

/// Whether a binding the keymap holds is among a probe's longer bindings.
fn longer_held(bindings: &[BindingSeen], longer: &[usize]) -> (held: bool)
    ensures
        held == spec_longer_held(bindings@, longer@, longer@.len() as int),
{
    // A `while` loop: clippy's `needless_range_loop` refuses a `for` over
    // `0..longer.len()` that only indexes `longer`.
    let mut at: usize = 0;
    let mut held = false;
    while at < longer.len()
        invariant
            at <= longer@.len(),
            held == spec_longer_held(bindings@, longer@, at as int),
        decreases longer.len() - at,
    {
        if longer[at] < bindings.len() {
            held = true;
        }
        at += 1;
    }
    held
}

/// Whether a binding the keymap holds, bound after the binding at `after`,
/// is among a probe's longer bindings.
fn longer_after(bindings: &[BindingSeen], longer: &[usize], after: usize) -> (found: bool)
    ensures
        found == spec_longer_after(bindings@, longer@, after, longer@.len() as int),
{
    let mut at: usize = 0;
    let mut found = false;
    while at < longer.len()
        invariant
            at <= longer@.len(),
            found == spec_longer_after(bindings@, longer@, after, at as int),
        decreases longer.len() - at,
    {
        if longer[at] < bindings.len() && longer[at] > after {
            found = true;
        }
        at += 1;
    }
    found
}

/// Whether a binding of `owner` bound after the binding at `after` is among
/// the places of a list.
fn owned_after(bindings: &[BindingSeen], list: &[usize], owner: Owner, after: usize) -> (owned:
    bool)
    ensures
        owned == spec_owned_after(bindings@, list@, owner, after, list@.len() as int),
{
    let mut at: usize = 0;
    let mut owned = false;
    while at < list.len()
        invariant
            at <= list@.len(),
            owned == spec_owned_after(bindings@, list@, owner, after, at as int),
        decreases list.len() - at,
    {
        if owned_by(bindings, list[at], owner) && list[at] > after {
            owned = true;
        }
        at += 1;
    }
    owned
}

/// The first place of a list whose binding is `owner`'s and was bound after
/// the binding at `after`.
fn first_owned_after(
    bindings: &[BindingSeen],
    list: &[usize],
    owner: Owner,
    after: usize,
) -> (first: Option<usize>)
    ensures
        first == spec_first_owned_after(bindings@, list@, owner, after, 0),
{
    let mut at: usize = 0;
    while at < list.len()
        invariant
            at <= list@.len(),
            spec_first_owned_after(bindings@, list@, owner, after, at as int)
                == spec_first_owned_after(bindings@, list@, owner, after, 0),
        decreases list.len() - at,
    {
        if owned_by(bindings, list[at], owner) && list[at] > after {
            return Some(list[at]);
        }
        at += 1;
    }
    None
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
    let extending = probe.extending.as_slice();
    if matched.is_empty() || layer_of(bindings, matched[0].binding).is_none() {
        return None;
    }
    let first = matched[0].binding;
    if !(probe.pending || longer_held(bindings, longer)) {
        return None;
    }
    let flag_only = probe.pending && !longer_after(bindings, longer, first);
    let owner = if match_owned(bindings, matched, Owner::User) || longer_owned(
        bindings,
        longer,
        Owner::User,
    ) || (flag_only && owned_after(bindings, extending, Owner::User, first)) {
        Owner::User
    } else if match_owned(bindings, matched, Owner::Shipped) || longer_owned(
        bindings,
        longer,
        Owner::Shipped,
    ) || (flag_only && owned_after(bindings, extending, Owner::Shipped, first)) {
        Owner::Shipped
    } else {
        return None;
    };
    let other = if flag_only {
        first_owned_after(bindings, extending, owner, first)
    } else if !longer.is_empty() && layer_of(bindings, longer[0]).is_some() {
        Some(longer[0])
    } else {
        None
    };
    Some(
        Finding { kind: FindingKind::Ambiguous, owner, probe: Some(number), binding: first, other },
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

/// Whether the binding at `place` is among the matches of some probe.
fn matched_anywhere(probes: &[Probe], place: usize) -> (found: bool)
    ensures
        found == spec_matched(probes@, place, probes@.len() as int),
{
    let mut number: usize = 0;
    let mut found = false;
    while number < probes.len()
        invariant
            number <= probes@.len(),
            found == spec_matched(probes@, place, number as int),
        decreases probes.len() - number,
    {
        let matched = probes[number].matched.as_slice();
        let mut at: usize = 0;
        while at < matched.len()
            invariant
                number < probes@.len(),
                matched@ == probes@[number as int].matched@,
                at <= matched@.len(),
                found == (spec_matched(probes@, place, number as int) || spec_matched_in(
                    matched@,
                    place,
                    at as int,
                )),
            decreases matched.len() - at,
        {
            if matched[at].binding == place {
                found = true;
            }
            at += 1;
        }
        number += 1;
    }
    found
}

/// Whether the binding at `place` is among the bindings complete for the
/// sequence of some probe.
fn complete_anywhere(probes: &[Probe], place: usize) -> (found: bool)
    ensures
        found == spec_complete(probes@, place, probes@.len() as int),
{
    let mut number: usize = 0;
    let mut found = false;
    while number < probes.len()
        invariant
            number <= probes@.len(),
            found == spec_complete(probes@, place, number as int),
        decreases probes.len() - number,
    {
        let complete = probes[number].complete.as_slice();
        let mut at: usize = 0;
        while at < complete.len()
            invariant
                number < probes@.len(),
                complete@ == probes@[number as int].complete@,
                at <= complete@.len(),
                found == (spec_complete(probes@, place, number as int) || spec_listed(
                    complete@,
                    place,
                    at as int,
                )),
            decreases complete.len() - at,
        {
            if complete[at] == place {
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
    if place >= bindings.len() || bindings[place].disables || handled(probes, place) {
        return None;
    }
    if complete_anywhere(probes, place) && !matched_anywhere(probes, place) {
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
///   longer binding is an ambiguity, whether the matcher's flag says so or
///   a longer binding the keymap holds is listed, so whichever of the two
///   bindings was bound first.
/// - KT-16: a binding that matches in a stack that holds `Input` is
///   reported when its first keystroke is printable, and when it has two
///   keystrokes or more.
/// - KT-17: a binding that matches in no probe with a view that handles its
///   action is reported, unless it is a `false` or `unbind` entry or is
///   disabled in every stack it applies in.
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

/// KT-15. An ambiguity: a probe has one exactly when its sequence is also
/// the start of a longer binding, by the matcher's flag or by a longer
/// binding of the keymap among those listed, its first match is a binding
/// of the keymap, and one of its matches or longer bindings, or, where the
/// flag alone shows it, one of the bindings that extend the sequence and
/// were bound after the first match, is somebody's. The flag alone shows
/// it when the flag is set and no longer binding the keymap holds was bound
/// after the first match. The finding is the user's when a binding of the
/// user's is among them and otherwise that of what kyubi ships; it is shown
/// on the first match, and names, where the flag alone shows it, the first
/// binding of the finding's owner that extends the sequence and was bound
/// after the first match, or none when there is none, and otherwise the
/// longer binding at the head of `longer` where the keymap holds it, or
/// none. A binding of `extending` bound before the first match counts for
/// nothing (amended 2026-12-19, the fourth audit's second finding).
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
            let extending = probes[probe].extending@;
            let site = Site { kind: FindingKind::Ambiguous, probe, at: 0 };
            let held = exists|at: int|
                0 <= at < longer.len() && (#[trigger] longer[at]) < bindings.len();
            let held_after = exists|at: int|
                0 <= at < longer.len() && (#[trigger] longer[at]) < bindings.len() && matched.len()
                    > 0 && longer[at] > matched[0].binding;
            let flag_only = probes[probe].pending && matched.len() > 0 && !held_after;
            let users = (exists|at: int|
                0 <= at < matched.len() && spec_owner(bindings, (#[trigger] matched[at]).binding)
                    == Some(Owner::User)) || (exists|at: int|
                0 <= at < longer.len() && spec_owner(bindings, #[trigger] longer[at]) == Some(
                    Owner::User,
                )) || (flag_only && exists|at: int|
                0 <= at < extending.len() && (#[trigger] extending[at]) > matched[0].binding
                    && spec_owner(bindings, extending[at]) == Some(Owner::User));
            let shipped = (exists|at: int|
                0 <= at < matched.len() && spec_owner(bindings, (#[trigger] matched[at]).binding)
                    == Some(Owner::Shipped)) || (exists|at: int|
                0 <= at < longer.len() && spec_owner(bindings, #[trigger] longer[at]) == Some(
                    Owner::Shipped,
                )) || (flag_only && exists|at: int|
                0 <= at < extending.len() && (#[trigger] extending[at]) > matched[0].binding
                    && spec_owner(bindings, extending[at]) == Some(Owner::Shipped));
            let prefix = probes[probe].pending || held;
            &&& spec_finding_at(bindings, probes, site) is Some <==> prefix && matched.len() > 0
                && spec_layer(bindings, matched[0].binding) is Some && (users || shipped)
            &&& spec_finding_at(bindings, probes, site) matches Some(finding) ==> {
                &&& finding.kind is Ambiguous
                &&& finding.owner is User <==> users
                &&& finding.probe == Some(probe as usize)
                &&& finding.binding == matched[0].binding
                &&& !flag_only ==> finding.other == (if longer.len() > 0 && longer[0]
                    < bindings.len() {
                    Some(longer[0])
                } else {
                    None
                })
                &&& flag_only ==> (finding.other matches Some(other) ==> exists|at: int|
                    0 <= at < extending.len() && #[trigger] extending[at] == other && other
                        > matched[0].binding && spec_owner(bindings, other) == Some(finding.owner)
                        && forall|earlier: int|
                        0 <= earlier < at && (#[trigger] extending[earlier]) > matched[0].binding
                            ==> spec_owner(bindings, extending[earlier]) != Some(finding.owner))
                &&& flag_only ==> (finding.other is None ==> forall|at: int|
                    0 <= at < extending.len() && (#[trigger] extending[at]) > matched[0].binding
                        ==> spec_owner(bindings, extending[at]) != Some(finding.owner))
            }
        }),
{
    let matched = probes[probe].matched@;
    let longer = probes[probe].longer@;
    let extending = probes[probe].extending@;
    lemma_match_owned(bindings, matched, Owner::User, matched.len() as int);
    lemma_match_owned(bindings, matched, Owner::Shipped, matched.len() as int);
    lemma_longer_owned(bindings, longer, Owner::User, longer.len() as int);
    lemma_longer_owned(bindings, longer, Owner::Shipped, longer.len() as int);
    lemma_longer_held(bindings, longer, longer.len() as int);
    if matched.len() > 0 {
        let after = matched[0].binding;
        lemma_longer_after(bindings, longer, after, longer.len() as int);
        lemma_owned_after(bindings, extending, Owner::User, after, extending.len() as int);
        lemma_owned_after(bindings, extending, Owner::Shipped, after, extending.len() as int);
        lemma_first_owned_after(bindings, extending, Owner::User, after, 0);
        lemma_first_owned_after(bindings, extending, Owner::Shipped, after, 0);
    }
}

/// KT-15, in the example of the audit of 2026-12-16 (its KT-2) and its
/// neighbours: a complete sequence that is also the start of a longer
/// binding is an ambiguity whichever of the two was bound first. Each probe
/// is the sequence `g` in one stack of a keymap that binds `g` and `g g`,
/// both matching there; the keymaps are written out below, in the order
/// they are bound in.
///
/// - Probe 0: kyubi's defaults bind `g g`, then the user's file binds `g`.
///   GPUI's flag is not set and GPUI runs `g` at once, so `g g` can never
///   be typed: the user's ambiguity, shown on `g` and naming `g g`.
/// - Probe 1: the defaults bind `g`, then the user's file binds `g g`. The
///   flag is set and the one-second timeout is armed: the user's.
/// - Probe 2: two defaults, `g g` bound before `g`: kyubi's, which the test
///   of the shipped keymap fails on.
/// - Probe 3: two defaults; the flag is set and the shell names no longer
///   binding: kyubi's, naming no other binding.
/// - Probe 4: `g` starts nothing: none.
/// - Probe 5: the only longer place is one the keymap does not hold, and
///   the flag is not set: none.
/// - Probe 6: both bindings are the component library's: none.
/// - Probe 7: the component library binds `g g`, then the user's file `g`:
///   the user's.
///
/// Probes 8 and 9 are the sequence `q` (the verus-auditor's first finding,
/// 2026-12-19): the short `q` (place 0), then the user's file binds
/// `"q x": false` in a deeper context (place 1) and `"q x"` to an action in
/// a shallower one (place 2). GPUI's flag is set by place 2, which the
/// `false` entry disables at its full length, so `longer` is empty and only
/// `extending` names it.
///
/// - Probe 8: `q` is kyubi's default: the user's ambiguity, not kyubi's,
///   naming the user's `q x`.
/// - Probe 9: `q` is the component library's: still the user's, naming the
///   user's `q x`, and not silent.
///
/// Probes 10 and 11 are what `extending` does not do (the verus-auditor's
/// second and fourth findings on the amendment, 2026-12-19):
///
/// - Probe 10: kyubi's default `q` (place 0), then the user's file binds
///   `"q x"` in a shallow context (place 1) and `"q x": false` deeper
///   (place 2). The later `false` clears the flag and disables `q x` at its
///   full length, so nothing waits and nothing is unreachable: no finding,
///   though `extending` names the user's `q x`.
/// - Probe 11: the component library binds `g` (place 0) and `g g` (place
///   1), then the user's file binds `"g x"` shallow (place 2) and
///   `"g x": false` deeper (place 3). The flag is set by the component
///   library's `g g`, which `longer` names, and the user's `g x` takes no
///   part: no finding, though `extending` names it.
///
/// Probes 12 to 14 are the verus-auditor's on the second amendment
/// (2026-12-19):
///
/// - Probe 12: in one stack, the component library binds `g g` (place 0)
///   and then `g` (place 1); the user's file binds `"g x": false` deeper
///   (place 2) and `"g x"` shallower (place 3). `longer` names the
///   component library's `g g`, but it was bound before `g`, which wins, so
///   it did not set the flag: the user's `g x` did, which the `false`
///   disables at its full length. Before the user's entries `g` ran at
///   once; with them it waits: the user's ambiguity, naming `g x`.
/// - Probe 13: the component library binds `q` (place 0), a feature module
///   `"q y": false` deeper (place 1) and `"q y"` shallower (place 2), the
///   user's file `"q x": false` deeper (place 3) and `"q x"` shallower
///   (place 4): the user's ambiguity, naming the user's `q x`, not the
///   module's `q y` before it in `extending`.
/// - Probe 14: the same keymap without the user's two entries: kyubi's
///   ambiguity, naming the module's `q y`.
///
/// Probes 15 to 18 are a binding of `extending` bound before the winning
/// match, which GPUI skips when it sets the flag, and the fourth audit's
/// keymaps with two matches and with two bindings of one owner in
/// `extending` (2026-12-19):
///
/// - Probe 15: the independent test's keymap, in the stack `A > B`: the
///   user's file binds `"g g"` in `A` (place 0) and `"g g": false` in `B`
///   (place 1), and then the component library binds `g` (place 2) and
///   `g g` (place 3), both in `A`. Typing `g` runs the component library's
///   `g` and waits for its `g g`, which the user's `false` disables at its
///   full length, as it does the user's own `g g`: `longer` is empty and
///   `extending` names both. Only the component library's bindings take
///   part: no finding, though `extending` names the user's dead `g g`.
/// - Probe 16: two matches. The component library binds `g` shallow (place
///   0), `g g` (place 1) and `g` deep (place 2); the user's file binds
///   `"g x": false` deep (place 3) and `"g x"` shallow (place 4). The deep
///   `g` wins; the component library's `g g`, bound before it, did not set
///   the flag, the user's `g x` did: the user's ambiguity, shown on the
///   deep `g` and naming `g x`. Read against the last match (place 0)
///   instead of the first, the component library's `g g` would count as
///   bound after it and there would be no finding.
/// - Probe 17: two bindings of one owner in `extending`. Over the component
///   library's `q` (place 0) a feature module binds `"q y": false` deeper
///   (place 1), `"q y"` shallower (place 2), `"q z": false` deeper (place
///   3) and `"q z"` shallower (place 4): kyubi's ambiguity, naming the first,
///   `q y`.
/// - Probe 18: the user's file binds `g g` (place 0); then the component
///   library binds `"g x": false` deeper (place 1), `g` (place 2) and
///   `"g x"` shallower (place 3). The component library's `g x` sets the
///   flag and is disabled at its full length; the user's `g g`, bound
///   before `g`, is listed in `longer` and can be typed once GPUI waits:
///   the user's ambiguity, which names no other binding, since the user
///   has none in `extending` bound after `g` (a reading of 2026-12-19).
pub proof fn lemma_kt15_a_prefix_is_found_whichever_binding_came_first(probes: Seq<Probe>)
    requires
        probes.len() == 19,
        probes[0].matched@ == seq![Match { binding: 1, depth: 2, handled: true }],
        !probes[0].pending,
        probes[0].longer@ == seq![0usize],
        probes[0].extending@ == seq![0usize],
        probes[1].matched@ == seq![Match { binding: 0, depth: 2, handled: true }],
        probes[1].pending,
        probes[1].longer@ == seq![1usize],
        probes[1].extending@ == seq![1usize],
        probes[2].matched@ == seq![Match { binding: 1, depth: 2, handled: true }],
        !probes[2].pending,
        probes[2].longer@ == seq![0usize],
        probes[2].extending@ == seq![0usize],
        probes[3].matched@ == seq![Match { binding: 1, depth: 2, handled: true }],
        probes[3].pending,
        probes[3].longer@ == Seq::<usize>::empty(),
        probes[3].extending@ == Seq::<usize>::empty(),
        probes[4].matched@ == seq![Match { binding: 1, depth: 2, handled: true }],
        !probes[4].pending,
        probes[4].longer@ == Seq::<usize>::empty(),
        probes[4].extending@ == Seq::<usize>::empty(),
        probes[5].matched@ == seq![Match { binding: 1, depth: 2, handled: true }],
        !probes[5].pending,
        probes[5].longer@ == seq![7usize],
        probes[5].extending@ == Seq::<usize>::empty(),
        probes[6].matched@ == seq![Match { binding: 1, depth: 2, handled: true }],
        !probes[6].pending,
        probes[6].longer@ == seq![0usize],
        probes[6].extending@ == seq![0usize],
        probes[7].matched@ == seq![Match { binding: 1, depth: 2, handled: true }],
        !probes[7].pending,
        probes[7].longer@ == seq![0usize],
        probes[7].extending@ == seq![0usize],
        probes[8].matched@ == seq![Match { binding: 0, depth: 3, handled: true }],
        probes[8].pending,
        probes[8].longer@ == Seq::<usize>::empty(),
        probes[8].extending@ == seq![2usize],
        probes[9] == probes[8],
        probes[10].matched@ == seq![Match { binding: 0, depth: 3, handled: true }],
        !probes[10].pending,
        probes[10].longer@ == Seq::<usize>::empty(),
        probes[10].extending@ == seq![1usize],
        probes[11].matched@ == seq![Match { binding: 0, depth: 3, handled: true }],
        probes[11].pending,
        probes[11].longer@ == seq![1usize],
        probes[11].extending@ == seq![1usize, 2usize],
        probes[12].matched@ == seq![Match { binding: 1, depth: 2, handled: true }],
        probes[12].pending,
        probes[12].longer@ == seq![0usize],
        probes[12].extending@ == seq![0usize, 3usize],
        probes[13].matched@ == seq![Match { binding: 0, depth: 3, handled: true }],
        probes[13].pending,
        probes[13].longer@ == Seq::<usize>::empty(),
        probes[13].extending@ == seq![2usize, 4usize],
        probes[14].matched@ == seq![Match { binding: 0, depth: 3, handled: true }],
        probes[14].pending,
        probes[14].longer@ == Seq::<usize>::empty(),
        probes[14].extending@ == seq![2usize],
        probes[15].matched@ == seq![Match { binding: 2, depth: 1, handled: true }],
        probes[15].pending,
        probes[15].longer@ == Seq::<usize>::empty(),
        probes[15].extending@ == seq![0usize, 3usize],
        probes[16].matched@ == seq![
            Match { binding: 2, depth: 2, handled: true },
            Match { binding: 0, depth: 1, handled: true },
        ],
        probes[16].pending,
        probes[16].longer@ == seq![1usize],
        probes[16].extending@ == seq![1usize, 4usize],
        probes[17].matched@ == seq![Match { binding: 0, depth: 1, handled: true }],
        probes[17].pending,
        probes[17].longer@ == Seq::<usize>::empty(),
        probes[17].extending@ == seq![2usize, 4usize],
        probes[18].matched@ == seq![Match { binding: 2, depth: 1, handled: true }],
        probes[18].pending,
        probes[18].longer@ == seq![0usize],
        probes[18].extending@ == seq![0usize, 3usize],
    ensures
        ({
            let defaults_then_user = seq![
                BindingSeen { layer: Layer::Defaults, action: 1, disables: false },
                BindingSeen { layer: Layer::User, action: 2, disables: false },
            ];
            let two_defaults = seq![
                BindingSeen { layer: Layer::Defaults, action: 1, disables: false },
                BindingSeen { layer: Layer::Defaults, action: 2, disables: false },
            ];
            let components = seq![
                BindingSeen { layer: Layer::Components, action: 1, disables: false },
                BindingSeen { layer: Layer::Components, action: 2, disables: false },
            ];
            let components_then_user = seq![
                BindingSeen { layer: Layer::Components, action: 1, disables: false },
                BindingSeen { layer: Layer::User, action: 2, disables: false },
            ];
            let default_then_disabled = seq![
                BindingSeen { layer: Layer::Defaults, action: 1, disables: false },
                BindingSeen { layer: Layer::User, action: 0, disables: true },
                BindingSeen { layer: Layer::User, action: 2, disables: false },
            ];
            let components_then_disabled = seq![
                BindingSeen { layer: Layer::Components, action: 1, disables: false },
                BindingSeen { layer: Layer::User, action: 0, disables: true },
                BindingSeen { layer: Layer::User, action: 2, disables: false },
            ];
            let default_then_cleared = seq![
                BindingSeen { layer: Layer::Defaults, action: 1, disables: false },
                BindingSeen { layer: Layer::User, action: 2, disables: false },
                BindingSeen { layer: Layer::User, action: 0, disables: true },
            ];
            let components_then_dead = seq![
                BindingSeen { layer: Layer::Components, action: 1, disables: false },
                BindingSeen { layer: Layer::Components, action: 2, disables: false },
                BindingSeen { layer: Layer::User, action: 3, disables: false },
                BindingSeen { layer: Layer::User, action: 0, disables: true },
            ];
            let components_long_first = seq![
                BindingSeen { layer: Layer::Components, action: 1, disables: false },
                BindingSeen { layer: Layer::Components, action: 2, disables: false },
                BindingSeen { layer: Layer::User, action: 0, disables: true },
                BindingSeen { layer: Layer::User, action: 3, disables: false },
            ];
            let module_then_user = seq![
                BindingSeen { layer: Layer::Components, action: 1, disables: false },
                BindingSeen { layer: Layer::Module, action: 0, disables: true },
                BindingSeen { layer: Layer::Module, action: 2, disables: false },
                BindingSeen { layer: Layer::User, action: 0, disables: true },
                BindingSeen { layer: Layer::User, action: 3, disables: false },
            ];
            let module_alone = seq![
                BindingSeen { layer: Layer::Components, action: 1, disables: false },
                BindingSeen { layer: Layer::Module, action: 0, disables: true },
                BindingSeen { layer: Layer::Module, action: 2, disables: false },
            ];
            let user_dead_before_components = seq![
                BindingSeen { layer: Layer::User, action: 1, disables: false },
                BindingSeen { layer: Layer::User, action: 0, disables: true },
                BindingSeen { layer: Layer::Components, action: 2, disables: false },
                BindingSeen { layer: Layer::Components, action: 3, disables: false },
            ];
            let components_two_depths = seq![
                BindingSeen { layer: Layer::Components, action: 1, disables: false },
                BindingSeen { layer: Layer::Components, action: 2, disables: false },
                BindingSeen { layer: Layer::Components, action: 3, disables: false },
                BindingSeen { layer: Layer::User, action: 0, disables: true },
                BindingSeen { layer: Layer::User, action: 4, disables: false },
            ];
            let module_two_pairs = seq![
                BindingSeen { layer: Layer::Components, action: 1, disables: false },
                BindingSeen { layer: Layer::Module, action: 0, disables: true },
                BindingSeen { layer: Layer::Module, action: 2, disables: false },
                BindingSeen { layer: Layer::Module, action: 0, disables: true },
                BindingSeen { layer: Layer::Module, action: 3, disables: false },
            ];
            let user_long_before_components = seq![
                BindingSeen { layer: Layer::User, action: 1, disables: false },
                BindingSeen { layer: Layer::Components, action: 0, disables: true },
                BindingSeen { layer: Layer::Components, action: 2, disables: false },
                BindingSeen { layer: Layer::Components, action: 3, disables: false },
            ];
            &&& spec_finding_at(
                user_dead_before_components,
                probes,
                Site { kind: FindingKind::Ambiguous, probe: 15, at: 0 },
            ) is None
            &&& spec_finding_at(
                components_two_depths,
                probes,
                Site { kind: FindingKind::Ambiguous, probe: 16, at: 0 },
            ) == Some(
                Finding {
                    kind: FindingKind::Ambiguous,
                    owner: Owner::User,
                    probe: Some(16usize),
                    binding: 2usize,
                    other: Some(4usize),
                },
            )
            &&& spec_finding_at(
                module_two_pairs,
                probes,
                Site { kind: FindingKind::Ambiguous, probe: 17, at: 0 },
            ) == Some(
                Finding {
                    kind: FindingKind::Ambiguous,
                    owner: Owner::Shipped,
                    probe: Some(17usize),
                    binding: 0usize,
                    other: Some(2usize),
                },
            )
            &&& spec_finding_at(
                user_long_before_components,
                probes,
                Site { kind: FindingKind::Ambiguous, probe: 18, at: 0 },
            ) == Some(
                Finding {
                    kind: FindingKind::Ambiguous,
                    owner: Owner::User,
                    probe: Some(18usize),
                    binding: 2usize,
                    other: None,
                },
            )
            &&& spec_finding_at(
                components_long_first,
                probes,
                Site { kind: FindingKind::Ambiguous, probe: 12, at: 0 },
            ) == Some(
                Finding {
                    kind: FindingKind::Ambiguous,
                    owner: Owner::User,
                    probe: Some(12usize),
                    binding: 1usize,
                    other: Some(3usize),
                },
            )
            &&& spec_finding_at(
                module_then_user,
                probes,
                Site { kind: FindingKind::Ambiguous, probe: 13, at: 0 },
            ) == Some(
                Finding {
                    kind: FindingKind::Ambiguous,
                    owner: Owner::User,
                    probe: Some(13usize),
                    binding: 0usize,
                    other: Some(4usize),
                },
            )
            &&& spec_finding_at(
                module_alone,
                probes,
                Site { kind: FindingKind::Ambiguous, probe: 14, at: 0 },
            ) == Some(
                Finding {
                    kind: FindingKind::Ambiguous,
                    owner: Owner::Shipped,
                    probe: Some(14usize),
                    binding: 0usize,
                    other: Some(2usize),
                },
            )
            &&& spec_finding_at(
                default_then_disabled,
                probes,
                Site { kind: FindingKind::Ambiguous, probe: 8, at: 0 },
            ) == Some(
                Finding {
                    kind: FindingKind::Ambiguous,
                    owner: Owner::User,
                    probe: Some(8usize),
                    binding: 0usize,
                    other: Some(2usize),
                },
            )
            &&& spec_finding_at(
                components_then_disabled,
                probes,
                Site { kind: FindingKind::Ambiguous, probe: 9, at: 0 },
            ) == Some(
                Finding {
                    kind: FindingKind::Ambiguous,
                    owner: Owner::User,
                    probe: Some(9usize),
                    binding: 0usize,
                    other: Some(2usize),
                },
            )
            &&& spec_finding_at(
                default_then_cleared,
                probes,
                Site { kind: FindingKind::Ambiguous, probe: 10, at: 0 },
            ) is None
            &&& spec_finding_at(
                components_then_dead,
                probes,
                Site { kind: FindingKind::Ambiguous, probe: 11, at: 0 },
            ) is None
            &&& spec_finding_at(
                defaults_then_user,
                probes,
                Site { kind: FindingKind::Ambiguous, probe: 0, at: 0 },
            ) == Some(
                Finding {
                    kind: FindingKind::Ambiguous,
                    owner: Owner::User,
                    probe: Some(0usize),
                    binding: 1usize,
                    other: Some(0usize),
                },
            )
            &&& spec_finding_at(
                defaults_then_user,
                probes,
                Site { kind: FindingKind::Ambiguous, probe: 1, at: 0 },
            ) == Some(
                Finding {
                    kind: FindingKind::Ambiguous,
                    owner: Owner::User,
                    probe: Some(1usize),
                    binding: 0usize,
                    other: Some(1usize),
                },
            )
            &&& spec_finding_at(
                two_defaults,
                probes,
                Site { kind: FindingKind::Ambiguous, probe: 2, at: 0 },
            ) == Some(
                Finding {
                    kind: FindingKind::Ambiguous,
                    owner: Owner::Shipped,
                    probe: Some(2usize),
                    binding: 1usize,
                    other: Some(0usize),
                },
            )
            &&& spec_finding_at(
                two_defaults,
                probes,
                Site { kind: FindingKind::Ambiguous, probe: 3, at: 0 },
            ) == Some(
                Finding {
                    kind: FindingKind::Ambiguous,
                    owner: Owner::Shipped,
                    probe: Some(3usize),
                    binding: 1usize,
                    other: None,
                },
            )
            &&& spec_finding_at(
                defaults_then_user,
                probes,
                Site { kind: FindingKind::Ambiguous, probe: 4, at: 0 },
            ) is None
            &&& spec_finding_at(
                defaults_then_user,
                probes,
                Site { kind: FindingKind::Ambiguous, probe: 5, at: 0 },
            ) is None
            &&& spec_finding_at(
                components,
                probes,
                Site { kind: FindingKind::Ambiguous, probe: 6, at: 0 },
            ) is None
            &&& spec_finding_at(
                components_then_user,
                probes,
                Site { kind: FindingKind::Ambiguous, probe: 7, at: 0 },
            ) == Some(
                Finding {
                    kind: FindingKind::Ambiguous,
                    owner: Owner::User,
                    probe: Some(7usize),
                    binding: 1usize,
                    other: Some(0usize),
                },
            )
        }),
{
    reveal_with_fuel(spec_match_owned, 3);
    reveal_with_fuel(spec_longer_owned, 2);
    reveal_with_fuel(spec_longer_held, 2);
    reveal_with_fuel(spec_longer_after, 2);
    reveal_with_fuel(spec_owned_after, 3);
    reveal_with_fuel(spec_first_owned_after, 3);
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
/// has a finding exactly when the binding is somebody's, is not a `false`
/// or `unbind` entry, no probe has it among its matches with a view that
/// handles its action, and it is not disabled wherever it applies: some
/// probe has it among its matches, or none has it among the bindings
/// complete for its sequence. That holds of a binding that applies in no
/// probe at all. The finding is of the binding's owner and is about no one
/// probe.
///
/// The keymap holds no more bindings than a `usize` counts, which holds of
/// every slice, where `bindings@.len() == bindings.len()`. A match and a
/// finding name a binding by its place as a `usize`, and in a longer keymap
/// a place past `usize::MAX` has none: `place as usize` is then some other
/// binding's place.
pub proof fn lemma_kt17_a_binding_no_view_handles_is_found(
    bindings: Seq<BindingSeen>,
    probes: Seq<Probe>,
    place: int,
)
    requires
        0 <= place < bindings.len(),
        bindings.len() <= usize::MAX,
    ensures
        ({
            let site = Site { kind: FindingKind::Unhandled, probe: 0, at: place };
            let handled = exists|probe: int, at: int|
                0 <= probe < probes.len() && 0 <= at < probes[probe].matched@.len() && (
                #[trigger] probes[probe].matched@[at]).binding == place
                    && probes[probe].matched@[at].handled;
            let matched = exists|probe: int, at: int|
                0 <= probe < probes.len() && 0 <= at < probes[probe].matched@.len() && (
                #[trigger] probes[probe].matched@[at]).binding == place;
            let complete = exists|probe: int, at: int|
                0 <= probe < probes.len() && 0 <= at < probes[probe].complete@.len() && (
                #[trigger] probes[probe].complete@[at]) == place;
            &&& spec_finding_at(bindings, probes, site) is Some <==> spec_owner(
                bindings,
                place as usize,
            ) is Some && !bindings[place].disables && !handled && (matched || !complete)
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
    lemma_handled(probes, place as usize, probes.len() as int);
    lemma_matched(probes, place as usize, probes.len() as int);
    lemma_complete(probes, place as usize, probes.len() as int);
}

/// KT-17, in values (the verus-auditor's second finding, 2026-12-19): a
/// `false` entry and the default it disables make no finding, while a
/// binding that applies in no stack, and one disabled in one stack but
/// matched where no view handles it in another, still do. The keymap is
/// kyubi's default `q` (place 0), the user's `"q": false` (place 1) and a
/// default `z` whose context names no registered stack (place 2).
///
/// - `one`: a single probe, `q` in the stack where the user disabled it:
///   the default is complete there and the matcher gives no match.
/// - `two`: that probe, and `q` in a second stack where nothing disables
///   it and no view handles its action.
pub proof fn lemma_kt17_a_disabled_binding_is_not_unhandled(one: Seq<Probe>, two: Seq<Probe>)
    requires
        one.len() == 1,
        one[0].matched@ == Seq::<Match>::empty(),
        one[0].complete@ == seq![0usize],
        two.len() == 2,
        two[0] == one[0],
        two[1].matched@ == seq![Match { binding: 0, depth: 1, handled: false }],
        two[1].complete@ == seq![0usize],
    ensures
        ({
            let keymap = seq![
                BindingSeen { layer: Layer::Defaults, action: 1, disables: false },
                BindingSeen { layer: Layer::User, action: 0, disables: true },
                BindingSeen { layer: Layer::Defaults, action: 3, disables: false },
            ];
            &&& spec_finding_at(
                keymap,
                one,
                Site { kind: FindingKind::Unhandled, probe: 0, at: 0 },
            ) is None
            &&& spec_finding_at(
                keymap,
                one,
                Site { kind: FindingKind::Unhandled, probe: 0, at: 1 },
            ) is None
            &&& spec_finding_at(keymap, one, Site { kind: FindingKind::Unhandled, probe: 0, at: 2 })
                == Some(
                Finding {
                    kind: FindingKind::Unhandled,
                    owner: Owner::Shipped,
                    probe: None,
                    binding: 2usize,
                    other: None,
                },
            )
            &&& spec_finding_at(keymap, two, Site { kind: FindingKind::Unhandled, probe: 0, at: 0 })
                == Some(
                Finding {
                    kind: FindingKind::Unhandled,
                    owner: Owner::Shipped,
                    probe: None,
                    binding: 0usize,
                    other: None,
                },
            )
            &&& spec_finding_at(
                keymap,
                two,
                Site { kind: FindingKind::Unhandled, probe: 0, at: 1 },
            ) is None
        }),
{
    reveal_with_fuel(spec_handled, 3);
    reveal_with_fuel(spec_handled_in, 2);
    reveal_with_fuel(spec_complete, 3);
    reveal_with_fuel(spec_listed, 2);
    reveal_with_fuel(spec_matched, 3);
    reveal_with_fuel(spec_matched_in, 2);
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

/// The binding at `place` is among the first `upto` matches exactly when
/// some match before `upto` is it.
proof fn lemma_matched_in(matched: Seq<Match>, place: usize, upto: int)
    requires
        0 <= upto <= matched.len(),
    ensures
        spec_matched_in(matched, place, upto) <==> exists|at: int|
            0 <= at < upto && (#[trigger] matched[at]).binding == place,
    decreases upto,
{
    if upto > 0 {
        lemma_matched_in(matched, place, upto - 1);
    }
}

/// The binding at `place` is among the matches of one of the first `upto`
/// probes exactly when some match of such a probe is it.
proof fn lemma_matched(probes: Seq<Probe>, place: usize, upto: int)
    requires
        0 <= upto <= probes.len(),
    ensures
        spec_matched(probes, place, upto) <==> exists|probe: int, at: int|
            0 <= probe < upto && 0 <= at < probes[probe].matched@.len() && (
            #[trigger] probes[probe].matched@[at]).binding == place,
    decreases upto,
{
    if upto > 0 {
        lemma_matched(probes, place, upto - 1);
        lemma_matched_in(probes[upto - 1].matched@, place, probes[upto - 1].matched@.len() as int);
    }
}

/// `place` is one of the first `upto` places of a list exactly when some
/// place before `upto` is it.
proof fn lemma_listed(list: Seq<usize>, place: usize, upto: int)
    requires
        0 <= upto <= list.len(),
    ensures
        spec_listed(list, place, upto) <==> exists|at: int|
            0 <= at < upto && #[trigger] list[at] == place,
    decreases upto,
{
    if upto > 0 {
        lemma_listed(list, place, upto - 1);
    }
}

/// The binding at `place` is complete for the sequence of one of the first
/// `upto` probes exactly when some such probe lists it in `complete`.
proof fn lemma_complete(probes: Seq<Probe>, place: usize, upto: int)
    requires
        0 <= upto <= probes.len(),
    ensures
        spec_complete(probes, place, upto) <==> exists|probe: int, at: int|
            0 <= probe < upto && 0 <= at < probes[probe].complete@.len() && (
            #[trigger] probes[probe].complete@[at]) == place,
    decreases upto,
{
    if upto > 0 {
        lemma_complete(probes, place, upto - 1);
        lemma_listed(probes[upto - 1].complete@, place, probes[upto - 1].complete@.len() as int);
    }
}

/// One of the first `upto` longer bindings is one the keymap holds exactly
/// when some longer binding before `upto` is.
proof fn lemma_longer_held(bindings: Seq<BindingSeen>, longer: Seq<usize>, upto: int)
    requires
        0 <= upto <= longer.len(),
    ensures
        spec_longer_held(bindings, longer, upto) <==> exists|at: int|
            0 <= at < upto && (#[trigger] longer[at]) < bindings.len(),
    decreases upto,
{
    if upto > 0 {
        lemma_longer_held(bindings, longer, upto - 1);
    }
}

/// One of the first `upto` longer bindings is one the keymap holds, bound
/// after the binding at `after`, exactly when some longer binding before
/// `upto` is.
proof fn lemma_longer_after(bindings: Seq<BindingSeen>, longer: Seq<usize>, after: usize, upto: int)
    requires
        0 <= upto <= longer.len(),
    ensures
        spec_longer_after(bindings, longer, after, upto) <==> exists|at: int|
            0 <= at < upto && (#[trigger] longer[at]) < bindings.len() && longer[at] > after,
    decreases upto,
{
    if upto > 0 {
        lemma_longer_after(bindings, longer, after, upto - 1);
    }
}

/// One of the first `upto` places of a list is `owner`'s, bound after the
/// binding at `after`, exactly when some place before `upto` is.
proof fn lemma_owned_after(
    bindings: Seq<BindingSeen>,
    list: Seq<usize>,
    owner: Owner,
    after: usize,
    upto: int,
)
    requires
        0 <= upto <= list.len(),
    ensures
        spec_owned_after(bindings, list, owner, after, upto) <==> exists|at: int|
            0 <= at < upto && (#[trigger] list[at]) > after && spec_owner(bindings, list[at])
                == Some(owner),
    decreases upto,
{
    if upto > 0 {
        lemma_owned_after(bindings, list, owner, after, upto - 1);
    }
}

/// Where the first place of `owner`'s bound after the binding at `after`
/// in a list from `from` on is: one such place, with none before it from
/// `from` on; and when there is none, no place from `from` on is one.
proof fn lemma_first_owned_after(
    bindings: Seq<BindingSeen>,
    list: Seq<usize>,
    owner: Owner,
    after: usize,
    from: int,
)
    requires
        0 <= from,
    ensures
        spec_first_owned_after(bindings, list, owner, after, from) matches Some(first) ==> exists|
            at: int,
        |
            from <= at < list.len() && #[trigger] list[at] == first && first > after && spec_owner(
                bindings,
                first,
            ) == Some(owner) && forall|earlier: int|
                from <= earlier < at && (#[trigger] list[earlier]) > after ==> spec_owner(
                    bindings,
                    list[earlier],
                ) != Some(owner),
        spec_first_owned_after(bindings, list, owner, after, from) is None ==> forall|at: int|
            from <= at < list.len() && (#[trigger] list[at]) > after ==> spec_owner(
                bindings,
                list[at],
            ) != Some(owner),
    decreases list.len() - from,
{
    if from < list.len() {
        lemma_first_owned_after(bindings, list, owner, after, from + 1);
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
