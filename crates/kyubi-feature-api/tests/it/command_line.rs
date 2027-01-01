// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `command_line.rs` makes of the core's reading (D460): the values,
//! people and rooms a command is given, the sentences for what is refused,
//! and the usage line. The reader's own rules are CL-1 to CL-22.

use kyubi_core::command::{Arguments, Follows, Place};
use kyubi_feature_api::command_line::{
    Named, Parsed, Piece, Problem, meant, read, reading, spot, usage, usage_line, well_formed,
};
use kyubi_feature_api::composer::{CommandSpec, FlagSpec, FlagTakes, ValueKind};
use kyubi_matrix::account::mentions::{DraftMention, DraftText, MentionTo};
use kyubi_matrix::account::rows::{RoomKey, UserKey};

const fn flag<'a>(long: &'a str, short: Option<char>, takes: FlagTakes<'a>) -> FlagSpec<'a> {
    FlagSpec {
        long,
        short,
        takes,
        help: "A test flag",
    }
}

/// A command with everything: people, some of them by patterns, a flag of
/// each kind and a reason.
const BAR: CommandSpec<'_> = CommandSpec {
    name: "bar",
    flags: &[
        flag("reason", Some('r'), FlagTakes::One(ValueKind::Text, "text")),
        flag("in", None, FlagTakes::Many(ValueKind::Room, "room")),
        flag(
            "for",
            None,
            FlagTakes::One(ValueKind::OneOf(&[("hour", ""), ("day", "")]), "time"),
        ),
        flag("dry-run", Some('n'), FlagTakes::Nothing),
    ],
    arguments: Arguments::People {
        least: 1,
        most: None,
    },
    patterns: true,
    follows: Follows::Reason {
        needed: false,
        flag: Some(0),
    },
    rest: "<reason>",
    ..CommandSpec::PLAIN
};

/// `text` as a draft, where each `{...}` is a mention of the next of `to`.
fn draft(text: &str, to: &[MentionTo]) -> DraftText {
    let mut draft = DraftText::default();
    let mut to = to.iter();
    let mut start = 0;
    for c in text.chars() {
        match c {
            '{' => start = draft.text.len(),
            '}' => draft.mentions.push(DraftMention {
                range: start..draft.text.len(),
                to: to.next().expect("a mention for each brace").clone(),
            }),
            c => draft.text.push(c),
        }
    }
    draft
}

fn given(text: &str, to: &[MentionTo]) -> Parsed {
    read(&BAR, &draft(text, to), 0).expect("nothing is wrong")
}

fn wrong(spec: &CommandSpec<'_>, text: &str, to: &[MentionTo]) -> Problem {
    read(spec, &draft(text, to), 0).expect_err("something is wrong")
}

#[test]
fn a_command_gets_what_was_given() {
    let carol = MentionTo::User(UserKey(1));
    let lab = MentionTo::Room(RoomKey(2));
    let bar = given(
        "{@Carol O} @bob:example.org @*:spam.example --in {#lab} --in=#b:example.org -n --for day \
         they {@Carol O} spam",
        &[carol.clone(), lab.clone(), carol.clone()],
    );
    assert_eq!(
        bar.named,
        [
            Named::Mention(carol.clone()),
            Named::Id("@bob:example.org".to_owned()),
            Named::Pattern("@*:spam.example".to_owned()),
        ]
    );
    assert_eq!(
        bar.named_by("in"),
        [Named::Mention(lab), Named::Id("#b:example.org".to_owned())]
    );
    assert!(bar.has("dry-run") && !bar.has("reason"));
    assert_eq!(bar.text("for"), Some("day"));
    // The reason keeps its mention, by its own offsets.
    assert_eq!(bar.rest.text, "they @Carol O spam");
    assert_eq!(bar.rest.mentions[0].range, 5..13);

    let quoted = given("@bob:example.org -r \"it's over\"", &[]);
    assert_eq!(quoted.text("reason"), Some("it's over"));
    assert_eq!(quoted.rest.text, "");
}

#[test]
fn a_refusal_says_what_to_do() {
    let carol = [MentionTo::User(UserKey(1))];
    for (text, to, said) in [
        ("carol", &[][..], "name somebody: @ lists the people here"),
        (
            "{@room} x",
            &[MentionTo::Everyone],
            "@room is everybody, and a command does not take it",
        ),
        (
            "{@Carol}s",
            &carol,
            "a mention stands alone, with a space on each side",
        ),
        (
            "{@Carol} --in *",
            &carol,
            "a pattern names people, not rooms",
        ),
        (
            "{@Carol} --in lab",
            &carol,
            "pick rooms from the menu, or write a whole address such as #lab:example.org",
        ),
        ("{@Carol} --for week", &carol, "--for is one of hour, day"),
        (
            "{@Carol} --dryrun",
            &carol,
            "it has no flag --dryrun; did you mean --dry-run? Put -- before text that starts \
             with a dash",
        ),
        ("{@Carol} --in", &carol, "--in needs a room behind it"),
        ("", &[], "name somebody: @ lists the people here"),
    ] {
        assert_eq!(wrong(&BAR, text, to).text, said, "{text}");
    }
    let exact = CommandSpec {
        patterns: false,
        ..BAR
    };
    assert_eq!(
        wrong(&exact, "@*:spam.example", &[]).text,
        "this command takes no pattern"
    );
    assert_eq!(
        wrong(&exact, "*", &[]).text,
        "this command takes no pattern"
    );
    // What only wants its end is no mistake while it is typed.
    assert!(wrong(&BAR, "", &[]).unfinished);
    assert!(wrong(&BAR, "{@Carol} -r \"it", &carol).unfinished);
    assert!(!wrong(&BAR, "{@Carol} --bogus", &carol).unfinished);
}

/// A word that is no plain flag name may be somebody's, and is not repeated.
#[test]
fn a_refusal_repeats_no_text() {
    let carol = [MentionTo::User(UserKey(1))];
    for text in ["{@Carol} --bob@example.org", "{@Carol} --påske"] {
        let said = wrong(&BAR, text, &carol).text;
        assert!(said.starts_with("it has no such flag"), "{said}");
    }
}

#[test]
fn the_usage_line_has_every_piece() {
    assert_eq!(
        usage_line(&BAR),
        "/bar <person>... [-r|--reason <text>] [--in <room>]... [--for <time>] [-n|--dry-run] \
         [<reason>]"
    );
    assert_eq!(usage(&BAR)[2].0, Piece::Flag(0));
    assert_eq!(usage_line(&CommandSpec::PLAIN), "/");
}

#[test]
fn the_place_at_the_caret_is_found() {
    let text = draft("{@Carol} --in #la", &[MentionTo::User(UserKey(1))]);
    assert_eq!(
        spot(&BAR, &text, 0, 15).place,
        Place::Value { flag: 1, start: 12 }
    );
    let open = spot(&BAR, &draft("-n -", &[]), 0, 4).open;
    assert!(open.contains(&1) && !open.contains(&3), "{open:?}");
}

#[test]
fn a_table_the_core_does_not_allow_is_found() {
    const NO: FlagTakes<'_> = FlagTakes::Nothing;
    const TWICE: [FlagSpec<'_>; 2] = [flag("a", None, NO), flag("a", None, NO)];
    const LETTERS: [FlagSpec<'_>; 2] = [flag("a", Some('x'), NO), flag("b", Some('x'), NO)];
    const DASHED: [FlagSpec<'_>; 1] = [flag("-a", None, NO)];
    const SPACED: [FlagSpec<'_>; 1] = [flag("a\u{a0}b", None, NO)];
    // The reason's flag has to take a text.
    const NO_REASON: [FlagSpec<'_>; 1] = [flag("reason", None, NO)];

    assert!(well_formed(&BAR));
    let with = |flags: &'static [FlagSpec<'_>]| CommandSpec { flags, ..BAR };
    for flags in [&TWICE[..], &LETTERS, &DASHED, &SPACED, &NO_REASON] {
        assert!(!well_formed(&with(flags)), "{flags:?}");
    }
    for table in [
        CommandSpec { name: "b r", ..BAR },
        // What follows has a name in the usage line.
        CommandSpec { rest: "", ..BAR },
    ] {
        assert!(!well_formed(&table), "{table:?}");
    }
}

#[test]
fn a_slip_finds_the_name_that_was_meant() {
    let names = ["leave", "shrug", "me"];
    assert_eq!(meant("shurg", names), Some("shrug"));
    assert_eq!(meant("leav", names), Some("leave"));
    assert_eq!(meant("xyzzy", names), None);
}

/// A table may be made of strings that somebody else wrote, as the ones of a
/// bot's commands are, and lives no longer than they do.
#[test]
fn a_table_is_made_of_borrowed_strings() {
    let parsed = {
        let (name, long) = ("remind".to_owned(), "days".to_owned());
        let words = ["one".to_owned(), "two".to_owned()];
        let words: Vec<(&str, &str)> = words.iter().map(|word| (&**word, "")).collect();
        let takes = FlagTakes::Many(ValueKind::Suggested(&words), "choice");
        let flags = [flag(&long, None, takes)];
        let spec = CommandSpec {
            name: &name,
            flags: &flags,
            follows: Follows::Reason {
                needed: true,
                flag: None,
            },
            rest: "<text>",
            ..CommandSpec::PLAIN
        };
        assert_eq!(usage_line(&spec), "/remind [--days <choice>]... <text>");
        let typed = draft("--days=one --days=\"or two\" tea", &[]);
        let spans = reading(&spec, &typed, 0).expect("nothing is wrong");
        assert_eq!((spans.flags.len(), spans.rest), (2, Some(27)));
        read(&spec, &typed, 0).expect("nothing is wrong")
    };
    assert_eq!(parsed.texts("days"), ["one", "or two"]);
    assert_eq!(parsed.rest.text, "tea");
}
