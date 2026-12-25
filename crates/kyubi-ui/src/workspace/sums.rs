// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `/calculate` and `/convert`
//! ([D464, D465](../../../../docs/architecture.md#decision-records);
//! [features-and-mscs.md, Composer slash commands](../../../../docs/features-and-mscs.md#composer-slash-commands)).
//!
//! The answers stand in the completion menu while the command is typed, and
//! `enter`, `tab` or a click puts one in the composer in the command's
//! place. Nothing is sent: what is there then is a draft like any other.
//!
//! The arithmetic and the units are `fend-core`'s (EX-3), which has no
//! dependencies, reads no file and asks no server: currencies are refused,
//! since their rates would come from one. What it would read wrongly is
//! settled first by the core (`kyubi_core::sums`, component 164): commas,
//! `in` for inches, `fl oz`, and where the unit to convert to starts.
//!
//! Only the user's own typing gets here. It can still be long or heavy, so a
//! sum is worked out on a thread of its own, with a stack its length cannot
//! use up and a time after which it is given up.

use std::time::{Duration, Instant};

use fend_core::{Context as Fend, Interrupt, evaluate_with_interrupt};
use gpui::{Context, Window};
use kyubi_core::sums::{Put, Spelled, asked, spelled};
use kyubi_matrix::account::mentions::DraftText;

use super::Workspace;
use super::command_table::Does;
use super::slash::{Composed, Known};

/// Which of the two commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SumKind {
    Calculate,
    Convert,
}

/// A command and what stands behind it.
pub(super) type Question = (SumKind, String);

/// An answer the menu offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Answer {
    /// What goes in the composer.
    pub(super) text: String,
    /// What the menu says of it.
    pub(super) note: &'static str,
}

/// Why there is no answer. No word of the user's is in it (D92).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Problem {
    Empty,
    TooLong,
    Comma,
    NoUnit,
    Unreadable,
    Unknown,
    Differ,
    ByZero,
    Currency,
    TooHard,
    LongAnswer,
}

impl Problem {
    pub(super) const fn text(self) -> &'static str {
        match self {
            Self::Empty => "there is nothing to work out",
            Self::TooLong => "it is longer than 256 characters",
            Self::Comma => {
                "a comma only groups thousands, as in 1,234. Write decimals with a point"
            }
            Self::NoUnit => "say what to convert it to, as in 5 ft to m",
            Self::Unreadable => "it cannot be read as a sum",
            Self::Unknown => "it has a unit or a name that is not known",
            Self::Differ => "these units do not measure the same thing",
            Self::ByZero => "it divides by zero",
            Self::Currency => "exchange rates would have to come from a server, which is not asked",
            Self::TooHard => "it takes too long to work out",
            Self::LongAnswer => "the answer is too long to show",
        }
    }

    /// Whether typing on cannot be what puts it right, so that it is said
    /// before `enter`.
    pub(super) const fn sure(self) -> bool {
        matches!(
            self,
            Self::TooLong | Self::Comma | Self::Currency | Self::TooHard | Self::LongAnswer
        )
    }
}

/// The longest sum, in bytes.
const LONGEST: usize = 256;

/// The longest answer, in characters: about two lines of a message.
const LONGEST_ANSWER: usize = 160;

/// The stack a sum is worked out on. `fend-core` goes one call deeper for
/// each bracket, and [`LONGEST`] of them take under 2 MiB unoptimized.
const STACK: usize = 16 << 20;

/// How long a sum may take.
const PATIENCE: Duration = Duration::from_millis(500);

/// The most answers to one conversion.
const MOST: usize = 5;

/// Units people convert from, and what to, the likeliest first. Whatever
/// else `fend-core` knows works too, once it is named behind `to`.
const UNITS: &[(&[&str], &[&str])] = &[
    (&["mm", "millimeters", "millimetres"], &["cm", "inches"]),
    (
        &["cm", "centimeters", "centimetres"],
        &["inches", "feet", "m", "mm"],
    ),
    (
        &["m", "meter", "meters", "metre", "metres"],
        &["feet", "yards", "cm", "km"],
    ),
    (&["km", "kilometers", "kilometres"], &["miles", "m", "feet"]),
    (&["inch", "inches"], &["cm", "mm", "feet"]),
    (&["ft", "foot", "feet"], &["m", "cm", "inches"]),
    (&["yd", "yard", "yards"], &["m", "feet"]),
    (&["mi", "mile", "miles"], &["km", "m", "feet"]),
    (&["g", "gram", "grams"], &["oz", "kg", "lb"]),
    (&["kg", "kilogram", "kilograms"], &["lb", "g", "stone"]),
    (&["tonne", "tonnes"], &["kg", "lb"]),
    (&["oz", "ounce", "ounces"], &["g", "kg", "lb"]),
    (
        &["lb", "lbs", "pound", "pounds"],
        &["kg", "g", "oz", "stone"],
    ),
    (&["stone"], &["kg", "lb"]),
    (&["C", "°C", "celsius"], &["°F", "K"]),
    (&["F", "°F", "fahrenheit"], &["°C", "K"]),
    (&["K", "kelvin"], &["°C", "°F"]),
    (&["ml", "mL"], &["floz", "cups", "tbsp", "l"]),
    (
        &["l", "L", "liter", "liters", "litre", "litres"],
        &["gallons", "pints", "floz", "ml"],
    ),
    (&["tsp", "teaspoon", "teaspoons"], &["ml", "tbsp"]),
    (&["tbsp", "tablespoon", "tablespoons"], &["ml", "tsp"]),
    (&["floz"], &["ml", "l", "cups"]),
    (&["cup", "cups"], &["ml", "l", "floz"]),
    (&["pt", "pint", "pints"], &["ml", "l"]),
    (&["qt", "quart", "quarts"], &["l", "ml"]),
    (&["gal", "gallon", "gallons"], &["l", "ml"]),
    (&["km/h", "kph", "kmh"], &["mph", "m/s", "knots"]),
    (&["mph"], &["km/h", "m/s", "knots"]),
    (&["m/s"], &["km/h", "mph"]),
    (&["kn", "knot", "knots"], &["km/h", "mph"]),
    (&["m^2", "m²", "sqm"], &["sqft", "hectares"]),
    (&["km^2", "km²"], &["hectares", "acres"]),
    (&["ha", "hectare", "hectares"], &["acres", "m^2"]),
    (&["acre", "acres"], &["hectares", "m^2"]),
    (&["sqft", "ft^2", "ft²"], &["m^2"]),
    (&["KB", "kB"], &["KiB", "MB"]),
    (&["MB"], &["MiB", "GB"]),
    (&["GB"], &["GiB", "MB"]),
    (&["TB"], &["TiB", "GB"]),
    (&["KiB"], &["KB", "MiB"]),
    (&["MiB"], &["MB", "GiB"]),
    (&["GiB"], &["GB", "MiB"]),
    (&["TiB"], &["TB", "GiB"]),
    (&["s", "sec", "second", "seconds"], &["min", "h"]),
    (&["min", "minute", "minutes"], &["h", "s"]),
    (&["h", "hour", "hours"], &["min", "s", "days"]),
    (&["day", "days"], &["hours", "weeks"]),
    (&["week", "weeks"], &["days", "hours"]),
    (&["year", "years"], &["days", "weeks"]),
    (&["cal"], &["J"]),
    (&["kcal"], &["kJ", "kWh"]),
    (&["kJ"], &["kcal", "kWh"]),
    (&["kWh"], &["MJ", "kcal"]),
    (&["hp"], &["kW"]),
    (&["kW"], &["hp"]),
    (&["psi"], &["bar", "kPa"]),
    (&["bar"], &["psi", "kPa", "atm"]),
    (&["kPa"], &["bar", "psi"]),
    (&["atm"], &["kPa", "bar", "psi"]),
    (&["deg", "degree", "degrees", "°"], &["rad"]),
    (&["rad", "radian", "radians"], &["degrees"]),
];

/// Gives a sum up after [`PATIENCE`].
struct Until(Instant);

impl Interrupt for Until {
    fn should_interrupt(&self) -> bool {
        Instant::now() >= self.0
    }
}

/// What `fend-core` made of a sum.
struct Value {
    /// Whether it is rounded.
    about: bool,
    text: String,
}

impl Value {
    /// `sum`, and what it is.
    fn of(&self, sum: &str) -> String {
        let sign = if self.about { '≈' } else { '=' };
        format!("{} {sign} {}", shown(sum), self.text)
    }
}

/// `sum` as a message has it. A `*` would be read as Markdown there.
fn shown(sum: &str) -> String {
    sum.replace("**", "^").replace('*', "×")
}

/// `typed` in the signs the core and `fend-core` read.
fn plain(typed: &str) -> String {
    let plain = typed.chars().map(|c| match c {
        '\u{a0}' | '\u{2009}' | '\u{202f}' => ' ',
        '×' | '·' => '*',
        '÷' => '/',
        '−' => '-',
        '′' | '’' => '\'',
        '″' | '”' => '"',
        c => c,
    });
    plain.collect::<String>().trim().to_owned()
}

/// `text` with the core's edits, which are in order and apart (SU-4).
fn respelled(text: &str) -> Result<String, Problem> {
    let edits = match spelled(text.as_bytes()) {
        Spelled::Comma { .. } => return Err(Problem::Comma),
        Spelled::Sum { edits } => edits,
    };
    let mut done = text.to_owned();
    for edit in edits.iter().rev() {
        let put = match edit.put {
            Put::Inch => "inch",
            Put::FluidOunce => "floz",
        };
        if done.get(edit.start..edit.end).is_some() {
            done.replace_range(edit.start..edit.end, put);
        }
    }
    Ok(done)
}

/// Why `fend-core` gave no answer, by its words, which may quote the user's.
/// A test pins them.
fn problem(error: &str) -> Problem {
    let says = |words: &str| error.contains(words);
    if says("interrupted") || says("too large") {
        Problem::TooHard
    } else if says("division by zero") {
        Problem::ByZero
    } else if says("exchange rates") {
        Problem::Currency
    } else if says("cannot convert from") {
        Problem::Differ
    } else if says("unknown identifier") {
        Problem::Unknown
    } else {
        Problem::Unreadable
    }
}

/// Has `fend-core` work `sum` out.
fn evaluate(sum: &str, until: Instant) -> Result<Value, Problem> {
    // Without a source of random numbers and of exchange rates.
    let mut context = Fend::new();
    let answer = evaluate_with_interrupt(sum, &mut context, &Until(until))
        .map_err(|error| problem(&error))?;
    let answer = answer.get_main_result();
    let (about, text) = answer
        .strip_prefix("approx. ")
        .map_or((false, answer), |rest| (true, rest));
    // A function is no answer, and it would be shown as one.
    if text.is_empty() || text.starts_with('\\') {
        return Err(Problem::Unreadable);
    }
    if text.contains('\n') || text.chars().count() > LONGEST_ANSWER {
        return Err(Problem::LongAnswer);
    }
    Ok(Value {
        about,
        text: text.replace(" / ", "/"),
    })
}

const WHOLE: &str = "";
const ALONE: &str = "Only the answer";

/// `/calculate`.
fn calculate(typed: &str, until: Instant) -> Result<Vec<Answer>, Problem> {
    let value = evaluate(&respelled(typed)?, until)?;
    let sum = asked(typed.as_bytes());
    let sum = typed.get(..sum.amount_end).unwrap_or(typed);
    Ok(answers(sum, value))
}

/// The two ways to write that `sum` is `value`.
fn answers(sum: &str, value: Value) -> Vec<Answer> {
    let whole = Answer {
        text: value.of(sum),
        note: WHOLE,
    };
    let alone = Answer {
        text: value.text,
        note: ALONE,
    };
    if alone.text == shown(sum) {
        vec![alone]
    } else {
        vec![whole, alone]
    }
}

/// What people convert `amount` to, by its last unit.
fn usual(amount: &str) -> &'static [&'static str] {
    let word = amount.split_whitespace().next_back().unwrap_or_default();
    let unit = word.trim_start_matches(|c: char| c.is_ascii_digit() || ".,()+-*/^".contains(c));
    let row = UNITS.iter().find(|(from, _)| from.contains(&unit));
    row.map_or(&[], |(_, to)| *to)
}

/// `/convert`: to the unit that was named, and to the usual ones that start
/// as it does, or to all of those where none is named yet.
fn convert(typed: &str, until: Instant) -> Result<Vec<Answer>, Problem> {
    let parts = asked(typed.as_bytes());
    let amount = typed.get(..parts.amount_end).unwrap_or_default().trim();
    if amount.is_empty() {
        return Err(Problem::Unreadable);
    }
    let sum = respelled(amount)?;
    let target = parts.target.and_then(|at| typed.get(at..));
    let target = target.unwrap_or_default().trim();
    let to = |unit: &str| evaluate(&format!("({sum}) to {unit}"), until);

    let (mut found, wrong) = if target.is_empty() {
        // What is wrong with the amount itself comes first.
        (Vec::new(), evaluate(&sum, until).err())
    } else {
        match respelled(target).and_then(|unit| to(&unit)) {
            Ok(value) => (answers(amount, value), None),
            Err(why) => (Vec::new(), Some(why)),
        }
    };
    for unit in usual(&sum) {
        if unit.starts_with(target) && *unit != target && found.len() < MOST {
            found.extend(to(unit).ok().map(|value| Answer {
                text: value.of(amount),
                note: WHOLE,
            }));
        }
    }
    if found.is_empty() {
        return Err(wrong.unwrap_or(Problem::NoUnit));
    }
    Ok(found)
}

/// The answers to `question`, the likeliest first and at least one. It is
/// worked out on a thread of its own, for which this waits: ask it off the
/// main thread.
fn work((kind, typed): &Question) -> Result<Vec<Answer>, Problem> {
    let typed = plain(typed);
    if typed.is_empty() {
        return Err(Problem::Empty);
    }
    if typed.len() > LONGEST {
        return Err(Problem::TooLong);
    }
    let kind = *kind;
    std::thread::Builder::new()
        .name("sum".to_owned())
        .stack_size(STACK)
        .spawn(move || {
            let until = Instant::now() + PATIENCE;
            match kind {
                SumKind::Calculate => calculate(&typed, until),
                SumKind::Convert => convert(&typed, until),
            }
        })
        .ok()
        .and_then(|thread| thread.join().ok())
        .unwrap_or(Err(Problem::TooHard))
}

/// The last sum that was worked out, and the one that is.
#[derive(Default)]
pub(super) struct Sums {
    asking: Option<Question>,
    known: Option<(Question, Result<Vec<Answer>, Problem>)>,
}

impl Sums {
    /// What is known of `text` behind the command `kind`: nothing while it is
    /// worked out.
    pub(super) fn of(&self, kind: SumKind, text: &str) -> Option<&Result<Vec<Answer>, Problem>> {
        let ((of, known), answers) = self.known.as_ref()?;
        (*of == kind && known == text).then_some(answers)
    }
}

impl Workspace {
    /// What is wrong with `text` behind the command `known`, where that is a
    /// sum and typing on cannot put it right.
    pub(super) fn sum_problem(&self, known: Known, text: &str) -> Option<&'static str> {
        let Known::Own(command) = known else {
            return None;
        };
        let Does::Sum(kind) = command.does else {
            return None;
        };
        let why = self.sums.of(kind, text)?.as_ref().err()?;
        why.sure().then(|| why.text())
    }

    /// Has `text` worked out for the menu.
    pub(super) fn ask_sum(&mut self, kind: SumKind, text: &str, cx: &Context<'_, Self>) {
        let question = (kind, text.to_owned());
        if self.sums.asking.as_ref() == Some(&question) {
            return;
        }
        self.sums.asking = Some(question.clone());
        let working = question.clone();
        let answer = cx.background_spawn(async move { work(&working) });
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _updated = this.update(cx, |this, cx| {
                // Another was asked since.
                if this.sums.asking.as_ref() != Some(&question) {
                    return;
                }
                this.sums.asking = None;
                this.sums.known = Some((question, answer));
                this.completion.sum_worked_out();
                cx.notify();
            });
        })
        .detach();
    }

    /// Runs `/calculate` or `/convert` where no menu stood for `enter` to
    /// take an answer from: the likeliest one takes the command's place.
    #[expect(
        clippy::too_many_arguments,
        reason = "the command as it was typed and gpui's two"
    )]
    pub(super) fn run_sum(
        &mut self,
        kind: SumKind,
        name: &str,
        text: String,
        body: &DraftText,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> Composed {
        self.status = None;
        let Some(typed) = self.typed_in(body, window, cx) else {
            return Composed::Command(false);
        };
        let name = name.to_owned();
        let answer = cx.background_spawn(async move { work(&(kind, text)) });
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            let _updated = this.update_in(cx, |this, window, cx| {
                // Whoever has typed on since is not interrupted.
                if !this.goes_on(&typed, window, cx) {
                    return;
                }
                match answer {
                    Ok(answers) => {
                        let first = answers.into_iter().next();
                        if let Some(answer) = first
                            && !this.put_answer(&typed, answer.text, window, cx)
                        {
                            this.refuse(
                                "Refused: the answer goes in the composer, which holds a draft",
                                cx,
                            );
                        }
                    }
                    Err(why) => {
                        this.refuse(format!("Refused: /{name}: {}", why.text()), cx);
                    }
                }
            });
        })
        .detach();
        Composed::Command(false)
    }
}
