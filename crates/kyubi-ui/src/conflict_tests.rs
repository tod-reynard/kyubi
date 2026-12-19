// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the keymap conflict findings in `kyubi_core::keys` (component
//! 15 of verification.md, KT-12 to KT-18), kept in the shell that will
//! consume them because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! They check that the specification says what was meant, by neither
//! Verus role and apart from it: from ui-and-keyboard.md's Conflict
//! detection (step 2 and the table, as amended on 2026-12-19) and from
//! `gpui-pre` 0.3.14's matcher (`src/keymap.rs`).
//!
//! Two oracles are written. One reads a probe's lists the way the design
//! reads the matcher's answers, for exhaustive runs over small keymaps
//! with every list the shell could give and some it never does (a place
//! the keymap does not hold). The other is built from small real
//! `gpui::Keymap`s of `g`, `g g` and `g x` in two depths of context, the
//! four layers tagged with their `KeyBindingMetaIndex`, and `false`
//! (`NoAction`) and `unbind` (`Unbind`) entries: it asks the keymap what
//! typing does (which binding typing the short sequence runs at once,
//! whether it waits a second, which longer binding typing its own keys
//! runs, which binding alone keeps the wait, where a binding runs), not
//! the probe's lists. The probes come from the library calls step 2 names,
//! and every one of them is held to the shell's conversion invariants.
//! The situations the design and the amendment name are written out with
//! their findings. The severities are checked against the table's two
//! columns, and the chords the OS reserves (KT-20, KT-22) against the
//! design's five examples (D77).

use std::cmp::Reverse;
use std::rc::Rc;

use gpui::{
    Action, KeyBinding, KeyBindingMetaIndex, KeyContext, Keymap, Keystroke, NoAction, Unbind,
    is_no_action, is_unbind,
};
use kyubi_core::keys::{
    BindingSeen, Chord, ChordKey, Finding, FindingKind, Layer, Match, Owner, Probe, Severity,
    System, conflict_findings, finding_severity, first_reserved, reserved_chord,
};

gpui::actions!(
    kyubi_test,
    [
        /// The first action of the conflict checker's test keymaps, which
        /// every view of their stacks handles.
        ConflictFirst,
        /// The second action of the conflict checker's test keymaps, which
        /// only the view of the deeper stack handles.
        ConflictSecond,
    ]
);

const LAYERS: [Layer; 4] = [
    Layer::Components,
    Layer::Defaults,
    Layer::Module,
    Layer::User,
];

/// Whose a binding is: the table's column, and nobody's for the component
/// library and for a place the keymap does not hold.
fn owner(bindings: &[BindingSeen], place: usize) -> Option<Owner> {
    match bindings.get(place)?.layer {
        Layer::Components => None,
        Layer::Defaults | Layer::Module => Some(Owner::Shipped),
        Layer::User => Some(Owner::User),
    }
}

// ---------------------------------------------------------------------
// The table's rows, shared by both oracles once each has its facts.

/// The first two rows of one probe. A clash: a binding that loses to the
/// first binding above it at its depth that is of its column and has
/// another action, shown on the one that loses. An override: the winning
/// binding the user's, over the first binding after it that is not the
/// user's and has another action, shown on the user's. `runs` holds the
/// place and depth of each binding the sequence matches, the one that
/// wins first.
fn shadowing(bindings: &[BindingSeen], probe: usize, runs: &[(usize, usize)]) -> Vec<Finding> {
    let action = |place: usize| bindings.get(place).map(|b| b.action);
    let mut found = Vec::new();
    for (later, &(loser, depth)) in runs.iter().enumerate() {
        let Some(column) = owner(bindings, loser) else {
            continue;
        };
        let above = runs[..later].iter().find(|&&(winner, winner_depth)| {
            winner_depth == depth
                && owner(bindings, winner) == Some(column)
                && action(winner) != action(loser)
        });
        if let Some(&(winner, _)) = above {
            found.push(Finding {
                kind: FindingKind::Clash,
                owner: column,
                probe: Some(probe),
                binding: loser,
                other: Some(winner),
            });
        }
    }
    let Some((&(winner, _), rest)) = runs.split_first() else {
        return found;
    };
    let users = |place: usize| bindings.get(place).map(|b| b.layer == Layer::User);
    let below = rest
        .iter()
        .find(|&&(place, _)| users(place) == Some(false) && action(place) != action(winner));
    if users(winner) == Some(true)
        && let Some(&(overridden, _)) = below
    {
        found.push(Finding {
            kind: FindingKind::Override,
            owner: Owner::User,
            probe: Some(probe),
            binding: winner,
            other: Some(overridden),
        });
    }
    found
}

/// The ambiguity of a complete sequence, shown on the binding that wins,
/// `runs[0]`, and none when that is a place the keymap does not hold.
/// `longer` lists the longer bindings typing their own keys runs, in
/// GPUI's precedence order (unreachable, or waited for); `keeping`, where
/// only GPUI's flag shows the wait, the bindings bound after the winning
/// one that keep it, in the keymap's order. It is the user's when the
/// user's file has any of these bindings, else kyubi's when kyubi ships
/// any, and none when only the component library's are there. It names
/// the first of `keeping` that is its owner's, and otherwise the first of
/// `longer`, nothing where that is a place the keymap does not hold.
fn ambiguity(
    bindings: &[BindingSeen],
    probe: usize,
    runs: &[usize],
    longer: &[usize],
    keeping: Option<&[usize]>,
) -> Option<Finding> {
    let held = |place: &usize| *place < bindings.len();
    let winner = *runs.first().filter(|place| held(place))?;
    let owners: Vec<Owner> = runs
        .iter()
        .chain(longer)
        .chain(keeping.unwrap_or(&[]))
        .filter_map(|&place| owner(bindings, place))
        .collect();
    let whose = if owners.contains(&Owner::User) {
        Owner::User
    } else if owners.contains(&Owner::Shipped) {
        Owner::Shipped
    } else {
        return None;
    };
    let named = match keeping {
        Some(keeping) => keeping
            .iter()
            .copied()
            .find(|&place| owner(bindings, place) == Some(whose)),
        None => longer.first().copied().filter(held),
    };
    Some(Finding {
        kind: FindingKind::Ambiguous,
        owner: whose,
        probe: Some(probe),
        binding: winner,
        other: named,
    })
}

/// The two text rows of one probe, on each binding the sequence matches,
/// the printable rows first.
fn text_rows(
    bindings: &[BindingSeen],
    probe: usize,
    facts: (bool, bool, usize),
    runs: &[usize],
) -> Vec<Finding> {
    let (in_text, printable_first, strokes) = facts;
    let mut rows = Vec::new();
    for (kind, applies) in [
        (FindingKind::PrintableInText, in_text && printable_first),
        (FindingKind::SequenceInText, in_text && strokes >= 2),
    ] {
        if !applies {
            continue;
        }
        for &place in runs {
            if let Some(whose) = owner(bindings, place) {
                rows.push(Finding {
                    kind,
                    owner: whose,
                    probe: Some(probe),
                    binding: place,
                    other: None,
                });
            }
        }
    }
    rows
}

/// The last row for one binding: reported when no view handles it where
/// it runs, unless it is a `false` or `unbind` entry, or it applies in
/// some stack and is disabled in every stack it applies in. `applies`
/// counts the probes it applies in and `disabled` those of them it is
/// disabled in.
fn unhandled_row(
    bindings: &[BindingSeen],
    place: usize,
    handled: bool,
    applies: usize,
    disabled: usize,
) -> Option<Finding> {
    let whose = owner(bindings, place)?;
    if bindings[place].disables || handled || (applies > 0 && disabled == applies) {
        return None;
    }
    Some(Finding {
        kind: FindingKind::Unhandled,
        owner: whose,
        probe: None,
        binding: place,
        other: None,
    })
}

// ---------------------------------------------------------------------
// The oracle over a probe's lists.

/// The table's rows read from the matcher's answers as step 2 describes
/// them, probe by probe and then binding by binding.
///
/// A sequence is ambiguous when it is complete and either GPUI waits for
/// a longer binding (`pending`) or `longer` lists one, whichever was bound
/// first: a listed longer binding is either waited for or, when GPUI does
/// not wait, unreachable. Where only the flag shows the wait (no listed
/// longer binding is bound after the winning one), the bindings that keep
/// it are among those that extend the sequence and are bound after the
/// winning one.
fn wanted(bindings: &[BindingSeen], probes: &[Probe]) -> Vec<Finding> {
    let mut found = Vec::new();
    for (at, probe) in probes.iter().enumerate() {
        let runs: Vec<(usize, usize)> =
            probe.matched.iter().map(|m| (m.binding, m.depth)).collect();
        found.extend(shadowing(bindings, at, &runs));
        let runs = places(&probe.matched);
        let Some(&winner) = runs.first() else {
            continue;
        };
        let held = |place: &usize| *place < bindings.len();
        let listed: Vec<usize> = probe.longer.iter().copied().filter(held).collect();
        if probe.pending || !listed.is_empty() {
            let flag_alone = probe.pending && !listed.iter().any(|&place| place > winner);
            let keeping: Option<Vec<usize>> = flag_alone.then(|| {
                probe
                    .extending
                    .iter()
                    .copied()
                    .filter(|&place| held(&place) && place > winner)
                    .collect()
            });
            found.extend(ambiguity(
                bindings,
                at,
                &runs,
                &probe.longer,
                keeping.as_deref(),
            ));
        }
        let facts = (probe.in_text, probe.printable_first, probe.strokes);
        found.extend(text_rows(bindings, at, facts, &runs));
    }
    for place in 0..bindings.len() {
        let matched_in = |probe: &Probe| probe.matched.iter().any(|m| m.binding == place);
        let handled = probes.iter().any(|probe| {
            probe
                .matched
                .iter()
                .any(|m| m.binding == place && m.handled)
        });
        let applies = probes
            .iter()
            .filter(|probe| probe.complete.contains(&place) || matched_in(probe))
            .count();
        let disabled = probes
            .iter()
            .filter(|probe| probe.complete.contains(&place) && !matched_in(probe))
            .count();
        found.extend(unhandled_row(bindings, place, handled, applies, disabled));
    }
    found
}

/// The four layers, two actions, and entries that disable and that do
/// not.
fn kinds() -> Vec<BindingSeen> {
    LAYERS
        .into_iter()
        .flat_map(|layer| {
            [(1, false), (2, false), (1, true), (2, true)].map(|(action, disables)| BindingSeen {
                layer,
                action,
                disables,
            })
        })
        .collect()
}

/// Every list of up to `longest` of `kinds`.
fn lists_of<T: Clone>(kinds: &[T], longest: usize) -> Vec<Vec<T>> {
    let mut all = vec![Vec::new()];
    let mut last = all.clone();
    for _ in 0..longest {
        let mut next = Vec::new();
        for list in &last {
            for kind in kinds {
                let mut longer = list.clone();
                longer.push(kind.clone());
                next.push(longer);
            }
        }
        all.extend(next.iter().cloned());
        last = next;
    }
    all
}

/// Every keymap of up to `longest` bindings of the kinds.
fn keymaps(longest: usize) -> Vec<Vec<BindingSeen>> {
    lists_of(&kinds(), longest)
}

/// The places a probe's lists may name: the keymap's bindings that are not
/// `false` or `unbind` entries, which the shell never lists, and the first
/// place the keymap does not hold.
fn usable(bindings: &[BindingSeen]) -> Vec<usize> {
    (0..=bindings.len())
        .filter(|&place| bindings.get(place).is_none_or(|b| !b.disables))
        .collect()
}

/// Every list of up to `longest` matches of distinct usable places, in any
/// order, at two depths, handled and not.
fn match_lists(bindings: &[BindingSeen], longest: usize) -> Vec<Vec<Match>> {
    let mut kinds = Vec::new();
    for binding in usable(bindings) {
        for depth in [1, 2] {
            for handled in [false, true] {
                kinds.push(Match {
                    binding,
                    depth,
                    handled,
                });
            }
        }
    }
    lists_of(&kinds, longest)
        .into_iter()
        .filter(|list| {
            let places = places(list);
            joined(&places, &[]).len() == places.len()
        })
        .collect()
}

/// `longer` lists from `from`: none, each place, and each two in the
/// matcher's order (the later bound first, at one depth).
fn longer_lists(from: &[usize]) -> Vec<Vec<usize>> {
    let mut lists = vec![Vec::new()];
    lists.extend(from.iter().map(|&place| vec![place]));
    for (at, &first) in from.iter().enumerate() {
        for &second in &from[at + 1..] {
            lists.push(vec![second, first]);
        }
    }
    lists
}

/// Places added to a list from `from`: none, each place, and each two of
/// them (two of different owners where the keymap's layers differ).
fn extra_places(from: &[usize]) -> Vec<Vec<usize>> {
    let mut lists = vec![Vec::new()];
    lists.extend(from.iter().map(|&place| vec![place]));
    for (at, &first) in from.iter().enumerate() {
        for &second in &from[at + 1..] {
            lists.push(vec![first, second]);
        }
    }
    lists
}

/// The places of two lists together, in the keymap's order, each once.
fn joined(one: &[usize], other: &[usize]) -> Vec<usize> {
    let mut places: Vec<usize> = one.iter().chain(other).copied().collect();
    places.sort_unstable();
    places.dedup();
    places
}

/// The places of `all` not in `taken`.
fn without(all: &[usize], taken: &[usize]) -> Vec<usize> {
    all.iter()
        .copied()
        .filter(|place| !taken.contains(place))
        .collect()
}

fn places(matched: &[Match]) -> Vec<usize> {
    matched.iter().map(|m| m.binding).collect()
}

/// A choice among `len` that moves with `turn`, apart from the loop
/// beside it.
fn pick(turn: usize, salt: usize, len: usize) -> usize {
    (turn.wrapping_mul(0x9E37_79B9).wrapping_add(salt) >> 5) % len
}

fn full_probe(
    matched: &[Match],
    pending: bool,
    longer: &[usize],
    complete: &[usize],
    extending: &[usize],
    text: (bool, bool, usize),
) -> Probe {
    Probe {
        in_text: text.0,
        printable_first: text.1,
        strokes: text.2,
        matched: matched.to_vec(),
        pending,
        longer: longer.to_vec(),
        complete: complete.to_vec(),
        extending: extending.to_vec(),
    }
}

fn probe(matched: &[Match], pending: bool, longer: &[usize], text: (bool, bool, usize)) -> Probe {
    full_probe(matched, pending, longer, &[], &[], text)
}

/// A probe the shell could give but for the place the keymap does not
/// hold: `longer` within `extending`, `matched` within `complete`, no
/// place both complete and extending. Its other lists and stack facts are
/// chosen by `turn`.
fn rotated_probe(bindings: &[BindingSeen], matched: &[Match], turn: usize, salt: usize) -> Probe {
    let rest = without(&usable(bindings), &places(matched));
    let longers = longer_lists(&rest);
    let longer = &longers[pick(turn, salt, longers.len())];
    let extras = extra_places(&without(&rest, longer));
    let extending = joined(longer, &extras[pick(turn, salt + 1, extras.len())]);
    let extras = extra_places(&without(&rest, &extending));
    let complete = joined(
        &places(matched),
        &extras[pick(turn, salt + 2, extras.len())],
    );
    let pending = pick(turn, salt + 3, 2) == 1;
    let text = TEXTS[pick(turn, salt + 4, TEXTS.len())];
    full_probe(matched, pending, longer, &complete, &extending, text)
}

/// The stack and sequence facts tried: outside text, a printable key in
/// text, a chord sequence in text, and a printable sequence in text.
const TEXTS: [(bool, bool, usize); 5] = [
    (false, true, 2),
    (true, false, 1),
    (true, true, 1),
    (true, false, 2),
    (true, true, 3),
];

/// The runs' disagreements between the proved body and an oracle, a few of
/// them shown.
#[derive(Default)]
struct Tally {
    tried: usize,
    wrong: usize,
    shown: Vec<String>,
}

impl Tally {
    fn record(&mut self, got: &[Finding], want: &[Finding], what: impl FnOnce() -> String) {
        self.tried += 1;
        if got != want {
            self.wrong += 1;
            if self.shown.len() < 12 {
                self.shown
                    .push(format!("{}\n  body:   {got:?}\n  oracle: {want:?}", what()));
            }
        }
    }

    fn check(&mut self, bindings: &[BindingSeen], probes: &[Probe]) {
        let got = conflict_findings(bindings, probes);
        let want = wanted(bindings, probes);
        self.record(&got, &want, || format!("{bindings:?}\n  {probes:?}"));
    }

    fn assert_none(&self, run: &str) {
        assert!(self.tried > 0, "{run}: nothing tried");
        assert!(
            self.wrong == 0,
            "{run}: {} of {} differ:\n{}",
            self.wrong,
            self.tried,
            self.shown.join("\n")
        );
    }
}

/// KT-13 to KT-18: one probe of every keymap of up to two bindings, each
/// a `false` or `unbind` entry or not, with every list of up to one match,
/// pending or not, every `longer` list and every `extending` list around
/// it, each with a place the keymap does not hold and two places of
/// different owners where there are, and a `complete` list around the
/// match, gives the findings of the table's rows.
#[test]
fn one_probe_gives_the_tables_rows() {
    let mut tally = Tally::default();
    let mut turn = 0_usize;
    for bindings in keymaps(2) {
        let all = usable(&bindings);
        for matched in match_lists(&bindings, 1) {
            let rest = without(&all, &places(&matched));
            for pending in [false, true] {
                for longer in longer_lists(&rest) {
                    for extra in extra_places(&without(&rest, &longer)) {
                        turn += 1;
                        let extending = joined(&longer, &extra);
                        let extras = extra_places(&without(&rest, &extending));
                        let complete =
                            joined(&places(&matched), &extras[pick(turn, 1, extras.len())]);
                        let text = TEXTS[pick(turn, 2, TEXTS.len())];
                        let probes = [full_probe(
                            &matched, pending, &longer, &complete, &extending, text,
                        )];
                        tally.check(&bindings, &probes);
                    }
                }
            }
        }
    }
    tally.assert_none("one probe, one match");
}

/// KT-13, KT-14, KT-18: two matches in one probe, of every keymap of up to
/// two bindings, with the other lists and stack facts varied with them.
#[test]
fn two_matches_give_the_tables_rows() {
    let mut tally = Tally::default();
    let mut turn = 0_usize;
    for bindings in keymaps(2) {
        for matched in match_lists(&bindings, 2).iter().filter(|m| m.len() == 2) {
            for _ in 0..4 {
                turn += 1;
                let probes = [rotated_probe(&bindings, matched, turn, 3)];
                tally.check(&bindings, &probes);
            }
        }
    }
    tally.assert_none("one probe, two matches");
}

/// KT-17 with two probes at once: every keymap of two bindings, each probe
/// with up to one match, handled or not, and a `complete` list around it,
/// so that a binding disabled in one stack (complete there, not matched)
/// and matched, handled or not, in the other is covered, as is one
/// disabled in both and one that applies in neither.
#[test]
fn two_probes_give_the_tables_rows() {
    let mut tally = Tally::default();
    for bindings in keymaps(2).into_iter().filter(|k| k.len() == 2) {
        let mut shapes = Vec::new();
        for matched in match_lists(&bindings, 1) {
            let mut extras = vec![Vec::new()];
            let rest = without(&usable(&bindings), &places(&matched));
            extras.extend(rest.into_iter().map(|place| vec![place]));
            for extra in extras {
                let complete = joined(&places(&matched), &extra);
                shapes.push((matched.clone(), complete));
            }
        }
        for (first, first_complete) in &shapes {
            for (second, second_complete) in &shapes {
                let probes = [
                    full_probe(first, false, &[], first_complete, &[], (false, true, 1)),
                    full_probe(second, false, &[], second_complete, &[], (false, true, 1)),
                ];
                tally.check(&bindings, &probes);
            }
        }
    }
    tally.assert_none("two probes");
}

/// KT-13, KT-15, KT-17, KT-18: keymaps of three bindings with up to three
/// matches in one probe, where `extending` can hold two bindings of
/// different owners beside a match, and two probes with every list,
/// sampled.
#[test]
fn longer_lists_and_two_full_probes_give_the_tables_rows() {
    let mut tally = Tally::default();
    let mut turn = 0_usize;
    let keymaps = keymaps(3);
    for bindings in keymaps.iter().filter(|k| k.len() == 3).step_by(5) {
        for matched in match_lists(bindings, 3).iter().step_by(3) {
            turn += 1;
            let probes = [rotated_probe(bindings, matched, turn, 7)];
            tally.check(bindings, &probes);
        }
    }
    for bindings in keymaps.iter().filter(|k| k.len() == 2) {
        let lists = match_lists(bindings, 2);
        for (at, first) in lists.iter().enumerate().step_by(5) {
            for second in lists.iter().skip(at % 3).step_by(11) {
                turn += 1;
                let probes = [
                    rotated_probe(bindings, first, turn, 20),
                    rotated_probe(bindings, second, turn, 30),
                ];
                tally.check(bindings, &probes);
            }
        }
    }
    tally.assert_none("three bindings, and two full probes");
}

/// KT-12: the severities are the table's two columns.
#[test]
fn the_severities_are_the_designs_table() {
    use FindingKind as K;
    use Severity::{Error, Info, Warning};
    let table = [
        (K::Clash, Some(Error), Some(Warning)),
        (K::Override, None, Some(Info)),
        (K::Ambiguous, Some(Error), Some(Warning)),
        (K::PrintableInText, Some(Error), Some(Warning)),
        (K::SequenceInText, Some(Error), Some(Warning)),
        (K::UnknownAction, Some(Error), Some(Error)),
        (K::Deprecated, Some(Error), Some(Warning)),
        (K::Reserved, Some(Error), Some(Warning)),
        (K::Unhandled, Some(Warning), Some(Warning)),
    ];
    for (kind, shipped, user) in table {
        assert_eq!(finding_severity(kind, Owner::Shipped), shipped, "{kind:?}");
        assert_eq!(finding_severity(kind, Owner::User), user, "{kind:?}");
    }
}

fn binding(layer: Layer, action: u64) -> BindingSeen {
    BindingSeen {
        layer,
        action,
        disables: false,
    }
}

fn matched(binding: usize, depth: usize) -> Match {
    Match {
        binding,
        depth,
        handled: true,
    }
}

/// What one probe finds, with each finding's severity and the binding it is
/// shown on. Bindings no view handles are left out: a keymap's other
/// bindings match in probes these cases do not write.
fn found(bindings: &[BindingSeen], probe: Probe) -> Vec<(FindingKind, Option<Severity>, usize)> {
    conflict_findings(bindings, &[probe])
        .into_iter()
        .filter(|f| f.kind != FindingKind::Unhandled)
        .map(|f| (f.kind, finding_severity(f.kind, f.owner), f.binding))
        .collect()
}

/// The bindings no view handles, with each finding's owner.
fn unhandled(bindings: &[BindingSeen], probes: &[Probe]) -> Vec<(usize, Owner)> {
    conflict_findings(bindings, probes)
        .into_iter()
        .filter(|f| f.kind == FindingKind::Unhandled)
        .map(|f| (f.binding, f.owner))
        .collect()
}

/// KT-13, KT-14: the situations the design names. Two spellings of one
/// keystroke and two predicates that match one panel meet in one probe.
#[test]
fn the_designs_situations() {
    use FindingKind as K;
    use Severity::{Error, Info, Warning};
    let outside = (false, true, 1);
    let none: [(K, Option<Severity>, usize); 0] = [];

    // A module binds a key the defaults bind, in a predicate that matches
    // the same panel at the same depth: the later one is reported.
    let shipped = [binding(Layer::Defaults, 1), binding(Layer::Module, 2)];
    let both = [matched(1, 4), matched(0, 4)];
    assert_eq!(
        found(&shipped, probe(&both, false, &[], outside)),
        [(K::Clash, Some(Error), 0)]
    );
    // The same action twice is no clash.
    let same = [binding(Layer::Defaults, 1), binding(Layer::Module, 1)];
    assert_eq!(found(&same, probe(&both, false, &[], outside)), none);
    // A deeper binding over a shallower one is the matcher's precedence.
    let nested = [matched(0, 5), matched(1, 4)];
    assert_eq!(found(&shipped, probe(&nested, false, &[], outside)), none);
    // Kyubi's `enter` under `Composer > Input` over the component
    // library's `Input` binding, at one depth: no finding.
    let over_components = [binding(Layer::Components, 1), binding(Layer::Defaults, 2)];
    assert_eq!(
        found(&over_components, probe(&both, false, &[], outside)),
        none
    );
    // A user binding over a default, and over the component library's.
    for layer in [Layer::Components, Layer::Defaults, Layer::Module] {
        let user_over = [binding(layer, 1), binding(Layer::User, 2)];
        assert_eq!(
            found(&user_over, probe(&both, false, &[], outside)),
            [(K::Override, Some(Info), 1)]
        );
        // Below a deeper default the user's binding overrides nothing.
        let below = [matched(0, 5), matched(1, 4)];
        assert_eq!(found(&user_over, probe(&below, false, &[], outside)), none);
    }
    // Two bindings of the user's file clash as a warning.
    let users = [binding(Layer::User, 1), binding(Layer::User, 2)];
    assert_eq!(
        found(&users, probe(&both, false, &[], outside)),
        [(K::Clash, Some(Warning), 0)]
    );
}

/// KT-15 to KT-17 on a probe written out: prefixes, text inputs and
/// bindings no view handles.
#[test]
fn prefixes_text_and_unhandled_bindings() {
    use FindingKind as K;
    use Severity::{Error, Warning};
    let outside = (false, true, 1);
    let none: [(K, Option<Severity>, usize); 0] = [];

    // `g` complete and `g g` bound too, both shipped: an error, whether
    // GPUI waits for `g g` or runs `g` at once and `g g` is unreachable.
    // With the longer one the user's: a warning.
    let shipped = [binding(Layer::Defaults, 1), binding(Layer::Defaults, 2)];
    let short = [matched(0, 3)];
    assert_eq!(
        found(&shipped, probe(&short, true, &[1], outside)),
        [(K::Ambiguous, Some(Error), 0)]
    );
    assert_eq!(
        found(&shipped, probe(&short, false, &[1], outside)),
        [(K::Ambiguous, Some(Error), 0)]
    );
    let user_longer = [binding(Layer::Defaults, 1), binding(Layer::User, 2)];
    assert_eq!(
        found(&user_longer, probe(&short, true, &[1], outside)),
        [(K::Ambiguous, Some(Warning), 0)]
    );
    assert_eq!(
        found(&user_longer, probe(&short, false, &[1], outside)),
        [(K::Ambiguous, Some(Warning), 0)]
    );
    // GPUI waits, and only the flag shows it: the longer binding bound
    // after `g` that extends it is the user's. When GPUI does not wait and
    // lists no longer binding, a binding that extends `g` is disabled at
    // its full length: nothing.
    let flag_alone = full_probe(&short, true, &[], &[0], &[1], outside);
    assert_eq!(
        found(&user_longer, flag_alone),
        [(K::Ambiguous, Some(Warning), 0)]
    );
    let dead = full_probe(&short, false, &[], &[0], &[1], outside);
    assert_eq!(found(&user_longer, dead), none);
    // Between two bindings of the component library: nothing.
    let components = [binding(Layer::Components, 1), binding(Layer::Components, 2)];
    assert_eq!(found(&components, probe(&short, true, &[1], outside)), none);
    assert_eq!(
        found(&components, probe(&short, false, &[1], outside)),
        none
    );

    // A bare `j` reachable in a text input; `ctrl-w h` reachable there;
    // `j k` is both.
    let one = [binding(Layer::Defaults, 1)];
    assert_eq!(
        found(&one, probe(&short, false, &[], (true, true, 1))),
        [(K::PrintableInText, Some(Error), 0)]
    );
    assert_eq!(
        found(&one, probe(&short, false, &[], (true, false, 2))),
        [(K::SequenceInText, Some(Error), 0)]
    );
    assert_eq!(
        found(&one, probe(&short, false, &[], (true, true, 2))),
        [
            (K::PrintableInText, Some(Error), 0),
            (K::SequenceInText, Some(Error), 0)
        ]
    );
    assert_eq!(
        found(&one, probe(&short, false, &[], (true, false, 1))),
        none
    );
    let mine = [binding(Layer::User, 1)];
    assert_eq!(
        found(&mine, probe(&short, false, &[], (true, true, 1))),
        [(K::PrintableInText, Some(Warning), 0)]
    );

    // A binding whose predicate matches no stack, and one that matches
    // only where no view handles its action; a binding some view handles
    // in one stack is handled.
    let not_handled = [Match {
        binding: 0,
        depth: 3,
        handled: false,
    }];
    let two = [binding(Layer::Module, 1), binding(Layer::User, 2)];
    assert_eq!(
        unhandled(&two, &[]),
        [(0, Owner::Shipped), (1, Owner::User)]
    );
    let seen = [full_probe(&not_handled, false, &[], &[0], &[], outside)];
    assert_eq!(
        unhandled(&two, &seen),
        [(0, Owner::Shipped), (1, Owner::User)]
    );
    let both = [
        full_probe(&not_handled, false, &[], &[0], &[], outside),
        full_probe(&short, false, &[], &[0], &[], outside),
    ];
    assert_eq!(unhandled(&two, &both), [(1, Owner::User)]);
    // Disabled in every stack it applies in: complete there, matched
    // nowhere. A `false` or `unbind` entry is none either.
    let disabled = [
        full_probe(&[], false, &[], &[0], &[], outside),
        full_probe(&[], false, &[], &[0, 1], &[], outside),
    ];
    let no_owner: [(usize, Owner); 0] = [];
    assert_eq!(unhandled(&two, &disabled), no_owner);
    let off = [BindingSeen {
        layer: Layer::User,
        action: 3,
        disables: true,
    }];
    assert_eq!(unhandled(&off, &[]), no_owner);
    // Disabled in one stack, matched where no view handles it in another:
    // a warning, as Q375 is answered (a).
    let partly = [
        full_probe(&[], false, &[], &[0], &[], outside),
        full_probe(&not_handled, false, &[], &[0], &[], outside),
    ];
    assert_eq!(unhandled(&two[..1], &partly), [(0, Owner::Shipped)]);
    assert_eq!(unhandled(&components, &[]), no_owner);
    assert_eq!(
        finding_severity(K::Unhandled, Owner::Shipped),
        Some(Warning)
    );
}

// ---------------------------------------------------------------------
// Small real keymaps.

/// What an entry of a test keymap binds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Does {
    First,
    Second,
    /// A `false` entry, GPUI's `zed::NoAction`.
    Off,
    /// An `unbind` entry naming the first action, `zed::Unbind`.
    UnbindFirst,
    /// An `unbind` entry naming the second action.
    UnbindSecond,
}

/// One entry of a test keymap: its keystrokes, its predicate, the layer
/// it comes from and what it binds.
#[derive(Clone, Copy, Debug)]
struct Entry {
    layer: Layer,
    keys: &'static str,
    context: &'static str,
    does: Does,
}

const fn entry(layer: Layer, keys: &'static str, context: &'static str, does: Does) -> Entry {
    Entry {
        layer,
        keys,
        context,
        does,
    }
}

/// The stacks tried: a shallow one, and a deeper one under it. `A` matches
/// at depth 1 in both, `B` at depth 2 in the deeper one only.
const STACKS: [&[&str]; 2] = [&["A"], &["A", "B"]];

/// The `KeyBindingMetaIndex` the loader tags a layer with: the user's file
/// 0 or none, which GPUI reads as 0, and every other layer larger, the
/// later loaded the smaller. A `false` entry disables the bindings of its
/// own layer and of weaker ones (`resolve_bindings_for_input`).
fn meta(layer: Layer, user: Option<u32>) -> Option<KeyBindingMetaIndex> {
    match layer {
        Layer::Components => Some(3),
        Layer::Defaults => Some(2),
        Layer::Module => Some(1),
        Layer::User => user,
    }
    .map(KeyBindingMetaIndex)
}

fn key_binding(entry: Entry, user: Option<u32>) -> KeyBinding {
    let context = Some(entry.context);
    let binding = match entry.does {
        Does::First => KeyBinding::new(entry.keys, ConflictFirst, context),
        Does::Second => KeyBinding::new(entry.keys, ConflictSecond, context),
        Does::Off => KeyBinding::new(entry.keys, NoAction, context),
        Does::UnbindFirst => {
            let named = ConflictFirst::name_for_type().into();
            KeyBinding::new(entry.keys, Unbind(named), context)
        }
        Does::UnbindSecond => {
            let named = ConflictSecond::name_for_type().into();
            KeyBinding::new(entry.keys, Unbind(named), context)
        }
    };
    match meta(entry.layer, user) {
        Some(meta) => binding.with_meta(meta),
        None => binding,
    }
}

/// The binding as the checker reads it, with the shell's number for its
/// action.
fn seen(entry: Entry) -> BindingSeen {
    let (action, disables) = match entry.does {
        Does::First => (1, false),
        Does::Second => (2, false),
        Does::Off => (3, true),
        Does::UnbindFirst => (4, true),
        Does::UnbindSecond => (5, true),
    };
    BindingSeen {
        layer: entry.layer,
        action,
        disables,
    }
}

fn typed(keys: &'static str) -> Vec<Keystroke> {
    keys.split_whitespace()
        .map(|key| Keystroke::parse(key).expect("a keystroke"))
        .collect()
}

fn context_stack(names: &[&str]) -> Vec<KeyContext> {
    names
        .iter()
        .map(|name| KeyContext::parse(name).expect("a context"))
        .collect()
}

/// Whether a binding is a `false` or an `unbind` entry.
fn disabling(binding: &KeyBinding) -> bool {
    is_no_action(binding.action()) || is_unbind(binding.action())
}

/// The depth at which a binding applies in a stack, as the matcher
/// computes it, or none where it does not.
fn depth_in(binding: &KeyBinding, stack: &[KeyContext]) -> Option<usize> {
    match binding.predicate() {
        Some(predicate) => predicate.depth_of(stack),
        None => Some(stack.len()),
    }
}

/// Whether the view of a stack handles an action: the first everywhere,
/// the second only in the deeper stack.
fn handles(action: &dyn Action, names: &[&str]) -> bool {
    action.as_any().is::<ConflictFirst>()
        || (action.as_any().is::<ConflictSecond>() && names.contains(&"B"))
}

/// The place in the keymap of a binding the matcher returned. The matcher
/// returns clones, which share the original's predicate; every test entry
/// has its own.
fn place_of(keymap: &Keymap, found: &KeyBinding) -> usize {
    let same = |binding: &KeyBinding| match (binding.predicate(), found.predicate()) {
        (Some(one), Some(other)) => {
            Rc::ptr_eq(&one, &other)
                && binding.action().partial_eq(found.action())
                && binding.meta() == found.meta()
        }
        _ => false,
    };
    let first = keymap
        .bindings()
        .position(same)
        .expect("a binding of the keymap");
    let last = keymap
        .bindings()
        .rposition(same)
        .expect("a binding of the keymap");
    assert_eq!(first, last, "one binding of the keymap");
    first
}

/// The keystroke sequences of the keymap, each once, in its order.
fn sequences(entries: &[Entry]) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = Vec::new();
    for entry in entries {
        if !keys.contains(&entry.keys) {
            keys.push(entry.keys);
        }
    }
    keys
}

/// The shell's conversion: one probe for each stack and each sequence, from
/// `bindings_for_input`, `possible_next_bindings_for_input`, and
/// `Keymap::bindings()` with `match_keystrokes` and `depth_of`.
fn shell_probes(entries: &[Entry], keymap: &Keymap, stacks: &[&[&str]]) -> Vec<Probe> {
    let mut probes = Vec::new();
    for names in stacks {
        let stack = context_stack(names);
        for keys in sequences(entries) {
            let input = typed(keys);
            let (runs, pending) = keymap.bindings_for_input(input.as_slice(), &stack);
            let matched = runs
                .iter()
                .map(|binding| Match {
                    binding: place_of(keymap, binding),
                    depth: depth_in(binding, &stack).expect("a match applies"),
                    handled: handles(binding.action(), names),
                })
                .collect();
            let longer = keymap
                .possible_next_bindings_for_input(&input, &stack)
                .iter()
                .map(|binding| place_of(keymap, binding))
                .collect();
            let listed = |extends: bool| -> Vec<usize> {
                keymap
                    .bindings()
                    .enumerate()
                    .filter(|(_, binding)| {
                        !disabling(binding)
                            && binding.match_keystrokes(input.as_slice()) == Some(extends)
                            && depth_in(binding, &stack).is_some()
                    })
                    .map(|(place, _)| place)
                    .collect()
            };
            let first = input.first().expect("a keystroke");
            let modifiers = &first.modifiers;
            probes.push(Probe {
                in_text: names.contains(&"Input"),
                printable_first: !modifiers.control
                    && !modifiers.alt
                    && !modifiers.platform
                    && first.key.chars().count() == 1,
                strokes: input.len(),
                matched,
                pending,
                longer,
                complete: listed(false),
                extending: listed(true),
            });
        }
    }
    probes
}

/// KT-18's conversion invariants of the shell, which the core does not
/// rely on: every place is one the keymap holds and none is a `false` or
/// `unbind` entry; `longer` within `extending`; `matched` within
/// `complete`; `complete` and `extending` in the keymap's order, each
/// place once, and no place in both.
fn assert_converted(bindings: &[BindingSeen], probe: &Probe, what: &dyn std::fmt::Debug) {
    let held = |place: &usize| bindings.get(*place).is_some_and(|b| !b.disables);
    let ascending = |list: &[usize]| list.windows(2).all(|two| two[0] < two[1]);
    assert!(
        probe.matched.iter().all(|m| held(&m.binding))
            && probe.longer.iter().all(held)
            && probe.complete.iter().all(held)
            && probe.extending.iter().all(held),
        "a place not held or a disabling entry: {what:?} {probe:?}"
    );
    assert!(
        probe
            .longer
            .iter()
            .all(|place| probe.extending.contains(place)),
        "longer not within extending: {what:?} {probe:?}"
    );
    assert!(
        probe
            .matched
            .iter()
            .all(|m| probe.complete.contains(&m.binding)),
        "matched not within complete: {what:?} {probe:?}"
    );
    assert!(
        ascending(probe.complete.as_slice()) && ascending(probe.extending.as_slice()),
        "not in the keymap's order: {what:?} {probe:?}"
    );
    assert!(
        probe
            .complete
            .iter()
            .all(|place| !probe.extending.contains(place)),
        "a place both complete and extending: {what:?} {probe:?}"
    );
}

/// Whether the binding at `place` alone keeps typing `input` waiting: the
/// keymap cut to the binding that wins, it, and the `false` and `unbind`
/// entries of its keys, in their order.
fn keeps_the_wait(
    entries: &[Entry],
    keymap: &Keymap,
    winner: usize,
    place: usize,
    input: &[Keystroke],
    stack: &[KeyContext],
) -> bool {
    let cut: Vec<KeyBinding> = keymap
        .bindings()
        .enumerate()
        .filter(|&(at, binding)| {
            at == winner
                || at == place
                || (disabling(binding) && entries[at].keys == entries[place].keys)
        })
        .map(|(_, binding)| binding.clone())
        .collect();
    Keymap::new(cut).bindings_for_input(input, stack).1
}

/// The table's rows from what typing does in the keymap, apart from the
/// probe's lists: for each stack and sequence, the bindings typing it
/// runs and whether GPUI waits a second; which longer binding typing its
/// own keys runs (unreachable when GPUI does not wait, waited for when it
/// does); and, when none of those is bound after the winning binding, the
/// longer bindings that alone keep the wait. Then, for each binding, the
/// stacks it applies in, whether typing its keys runs it there, and
/// whether the view there handles its action.
fn from_the_keymap(
    entries: &[Entry],
    keymap: &Keymap,
    bindings: &[BindingSeen],
    stacks: &[&[&str]],
) -> Vec<Finding> {
    let mut found = Vec::new();
    let mut at = 0;
    for names in stacks {
        let stack = context_stack(names);
        for keys in sequences(entries) {
            let input = typed(keys);
            let (runs, waits) = keymap.bindings_for_input(input.as_slice(), &stack);
            let runs: Vec<(usize, usize)> = runs
                .iter()
                .map(|b| (place_of(keymap, b), depth_in(b, &stack).expect("applies")))
                .collect();
            found.extend(shadowing(bindings, at, &runs));
            if let Some(&(winner, _)) = runs.first() {
                let complete: Vec<usize> = runs.iter().map(|&(place, _)| place).collect();
                let mut runs_whole = Vec::new();
                let mut keeps_wait = Vec::new();
                for (place, binding) in keymap.bindings().enumerate() {
                    if disabling(binding)
                        || binding.match_keystrokes(input.as_slice()) != Some(true)
                        || depth_in(binding, &stack).is_none()
                    {
                        continue;
                    }
                    let own = typed(entries[place].keys);
                    let (whole, _) = keymap.bindings_for_input(own.as_slice(), &stack);
                    if whole.iter().any(|b| place_of(keymap, b) == place) {
                        let depth = depth_in(binding, &stack).expect("applies");
                        runs_whole.push((Reverse(depth), Reverse(place)));
                    }
                    if place > winner
                        && keeps_the_wait(entries, keymap, winner, place, &input, &stack)
                    {
                        keeps_wait.push(place);
                    }
                }
                // GPUI ranks the deepest first, then the latest bound.
                runs_whole.sort_unstable();
                let runs_whole: Vec<usize> = runs_whole
                    .into_iter()
                    .map(|(_, Reverse(place))| place)
                    .collect();
                if waits || !runs_whole.is_empty() {
                    let waits_for_one = runs_whole.iter().any(|&place| place > winner);
                    let keeping = (waits && !waits_for_one).then_some(keeps_wait);
                    found.extend(ambiguity(
                        bindings,
                        at,
                        &complete,
                        &runs_whole,
                        keeping.as_deref(),
                    ));
                }
                let first = &input[0];
                let printable = !first.modifiers.control
                    && !first.modifiers.alt
                    && !first.modifiers.platform
                    && first.key.chars().count() == 1;
                let facts = (names.contains(&"Input"), printable, input.len());
                found.extend(text_rows(bindings, at, facts, &complete));
            }
            at += 1;
        }
    }
    for (place, (entry, binding)) in entries.iter().zip(keymap.bindings()).enumerate() {
        let own = typed(entry.keys);
        let mut applies = 0;
        let mut disabled = 0;
        let mut handled = false;
        for names in stacks {
            let stack = context_stack(names);
            if depth_in(binding, &stack).is_none() {
                continue;
            }
            applies += 1;
            let (runs, _) = keymap.bindings_for_input(own.as_slice(), &stack);
            if runs.iter().any(|b| place_of(keymap, b) == place) {
                handled |= handles(binding.action(), names);
            } else {
                disabled += 1;
            }
        }
        found.extend(unhandled_row(bindings, place, handled, applies, disabled));
    }
    found
}

/// One test keymap: GPUI's, the checker's bindings, the shell's probes,
/// each held to the conversion invariants, the proved body's findings and
/// the keymap oracle's.
struct Tried {
    bindings: Vec<BindingSeen>,
    body: Vec<Finding>,
    oracle: Vec<Finding>,
}

fn tried(entries: &[Entry], stacks: &[&[&str]], user: Option<u32>) -> Tried {
    let keymap = Keymap::new(entries.iter().map(|&e| key_binding(e, user)).collect());
    let bindings: Vec<BindingSeen> = entries.iter().map(|&e| seen(e)).collect();
    let probes = shell_probes(entries, &keymap, stacks);
    for probe in &probes {
        assert_converted(&bindings, probe, &entries);
    }
    Tried {
        body: conflict_findings(&bindings, &probes),
        oracle: from_the_keymap(entries, &keymap, &bindings, stacks),
        bindings,
    }
}

/// Every entry of `g`, `g g` and `g x`, in `A` and `B`, from each layer,
/// binding either action, `false`, or `unbind` of either action.
fn vocabulary() -> Vec<Entry> {
    let mut words = Vec::new();
    for keys in ["g", "g g", "g x"] {
        for context in ["A", "B"] {
            for layer in LAYERS {
                for does in [
                    Does::First,
                    Does::Second,
                    Does::Off,
                    Does::UnbindFirst,
                    Does::UnbindSecond,
                ] {
                    words.push(entry(layer, keys, context, does));
                }
            }
        }
    }
    words
}

/// A deterministic draw.
fn draw(seed: &mut u64, len: usize) -> usize {
    *seed = seed
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    usize::try_from(*seed >> 33).expect("31 bits fit") % len
}

/// KT-13 to KT-18 on real keymaps: every keymap of one or two entries of
/// the vocabulary, and a deterministic sample of three and four, in both
/// stacks, with the user's layer tagged 0 and untagged in turn. The
/// probes the library calls give hold to the shell's conversion
/// invariants, and the proved body finds what typing in the keymap says.
#[test]
fn real_keymaps_give_what_typing_does() {
    let words = vocabulary();
    let mut tally = Tally::default();
    let mut try_one = |entries: &[Entry], turn: usize| {
        let user = if turn.is_multiple_of(2) {
            Some(0)
        } else {
            None
        };
        let tried = tried(entries, &STACKS, user);
        let bindings = &tried.bindings;
        tally.record(&tried.body, &tried.oracle, || {
            format!("{entries:?} user meta {user:?}\n  {bindings:?}")
        });
    };
    let mut turn = 0;
    for &one in &words {
        turn += 1;
        try_one(&[one], turn);
        for &two in &words {
            turn += 1;
            try_one(&[one, two], turn);
        }
    }
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    for (length, count) in [(3, 20_000), (4, 6_000)] {
        for _ in 0..count {
            turn += 1;
            let entries: Vec<Entry> = (0..length)
                .map(|_| words[draw(&mut seed, words.len())])
                .collect();
            try_one(&entries, turn);
        }
    }
    tally.assert_none("real keymaps");
}

/// A finding as the situations write it: its kind, owner and severity,
/// its probe, the binding it is shown on and the other it names.
type Row = (
    FindingKind,
    Owner,
    Option<Severity>,
    Option<usize>,
    usize,
    Option<usize>,
);

fn rows(found: &[Finding]) -> Vec<Row> {
    found
        .iter()
        .map(|f| {
            let severity = finding_severity(f.kind, f.owner);
            (f.kind, f.owner, severity, f.probe, f.binding, f.other)
        })
        .collect()
}

/// The findings of a situation, from the proved body and from the keymap
/// oracle, each against the rows written out.
fn assert_situation(
    what: &str,
    entries: &[Entry],
    stacks: &[&[&str]],
    user: Option<u32>,
    expected: &[Row],
) {
    let tried = tried(entries, stacks, user);
    assert_eq!(rows(&tried.oracle), expected, "oracle: {what}");
    assert_eq!(rows(&tried.body), expected, "proved body: {what}");
}

/// An ambiguity row: an error for kyubi's, a warning for the user's.
fn ambiguous(whose: Owner, probe: usize, binding: usize, other: usize) -> Row {
    let severity = match whose {
        Owner::Shipped => Severity::Error,
        Owner::User => Severity::Warning,
    };
    (
        FindingKind::Ambiguous,
        whose,
        Some(severity),
        Some(probe),
        binding,
        Some(other),
    )
}

/// A binding no view handles: a warning in either column.
fn not_handled(whose: Owner, binding: usize) -> Row {
    (
        FindingKind::Unhandled,
        whose,
        Some(Severity::Warning),
        None,
        binding,
        None,
    )
}

/// KT-15 as amended on 2026-12-19, in the situations the amendment and the
/// audit name, on real keymaps typed in the deeper stack. The probes come
/// in the order of the keymap's sequences.
#[test]
fn ambiguities_the_amendment_names() {
    use Does::{First, Off, UnbindFirst, UnbindSecond};
    use Layer::{Components as C, Defaults as D, Module as M, User as U};
    use Owner::{Shipped, User};
    let deep: &[&[&str]] = &[&["A", "B"]];
    let none: &[Row] = &[];

    // `g` and `g g` in both orders. The short one bound first arms the
    // wait; bound second it runs at once and `g g` can never be typed,
    // which the rule as frozen on 2026-12-07 did not find. Kyubi's are an
    // error, the user's a warning, and the user's on either side make it
    // the user's (the audit's keymap: kyubi's `g g`, then the user's `g`).
    for (short, long, whose) in [
        (D, D, Shipped),
        (U, U, User),
        (D, U, User),
        (U, D, User),
        (M, D, Shipped),
    ] {
        let short_first = [
            entry(short, "g", "A", First),
            entry(long, "g g", "A", First),
        ];
        assert_situation(
            &format!("{short:?} g, then {long:?} g g"),
            &short_first,
            deep,
            Some(0),
            &[ambiguous(whose, 0, 0, 1)],
        );
        let long_first = [
            entry(long, "g g", "A", First),
            entry(short, "g", "A", First),
        ];
        assert_situation(
            &format!("{long:?} g g, then {short:?} g"),
            &long_first,
            deep,
            None,
            &[ambiguous(whose, 1, 1, 0)],
        );
    }

    // Over a default `q`, and over the component library's: the user's
    // `"q x": false` deeper, then `"q x"` shallower. GPUI waits for `q x`
    // and never runs it at its full length: the user's warning, naming
    // `q x`. The two entries the other way round clear the wait: nothing.
    for under in [D, C] {
        let flag_set = [
            entry(under, "q", "A", First),
            entry(U, "q x", "B", Off),
            entry(U, "q x", "A", First),
        ];
        assert_situation(
            &format!("{under:?} q, the user's q x off deeper first"),
            &flag_set,
            deep,
            Some(0),
            &[ambiguous(User, 0, 0, 2)],
        );
        let flag_cleared = [
            entry(under, "q", "A", First),
            entry(U, "q x", "A", First),
            entry(U, "q x", "B", Off),
        ];
        assert_situation(
            &format!("{under:?} q, the user's q x off deeper after"),
            &flag_cleared,
            deep,
            Some(0),
            none,
        );
    }

    // The component library's `g` and `g g`, then the user's `"g x"`
    // shallow and `"g x": false` deeper after it: the component library's
    // `g g` keeps the wait, the user's `g x` is dead. Nothing.
    let components_wait = [
        entry(C, "g", "A", First),
        entry(C, "g g", "A", First),
        entry(U, "g x", "A", First),
        entry(U, "g x", "B", Off),
    ];
    assert_situation(
        "the component library's g and g g, the user's dead g x",
        &components_wait,
        deep,
        Some(0),
        none,
    );

    // The component library's `g g` bound before its `g`, then the user's
    // `"g x": false` deeper and `"g x"` shallower: the user's `g x` keeps
    // the wait. The user's warning, naming `g x`.
    let users_wait = [
        entry(C, "g g", "A", First),
        entry(C, "g", "A", First),
        entry(U, "g x", "B", Off),
        entry(U, "g x", "A", First),
    ];
    assert_situation(
        "the component library's g g then g, the user's g x keeps the wait",
        &users_wait,
        deep,
        Some(0),
        &[ambiguous(User, 1, 1, 3)],
    );

    // Over the component library's `q`, a module's `"q y": false` deeper
    // and `"q y"` shallower, and the user's the same with `q x`: the
    // user's warning, naming `q x`. Without the user's: kyubi's error,
    // naming `q y`.
    let both = [
        entry(C, "q", "A", First),
        entry(M, "q y", "B", Off),
        entry(M, "q y", "A", First),
        entry(U, "q x", "B", Off),
        entry(U, "q x", "A", First),
    ];
    assert_situation(
        "a module's and the user's waits",
        &both,
        deep,
        Some(0),
        &[ambiguous(User, 0, 0, 4)],
    );
    assert_situation(
        "a module's wait",
        &both[..3],
        deep,
        None,
        &[ambiguous(Shipped, 0, 0, 2)],
    );

    // A later shallow `false` over a deeper `g g` clears the wait, and
    // `g g` still runs at its full length: unreachable, a finding.
    let shallow_off = [
        entry(D, "g", "A", First),
        entry(D, "g g", "B", First),
        entry(D, "g g", "A", Off),
    ];
    assert_situation(
        "a later shallow false over a deeper g g",
        &shallow_off,
        deep,
        Some(0),
        &[ambiguous(Shipped, 0, 0, 1)],
    );

    // An `unbind` of another action on `g g` clears the wait, and `g g`
    // still runs: unreachable, a finding. One of its own action takes it
    // out: nothing.
    let unbind_other = [
        entry(D, "g", "A", First),
        entry(D, "g g", "A", First),
        entry(D, "g g", "A", UnbindSecond),
    ];
    assert_situation(
        "an unbind of another action on g g",
        &unbind_other,
        deep,
        Some(0),
        &[ambiguous(Shipped, 0, 0, 1)],
    );
    let unbind_own = [
        entry(D, "g", "A", First),
        entry(D, "g g", "A", First),
        entry(D, "g g", "A", UnbindFirst),
    ];
    assert_situation(
        "an unbind of g g's own action",
        &unbind_own,
        deep,
        Some(0),
        none,
    );
}

/// KT-15 as amended, where only GPUI's flag shows the wait and a binding
/// that extends the sequence is bound before the winning one. GPUI sets
/// the flag only for a longer binding bound after the winning complete
/// one (`resolve_bindings_for_input`; ui-and-keyboard.md, Conflict
/// detection, step 2), so a binding bound before it keeps no wait and
/// takes no part.
///
/// The user's `g g` and their `"g g": false` deeper, then the component
/// library's `g` and `g g`. Typing `g` in the deeper stack runs the
/// component library's `g`; GPUI waits a second for the component
/// library's `g g`, bound after it, which the user's `false` disables at
/// its full length, as it does the user's own `g g`. Only the component
/// library's bindings take part: nothing.
#[test]
fn a_binding_bound_before_the_winner_keeps_no_wait() {
    use Does::{First, Off};
    use Layer::{Components as C, User as U};
    let deep: &[&[&str]] = &[&["A", "B"]];
    let entries = [
        entry(U, "g g", "A", First),
        entry(U, "g g", "B", Off),
        entry(C, "g", "A", First),
        entry(C, "g g", "A", First),
    ];
    assert_situation(
        "the user's dead g g before the component library's g",
        &entries,
        deep,
        Some(0),
        &[],
    );
}

/// KT-17 as amended on 2026-12-19, in both stacks: the second action is
/// handled only in the deeper one.
#[test]
fn bindings_no_view_handles() {
    use Does::{First, Off, Second};
    use Layer::{Components as C, Defaults as D, User as U};
    use Owner::{Shipped, User};
    let none: &[Row] = &[];
    let shallow: &[&[&str]] = &[&["A"]];

    // A default the user disabled everywhere it applies, and the `false`
    // entry itself: nothing.
    let everywhere = [entry(D, "q", "A", Second), entry(U, "q", "A", Off)];
    assert_situation("disabled everywhere", &everywhere, &STACKS, Some(0), none);
    // Disabled in the deeper stack, where its view would handle it, and
    // left in the shallow one, where none does: a warning, as Q375 is
    // answered (a).
    let one_stack = [entry(D, "q", "A", Second), entry(U, "q", "B", Off)];
    assert_situation(
        "disabled in one stack, unhandled in the other",
        &one_stack,
        &STACKS,
        Some(0),
        &[not_handled(Shipped, 0)],
    );
    // Disabled in one stack and handled in the other: nothing.
    let handled = [entry(D, "q", "A", First), entry(U, "q", "B", Off)];
    assert_situation(
        "disabled in one stack, handled in the other",
        &handled,
        &STACKS,
        Some(0),
        none,
    );
    // A binding bound in no stack: a warning, kyubi's or the user's.
    assert_situation(
        "a default bound in no stack",
        &[entry(D, "q", "C", First)],
        &STACKS,
        Some(0),
        &[not_handled(Shipped, 0)],
    );
    assert_situation(
        "a user binding bound in no stack",
        &[entry(U, "q", "C", First)],
        &STACKS,
        None,
        &[not_handled(User, 0)],
    );
    // The component library's binding alone: nothing, bound in no stack or
    // where no view handles it.
    assert_situation(
        "the component library's binding in no stack",
        &[entry(C, "q", "C", First)],
        &STACKS,
        Some(0),
        none,
    );
    assert_situation(
        "the component library's binding no view handles",
        &[entry(C, "q", "A", Second)],
        shallow,
        Some(0),
        none,
    );
}

/// A keystroke of the modifiers named and a key, the function key not
/// held.
fn chord(control: bool, alt: bool, platform: bool, key: ChordKey) -> Chord {
    Chord {
        control,
        alt,
        shift: false,
        platform,
        function: false,
        key,
    }
}

/// KT-20 and KT-22, written by neither Verus role (D77) from the row "A
/// chord the OS reserves" of ui-and-keyboard.md's Conflict detection
/// table: its five examples, `alt-f4` and `alt-space` on Windows,
/// `cmd-space` and `cmd-tab` on macOS, and `ctrl-space` for switching the
/// input method, which the row names for no one system and so for each.
/// Each is reserved on its system, and a binding that starts with one has
/// its finding at its first keystroke, whatever follows.
///
/// Left out, as Q273 has no answer: every other row of the proposed
/// tables, whether an example is reserved on the other systems, a
/// keystroke with one modifier more, a reserved keystroke later in a
/// sequence, and one table for every Linux desktop. Left for the loader's
/// call: each keystroke as GPUI parses it, and kyubi's default bindings.
#[test]
fn kt20_the_designs_examples_are_reserved() {
    let examples = [
        (System::Windows, chord(false, true, false, ChordKey::F(4))),
        (System::Windows, chord(false, true, false, ChordKey::Space)),
        (System::MacOs, chord(false, false, true, ChordKey::Space)),
        (System::MacOs, chord(false, false, true, ChordKey::Tab)),
        (System::Windows, chord(true, false, false, ChordKey::Space)),
        (System::MacOs, chord(true, false, false, ChordKey::Space)),
        (System::Linux, chord(true, false, false, ChordKey::Space)),
    ];
    let plain_g = chord(false, false, false, ChordKey::Char('g'));
    for (os, example) in examples {
        assert!(reserved_chord(os, example), "{os:?} {example:?}");
        assert_eq!(first_reserved(os, &[example]), Some(0), "{os:?}");
        assert_eq!(first_reserved(os, &[example, plain_g]), Some(0), "{os:?}");
        assert_eq!(first_reserved(os, &[example, example]), Some(0), "{os:?}");
    }
    // A binding of no keystrokes has no reserved one.
    for os in [System::Windows, System::MacOs, System::Linux] {
        assert_eq!(first_reserved(os, &[]), None, "{os:?}");
    }
}
