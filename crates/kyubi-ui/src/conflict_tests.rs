// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the keymap conflict findings in `kyubi_core::keys` (component
//! 15 of verification.md, KT-12 to KT-18), kept in the shell that will
//! consume them because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! They check that the specification says what was meant: the findings of
//! small keymaps against the rows of the table in ui-and-keyboard.md's
//! Conflict detection, written here with the standard library's searches,
//! the severities against that table's two columns, and the situations the
//! design names. The chords the OS reserves (KT-20, KT-22) are checked
//! against the design's five examples, by neither Verus role (D77).

use kyubi_core::keys::{
    BindingSeen, Chord, ChordKey, Finding, FindingKind, Layer, Match, Owner, Probe, Severity,
    System, conflict_findings, finding_severity, first_reserved, reserved_chord,
};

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

/// The table's rows that are read from the matcher, written apart from the
/// specification, in the order the findings come in.
fn wanted(bindings: &[BindingSeen], probes: &[Probe]) -> Vec<Finding> {
    let mut all = Vec::new();
    for (number, probe) in probes.iter().enumerate() {
        let matched = &probe.matched;
        // Two bindings for the same keys in the same stack from the same
        // layer, different actions.
        for (at, later) in matched.iter().enumerate() {
            let Some(mine) = owner(bindings, later.binding) else {
                continue;
            };
            let with = matched[..at].iter().find(|earlier| {
                owner(bindings, earlier.binding) == Some(mine)
                    && earlier.depth == later.depth
                    && bindings[earlier.binding].action != bindings[later.binding].action
            });
            if let Some(with) = with {
                all.push(Finding {
                    kind: FindingKind::Clash,
                    owner: mine,
                    probe: Some(number),
                    binding: later.binding,
                    other: Some(with.binding),
                });
            }
        }
        // A user binding overriding a default.
        if let Some(first) = matched.first()
            && let Some(winner) = bindings.get(first.binding)
            && winner.layer == Layer::User
        {
            let over = matched[1..].iter().find(|other| {
                bindings
                    .get(other.binding)
                    .is_some_and(|b| b.layer != Layer::User && b.action != winner.action)
            });
            if let Some(over) = over {
                all.push(Finding {
                    kind: FindingKind::Override,
                    owner: Owner::User,
                    probe: Some(number),
                    binding: first.binding,
                    other: Some(over.binding),
                });
            }
        }
        // A sequence that is both complete and a prefix.
        if probe.pending
            && let Some(first) = matched.first()
            && first.binding < bindings.len()
        {
            let owners: Vec<Option<Owner>> = matched
                .iter()
                .map(|m| m.binding)
                .chain(probe.longer.iter().copied())
                .map(|place| owner(bindings, place))
                .collect();
            let whose = [Owner::User, Owner::Shipped]
                .into_iter()
                .find(|whose| owners.contains(&Some(*whose)));
            if let Some(whose) = whose {
                all.push(Finding {
                    kind: FindingKind::Ambiguous,
                    owner: whose,
                    probe: Some(number),
                    binding: first.binding,
                    other: probe
                        .longer
                        .first()
                        .copied()
                        .filter(|&place| place < bindings.len()),
                });
            }
        }
        // A printable first keystroke, and a sequence, reachable in a stack
        // containing `Input`.
        let in_text = [
            (
                FindingKind::PrintableInText,
                probe.in_text && probe.printable_first,
            ),
            (
                FindingKind::SequenceInText,
                probe.in_text && probe.strokes >= 2,
            ),
        ];
        for (kind, applies) in in_text {
            for reached in matched.iter().filter(|_| applies) {
                if let Some(mine) = owner(bindings, reached.binding) {
                    all.push(Finding {
                        kind,
                        owner: mine,
                        probe: Some(number),
                        binding: reached.binding,
                        other: None,
                    });
                }
            }
        }
    }
    // An action bound only in stacks where no view handles it.
    for place in 0..bindings.len() {
        let handled = probes
            .iter()
            .flat_map(|probe| &probe.matched)
            .any(|m| m.binding == place && m.handled);
        if let Some(mine) = owner(bindings, place)
            && !handled
        {
            all.push(Finding {
                kind: FindingKind::Unhandled,
                owner: mine,
                probe: None,
                binding: place,
                other: None,
            });
        }
    }
    all
}

/// Every keymap of up to `longest` bindings from the four layers and two
/// actions.
fn keymaps(longest: usize) -> Vec<Vec<BindingSeen>> {
    let kinds: Vec<BindingSeen> = LAYERS
        .into_iter()
        .flat_map(|layer| [1, 2].map(|action| BindingSeen { layer, action }))
        .collect();
    let mut all = vec![Vec::new()];
    let mut last = all.clone();
    for _ in 0..longest {
        let mut next = Vec::new();
        for keymap in &last {
            for kind in &kinds {
                let mut longer = keymap.clone();
                longer.push(*kind);
                next.push(longer);
            }
        }
        all.extend(next.iter().cloned());
        last = next;
    }
    all
}

/// Every list of up to `longest` matches of the bindings at places 0 to
/// `places`, the last of which a keymap of `places` bindings does not hold,
/// at two depths, handled and not.
fn match_lists(places: usize, longest: usize) -> Vec<Vec<Match>> {
    let mut kinds = Vec::new();
    for binding in 0..=places {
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
    let mut all = vec![Vec::new()];
    let mut last = all.clone();
    for _ in 0..longest {
        let mut next = Vec::new();
        for list in &last {
            for kind in &kinds {
                let mut longer = list.clone();
                longer.push(*kind);
                next.push(longer);
            }
        }
        all.extend(next.iter().cloned());
        last = next;
    }
    all
}

fn probe(matched: &[Match], pending: bool, longer: &[usize], text: (bool, bool, usize)) -> Probe {
    Probe {
        in_text: text.0,
        printable_first: text.1,
        strokes: text.2,
        matched: matched.to_vec(),
        pending,
        longer: longer.to_vec(),
    }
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

/// KT-13 to KT-18: one probe of every keymap of up to two bindings, with
/// every list of up to two matches, pending or not, with and without a
/// longer binding, under each of the five stack facts, gives the findings
/// of the table's rows.
#[test]
fn one_probe_gives_the_tables_rows() {
    for bindings in keymaps(2) {
        let longers: [&[usize]; 4] = [&[], &[0], &[1], &[2]];
        for matched in match_lists(bindings.len(), 2) {
            for pending in [false, true] {
                for longer in longers {
                    for text in TEXTS {
                        let probes = [probe(&matched, pending, longer, text)];
                        assert_eq!(
                            conflict_findings(&bindings, &probes),
                            wanted(&bindings, &probes),
                            "{bindings:?} {probes:?}"
                        );
                    }
                }
            }
        }
    }
}

/// KT-13, KT-17, KT-18: keymaps of three bindings with three matches in
/// one probe, and two probes together, where a binding handled in one
/// probe is handled.
#[test]
fn longer_lists_and_two_probes_give_the_tables_rows() {
    let keymaps = keymaps(3);
    for bindings in keymaps.iter().filter(|keymap| keymap.len() == 3).step_by(3) {
        for matched in match_lists(3, 3).iter().step_by(7) {
            let probes = [probe(matched, true, &[1, 2], (true, true, 2))];
            assert_eq!(
                conflict_findings(bindings, &probes),
                wanted(bindings, &probes),
                "{bindings:?} {probes:?}"
            );
        }
    }
    let lists = match_lists(2, 2);
    for bindings in keymaps.iter().filter(|keymap| keymap.len() == 2) {
        for (at, first) in lists.iter().enumerate().step_by(5) {
            for second in lists.iter().skip(at % 3).step_by(11) {
                let probes = [
                    probe(first, false, &[], (true, true, 1)),
                    probe(second, true, &[0], (false, false, 2)),
                ];
                assert_eq!(
                    conflict_findings(bindings, &probes),
                    wanted(bindings, &probes),
                    "{bindings:?} {probes:?}"
                );
            }
        }
    }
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
    BindingSeen { layer, action }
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

/// KT-15 to KT-17: prefixes, text inputs and bindings no view handles.
#[test]
fn prefixes_text_and_unhandled_bindings() {
    use FindingKind as K;
    use Severity::{Error, Warning};
    let outside = (false, true, 1);
    let none: [(K, Option<Severity>, usize); 0] = [];

    // `g` complete and `g g` bound too, both shipped: an error. With the
    // longer one the user's: a warning.
    let shipped = [binding(Layer::Defaults, 1), binding(Layer::Defaults, 2)];
    let short = [matched(0, 3)];
    assert_eq!(
        found(&shipped, probe(&short, true, &[1], outside)),
        [(K::Ambiguous, Some(Error), 0)]
    );
    assert_eq!(found(&shipped, probe(&short, false, &[1], outside)), none);
    let user_longer = [binding(Layer::Defaults, 1), binding(Layer::User, 2)];
    assert_eq!(
        found(&user_longer, probe(&short, true, &[1], outside)),
        [(K::Ambiguous, Some(Warning), 0)]
    );
    // Between two bindings of the component library: nothing.
    let components = [binding(Layer::Components, 1), binding(Layer::Components, 2)];
    assert_eq!(found(&components, probe(&short, true, &[1], outside)), none);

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
    let seen = [probe(&not_handled, false, &[], outside)];
    assert_eq!(
        unhandled(&two, &seen),
        [(0, Owner::Shipped), (1, Owner::User)]
    );
    let both = [
        probe(&not_handled, false, &[], outside),
        probe(&short, false, &[], outside),
    ];
    assert_eq!(unhandled(&two, &both), [(1, Owner::User)]);
    let no_owner: [(usize, Owner); 0] = [];
    assert_eq!(unhandled(&components, &[]), no_owner);
    assert_eq!(
        finding_severity(K::Unhandled, Owner::Shipped),
        Some(Warning)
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
