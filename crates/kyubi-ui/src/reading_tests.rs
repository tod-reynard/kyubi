// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::reading` (component 119 of
//! verification.md, RR-1 to RR-13; D77), kept in the shell that calls it
//! because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by neither Verus role and without reading the specification
//! functions, from D520, D521, section 119's "The caller" and "Readings
//! chosen", and the doc comments of the public functions. The sentences of
//! the two records are worked out by hand. Then random runs of a room, its
//! receipt, its pages and a screen, stepped as the caller has to, are judged
//! after every step against a model that remembers rows by who they are and
//! so knows nothing of keys that change. Tested here, verified in
//! `kyubi-core`.

use std::collections::BTreeSet;

use kyubi_core::key_pool::RowKind;
use kyubi_core::reading::{
    Arrival, Buttons, Entry, JUMPS, Next, OPENING_PAGES, ReadRow, ReadUpTo, Reading, entry,
};
use kyubi_core::timeline_list::{PageOutcome, Screen};
use proptest::prelude::*;

const MORE: PageOutcome = PageOutcome::Loaded {
    reached_start: false,
};
const START: PageOutcome = PageOutcome::Loaded {
    reached_start: true,
};

/// Whether a row of this kind is a message to the reader: D520's "a message,
/// one that cannot be decrypted, or what a module or the fallback draws".
fn is_message(kind: RowKind) -> bool {
    match kind {
        RowKind::Message | RowKind::Undecryptable | RowKind::Module | RowKind::Fallback => true,
        RowKind::Change | RowKind::Other | RowKind::Virtual | RowKind::Undrawn => false,
    }
}

// ---------------------------------------------------------------------------
// The records' sentences by hand
// ---------------------------------------------------------------------------

/// Somebody else's message.
fn theirs(key: u64) -> ReadRow {
    ReadRow {
        key,
        kind: RowKind::Message,
        own: false,
        mention: false,
    }
}

fn ours(key: u64) -> ReadRow {
    ReadRow {
        own: true,
        ..theirs(key)
    }
}

fn mention(key: u64) -> ReadRow {
    ReadRow {
        mention: true,
        ..theirs(key)
    }
}

fn of_kind(key: u64, kind: RowKind) -> ReadRow {
    ReadRow {
        kind,
        ..theirs(key)
    }
}

fn all_theirs(keys: std::ops::Range<u64>) -> Vec<ReadRow> {
    keys.map(theirs).collect()
}

fn on(first: usize, end: usize) -> Screen {
    Screen { first, end }
}

/// The receipt on the row's own event, whose number is the key and 1000.
fn at(key: u64) -> ReadUpTo {
    ReadUpTo::Row {
        key,
        event: key + 1000,
    }
}

fn unloaded(key: u64) -> ReadUpTo {
    ReadUpTo::Earlier { event: key + 1000 }
}

fn say_next(next: Next) -> String {
    match next {
        Next::Land(place) => format!("land {place}"),
        Next::Older => "older".to_owned(),
        Next::Wait => "wait".to_owned(),
        Next::Nothing => "nothing".to_owned(),
    }
}

fn say_buttons(shown: Buttons) -> String {
    let Buttons {
        first,
        back,
        mentions,
        newest,
        new,
    } = shown;
    format!("first {first}, back {back}, mentions {mentions}, newest {newest}, new {new}")
}

/// "The first new message is at the top of the view, under a line", and what
/// is not new: a membership, a topic, what the account sent.
#[test]
fn a_room_opens_at_the_first_new_message() {
    let rows = [
        theirs(1),
        theirs(2),
        of_kind(3, RowKind::Change),
        ours(4),
        of_kind(5, RowKind::Virtual),
        of_kind(6, RowKind::Undrawn),
        theirs(7),
        theirs(8),
    ];
    let (reading, next) = Reading::opened(&rows, at(2), true);
    assert_eq!(say_next(next), "land 6");
    assert_eq!((reading.line(), reading.held()), (Some(7), Some(1002)));
    assert!(!reading.searching() && !reading.awaits_mark(&rows));
    // Nothing new, and no receipt: at the newest message, without a line.
    for (rows, read) in [
        (&rows[..], at(8)),
        (&rows[..6], at(2)),
        (&rows[..], ReadUpTo::Never),
    ] {
        let (reading, next) = Reading::opened(rows, read, true);
        assert_eq!(say_next(next), "nothing");
        assert!(reading.line().is_none() && reading.shows_newest(true));
        assert_eq!(
            say_buttons(reading.buttons(rows, on(0, rows.len()))),
            "first false, back false, mentions 0, newest false, new 0"
        );
    }
    // Every kind that is a message is new, whoever cannot read it.
    for kind in [
        RowKind::Undecryptable,
        RowKind::Module,
        RowKind::Fallback,
        RowKind::Message,
    ] {
        let rows = [theirs(1), of_kind(2, kind)];
        let (reading, next) = Reading::opened(&rows, at(1), true);
        assert_eq!((say_next(next), reading.line()), ("land 1".into(), Some(2)));
    }
    // A panel that does not open at it gets the line and the button.
    let (reading, next) = Reading::opened(&rows, at(2), false);
    assert_eq!(
        (say_next(next), reading.line()),
        ("nothing".into(), Some(7))
    );
    assert!(reading.buttons(&rows, on(0, 3)).first);
    assert!(!reading.buttons(&rows, on(5, 7)).first);
}

/// "Kyubi asks for older messages, one page after another, for at most ten
/// pages", and the receipt waits meanwhile.
#[test]
fn ten_pages_are_looked_through() {
    let oldest = 400;
    // The receipt is on the last row of page `depth`.
    for depth in 1..=12_u64 {
        let mut from = oldest;
        let (mut reading, mut next) =
            Reading::opened(&all_theirs(from..410), unloaded(oldest - 3 * depth), true);
        let mut pages = 0;
        while matches!(next, Next::Older) {
            assert!(reading.searching() && !reading.shows_newest(true));
            pages += 1;
            from -= 3;
            let rows = all_theirs(from..410);
            let receipt = oldest - 3 * depth;
            let read = if receipt >= from {
                at(receipt)
            } else {
                unloaded(receipt)
            };
            // Rows that come meanwhile ask for nothing more.
            assert_eq!(
                say_next(reading.look(&all_theirs(from + 3..410), unloaded(receipt), None)),
                "wait"
            );
            next = reading.look(&rows, read, Some(MORE));
        }
        let rows = all_theirs(from..410);
        assert!(!reading.searching() && reading.shows_newest(true));
        assert!(!reading.shows_newest(false));
        if depth <= 10 {
            assert_eq!((pages, say_next(next)), (depth, "land 1".to_owned()));
            assert_eq!(reading.line(), Some(oldest - 3 * depth + 1));
        } else {
            assert_eq!((pages, say_next(next)), (10, "nothing".to_owned()));
            assert!(reading.line().is_none() && reading.awaits_mark(&rows));
            // The button leads to the event the receipt is on.
            assert!(reading.buttons(&rows, on(rows.len() - 3, rows.len())).first);
            assert_eq!(reading.held(), Some(oldest - 3 * depth + 1000));
        }
    }
    assert_eq!(OPENING_PAGES, 10);
}

/// "The view goes there, unless the user has scrolled, selected, sent
/// something or gone to a message since", and "the button to the first new
/// message stays".
#[test]
fn who_acts_ends_the_search() {
    let few = all_theirs(20..30);
    let more = all_theirs(10..30);
    let screen = on(7, 10);
    let acts: [fn(&mut Reading, &[ReadRow], Screen); 3] = [
        |reading, _, _| reading.acted(),
        |reading, rows, screen| reading.jumped(rows, screen, None, 21),
        |reading, _, _| reading.went_to_first(),
    ];
    for (way, act) in acts.into_iter().enumerate() {
        let (mut reading, next) = Reading::opened(&few, unloaded(15), true);
        assert_eq!(say_next(next), "older");
        act(&mut reading, &few, screen);
        assert!(!reading.searching() && reading.shows_newest(true));
        assert_eq!(reading.buttons(&few, screen).first, way != 2);
        // The page was on its way: what it brings draws the line and no more.
        assert_eq!(say_next(reading.look(&more, at(15), Some(MORE))), "nothing");
        assert_eq!(reading.line(), Some(16));
        assert_eq!(reading.buttons(&more, on(17, 20)).first, way != 2);
    }
}

/// What ends the search but the reader: a page that failed, the start of the
/// room, and a row the answer names before it has come.
#[test]
fn a_search_ends_and_waits() {
    let rows = all_theirs(20..30);
    for outcome in [PageOutcome::Failed, START] {
        let (mut reading, _) = Reading::opened(&rows, unloaded(5), true);
        let next = reading.look(&rows, unloaded(5), Some(outcome));
        assert_eq!(say_next(next), "nothing");
        assert!(!reading.searching() && reading.buttons(&rows, on(7, 10)).first);
        // The same receipt is not looked for again at each focus.
        assert_eq!(say_next(reading.read_again(&rows, unloaded(5))), "nothing");
        assert!(!reading.searching());
        // The last page may hold the row all the same.
        let (mut reading, _) = Reading::opened(&rows, unloaded(15), true);
        let next = reading.look(&all_theirs(12..30), at(15), Some(outcome));
        assert_eq!(
            (say_next(next), reading.line()),
            ("land 4".into(), Some(16))
        );
    }
    let (mut reading, next) = Reading::opened(&rows, at(30), true);
    assert_eq!(say_next(next), "wait");
    assert!(!reading.shows_newest(true) && reading.awaits_mark(&rows));
    let next = reading.look(&all_theirs(20..33), at(30), None);
    assert_eq!(
        (say_next(next), reading.line()),
        ("land 11".into(), Some(31))
    );
    // A room with neither rows nor a receipt waits for its first row.
    let (mut reading, next) = Reading::opened(&[], ReadUpTo::Never, true);
    assert_eq!(say_next(next), "wait");
    assert_eq!(
        say_next(reading.look(&all_theirs(1..3), ReadUpTo::Never, None)),
        "nothing"
    );
    assert!(!reading.searching() && reading.line().is_none());
    assert_eq!(reading.buttons(&all_theirs(1..5), on(0, 2)).new, 2);
}

/// "The button to the first new message stays", also where the receipt's row
/// was named before it came and the search ended meanwhile, or never began:
/// its row not loaded before, the line comes with it (reading 2).
#[test]
fn a_named_row_that_comes_late_still_draws_the_line() {
    let before = all_theirs(20..30);
    let after = all_theirs(20..33);
    for lands in [true, false] {
        let (mut reading, _) = Reading::opened(&before, at(30), lands);
        reading.acted();
        assert!(reading.awaits_mark(&before));
        assert!(reading.buttons(&before, on(7, 10)).first);
        assert_eq!(say_next(reading.look(&after, at(30), None)), "nothing");
        assert_eq!(reading.line(), Some(31));
        assert!(reading.buttons(&after, on(7, 10)).first);
    }
}

/// "What arrives while the panel has the focus gets no line", and the line
/// stays "until its panel gets the focus again after the receipt has moved
/// with something new after it".
#[test]
fn the_line_moves_only_with_the_focus() {
    let rows = all_theirs(1..6);
    let (mut reading, _) = Reading::opened(&rows, at(3), true);
    reading.drawn(&rows, on(3, 5));
    let rows = all_theirs(1..9);
    assert!(!reading.awaits_mark(&rows));
    assert_eq!(reading.line(), Some(4));
    assert_eq!(reading.buttons(&rows, on(3, 5)).new, 3);
    // The same receipt, one with nothing after it, none: the line stays.
    for read in [at(3), at(8), ReadUpTo::Never] {
        assert_eq!(say_next(reading.read_again(&rows, read)), "nothing");
        assert_eq!((reading.line(), reading.held()), (Some(4), Some(1003)));
    }
    // It has moved and nothing was new; now something is.
    let rows = all_theirs(1..11);
    assert_eq!(say_next(reading.read_again(&rows, at(8))), "nothing");
    assert_eq!((reading.line(), reading.held()), (Some(9), Some(1008)));
    assert!(reading.buttons(&rows, on(3, 5)).first);

    // A room without a line gets one, from the same receipt too.
    let rows = all_theirs(1..6);
    let (mut reading, _) = Reading::opened(&rows, at(5), true);
    let rows = all_theirs(1..8);
    assert_eq!(
        (reading.line(), reading.buttons(&rows, on(2, 5)).new),
        (None, 2)
    );
    assert!(!reading.buttons(&rows, on(2, 5)).first);
    assert_eq!(say_next(reading.read_again(&rows, at(5))), "nothing");
    assert_eq!(reading.line(), Some(6));
}

/// "A receipt that has moved to another event that is not loaded is looked
/// for again, but not while the event it stood on before is still loaded",
/// and "all that is loaded counts as after it" when the mark is gone.
#[test]
fn a_receipt_ahead_of_the_rows_and_a_mark_that_is_gone() {
    let rows = all_theirs(1..9);
    let (mut reading, _) = Reading::opened(&rows, at(5), true);
    reading.drawn(&rows, on(5, 8));
    assert_eq!(say_next(reading.read_again(&rows, unloaded(12))), "nothing");
    assert!(!reading.searching() && !reading.awaits_mark(&rows));
    assert_eq!((reading.line(), reading.held()), (Some(6), Some(1005)));

    // The timeline starts over with later rows.
    let rows = all_theirs(20..26);
    assert!(reading.awaits_mark(&rows));
    assert_eq!(reading.buttons(&rows, on(0, 2)).new, 4);
    assert_eq!(say_next(reading.read_again(&rows, unloaded(12))), "older");
    assert!(reading.searching() && !reading.shows_newest(true));
    // Its end moves nothing: the panel did not open.
    let next = reading.look(&all_theirs(10..26), at(12), Some(MORE));
    assert_eq!(
        (say_next(next), reading.line()),
        ("nothing".into(), Some(13))
    );

    // Where no receipt was held, the newest row says nothing of the first.
    let (mut reading, _) = Reading::opened(&rows, ReadUpTo::Never, true);
    assert_eq!(say_next(reading.read_again(&rows, unloaded(12))), "older");
    assert_eq!(reading.held(), Some(1012));
}

/// The Newest button and its number, and what a message sent does.
#[test]
fn the_newest_button_counts_what_is_new_below() {
    let mut rows = all_theirs(1..11);
    rows.push(of_kind(11, RowKind::Change));
    let (mut reading, _) = Reading::opened(&rows, at(4), true);
    reading.drawn(&rows, on(4, 7));
    let shown = reading.buttons(&rows, on(4, 7));
    assert_eq!(
        say_buttons(shown),
        "first false, back false, mentions 0, newest true, new 3"
    );
    assert!(reading.stays_on_send(&rows, on(4, 7)));
    // Newer than every new one that was on screen, wherever the view is.
    reading.drawn(&rows, on(0, 2));
    let shown = reading.buttons(&rows, on(0, 2));
    assert!(shown.newest && shown.new == 3 && !shown.first);
    // The topic after the newest message is no message.
    reading.drawn(&rows, on(8, 10));
    assert!(!reading.buttons(&rows, on(8, 10)).newest);
    // From further up with nothing new below, a message goes to the newest.
    let shown = reading.buttons(&rows, on(0, 2));
    assert!(shown.newest && shown.new == 0);
    assert!(!reading.stays_on_send(&rows, on(0, 2)));
}

/// "The first of these below the view, or else the first of all", and "going
/// to the newest message does not skip those between".
#[test]
fn mentions_are_gone_to_one_by_one() {
    let mut rows = all_theirs(1..21);
    for place in [1, 5, 9, 13] {
        rows[place] = mention(rows[place].key);
    }
    rows[15] = ReadRow {
        own: true,
        ..mention(16)
    };
    let (mut reading, _) = Reading::opened(&rows, at(4), true);
    let end = on(17, 20);
    reading.drawn(&rows, end);
    assert_eq!(reading.buttons(&rows, end).mentions, 3);
    assert_eq!(reading.next_mention(&rows, end), Some(5));
    assert_eq!(reading.next_mention(&rows, on(8, 9)), Some(9));
    // What is on screen is no way to go.
    assert_eq!(reading.buttons(&rows, on(8, 10)).mentions, 2);
    assert_eq!(reading.next_mention(&rows, on(8, 10)), Some(13));
    reading.drawn(&rows, on(8, 10));
    reading.drawn(&rows, on(12, 14));
    assert_eq!(reading.next_mention(&rows, end), Some(5));
    reading.drawn(&rows, on(4, 7));
    assert_eq!(reading.buttons(&rows, end).mentions, 0);
    assert_eq!(reading.next_mention(&rows, end), None);
}

/// "Jumps made one after another are gone back one at a time, up to 32", "a
/// place that is on screen or above the view by then is passed over", and
/// "reaching the newest message forgets them all".
#[test]
fn jumps_are_gone_back() {
    let rows = all_theirs(0..100);
    let view = |place: usize| on(place, place + 2);
    let chain = |jumps: u64| {
        let (mut reading, _) = Reading::opened(&rows, at(99), true);
        for from in 0..jumps {
            let from = 80 - from;
            reading.jumped(&rows, on(0, 0), Some(from), from - 1);
        }
        reading
    };
    for jumps in [1, 31, 32, 33, 40] {
        let mut reading = chain(jumps);
        let kept = jumps.min(32);
        let mut place = usize::try_from(80 - jumps).unwrap();
        for _ in 0..kept {
            assert!(reading.buttons(&rows, on(place, place + 1)).back);
            let back = reading.back(&rows, on(place, place + 1));
            assert_eq!(back, Some(place + 1));
            place += 1;
        }
        assert!(reading.back(&rows, on(place, place + 1)).is_none());
        assert!(!reading.buttons(&rows, on(0, 1)).back);
    }
    assert_eq!(JUMPS, 32);

    // Jumps made from 80, 79 ... 71. By now 75 is the lowest on screen.
    let mut reading = chain(10);
    assert_eq!(reading.back(&rows, on(74, 76)), Some(76));
    assert_eq!(reading.back(&rows, on(74, 76)), Some(77));
    // None below: the button goes, and is back further up.
    assert!(reading.back(&rows, on(90, 95)).is_none());
    assert!(reading.buttons(&rows, view(60)).back);
    reading.drawn(&rows, on(98, 100));
    assert!(!reading.buttons(&rows, view(60)).back);

    // From none: the lowest that was on screen. Down: no jump to go back.
    let (mut reading, _) = Reading::opened(&rows, at(99), true);
    reading.jumped(&rows, on(50, 55), None, 10);
    reading.jumped(&rows, view(10), Some(11), 30);
    assert_eq!(reading.back(&rows, view(10)), Some(54));
    assert!(!reading.buttons(&rows, view(10)).back);
}

/// All keys change at once, so that two rows may trade theirs.
#[test]
fn keys_are_carried_all_at_once() {
    let rows: Vec<ReadRow> = [1, 2, 3, 4, 5, 6].map(mention).to_vec();
    let (mut reading, _) = Reading::opened(&rows, at(2), true);
    reading.jumped(&rows, on(3, 4), Some(5), 4);
    reading.drawn(&rows, on(3, 4));
    let traded: Vec<ReadRow> = [2, 3, 4, 5, 1, 6].map(mention).to_vec();
    reading.carried(&[(1, 2), (2, 3), (3, 4), (4, 5), (5, 1), (3, 77)]);
    assert!(reading.line() == Some(4) && reading.held() == Some(1002));
    assert!(!reading.awaits_mark(&traded));
    let screen = on(0, 1);
    assert_eq!(
        say_buttons(reading.buttons(&traded, screen)),
        "first true, back true, mentions 3, newest true, new 2"
    );
    assert_eq!(reading.back(&traded, screen), Some(4));
}

/// Which panels open, and which only read their receipt again.
#[test]
fn how_a_panel_comes_before_the_reader() {
    for bits in 0..16_u8 {
        let [new, from_behind, at_newest, placed] = [1, 2, 4, 8].map(|bit| bits & bit != 0);
        let opens = match (new, from_behind, at_newest) {
            (true, _, _) | (false, true, true) => Some(!placed),
            (false, false, _) | (false, true, false) => None,
        };
        let answer = match entry(Arrival {
            new,
            from_behind,
            at_newest,
            placed,
        }) {
            Entry::Opens { lands } => Some(lands),
            Entry::ReadsAgain => None,
        };
        assert_eq!(answer, opens, "{bits:04b}");
    }
}

// ---------------------------------------------------------------------------
// The model
// ---------------------------------------------------------------------------

/// Who a row is, whatever key it has by now.
type Who = usize;

#[derive(Clone, Copy, Debug)]
struct Row {
    who: Who,
    kind: RowKindName,
    own: bool,
    mention: bool,
}

/// [`RowKind`] with a `Debug`, for the steps of a run that failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowKindName {
    Message,
    Undecryptable,
    Topic,
    Divider,
    Poll,
    Unsupported,
    Hidden,
}

impl RowKindName {
    fn kind(self) -> RowKind {
        match self {
            Self::Message => RowKind::Message,
            Self::Undecryptable => RowKind::Undecryptable,
            Self::Topic => RowKind::Change,
            Self::Divider => RowKind::Virtual,
            Self::Poll => RowKind::Module,
            Self::Unsupported => RowKind::Fallback,
            Self::Hidden => RowKind::Undrawn,
        }
    }
}

impl Row {
    fn message(&self) -> bool {
        is_message(self.kind.kind())
    }
}

/// Where the receipt stands.
#[derive(Clone, Copy, Debug)]
enum Stands {
    On(Who, u64),
    Elsewhere(u64),
    No,
}

/// The search for the mark.
#[derive(Clone, Copy, Debug)]
struct Search {
    asked: u32,
    out: bool,
    lands: bool,
}

/// After what a row is new.
#[derive(Clone, Copy, Debug)]
enum After {
    Row(Who),
    /// What the receipt stands on has never been among the rows.
    NotLoaded,
    /// There was nothing to stand for a missing receipt.
    Nothing,
}

/// The reader as D520 and D521 have one: what was on screen is a set.
#[derive(Clone, Debug)]
struct Reader {
    search: Option<Search>,
    event: Option<u64>,
    after: After,
    line: Option<Who>,
    been_at_first: bool,
    on_screen: BTreeSet<Who>,
    newest_new_seen: Option<Who>,
    places: Vec<Who>,
}

fn place_of(rows: &[Row], who: Who) -> Option<usize> {
    rows.iter().position(|row| row.who == who)
}

fn shown_in(screen: Screen, place: usize) -> bool {
    screen.first <= place && place < screen.end
}

/// What the panel is to do, in the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Todo {
    Land(usize),
    Older,
    Wait,
    Nothing,
}

impl Reader {
    fn opened(rows: &[Row], read: Stands, lands: bool) -> (Self, Todo) {
        let mut reader = Self {
            search: None,
            event: None,
            after: After::Nothing,
            line: None,
            been_at_first: false,
            on_screen: BTreeSet::new(),
            newest_new_seen: None,
            places: Vec::new(),
        };
        if lands {
            let todo = reader.begin_search(rows, read, true);
            return (reader, todo);
        }
        reader.stand(rows, read);
        reader.line = reader.first_new(rows);
        (reader, Todo::Nothing)
    }

    fn begin_search(&mut self, rows: &[Row], read: Stands, lands: bool) -> Todo {
        self.search = Some(Search {
            asked: 0,
            out: false,
            lands,
        });
        self.search_on(rows, read, None)
    }

    /// Holds the receipt and its place. Whether that is a loaded row.
    fn stand(&mut self, rows: &[Row], read: Stands) -> bool {
        (self.event, self.after) = match read {
            Stands::On(who, event) if place_of(rows, who).is_some() => {
                (Some(event), After::Row(who))
            }
            Stands::On(_, event) | Stands::Elsewhere(event) => (Some(event), After::NotLoaded),
            Stands::No => (
                None,
                rows.last()
                    .map_or(After::Nothing, |row| After::Row(row.who)),
            ),
        };
        self.mark_loaded(rows)
    }

    fn mark_loaded(&self, rows: &[Row]) -> bool {
        matches!(self.after, After::Row(who) if place_of(rows, who).is_some())
    }

    /// Whether there is a mark and no row for it. Where the room had neither
    /// a receipt nor a row there is none, and nothing to wait for.
    fn mark_missing(&self, rows: &[Row]) -> bool {
        !matches!(self.after, After::Nothing) && !self.mark_loaded(rows)
    }

    /// The places of what is new: messages of others after the mark, and all
    /// of them where the mark is not loaded.
    fn new_places(&self, rows: &[Row]) -> Vec<usize> {
        let from = match self.after {
            After::Row(who) => place_of(rows, who).map_or(0, |place| place + 1),
            After::NotLoaded => 0,
            After::Nothing => rows.len(),
        };
        (from..rows.len())
            .filter(|place| rows[*place].message() && !rows[*place].own)
            .collect()
    }

    /// The row the line stands over, had the room opened now.
    fn first_new(&self, rows: &[Row]) -> Option<Who> {
        if !self.mark_loaded(rows) {
            return None;
        }
        self.new_places(rows).first().map(|place| rows[*place].who)
    }

    fn search_on(&mut self, rows: &[Row], read: Stands, page: Option<PageOutcome>) -> Todo {
        let mut search = self.search.take().expect("a search");
        if self.stand(rows, read) {
            self.line = self.first_new(rows);
            return match self.line {
                Some(who) if search.lands => Todo::Land(place_of(rows, who).expect("loaded")),
                _ => Todo::Nothing,
            };
        }
        if page.is_some() {
            search.out = false;
        }
        let todo = if let Stands::Elsewhere(_) = read {
            let ended = match page {
                Some(
                    PageOutcome::Failed
                    | PageOutcome::Loaded {
                        reached_start: true,
                    },
                ) => true,
                Some(PageOutcome::Loaded { .. }) | None => !search.out && search.asked == 10,
            };
            if ended {
                return Todo::Nothing;
            }
            if search.out {
                Todo::Wait
            } else {
                search.asked += 1;
                search.out = true;
                Todo::Older
            }
        } else {
            Todo::Wait
        };
        self.search = Some(search);
        todo
    }

    fn look(&mut self, rows: &[Row], read: Stands, page: Option<PageOutcome>) -> Todo {
        if self.search.is_some() {
            return self.search_on(rows, read, page);
        }
        if let Stands::On(who, event) = read
            && self.event == Some(event)
            && place_of(rows, who).is_some()
        {
            let was_loaded = self.mark_loaded(rows);
            self.after = After::Row(who);
            if !was_loaded {
                self.line = self.first_new(rows);
            }
        }
        Todo::Nothing
    }

    fn read_again(&mut self, rows: &[Row], read: Stands) -> Todo {
        if self.search.is_some() {
            return self.search_on(rows, read, None);
        }
        let (event, row) = match read {
            Stands::No => return Todo::Nothing,
            Stands::On(who, event) => (event, Some(who)),
            Stands::Elsewhere(event) => (event, None),
        };
        let moved = self.event != Some(event);
        let loaded = row.is_some_and(|who| place_of(rows, who).is_some());
        // Over loaded rows alone: whether anything unread lies between a
        // receipt that is not loaded and the rows is not known, and D520 asks
        // for "something new after it" (reading 1).
        let mut there = self.clone();
        there.stand(rows, read);
        let something_new = !there.new_places(rows).is_empty();
        let may = if loaded {
            moved || (self.line.is_none() && self.mark_loaded(rows))
        } else if row.is_some() {
            // Named before its row has come: waited for.
            moved
        } else {
            // Ahead of the rows while the row it stood on is loaded.
            moved && !(self.event.is_some() && self.mark_loaded(rows))
        };
        let starts_over = something_new && may;
        if !starts_over {
            return self.look(rows, read, None);
        }
        let places = std::mem::take(&mut self.places);
        (*self, _) = Self::opened(rows, read, false);
        self.places = places;
        self.line = None;
        self.begin_search(rows, read, false)
    }

    fn message_below(rows: &[Row], screen: Screen) -> bool {
        rows.iter().skip(screen.end).any(Row::message)
    }

    fn drawn(&mut self, rows: &[Row], screen: Screen) {
        if self.search.is_some() {
            return;
        }
        let here: Vec<Who> = (0..rows.len())
            .filter(|place| shown_in(screen, *place))
            .map(|place| rows[place].who)
            .collect();
        self.newest_new_seen = self
            .new_places(rows)
            .into_iter()
            .filter(|place| shown_in(screen, *place))
            .chain(self.newest_new_seen.and_then(|who| place_of(rows, who)))
            .max()
            .map(|place| rows[place].who)
            .or(self.newest_new_seen);
        self.been_at_first |= self.line.is_some_and(|who| here.contains(&who));
        self.on_screen.extend(here);
        if !Self::message_below(rows, screen) {
            self.places.clear();
        }
    }

    /// The places of the mentions still to be gone to.
    fn mentions(&self, rows: &[Row], screen: Screen) -> Vec<usize> {
        self.new_places(rows)
            .into_iter()
            .filter(|place| {
                rows[*place].mention
                    && !self.on_screen.contains(&rows[*place].who)
                    && !shown_in(screen, *place)
            })
            .collect()
    }

    fn next_mention(&self, rows: &[Row], screen: Screen) -> Option<usize> {
        let waiting = self.mentions(rows, screen);
        waiting
            .iter()
            .find(|place| **place >= screen.end)
            .or(waiting.first())
            .copied()
    }

    /// Which of the places to go back to is next, and where it stands.
    fn way_back(&self, rows: &[Row], screen: Screen) -> Option<(usize, usize)> {
        let below = |who: &Who| place_of(rows, *who).filter(|place| *place >= screen.end);
        self.places
            .iter()
            .enumerate()
            .filter_map(|(nth, who)| Some((nth, below(who)?)))
            .next_back()
    }

    fn buttons(&self, rows: &[Row], screen: Screen) -> Buttons {
        let seen_to = self
            .newest_new_seen
            .and_then(|who| place_of(rows, who))
            .map_or(0, |place| place + 1);
        let has_first = match self.line {
            Some(who) => place_of(rows, who).is_none_or(|place| !shown_in(screen, place)),
            // Without a receipt there is nowhere to go once the row that
            // stood for one has gone.
            None => self.event.is_some() && self.mark_missing(rows),
        };
        Buttons {
            first: self.search.is_none() && !self.been_at_first && has_first,
            back: self.way_back(rows, screen).is_some(),
            mentions: self.mentions(rows, screen).len(),
            newest: Self::message_below(rows, screen),
            new: self
                .new_places(rows)
                .into_iter()
                .filter(|place| *place >= screen.end && *place >= seen_to)
                .count(),
        }
    }

    fn jumped(&mut self, rows: &[Row], screen: Screen, from: Option<Who>, to: Who) {
        self.search = None;
        let from = from.and_then(|who| place_of(rows, who)).or_else(|| {
            // From the lowest message, or change of the room (D1030).
            (0..rows.len()).rfind(|place| {
                let row = rows[*place];
                shown_in(screen, *place) && (row.message() || row.kind.kind() == RowKind::Change)
            })
        });
        if let (Some(from), Some(to)) = (from, place_of(rows, to))
            && to < from
            && self.places.last() != Some(&rows[from].who)
        {
            self.places.push(rows[from].who);
            if self.places.len() > 32 {
                self.places.remove(0);
            }
        }
    }

    fn back(&mut self, rows: &[Row], screen: Screen) -> Option<usize> {
        let (nth, place) = self.way_back(rows, screen)?;
        self.places.truncate(nth);
        self.search = None;
        Some(place)
    }
}

// ---------------------------------------------------------------------------
// The room, its pages and the screen
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct Event {
    kind: RowKindName,
    own: bool,
    mention: bool,
    /// Whether the timeline makes a row of it.
    row: bool,
    who: Who,
}

/// What one step of a run does.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// An event is sent; it stays with the homeserver, gets as far as the
    /// actor, or into the panel with all before it.
    Arrive(Event, u8),
    /// The panel takes what the actor has.
    HandOn,
    /// The timeline asks for a page for some other reason.
    AskPage,
    /// The page that is out is answered with so many events, or fails at 0.
    Answer(usize),
    /// The reader scrolls so that this place, of a hundred, is on top.
    Scroll(usize),
    /// The reader selects a row.
    Select,
    GoNewest,
    GoMention,
    GoFirst,
    Back,
    /// A jump from a row, or from none, to a row; places of a hundred.
    Jump(Option<usize>, usize),
    /// A jump up from the lowest row on screen, by so many rows.
    JumpUp(usize),
    Send,
    /// The receipt goes out if the panel shows its newest message.
    Receipt,
    /// Another device moves the receipt on by so many events.
    ReadElsewhere(usize),
    /// The panel loses the focus, or its tab goes behind another.
    Leave(bool),
    /// It comes back; its view may have a place already.
    Return(bool),
    /// It is closed and opened anew.
    Reopen(bool),
    /// A sync left a gap: only so many events stay loaded. The rows keep
    /// their keys, are carried to new ones, or are other rows from now on.
    Gap(usize, u8),
    /// The timeline is built again, and rows trade keys or get new ones.
    Rebuild(bool),
    /// An event's row goes.
    Vanish(usize),
    /// What could not be decrypted is, and may be nothing to draw.
    Decrypt(usize, bool),
    /// The room is drawn, no more.
    Draw,
}

struct Room {
    events: Vec<Event>,
    /// The panel has the rows of `from..here`, the actor those to `heard`.
    from: usize,
    here: usize,
    heard: usize,
    receipt: Option<usize>,
    /// The key of each row there ever was.
    keys: Vec<u64>,
    page_out: bool,
    top: usize,
    height: usize,
    follows: bool,
    focused: bool,
    behind: bool,
    left_at_newest: bool,
    reading: Reading,
    model: Reader,
}

/// The number of an event, unlike any key.
fn number(event: usize) -> u64 {
    (1 << 40) + event as u64
}

fn event_of(number: u64) -> usize {
    usize::try_from(number - (1 << 40)).expect("small")
}

/// Keys are given out in no order.
fn scattered(nth: usize) -> u64 {
    (nth as u64 * 0x9E37_79B9) % (1 << 32)
}

impl Room {
    fn open(past: &[Event], loaded: usize, receipt: Option<usize>, height: usize) -> Self {
        let (reading, _) = Reading::opened(&[], ReadUpTo::Never, false);
        let (model, _) = Reader::opened(&[], Stands::No, false);
        let mut room = Self {
            events: Vec::new(),
            from: past.len().saturating_sub(loaded),
            here: past.len(),
            heard: past.len(),
            receipt,
            keys: Vec::new(),
            page_out: false,
            top: 0,
            height,
            follows: true,
            focused: true,
            behind: false,
            left_at_newest: false,
            reading,
            model,
        };
        for event in past {
            room.sent(*event);
        }
        room
    }

    fn sent(&mut self, event: Event) {
        let who = self.stranger();
        self.events.push(Event { who, ..event });
    }

    fn stranger(&mut self) -> Who {
        self.keys.push(scattered(self.keys.len()));
        self.keys.len() - 1
    }

    fn rows(&self) -> Vec<Row> {
        self.events[self.from..self.here]
            .iter()
            .filter(|event| event.row)
            .map(|event| Row {
                who: event.who,
                kind: event.kind,
                own: event.own,
                mention: event.mention,
            })
            .collect()
    }

    fn keyed(&self, rows: &[Row]) -> Vec<ReadRow> {
        rows.iter()
            .map(|row| ReadRow {
                key: self.keys[row.who],
                kind: row.kind.kind(),
                own: row.own,
                mention: row.mention,
            })
            .collect()
    }

    /// Where the actor says that a receipt on `event` stands: on its row or
    /// the nearest before it, which the panel may not have yet.
    fn stands(&self, event: Option<usize>) -> Stands {
        let Some(event) = event else {
            return Stands::No;
        };
        if event >= self.heard {
            return Stands::Elsewhere(number(event));
        }
        (self.from..=event)
            .rev()
            .find(|at| self.events[*at].row)
            .map_or(Stands::Elsewhere(number(event)), |at| {
                Stands::On(self.events[at].who, number(event))
            })
    }

    fn told(&self, read: Stands) -> ReadUpTo {
        match read {
            Stands::On(who, event) => ReadUpTo::Row {
                key: self.keys[who],
                event,
            },
            Stands::Elsewhere(event) => ReadUpTo::Earlier { event },
            Stands::No => ReadUpTo::Never,
        }
    }

    fn screen(&self) -> Screen {
        on(self.top, self.top + self.height)
    }

    /// The highest place that can be on top.
    fn bottom(&self, rows: usize) -> usize {
        rows.saturating_sub(self.height)
    }

    fn at_end(&self) -> bool {
        self.top >= self.bottom(self.rows().len())
    }

    fn view(&mut self, top: usize) {
        let bottom = self.bottom(self.rows().len());
        self.top = top.min(bottom);
        self.follows = self.top == bottom;
    }

    fn settle(&mut self) {
        let bottom = self.bottom(self.rows().len());
        self.top = if self.follows {
            bottom
        } else {
            self.top.min(bottom)
        };
    }

    fn acted(&mut self) {
        self.reading.acted();
        self.model.search = None;
    }

    /// Does what the core answered, once the model agrees with it.
    fn follow(&mut self, next: Next, todo: Todo) {
        let answer = match next {
            Next::Land(place) => Todo::Land(place),
            Next::Older => Todo::Older,
            Next::Wait => Todo::Wait,
            Next::Nothing => Todo::Nothing,
        };
        assert_eq!(answer, todo);
        match todo {
            Todo::Land(place) => {
                self.lands_on_the_first_unread(place);
                self.view(place);
            }
            Todo::Older => self.page_out = true,
            Todo::Wait | Todo::Nothing => {}
        }
    }

    /// Of all the room's events, the first message of somebody else after the
    /// one the receipt is on.
    fn lands_on_the_first_unread(&self, place: usize) {
        let receipt = self.receipt.expect("no room lands without a receipt");
        let first = self.events[receipt + 1..self.here]
            .iter()
            .find(|event| event.row && !event.own && is_message(event.kind.kind()))
            .expect("something is unread");
        assert_eq!(self.rows()[place].who, first.who);
    }

    /// Hands on the rows after a batch of them, or with a page's answer.
    /// `awaited` is whether the mark was awaited among the rows before.
    fn look(&mut self, awaited: bool, page: Option<PageOutcome>) {
        let rows = self.rows();
        let keyed = self.keyed(&rows);
        if page.is_none() && !awaited && !self.reading.awaits_mark(&keyed) {
            return;
        }
        let read = if self.reading.searching() {
            self.stands(self.receipt)
        } else {
            self.stands(self.reading.held().map(event_of))
        };
        let next = self.reading.look(&keyed, self.told(read), page);
        let todo = self.model.look(&rows, read, page);
        self.follow(next, todo);
    }

    fn open_panel(&mut self, lands: bool) {
        let rows = self.rows();
        let read = self.stands(self.receipt);
        let next;
        (self.reading, next) = Reading::opened(&self.keyed(&rows), self.told(read), lands);
        let todo;
        (self.model, todo) = Reader::opened(&rows, read, lands);
        self.follow(next, todo);
    }

    fn come_back(&mut self, new: bool, placed: bool) {
        let answer = entry(Arrival {
            new,
            from_behind: self.behind,
            at_newest: self.left_at_newest,
            placed,
        });
        (self.focused, self.behind) = (true, false);
        match answer {
            Entry::Opens { lands } => self.open_panel(lands),
            Entry::ReadsAgain => {
                let rows = self.rows();
                let read = self.stands(self.receipt);
                let next = self.reading.read_again(&self.keyed(&rows), self.told(read));
                let todo = self.model.read_again(&rows, read);
                self.follow(next, todo);
            }
        }
    }

    fn jump(&mut self, from: Option<usize>, to: usize) {
        let rows = self.rows();
        let who = |place: usize| rows[place].who;
        self.reading.jumped(
            &self.keyed(&rows),
            self.screen(),
            from.map(|from| self.keys[who(from)]),
            self.keys[who(to)],
        );
        self.model
            .jumped(&rows, self.screen(), from.map(who), who(to));
        self.view(to.saturating_sub(1));
    }

    /// Gives rows new keys, all at once.
    fn carry(&mut self, whos: &[Who], trade: bool) {
        let old: Vec<u64> = whos.iter().map(|who| self.keys[*who]).collect();
        let mut new = old.clone();
        if trade {
            new.rotate_left(1.min(old.len()));
        } else {
            for key in &mut new {
                self.keys.push(scattered(self.keys.len()));
                *key = *self.keys.last().expect("just given");
            }
        }
        for (who, key) in whos.iter().zip(&new) {
            self.keys[*who] = *key;
        }
        let moved: Vec<(u64, u64)> = old.into_iter().zip(new).collect();
        self.reading.carried(&moved);
    }

    fn step(&mut self, step: Step) {
        let rows = self.rows();
        let awaited = self.reading.awaits_mark(&self.keyed(&rows));
        let some_row = |place: usize| (!rows.is_empty()).then(|| place * rows.len() / 100);
        match step {
            Step::Arrive(event, as_far) => {
                self.sent(event);
                if as_far > 0 {
                    self.heard = self.events.len();
                }
                if as_far > 1 {
                    self.here = self.heard;
                    self.settle();
                    self.look(awaited, None);
                }
            }
            Step::HandOn => {
                self.heard = self.events.len();
                self.here = self.heard;
                self.settle();
                self.look(awaited, None);
            }
            Step::AskPage => self.page_out = true,
            Step::Answer(events) => {
                if !std::mem::take(&mut self.page_out) {
                    return;
                }
                self.from = self.from.saturating_sub(events);
                self.top += self.rows().len() - rows.len();
                self.settle();
                let reached_start = self.from == 0;
                self.look(
                    awaited,
                    Some(if events == 0 {
                        PageOutcome::Failed
                    } else {
                        PageOutcome::Loaded { reached_start }
                    }),
                );
            }
            Step::Scroll(place) => {
                self.acted();
                self.view(some_row(place).unwrap_or(0));
            }
            Step::Select => self.acted(),
            Step::GoNewest => {
                self.acted();
                self.view(usize::MAX);
            }
            Step::GoMention => {
                if let Some(place) = self.model.next_mention(&rows, self.screen()) {
                    self.acted();
                    self.view(place.saturating_sub(1));
                }
            }
            Step::GoFirst => {
                if self.model.buttons(&rows, self.screen()).first {
                    let line = self.model.line.and_then(|who| place_of(&rows, who));
                    if let Some(place) = line {
                        self.jump(None, place);
                    }
                    self.reading.went_to_first();
                    self.model.search = None;
                    self.model.been_at_first = true;
                }
            }
            Step::Back => {
                let screen = self.screen();
                let place = self.reading.back(&self.keyed(&rows), screen);
                assert_eq!(place, self.model.back(&rows, screen));
                if let Some(place) = place {
                    self.view(place.saturating_sub(1));
                }
            }
            Step::Jump(from, to) => {
                if let Some(to) = some_row(to) {
                    self.jump(from.and_then(some_row), to);
                }
            }
            Step::JumpUp(by) => {
                let lowest = self.screen().end.min(rows.len());
                if lowest > by {
                    self.jump(None, lowest - 1 - by);
                }
            }
            Step::Send => {
                let stays = self.model.buttons(&rows, self.screen()).new > 0;
                self.acted();
                self.step(Step::Arrive(Event { own: true, ..PLAIN }, 2));
                if !stays {
                    self.view(usize::MAX);
                }
            }
            Step::Receipt => {
                if self.focused && self.here > 0 && self.reading.shows_newest(self.at_end()) {
                    self.receipt = self.receipt.max(Some(self.here - 1));
                }
            }
            Step::ReadElsewhere(by) => {
                let to = self.receipt.map_or(0, |event| event + 1) + by;
                if to < self.events.len() {
                    self.receipt = Some(to);
                }
            }
            Step::Leave(behind) => {
                if self.focused {
                    self.left_at_newest = self.reading.shows_newest(self.at_end());
                    (self.focused, self.behind) = (false, behind);
                }
            }
            Step::Return(placed) => self.come_back(false, placed),
            Step::Reopen(placed) => {
                self.view(usize::MAX);
                self.come_back(true, placed);
            }
            Step::Gap(events, how) => {
                (self.heard, self.here) = (self.events.len(), self.events.len());
                self.from = self.from.max(self.here.saturating_sub(events));
                self.page_out = false;
                self.settle();
                match how {
                    0 => {}
                    1 => {
                        let stayed: Vec<Who> = self.rows().iter().map(|row| row.who).collect();
                        self.carry(&stayed, false);
                        for at in 0..self.from {
                            self.events[at].who = self.stranger();
                        }
                    }
                    _ => {
                        for at in 0..self.events.len() {
                            self.events[at].who = self.stranger();
                        }
                    }
                }
                self.look(awaited, None);
            }
            Step::Rebuild(trade) => {
                let all: Vec<Who> = rows.iter().map(|row| row.who).collect();
                self.carry(&all, trade);
                self.look(awaited, None);
            }
            Step::Vanish(place) => {
                if let Some(place) = some_row(place) {
                    let who = rows[place].who;
                    for event in &mut self.events {
                        event.row &= event.who != who;
                    }
                    self.settle();
                    self.look(awaited, None);
                }
            }
            Step::Decrypt(place, hidden) => {
                if let Some(place) = some_row(place) {
                    for event in &mut self.events {
                        if event.who == rows[place].who && event.kind == RowKindName::Undecryptable
                        {
                            event.kind = if hidden {
                                RowKindName::Hidden
                            } else {
                                RowKindName::Message
                            };
                        }
                    }
                    self.look(awaited, None);
                }
            }
            Step::Draw => {}
        }
    }

    fn draw(&mut self) {
        if !self.behind {
            let rows = self.rows();
            self.reading.drawn(&self.keyed(&rows), self.screen());
            self.model.drawn(&rows, self.screen());
        }
    }

    /// Everything the core answers without changing, on this screen and on
    /// another.
    fn agrees(&self, other: Screen) {
        let rows = self.rows();
        let keyed = self.keyed(&rows);
        let (core, model) = (&self.reading, &self.model);
        assert_eq!(core.searching(), model.search.is_some(), "searching");
        assert_eq!(core.held(), model.event, "held");
        assert_eq!(core.line(), model.line.map(|who| self.keys[who]), "line");
        assert_eq!(
            core.awaits_mark(&keyed),
            model.search.is_some() || model.mark_missing(&rows),
            "awaits_mark"
        );
        for at_end in [false, true] {
            assert_eq!(
                core.shows_newest(at_end),
                at_end && model.search.is_none(),
                "shows_newest"
            );
        }
        for screen in [self.screen(), other] {
            let shown = model.buttons(&rows, screen);
            assert_eq!(
                say_buttons(core.buttons(&keyed, screen)),
                say_buttons(shown)
            );
            assert_eq!(core.stays_on_send(&keyed, screen), shown.new > 0, "sending");
            assert_eq!(
                core.next_mention(&keyed, screen),
                model.next_mention(&rows, screen),
                "next_mention"
            );
        }
    }
}

const PLAIN: Event = Event {
    kind: RowKindName::Message,
    own: false,
    mention: false,
    row: true,
    who: 0,
};

fn any_event() -> impl Strategy<Value = Event> {
    let kind = prop_oneof![
        8 => Just(RowKindName::Message),
        2 => Just(RowKindName::Undecryptable),
        1 => Just(RowKindName::Topic),
        1 => Just(RowKindName::Divider),
        1 => Just(RowKindName::Poll),
        1 => Just(RowKindName::Unsupported),
        1 => Just(RowKindName::Hidden),
    ];
    (kind, 0..4_u8, 0..3_u8, 0..8_u8).prop_map(|(kind, own, mention, row)| Event {
        kind,
        own: own == 0,
        mention: mention == 0,
        row: row != 0,
        who: 0,
    })
}

fn any_step() -> impl Strategy<Value = Step> {
    prop_oneof![
        10 => (any_event(), 0..8_u8).prop_map(|(event, far)| Step::Arrive(event, far)),
        2 => Just(Step::HandOn),
        2 => Just(Step::AskPage),
        14 => (0..9_usize).prop_map(Step::Answer),
        5 => (0..100_usize).prop_map(Step::Scroll),
        1 => Just(Step::Select),
        2 => Just(Step::GoNewest),
        3 => Just(Step::GoMention),
        2 => Just(Step::GoFirst),
        5 => Just(Step::Back),
        4 => (prop::option::of(0..100_usize), 0..100_usize).prop_map(|(f, t)| Step::Jump(f, t)),
        6 => (1..4_usize).prop_map(Step::JumpUp),
        2 => Just(Step::Send),
        4 => Just(Step::Receipt),
        4 => (0..6_usize).prop_map(Step::ReadElsewhere),
        3 => any::<bool>().prop_map(Step::Leave),
        8 => any::<bool>().prop_map(Step::Return),
        2 => any::<bool>().prop_map(Step::Reopen),
        3 => (0..12_usize, 0..3_u8).prop_map(|(events, how)| Step::Gap(events, how)),
        2 => any::<bool>().prop_map(Step::Rebuild),
        2 => (0..100_usize).prop_map(Step::Vanish),
        2 => (0..100_usize, any::<bool>()).prop_map(|(at, hidden)| Step::Decrypt(at, hidden)),
        4 => Just(Step::Draw),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(500))]

    /// A room lived in: after every step the core and the model say the same.
    #[test]
    fn random_runs_agree_with_the_model(
        past in prop::collection::vec(any_event(), 0..40),
        loaded in 0..14_usize,
        receipt in prop::option::weighted(0.85, 0..40_usize),
        height in 1..6_usize,
        steps in prop::collection::vec(
            (any_step(), prop::bool::weighted(0.7), 0..30_usize, 0..8_usize),
            1..60,
        ),
    ) {
        let receipt = receipt.filter(|event| *event < past.len());
        let mut room = Room::open(&past, loaded, receipt, height);
        room.come_back(true, false);
        room.agrees(on(0, 0));
        for (step, draw, first, rows) in steps {
            room.step(step);
            room.agrees(on(first, first + rows));
            if draw {
                room.draw();
                room.agrees(on(first, first + rows));
            }
        }
    }

    /// A room is opened and nobody touches it: the view goes to the first
    /// unread message exactly where the receipt is within ten pages and none
    /// of them fails first, and no receipt goes out until then.
    #[test]
    fn an_untouched_search_finds_what_ten_pages_hold(
        past in prop::collection::vec(any_event(), 1..60),
        loaded in 1..10_usize,
        back in 0..60_usize,
        pages in prop::collection::vec(1..5_usize, 16),
        fails in prop::option::weighted(0.3, 0..12_usize),
        news in prop::collection::vec(any_event(), 0..4),
    ) {
        let receipt = Some(past.len() - 1 - back % past.len());
        let mut room = Room::open(&past, loaded, receipt, 4);
        room.come_back(true, false);
        let mut asked = 0;
        while room.page_out {
            prop_assert!(room.reading.searching() && !room.reading.shows_newest(true));
            // What comes meanwhile asks for no page of its own.
            if let Some(event) = news.get(asked) {
                room.step(Step::Arrive(*event, 2));
            }
            let failed = fails == Some(asked);
            asked += 1;
            room.step(Step::Answer(if failed { 0 } else { pages[asked - 1] }));
            room.agrees(room.screen());
        }
        prop_assert!(asked <= 10);
        prop_assert!(!room.reading.searching());
        let found = matches!(room.stands(room.receipt), Stands::On(..));
        let given_up = asked == 10
            || room.from == 0
            || fails.is_some_and(|nth| asked == nth + 1);
        prop_assert!(found || given_up);
        // The line is there exactly where something is new after the mark.
        let unread = room.events[room.receipt.expect("some") + 1..]
            .iter()
            .any(|event| event.row && !event.own && is_message(event.kind.kind()));
        prop_assert_eq!(room.reading.line().is_some(), found && unread);
    }
}
