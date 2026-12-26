// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Property tests of `kyubi_core::bot_button` (component 170 of
//! verification.md, BB-1 to BB-12; D77), kept in the shell that consumes it
//! because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by neither Verus role, from D921, MSC4604, the prose of component
//! 170, of BO-8 and of LA-1 to LA-5, and the public types and signatures,
//! without reading the specification functions, the contracts or the bodies.
//!
//! The rules are written apart here. Sets of the standard library say which
//! buttons are drawn and in which rows, the reasons why a press does nothing
//! stand in a table in D921's order, and a loop fills a form in.
//!
//! Where the prose is silent the test takes the core's answer, and a comment
//! that starts with "Silent" says so.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::iter::successors;

use kyubi_core::bot_button::{
    Audience, ButtonFacts, Deed, Gap, Given, MOST_BUTTONS, Press, PressFacts, Report, Stand, Why,
    address_opens, filled, has_form, placed, press, reported,
};
use kyubi_core::bot_command::ParameterFacts;
use kyubi_core::egress::{LinkAction, LinkFacts, NetworkPolicy, PanelPolicy, link_action_for};
use kyubi_core::send::PrivacyRead;
use proptest::prelude::*;
use proptest::sample::select;
use proptest::test_runner::{RngSeed, TestRunner};
use serde_json::{Value, json};

use super::buttons::{Allowed, Buttons, Does, Style};

/// The seed of every random test, so that each run tries the same cases.
const SEED: u64 = 170;

/// Runs `check` on `cases` random values.
fn random<S: Strategy>(
    cases: u32,
    strategy: S,
    check: impl Fn(S::Value) -> Result<(), TestCaseError>,
) {
    let config = ProptestConfig {
        cases,
        rng_seed: RngSeed::Fixed(SEED),
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    if let Err(error) = TestRunner::new(config).run(&strategy, check) {
        panic!("{error}");
    }
}

/// How often each kind of answer was seen, so that a test that never sees
/// one fails.
#[derive(Default)]
struct Tally(RefCell<BTreeMap<&'static str, usize>>);

impl Tally {
    fn count(&self, kind: &'static str) {
        *self.0.borrow_mut().entry(kind).or_default() += 1;
    }

    fn saw(&self, kinds: &[&'static str]) {
        let seen = self.0.borrow();
        for kind in kinds {
            assert!(seen.contains_key(kind), "never seen: {kind}, of {seen:?}");
        }
    }
}

/// Every list of up to `most` of the `items`, the shortest first.
fn lists<T: Copy>(items: &[T], most: usize) -> Vec<Vec<T>> {
    let mut all = vec![Vec::new()];
    let mut from = 0;
    for _ in 0..most {
        let to = all.len();
        for at in from..to {
            for &item in items {
                let mut longer = all[at].clone();
                longer.push(item);
                all.push(longer);
            }
        }
        from = to;
    }
    all
}

// The inputs. Each enum is walked from its first variant by a `match` with no
// wildcard, so that a variant added to it has to be given a place here.

const BOTH: [bool; 2] = [false, true];

fn every_given() -> Vec<Given> {
    let next = |given: &Given| match given {
        Given::Nothing => Some(Given::Fits),
        Given::Fits => Some(Given::Misfit),
        Given::Misfit => None,
    };
    successors(Some(Given::Nothing), next).collect()
}

fn every_audience() -> Vec<Audience> {
    let next = |audience: &Audience| match audience {
        Audience::Everybody => Some(Audience::Named { me: false }),
        Audience::Named { me: false } => Some(Audience::Named { me: true }),
        Audience::Named { me: true } => None,
    };
    successors(Some(Audience::Everybody), next).collect()
}

fn every_read() -> Vec<PrivacyRead> {
    let next = |read: &PrivacyRead| match read {
        PrivacyRead::Value(false) => Some(PrivacyRead::Value(true)),
        PrivacyRead::Value(true) => Some(PrivacyRead::Failed),
        PrivacyRead::Failed => Some(PrivacyRead::Absent),
        PrivacyRead::Absent => None,
    };
    successors(Some(PrivacyRead::Value(false)), next).collect()
}

fn every_report() -> Vec<Report> {
    let next = |report: &Report| match report {
        Report::Waits => Some(Report::Failed { recoverable: false }),
        Report::Failed { recoverable: false } => Some(Report::Failed { recoverable: true }),
        Report::Failed { recoverable: true } => Some(Report::Sent),
        Report::Sent => Some(Report::Gone),
        Report::Gone => None,
    };
    successors(Some(Report::Waits), next).collect()
}

fn every_policy() -> Vec<PanelPolicy> {
    let next = |policy: &NetworkPolicy| match policy {
        NetworkPolicy::Tor => Some(NetworkPolicy::TorExternal),
        NetworkPolicy::TorExternal => Some(NetworkPolicy::Proxy),
        NetworkPolicy::Proxy => Some(NetworkPolicy::Direct),
        NetworkPolicy::Direct => None,
    };
    let known = successors(Some(NetworkPolicy::Tor), next).flat_map(|policy| {
        BOTH.map(|require_tor| PanelPolicy::Known {
            policy,
            require_tor,
        })
    });
    known.chain([PanelPolicy::Unknown]).collect()
}

/// Every deed whose command, if it is one, has these parameters and values.
fn deeds<'a>(
    parameters: Option<&'a [ParameterFacts]>,
    given: &'a [Given],
) -> impl Iterator<Item = Deed<'a>> {
    let command = move |hidden| Deed::Command {
        parameters,
        given,
        hidden,
    };
    successors(Some(Deed::Nothing), move |deed| match deed {
        Deed::Nothing => Some(Deed::Unknown),
        Deed::Unknown => Some(Deed::Link { opens: false }),
        Deed::Link { opens: false } => Some(Deed::Link { opens: true }),
        Deed::Link { opens: true } => Some(Deed::Copy),
        Deed::Copy => Some(command(false)),
        Deed::Command { hidden: false, .. } => Some(command(true)),
        Deed::Command { hidden: true, .. } => None,
    })
}

/// Every combination of the facts of a press.
fn every_facts() -> Vec<PressFacts> {
    let (audiences, reads) = (every_audience(), every_read());
    let mut all = Vec::new();
    for bits in 0..1_u16 << 9 {
        let [
            pooled,
            latest,
            deleted,
            same_button,
            same_revision,
            on_server,
            joined,
            may_send,
            under_way,
        ] = std::array::from_fn(|at| bits >> at & 1 == 1);
        for &audience in &audiences {
            for &read_only in &reads {
                all.push(PressFacts {
                    audience,
                    pooled,
                    latest,
                    deleted,
                    same_button,
                    same_revision,
                    on_server,
                    joined,
                    may_send,
                    read_only,
                    under_way,
                });
            }
        }
    }
    all
}

fn parameter(key: u64, bits: u8) -> ParameterFacts {
    let [optional, readable, default_fits, typable] = std::array::from_fn(|at| bits >> at & 1 == 1);
    ParameterFacts {
        key,
        optional,
        readable,
        default_fits,
        typable,
    }
}

/// Parameters of every kind BO-8 tells apart, by the bits of [`parameter`]:
/// a required one; an optional one; optional ones that are left out, of a
/// type Kyubi does not know and of a key that is not typed; and a required
/// one of an unknown type and one whose default does not fit, with which no
/// command can be read.
const REQUIRED: u8 = 0b1110;
const OPTIONAL: u8 = 0b1111;
const UNKNOWN_OPTIONAL: u8 = 0b1001;
const UNTYPED_OPTIONAL: u8 = 0b0111;
const UNKNOWN_REQUIRED: u8 = 0b1000;
const BAD_DEFAULT: u8 = 0b1010;
const PARAMETERS: [u8; 6] = [
    REQUIRED,
    OPTIONAL,
    UNKNOWN_OPTIONAL,
    UNTYPED_OPTIONAL,
    UNKNOWN_REQUIRED,
    BAD_DEFAULT,
];

/// Parameters of these kinds, each with a key of its own.
fn keyed(kinds: &[u8]) -> Vec<ParameterFacts> {
    (100..)
        .zip(kinds)
        .map(|(key, &bits)| parameter(key, bits))
        .collect()
}

// BB-1 to BB-3: which buttons are drawn, and where.

/// What `placed` should answer: the place and the row of each button, and how
/// many more there are.
fn drawn(buttons: &[ButtonFacts]) -> (Vec<(usize, usize)>, usize) {
    let mut seen = HashSet::new();
    let mut places: Vec<usize> = (0..buttons.len()).collect();
    places.retain(|&at| buttons[at].label || buttons[at].icon);
    places.retain(|&at| buttons[at].id.is_some_and(|id| seen.insert(id)));
    let more = places.len().saturating_sub(50);
    places.truncate(50);
    let rows: Option<Vec<u64>> = buttons.iter().map(|button| button.row).collect();
    let rows = rows.filter(|rows| {
        rows.first().is_none_or(|&first| first == 1)
            && rows
                .windows(2)
                .all(|pair| pair[1].checked_sub(pair[0]).is_some_and(|step| step < 2))
    });
    let row_of = |at: usize| rows.as_ref().map_or(1, |rows| rows[at]);
    let used: BTreeSet<u64> = places.iter().map(|&at| row_of(at)).collect();
    let in_rows = places.iter().map(|&at| {
        let row = used.iter().position(|&row| row == row_of(at));
        (at, row.expect("a row of a button that is drawn"))
    });
    (in_rows.collect(), more)
}

fn places_alike(tally: &Tally, buttons: &[ButtonFacts]) {
    let answer = placed(buttons);
    let found: Vec<(usize, usize)> = answer.buttons.iter().map(|b| (b.at, b.row)).collect();
    let about = || {
        let facts = buttons.iter().map(|b| (b.id, b.label, b.icon, b.row));
        format!("{:?}", facts.collect::<Vec<_>>())
    };
    assert_eq!((found, answer.more), drawn(buttons), "{}", about());
    tally.count(match (answer.buttons.last(), answer.more) {
        (None, _) => "none",
        (Some(last), 0) if last.row == 0 => "one row",
        (Some(_), 0) => "several rows",
        (Some(last), _) if last.row == 0 => "too many in one row",
        (Some(_), _) => "too many in several rows",
    });
}

fn button(id: Option<u64>, label: bool, icon: bool, row: Option<u64>) -> ButtonFacts {
    ButtonFacts {
        id,
        label,
        icon,
        row,
    }
}

const ROWS: [Option<u64>; 6] = [None, Some(0), Some(1), Some(2), Some(3), Some(4)];

#[test]
fn short_lists_of_buttons_are_drawn_as_the_design_says() {
    let tally = Tally::default();
    let kinds: Vec<(Option<u64>, bool, bool)> = [None, Some(7), Some(0)]
        .into_iter()
        .flat_map(|id| BOTH.map(|label| BOTH.map(|icon| (id, label, icon))))
        .flatten()
        .collect();
    // Every list of up to three.
    let every: Vec<ButtonFacts> = kinds
        .iter()
        .flat_map(|&(id, label, icon)| ROWS.map(|row| button(id, label, icon, row)))
        .collect();
    for buttons in lists(&every, 3) {
        places_alike(&tally, &buttons);
    }
    // Of four: every choice of rows with some kinds of buttons, and every
    // choice of buttons with some rows.
    let four = |kinds: &[(Option<u64>, bool, bool)], rows: &[Option<u64>]| {
        let buttons: Vec<ButtonFacts> = (kinds.iter().zip(rows))
            .map(|(&(id, label, icon), &row)| button(id, label, icon, row))
            .collect();
        places_alike(&tally, &buttons);
    };
    let some = [
        (None, true, true),
        (Some(7), true, false),
        (Some(7), false, false),
        (Some(0), false, true),
    ];
    let rows = lists(&ROWS, 4);
    for kinds in lists(&some, 4).iter().filter(|kinds| kinds.len() == 4) {
        for rows in rows.iter().filter(|rows| rows.len() == 4) {
            four(kinds, rows);
        }
    }
    let held = [[1, 1, 1, 1], [1, 1, 2, 2], [1, 2, 2, 3], [1, 2, 3, 4]];
    for kinds in lists(&kinds, 4).iter().filter(|kinds| kinds.len() == 4) {
        for rows in held {
            four(kinds, &rows.map(Some));
        }
        four(kinds, &[None; 4]);
    }
    tally.saw(&["none", "one row", "several rows"]);
}

#[test]
fn long_lists_of_buttons_are_drawn_as_the_design_says() {
    let tally = Tally::default();
    // Each entry with whether it starts a row. In half of the lists the rows
    // hold, and in the others one row is another.
    let id = prop_oneof![
        1 => Just(None),
        2 => (0_u64..12).prop_map(Some),
        12 => any::<u64>().prop_map(Some),
    ];
    let shown = select(vec![
        (true, false),
        (true, true),
        (false, true),
        (true, false),
        (false, false),
    ]);
    let entries = prop::collection::vec((id, shown, prop::bool::weighted(0.2)), 0..=120);
    let wrong = prop_oneof![
        Just(None),
        Just(Some(0)),
        (1_u64..60).prop_map(Some),
        Just(Some(u64::MAX)),
    ];
    let breaks = prop::option::of((any::<prop::sample::Index>(), wrong));
    random(6_000, (entries, breaks), |(entries, breaks)| {
        let mut row = 1;
        let mut buttons = Vec::new();
        for (at, (id, (label, icon), next)) in entries.into_iter().enumerate() {
            row += u64::from(next && at > 0);
            buttons.push(button(id, label, icon, Some(row)));
        }
        if let Some((at, wrong)) = breaks
            && !buttons.is_empty()
        {
            let at = at.index(buttons.len());
            buttons[at].row = wrong;
        }
        places_alike(&tally, &buttons);
        Ok(())
    });
    tally.saw(&[
        "none",
        "one row",
        "several rows",
        "too many in one row",
        "too many in several rows",
    ]);
}

/// "The first 50 buttons", at the number itself.
#[test]
fn fifty_buttons_are_drawn_and_the_others_counted() {
    assert_eq!(MOST_BUTTONS, 50);
    for many in [49, 50, 51, 52, 1_000] {
        let buttons: Vec<ButtonFacts> = (0..many)
            .map(|id| button(Some(id), true, false, Some(id + 1)))
            .collect();
        let answer = placed(&buttons);
        let shown = buttons.len().min(50);
        assert_eq!(answer.more, buttons.len() - shown);
        let places: Vec<_> = answer.buttons.iter().map(|b| (b.at, b.row)).collect();
        assert_eq!(places, (0..shown).map(|at| (at, at)).collect::<Vec<_>>());
    }
}

// BB-9 and BB-10: forms.

/// BO-8: whether each parameter that a command keeps is optional, in order;
/// `None` where the command cannot be read.
fn fields(parameters: &[ParameterFacts]) -> Option<Vec<bool>> {
    let mut keys = HashSet::new();
    let mut fields = Vec::new();
    for one in parameters {
        if !keys.insert(one.key) || (one.readable && !one.default_fits) {
            return None;
        }
        match (one.readable, one.optional) {
            (false, false) => return None,
            (false, true) => {}
            (true, true) if !one.typable => {}
            (true, optional) => fields.push(optional),
        }
    }
    Some(fields)
}

/// What `filled` should answer.
fn sent(parameters: &[ParameterFacts], given: &[Given]) -> Result<Vec<usize>, Gap> {
    let fields = fields(parameters).ok_or(Gap::NoSuchForm)?;
    if fields.len() != given.len() {
        return Err(Gap::NoSuchForm);
    }
    let mut sent = Vec::new();
    for (field, (optional, given)) in fields.into_iter().zip(given).enumerate() {
        match given {
            Given::Fits => sent.push(field),
            Given::Nothing if optional => {}
            Given::Nothing => return Err(Gap::Missing { field }),
            Given::Misfit => return Err(Gap::Misfit { field }),
        }
    }
    Ok(sent)
}

fn fills_alike(tally: &Tally, parameters: &[ParameterFacts], given: &[Given]) {
    let answer = filled(parameters, given);
    assert!(
        answer == sent(parameters, given),
        "{} given for {}: {}",
        said(given),
        told(parameters),
        match &answer {
            Ok(fields) => format!("{fields:?}"),
            Err(gap) => gap_said(*gap),
        }
    );
    tally.count(match answer {
        Ok(fields) if fields.is_empty() => "nothing to send",
        Ok(fields) if fields.len() < given.len() => "some left empty",
        Ok(_) => "all sent",
        Err(Gap::NoSuchForm) => "no such form",
        Err(Gap::Missing { .. }) => "missing",
        Err(Gap::Misfit { .. }) => "misfit",
    });
}

fn gap_said(gap: Gap) -> String {
    match gap {
        Gap::NoSuchForm => "no such form".to_owned(),
        Gap::Missing { field } => format!("{field} missing"),
        Gap::Misfit { field } => format!("{field} misfit"),
    }
}

fn said(given: &[Given]) -> String {
    let word = |given: &Given| match given {
        Given::Nothing => "nothing",
        Given::Fits => "fits",
        Given::Misfit => "misfit",
    };
    format!("{:?}", given.iter().map(word).collect::<Vec<_>>())
}

fn told(parameters: &[ParameterFacts]) -> String {
    let facts = parameters.iter().map(|p| {
        format!(
            "{}: optional {}, readable {}, default {}, typable {}",
            p.key, p.optional, p.readable, p.default_fits, p.typable
        )
    });
    format!("{:?}", facts.collect::<Vec<_>>())
}

const FORMS: [&str; 6] = [
    "nothing to send",
    "some left empty",
    "all sent",
    "no such form",
    "missing",
    "misfit",
];

#[test]
fn forms_are_filled_in_as_the_design_says() {
    let tally = Tally::default();
    let given = lists(&every_given(), 5);
    for kinds in lists(&PARAMETERS, 4) {
        let parameters = keyed(&kinds);
        for given in &given {
            fills_alike(&tally, &parameters, given);
        }
    }
    // Every parameter there can be, with one key or two.
    let every: Vec<ParameterFacts> = (0..2)
        .flat_map(|key| (0..16).map(move |bits| parameter(key, bits)))
        .collect();
    for parameters in lists(&every, 2) {
        for given in given.iter().filter(|given| given.len() < 4) {
            fills_alike(&tally, &parameters, given);
        }
    }
    tally.saw(&FORMS);
}

#[test]
fn long_forms_are_filled_in_as_the_design_says() {
    let tally = Tally::default();
    let kinds = prop_oneof![
        20 => select(vec![REQUIRED, OPTIONAL, UNKNOWN_OPTIONAL, UNTYPED_OPTIONAL]),
        1 => 0_u8..16,
    ];
    // Values that mostly fill the field they stand in.
    let given = prop::collection::vec((0_u8..40, select(every_given())), 16);
    let forms = (
        prop::collection::vec(kinds, 0..14),
        given,
        prop_oneof![8 => Just(0_isize), 1 => -1_isize..=1],
        prop::option::weighted(0.1, any::<(prop::sample::Index, prop::sample::Index)>()),
    );
    random(20_000, forms, |(kinds, values, off, twice)| {
        let mut parameters = keyed(&kinds);
        let kept = fields(&parameters).unwrap_or_default();
        let many = kept.len().saturating_add_signed(off);
        let given: Vec<Given> = (values.into_iter().take(many).enumerate())
            .map(|(at, (sort, any))| match sort {
                0 => any,
                1..20 if kept.get(at) == Some(&true) => Given::Nothing,
                _ => Given::Fits,
            })
            .collect();
        if let Some((one, other)) = twice
            && !parameters.is_empty()
        {
            let key = parameters[one.index(kinds.len())].key;
            parameters[other.index(kinds.len())].key = key;
        }
        fills_alike(&tally, &parameters, &given);
        Ok(())
    });
    tally.saw(&FORMS);
}

// BB-4 to BB-7: what a press does.

/// What a press on `deed` should do.
fn does(deed: Deed<'_>, facts: PressFacts) -> Press {
    // Of a command: what it keeps, or `None` where it cannot be read.
    let (command, kept, given) = match deed {
        Deed::Nothing | Deed::Unknown | Deed::Link { .. } | Deed::Copy => (false, None, &[][..]),
        Deed::Command {
            parameters, given, ..
        } => (true, parameters.and_then(fields), given),
    };
    let from_a_form = !given.is_empty();
    let another_form = match &kept {
        Some(fields) => from_a_form && fields.len() != given.len(),
        // Silent: whether a form for parameters that can no longer be read has
        // "more or fewer fields" than the command keeps.
        None => false,
    };
    let named = match facts.audience {
        Audience::Everybody => true,
        Audience::Named { me } => me,
    };
    let read_only = match facts.read_only {
        PrivacyRead::Value(set) => set,
        PrivacyRead::Failed => true,
        // Silent: whether an account without settings counts as "that setting
        // unread".
        PrivacyRead::Absent => false,
    };
    // D921 and BB-4: each reason with what makes it hold, the first first.
    let reasons = [
        (matches!(deed, Deed::Nothing), Why::NoAction),
        (matches!(deed, Deed::Unknown), Why::UnknownAction),
        (!named, Why::ForOthers),
        (facts.pooled, Why::Shared),
        (!facts.latest || facts.deleted, Why::Outdated),
        (
            !facts.same_button || !(facts.same_revision || from_a_form) || another_form,
            Why::Changed,
        ),
        (matches!(deed, Deed::Link { opens: false }), Why::Address),
        (command && kept.is_none(), Why::Unreadable),
        (command && !facts.on_server, Why::NotOnServer),
        (
            command && (!facts.joined || !facts.may_send || read_only),
            Why::CannotWrite,
        ),
        (command && facts.under_way, Why::UnderWay),
    ];
    if let Some((_, why)) = reasons.into_iter().find(|&(holds, _)| holds) {
        return Press::Off(why);
    }
    match deed {
        Deed::Nothing | Deed::Unknown => unreachable!("a reason holds"),
        Deed::Link { .. } => Press::Open,
        Deed::Copy => Press::Copy,
        Deed::Command {
            parameters: Some(parameters),
            given,
            hidden,
        } if sent(parameters, given).is_ok() => Press::Send { hidden },
        Deed::Command { .. } => Press::Form,
    }
}

fn press_said(press: Press) -> &'static str {
    match press {
        Press::Off(Why::NoAction) => "no action",
        Press::Off(Why::UnknownAction) => "unknown action",
        Press::Off(Why::ForOthers) => "for others",
        Press::Off(Why::Shared) => "shared",
        Press::Off(Why::Outdated) => "outdated",
        Press::Off(Why::Changed) => "changed",
        Press::Off(Why::Address) => "address",
        Press::Off(Why::Unreadable) => "unreadable",
        Press::Off(Why::NotOnServer) => "not on the server",
        Press::Off(Why::CannotWrite) => "cannot write",
        Press::Off(Why::UnderWay) => "under way",
        Press::Open => "open",
        Press::Copy => "copy",
        Press::Form => "form",
        Press::Send { hidden: false } => "send",
        Press::Send { hidden: true } => "send without a message",
    }
}

/// The parameters of the commands that are pressed: none, one and several,
/// some that are left out and some with which the command cannot be read.
fn pressed_parameters() -> Vec<Option<Vec<ParameterFacts>>> {
    let mut all = vec![None];
    all.extend(lists(&PARAMETERS, 1).iter().map(|kinds| Some(keyed(kinds))));
    for kinds in [
        &[REQUIRED, REQUIRED][..],
        &[REQUIRED, OPTIONAL],
        &[OPTIONAL, REQUIRED],
        &[OPTIONAL, OPTIONAL],
        &[UNKNOWN_OPTIONAL, REQUIRED],
        &[REQUIRED, UNKNOWN_REQUIRED],
        &[UNKNOWN_OPTIONAL, UNKNOWN_OPTIONAL],
    ] {
        all.push(Some(keyed(kinds)));
    }
    // Two of one key.
    all.push(Some(vec![parameter(1, REQUIRED), parameter(1, OPTIONAL)]));
    all
}

#[test]
fn a_press_does_what_the_design_says() {
    let tally = Tally::default();
    let facts = every_facts();
    assert_eq!(facts.len(), 3 * 4 * 512);
    let commands = pressed_parameters();
    let mut givens = lists(&every_given(), 2);
    givens.push(vec![Given::Fits; 3]);
    for parameters in &commands {
        for given in &givens {
            for deed in deeds(parameters.as_deref(), given) {
                // The deeds that are no command are the same each time.
                let again = parameters.is_some() || !given.is_empty();
                if again && !matches!(deed, Deed::Command { .. }) {
                    continue;
                }
                for &facts in &facts {
                    let answer = press(deed, facts);
                    let wanted = does(deed, facts);
                    assert!(
                        answer == wanted,
                        "{}, not {}: {}, given {}, {}",
                        press_said(answer),
                        press_said(wanted),
                        parameters.as_deref().map_or("none".to_owned(), told),
                        said(given),
                        facts_said(facts)
                    );
                    tally.count(press_said(answer));
                }
            }
        }
    }
    tally.saw(&[
        "no action",
        "unknown action",
        "for others",
        "shared",
        "outdated",
        "changed",
        "address",
        "unreadable",
        "not on the server",
        "cannot write",
        "under way",
        "open",
        "copy",
        "form",
        "send",
        "send without a message",
    ]);
}

fn facts_said(facts: PressFacts) -> String {
    let PressFacts {
        audience,
        pooled,
        latest,
        deleted,
        same_button,
        same_revision,
        on_server,
        joined,
        may_send,
        read_only,
        under_way,
    } = facts;
    let audience = match audience {
        Audience::Everybody => "everybody",
        Audience::Named { me: false } => "others",
        Audience::Named { me: true } => "me",
    };
    let read_only = match read_only {
        PrivacyRead::Value(false) => "off",
        PrivacyRead::Value(true) => "on",
        PrivacyRead::Failed => "failed",
        PrivacyRead::Absent => "absent",
    };
    format!(
        "for {audience}, pooled {pooled}, latest {latest}, deleted {deleted}, \
         same button {same_button}, same revision {same_revision}, on server {on_server}, \
         joined {joined}, may send {may_send}, read only {read_only}, under way {under_way}"
    )
}

/// BB-7: "exactly if the command keeps a parameter, whether the button is on
/// or not".
#[test]
fn a_form_is_announced_where_a_command_keeps_a_parameter() {
    let tally = Tally::default();
    let mut commands = pressed_parameters();
    commands.extend(lists(&PARAMETERS, 4).iter().map(|kinds| Some(keyed(kinds))));
    let givens = lists(&every_given(), 2);
    for parameters in &commands {
        let keeps = parameters.as_deref().and_then(fields);
        for given in &givens {
            for deed in deeds(parameters.as_deref(), given) {
                let wanted = match deed {
                    Deed::Nothing | Deed::Unknown | Deed::Link { .. } | Deed::Copy => false,
                    Deed::Command { .. } => keeps.as_ref().is_some_and(|kept| !kept.is_empty()),
                };
                let about = parameters.as_deref().map_or("none".to_owned(), told);
                assert_eq!(has_form(deed), wanted, "{about}, given {}", said(given));
                tally.count(if wanted { "form" } else { "no form" });
            }
        }
    }
    tally.saw(&["form", "no form"]);
}

// BB-8: addresses.

/// Every way to write a scheme, each letter in either case.
fn ways_to_write(scheme: &str) -> BTreeSet<String> {
    let mut begun = BTreeSet::from([String::new()]);
    for letter in scheme.chars() {
        begun = begun
            .iter()
            .flat_map(|text| {
                [letter.to_ascii_lowercase(), letter.to_ascii_uppercase()]
                    .map(|letter| format!("{text}{letter}"))
            })
            .collect();
    }
    begun
}

fn addresses_alike(tally: &Tally, web: &BTreeSet<String>, link: &LinkFacts) {
    let LinkFacts {
        scheme,
        matrix,
        unc_path,
    } = link;
    let about = format!("{scheme:?}, matrix {matrix}, UNC path {unc_path}");
    let opens = address_opens(link);
    // Silent: BB-8 names the scheme alone, and `LinkFacts` says that a UNC path
    // has none. One that has one all the same stays shut, as LA-4 has it.
    let wanted = *matrix || (web.contains(scheme) && !unc_path);
    assert_eq!(opens, wanted, "{about}");
    tally.count(match (opens, matrix) {
        (true, true) => "Matrix link",
        (true, false) => "web",
        (false, _) => "stays shut",
    });
    for policy in every_policy() {
        match link_action_for(link, policy) {
            LinkAction::OpenInApp => assert!(*matrix && opens, "{about}"),
            LinkAction::Confirm { .. } | LinkAction::CopyOnly => assert!(!matrix, "{about}"),
            // What a button opens, a link in a message does not refuse.
            LinkAction::Refuse => assert!(!opens, "{about}"),
        }
    }
}

#[test]
fn a_button_opens_the_web_and_matrix_links_alone() {
    let tally = Tally::default();
    let web: BTreeSet<String> = ["http", "https"]
        .into_iter()
        .flat_map(ways_to_write)
        .collect();
    assert_eq!(web.len(), 16 + 32);
    // The schemes of LA-1 to LA-5, others, and near misses.
    let mut schemes: BTreeSet<String> = [
        "", "https", "http", "ftp", "mailto", "magnet", "file", "matrix", "data", "mxc", "httpx",
        "xhttp", "htt", "ttps",
    ]
    .into_iter()
    .flat_map(ways_to_write)
    .collect();
    schemes.extend(
        [
            "javascript",
            "https:",
            "http ",
            " http",
            "http\n",
            "http\0",
            "http\u{17f}",
            "ｈｔｔｐ",
            "h\u{442}tp",
            "https://",
        ]
        .map(str::to_owned),
    );
    for scheme in schemes {
        for matrix in BOTH {
            for unc_path in BOTH {
                let link = LinkFacts {
                    scheme: scheme.clone(),
                    matrix,
                    unc_path,
                };
                addresses_alike(&tally, &web, &link);
            }
        }
    }
    // Any byte in each place of the two, and any text.
    for scheme in ["http", "https"] {
        for at in 0..scheme.len() {
            for byte in 0..128_u8 {
                let mut other = scheme.to_owned();
                other.replace_range(at..=at, &char::from(byte).to_string());
                let link = LinkFacts {
                    scheme: other,
                    matrix: false,
                    unc_path: false,
                };
                addresses_alike(&tally, &web, &link);
            }
        }
    }
    let scheme = prop_oneof![1 => any::<String>(), 1 => "[hH][tT]{1,3}[pP][sS]{0,2}"];
    random(4_000, (scheme, any::<bool>()), |(scheme, matrix)| {
        let link = LinkFacts {
            scheme,
            matrix,
            unc_path: false,
        };
        addresses_alike(&tally, &web, &link);
        Ok(())
    });
    tally.saw(&["Matrix link", "web", "stays shut"]);
}

// BB-12: a command that is on its way.

#[test]
fn a_command_is_on_its_way_until_the_queue_has_it_no_more() {
    let reports = every_report();
    assert_eq!(reports.len(), 5);
    for report in reports {
        let (wanted, about) = match report {
            Report::Waits => (Stand::OnItsWay, "waits"),
            Report::Failed { recoverable: true } => (Stand::OnItsWay, "an error that may pass"),
            Report::Failed { recoverable: false } => (Stand::TakeOut, "refused for good"),
            Report::Sent => (Stand::Over, "sent"),
            Report::Gone => (Stand::Over, "gone"),
        };
        assert!(reported(report) == wanted, "{about}");
    }
}

// MSC4604's own example, read by the shell and pressed.

/// The name of `m.buttons` until the proposal is accepted.
const UNSTABLE: &str = "com.beeper.msc4604.buttons";

/// "Button kitchen sink message" of MSC4604, from matrix-spec-proposals pull
/// request 4604 at commit 29b86e2b, `proposals/4604-buttons-in-messages.md`
/// (Apache-2.0), with the pictures on an example server.
fn kitchen_sink() -> Vec<Value> {
    let primitive = |key: &str, kind: &str| json!({ "key": key, "schema": { "schema_type": "primitive", "type": kind } });
    let buttons = json!([
        {
            "action": { "type": "command", "command": "click visible" },
            "id": "click-visible",
            "label": "Send a visible click",
            "row": 1,
            "style": "primary",
        },
        {
            "action": {
                "type": "command",
                "command": "click invisible",
                "hide_invocation": true,
            },
            "id": "click-invisible",
            "label": "Send an invisible click",
            "row": 1,
            "style": "secondary",
        },
        {
            "action": {
                "type": "command",
                "command": "click parameters",
                "parameters": [primitive("meows", "integer")],
            },
            "id": "send-params",
            "label": "Send with parameters",
            "row": 1,
            "style": "success",
        },
        {
            "action": { "type": "copy", "text": "meow" },
            "id": "copy-meow",
            "label": "Copy text",
            "icon": { "emoji": "🤔", "url": "mxc://example.org/thinking" },
            "row": 2,
            "style": "warning",
        },
        {
            "id": "disabled-button",
            "label": "Disabled",
            "icon": { "emoji": "❌️" },
            "row": 2,
            "style": "danger",
        },
        {
            "action": {
                "type": "command",
                "command": "issue",
                "parameters": [
                    primitive("title", "string"),
                    primitive("description", "string"),
                ],
            },
            "id": "open-issue",
            "icon": {
                "url": "mxc://example.org/issue",
                "info": { "w": 111, "h": 58 },
            },
            "row": 2,
        },
        {
            "action": { "type": "link", "url": "https://matrix.org" },
            "id": "with-link",
            "label": "Open link",
            "icon": { "url": "mxc://example.org/link" },
            "row": 2,
        },
    ]);
    buttons.as_array().expect("a list").clone()
}

fn read(buttons: &[Value]) -> Buttons {
    let mut content = json!({
        "msgtype": "m.text",
        "body": "Button example",
        "m.mentions": {},
    });
    content[UNSTABLE] = json!(buttons);
    let event = json!({
        "type": "m.room.message",
        "event_id": "$example:hs.test",
        "sender": "@bot:hs.test",
        "content": content,
    });
    Buttons::read(Some(&event.to_string()), None, "@me:hs.test").expect("a message with buttons")
}

const ALLOWED: Allowed = Allowed {
    joined: true,
    may_send: true,
    read_only: PrivacyRead::Value(false),
};

/// What each button of the message does when it is pressed.
fn presses(buttons: &Buttons, given: &[Given]) -> Vec<&'static str> {
    (buttons.drawn.iter())
        .map(|(_, button)| press_said(button.press(given, ALLOWED, true, false)))
        .collect()
}

#[test]
fn the_proposal_s_example_is_read_as_it_says() {
    let buttons = read(&kitchen_sink());
    let rows: Vec<usize> = buttons.drawn.iter().map(|&(row, _)| row).collect();
    assert_eq!(rows, [0, 0, 0, 1, 1, 1, 1]);
    assert_eq!(buttons.more, 0);

    let labels: Vec<Option<&str>> = (buttons.drawn.iter())
        .map(|(_, button)| button.label.as_deref())
        .collect();
    assert_eq!(
        labels,
        [
            Some("Send a visible click"),
            Some("Send an invisible click"),
            Some("Send with parameters"),
            Some("Copy text"),
            Some("Disabled"),
            None,
            Some("Open link"),
        ]
    );
    let styles = [
        Style::Primary,
        Style::Secondary,
        Style::Success,
        Style::Warning,
        Style::Danger,
        Style::Neutral,
        Style::Neutral,
    ];
    let icons: Vec<Option<&str>> = (buttons.drawn.iter())
        .map(|(_, button)| {
            let icon = button.icon.as_ref()?;
            let picture = icon.picture.as_ref().map(|_| "a picture");
            picture.or(icon.emoji.as_deref())
        })
        .collect();
    for ((_, button), style) in buttons.drawn.iter().zip(styles) {
        assert_eq!(button.style, style);
    }
    // "the image takes priority, but the emoji MAY be used [...] in contexts
    // where images can't be rendered."
    let both = buttons.drawn[3].1.icon.as_ref().expect("an icon");
    assert_eq!(both.emoji.as_deref(), Some("🤔"));
    assert_eq!(
        icons[3..],
        [
            Some("a picture"),
            Some("❌️"),
            Some("a picture"),
            Some("a picture")
        ]
    );
    assert_eq!(icons[..3], [None; 3]);

    // The name of a command, how many values its form asks for, and whether
    // it goes out without a message.
    let does: Vec<(&str, usize, bool)> = (buttons.drawn.iter())
        .map(|(_, button)| match &button.does {
            Does::Nothing => ("nothing", 0, false),
            Does::Unknown => ("unknown", 0, false),
            Does::Link(address) => (&**address, 0, false),
            Does::Copy(text) => (&**text, 0, false),
            Does::Command(command) => (&*command.name, command.parameters.len(), command.hidden),
        })
        .collect();
    assert_eq!(
        does,
        [
            ("click visible", 0, false),
            ("click invisible", 0, true),
            ("click parameters", 1, false),
            ("meow", 0, false),
            ("nothing", 0, false),
            ("issue", 2, false),
            ("https://matrix.org", 0, false),
        ]
    );
    let forms: Vec<bool> = (buttons.drawn.iter())
        .map(|(_, button)| button.has_form())
        .collect();
    assert_eq!(forms, [false, false, true, false, false, true, false]);
    let keys: Vec<&str> = match &buttons.drawn[5].1.does {
        Does::Command(command) => command.parameters.iter().map(|p| &*p.key).collect(),
        Does::Nothing | Does::Unknown | Does::Link(_) | Does::Copy(_) => vec![],
    };
    assert_eq!(keys, ["title", "description"]);
}

#[test]
fn the_proposal_s_example_is_pressed_as_it_says() {
    let example = kitchen_sink();
    let buttons = read(&example);
    assert_eq!(
        presses(&buttons, &[]),
        [
            "send",
            "send without a message",
            "form",
            "copy",
            "no action",
            "form",
            "open",
        ]
    );
    // The forms of the third and the sixth, filled in and not.
    let form = |at: usize, given: &[Given]| {
        press_said(buttons.drawn[at].1.press(given, ALLOWED, true, false))
    };
    assert_eq!(form(2, &[Given::Fits]), "send");
    assert_eq!(form(2, &[Given::Nothing]), "form");
    assert_eq!(form(2, &[Given::Misfit]), "form");
    assert_eq!(form(2, &[Given::Fits; 2]), "changed");
    assert_eq!(form(5, &[Given::Fits; 2]), "send");
    assert_eq!(form(5, &[Given::Fits, Given::Nothing]), "form");
    assert_eq!(form(5, &[Given::Fits]), "changed");

    // The proposal's `meow`, whose parameter is described and which goes out
    // without a message.
    let meow = json!({
        "id": "meowbtn",
        "label": "Meow",
        "action": {
            "type": "command",
            "command": "meow",
            "parameters": [{
                "key": "count",
                "schema": { "schema_type": "primitive", "type": "integer" },
                "description": { "m.text": [{ "body": "Number of meows to send" }] },
            }],
            "hide_invocation": true,
        },
    });
    let meow = read(&[meow]);
    assert_eq!(presses(&meow, &[]), ["form"]);
    assert_eq!(presses(&meow, &[Given::Fits]), ["send without a message"]);

    // "clients of users whose ID is not listed SHOULD hide or disable".
    let mut named = example.clone();
    for button in &mut named {
        button["target_users"] = json!(["@you:hs.test"]);
    }
    let others = "for others";
    assert_eq!(
        presses(&read(&named), &[]),
        [others, others, others, others, "no action", others, others]
    );
    for button in &mut named {
        button["target_users"] = json!(["@you:hs.test", "@me:hs.test"]);
    }
    assert_eq!(presses(&read(&named), &[]), presses(&buttons, &[]));

    // "If the value is used, it MUST be included in every button".
    let mut rowless = example;
    rowless[6].as_object_mut().expect("an object").remove("row");
    assert!(read(&rowless).drawn.iter().all(|&(row, _)| row == 0));
}
