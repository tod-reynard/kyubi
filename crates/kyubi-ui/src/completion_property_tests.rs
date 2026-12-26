// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Property tests of `kyubi_core::completion` (component 108 of
//! verification.md, CM-1 to CM-13), kept in the shell that consumes it
//! because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! They were written from the properties in prose, the signatures and D410
//! to D412, by someone who had read neither the specification functions nor
//! the bodies (D77). They check that the specification says what was meant,
//! against rules written apart with the standard library: the draft as a row
//! of characters searched backwards from the caret, the menu as an iterator
//! that goes round, and the grid as the list of its cells.

use kyubi_core::completion::{
    Completes, GridPlace, GridStep, LoadStep, MenuStep, MirrorStep, StoreStep, Trigger,
    completion_at, grid_move, load_step, menu_move, mirror_step, space_after, store_step,
};
use kyubi_core::composer::Mention;

/// What a menu completes, where it replaces from, and where its query
/// starts, in a form that can be printed.
type Menu = Option<(&'static str, usize, usize)>;

/// The most bytes from a word's start, sign included, to the caret.
const LONGEST: usize = 128;

/// The characters a sign may stand behind, besides white space and those
/// outside ASCII: opening brackets, quotation marks and Markdown's marks.
const MARKS: &str = "([{<\"'*_~|>";

/// The characters before which a completion gets no space.
const CLOSERS: &str = " \t\n\r)]}>\"',.;:!?*_~|`-/";

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

fn printed(trigger: Option<Trigger>) -> Menu {
    trigger.map(|trigger| {
        let kind = match trigger.kind {
            Completes::People => "people",
            Completes::Rooms => "rooms",
            Completes::Emoji => "emoji",
            Completes::Command => "command",
        };
        (kind, trigger.start, trigger.query)
    })
}

fn mention_list(ranges: &[(usize, usize)]) -> Vec<Mention> {
    ranges
        .iter()
        .map(|&(start, end)| Mention { start, end })
        .collect()
}

/// What the core answers.
fn answer(
    draft: &str,
    caret: usize,
    ranges: &[(usize, usize)],
    editing: bool,
    asked: bool,
) -> Menu {
    let mentions = mention_list(ranges);
    printed(completion_at(
        draft.as_bytes(),
        caret,
        &mentions,
        editing,
        asked,
    ))
}

/// The draft with one place for each byte: a character stands at its first
/// byte, and its other bytes hold nothing.
fn cells(draft: &str) -> Vec<Option<char>> {
    let mut cells = vec![None; draft.len()];
    for (at, c) in draft.char_indices() {
        cells[at] = Some(c);
    }
    cells
}

/// SL-6: no mention is empty, none ends past the draft's end, and each ends
/// where the next starts or before it.
fn is_mention_list(ranges: &[(usize, usize)], len: usize) -> bool {
    ranges.iter().all(|&(start, end)| start < end && end <= len)
        && ranges.windows(2).all(|pair| pair[0].1 <= pair[1].0)
}

/// CM-2 for `:`: two or more bytes of a short code, and a digit behind a
/// `+` or `-` that comes first.
fn is_short_code(query: &[Option<char>]) -> bool {
    let code: Option<String> = query.iter().copied().collect();
    code.is_some_and(|code| {
        let signed = code.strip_prefix(['+', '-']);
        code.len() >= 2
            && code
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_+-".contains(c))
            && signed.is_none_or(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
    })
}

/// CM-1 to CM-5 written apart.
fn wanted(
    draft: &str,
    caret: usize,
    ranges: &[(usize, usize)],
    editing: bool,
    asked: bool,
) -> Menu {
    // CM-5.
    if caret > draft.len()
        || !is_mention_list(ranges, draft.len())
        || ranges
            .iter()
            .any(|&(start, end)| start < caret && caret < end)
    {
        return None;
    }
    let cells = cells(draft);
    // The word the caret stands in: back to white space, a mention or the
    // draft's start.
    let word = (1..=caret)
        .rev()
        .find(|&at| cells[at - 1].is_some_and(is_space) || ranges.iter().any(|r| r.1 == at))
        .unwrap_or(0);
    // CM-1.
    let starts_a_word = |at: usize| {
        at == word
            || cells[at - 1].is_none_or(|before| !before.is_ascii() || MARKS.contains(before))
    };
    // CM-2 and CM-3: the open sign nearest the caret.
    let open = (word..caret)
        .rev()
        .filter(|&at| caret - at <= LONGEST && starts_a_word(at))
        .find_map(|at| {
            let kind = match cells[at]? {
                '@' => "people",
                '#' => "rooms",
                ':' if is_short_code(&cells[at + 1..caret]) => "emoji",
                '/' if at == 0 && !editing && !draft.starts_with("//") => "command",
                _ => return None,
            };
            Some((kind, at, at + 1))
        });
    if open.is_some() || !asked {
        return open;
    }
    // CM-4.
    let bare = (word..caret).find(|&at| !cells[at].is_some_and(|c| MARKS.contains(c)))?;
    (caret - bare <= LONGEST).then_some(("people", bare, bare))
}

/// The core's answer is the rule's, for every caret from the draft's start
/// to past its end, in and out of an edit, asked and not. `seen` counts the
/// menus that opened, by what they complete.
fn agrees(draft: &str, ranges: &[(usize, usize)], seen: &mut Seen) {
    for caret in (0..=draft.len() + 2).chain([usize::MAX]) {
        for editing in [false, true] {
            for asked in [false, true] {
                let menu = answer(draft, caret, ranges, editing, asked);
                assert_eq!(
                    menu,
                    wanted(draft, caret, ranges, editing, asked),
                    "{draft:?} at {caret}, mentions {ranges:?}, editing {editing}, asked {asked}"
                );
                seen.count(menu);
            }
        }
    }
}

/// How many menus opened of each kind, so that a test which never opens one
/// does not pass for one that does.
#[derive(Default)]
struct Seen {
    people: usize,
    rooms: usize,
    emoji: usize,
    command: usize,
    word: usize,
}

impl Seen {
    fn count(&mut self, menu: Menu) {
        match menu {
            Some((_, start, query)) if start == query => self.word += 1,
            Some(("people", ..)) => self.people += 1,
            Some(("rooms", ..)) => self.rooms += 1,
            Some(("emoji", ..)) => self.emoji += 1,
            Some(("command", ..)) => self.command += 1,
            _ => {}
        }
    }

    fn least(&self) -> usize {
        [self.people, self.rooms, self.emoji, self.command, self.word]
            .into_iter()
            .min()
            .unwrap_or(0)
    }
}

/// A small seeded generator (`SplitMix64`), so that every run tests the same.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number below `bound`, which is not 0.
    fn below(&mut self, bound: usize) -> usize {
        let bound = u64::try_from(bound).expect("a small bound");
        usize::try_from(self.next() % bound).expect("below a small bound")
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }

    fn draft(&mut self, from: &[&str], longest: usize) -> String {
        (0..self.below(longest + 1))
            .map(|_| self.pick(from))
            .collect()
    }

    /// Up to three mentions of a draft of `len` bytes, in order and apart,
    /// some of them side by side.
    fn mentions(&mut self, len: usize) -> Vec<(usize, usize)> {
        let mut ends: Vec<usize> = (0..self.below(7)).map(|_| self.below(len + 1)).collect();
        ends.sort_unstable();
        let mut ranges = Vec::new();
        let mut from = 0;
        for end in ends {
            if self.below(3) > 0 && from < end {
                ranges.push((from, end));
            }
            from = end;
        }
        ranges.truncate(3);
        ranges
    }

    /// Ranges of any kind: empty, turned round, past the end, over each
    /// other, out of order, and now and then a mention list after all.
    fn ranges(&mut self, len: usize) -> Vec<(usize, usize)> {
        (0..=self.below(3))
            .map(|_| (self.below(len + 2), self.below(len + 2)))
            .collect()
    }
}

/// What the random drafts are made of: every sign, bracket, quotation mark
/// and Markdown mark, all four kinds of white space and two outside ASCII,
/// letters, digits, and characters of two, three and four bytes.
const PIECES: [&str; 52] = [
    "@", "@", "@", "#", "#", ":", ":", ":", ":", "/", "/", "/", "+", "-", "_", " ", " ", "\t",
    "\n", "\r", "(", "[", "{", "<", "\"", "'", "*", "~", "|", ">", ")", "]", "}", "`", ",", ".",
    "\\", "a", "b", "ca", "Z", "1", "30", "é", "ß", "日", "「", "\u{a0}", "\u{3000}", "🦊", "tada",
    "\u{0b}",
];

/// The caret's place in a draft written with `‸` for the caret.
fn split(marked: &str) -> (String, usize) {
    let (before, after) = marked.split_once('‸').expect("the case marks a caret");
    (format!("{before}{after}"), before.len())
}

/// One written case, with nothing mentioned. The rule written apart is held
/// to the case too.
fn case(marked: &str, editing: bool, asked: bool, menu: Menu) {
    let (draft, caret) = split(marked);
    assert_eq!(
        answer(&draft, caret, &[], editing, asked),
        menu,
        "{marked:?}, editing {editing}, asked {asked}"
    );
    assert_eq!(
        wanted(&draft, caret, &[], editing, asked),
        menu,
        "the rule on {marked:?}, editing {editing}, asked {asked}"
    );
}

/// The menu a sign at `start` opens.
#[expect(
    clippy::unnecessary_wraps,
    reason = "reads as the menu it is compared with"
)]
fn sign(kind: &'static str, start: usize) -> Menu {
    Some((kind, start, start + 1))
}

/// CM-1 to CM-3: the design's examples (D410) and those of the properties.
#[test]
fn the_designs_cases_of_signs() {
    let typed = |marked: &str, menu| case(marked, false, false, menu);
    // A sign with a word behind it, and `@` and `#` with nothing.
    typed("hi @ca‸", sign("people", 3));
    typed("@‸", sign("people", 0));
    typed("#‸", sign("rooms", 0));
    typed("see #gard‸", sign("rooms", 4));
    typed("a\t@b‸", sign("people", 2));
    typed("a\n@b‸", sign("people", 2));
    typed("a\r@b‸", sign("people", 2));
    // The caret in the middle of the word: what follows it is not read.
    typed("hi @c‸arol", sign("people", 3));
    typed(":ta‸da: x", sign("emoji", 0));
    // In front of the sign and in another word nothing is open.
    typed("hi ‸@ca", None);
    typed("@ca ‸", None);
    typed("@ca x‸", None);
    typed("‸", None);
    // An address opens nothing, nor does a sign behind any other character
    // of ASCII, a comma, a hyphen and a backtick included.
    for before in "ax1.,;:!?)]}-+=/\\`@#$%^&\u{0b}\u{0c}\0\u{7f}".chars() {
        typed(&format!("n{before}@host‸"), None);
    }
    typed("name@host‸", None);
    // Behind each bracket, quotation mark and Markdown mark it does, also in
    // the middle of a word.
    for before in MARKS.chars() {
        typed(&format!("{before}@ca‸"), sign("people", 1));
        typed(&format!("n{before}#ca‸"), sign("rooms", 2));
    }
    // Text without spaces between its words, and a space outside ASCII.
    typed("你好@ca‸", sign("people", 6));
    typed("é#ca‸", sign("rooms", 2));
    typed("🦊:ta‸", sign("emoji", 4));
    typed("a\u{a0}@b‸", sign("people", 3));
    // A space outside ASCII does not end a word.
    typed("@a\u{a0}b‸", sign("people", 0));
    // The nearest sign that opens, past one that does not.
    typed("#a(@b‸", sign("people", 3));
    typed("@a(#b‸", sign("rooms", 3));
    typed("@a@b‸", sign("people", 0));
    typed("@a(:b‸", sign("people", 0));
    typed("@a(/b‸", sign("people", 0));
}

/// CM-2: `:` waits for two bytes of a short code.
#[test]
fn the_designs_cases_of_short_codes() {
    let typed = |marked: &str, menu| case(marked, false, false, menu);
    let opens = [
        ":ta‸", ":tada‸", ":+1‸", ":-1‸", ":30‸", ":_a‸", ":a+‸", ":a-‸", ":1-‸", ":T_‸", ":+1a‸",
    ];
    for marked in opens {
        typed(marked, sign("emoji", 0));
    }
    let stays_text = [
        ":‸", ":)‸", ":t‸", ":1‸", ":+‸", ":-‸", ":-D‸", ":-P‸", ":+a‸", ":++‸", ":--1‸", ":-)‸",
        ":ta:‸", "::ta‸", ":é‸", ":aé‸", ":a.‸", ":a b‸", "10:30‸", "a:ta‸", ":(‸", ":/a‸",
    ];
    for marked in stays_text {
        typed(marked, None);
    }
}

/// CM-2: `/` completes a command at the draft's start alone, not in an
/// edit, and not where a second `/` follows.
#[test]
fn the_designs_cases_of_commands() {
    for marked in ["/‸", "/m‸", "/m‸e hi", "/me‸", "/a/b‸", "/a.b‸", "/‸ x"] {
        case(marked, false, false, sign("command", 0));
        case(marked, true, false, None);
    }
    for marked in [
        "//‸", "//x‸", "/‸/x", " /me‸", "\n/me‸", "(/me‸", "/me ‸", "é/me‸",
    ] {
        case(marked, false, false, None);
    }
    // An edit has every other completion, and so has a command.
    case("/me @ca‸", true, false, sign("people", 4));
    case("/me @ca‸", false, false, sign("people", 4));
    case("/(@ca‸", false, false, sign("people", 2));
    case("/(:ta‸", true, false, sign("emoji", 2));
    // Behind a mention `/` is not at the draft's start.
    assert_eq!(answer("@Bo/me", 6, &[(0, 3)], false, false), None);
    assert_eq!(
        answer("@Bo@me", 6, &[(0, 3)], false, false),
        sign("people", 3)
    );
}

/// CM-4: `tab` completes the word before the caret as a person's name, and
/// answers as typing does where a sign is open.
#[test]
fn the_designs_cases_of_asking() {
    let asked = |marked: &str, start: Option<usize>| {
        case(marked, false, false, None);
        case(marked, false, true, start.map(|at| ("people", at, at)));
        case(marked, true, true, start.map(|at| ("people", at, at)));
    };
    asked("ca‸", Some(0));
    asked("hi ca‸", Some(3));
    asked("hi c‸arol", Some(3));
    asked("(ca‸", Some(1));
    asked("**\"ca‸", Some(3));
    asked("o'brien‸", Some(0));
    asked("(o'brien‸", Some(1));
    asked("name@host‸", Some(0));
    asked("`ca‸", Some(0));
    asked(")ca‸", Some(0));
    asked("a\u{a0}b‸", Some(0));
    asked("éa‸", Some(0));
    asked(":)‸", Some(0));
    asked("10:30‸", Some(0));
    asked("//x‸", Some(0));
    asked("(/x‸", Some(1));
    // Nothing before the caret, or nothing but marks.
    asked("‸", None);
    asked("‸ca", None);
    asked("hi ‸", None);
    asked("hi\n‸ca", None);
    for mark in MARKS.chars() {
        asked(&format!("{mark}‸"), None);
        asked(&format!("{mark}ca‸"), Some(1));
        asked(&format!("a{mark}‸"), Some(0));
    }
    case("hi @ca‸", false, true, sign("people", 3));
    case("#ca‸", true, true, sign("rooms", 0));
    case("/me‸", false, true, sign("command", 0));
    case("/me‸", true, true, Some(("people", 0, 0)));
    // The word ends at a mention.
    assert_eq!(answer("@Boca", 5, &[(0, 3)], false, false), None);
    assert_eq!(
        answer("@Boca", 5, &[(0, 3)], false, true),
        Some(("people", 3, 3))
    );
    assert_eq!(answer("@Boca", 3, &[(0, 3)], false, true), None);
}

/// CM-5: a caret past the end or inside a mention and what is no mention
/// list open nothing, asked or not, beside a word that opens without them.
#[test]
fn what_is_refused() {
    let draft = "@Bo @Al @ca";
    for asked in [false, true] {
        let at = |caret, ranges: &[(usize, usize)]| answer(draft, caret, ranges, false, asked);
        let open = sign("people", 8);
        assert_eq!(at(11, &[]), open);
        assert_eq!(at(11, &[(0, 3), (4, 7)]), open);
        assert_eq!(at(11, &[(0, 3), (3, 8)]), open, "side by side");
        // A list is judged whole, also what stands behind the caret.
        let broken: [&[(usize, usize)]; 10] = [
            &[(0, 0)],
            &[(3, 3)],
            &[(11, 11)],
            &[(3, 0)],
            &[(0, 12)],
            &[(12, 13)],
            &[(0, usize::MAX)],
            &[(4, 7), (0, 3)],
            &[(0, 5), (4, 7)],
            &[(0, 3), (0, 3)],
        ];
        for ranges in broken {
            assert_eq!(at(11, ranges), None, "{ranges:?}");
        }
        assert_eq!(at(3, &[]), sign("people", 0));
        assert_eq!(at(3, &[(4, 7), (7, 7)]), None);
        for caret in [12, 13, usize::MAX] {
            assert_eq!(at(caret, &[]), None, "{caret}");
        }
        // Strictly inside: at the mention's bounds the caret is outside it.
        for caret in 9..11 {
            assert_eq!(at(caret, &[]), open, "{caret}");
            assert_eq!(at(caret, &[(8, 11)]), None, "{caret}");
        }
        assert_eq!(at(11, &[(8, 11)]), None, "a mention ends the word");
        assert_eq!(at(2, &[(2, 3)]), sign("people", 0), "before a mention");
    }
}

/// CM-1 to CM-5: every draft of up to four of twelve characters.
#[test]
fn short_drafts_are_the_rules() {
    let alphabet = ['@', '#', ':', '/', '(', '_', '+', ' ', '1', 'a', '`', 'é'];
    let mut seen = Seen::default();
    let mut last = vec![String::new()];
    for _ in 0..4 {
        for draft in &last {
            agrees(draft, &[], &mut seen);
        }
        last = last
            .iter()
            .flat_map(|draft| alphabet.map(|c| format!("{draft}{c}")))
            .collect();
    }
    for draft in &last {
        agrees(draft, &[], &mut seen);
    }
    assert!(seen.least() > 100, "a kind of menu hardly opened");
}

/// CM-1 to CM-5: random drafts with no mentions, with a mention list, and
/// with ranges that mostly are none.
#[test]
fn random_drafts_are_the_rules() {
    let mut random = Random(108);
    let mut seen = Seen::default();
    let mut beside = Seen::default();
    let mut refused = 0;
    for _ in 0..12_000 {
        let draft = random.draft(&PIECES, 12);
        agrees(&draft, &[], &mut seen);
        let ranges = random.mentions(draft.len());
        assert!(is_mention_list(&ranges, draft.len()));
        agrees(&draft, &ranges, &mut beside);
        let ranges = random.ranges(draft.len());
        refused += usize::from(!is_mention_list(&ranges, draft.len()));
        agrees(&draft, &ranges, &mut beside);
    }
    assert!(seen.least() > 100, "a kind of menu hardly opened");
    assert!(beside.least() > 100, "a kind hardly opened by mentions");
    assert!(refused > 1_000, "hardly a list was none");
}

/// CM-1, CM-3 and CM-4 around the limit: random words of more bytes than a
/// menu reaches back over, with a sign, a mark or a space here and there.
#[test]
fn long_random_drafts_are_the_rules() {
    let mut random = Random(128);
    let mut seen = Seen::default();
    for _ in 0..150 {
        let first = ["", "/", "@", "#", ":", "(", "(@", "é:", "* "];
        let mut draft = random.pick(&first).to_owned();
        let plain = ["a", "1", "_", "é", "日", "🦊"];
        let end = 120 + random.below(30);
        // Half of the drafts hold ASCII alone, so that `:` reaches the limit.
        let plain = &plain[..[3, 6][random.below(2)]];
        while draft.len() < end {
            draft.push_str(if random.below(60) == 0 {
                random.pick(&PIECES)
            } else {
                random.pick(plain)
            });
        }
        let ranges = random.mentions(draft.len());
        agrees(&draft, &[], &mut seen);
        agrees(&draft, &ranges, &mut seen);
    }
    assert!(seen.least() > 100, "a kind of menu hardly opened");
}

/// CM-1 and CM-4: the sign or the word's first byte is at most 128 bytes
/// from the caret, the sign counted, the marks before it not.
#[test]
fn the_limit_is_128_bytes() {
    for bytes in [127, 128, 129] {
        let fits = bytes <= LONGEST;
        let name = "a".repeat(bytes - 1);
        for (first, kind) in [
            ("@", "people"),
            ("#", "rooms"),
            (":", "emoji"),
            ("/", "command"),
        ] {
            let menu = if fits { sign(kind, 0) } else { None };
            for asked in [false, true] {
                case(&format!("{first}{name}‸"), false, asked, menu);
                // What stands behind the caret does not count.
                case(&format!("{first}{name}‸{name}"), false, asked, menu);
            }
        }
        let menu = if fits { sign("people", 4) } else { None };
        case(&format!("hi (@{name}‸"), false, false, menu);
        for (before, start) in [("", 0), ("hi ", 3), ("(", 1), ("**", 2)] {
            let menu = fits.then_some(("people", start, start));
            case(&format!("{before}{name}a‸"), false, true, menu);
        }
        // Over the limit a nearer sign opens all the same.
        case(
            &format!("@{name}(#b‸"),
            false,
            false,
            sign("rooms", bytes + 1),
        );
    }
    // Bytes and not characters: 42 characters of three bytes fit behind a
    // sign, and 43 do not.
    case(
        &format!("@{}‸", "日".repeat(42)),
        false,
        false,
        sign("people", 0),
    );
    case(&format!("@{}‸", "日".repeat(43)), false, true, None);
}

/// CM-13: any bytes, text or not, are answered without a panic, and what is
/// replaced lies before the caret.
#[test]
fn any_bytes_are_answered() {
    let mut random = Random(13);
    let mut opened = 0;
    for _ in 0..20_000 {
        let bytes: Vec<u8> = (0..random.below(10))
            .map(|_| match random.below(3) {
                0 => b"@#:/ (+1a"[random.below(9)],
                _ => random.next().to_le_bytes()[0],
            })
            .collect();
        let ranges = random.mentions(bytes.len());
        let caret = random.below(bytes.len() + 2);
        let menu = completion_at(&bytes, caret, &mention_list(&ranges), false, true);
        if let Some((_, start, query)) = printed(menu) {
            opened += 1;
            assert!(start <= query && query <= caret, "{bytes:?} at {caret}");
            assert!(
                start < caret && caret <= bytes.len(),
                "{bytes:?} at {caret}"
            );
        }
        let _: bool = space_after(&bytes, caret);
    }
    assert!(opened > 1_000, "hardly a menu opened");
}

/// CM-6 written apart: the entries as an iterator that goes round, begun
/// behind the selected one. A selection the menu does not hold is none.
fn wanted_entry(entries: usize, selected: usize, step: MenuStep) -> usize {
    let mut order: Vec<usize> = (0..entries).collect();
    if matches!(step, MenuStep::Previous) {
        order.reverse();
    }
    let behind = order
        .iter()
        .position(|&entry| entry == selected)
        .map_or(0, |place| place + 1);
    order.iter().cycle().nth(behind).copied().unwrap_or(0)
}

/// CM-6: every menu of up to twelve entries, every selection in it and past
/// its end, and the largest menu.
#[test]
fn the_menu_goes_round() {
    for entries in 0..=12 {
        for selected in (0..=entries + 2).chain([usize::MAX - 1, usize::MAX]) {
            for (name, step) in [("next", MenuStep::Next), ("previous", MenuStep::Previous)] {
                assert_eq!(
                    menu_move(entries, selected, step),
                    wanted_entry(entries, selected, step),
                    "{name} from {selected} of {entries}"
                );
            }
        }
    }
    let last = usize::MAX - 1;
    assert_eq!(menu_move(usize::MAX, last, MenuStep::Next), 0);
    assert_eq!(menu_move(usize::MAX, last - 1, MenuStep::Next), last);
    assert_eq!(menu_move(usize::MAX, usize::MAX, MenuStep::Next), 0);
    assert_eq!(menu_move(usize::MAX, 0, MenuStep::Previous), last);
    assert_eq!(menu_move(usize::MAX, last, MenuStep::Previous), last - 1);
    assert_eq!(menu_move(usize::MAX, usize::MAX, MenuStep::Previous), last);
}

/// CM-7: every character of ASCII and some outside it at the caret, with
/// text before and behind, at the draft's end and past it.
#[test]
fn a_space_unless_one_or_a_closer_stands_there() {
    let ascii = (0..=127_u8).map(char::from);
    let mut without = 0;
    for c in ascii.chain(['é', '日', '🦊', '」', '。', '\u{a0}', '\u{3000}']) {
        let wanted = !CLOSERS.contains(c);
        without += usize::from(!wanted);
        for before in ["", "@ca", " ", ")", "é"] {
            for after in ["", "x", " ", ")"] {
                let text = format!("{before}{c}{after}");
                assert_eq!(
                    space_after(text.as_bytes(), before.len()),
                    wanted,
                    "{text:?} at {}",
                    before.len()
                );
            }
            // At the end and past it nothing stands there.
            let text = format!("{before}{c}");
            for caret in [text.len(), text.len() + 1, usize::MAX] {
                assert!(space_after(text.as_bytes(), caret), "{text:?} at {caret}");
            }
        }
    }
    assert_eq!(without, 23, "four kinds of white space and nineteen marks");
    assert!(space_after(b"", 0));
    assert!(space_after(b"", 1));
}

/// CM-8 and CM-9 written apart: the cells in reading order, and the rows
/// that have one.
fn wanted_cell(rows: &[usize], at: (usize, usize), step: GridStep) -> (usize, usize) {
    let cells: Vec<(usize, usize)> = rows
        .iter()
        .enumerate()
        .flat_map(|(row, &columns)| (0..columns).map(move |column| (row, column)))
        .collect();
    let Some(&first) = cells.first() else {
        return (0, 0);
    };
    let Some(place) = cells.iter().position(|&cell| cell == at) else {
        return first;
    };
    // The last cell of a row that is not past the column.
    let in_row = |row: usize| {
        cells
            .iter()
            .copied()
            .rfind(|cell| cell.0 == row && cell.1 <= at.1)
    };
    let to = match step {
        GridStep::Left => place.checked_sub(1).map(|before| cells[before]),
        GridStep::Right => cells.get(place + 1).copied(),
        GridStep::Up => (0..at.0).rev().find_map(in_row),
        GridStep::Down => (at.0 + 1..rows.len()).find_map(in_row),
    };
    to.unwrap_or(at)
}

const GRID_STEPS: [(&str, GridStep); 4] = [
    ("left", GridStep::Left),
    ("right", GridStep::Right),
    ("up", GridStep::Up),
    ("down", GridStep::Down),
];

fn moved(rows: &[usize], (row, column): (usize, usize), step: GridStep) -> (usize, usize) {
    let to = grid_move(rows, GridPlace { row, column }, step);
    (to.row, to.column)
}

/// CM-8, CM-9: every grid of up to four rows of up to three cells, from
/// every place in it, just outside it and far outside it.
#[test]
fn the_grid_is_walked_as_the_rule_says() {
    let mut grids: Vec<Vec<usize>> = vec![Vec::new()];
    let mut from = 0;
    for _ in 0..4 {
        let until = grids.len();
        for shorter in from..until {
            for columns in 0..=3 {
                let mut rows = grids[shorter].clone();
                rows.push(columns);
                grids.push(rows);
            }
        }
        from = until;
    }
    assert_eq!(grids.len(), 1 + 4 + 16 + 64 + 256);
    for rows in &grids {
        for row in (0..=rows.len() + 1).chain([usize::MAX]) {
            for column in (0..=4).chain([usize::MAX]) {
                for (name, step) in GRID_STEPS {
                    assert_eq!(
                        moved(rows, (row, column), step),
                        wanted_cell(rows, (row, column), step),
                        "{name} from row {row}, column {column} of {rows:?}"
                    );
                }
            }
        }
    }
}

/// CM-8, CM-9: rows as long as can be counted, which cannot be listed.
#[test]
fn the_longest_rows_are_walked_too() {
    let rows = [usize::MAX, 0, usize::MAX, 2];
    let last = usize::MAX - 1;
    assert_eq!(moved(&rows, (0, last), GridStep::Right), (2, 0));
    assert_eq!(moved(&rows, (2, 0), GridStep::Left), (0, last));
    assert_eq!(moved(&rows, (0, last), GridStep::Down), (2, last));
    assert_eq!(moved(&rows, (2, last), GridStep::Up), (0, last));
    assert_eq!(moved(&rows, (2, last), GridStep::Down), (3, 1));
    assert_eq!(moved(&rows, (0, last), GridStep::Left), (0, last - 1));
    assert_eq!(moved(&rows, (0, last), GridStep::Up), (0, last));
    for (name, step) in GRID_STEPS {
        assert_eq!(moved(&rows, (0, usize::MAX), step), (0, 0), "{name}");
        assert_eq!(moved(&rows, (1, 0), step), (0, 0), "{name}");
    }
}

/// CM-10: a stored draft is shown exactly when one was found and nothing
/// was typed. All four inputs.
#[test]
fn a_stored_draft_is_shown_only_over_nothing_typed() {
    for typed in [false, true] {
        for found in [false, true] {
            let wanted = if found && !typed {
                LoadStep::Show
            } else {
                LoadStep::Keep
            };
            assert!(
                load_step(typed, found) == wanted,
                "typed {typed}, found {found}"
            );
        }
    }
}

fn store_name(step: StoreStep) -> &'static str {
    match step {
        StoreStep::Nothing => "nothing",
        StoreStep::Later => "later",
        StoreStep::WriteNow => "write now",
        StoreStep::ClearNow => "clear now",
    }
}

/// CM-11, all thirty-two inputs. An empty draft where none is stored has
/// nothing to take away and nothing to write.
#[test]
fn a_draft_is_stored_as_the_design_says() {
    let both = [false, true];
    for settled in both {
        for empty in both {
            for stored_same in both {
                for stored in both {
                    for urgent in both {
                        let wanted = if !settled || stored_same {
                            "nothing"
                        } else if empty {
                            if stored { "clear now" } else { "nothing" }
                        } else if urgent {
                            "write now"
                        } else {
                            "later"
                        };
                        let step = store_step(settled, empty, stored_same, stored, urgent);
                        assert_eq!(
                            store_name(step),
                            wanted,
                            "settled {settled}, empty {empty}, stored the same {stored_same}, \
                             stored {stored}, urgent {urgent}"
                        );
                    }
                }
            }
        }
    }
}

/// CM-12, all eight inputs: an edit first, then the same draft, then an
/// open composition.
#[test]
fn another_composer_takes_the_draft_as_the_design_says() {
    for editing in [false, true] {
        for composing in [false, true] {
            for same in [false, true] {
                let wanted = match (editing, same, composing) {
                    (true, _, _) => MirrorStep::Held,
                    (false, true, _) => MirrorStep::Leave,
                    (false, false, true) => MirrorStep::Wait,
                    (false, false, false) => MirrorStep::Write,
                };
                assert!(
                    mirror_step(editing, composing, same) == wanted,
                    "editing {editing}, composing {composing}, same {same}"
                );
            }
        }
    }
}
