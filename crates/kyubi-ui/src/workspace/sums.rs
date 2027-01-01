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
use gpui::{AppContext as _, Context, Window};
use kyubi_core::sums::{Put, Spelled, asked, spelled};
use kyubi_feature_api::composer::CommandSpec;
use kyubi_matrix::account::mentions::DraftText;

use super::Workspace;
use super::command_table::message;
use super::slash::{Composed, Known};

/// Which of the two commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SumKind {
    Calculate,
    Convert,
}

/// `/calculate` or `/convert`.
pub(super) struct SumCommand {
    /// How it is written.
    pub(super) spec: CommandSpec<'static>,
    pub(super) kind: SumKind,
}

/// The two commands, beside the composer's own of `command_table.rs`.
pub(super) static COMMANDS: [SumCommand; 2] = [
    SumCommand {
        spec: CommandSpec {
            aliases: &["calc"],
            ..message(
                "calculate",
                "Work out a sum, with units if you like",
                "<sum>",
            )
        },
        kind: SumKind::Calculate,
    },
    SumCommand {
        spec: message(
            "convert",
            "Convert units, as in 5 ft to m",
            "<amount> to <unit>",
        ),
        kind: SumKind::Convert,
    },
];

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
/// each bracket: unoptimized, 256 of them need more than 4 MiB and 1,000 more
/// than this.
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
    (&["m^2", "sqm"], &["sqft", "hectares"]),
    (&["km^2"], &["hectares", "acres"]),
    (&["ha", "hectare", "hectares"], &["acres", "m^2"]),
    (&["acre", "acres"], &["hectares", "m^2"]),
    (&["sqft", "ft^2"], &["m^2"]),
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
    let mut plain = String::with_capacity(typed.len());
    for c in typed.chars() {
        match c {
            '\u{a0}' | '\u{2009}' | '\u{202f}' => plain.push(' '),
            '×' | '·' => plain.push('*'),
            '÷' => plain.push('/'),
            '−' => plain.push('-'),
            '′' | '’' => plain.push('\''),
            '″' | '”' => plain.push('"'),
            '²' => plain.push_str("^2"),
            '³' => plain.push_str("^3"),
            c => plain.push(c),
        }
    }
    plain.trim().to_owned()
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
const ALONE_ROUNDED: &str = "Only the answer, rounded";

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
        note: if value.about { ALONE_ROUNDED } else { ALONE },
        text: value.text,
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
    pub(super) fn sum_problem(&self, known: &Known, text: &str) -> Option<&'static str> {
        let Known::Sum(command) = known else {
            return None;
        };
        let why = self.sums.of(command.kind, text)?.as_ref().err()?;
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

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{
        ALONE, ALONE_ROUNDED, LONGEST, Problem, STACK, SumKind, UNITS, WHOLE, evaluate, problem,
        respelled, work,
    };

    /// The answers, each marked `*` that is the answer alone, or `~` where
    /// that is rounded.
    fn answers(kind: SumKind, typed: &str) -> Result<Vec<String>, Problem> {
        let answers = work(&(kind, typed.to_owned()))?;
        let marked = answers.into_iter().map(|answer| match answer.note {
            WHOLE => answer.text,
            ALONE => format!("*{}", answer.text),
            ALONE_ROUNDED => format!("~{}", answer.text),
            note => panic!("no such note: {note}"),
        });
        Ok(marked.collect())
    }

    fn first(kind: SumKind, typed: &str) -> String {
        let all = answers(kind, typed).unwrap_or_else(|why| panic!("{typed}: {why:?}"));
        all.into_iter().next().expect("at least one")
    }

    #[test]
    fn a_sum_is_worked_out() {
        for (typed, whole) in [
            ("2+3*4", "2+3×4 = 14"),
            ("2 ** 3", "2 ^ 3 = 8"),
            ("0.1 + 0.2", "0.1 + 0.2 = 0.3"),
            ("1/3", "1/3 ≈ 0.3333333333"),
            ("6 ÷ 2 × 5 − 1", "6 / 2 × 5 - 1 = 14"),
            ("1,234.5 + 1", "1,234.5 + 1 = 1235.5"),
            ("-5 + 3", "-5 + 3 = -2"),
            ("sin(30°)", "sin(30°) = 0.5"),
            ("sqrt 2", "sqrt 2 ≈ 1.4142135624"),
            ("5 ft + 3 in", "5 ft + 3 in = 5.25 ft"),
            ("5 ft 3 in to cm", "5 ft 3 in = 160.02 cm"),
            ("255 in hex", "255 = ff"),
            ("3/8 in %", "3/8 = 37.5%"),
            ("5 m² in cm²", "5 m^2 = 50000 cm^2"),
        ] {
            let all = answers(SumKind::Calculate, typed);
            let (_, alone) = whole.split_once(['=', '≈']).expect("a sign");
            let mark = if whole.contains('≈') { '~' } else { '*' };
            let alone = format!("{mark}{}", alone.trim());
            assert_eq!(all, Ok(vec![whole.to_owned(), alone]), "{typed}");
        }
        // Nothing is said to be itself.
        assert_eq!(
            answers(SumKind::Calculate, "5 ft"),
            Ok(vec!["*5 ft".into()])
        );
    }

    #[test]
    fn an_amount_is_converted() {
        for (typed, whole) in [
            ("5 ft to m", "5 ft = 1.524 m"),
            ("5 in to cm", "5 in = 12.7 cm"),
            ("5in in cm", "5in = 12.7 cm"),
            ("5 cm to in", "5 cm ≈ 1.968503937 inches"),
            ("72 F to C", "72 F ≈ 22.2222222222 °C"),
            ("2 fl oz to ml", "2 fl oz = 59.147059125 ml"),
            ("60 mph to km/h", "60 mph = 96.56064 km/h"),
            ("5 ft 3 in to m", "5 ft 3 in = 1.6002 m"),
            ("1 GiB as MB", "1 GiB = 1073.741824 MB"),
            // Without a unit the likeliest one comes first.
            ("5 ft", "5 ft = 1.524 m"),
            ("5 ft to", "5 ft = 1.524 m"),
            ("72°F", "72°F ≈ 22.2222222222 °C"),
            ("3 miles", "3 miles = 4.828032 km"),
        ] {
            assert_eq!(first(SumKind::Convert, typed), whole, "{typed}");
        }
        let all = |typed| answers(SumKind::Convert, typed).expect("answers");
        // What is typed may still become another unit.
        assert_eq!(
            all("5 ft to c"),
            ["5 ft = 152.4 cm"],
            "`c` alone is no length"
        );
        assert_eq!(
            all("5 km to m"),
            ["5 km = 5000 m", "*5000 m", "5 km ≈ 3.1068559612 miles"]
        );
    }

    /// What is wrong is said in words that hold nothing of what was typed,
    /// and a number that may mean another is no sum.
    #[test]
    fn what_has_no_answer_says_why() {
        for (kind, typed, why) in [
            (SumKind::Calculate, " ", Problem::Empty),
            (SumKind::Calculate, "1,5 + 1", Problem::Comma),
            (SumKind::Calculate, "0,125 * 2", Problem::Comma),
            (SumKind::Convert, "1,5 l to ml", Problem::Comma),
            (SumKind::Calculate, "5 +", Problem::Unreadable),
            (SumKind::Calculate, "x: x + 1", Problem::Unreadable),
            (SumKind::Calculate, "3 / 0", Problem::ByZero),
            (SumKind::Calculate, "5 blurbs", Problem::Unknown),
            (SumKind::Calculate, "roll d20", Problem::Unreadable),
            (SumKind::Calculate, "10^200 + 1/7", Problem::LongAnswer),
            (SumKind::Convert, "5 kg to m", Problem::Differ),
            (SumKind::Convert, "100 USD to EUR", Problem::Currency),
            (SumKind::Convert, "5", Problem::NoUnit),
            (SumKind::Convert, "to m", Problem::Unreadable),
        ] {
            assert_eq!(answers(kind, typed), Err(why), "{typed}");
        }
        assert_eq!(
            answers(SumKind::Calculate, &"1".repeat(LONGEST + 1)),
            Err(Problem::TooLong)
        );
    }

    /// The deepest and the heaviest sums that may be typed come back.
    #[test]
    fn no_sum_takes_the_app_down_or_for_ever() {
        let deep = "(".repeat(LONGEST);
        assert_eq!(answers(SumKind::Calculate, &deep), Err(Problem::Unreadable));
        // The stack holds twice as many brackets as the longest sum has.
        let deeper = format!("{}1{}", "(".repeat(LONGEST), ")".repeat(LONGEST));
        let until = Instant::now() + Duration::from_mins(1);
        let thread = std::thread::Builder::new()
            .stack_size(STACK)
            .spawn(move || evaluate(&deeper, until).is_ok());
        assert!(thread.expect("a thread").join().expect("no overflow"));
        // Whatever else nests, up to the longest text.
        for (one, end) in [
            ("-", "1"),
            ("2^", "1"),
            ("sqrt ", "2"),
            ("\\x.", "1"),
            ("1!", ""),
        ] {
            let many = one.repeat((LONGEST - end.len()) / one.len());
            let _any = answers(SumKind::Calculate, &format!("{many}{end}"));
        }
        for heavy in ["10^10^10", "100000!", "9^9^9"] {
            assert_eq!(
                answers(SumKind::Calculate, heavy),
                Err(Problem::TooHard),
                "{heavy}"
            );
        }
    }

    /// `fend-core` tells what went wrong in words alone, so these are held to
    /// the version in the lockfile.
    #[test]
    fn the_words_of_the_library_are_known() {
        for (sum, why) in [
            ("1/0", Problem::ByZero),
            ("1 USD to EUR", Problem::Currency),
            ("1 kg to m", Problem::Differ),
            ("blurb", Problem::Unknown),
            ("2^(10^300)", Problem::TooHard),
        ] {
            let until = Instant::now() + Duration::from_mins(1);
            assert_eq!(evaluate(sum, until).err(), Some(why), "{sum}");
        }
        let past = Instant::now();
        assert_eq!(evaluate("1 ft to m", past).err(), Some(Problem::TooHard));
        assert_eq!(problem("anything else"), Problem::Unreadable);
    }

    /// Every unit of the table is one the library has, and converts to all
    /// that stand beside it.
    #[test]
    fn the_table_of_units_holds() {
        let mut seen = Vec::new();
        for (from, to) in UNITS {
            for unit in *from {
                assert!(!seen.contains(unit), "{unit} stands twice");
                seen.push(unit);
                for target in *to {
                    let until = Instant::now() + Duration::from_mins(1);
                    let sum = respelled(&format!("3 {unit}")).expect("no comma");
                    let value = evaluate(&format!("({sum}) to {target}"), until);
                    assert!(value.is_ok(), "{unit} to {target}: {:?}", value.err());
                }
            }
        }
    }
}
