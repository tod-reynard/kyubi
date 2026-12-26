// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whether a typed device name is sent, and how one is taken away: the
//! independent check D77 asks for of `kyubi_core::device_name::typed_permit`,
//! the rename dialog `NameDialog` and the removal `RemovalPermit` begins
//! (DN-9 to DN-21,
//! [verification.md §5](../../../docs/verification.md#5-device-name-generator)),
//! written by neither Verus role. The expected values come from
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#user-agent-and-device-display-names),
//! D23, D545 and TODO.md's item "The device rename: what is left": the empty
//! text is never sent as a typed name, but leads to the question whether to
//! take the name away; a name of white space alone, white space being Unicode's
//! `White_Space` property written out below from `PropList.txt`, and a name
//! of more than 64 bytes are not sent either (the specifier's proposals,
//! [Q261](../../../docs/open-questions.md#for-the-user)); a flagged name
//! goes only when the user confirmed that very name; and the name sent is
//! the name typed. A name is taken away only on a yes to the question, by
//! the dialog's own account, in the requests D545 lists. These tests check
//! the core alone; `device_rename.rs` has the requests on the wire. Every
//! name is synthetic.

use kyubi_core::device_name::{
    DialogStage, NameAsk, NameDialog, NameFound, NamePermit, NameRefusal, RemovalAsk,
    RemovalOutcome, RemovalStep, RequestEnd, name_found, removal_permit, request_end, typed_permit,
};
use kyubi_core::key_pool::AcctId;
use proptest::prelude::*;

/// The 25 code points of Unicode's `White_Space` property (`PropList.txt`
/// of Unicode 18.0.0, as verification.md §5 cites it).
const WHITE_SPACE: [char; 25] = [
    '\u{0009}', '\u{000A}', '\u{000B}', '\u{000C}', '\u{000D}', '\u{0020}', '\u{0085}', '\u{00A0}',
    '\u{1680}', '\u{2000}', '\u{2001}', '\u{2002}', '\u{2003}', '\u{2004}', '\u{2005}', '\u{2006}',
    '\u{2007}', '\u{2008}', '\u{2009}', '\u{200A}', '\u{2028}', '\u{2029}', '\u{202F}', '\u{205F}',
    '\u{3000}',
];

/// The avoid list in the actor's order: the MXID's localpart, the server
/// name, the host name, the OS user name.
fn avoid() -> Vec<String> {
    ["alice", "hs.test", "den-host", "osuser"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect()
}

/// The account whose dialog the tests drive, and another.
fn accounts() -> (AcctId, AcctId) {
    (AcctId::new(1), AcctId::new(2))
}

/// A dialog past its warning.
fn past_the_warning() -> NameDialog {
    let mut dialog = NameDialog::open(accounts().0);
    assert!(dialog.go_on());
    dialog
}

/// A dialog that shows the flag of a name with the OS user name in it.
fn showing_a_flag() -> NameDialog {
    let mut dialog = past_the_warning();
    let ask = dialog.ask("osuser".to_owned(), false).expect("an ask");
    let flag = match permit(ask) {
        Err(NameRefusal::Flagged(flag)) => Some(flag),
        _ => None,
    };
    assert!(dialog.flagged(flag.expect("the name holds the OS user name")));
    assert_eq!(dialog.stage(), DialogStage::Flagged(3));
    dialog
}

/// `ask` answered for the dialog's own account.
fn permit(ask: NameAsk) -> Result<NamePermit, NameRefusal> {
    typed_permit(ask, accounts().0, &avoid())
}

/// The answer to `name` submitted in a dialog, as a word for the
/// assertions: `sent` with the name the permit holds, or why not. With
/// `confirmed` the user submitted that text first, was shown its flag if it
/// has one, and then chose to send `name` anyway.
fn answer(name: &str, confirmed: Option<&str>) -> (&'static str, Option<String>) {
    let mut dialog = past_the_warning();
    if let Some(shown) = confirmed {
        let ask = dialog
            .ask(shown.to_owned(), false)
            .expect("past the warning");
        if let Err(NameRefusal::Flagged(flag)) = permit(ask) {
            assert!(dialog.flagged(flag));
        } else {
            assert!(dialog.failed());
        }
    }
    let ask = dialog
        .ask(name.to_owned(), confirmed.is_some())
        .expect("no answer is waited for");
    match permit(ask) {
        Ok(permit) => ("sent", Some(permit.name().to_owned())),
        Err(NameRefusal::OtherAccount) => ("other_account", None),
        Err(NameRefusal::Empty) => ("empty", None),
        Err(NameRefusal::TooLong) => ("too_long", None),
        Err(NameRefusal::Blank) => ("blank", None),
        Err(NameRefusal::Flagged(flag)) => match flag.entry() {
            0 => ("flagged_localpart", None),
            1 => ("flagged_server_name", None),
            2 => ("flagged_host_name", None),
            3 => ("flagged_user_name", None),
            _ => ("flagged_beyond_the_list", None),
        },
    }
}

/// The empty text is never sent as a typed name: "Rename" with nothing in
/// the field asks first whether to take the name away (D545), chosen to be
/// sent anyway or not, and from a flagged name too.
#[test]
fn the_empty_name_is_never_sent() {
    for anyway in [false, true] {
        let mut dialog = past_the_warning();
        assert!(dialog.ask(String::new(), anyway).is_none());
        assert_eq!(dialog.stage(), DialogStage::Question);

        let mut dialog = showing_a_flag();
        assert!(dialog.ask(String::new(), anyway).is_none());
        assert_eq!(dialog.stage(), DialogStage::Question);

        let mut dialog = NameDialog::open(accounts().0);
        assert!(dialog.ask(String::new(), anyway).is_none());
        assert_eq!(dialog.stage(), DialogStage::Warning);
    }
}

/// The table of white space has 25 distinct entries, and none is a
/// zero-width space or a byte-order mark.
#[test]
fn the_white_space_table_is_as_written() {
    let mut sorted = WHITE_SPACE.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), 25);
    assert!(!WHITE_SPACE.contains(&'\u{200B}'));
    assert!(!WHITE_SPACE.contains(&'\u{FEFF}'));
}

/// Each white-space character alone, once and three times, and all of
/// them mixed in one name (61 bytes), is refused, confirmed or not.
#[test]
fn a_name_of_white_space_alone_is_not_sent() {
    for c in WHITE_SPACE {
        for name in [c.to_string(), c.to_string().repeat(3)] {
            assert_eq!(answer(&name, None).0, "blank", "U+{:04X}", u32::from(c));
            assert_eq!(
                answer(&name, Some(&name)).0,
                "blank",
                "U+{:04X}",
                u32::from(c)
            );
        }
    }
    let all: String = WHITE_SPACE.iter().collect();
    assert_eq!(all.len(), 61, "the mixed name is within the bound");
    assert_eq!(answer(&all, None).0, "blank");
    let reversed: String = WHITE_SPACE.iter().rev().collect();
    assert_eq!(answer(&reversed, Some(&reversed)).0, "blank");
}

/// A zero-width space or a byte-order mark alone is not white space, so it
/// is sent; a letter among white space is sent as typed.
#[test]
fn an_invisible_character_outside_white_space_is_sent() {
    assert_eq!(
        answer("\u{200B}", None),
        ("sent", Some("\u{200B}".to_owned()))
    );
    assert_eq!(
        answer("\u{FEFF}", None),
        ("sent", Some("\u{FEFF}".to_owned()))
    );
    let spaced = "\u{3000} x \u{2028}";
    assert_eq!(answer(spaced, None), ("sent", Some(spaced.to_owned())));
}

/// Names of 64 bytes are sent and names of 65 refused, in characters of
/// one, two, three and four bytes of UTF-8; 65 spaces are too long before
/// they are blank.
#[test]
fn the_bound_is_64_bytes() {
    let cases: [(String, String); 4] = [
        ("a".repeat(64), "a".repeat(65)),
        ("\u{e9}".repeat(32), format!("{}a", "\u{e9}".repeat(32))),
        (
            format!("{}a", "\u{20ac}".repeat(21)),
            format!("{}ab", "\u{20ac}".repeat(21)),
        ),
        (
            "\u{1F98A}".repeat(16),
            format!("{}a", "\u{1F98A}".repeat(16)),
        ),
    ];
    for (fits, over) in cases {
        assert_eq!(fits.len(), 64);
        assert_eq!(over.len(), 65);
        assert_eq!(answer(&fits, None), ("sent", Some(fits.clone())));
        assert_eq!(answer(&over, None).0, "too_long");
        assert_eq!(answer(&over, Some(&over)).0, "too_long");
    }
    assert_eq!(answer(&" ".repeat(65), None).0, "too_long");
}

/// A flagged name is refused with the first entry it holds, ASCII case
/// aside, unless the user confirmed that very name; a confirmation of
/// another name does not count.
#[test]
fn a_flagged_name_goes_only_with_its_own_confirmation() {
    for (name, why) in [
        ("ALICE-laptop", "flagged_localpart"),
        ("box.hs.test", "flagged_server_name"),
        ("my Den-Host", "flagged_host_name"),
        ("osuser", "flagged_user_name"),
        ("alice on den-host", "flagged_localpart"),
    ] {
        assert_eq!(answer(name, None).0, why, "{name}");
        assert_eq!(answer(name, Some("quiet-otter")).0, why, "{name}");
        let changed = format!("{name}!");
        assert_eq!(answer(name, Some(&changed)).0, why, "{name}");
        assert_eq!(answer(name, Some(name)), ("sent", Some(name.to_owned())));
    }
}

/// A name no entry flags is sent without a confirmation, and with one of
/// another name, as typed, byte for byte, white space around it included.
#[test]
fn a_clean_name_is_sent_as_typed() {
    for name in [
        "quiet-otter",
        " quiet otter ",
        "Lantern\u{2003}Hill",
        "ali ce",
    ] {
        let (word, sent) = answer(name, None);
        assert_eq!(word, "sent", "{name:?}");
        assert_eq!(sent.as_deref().map(str::as_bytes), Some(name.as_bytes()));
        assert_eq!(answer(name, Some("other")).0, "sent");
    }
}

/// "Kyubi sets a name only after the user has seen" the warning
/// (privacy-and-security.md): the dialog takes no name before the user went
/// on past it, and one name at a time after.
#[test]
fn no_name_is_asked_before_the_warning_or_while_one_waits() {
    let mut dialog = NameDialog::open(accounts().0);
    assert_eq!(dialog.stage(), DialogStage::Warning);
    assert!(!dialog.offer());
    assert!(dialog.ask("quiet-otter".to_owned(), false).is_none());
    assert!(dialog.ask("quiet-otter".to_owned(), true).is_none());
    assert_eq!(dialog.stage(), DialogStage::Warning);
    assert!(dialog.go_on());
    assert!(!dialog.go_on(), "the warning is passed once");
    assert_eq!(dialog.stage(), DialogStage::Naming);
    let ask = dialog.ask("quiet-otter".to_owned(), true).expect("an ask");
    assert!(
        !ask.confirmed(),
        "nothing was flagged, so nothing is confirmed"
    );
    assert_eq!(dialog.stage(), DialogStage::Sending);
    assert!(dialog.ask("quiet-otter".to_owned(), false).is_none());
    assert!(!dialog.offer());
    assert!(dialog.failed());
    assert_eq!(dialog.stage(), DialogStage::Naming);
}

/// A flag counts only in the dialog that waits for it, and only until the
/// field changes: a generated name takes it away, and so does another text.
/// Sending the flagged text again without choosing to is refused again.
#[test]
fn a_flag_is_confirmed_only_while_it_is_shown() {
    let flagged = || {
        let mut dialog = past_the_warning();
        let ask = dialog.ask("osuser".to_owned(), false).expect("an ask");
        let Err(NameRefusal::Flagged(flag)) = permit(ask) else {
            panic!("the name holds the OS user name");
        };
        (dialog, flag)
    };
    let confirmed = |dialog: &mut NameDialog, anyway| {
        let ask = dialog.ask("osuser".to_owned(), anyway).expect("an ask");
        ask.confirmed()
    };
    let (mut dialog, flag) = flagged();
    assert!(dialog.flagged(flag));
    assert_eq!(dialog.stage(), DialogStage::Flagged(3));
    assert!(confirmed(&mut dialog, true));

    let (mut dialog, flag) = flagged();
    assert!(dialog.flagged(flag));
    assert!(!confirmed(&mut dialog, false), "not chosen");

    let (mut dialog, flag) = flagged();
    assert!(dialog.flagged(flag));
    assert!(dialog.offer());
    assert!(
        !confirmed(&mut dialog, true),
        "a generated name came between"
    );

    // Another account's dialog waits for the same text.
    let (_, flag) = flagged();
    let mut other = NameDialog::open(accounts().1);
    assert!(other.go_on());
    assert!(other.ask("osuser".to_owned(), false).is_some());
    assert!(!other.flagged(flag));
    assert_eq!(other.stage(), DialogStage::Sending);
}

/// What one account's dialog asked, no other account sends, whatever the
/// name.
#[test]
fn an_ask_goes_only_to_its_own_account() {
    for name in ["quiet-otter", "osuser", " "] {
        let ask = past_the_warning()
            .ask(name.to_owned(), false)
            .expect("an ask");
        assert!(matches!(
            typed_permit(ask, accounts().1, &avoid()),
            Err(NameRefusal::OtherAccount)
        ));
    }
}

/// Both ways to the question (D545), the wish and an empty submit, from the
/// field and from a flagged name. While it is asked no name goes out, and
/// "no" leads back to the field with nothing sent: a yes that comes after
/// it takes nothing away.
#[test]
fn a_removal_is_asked_about_first() {
    let ways: [fn(&mut NameDialog); 2] = [
        |dialog| assert!(dialog.propose_removal()),
        |dialog| assert!(dialog.ask(String::new(), false).is_none()),
    ];
    for way in ways {
        for start in [past_the_warning, showing_a_flag] {
            let mut dialog = start();
            assert!(dialog.confirm_removal().is_none(), "nothing was asked");
            way(&mut dialog);
            assert_eq!(dialog.stage(), DialogStage::Question);
            assert!(dialog.ask("quiet-otter".to_owned(), true).is_none());
            assert_eq!(dialog.stage(), DialogStage::Question);
            assert!(dialog.keep_name());
            assert_eq!(dialog.stage(), DialogStage::Naming);
            assert!(!dialog.keep_name(), "the question is answered once");
            assert!(dialog.confirm_removal().is_none());
            assert_eq!(dialog.stage(), DialogStage::Naming);

            way(&mut dialog);
            assert!(dialog.confirm_removal().is_some());
            assert_eq!(dialog.stage(), DialogStage::Removing);
            assert!(dialog.confirm_removal().is_none(), "one removal for a yes");
        }
    }
}

/// The question comes past the warning that names are public (D545), and
/// not while a name waits for its answer.
#[test]
fn no_removal_is_asked_about_before_the_warning_or_while_a_name_waits() {
    let mut dialog = NameDialog::open(accounts().0);
    assert!(!dialog.propose_removal());
    assert!(dialog.confirm_removal().is_none());
    assert_eq!(dialog.stage(), DialogStage::Warning);

    let mut dialog = past_the_warning();
    assert!(dialog.ask("quiet-otter".to_owned(), false).is_some());
    assert!(!dialog.propose_removal());
    assert!(dialog.confirm_removal().is_none());
    assert_eq!(dialog.stage(), DialogStage::Sending);
}

/// While a removal runs nothing else goes out, and one that failed leads
/// back to the field, from where the user can try again (D545).
#[test]
fn a_failed_removal_can_be_tried_again() {
    let mut dialog = past_the_warning();
    for _ in 0..2 {
        assert!(!dialog.removal_failed(), "none runs");
        assert!(dialog.propose_removal());
        assert!(!dialog.removal_failed(), "none runs");
        assert!(dialog.confirm_removal().is_some());
        assert!(dialog.ask("quiet-otter".to_owned(), true).is_none());
        assert!(dialog.ask(String::new(), true).is_none());
        assert!(!dialog.propose_removal());
        assert!(!dialog.keep_name());
        assert_eq!(dialog.stage(), DialogStage::Removing);
        assert!(dialog.removal_failed());
        assert_eq!(dialog.stage(), DialogStage::Naming);
    }
    assert!(dialog.ask("quiet-otter".to_owned(), false).is_some());
}

/// The user's yes, in the dialog of `acct`.
fn yes(acct: AcctId) -> RemovalAsk {
    let mut dialog = NameDialog::open(acct);
    assert!(dialog.go_on());
    assert!(dialog.propose_removal());
    dialog.confirm_removal().expect("the question is asked")
}

/// What one account's dialog asked to take away, no other account does.
#[test]
fn a_removal_goes_only_to_its_own_account() {
    let (one, two) = accounts();
    for (asked, actor) in [(one, one), (one, two), (two, one), (two, two)] {
        assert_eq!(
            removal_permit(yes(asked), actor).is_some(),
            asked == actor,
            "the same account or not"
        );
    }
}

/// No name, a blank one and a name are three things to a server (D545), and
/// a name of white space alone "is a name".
#[test]
fn a_blank_name_is_told_from_none_and_from_white_space() {
    let word = |name: Option<&str>| match name_found(name) {
        NameFound::Absent => "none",
        NameFound::Empty => "blank",
        NameFound::Named => "a name",
    };
    assert_eq!(word(None), "none");
    assert_eq!(word(Some("")), "blank");
    for name in ["quiet-otter", "x", "\u{200B}", "\0"] {
        assert_eq!(word(Some(name)), "a name", "{name:?}");
    }
    for c in WHITE_SPACE {
        assert_eq!(
            word(Some(&c.to_string())),
            "a name",
            "U+{:04X}",
            u32::from(c)
        );
    }
}

/// The server answered a request "by doing it or by refusing it"; one that
/// was lost, or that the server or a proxy before it "could not take just
/// then", has no answer (D545). The statuses D545 does not settle are left
/// out: 1xx, 3xx, 401, 408, 500, 501 and the rest of 5xx.
#[test]
fn a_request_is_answered_when_it_was_done_or_refused() {
    let answered = |status| match request_end(status) {
        RequestEnd::Answered => true,
        RequestEnd::Unanswered => false,
    };
    for status in [200, 400, 403, 404, 405] {
        assert!(answered(Some(status)), "{status}");
    }
    assert!(!answered(None), "lost on the way");
    for status in [429, 502, 503, 504] {
        assert!(!answered(Some(status)), "{status}");
    }
}

/// Everything a read of the device can find; `None` is a read that failed.
/// The `match` has no wildcard, so a new variant asks for its place here.
fn finds() -> Vec<Option<NameFound>> {
    let mut all = vec![None];
    while let Some(next) = match all[all.len() - 1] {
        None => Some(NameFound::Absent),
        Some(NameFound::Absent) => Some(NameFound::Empty),
        Some(NameFound::Empty) => Some(NameFound::Named),
        Some(NameFound::Named) => None,
    } {
        all.push(Some(next));
    }
    all
}

/// Every way a request can end, by a `match` with no wildcard.
fn ends() -> Vec<RequestEnd> {
    let mut all = vec![RequestEnd::Answered];
    while let Some(next) = match all[all.len() - 1] {
        RequestEnd::Answered => Some(RequestEnd::Unanswered),
        RequestEnd::Unanswered => None,
    } {
        all.push(next);
    }
    all
}

const READ: &str = "read the device";
const WITHOUT: &str = "rename without a name";
const BLANK: &str = "rename to the empty name";

/// What kyubi says at the end, by a `match` with no wildcard.
fn said(outcome: RemovalOutcome) -> &'static str {
    match outcome {
        RemovalOutcome::NoName { already: true } => "had no name",
        RemovalOutcome::NoName { already: false } => "has no name now",
        RemovalOutcome::EmptyName { already: true } => "had a blank name",
        RemovalOutcome::EmptyName { already: false } => "has a blank name now",
        RemovalOutcome::StillNamed => "the name still stands",
        RemovalOutcome::NotSent => "nothing was sent",
        RemovalOutcome::Unknown => "not known",
    }
}

/// D545, "No name where the server has a way to it", as a table: the
/// requests in their order and what is said, for what the reads find and
/// how the two renames end.
fn expected(
    finds: [Option<NameFound>; 3],
    ends: [RequestEnd; 2],
) -> (&'static [&'static str], &'static str) {
    use NameFound::{Absent, Empty, Named};
    use RequestEnd::{Answered, Unanswered};
    // Said after a rename went out, when no other follows.
    let after = |found| match found {
        Some(Absent) => "has no name now",
        Some(Empty) => "has a blank name now",
        Some(Named) => "the name still stands",
        None => "not known",
    };
    let [first, second, third] = finds;
    match first {
        None => (&[READ], "nothing was sent"),
        Some(Absent) => (&[READ], "had no name"),
        Some(Empty) => (&[READ], "had a blank name"),
        Some(Named) => match (second, ends[0]) {
            (Some(Named), Answered) => (&[READ, WITHOUT, READ, BLANK, READ], after(third)),
            (Some(Named), Unanswered) | (None | Some(Absent | Empty), Answered | Unanswered) => {
                (&[READ, WITHOUT, READ], after(second))
            }
        },
    }
}

/// A removal driven to its end over every combination of what its three
/// reads find and how its two renames end: 256, which take 18 ways.
#[test]
fn a_removal_sends_what_the_design_lists_and_says_what_it_saw() {
    let mut combinations = 0;
    let mut ways = std::collections::BTreeSet::new();
    for first in finds() {
        for second in finds() {
            for third in finds() {
                for one in ends() {
                    for two in ends() {
                        combinations += 1;
                        let (reads, renames) = ([first, second, third], [one, two]);
                        let (trace, outcome, used) = drive(reads, renames);
                        let (requests, says) = expected(reads, renames);
                        let case = format!("{used:?}");
                        assert_eq!(trace, requests, "{case}");
                        assert_eq!(said(outcome), says, "{case}");
                        ways.insert(case);
                    }
                }
            }
        }
    }
    assert_eq!(combinations, 256);
    assert_eq!(ways.len(), 18);
}

/// One removal, with these answers: its requests in their order, its end,
/// and the answers it took, in words.
fn drive(
    finds: [Option<NameFound>; 3],
    ends: [RequestEnd; 2],
) -> (Vec<&'static str>, RemovalOutcome, Vec<&'static str>) {
    let own = accounts().0;
    let (mut finds, mut ends) = (finds.into_iter(), ends.into_iter());
    let (mut trace, mut used) = (Vec::new(), Vec::new());
    let mut step = removal_permit(yes(own), own)
        .expect("the dialog's own account")
        .begin();
    loop {
        step = match step {
            RemovalStep::Read(read) => {
                trace.push(READ);
                let found = finds.next().expect("three reads at most");
                used.push(match found {
                    None => "failed",
                    Some(NameFound::Absent) => "none",
                    Some(NameFound::Empty) => "blank",
                    Some(NameFound::Named) => "a name",
                });
                read.answered(found)
            }
            RemovalStep::Send(request) => {
                trace.push(match request.display_name() {
                    None => WITHOUT,
                    Some("") => BLANK,
                    Some(_) => "rename to another name",
                });
                let end = ends.next().expect("two renames at most");
                used.push(match end {
                    RequestEnd::Answered => "answered",
                    RequestEnd::Unanswered => "unanswered",
                });
                request.over(end)
            }
            RemovalStep::End(outcome) => return (trace, outcome, used),
        };
    }
}

/// The old name is gone when the device has no name or a blank one, and
/// not when it stands, or when kyubi does not know.
#[test]
fn the_name_is_gone_only_when_a_read_showed_it() {
    for already in [false, true] {
        assert!(RemovalOutcome::NoName { already }.name_gone());
        assert!(RemovalOutcome::EmptyName { already }.name_gone());
    }
    assert!(!RemovalOutcome::StillNamed.name_gone());
    assert!(!RemovalOutcome::NotSent.name_gone());
    assert!(!RemovalOutcome::Unknown.name_gone());
}

/// What the user, and an actor's answer, may do to an open dialog. A name
/// is a place in [`NAMES`].
#[derive(Clone, Debug)]
enum Act {
    GoOn,
    Offer,
    /// Submit a name, or choose to send it anyway.
    Submit(usize, bool),
    /// The answer to the name the dialog waits for.
    Answer,
    /// A flag that comes late: for a name, of the dialog of either account.
    Late(usize, bool),
    Failed,
    /// The wish to take the name away.
    Propose,
    /// The question answered with no.
    Keep,
    /// The question answered with yes, and the ask given to the actor of
    /// the dialog's own account or of the other.
    Confirm(bool),
    RemovalFailed,
}

/// Names the tests submit; those before [`CLEAN`] hold an entry of
/// `avoid`, and the first two differ in case alone.
const NAMES: [&str; 6] = [
    "osuser",
    "OSuser",
    "alice on den-host",
    "quiet-otter",
    "",
    " ",
];
const CLEAN: usize = 3;
const EMPTY: usize = 4;

fn act() -> impl Strategy<Value = Act> {
    prop_oneof![
        1 => Just(Act::GoOn),
        1 => Just(Act::Offer),
        6 => (0..NAMES.len(), any::<bool>()).prop_map(|(n, anyway)| Act::Submit(n, anyway)),
        6 => Just(Act::Answer),
        2 => (0..CLEAN, any::<bool>()).prop_map(|(n, own)| Act::Late(n, own)),
        1 => Just(Act::Failed),
        2 => Just(Act::Propose),
        2 => Just(Act::Keep),
        3 => any::<bool>().prop_map(Act::Confirm),
        2 => Just(Act::RemovalFailed),
    ]
}

/// What the user has in front of them, as the design tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    Warning,
    Field,
    Waiting(usize),
    /// This very name, shown with the entry it holds.
    Flag(usize),
    /// Whether to take the name away.
    Question,
    Removing,
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    /// Any run of steps: a name is asked only past the warning, one at a
    /// time; a flagged name is sent only when the user, looking at that
    /// very name flagged, chose to send it; a flag of another account's
    /// dialog, or of another name, changes nothing; the wish and the empty
    /// text lead to the question; and a removal is asked for only by a yes
    /// to it, for the dialog's own account.
    #[test]
    fn no_run_of_steps_sends_what_the_user_did_not_choose(
        acts in proptest::collection::vec(act(), 0..40)
    ) {
        let (own, other) = accounts();
        let mut dialog = NameDialog::open(own);
        let mut shown = Shown::Warning;
        let mut asked: Option<(NameAsk, bool)> = None;
        for act in acts {
            match act {
                Act::GoOn => {
                    prop_assert_eq!(dialog.go_on(), shown == Shown::Warning);
                    if shown == Shown::Warning {
                        shown = Shown::Field;
                    }
                }
                Act::Offer => {
                    let free = matches!(shown, Shown::Field | Shown::Flag(_));
                    prop_assert_eq!(dialog.offer(), free);
                    if free {
                        shown = Shown::Field;
                    }
                }
                Act::Submit(n, anyway) => {
                    let free = matches!(shown, Shown::Field | Shown::Flag(_));
                    let ask = dialog.ask(NAMES[n].to_owned(), anyway);
                    prop_assert_eq!(ask.is_some(), free && n != EMPTY);
                    if free && n == EMPTY {
                        shown = Shown::Question;
                    }
                    if let Some(ask) = ask {
                        asked = Some((ask, anyway && shown == Shown::Flag(n)));
                        shown = Shown::Waiting(n);
                    }
                }
                Act::Answer => {
                    let (Shown::Waiting(n), Some((ask, chosen))) = (shown, asked.take()) else {
                        continue;
                    };
                    match permit(ask) {
                        Ok(permit) => {
                            prop_assert_eq!(permit.name(), NAMES[n]);
                            prop_assert!(n == CLEAN || (n < CLEAN && chosen));
                            // The rename is done, and the dialog closes.
                            return Ok(());
                        }
                        Err(NameRefusal::Flagged(flag)) => {
                            prop_assert!(n < CLEAN && !chosen);
                            prop_assert!(dialog.flagged(flag));
                            shown = Shown::Flag(n);
                        }
                        Err(_) => {
                            prop_assert!(n > CLEAN);
                            prop_assert!(dialog.failed());
                            shown = Shown::Field;
                        }
                    }
                }
                Act::Late(n, of_own) => {
                    let acct = if of_own { own } else { other };
                    let mut elsewhere = NameDialog::open(acct);
                    prop_assert!(elsewhere.go_on());
                    let ask = elsewhere.ask(NAMES[n].to_owned(), false).expect("an ask");
                    let Err(NameRefusal::Flagged(flag)) = typed_permit(ask, acct, &avoid()) else {
                        return Err(TestCaseError::fail("the name holds an entry"));
                    };
                    let fits = of_own && shown == Shown::Waiting(n);
                    prop_assert_eq!(dialog.flagged(flag), fits);
                    if fits {
                        shown = Shown::Flag(n);
                        asked = None;
                    }
                }
                Act::Failed => {
                    let waits = matches!(shown, Shown::Waiting(_));
                    prop_assert_eq!(dialog.failed(), waits);
                    if waits {
                        shown = Shown::Field;
                        asked = None;
                    }
                }
                Act::Propose => {
                    let free = matches!(shown, Shown::Field | Shown::Flag(_));
                    let took = dialog.propose_removal();
                    // Whether a second wish at the question counts as taken,
                    // the design does not say; the question stays either way.
                    if shown != Shown::Question {
                        prop_assert_eq!(took, free);
                    }
                    if free {
                        shown = Shown::Question;
                    }
                }
                Act::Keep => {
                    prop_assert_eq!(dialog.keep_name(), shown == Shown::Question);
                    if shown == Shown::Question {
                        shown = Shown::Field;
                    }
                }
                Act::Confirm(of_own) => {
                    let ask = dialog.confirm_removal();
                    prop_assert_eq!(ask.is_some(), shown == Shown::Question);
                    if let Some(ask) = ask {
                        let actor = if of_own { own } else { other };
                        prop_assert_eq!(removal_permit(ask, actor).is_some(), of_own);
                        shown = Shown::Removing;
                    }
                }
                Act::RemovalFailed => {
                    prop_assert_eq!(dialog.removal_failed(), shown == Shown::Removing);
                    if shown == Shown::Removing {
                        shown = Shown::Field;
                    }
                }
            }
            let agrees = match (dialog.stage(), shown) {
                (DialogStage::Warning, Shown::Warning)
                | (DialogStage::Naming, Shown::Field)
                | (DialogStage::Sending, Shown::Waiting(_))
                | (DialogStage::Question, Shown::Question)
                | (DialogStage::Removing, Shown::Removing) => true,
                (DialogStage::Flagged(entry), Shown::Flag(n)) => entry == [3, 3, 0][n],
                _ => false,
            };
            prop_assert!(agrees, "{:?} is shown", shown);
        }
    }
}
