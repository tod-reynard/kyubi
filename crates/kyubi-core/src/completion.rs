// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Completing what is typed in the composer, moving in the menu and in the
//! emoji grid, and keeping one draft for a room or thread.
//!
//! Component 108 of [verification.md](../../../docs/verification.md),
//! properties CM-1 to CM-14 (D410 to D413). The shell asks:
//!
//! - [`completion_at`] after each change of the draft or the caret, and on
//!   `tab` while no menu is open, for what the menu completes and where the
//!   bytes of the draft that an entry replaces start;
//! - [`menu_move`] for the keys that move in the menu, and, once an entry is
//!   taken, [`word_end`] for where the replaced bytes end and [`space_after`]
//!   for what follows them;
//! - [`grid_move`] for the arrows in the emoji picker;
//! - [`load_step`] when the stored draft has been read, [`store_step`] when
//!   the draft may have to be stored, and [`mirror_step`] for each other
//!   composer of the context when the draft changed.
//!
//! Every offset is in UTF-8 bytes of the draft, as a
//! [`Mention`]'s are. What `enter` does on an open
//! menu is [`enter_step`](crate::composer::enter_step)'s. The draft's text is
//! the user's: nothing here is written to a log.
use vstd::prelude::*;

use crate::composer::Mention;

verus! {

/// CM-1 and CM-7. Whether a byte is ASCII white space: a space, a tab, a
/// line feed or a carriage return, the four that end a command's name (SL-3).
pub closed spec fn spec_space(byte: u8) -> bool {
    byte == 0x20u8 || byte == 0x09u8 || byte == 0x0au8 || byte == 0x0du8
}

/// CM-1. Whether a word may start behind a byte: white space, an opening
/// bracket, a quotation mark, one of Markdown's marks, or any byte of a
/// character outside ASCII.
pub closed spec fn spec_leads(byte: u8) -> bool {
    ||| spec_space(byte)
    ||| byte == b'(' || byte == b'[' || byte == b'{' || byte == b'<'
    ||| byte == b'"' || byte == b'\''
    ||| byte == b'*' || byte == b'_' || byte == b'~' || byte == b'|' || byte == b'>'
    ||| byte >= 0x80u8
}

/// CM-2. Whether a byte may stand in an emoji's short code: a letter, a
/// digit, `_`, `+` or `-`.
pub closed spec fn spec_code(byte: u8) -> bool {
    ||| b'a' <= byte <= b'z' || b'A' <= byte <= b'Z' || b'0' <= byte <= b'9'
    ||| byte == b'_' || byte == b'+' || byte == b'-'
}

/// CM-5. Whether the caret stands in a draft of `len` bytes with these
/// mentions: it is not past the end, the mentions are a mention list of the
/// draft (SL-6), and none of them holds the caret strictly inside.
pub closed spec fn spec_fits(len: int, caret: int, mentions: Seq<Mention>) -> bool {
    &&& 0 <= caret <= len
    &&& forall|i: int|
        0 <= i < mentions.len() ==> (#[trigger] mentions[i]).start < mentions[i].end
            && mentions[i].end <= len
    &&& forall|i: int, j: int|
        0 <= i < j < mentions.len() ==> (#[trigger] mentions[i]).end <= (
        #[trigger] mentions[j]).start
    &&& forall|i: int|
        0 <= i < mentions.len() ==> !((#[trigger] mentions[i]).start < caret < mentions[i].end)
}

/// CM-1 and CM-4. Whether a mention ends at `at`.
pub closed spec fn spec_mention_ends(mentions: Seq<Mention>, at: int) -> bool {
    exists|i: int| 0 <= i < mentions.len() && (#[trigger] mentions[i]).end == at
}

/// CM-1. Whether the bytes from `from` up to the caret are of one word: none
/// of them is white space, and no mention shares a byte with them.
pub closed spec fn spec_one_word(
    text: Seq<u8>,
    caret: int,
    mentions: Seq<Mention>,
    from: int,
) -> bool {
    &&& forall|i: int| from <= i < caret ==> !spec_space(#[trigger] text[i])
    &&& forall|i: int|
        0 <= i < mentions.len() ==> (#[trigger] mentions[i]).end <= from || caret
            <= mentions[i].start
}

/// CM-2. What the byte at `at` completes with the caret where it is, if it
/// is a sign that completes something there: `@` people, `#` rooms, `:` an
/// emoji once two bytes of a short code follow, a digit behind a `+` or `-`
/// that comes first, and a `/` that starts the draft a command, but not in an
/// edit and not where a second `/` follows.
pub closed spec fn spec_completes(text: Seq<u8>, caret: int, editing: bool, at: int) -> Option<
    Completes,
> {
    if text[at] == b'@' {
        Some(Completes::People)
    } else if text[at] == b'#' {
        Some(Completes::Rooms)
    } else if text[at] == b':' && caret - at >= 3 && (text[at + 1] == b'+' || text[at + 1] == b'-'
        ==> b'0' <= text[at + 2] <= b'9') && forall|i: int|
        at < i < caret ==> spec_code(#[trigger] text[i]) {
        Some(Completes::Emoji)
    } else if text[at] == b'/' && at == 0 && !editing && !(text.len() >= 2 && text[1] == b'/') {
        Some(Completes::Command)
    } else {
        None
    }
}

/// CM-1. What the menu completes by the sign at `at`: the caret stands
/// behind the sign, in its word and at most 128 bytes from it, and the sign
/// starts the word.
pub closed spec fn spec_opens(
    text: Seq<u8>,
    caret: int,
    mentions: Seq<Mention>,
    editing: bool,
    at: int,
) -> Option<Completes> {
    if 0 <= at < caret <= text.len() && caret - at <= 128 && spec_one_word(
        text,
        caret,
        mentions,
        at,
    ) && (at == 0 || spec_leads(text[at - 1]) || spec_mention_ends(mentions, at)) {
        spec_completes(text, caret, editing, at)
    } else {
        None
    }
}

/// CM-3. The open sign nearest the caret: the last one before `upto`, looked
/// for from there back.
pub closed spec fn spec_nearest(
    text: Seq<u8>,
    caret: int,
    mentions: Seq<Mention>,
    editing: bool,
    upto: int,
) -> Option<int>
    decreases upto,
{
    if upto <= 0 {
        None
    } else if spec_opens(text, caret, mentions, editing, upto - 1) is Some {
        Some(upto - 1)
    } else {
        spec_nearest(text, caret, mentions, editing, upto - 1)
    }
}

/// CM-4. Where the word that ends at `at` starts: behind the nearest white
/// space or the nearest mention's end, or at the draft's start.
pub closed spec fn spec_word_start(text: Seq<u8>, mentions: Seq<Mention>, at: int) -> int
    decreases at,
{
    if at <= 0 || spec_space(text[at - 1]) || spec_mention_ends(mentions, at) {
        at
    } else {
        spec_word_start(text, mentions, at - 1)
    }
}

/// CM-4. The first byte from `from` up to the caret that is no bracket, no
/// quotation mark and none of Markdown's marks, or the caret.
pub closed spec fn spec_past_marks(text: Seq<u8>, from: int, caret: int) -> int
    decreases caret - from,
{
    if 0 <= from < caret && spec_leads(text[from]) && text[from] < 0x80u8 {
        spec_past_marks(text, from + 1, caret)
    } else {
        from
    }
}

/// CM-3 and CM-4. What the menu completes with the caret where it is: what
/// the nearest open sign says, and with none, when `asked`, the word before
/// the caret as a person's name.
pub closed spec fn spec_completion_at(
    text: Seq<u8>,
    caret: int,
    mentions: Seq<Mention>,
    editing: bool,
    asked: bool,
) -> Option<Trigger> {
    let word = spec_past_marks(text, spec_word_start(text, mentions, caret), caret);
    if !spec_fits(text.len() as int, caret, mentions) {
        None
    } else {
        match spec_nearest(text, caret, mentions, editing, caret) {
            Some(at) => Some(
                Trigger {
                    kind: spec_opens(text, caret, mentions, editing, at)->0,
                    start: at as usize,
                    query: (at + 1) as usize,
                },
            ),
            None => if asked && word < caret && caret - word <= 128 {
                Some(
                    Trigger { kind: Completes::People, start: word as usize, query: word as usize },
                )
            } else {
                None
            },
        }
    }
}

/// CM-6. The entry selected after a step in a menu: one further or one back,
/// round the menu's ends. A menu that does not hold its selection has none,
/// so a step takes the end it would come from.
pub closed spec fn spec_menu_move(entries: int, selected: int, step: MenuStep) -> int {
    if entries <= 0 {
        0
    } else if selected >= entries {
        match step {
            MenuStep::Next => 0,
            MenuStep::Previous => entries - 1,
        }
    } else {
        match step {
            MenuStep::Next => (selected + 1) % entries,
            MenuStep::Previous => (selected + entries - 1) % entries,
        }
    }
}

/// CM-7. Whether a byte stands directly behind a word: white space, a closing
/// bracket or quotation mark, a mark that ends a clause, one of Markdown's
/// marks, which closes nothing behind a space, a hyphen, a slash or the equals
/// sign before a flag's value.
pub closed spec fn spec_closes(byte: u8) -> bool {
    ||| spec_space(byte)
    ||| byte == b')' || byte == b']' || byte == b'}' || byte == b'>'
    ||| byte == b'"' || byte == b'\''
    ||| byte == b',' || byte == b'.' || byte == b';' || byte == b':' || byte == b'!' || byte == b'?'
    ||| byte == b'*' || byte == b'_' || byte == b'~' || byte == b'|' || byte == b'`'
    ||| byte == b'-' || byte == b'/' || byte == b'='
}

/// CM-7. Whether a space goes behind a completion that ends at `caret`:
/// unless what stands there goes directly behind a word.
pub closed spec fn spec_space_after(text: Seq<u8>, caret: int) -> bool {
    caret >= text.len() || !spec_closes(text[caret])
}

/// CM-14. Whether a byte ends the word that stands before it, whatever comes
/// behind: white space, a bracket, a quotation mark, a backtick, one of `,`,
/// `;`, `!`, `?`, `/`, `=`, `*`, `~` and `|`, or the first byte of a character
/// of U+0080 to U+00BF, U+2000 to U+9FFF or U+F000 and up: the no-break space
/// and guillemets, dashes and curly quotation marks, the scripts of Chinese
/// and Japanese, which put no space between words, and emoji.
pub closed spec fn spec_breaks(byte: u8) -> bool {
    ||| spec_space(byte)
    ||| byte == b'(' || byte == b')' || byte == b'[' || byte == b']' || byte == b'{' || byte == b'}'
    ||| byte == b'<' || byte == b'>' || byte == b'"' || byte == b'\'' || byte == b'`'
    ||| byte == b',' || byte == b';' || byte == b'!' || byte == b'?' || byte == b'/' || byte == b'='
    ||| byte == b'*' || byte == b'~' || byte == b'|'
    ||| byte == 0xc2u8 || 0xe2u8 <= byte <= 0xe9u8 || byte >= 0xefu8
}

/// CM-14. Whether a byte belongs to a word only where more of the word comes
/// behind it: `.`, `:`, `-` and `_`.
pub closed spec fn spec_joins(byte: u8) -> bool {
    byte == b'.' || byte == b':' || byte == b'-' || byte == b'_'
}

/// CM-14. Whether a mention starts at `at`.
pub closed spec fn spec_mention_starts(mentions: Seq<Mention>, at: int) -> bool {
    exists|i: int| 0 <= i < mentions.len() && (#[trigger] mentions[i]).start == at
}

/// CM-14. Whether the word goes on with the byte at `at`: it is in the draft,
/// no mention starts there, and it may stand in a short code when `code`, and
/// else does not end a word.
pub closed spec fn spec_goes_on(
    text: Seq<u8>,
    mentions: Seq<Mention>,
    code: bool,
    at: int,
) -> bool {
    &&& 0 <= at < text.len()
    &&& !spec_mention_starts(mentions, at)
    &&& if code {
        spec_code(text[at])
    } else {
        !spec_breaks(text[at])
    }
}

/// CM-14. The first place from `from` on where the word does not go on.
pub closed spec fn spec_reach(text: Seq<u8>, mentions: Seq<Mention>, code: bool, from: int) -> int
    decreases text.len() - from,
{
    if spec_goes_on(text, mentions, code, from) {
        spec_reach(text, mentions, code, from + 1)
    } else {
        from
    }
}

/// CM-14. `upto` without the bytes directly before it that only join a word,
/// but never before `caret`.
pub closed spec fn spec_before_joints(text: Seq<u8>, caret: int, upto: int) -> int
    decreases upto - caret,
{
    if caret < upto <= text.len() && spec_joins(text[upto - 1]) {
        spec_before_joints(text, caret, upto - 1)
    } else {
        upto
    }
}

/// CM-14. Where the bytes that an entry of kind `kind` replaces end: behind
/// what follows the caret in its word.
pub closed spec fn spec_word_end(
    text: Seq<u8>,
    caret: int,
    mentions: Seq<Mention>,
    kind: Completes,
) -> int {
    if !spec_fits(text.len() as int, caret, mentions) {
        caret
    } else if kind is Emoji {
        let reach = spec_reach(text, mentions, true, caret);
        if reach < text.len() && text[reach] == b':' && !spec_mention_starts(mentions, reach) {
            reach + 1
        } else {
            spec_before_joints(text, caret, reach)
        }
    } else {
        spec_before_joints(text, caret, spec_reach(text, mentions, false, caret))
    }
}

/// CM-8 and CM-9. Whether a place is a cell of the grid.
pub closed spec fn spec_in_grid(rows: Seq<usize>, at: GridPlace) -> bool {
    at.row < rows.len() && at.column < rows[at.row as int]
}

/// CM-8 and CM-9. The first row from `from` on that has a cell.
pub closed spec fn spec_row_from(rows: Seq<usize>, from: int) -> Option<int>
    decreases rows.len() - from,
{
    if from < 0 || from >= rows.len() {
        None
    } else if rows[from] > 0 {
        Some(from)
    } else {
        spec_row_from(rows, from + 1)
    }
}

/// CM-8 and CM-9. The last row before `upto` that has a cell.
pub closed spec fn spec_row_before(rows: Seq<usize>, upto: int) -> Option<int>
    decreases upto,
{
    if upto <= 0 || upto > rows.len() {
        None
    } else if rows[upto - 1] > 0 {
        Some(upto - 1)
    } else {
        spec_row_before(rows, upto - 1)
    }
}

/// CM-9. The cell of row `row` that stands under or over column `column`:
/// the one in that column, or the row's last where it is shorter.
pub closed spec fn spec_cell_near(rows: Seq<usize>, row: int, column: usize) -> GridPlace {
    GridPlace {
        row: row as usize,
        column: if column < rows[row] {
            column
        } else {
            (rows[row] - 1) as usize
        },
    }
}

/// CM-8 and CM-9. The cell a step in the grid goes to.
pub closed spec fn spec_grid_move(rows: Seq<usize>, at: GridPlace, step: GridStep) -> GridPlace {
    if !spec_in_grid(rows, at) {
        match spec_row_from(rows, 0) {
            Some(row) => GridPlace { row: row as usize, column: 0 },
            None => GridPlace { row: 0, column: 0 },
        }
    } else {
        match step {
            GridStep::Left => if at.column > 0 {
                GridPlace { row: at.row, column: (at.column - 1) as usize }
            } else {
                match spec_row_before(rows, at.row as int) {
                    Some(row) => GridPlace { row: row as usize, column: (rows[row] - 1) as usize },
                    None => at,
                }
            },
            GridStep::Right => if at.column + 1 < rows[at.row as int] {
                GridPlace { row: at.row, column: (at.column + 1) as usize }
            } else {
                match spec_row_from(rows, at.row + 1) {
                    Some(row) => GridPlace { row: row as usize, column: 0 },
                    None => at,
                }
            },
            GridStep::Up => match spec_row_before(rows, at.row as int) {
                Some(row) => spec_cell_near(rows, row, at.column),
                None => at,
            },
            GridStep::Down => match spec_row_from(rows, at.row + 1) {
                Some(row) => spec_cell_near(rows, row, at.column),
                None => at,
            },
        }
    }
}

/// CM-8. How many cells the first `upto` rows have.
pub closed spec fn spec_cells(rows: Seq<usize>, upto: int) -> int
    decreases upto,
{
    if upto <= 0 || upto > rows.len() {
        0
    } else {
        spec_cells(rows, upto - 1) + rows[upto - 1]
    }
}

/// CM-10. What becomes of the stored draft once it was looked for: it is
/// shown when there is one and nothing was typed meanwhile.
pub closed spec fn spec_load_step(typed: bool, found: bool) -> LoadStep {
    if typed {
        LoadStep::Keep
    } else if found {
        LoadStep::Show
    } else {
        LoadStep::Keep
    }
}

/// CM-11. What is done to the stored draft: nothing while the composer's draft
/// is not `settled` or when it is stored already; an emptied draft takes it away at once; and
/// any other is written, at once when `urgent` and else later.
pub closed spec fn spec_store_step(
    settled: bool,
    empty: bool,
    stored_same: bool,
    stored: bool,
    urgent: bool,
) -> StoreStep {
    if !settled || stored_same {
        StoreStep::Nothing
    } else if empty {
        if stored {
            StoreStep::ClearNow
        } else {
            StoreStep::Nothing
        }
    } else if urgent {
        StoreStep::WriteNow
    } else {
        StoreStep::Later
    }
}

/// CM-12. What a changed draft does to another composer of its context: the
/// draft that waits behind an edit takes it; a composer that shows it already
/// is left; an open composition is waited for; and else it is written.
pub closed spec fn spec_mirror_step(editing: bool, composing: bool, same: bool) -> MirrorStep {
    if editing {
        MirrorStep::Held
    } else if same {
        MirrorStep::Leave
    } else if composing {
        MirrorStep::Wait
    } else {
        MirrorStep::Write
    }
}

/// What the completion menu offers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Completes {
    /// People of the room, and `@room`.
    People,
    /// Rooms the account has joined.
    Rooms,
    /// Emoji, by their short codes.
    Emoji,
    /// Slash commands.
    Command,
}

/// What a completion menu is open for. An entry taken replaces the draft's
/// bytes from `start` up to [`word_end`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Trigger {
    /// What the menu offers.
    pub kind: Completes,
    /// The offset of the first byte an entry replaces: the sign, or the
    /// word's first byte when there is no sign.
    pub start: usize,
    /// The offset of the first byte of what the entries are filtered by,
    /// which ends at the caret too: behind the sign, or `start` when there is
    /// none.
    pub query: usize,
}

/// A step in the completion menu.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MenuStep {
    /// To the entry below.
    Next,
    /// To the entry above.
    Previous,
}

/// A cell of the emoji grid.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct GridPlace {
    /// The row, from 0. A category's heading is no row.
    pub row: usize,
    /// The cell's place in its row, from 0.
    pub column: usize,
}

/// A step in the emoji grid.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GridStep {
    /// To the cell before.
    Left,
    /// To the cell after.
    Right,
    /// To the row above.
    Up,
    /// To the row below.
    Down,
}

/// What becomes of a context's stored draft once it was looked for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LoadStep {
    /// The composers show it, each as [`mirror_step`] says: one that holds an
    /// edit keeps the edit, and the draft that waits becomes the stored one.
    Show,
    /// The composers keep what they hold, and a stored draft is dropped.
    Keep,
}

/// What is done to a context's stored draft.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StoreStep {
    /// Nothing.
    Nothing,
    /// It is written once the draft has not changed for a while.
    Later,
    /// It is written now.
    WriteNow,
    /// It is removed now.
    ClearNow,
}

/// What a changed draft does to another composer of its context.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MirrorStep {
    /// Nothing: the composer shows the draft already.
    Leave,
    /// The draft that waits behind the composer's edit becomes this one.
    Held,
    /// The composer takes the draft once its composition has ended.
    Wait,
    /// The composer shows the draft now.
    Write,
}

/// CM-2. Whether the bytes from `from` up to `caret` may all stand in a short
/// code, told byte by byte.
closed spec fn spec_codes(text: Seq<u8>, from: int, caret: int) -> bool
    decreases caret - from,
{
    from >= caret || spec_code(text[from]) && spec_codes(text, from + 1, caret)
}

/// CM-1 and CM-5. Whether `floor` is where the last mention before the caret
/// ends, or 0 when there is none.
closed spec fn spec_floor(caret: int, mentions: Seq<Mention>, floor: int) -> bool {
    &&& 0 <= floor <= caret
    &&& floor == 0 || spec_mention_ends(mentions, floor)
    &&& forall|i: int|
        0 <= i < mentions.len() ==> (#[trigger] mentions[i]).end <= floor || caret
            <= mentions[i].start
}

/// CM-1 and CM-2. What the byte at `at` completes, when no white space stands
/// from there to the caret and `floor` is not behind it.
closed spec fn spec_sign(text: Seq<u8>, caret: int, floor: int, editing: bool, at: int) -> Option<
    Completes,
> {
    if caret - at > 128 || !(at == floor || spec_leads(text[at - 1])) {
        None
    } else if text[at] == b'@' {
        Some(Completes::People)
    } else if text[at] == b'#' {
        Some(Completes::Rooms)
    } else if text[at] == b':' {
        if caret - at >= 3 && (text[at + 1] == b'+' || text[at + 1] == b'-' ==> b'0' <= text[at + 2]
            <= b'9') && spec_codes(text, at + 1, caret) {
            Some(Completes::Emoji)
        } else {
            None
        }
    } else if text[at] == b'/' && at == 0 && !editing && !(text.len() >= 2 && text[1] == b'/') {
        Some(Completes::Command)
    } else {
        None
    }
}

/// CM-4. What `tab` completes of the word that starts at `from`.
closed spec fn spec_word(text: Seq<u8>, caret: int, asked: bool, from: int) -> Option<Trigger> {
    let word = spec_past_marks(text, from, caret);
    if asked && word < caret && caret - word <= 128 {
        Some(Trigger { kind: Completes::People, start: word as usize, query: word as usize })
    } else {
        None
    }
}

/// CM-1 to CM-4. What [`completion_at`] answers in one walk from `at` back to
/// the word's start: the first sign it meets, or else the word. Written
/// without a quantifier, so that `compute` can decide it.
closed spec fn spec_walk(
    text: Seq<u8>,
    caret: int,
    floor: int,
    editing: bool,
    asked: bool,
    at: int,
) -> Option<Trigger>
    decreases at,
{
    if at <= 0 || at <= floor || spec_space(text[at - 1]) {
        spec_word(text, caret, asked, at)
    } else {
        match spec_sign(text, caret, floor, editing, at - 1) {
            Some(kind) => Some(Trigger { kind, start: (at - 1) as usize, query: at as usize }),
            None => spec_walk(text, caret, floor, editing, asked, at - 1),
        }
    }
}

/// CM-1 to CM-4. The walk over a draft without mentions, for the values.
closed spec fn spec_plain(text: Seq<u8>, caret: int, editing: bool, asked: bool) -> Option<
    Trigger,
> {
    if 0 <= caret <= text.len() {
        spec_walk(text, caret, 0, editing, asked, caret)
    } else {
        None
    }
}

/// Whether a byte is ASCII white space.
fn space(byte: u8) -> (r: bool)
    ensures
        r == spec_space(byte),
{
    matches!(byte, 0x20 | 0x09 | 0x0a | 0x0d)
}

/// Whether a word may start behind a byte.
fn leads(byte: u8) -> (r: bool)
    ensures
        r == spec_leads(byte),
{
    space(byte) || marks(byte) || byte >= 0x80
}

/// Whether a byte is an opening bracket, a quotation mark or one of
/// Markdown's marks.
fn marks(byte: u8) -> (r: bool)
    ensures
        r == (spec_leads(byte) && byte < 0x80 && !spec_space(byte)),
{
    matches!(
        byte,
        b'(' | b'[' | b'{' | b'<' | b'"' | b'\'' | b'*' | b'_' | b'~' | b'|' | b'>'
    )
}

/// Whether a byte may stand in an emoji's short code.
fn code(byte: u8) -> (r: bool)
    ensures
        r == spec_code(byte),
{
    matches!(byte, b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'+' | b'-')
}

/// Whether a short code may begin with these two bytes: behind a `+` or `-`
/// comes a digit.
fn begins_code(first: u8, second: u8) -> (r: bool)
    ensures
        r == (first == b'+' || first == b'-' ==> b'0' <= second <= b'9'),
{
    first != b'+' && first != b'-' || matches!(second, 0x30..=0x39)
}

/// Where the last mention before the caret ends, or 0; `None` when the caret
/// or the mentions do not fit a draft of `len` bytes.
fn floor_of(len: usize, caret: usize, mentions: &[Mention]) -> (r: Option<usize>)
    ensures
        r is Some <==> spec_fits(len as int, caret as int, mentions@),
        r matches Some(floor) ==> spec_floor(caret as int, mentions@, floor as int),
{
    if caret > len {
        return None;
    }
    let mut floor: usize = 0;
    let mut last: usize = 0;
    let mut i: usize = 0;
    while i < mentions.len()
        invariant
            i <= mentions@.len(),
            floor <= caret <= len,
            i == 0 ==> last == 0,
            i > 0 ==> last == mentions@[i - 1].end,
            forall|j: int|
                0 <= j < i ==> (#[trigger] mentions@[j]).start < mentions@[j].end
                    && mentions@[j].end <= len && mentions@[j].end <= last,
            forall|j: int, k: int|
                0 <= j < k < i ==> (#[trigger] mentions@[j]).end <= (#[trigger] mentions@[k]).start,
            floor == 0 || spec_mention_ends(mentions@, floor as int),
            forall|j: int|
                0 <= j < i ==> (#[trigger] mentions@[j]).end <= floor || caret
                    <= mentions@[j].start,
        decreases mentions.len() - i,
    {
        let mention = mentions[i];
        if mention.start < last || mention.start >= mention.end || mention.end > len {
            return None;
        }
        if mention.end <= caret {
            floor = mention.end;
        } else if mention.start < caret {
            return None;
        }
        last = mention.end;
        i += 1;
    }
    Some(floor)
}

/// What the byte at `at` completes; `codes` says whether all that follows it
/// up to the caret may stand in a short code.
fn sign_at(text: &[u8], caret: usize, floor: usize, editing: bool, at: usize, codes: bool) -> (r:
    Option<Completes>)
    requires
        floor <= at < caret <= text@.len(),
        codes == spec_codes(text@, at + 1, caret as int),
    ensures
        r == spec_sign(text@, caret as int, floor as int, editing, at as int),
{
    if caret - at > 128 || !(at == floor || leads(text[at - 1])) {
        return None;
    }
    match text[at] {
        b'@' => Some(Completes::People),
        b'#' => Some(Completes::Rooms),
        b':' => {
            if codes && caret - at >= 3 && begins_code(text[at + 1], text[at + 2]) {
                Some(Completes::Emoji)
            } else {
                None
            }
        },
        b'/' => {
            if at == 0 && !editing && (text.len() < 2 || text[1] != b'/') {
                Some(Completes::Command)
            } else {
                None
            }
        },
        _ => None,
    }
}

/// What `tab` completes of the word that starts at `from`.
fn word_at(text: &[u8], caret: usize, asked: bool, from: usize) -> (r: Option<Trigger>)
    requires
        from <= caret <= text@.len(),
    ensures
        r == spec_word(text@, caret as int, asked, from as int),
{
    let mut word = from;
    while word < caret && text[word] < 0x80 && leads(text[word])
        invariant
            word <= caret <= text@.len(),
            spec_past_marks(text@, word as int, caret as int) == spec_past_marks(
                text@,
                from as int,
                caret as int,
            ),
        decreases caret - word,
    {
        word += 1;
    }
    if asked && word < caret && caret - word <= 128 {
        Some(Trigger { kind: Completes::People, start: word, query: word })
    } else {
        None
    }
}

/// Walks from the caret back to the word's start, and answers for the first
/// sign that opens there, or else for the word.
fn walk(text: &[u8], caret: usize, floor: usize, editing: bool, asked: bool) -> (r: Option<Trigger>)
    requires
        floor <= caret <= text@.len(),
    ensures
        r == spec_walk(text@, caret as int, floor as int, editing, asked, caret as int),
{
    let mut at = caret;
    let mut codes = true;
    while at > floor && !space(text[at - 1])
        invariant
            floor <= at <= caret <= text@.len(),
            codes == spec_codes(text@, at as int, caret as int),
            spec_walk(text@, caret as int, floor as int, editing, asked, at as int) == spec_walk(
                text@,
                caret as int,
                floor as int,
                editing,
                asked,
                caret as int,
            ),
        decreases at,
    {
        let sign = at - 1;
        if let Some(kind) = sign_at(text, caret, floor, editing, sign, codes) {
            return Some(Trigger { kind, start: sign, query: at });
        }
        codes = codes && code(text[sign]);
        at = sign;
    }
    word_at(text, caret, asked, at)
}

/// Decides what the completion menu completes, and which bytes of the draft
/// an entry replaces; `None` where no menu opens.
///
/// `text` is the draft's UTF-8 text, `caret` the caret's offset, `mentions`
/// the draft's mention list. `editing` says that the draft is a message being
/// edited, and `asked` that the user asked for a completion, with `tab` while
/// no menu was open.
///
/// - CM-1: a sign opens while the caret stands behind it in the same word, at
///   most 128 bytes from it, and the sign starts the word: it stands at the
///   draft's start, at a mention's end, or behind white space, an opening
///   bracket, a quotation mark, one of Markdown's marks or a character
///   outside ASCII. White space and a mention end a word.
/// - CM-2: `@` completes people and `#` rooms; `:` emoji once two bytes of a
///   short code follow and nothing else does, and a `+` or `-` that comes
///   first has a digit behind it; a `/` that starts the draft
///   commands, but not in an edit, and not where a second `/` follows.
/// - CM-3: of several open signs the one nearest the caret counts. It and
///   what follows it are replaced, and what follows it is the query.
/// - CM-4: with no sign open there is no menu, unless `asked`: then the word
///   before the caret, without the brackets, quotation marks and Markdown
///   marks it starts with, is completed as a person's name if it has 1 to 128
///   bytes.
/// - CM-5: a caret past the draft's end or strictly inside a mention, and
///   mentions that are no mention list of this draft, open nothing.
/// - CM-13: no precondition and no panic.
pub fn completion_at(
    text: &[u8],
    caret: usize,
    mentions: &[Mention],
    editing: bool,
    asked: bool,
) -> (r: Option<Trigger>)
    ensures
        r == spec_completion_at(text@, caret as int, mentions@, editing, asked),
        // CM-5. No menu for a caret that is not in the draft's text.
        caret > text@.len() ==> r is None,
        (exists|i: int|
            0 <= i < mentions@.len() && (#[trigger] mentions@[i]).start < caret < mentions@[i].end)
            ==> r is None,
        // CM-1 and CM-4. What is replaced: 1 to 128 bytes up to the caret,
        // with no white space among them and no mention.
        r matches Some(t) ==> t.start < caret <= text@.len() && caret - t.start <= 128,
        r matches Some(t) ==> forall|i: int|
            t.start <= i < caret ==> (#[trigger] text@[i]) != 0x20u8 && text@[i] != 0x09u8
                && text@[i] != 0x0au8 && text@[i] != 0x0du8,
        r matches Some(t) ==> forall|i: int|
            0 <= i < mentions@.len() ==> (#[trigger] mentions@[i]).end <= t.start || caret
                <= mentions@[i].start,
        // CM-2. By a sign: the byte at the start says which kind it is.
        r matches Some(t) ==> (t.query != t.start ==> t.query == t.start + 1 && match t.kind {
            Completes::People => text@[t.start as int] == b'@',
            Completes::Rooms => text@[t.start as int] == b'#',
            Completes::Emoji => text@[t.start as int] == b':' && caret >= t.start + 3,
            Completes::Command => text@[t.start as int] == b'/' && t.start == 0 && !editing && (
            text@.len() == 1 || text@[1] != b'/'),
        }),
        // CM-4. Without a sign: only when asked, and only a person.
        r matches Some(t) ==> (t.query == t.start ==> asked && t.kind is People),
{
    let floor = floor_of(text.len(), caret, mentions);
    proof {
        lemma_answer(text@, caret as int, mentions@, editing, asked);
        if let Some(floor) = floor {
            lemma_walk(text@, caret as int, mentions@, floor as int, editing, asked);
        }
    }
    if let Some(floor) = floor {
        walk(text, caret, floor, editing, asked)
    } else {
        None
    }
}

/// Says which entry of the completion menu is selected after a step. The menu
/// has `entries` entries, and `selected` is the place of the selected one,
/// from 0.
///
/// CM-6: the next entry or the one before; behind the last comes the first,
/// and before the first the last. A selection the menu does not hold is none
/// (SL-12), so `Next` selects the first entry and `Previous` the last. The
/// answer is an entry of the menu, and 0 for an empty one. CM-13: no
/// precondition and no panic.
pub fn menu_move(entries: usize, selected: usize, step: MenuStep) -> (r: usize)
    ensures
        r == spec_menu_move(entries as int, selected as int, step),
        // CM-6. Each answer in plain terms.
        entries == 0 ==> r == 0,
        step is Next && selected + 1 < entries ==> r == selected + 1,
        step is Next && selected + 1 >= entries ==> r == 0,
        step is Previous && 0 < selected < entries ==> r == selected - 1,
        step is Previous && entries > 0 && (selected == 0 || selected >= entries) ==> r == entries
            - 1,
{
    if entries == 0 {
        return 0;
    }
    proof {
        if selected < entries {
            lemma_menu_move(entries as int, selected as int);
        }
    }
    match step {
        MenuStep::Next => if selected < entries - 1 {
            selected + 1
        } else {
            0
        },
        MenuStep::Previous => if 0 < selected && selected < entries {
            selected - 1
        } else {
            entries - 1
        },
    }
}

/// Whether a byte stands directly behind a word.
fn closes(byte: u8) -> (r: bool)
    ensures
        r == spec_closes(byte),
{
    matches!(
        byte,
        0x20 | 0x09 | 0x0a | 0x0d | b')' | b']' | b'}' | b'>' | b'"' | b'\'' | b',' | b'.' | b';'
        | b':' | b'!' | b'?' | b'*' | b'_' | b'~' | b'|' | b'`' | b'-' | b'/' | b'='
    )
}

/// Decides whether taking a completion puts a space behind it. `text` is the
/// draft before the entry was taken, and `caret` where the replaced bytes
/// end.
///
/// CM-7: it does, unless the byte at `caret` is a space, a tab, a line feed,
/// a carriage return, or one of `)`, `]`, `}`, `>`, `"`, `'`, `,`, `.`, `;`,
/// `:`, `!`, `?`, `*`, `_`, `~`, `|`, a backtick, `-`, `/` and `=`. CM-13: no
/// precondition and no panic; a caret past the draft's end counts as at its
/// end.
pub fn space_after(text: &[u8], caret: usize) -> (r: bool)
    ensures
        r == spec_space_after(text@, caret as int),
        // CM-7. White space, `!"')*,-./:;=>?]_`, a backtick and `|}~` by
        // their codes.
        !r <==> caret < text@.len() && {
            let byte = text@[caret as int];
            byte == 0x20u8 || byte == 0x09u8 || byte == 0x0au8 || byte == 0x0du8 || byte == 0x21u8
                || byte == 0x22u8 || byte == 0x27u8 || byte == 0x29u8 || byte == 0x2au8 || byte
                == 0x2cu8 || byte == 0x2du8 || byte == 0x2eu8 || byte == 0x2fu8 || byte == 0x5fu8
                || byte == 0x60u8 || byte == 0x7cu8 || byte == 0x7eu8 || byte == 0x3au8 || byte
                == 0x3bu8 || byte == 0x3du8 || byte == 0x3eu8 || byte == 0x3fu8 || byte == 0x5du8
                || byte == 0x7du8
        },
{
    caret >= text.len() || !closes(text[caret])
}

/// Whether a byte ends the word that stands before it.
fn breaks(byte: u8) -> (r: bool)
    ensures
        r == spec_breaks(byte),
{
    matches!(
        byte,
        0x20 | 0x09 | 0x0a | 0x0d | b'(' | b')' | b'[' | b']' | b'{' | b'}' | b'<' | b'>' | b'"'
        | b'\'' | b'`' | b',' | b';' | b'!' | b'?' | b'/' | b'=' | b'*' | b'~' | b'|'
        | 0xc2 | 0xe2..=0xe9 | 0xef..=0xff
    )
}

/// Whether a byte belongs to a word only where more of it comes behind.
fn joins(byte: u8) -> (r: bool)
    ensures
        r == spec_joins(byte),
{
    matches!(byte, b'.' | b':' | b'-' | b'_')
}

/// Where the first mention from `caret` on starts, or `len` when there is
/// none.
fn ceiling_of(len: usize, caret: usize, mentions: &[Mention]) -> (r: usize)
    requires
        spec_fits(len as int, caret as int, mentions@),
    ensures
        caret <= r <= len,
        r == len || spec_mention_starts(mentions@, r as int),
        forall|at: int| caret <= at < r ==> !spec_mention_starts(mentions@, at),
{
    let mut i: usize = 0;
    while i < mentions.len()
        invariant
            i <= mentions@.len(),
            spec_fits(len as int, caret as int, mentions@),
            forall|j: int| 0 <= j < i ==> (#[trigger] mentions@[j]).start < caret,
        decreases mentions.len() - i,
    {
        if mentions[i].start >= caret {
            return mentions[i].start;
        }
        i += 1;
    }
    len
}

/// Decides where the bytes that a completion replaces end: behind the word
/// the caret stands in, so that an entry taken in the middle of a word leaves
/// no rest of it.
///
/// `text`, `caret` and `mentions` are what [`completion_at`] had, and `kind`
/// is what is completed.
///
/// - CM-14: the word goes on behind the caret up to a mention, white space, a
///   bracket, a quotation mark, a backtick, one of `,`, `;`, `!`, `?`, `/`,
///   `=`, `*`, `~` and `|`, a character of U+0080 to U+00BF, U+2000 to U+9FFF
///   or U+F000 and up, or the draft's end. What stands directly before that and only joins
///   a word, `.`, `:`, `-` and `_`, is not of it: a full stop stays. A short
///   code goes on as far as its letters do, `-` and `_` only where more of it
///   follows, and a colon right behind it, which closes it, is replaced too.
/// - CM-5: for a caret past the draft's end or strictly inside a mention, and
///   for mentions that are no mention list of this draft, it is the caret.
/// - CM-13: no precondition and no panic.
pub fn word_end(text: &[u8], caret: usize, mentions: &[Mention], kind: Completes) -> (r: usize)
    ensures
        r == spec_word_end(text@, caret as int, mentions@, kind),
        // CM-14. What was typed before the caret is always replaced, and
        // nothing past the draft's end is.
        caret <= r,
        caret <= text@.len() ==> r <= text@.len(),
        // No white space, no bracket and no comma goes with it, and no
        // mention.
        forall|i: int|
            caret <= i < r ==> (#[trigger] text@[i]) != 0x20u8 && text@[i] != 0x09u8 && text@[i]
                != 0x0au8 && text@[i] != 0x0du8 && text@[i] != b'(' && text@[i] != b')' && text@[i]
                != b',',
        r > caret ==> forall|i: int|
            0 <= i < mentions@.len() ==> (#[trigger] mentions@[i]).end <= caret || r
                <= mentions@[i].start,
        // It ends between two characters: at the caret, at the draft's end or
        // a mention, before a byte that is not the second or a later one of
        // its character, or behind an ASCII one.
        r == caret || r == text@.len() || spec_mention_starts(mentions@, r as int) || !(0x80u8
            <= text@[r as int] <= 0xbfu8) || text@[r - 1] < 0x80u8,
        // What ends a sentence or a clause stays.
        !(kind is Emoji) && r > caret ==> text@[r - 1] != b'.' && text@[r - 1] != b':',
{
    if floor_of(text.len(), caret, mentions).is_none() {
        return caret;
    }
    let emoji = matches!(kind, Completes::Emoji);
    let ceiling = ceiling_of(text.len(), caret, mentions);
    let mut end = caret;
    while end < ceiling && (if emoji {
        code(text[end])
    } else {
        !breaks(text[end])
    })
        invariant
            caret <= end <= ceiling <= text@.len(),
            emoji == (kind is Emoji),
            forall|at: int| caret <= at < ceiling ==> !spec_mention_starts(mentions@, at),
            forall|i: int| caret <= i < end ==> #[trigger] spec_goes_on(text@, mentions@, emoji, i),
            spec_reach(text@, mentions@, emoji, end as int) == spec_reach(
                text@,
                mentions@,
                emoji,
                caret as int,
            ),
        decreases ceiling - end,
    {
        assert(spec_goes_on(text@, mentions@, emoji, end as int));
        end += 1;
    }
    let ghost reach = end as int;
    proof {
        assert(!spec_goes_on(text@, mentions@, emoji, reach));
        assert forall|i: int| caret <= i < reach implies !spec_space(#[trigger] text@[i])
            && text@[i] != b'(' && text@[i] != b')' && text@[i] != b',' && (emoji ==> text@[i]
            < 0x80u8) by {
            assert(spec_goes_on(text@, mentions@, emoji, i));
        }
        assert forall|i: int| 0 <= i < mentions@.len() implies (#[trigger] mentions@[i]).end
            <= caret || ceiling <= mentions@[i].start by {
            assert(spec_mention_starts(mentions@, mentions@[i].start as int));
        }
    }
    if emoji && end < ceiling && text[end] == b':' {
        return end + 1;
    }
    while end > caret && joins(text[end - 1])
        invariant
            caret <= end <= reach <= ceiling <= text@.len(),
            end == reach || spec_joins(text@[end as int]),
            spec_before_joints(text@, caret as int, end as int) == spec_before_joints(
                text@,
                caret as int,
                reach,
            ),
        decreases end - caret,
    {
        end -= 1;
    }
    end
}

/// The first row from `from` on that has a cell.
fn row_from(rows: &[usize], from: usize) -> (r: Option<usize>)
    requires
        from <= rows@.len(),
    ensures
        match r {
            Some(row) => spec_row_from(rows@, from as int) == Some(row as int),
            None => spec_row_from(rows@, from as int) is None,
        },
{
    let mut row = from;
    while row < rows.len()
        invariant
            row <= rows@.len(),
            spec_row_from(rows@, row as int) == spec_row_from(rows@, from as int),
        decreases rows.len() - row,
    {
        if rows[row] > 0 {
            return Some(row);
        }
        row += 1;
    }
    None
}

/// The last row before `upto` that has a cell.
fn row_before(rows: &[usize], upto: usize) -> (r: Option<usize>)
    requires
        upto <= rows@.len(),
    ensures
        match r {
            Some(row) => spec_row_before(rows@, upto as int) == Some(row as int),
            None => spec_row_before(rows@, upto as int) is None,
        },
{
    let mut row = upto;
    while row > 0
        invariant
            row <= rows@.len(),
            spec_row_before(rows@, row as int) == spec_row_before(rows@, upto as int),
        decreases row,
    {
        row -= 1;
        if rows[row] > 0 {
            return Some(row);
        }
    }
    None
}

/// The cell of row `row` in column `column`, or the row's last where it is
/// shorter.
fn cell_near(rows: &[usize], row: usize, column: usize) -> (r: GridPlace)
    requires
        row < rows@.len(),
        rows@[row as int] > 0,
    ensures
        r == spec_cell_near(rows@, row as int, column),
{
    if column < rows[row] {
        GridPlace { row, column }
    } else {
        GridPlace { row, column: rows[row] - 1 }
    }
}

/// Says which cell of the emoji grid is selected after a step. `rows` holds
/// how many cells each row has, from the top; a row without a cell is passed
/// over and never landed on.
///
/// - CM-8: `Left` and `Right` go through the cells in reading order: to the
///   cell beside, and from a row's end to the nearest cell of the row before
///   or after. At the grid's first and last cell they stay.
/// - CM-9: `Up` and `Down` go to the nearest row that has a cell, to the same
///   column, or to the row's last cell where it is shorter. With no such row
///   they stay.
/// - CM-8 and CM-9: a place that is no cell of the grid counts as before the
///   first cell, so every step goes to that; a grid without a cell answers
///   row 0, column 0.
/// - CM-13: no precondition and no panic.
pub fn grid_move(rows: &[usize], at: GridPlace, step: GridStep) -> (r: GridPlace)
    ensures
        r == spec_grid_move(rows@, at, step),
        // The answer is a cell whenever the grid has one.
        forall|k: int|
            0 <= k < rows@.len() && (#[trigger] rows@[k]) > 0 ==> r.row < rows@.len() && r.column
                < rows@[r.row as int],
        (forall|k: int| 0 <= k < rows@.len() ==> (#[trigger] rows@[k]) == 0) ==> r.row == 0
            && r.column == 0,
        // From a place that is no cell: the first cell.
        !(at.row < rows@.len() && at.column < rows@[at.row as int]) ==> r.column == 0 && forall|
            k: int,
        |
            0 <= k < r.row && k < rows@.len() ==> (#[trigger] rows@[k]) == 0,
        // CM-8 and CM-9. From a cell: `r` stays only where no row with a cell
        // lies that way, and else goes to the nearest one that has.
        at.row < rows@.len() && at.column < rows@[at.row as int] ==> match step {
            GridStep::Left => if at.column > 0 {
                r.row == at.row && r.column == at.column - 1
            } else {
                &&& forall|k: int| r.row < k < at.row ==> (#[trigger] rows@[k]) == 0
                &&& r.row < at.row && r.column == rows@[r.row as int] - 1 || r == at && forall|
                    k: int,
                |
                    0 <= k < at.row ==> (#[trigger] rows@[k]) == 0
            },
            GridStep::Right => if at.column + 1 < rows@[at.row as int] {
                r.row == at.row && r.column == at.column + 1
            } else {
                &&& forall|k: int| at.row < k < r.row ==> (#[trigger] rows@[k]) == 0
                &&& r.row > at.row && r.column == 0 || r == at && forall|k: int|
                    at.row < k < rows@.len() ==> (#[trigger] rows@[k]) == 0
            },
            GridStep::Up => {
                &&& forall|k: int| r.row < k < at.row ==> (#[trigger] rows@[k]) == 0
                &&& r.row < at.row && (r.column == at.column || r.column < at.column && r.column
                    == rows@[r.row as int] - 1) || r == at && forall|k: int|
                    0 <= k < at.row ==> (#[trigger] rows@[k]) == 0
            },
            GridStep::Down => {
                &&& forall|k: int| at.row < k < r.row ==> (#[trigger] rows@[k]) == 0
                &&& r.row > at.row && (r.column == at.column || r.column < at.column && r.column
                    == rows@[r.row as int] - 1) || r == at && forall|k: int|
                    at.row < k < rows@.len() ==> (#[trigger] rows@[k]) == 0
            },
        },
{
    proof {
        lemma_row_from(rows@, 0);
        if at.row < rows@.len() {
            lemma_row_from(rows@, at.row + 1);
            lemma_row_before(rows@, at.row as int);
        }
    }
    if at.row >= rows.len() || at.column >= rows[at.row] {
        return GridPlace { row: row_from(rows, 0).unwrap_or(0), column: 0 };
    }
    match step {
        GridStep::Left => if at.column > 0 {
            GridPlace { row: at.row, column: at.column - 1 }
        } else if let Some(row) = row_before(rows, at.row) {
            GridPlace { row, column: rows[row] - 1 }
        } else {
            at
        },
        GridStep::Right => if at.column + 1 < rows[at.row] {
            GridPlace { row: at.row, column: at.column + 1 }
        } else if let Some(row) = row_from(rows, at.row + 1) {
            GridPlace { row, column: 0 }
        } else {
            at
        },
        GridStep::Up => if let Some(row) = row_before(rows, at.row) {
            cell_near(rows, row, at.column)
        } else {
            at
        },
        GridStep::Down => if let Some(row) = row_from(rows, at.row + 1) {
            cell_near(rows, row, at.column)
        } else {
            at
        },
    }
}

/// Decides what becomes of a context's stored draft once it was looked for.
/// `typed` says that the draft was changed since it was asked for, and
/// `found` that one is stored.
///
/// CM-10: it is shown exactly when one was found and nothing was typed. CM-13:
/// no precondition and no panic.
pub fn load_step(typed: bool, found: bool) -> (r: LoadStep)
    ensures
        r == spec_load_step(typed, found),
        // CM-10. What was typed stands.
        r is Show <==> found && !typed,
{
    if found && !typed {
        LoadStep::Show
    } else {
        LoadStep::Keep
    }
}

/// Decides what is done to a context's stored draft.
///
/// `settled` says that what the composer holds is the draft: the stored one
/// was looked for and the answer has come, or the user changed the composer's
/// before it came, and what was typed stands (CM-10). `empty` says that the
/// draft holds neither text nor a reply target, `stored` that a draft is or may
/// be stored, and `stored_same` that it is known to be this one.
/// `urgent` says that writing cannot wait: the window closes, or the draft
/// has not changed for long enough.
///
/// CM-11: nothing while the draft is not settled, and nothing when it is
/// stored already. An emptied draft takes a stored one away at once, urgent or not.
/// Any other is written, now when `urgent` and later when not. CM-13: no
/// precondition and no panic.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "each flag is one fact of the draft or of what is stored"
)]
pub fn store_step(settled: bool, empty: bool, stored_same: bool, stored: bool, urgent: bool) -> (r:
    StoreStep)
    ensures
        r == spec_store_step(settled, empty, stored_same, stored, urgent),
        // CM-11. Each answer exactly when.
        r is Nothing <==> !settled || stored_same || empty && !stored,
        r is ClearNow <==> settled && !stored_same && empty && stored,
        r is WriteNow <==> settled && !stored_same && !empty && urgent,
        r is Later <==> settled && !stored_same && !empty && !urgent,
{
    if !settled || stored_same || empty && !stored {
        StoreStep::Nothing
    } else if empty {
        StoreStep::ClearNow
    } else if urgent {
        StoreStep::WriteNow
    } else {
        StoreStep::Later
    }
}

/// Decides what a changed draft does to another composer of its context.
/// `editing` says that an edit is open there, `composing` that an IME
/// composition is, and `same` that its text field shows the draft already.
///
/// CM-12: the draft that waits behind an edit becomes the changed one,
/// whatever the field shows; without an edit, a composer that shows the draft
/// is left, one with an open composition takes it once that ends, and any
/// other shows it now. CM-13: no precondition and no panic.
pub fn mirror_step(editing: bool, composing: bool, same: bool) -> (r: MirrorStep)
    ensures
        r == spec_mirror_step(editing, composing, same),
        // CM-12. Each answer exactly when.
        r is Held <==> editing,
        r is Leave <==> !editing && same,
        r is Wait <==> !editing && !same && composing,
        r is Write <==> !editing && !same && !composing,
{
    if editing {
        MirrorStep::Held
    } else if same {
        MirrorStep::Leave
    } else if composing {
        MirrorStep::Wait
    } else {
        MirrorStep::Write
    }
}

/// CM-3. The nearest open sign is one, and none lies between it and `upto`.
proof fn lemma_nearest(text: Seq<u8>, caret: int, mentions: Seq<Mention>, editing: bool, upto: int)
    ensures
        match spec_nearest(text, caret, mentions, editing, upto) {
            Some(at) => {
                &&& 0 <= at < upto
                &&& spec_opens(text, caret, mentions, editing, at) is Some
                &&& forall|i: int|
                    at < i < upto ==> (#[trigger] spec_opens(
                        text,
                        caret,
                        mentions,
                        editing,
                        i,
                    )) is None
            },
            None => forall|i: int|
                0 <= i < upto ==> (#[trigger] spec_opens(
                    text,
                    caret,
                    mentions,
                    editing,
                    i,
                )) is None,
        },
    decreases upto,
{
    if upto > 0 {
        lemma_nearest(text, caret, mentions, editing, upto - 1);
    }
}

/// CM-4. The word that ends at `at` holds no white space and no mention's
/// end, and starts behind one or at the draft's start.
proof fn lemma_word_start(text: Seq<u8>, mentions: Seq<Mention>, at: int)
    requires
        0 <= at,
    ensures
        ({
            let start = spec_word_start(text, mentions, at);
            &&& 0 <= start <= at
            &&& forall|i: int| start <= i < at ==> !spec_space(#[trigger] text[i])
            &&& forall|i: int| start < i <= at ==> !(#[trigger] spec_mention_ends(mentions, i))
            &&& start == 0 || spec_space(text[start - 1]) || spec_mention_ends(mentions, start)
        }),
    decreases at,
{
    if !(at <= 0 || spec_space(text[at - 1]) || spec_mention_ends(mentions, at)) {
        lemma_word_start(text, mentions, at - 1);
    }
}

/// CM-4. Only marks are passed, and what is left does not start with one.
proof fn lemma_past_marks(text: Seq<u8>, from: int, caret: int)
    requires
        0 <= from <= caret,
    ensures
        ({
            let word = spec_past_marks(text, from, caret);
            &&& from <= word <= caret
            &&& forall|i: int|
                from <= i < word ==> spec_leads(#[trigger] text[i]) && text[i] < 0x80u8
            &&& word < caret ==> !(spec_leads(text[word]) && text[word] < 0x80u8)
        }),
    decreases caret - from,
{
    if from < caret && spec_leads(text[from]) && text[from] < 0x80u8 {
        lemma_past_marks(text, from + 1, caret);
    }
}

/// CM-2. What `spec_codes` tells byte by byte.
proof fn lemma_codes(text: Seq<u8>, from: int, caret: int)
    ensures
        spec_codes(text, from, caret) <==> forall|i: int|
            from <= i < caret ==> spec_code(#[trigger] text[i]),
    decreases caret - from,
{
    if from < caret {
        lemma_codes(text, from + 1, caret);
    }
}

/// CM-1 and CM-2. In the word and not before the last mention's end, a sign
/// opens exactly when the walk says so.
proof fn lemma_sign(
    text: Seq<u8>,
    caret: int,
    mentions: Seq<Mention>,
    floor: int,
    editing: bool,
    at: int,
)
    requires
        spec_fits(text.len() as int, caret, mentions),
        spec_floor(caret, mentions, floor),
        floor <= at < caret,
        forall|i: int| at <= i < caret ==> !spec_space(#[trigger] text[i]),
    ensures
        spec_opens(text, caret, mentions, editing, at) == spec_sign(
            text,
            caret,
            floor,
            editing,
            at,
        ),
{
    lemma_codes(text, at + 1, caret);
}

/// CM-3 and CM-4. The walk from `at` back finds the nearest open sign, or the
/// word's start.
proof fn lemma_walk_from(
    text: Seq<u8>,
    caret: int,
    mentions: Seq<Mention>,
    floor: int,
    editing: bool,
    asked: bool,
    at: int,
)
    requires
        spec_fits(text.len() as int, caret, mentions),
        spec_floor(caret, mentions, floor),
        floor <= at <= caret,
        forall|i: int| at <= i < caret ==> !spec_space(#[trigger] text[i]),
    ensures
        spec_walk(text, caret, floor, editing, asked, at) == match spec_nearest(
            text,
            caret,
            mentions,
            editing,
            at,
        ) {
            Some(sign) => Some(
                Trigger {
                    kind: spec_opens(text, caret, mentions, editing, sign)->0,
                    start: sign as usize,
                    query: (sign + 1) as usize,
                },
            ),
            None => spec_word(text, caret, asked, spec_word_start(text, mentions, at)),
        },
    decreases at,
{
    if at <= 0 || at <= floor || spec_space(text[at - 1]) {
        lemma_nearest(text, caret, mentions, editing, at);
    } else {
        lemma_sign(text, caret, mentions, floor, editing, at - 1);
        if spec_sign(text, caret, floor, editing, at - 1) is None {
            lemma_walk_from(text, caret, mentions, floor, editing, asked, at - 1);
        }
    }
}

/// CM-1 to CM-5. Where the caret and the mentions fit the draft, the walk from
/// the caret answers.
proof fn lemma_walk(
    text: Seq<u8>,
    caret: int,
    mentions: Seq<Mention>,
    floor: int,
    editing: bool,
    asked: bool,
)
    requires
        spec_fits(text.len() as int, caret, mentions),
        spec_floor(caret, mentions, floor),
    ensures
        spec_completion_at(text, caret, mentions, editing, asked) == spec_walk(
            text,
            caret,
            floor,
            editing,
            asked,
            caret,
        ),
{
    lemma_walk_from(text, caret, mentions, floor, editing, asked, caret);
}

/// CM-1 to CM-4. The same for every draft without mentions.
proof fn lemma_plain()
    ensures
        forall|text: Seq<u8>, caret: int, editing: bool, asked: bool| #[trigger]
            spec_completion_at(text, caret, Seq::empty(), editing, asked) == spec_plain(
                text,
                caret,
                editing,
                asked,
            ),
{
    assert forall|text: Seq<u8>, caret: int, editing: bool, asked: bool| #[trigger]
        spec_completion_at(text, caret, Seq::empty(), editing, asked) == spec_plain(
            text,
            caret,
            editing,
            asked,
        ) by {
        if 0 <= caret <= text.len() {
            lemma_walk(text, caret, Seq::empty(), 0, editing, asked);
        }
    }
}

/// CM-1 to CM-4. What an answer says of the bytes it replaces.
proof fn lemma_answer(text: Seq<u8>, caret: int, mentions: Seq<Mention>, editing: bool, asked: bool)
    requires
        text.len() <= usize::MAX,
    ensures
        spec_completion_at(text, caret, mentions, editing, asked) matches Some(t) ==> {
            &&& t.start < caret <= text.len() && caret - t.start <= 128
            &&& forall|i: int| t.start <= i < caret ==> !spec_space(#[trigger] text[i])
            &&& forall|i: int|
                0 <= i < mentions.len() ==> (#[trigger] mentions[i]).end <= t.start || caret
                    <= mentions[i].start
            &&& t.query != t.start ==> t.query == t.start + 1 && spec_completes(
                text,
                caret,
                editing,
                t.start as int,
            ) == Some(t.kind)
            &&& t.query == t.start ==> asked && t.kind is People
        },
{
    if spec_fits(text.len() as int, caret, mentions) {
        lemma_nearest(text, caret, mentions, editing, caret);
        if spec_nearest(text, caret, mentions, editing, caret) is None {
            let start = spec_word_start(text, mentions, caret);
            lemma_word_start(text, mentions, caret);
            lemma_past_marks(text, start, caret);
            assert forall|i: int| 0 <= i < mentions.len() implies (#[trigger] mentions[i]).end
                <= start || caret <= mentions[i].start by {
                assert(spec_mention_ends(mentions, mentions[i].end as int));
            }
        }
    }
}

/// CM-14. The word ends no further back than where it is looked at from, and
/// not past the draft's end.
proof fn lemma_reach(text: Seq<u8>, mentions: Seq<Mention>, code: bool, from: int)
    requires
        0 <= from <= text.len(),
    ensures
        from <= spec_reach(text, mentions, code, from) <= text.len(),
    decreases text.len() - from,
{
    if spec_goes_on(text, mentions, code, from) {
        lemma_reach(text, mentions, code, from + 1);
    }
}

/// CM-14. A byte at `letter` that is not only a joint stays in the word.
proof fn lemma_before_joints(text: Seq<u8>, caret: int, upto: int, letter: int)
    requires
        0 <= caret <= letter < upto <= text.len(),
        !spec_joins(text[letter]),
    ensures
        letter < spec_before_joints(text, caret, upto) <= upto,
    decreases upto,
{
    if spec_joins(text[upto - 1]) {
        lemma_before_joints(text, caret, upto - 1, letter);
    }
}

/// CM-6. A step in terms of the entry beside.
proof fn lemma_menu_move(entries: int, selected: int)
    requires
        0 <= selected < entries,
    ensures
        spec_menu_move(entries, selected, MenuStep::Next) == if selected + 1 < entries {
            selected + 1
        } else {
            0
        },
        spec_menu_move(entries, selected, MenuStep::Previous) == if selected > 0 {
            selected - 1
        } else {
            entries - 1
        },
{
    if selected + 1 < entries {
        vstd::arithmetic::div_mod::lemma_small_mod((selected + 1) as nat, entries as nat);
    } else {
        vstd::arithmetic::div_mod::lemma_mod_self_0(entries);
    }
    if selected > 0 {
        vstd::arithmetic::div_mod::lemma_mod_add_multiples_vanish(selected - 1, entries);
        vstd::arithmetic::div_mod::lemma_small_mod((selected - 1) as nat, entries as nat);
    } else {
        vstd::arithmetic::div_mod::lemma_small_mod((entries - 1) as nat, entries as nat);
    }
}

/// CM-8 and CM-9. The first row from `from` on with a cell has one, and those
/// passed over have none.
proof fn lemma_row_from(rows: Seq<usize>, from: int)
    requires
        0 <= from,
    ensures
        match spec_row_from(rows, from) {
            Some(row) => {
                &&& from <= row < rows.len() && rows[row] > 0
                &&& forall|k: int| from <= k < row ==> (#[trigger] rows[k]) == 0
            },
            None => forall|k: int| from <= k < rows.len() ==> (#[trigger] rows[k]) == 0,
        },
    decreases rows.len() - from,
{
    if from < rows.len() && rows[from] == 0 {
        lemma_row_from(rows, from + 1);
    }
}

/// CM-8 and CM-9. The last row before `upto` with a cell has one, and those
/// passed over have none.
proof fn lemma_row_before(rows: Seq<usize>, upto: int)
    requires
        0 <= upto <= rows.len(),
    ensures
        match spec_row_before(rows, upto) {
            Some(row) => {
                &&& 0 <= row < upto && rows[row] > 0
                &&& forall|k: int| row < k < upto ==> (#[trigger] rows[k]) == 0
            },
            None => forall|k: int| 0 <= k < upto ==> (#[trigger] rows[k]) == 0,
        },
    decreases upto,
{
    if upto > 0 && rows[upto - 1] == 0 {
        lemma_row_before(rows, upto - 1);
    }
}

/// CM-8. More rows have no fewer cells, and rows without a cell add none.
proof fn lemma_cells(rows: Seq<usize>, from: int, upto: int)
    requires
        0 <= from <= upto <= rows.len(),
    ensures
        0 <= spec_cells(rows, from) <= spec_cells(rows, upto),
        (forall|k: int| from <= k < upto ==> (#[trigger] rows[k]) == 0) ==> spec_cells(rows, from)
            == spec_cells(rows, upto),
    decreases upto,
{
    if from < upto {
        lemma_cells(rows, from, upto - 1);
    } else if upto > 0 {
        lemma_cells(rows, from - 1, upto - 1);
    }
}

/// What opens by itself in a new message without mentions, for the values
/// below.
pub open spec fn spec_typed(text: Seq<u8>, caret: int) -> Option<Trigger> {
    spec_completion_at(text, caret, Seq::empty(), false, false)
}

/// What `tab` completes in a new message without mentions, for the values
/// below.
pub open spec fn spec_tabbed(text: Seq<u8>, caret: int) -> Option<Trigger> {
    spec_completion_at(text, caret, Seq::empty(), false, true)
}

/// CM-1 and CM-3, in values: where a sign opens and where it does not.
pub proof fn lemma_cm1_in_values()
    ensures
// `hi @ca`: behind the sign, right after it, at it and before it.

        ({
            let text = seq![b'h', b'i', b' ', b'@', b'c', b'a'];
            &&& spec_typed(text, 6) == Some(Trigger { kind: Completes::People, start: 3, query: 4 })
            &&& spec_typed(text, 4) == Some(Trigger { kind: Completes::People, start: 3, query: 4 })
            &&& spec_typed(text, 3) is None
            &&& spec_typed(text, 2) is None
            &&& spec_typed(text, 0) is None
        }),
        // `@ca x`: in the word, whatever follows the caret, and behind it.
        ({
            let text = seq![b'@', b'c', b'a', b' ', b'x'];
            &&& spec_typed(text, 3) == Some(Trigger { kind: Completes::People, start: 0, query: 1 })
            &&& spec_typed(text, 4) is None
            &&& spec_typed(text, 5) is None
        }),
        // `name@host`: the sign does not start the word.
        spec_typed(seq![b'n', b'a', b'm', b'e', b'@', b'h', b'o', b's', b't'], 9) is None,
        // `(@ca` and `*#ro`, and a character outside ASCII before the sign.
        spec_typed(seq![b'(', b'@', b'c', b'a'], 4) == Some(
            Trigger { kind: Completes::People, start: 1, query: 2 },
        ),
        spec_typed(seq![b'*', b'#', b'r', b'o'], 4) == Some(
            Trigger { kind: Completes::Rooms, start: 1, query: 2 },
        ),
        spec_typed(seq![0xe3u8, 0x81u8, 0x82u8, b'@', b'c'], 5) == Some(
            Trigger { kind: Completes::People, start: 3, query: 4 },
        ),
        // `#a(@b`: the sign nearest the caret, and with the caret before it
        // the other one.
        ({
            let text = seq![b'#', b'a', b'(', b'@', b'b'];
            &&& spec_typed(text, 5) == Some(Trigger { kind: Completes::People, start: 3, query: 4 })
            &&& spec_typed(text, 3) == Some(Trigger { kind: Completes::Rooms, start: 0, query: 1 })
        }),
{
    lemma_plain();
    assert(spec_plain(seq![b'h', b'i', b' ', b'@', b'c', b'a'], 6, false, false) == Some(
        Trigger { kind: Completes::People, start: 3, query: 4 },
    )) by (compute);
    assert(spec_plain(seq![b'h', b'i', b' ', b'@', b'c', b'a'], 4, false, false) == Some(
        Trigger { kind: Completes::People, start: 3, query: 4 },
    )) by (compute);
    assert(spec_plain(seq![b'h', b'i', b' ', b'@', b'c', b'a'], 3, false, false) is None)
        by (compute);
    assert(spec_plain(seq![b'h', b'i', b' ', b'@', b'c', b'a'], 2, false, false) is None)
        by (compute);
    assert(spec_plain(seq![b'h', b'i', b' ', b'@', b'c', b'a'], 0, false, false) is None)
        by (compute);
    assert(spec_plain(seq![b'@', b'c', b'a', b' ', b'x'], 3, false, false) == Some(
        Trigger { kind: Completes::People, start: 0, query: 1 },
    )) by (compute);
    assert(spec_plain(seq![b'@', b'c', b'a', b' ', b'x'], 4, false, false) is None) by (compute);
    assert(spec_plain(seq![b'@', b'c', b'a', b' ', b'x'], 5, false, false) is None) by (compute);
    assert(spec_plain(
        seq![b'n', b'a', b'm', b'e', b'@', b'h', b'o', b's', b't'],
        9,
        false,
        false,
    ) is None) by (compute);
    assert(spec_plain(seq![b'(', b'@', b'c', b'a'], 4, false, false) == Some(
        Trigger { kind: Completes::People, start: 1, query: 2 },
    )) by (compute);
    assert(spec_plain(seq![b'*', b'#', b'r', b'o'], 4, false, false) == Some(
        Trigger { kind: Completes::Rooms, start: 1, query: 2 },
    )) by (compute);
    assert(spec_plain(seq![0xe3u8, 0x81u8, 0x82u8, b'@', b'c'], 5, false, false) == Some(
        Trigger { kind: Completes::People, start: 3, query: 4 },
    )) by (compute);
    assert(spec_plain(seq![b'#', b'a', b'(', b'@', b'b'], 5, false, false) == Some(
        Trigger { kind: Completes::People, start: 3, query: 4 },
    )) by (compute);
    assert(spec_plain(seq![b'#', b'a', b'(', b'@', b'b'], 3, false, false) == Some(
        Trigger { kind: Completes::Rooms, start: 0, query: 1 },
    )) by (compute);
}

/// CM-1, in values: behind which bytes a word starts, each by its code. In a
/// draft of any byte, an `@` and a `c`, the `@` opens behind these and behind
/// no other; and behind a backtick, a comma and a letter nothing does.
pub proof fn lemma_cm1_what_a_word_starts_behind(lead: u8)
    ensures
        spec_typed(seq![lead, b'@', b'c'], 3) == Some(
            Trigger { kind: Completes::People, start: 1, query: 2 },
        ) <==> (lead == 0x20u8 || lead == 0x09u8 || lead == 0x0au8 || lead == 0x0du8 || lead
            == 0x22u8 || lead == 0x27u8 || lead == 0x28u8 || lead == 0x2au8 || lead == 0x3cu8
            || lead == 0x3eu8 || lead == 0x5bu8 || lead == 0x5fu8 || lead == 0x7bu8 || lead
            == 0x7cu8 || lead == 0x7eu8 || lead >= 0x80u8),
        lead == 0x60u8 || lead == 0x2cu8 || lead == 0x61u8 ==> spec_typed(
            seq![lead, b'@', b'c'],
            3,
        ) is None,
{
    lemma_plain();
    reveal_with_fuel(spec_walk, 4);
}

/// CM-1 and CM-4. A word is completed up to 128 bytes, its sign counted, and
/// a longer one is not, neither by its sign nor as a name.
pub proof fn lemma_cm1_a_word_of_128_bytes_is_the_longest(text: Seq<u8>)
    requires
        text.len() >= 1,
        text[0] == b'@' || text[0] == b'a',
        forall|i: int| 1 <= i < text.len() ==> (#[trigger] text[i]) == b'a',
    ensures
        text[0] == b'a' && text.len() <= 128 ==> spec_tabbed(text, text.len() as int) == Some(
            Trigger { kind: Completes::People, start: 0, query: 0 },
        ),
        text[0] == b'@' && text.len() <= 128 ==> spec_typed(text, text.len() as int) == Some(
            Trigger { kind: Completes::People, start: 0, query: 1 },
        ),
        text.len() > 128 ==> spec_typed(text, text.len() as int) is None,
        text.len() > 128 ==> spec_tabbed(text, text.len() as int) is None,
{
    let caret = text.len() as int;
    let none = Seq::<Mention>::empty();
    lemma_nearest(text, caret, none, false, caret);
    lemma_word_start(text, none, caret);
    if caret <= 128 {
        assert(spec_opens(text, caret, none, false, 0) == spec_completes(text, caret, false, 0));
    }
}

/// CM-1 and CM-5, in values: a mention before the caret. `carol@ca`, with
/// `carol` a mention and without; the caret at the mention's end and inside
/// it; and mention lists that are not this draft's.
pub proof fn lemma_cm1_beside_a_mention()
    ensures
        ({
            let text = seq![b'c', b'a', b'r', b'o', b'l', b'@', b'c', b'a'];
            let carol = Mention { start: 0, end: 5 };
            &&& spec_completion_at(text, 8, seq![carol], false, false) == Some(
                Trigger { kind: Completes::People, start: 5, query: 6 },
            )
            &&& spec_typed(text, 8) is None
            &&& spec_completion_at(text, 5, seq![carol], false, true) is None
            &&& spec_completion_at(text, 3, seq![carol], false, true) is None
            &&& spec_tabbed(text, 3) == Some(
                Trigger { kind: Completes::People, start: 0, query: 0 },
            )
            // An empty mention, one past the end, two that share a byte, and
            // two out of order.
            &&& spec_completion_at(text, 8, seq![Mention { start: 2, end: 2 }], false, true) is None
            &&& spec_completion_at(text, 8, seq![Mention { start: 0, end: 9 }], false, true) is None
            &&& spec_completion_at(
                text,
                8,
                seq![carol, Mention { start: 4, end: 5 }],
                false,
                true,
            ) is None
            &&& spec_completion_at(
                text,
                8,
                seq![Mention { start: 3, end: 5 }, Mention { start: 0, end: 3 }],
                false,
                true,
            ) is None
            // The caret past the end.
            &&& spec_completion_at(text, 9, seq![carol], false, true) is None
        }),
        // `@ca`, the whole of it a mention: its own sign opens nothing.
        spec_completion_at(
            seq![b'@', b'c', b'a'],
            3,
            seq![Mention { start: 0, end: 3 }],
            false,
            true,
        ) is None,
{
    let text = seq![b'c', b'a', b'r', b'o', b'l', b'@', b'c', b'a'];
    let carol = Mention { start: 0, end: 5 };
    let one = seq![carol];
    lemma_plain();
    assert(one.len() == 1 && one[0] == carol);
    lemma_walk(text, 8, one, 5, false, false);
    assert(spec_walk(seq![b'c', b'a', b'r', b'o', b'l', b'@', b'c', b'a'], 8, 5, false, false, 8)
        == Some(Trigger { kind: Completes::People, start: 5, query: 6 })) by (compute);
    assert(spec_plain(
        seq![b'c', b'a', b'r', b'o', b'l', b'@', b'c', b'a'],
        8,
        false,
        false,
    ) is None) by (compute);
    lemma_walk(text, 5, one, 5, false, true);
    assert(spec_walk(
        seq![b'c', b'a', b'r', b'o', b'l', b'@', b'c', b'a'],
        5,
        5,
        false,
        true,
        5,
    ) is None) by (compute);
    assert(spec_plain(seq![b'c', b'a', b'r', b'o', b'l', b'@', b'c', b'a'], 3, false, true) == Some(
        Trigger { kind: Completes::People, start: 0, query: 0 },
    )) by (compute);
    let empty = seq![Mention { start: 2, end: 2 }];
    assert(empty[0].start == empty[0].end);
    let past = seq![Mention { start: 0, end: 9 }];
    assert(past[0].end == 9);
    let whole = seq![Mention { start: 0, end: 3 }];
    let sign = seq![b'@', b'c', b'a'];
    assert(sign.len() == 3 && whole.len() == 1 && whole[0].start == 0 && whole[0].end == 3);
    lemma_walk(sign, 3, whole, 3, false, true);
    assert(spec_walk(seq![b'@', b'c', b'a'], 3, 3, false, true, 3) is None) by (compute);
}

/// CM-2, in values: what each sign needs. `:)` and `10:30` stay text, `:`
/// waits for two bytes of a short code, and a slash is a command only where
/// the draft would be sent as one.
pub proof fn lemma_cm2_in_values()
    ensures
        spec_typed(seq![b':', b')'], 2) is None,
        spec_typed(seq![b':', b's', b')'], 3) is None,
        spec_typed(seq![b'1', b'0', b':', b'3', b'0'], 5) is None,
        spec_typed(seq![b':', b's'], 2) is None,
        spec_typed(seq![b':', b's', b'm'], 3) == Some(
            Trigger { kind: Completes::Emoji, start: 0, query: 1 },
        ),
        spec_typed(seq![b':', b'+', b'1'], 3) == Some(
            Trigger { kind: Completes::Emoji, start: 0, query: 1 },
        ),
        // `:-1` and `:-D`, `:+x`: only a digit follows a leading sign.
        spec_typed(seq![b':', b'-', b'1'], 3) == Some(
            Trigger { kind: Completes::Emoji, start: 0, query: 1 },
        ),
        spec_typed(seq![b':', b'-', b'D'], 3) is None,
        spec_typed(seq![b':', b'+', b'x'], 3) is None,
        // `:a_1`, `:AB`, `:10`, `:e-m` and `:zz`: every kind of byte of a code.
        spec_typed(seq![b':', b'a', b'_', b'1'], 4) is Some,
        spec_typed(seq![b':', b'A', b'B'], 3) is Some,
        spec_typed(seq![b':', b'1', b'0'], 3) is Some,
        spec_typed(seq![b':', b'e', b'-', b'm'], 4) is Some,
        spec_typed(seq![b':', b'z', b'z'], 3) is Some,
        spec_typed(seq![b':', b'a', b'.'], 3) is None,
        // One byte typed of three: the caret decides, not the text.
        spec_typed(seq![b':', b's', b'm'], 2) is None,
        // `@` and `#` need nothing behind them.
        spec_typed(seq![b'@'], 1) == Some(Trigger { kind: Completes::People, start: 0, query: 1 }),
        spec_typed(seq![b'#'], 1) == Some(Trigger { kind: Completes::Rooms, start: 0, query: 1 }),
        // `/me`, `/`, `/me x`, `//x` and ` /me`.
        spec_typed(seq![b'/', b'm', b'e'], 3) == Some(
            Trigger { kind: Completes::Command, start: 0, query: 1 },
        ),
        spec_typed(seq![b'/'], 1) == Some(Trigger { kind: Completes::Command, start: 0, query: 1 }),
        spec_typed(seq![b'/', b'm', b'e', b' ', b'x'], 5) is None,
        spec_typed(seq![b'/', b'/', b'x'], 3) is None,
        spec_typed(seq![b'/', b'/', b'x'], 1) is None,
        spec_typed(seq![b' ', b'/', b'm', b'e'], 4) is None,
        // The same `/me` in an edit.
        spec_completion_at(seq![b'/', b'm', b'e'], 3, Seq::empty(), true, false) is None,
{
    lemma_plain();
    assert(spec_plain(seq![b':', b')'], 2, false, false) is None) by (compute);
    assert(spec_plain(seq![b':', b's', b')'], 3, false, false) is None) by (compute);
    assert(spec_plain(seq![b'1', b'0', b':', b'3', b'0'], 5, false, false) is None) by (compute);
    assert(spec_plain(seq![b':', b's'], 2, false, false) is None) by (compute);
    assert(spec_plain(seq![b':', b's', b'm'], 3, false, false) == Some(
        Trigger { kind: Completes::Emoji, start: 0, query: 1 },
    )) by (compute);
    assert(spec_plain(seq![b':', b'+', b'1'], 3, false, false) == Some(
        Trigger { kind: Completes::Emoji, start: 0, query: 1 },
    )) by (compute);
    assert(spec_plain(seq![b':', b'-', b'1'], 3, false, false) == Some(
        Trigger { kind: Completes::Emoji, start: 0, query: 1 },
    )) by (compute);
    assert(spec_plain(seq![b':', b'-', b'D'], 3, false, false) is None) by (compute);
    assert(spec_plain(seq![b':', b'+', b'x'], 3, false, false) is None) by (compute);
    assert(spec_plain(seq![b':', b'a', b'_', b'1'], 4, false, false) is Some) by (compute);
    assert(spec_plain(seq![b':', b'A', b'B'], 3, false, false) is Some) by (compute);
    assert(spec_plain(seq![b':', b'1', b'0'], 3, false, false) is Some) by (compute);
    assert(spec_plain(seq![b':', b'e', b'-', b'm'], 4, false, false) is Some) by (compute);
    assert(spec_plain(seq![b':', b'z', b'z'], 3, false, false) is Some) by (compute);
    assert(spec_plain(seq![b':', b'a', b'.'], 3, false, false) is None) by (compute);
    assert(spec_plain(seq![b':', b's', b'm'], 2, false, false) is None) by (compute);
    assert(spec_plain(seq![b'@'], 1, false, false) == Some(
        Trigger { kind: Completes::People, start: 0, query: 1 },
    )) by (compute);
    assert(spec_plain(seq![b'#'], 1, false, false) == Some(
        Trigger { kind: Completes::Rooms, start: 0, query: 1 },
    )) by (compute);
    assert(spec_plain(seq![b'/', b'm', b'e'], 3, false, false) == Some(
        Trigger { kind: Completes::Command, start: 0, query: 1 },
    )) by (compute);
    assert(spec_plain(seq![b'/'], 1, false, false) == Some(
        Trigger { kind: Completes::Command, start: 0, query: 1 },
    )) by (compute);
    assert(spec_plain(seq![b'/', b'm', b'e', b' ', b'x'], 5, false, false) is None) by (compute);
    assert(spec_plain(seq![b'/', b'/', b'x'], 3, false, false) is None) by (compute);
    assert(spec_plain(seq![b'/', b'/', b'x'], 1, false, false) is None) by (compute);
    assert(spec_plain(seq![b' ', b'/', b'm', b'e'], 4, false, false) is None) by (compute);
    assert(spec_plain(seq![b'/', b'm', b'e'], 3, true, false) is None) by (compute);
}

/// CM-2. An edit differs from a new message in its commands alone: what opens
/// there is what opens in a new message, but for a command, which opens
/// nothing. And what completes a command is a draft that would be run as one
/// (SL-3), with the caret in the command's name.
pub proof fn lemma_cm2_an_edit_has_all_but_the_commands(
    text: Seq<u8>,
    caret: int,
    mentions: Seq<Mention>,
)
    ensures
        ({
            let new = spec_completion_at(text, caret, mentions, false, false);
            let edit = spec_completion_at(text, caret, mentions, true, false);
            &&& !(new matches Some(t) && t.kind is Command) ==> edit == new
            &&& (new matches Some(t) && t.kind is Command) ==> edit is None
            &&& (new matches Some(t) && t.kind is Command) ==> crate::composer::spec_is_command(
                text,
            )
            &&& (new matches Some(t) && t.kind is Command) ==> forall|end: int| #[trigger]
                crate::composer::spec_name_end(text, end) ==> caret <= end
        }),
{
    assert forall|i: int|
        #![trigger spec_opens(text, caret, mentions, true, i)]
        #![trigger spec_opens(text, caret, mentions, false, i)]
        spec_opens(text, caret, mentions, true, i) == if spec_opens(text, caret, mentions, false, i)
            == Some(Completes::Command) {
            None
        } else {
            spec_opens(text, caret, mentions, false, i)
        } by {}
    lemma_nearest(text, caret, mentions, false, caret);
    lemma_nearest(text, caret, mentions, true, caret);
    if spec_completion_at(text, caret, mentions, false, false) matches Some(t)
        && t.kind is Command {
        crate::composer::lemma_sl4_every_draft_is_one_of_three(text);
        assert forall|end: int| #[trigger] crate::composer::spec_name_end(text, end) implies caret
            <= end by {
            crate::composer::lemma_sl3_a_commands_name_ends_in_one_place(text, end, end, text[end]);
        }
    }
}

/// CM-3. A sign opens whatever else the word holds: with an `@` or a `#`
/// behind white space or at the draft's start, and neither white space nor a
/// mention from there to the caret, a menu opens, by that sign or by one
/// nearer the caret.
pub proof fn lemma_cm3_a_sign_that_starts_a_word_opens(
    text: Seq<u8>,
    caret: int,
    mentions: Seq<Mention>,
    editing: bool,
    asked: bool,
    at: int,
)
    requires
        crate::composer::spec_mentions_ok(text.len() as int, mentions),
        text.len() <= usize::MAX,
        0 <= at < caret <= text.len(),
        caret - at <= 128,
        text[at] == b'@' || text[at] == b'#',
        at == 0 || text[at - 1] == 0x20u8 || text[at - 1] == 0x0au8,
        forall|i: int|
            at <= i < caret ==> (#[trigger] text[i]) != 0x20u8 && text[i] != 0x09u8 && text[i]
                != 0x0au8 && text[i] != 0x0du8,
        forall|i: int|
            0 <= i < mentions.len() ==> (#[trigger] mentions[i]).end <= at || caret
                <= mentions[i].start,
    ensures
        spec_completion_at(text, caret, mentions, editing, asked) matches Some(t) && at <= t.start
            && t.query == t.start + 1,
{
    crate::composer::lemma_sl6_an_edit_leaves_a_mention_list(
        text.len() as int,
        mentions,
        crate::composer::DraftEdit { start: 0, end: 0, inserted: 0, mention: false },
    );
    assert(spec_opens(text, caret, mentions, editing, at) is Some);
    lemma_nearest(text, caret, mentions, editing, caret);
}

/// CM-4, in values: `tab` completes the word before the caret as a person's
/// name, sign or no sign in the middle of it, and nothing where there is no
/// word.
pub proof fn lemma_cm4_in_values()
    ensures
// `hi ca`, in the second word and in the first.

        ({
            let text = seq![b'h', b'i', b' ', b'c', b'a'];
            &&& spec_tabbed(text, 5) == Some(
                Trigger { kind: Completes::People, start: 3, query: 3 },
            )
            &&& spec_tabbed(text, 1) == Some(
                Trigger { kind: Completes::People, start: 0, query: 0 },
            )
            &&& spec_tabbed(text, 3) is None
            &&& spec_tabbed(text, 0) is None
        }),
        spec_tabbed(seq![b'n', b'a', b'm', b'e', b'@', b'h', b'o', b's', b't'], 9) == Some(
            Trigger { kind: Completes::People, start: 0, query: 0 },
        ),
        // `(*ca`: the bracket and the mark stay; and `(` alone is no word.
        spec_tabbed(seq![b'(', b'*', b'c', b'a'], 4) == Some(
            Trigger { kind: Completes::People, start: 2, query: 2 },
        ),
        spec_tabbed(seq![b'('], 1) is None,
        // `carolca` with `carol` a mention: the word starts behind it.
        spec_completion_at(
            seq![b'c', b'a', b'r', b'o', b'l', b'c', b'a'],
            7,
            seq![Mention { start: 0, end: 5 }],
            false,
            true,
        ) == Some(Trigger { kind: Completes::People, start: 5, query: 5 }),
{
    lemma_plain();
    assert(spec_plain(seq![b'h', b'i', b' ', b'c', b'a'], 5, false, true) == Some(
        Trigger { kind: Completes::People, start: 3, query: 3 },
    )) by (compute);
    assert(spec_plain(seq![b'h', b'i', b' ', b'c', b'a'], 1, false, true) == Some(
        Trigger { kind: Completes::People, start: 0, query: 0 },
    )) by (compute);
    assert(spec_plain(seq![b'h', b'i', b' ', b'c', b'a'], 3, false, true) is None) by (compute);
    assert(spec_plain(seq![b'h', b'i', b' ', b'c', b'a'], 0, false, true) is None) by (compute);
    assert(spec_plain(seq![b'n', b'a', b'm', b'e', b'@', b'h', b'o', b's', b't'], 9, false, true)
        == Some(Trigger { kind: Completes::People, start: 0, query: 0 })) by (compute);
    assert(spec_plain(seq![b'(', b'*', b'c', b'a'], 4, false, true) == Some(
        Trigger { kind: Completes::People, start: 2, query: 2 },
    )) by (compute);
    assert(spec_plain(seq![b'('], 1, false, true) is None) by (compute);
    let text = seq![b'c', b'a', b'r', b'o', b'l', b'c', b'a'];
    let one = seq![Mention { start: 0, end: 5 }];
    assert(text.len() == 7 && one.len() == 1 && one[0].start == 0 && one[0].end == 5);
    lemma_walk(text, 7, one, 5, false, true);
    assert(spec_walk(seq![b'c', b'a', b'r', b'o', b'l', b'c', b'a'], 7, 5, false, true, 7) == Some(
        Trigger { kind: Completes::People, start: 5, query: 5 },
    )) by (compute);
}

/// CM-4. Asking only adds: what opens by itself is what `tab` completes too,
/// and what `tab` adds is a person's name without a sign, a whole word: before
/// it stands the draft's start, white space, a mention, or a bracket, a
/// quotation mark or one of Markdown's marks, and it starts with none of these.
pub proof fn lemma_cm4_asking_only_adds(
    text: Seq<u8>,
    caret: int,
    mentions: Seq<Mention>,
    editing: bool,
)
    requires
        text.len() <= usize::MAX,
    ensures
        ({
            let typed = spec_completion_at(text, caret, mentions, editing, false);
            let tabbed = spec_completion_at(text, caret, mentions, editing, true);
            &&& typed is Some ==> tabbed == typed
            &&& typed is None ==> (tabbed matches Some(t) ==> {
                &&& t.kind is People && t.query == t.start
                &&& t.start == 0 || text[t.start - 1] == 0x20u8 || text[t.start - 1] == 0x09u8
                    || text[t.start - 1] == 0x0au8 || text[t.start - 1] == 0x0du8 || (spec_leads(
                    text[t.start - 1],
                ) && text[t.start - 1] < 0x80u8) || exists|i: int|
                    0 <= i < mentions.len() && (#[trigger] mentions[i]).end == t.start
                &&& text[t.start as int] >= 0x80u8 || !spec_leads(text[t.start as int])
            })
        }),
{
    if spec_fits(text.len() as int, caret, mentions) {
        lemma_word_start(text, mentions, caret);
        lemma_past_marks(text, spec_word_start(text, mentions, caret), caret);
    }
}

/// CM-5. A menu opens only over a mention list as
/// [`edit_mentions`](crate::composer::edit_mentions) takes it (SL-6).
pub proof fn lemma_cm5_only_over_a_mention_list(
    text: Seq<u8>,
    caret: int,
    mentions: Seq<Mention>,
    editing: bool,
    asked: bool,
)
    ensures
        !crate::composer::spec_mentions_ok(text.len() as int, mentions) ==> spec_completion_at(
            text,
            caret,
            mentions,
            editing,
            asked,
        ) is None,
{
    crate::composer::lemma_sl6_an_edit_leaves_a_mention_list(
        text.len() as int,
        mentions,
        crate::composer::DraftEdit { start: 0, end: 0, inserted: 0, mention: false },
    );
}

/// CM-6. A step and the opposite one lead back, and every step stays in the
/// menu; and in values, a menu of three and one of one entry.
pub proof fn lemma_cm6_a_step_and_back(entries: int, selected: int)
    requires
        0 <= selected < entries,
    ensures
        0 <= spec_menu_move(entries, selected, MenuStep::Next) < entries,
        0 <= spec_menu_move(entries, selected, MenuStep::Previous) < entries,
        spec_menu_move(
            entries,
            spec_menu_move(entries, selected, MenuStep::Next),
            MenuStep::Previous,
        ) == selected,
        spec_menu_move(
            entries,
            spec_menu_move(entries, selected, MenuStep::Previous),
            MenuStep::Next,
        ) == selected,
        spec_menu_move(3, 0, MenuStep::Next) == 1,
        spec_menu_move(3, 2, MenuStep::Next) == 0,
        spec_menu_move(3, 0, MenuStep::Previous) == 2,
        spec_menu_move(3, 7, MenuStep::Next) == 0,
        spec_menu_move(3, 7, MenuStep::Previous) == 2,
        spec_menu_move(1, 0, MenuStep::Next) == 0,
        spec_menu_move(1, 0, MenuStep::Previous) == 0,
{
    lemma_menu_move(entries, selected);
    lemma_menu_move(entries, spec_menu_move(entries, selected, MenuStep::Next));
    lemma_menu_move(entries, spec_menu_move(entries, selected, MenuStep::Previous));
}

/// CM-7, in values: `@ca` at the draft's end, before a space, before a line
/// feed, before a comma, a closing bracket and the `**` that ends bold text,
/// and before a letter and an opening bracket; and `--as` before `=`.
pub proof fn lemma_cm7_in_values()
    ensures
        spec_space_after(seq![b'@', b'c', b'a'], 3),
        !spec_space_after(seq![b'@', b'c', b'a', b' ', b'x'], 3),
        !spec_space_after(seq![b'@', b'c', b'a', 0x0au8], 3),
        !spec_space_after(seq![b'@', b'c', b'a', b','], 3),
        !spec_space_after(seq![b'(', b'@', b'c', b'a', b')'], 4),
        !spec_space_after(seq![b'*', b'*', b'@', b'c', b'a', b'*', b'*'], 5),
        spec_space_after(seq![b'@', b'c', b'a', b'x'], 3),
        spec_space_after(seq![b'@', b'c', b'a', b'('], 3),
        !spec_space_after(seq![b'-', b'-', b'a', b's', b'=', b'x'], 4),
{
}

/// CM-14, in values, with `|` for the caret: `@ca|r`, `@ca|r, x`, `(@ca|r)`,
/// `@ca|r. x`, `@ca|r.x y`, `@ca|r's`, `@ca| x`, and `@ca|` before a Japanese
/// letter and before `é`; `@ca|r` before a no-break space, `@c|a:hs.t x`, a
/// whole user ID, and `--a|s=x`, a flag before its value.
pub proof fn lemma_cm14_in_values()
    ensures
        spec_word_end(seq![b'@', b'c', b'a', b'r'], 3, seq![], Completes::People) == 4,
        spec_word_end(seq![b'@', b'c', b'a', b'r', b',', b' ', b'x'], 3, seq![], Completes::People)
            == 4,
        spec_word_end(seq![b'(', b'@', b'c', b'a', b'r', b')'], 4, seq![], Completes::Rooms) == 5,
        spec_word_end(seq![b'@', b'c', b'a', b'r', b'.', b' ', b'x'], 3, seq![], Completes::People)
            == 4,
        spec_word_end(
            seq![b'@', b'c', b'a', b'r', b'.', b'x', b' ', b'y'],
            3,
            seq![],
            Completes::People,
        ) == 6,
        spec_word_end(seq![b'@', b'c', b'a', b'r', b'\'', b's'], 3, seq![], Completes::People) == 4,
        spec_word_end(seq![b'@', b'c', b'a', b' ', b'x'], 3, seq![], Completes::People) == 3,
        spec_word_end(seq![b'@', b'c', b'a', 0xe3u8, 0x81u8, 0x95u8], 3, seq![], Completes::People)
            == 3,
        spec_word_end(seq![b'@', b'c', b'a', 0xc3u8, 0xa9u8], 3, seq![], Completes::People) == 5,
        spec_word_end(
            seq![b'@', b'c', b'a', b'r', 0xc2u8, 0xa0u8, b'x'],
            3,
            seq![],
            Completes::People,
        ) == 4,
        spec_word_end(
            seq![b'@', b'c', b'a', b':', b'h', b's', b'.', b't', b' ', b'x'],
            2,
            seq![],
            Completes::People,
        ) == 8,
        spec_word_end(seq![b'-', b'-', b'a', b's', b'=', b'x'], 3, seq![], Completes::Command) == 4,
{
    reveal_with_fuel(spec_reach, 8);
    reveal_with_fuel(spec_before_joints, 8);
}

/// CM-14, of a short code, in values: `:ta|da`, `:ta|da: x`, `:tada|: x`,
/// `:ta|da. x`, `:ta|da_ x`; and `:tada|:sm`, whose second colon closes the
/// first code.
pub proof fn lemma_cm14_of_a_short_code()
    ensures
        spec_word_end(seq![b':', b't', b'a', b'd', b'a'], 3, seq![], Completes::Emoji) == 5,
        spec_word_end(
            seq![b':', b't', b'a', b'd', b'a', b':', b' ', b'x'],
            3,
            seq![],
            Completes::Emoji,
        ) == 6,
        spec_word_end(
            seq![b':', b't', b'a', b'd', b'a', b':', b' ', b'x'],
            5,
            seq![],
            Completes::Emoji,
        ) == 6,
        spec_word_end(
            seq![b':', b't', b'a', b'd', b'a', b'.', b' ', b'x'],
            3,
            seq![],
            Completes::Emoji,
        ) == 5,
        spec_word_end(
            seq![b':', b't', b'a', b'd', b'a', b'_', b' ', b'x'],
            3,
            seq![],
            Completes::Emoji,
        ) == 5,
        spec_word_end(
            seq![b':', b't', b'a', b'd', b'a', b':', b's', b'm'],
            5,
            seq![],
            Completes::Emoji,
        ) == 6,
{
    reveal_with_fuel(spec_reach, 6);
    reveal_with_fuel(spec_before_joints, 6);
}

/// CM-14 beside a mention, in values: a word ends at `Bob`, a mention, in
/// `@caBob`, whatever is completed, and with the caret inside `Bob` it is the
/// caret.
pub proof fn lemma_cm14_beside_a_mention()
    ensures
        ({
            let text = seq![b'@', b'c', b'a', b'B', b'o', b'b'];
            let bob = seq![Mention { start: 3, end: 6 }];
            &&& spec_word_end(text, 2, bob, Completes::People) == 3
            &&& spec_word_end(text, 3, bob, Completes::People) == 3
            &&& spec_word_end(text, 4, bob, Completes::People) == 4
            &&& spec_word_end(text, 2, bob, Completes::Emoji) == 3
        }),
{
    let text = seq![b'@', b'c', b'a', b'B', b'o', b'b'];
    let bob = seq![Mention { start: 3, end: 6 }];
    assert(bob[0].start == 3);
    assert(spec_mention_starts(bob, 3));
    assert(!spec_mention_starts(bob, 2));
    reveal_with_fuel(spec_reach, 4);
    reveal_with_fuel(spec_before_joints, 4);
}

/// CM-14. A letter behind the caret goes with the word, whatever follows it.
pub proof fn lemma_cm14_a_letter_goes_with_its_word(
    text: Seq<u8>,
    caret: int,
    mentions: Seq<Mention>,
    kind: Completes,
)
    requires
        spec_fits(text.len() as int, caret, mentions),
        caret < text.len(),
        b'a' <= text[caret] <= b'z' || b'A' <= text[caret] <= b'Z',
        forall|i: int| 0 <= i < mentions.len() ==> (#[trigger] mentions[i]).start != caret,
    ensures
        spec_word_end(text, caret, mentions, kind) > caret,
{
    lemma_reach(text, mentions, kind is Emoji, caret + 1);
    let reach = spec_reach(text, mentions, kind is Emoji, caret + 1);
    assert(spec_goes_on(text, mentions, kind is Emoji, caret));
    lemma_before_joints(text, caret, reach, caret);
}

/// CM-8. `Left` and `Right` step through every cell in reading order: with
/// the cells numbered from the top, row by row, `Right` adds one and `Left`
/// takes one away, and at the last and the first cell nothing changes.
pub proof fn lemma_cm8_left_and_right_step_through_every_cell(rows: Seq<usize>, at: GridPlace)
    requires
        rows.len() <= usize::MAX,
        at.row < rows.len(),
        at.column < rows[at.row as int],
    ensures
        ({
            let right = spec_grid_move(rows, at, GridStep::Right);
            let left = spec_grid_move(rows, at, GridStep::Left);
            let number = spec_cells(rows, at.row as int) + at.column;
            let last = spec_cells(rows, rows.len() as int) - 1;
            &&& 0 <= number <= last
            &&& spec_cells(rows, right.row as int) + right.column == if number < last {
                number + 1
            } else {
                last
            }
            &&& spec_cells(rows, left.row as int) + left.column == if number > 0 {
                number - 1
            } else {
                0
            }
        }),
{
    let row = at.row as int;
    let len = rows.len() as int;
    lemma_cells(rows, row + 1, len);
    lemma_row_from(rows, row + 1);
    match spec_row_from(rows, row + 1) {
        Some(next) => {
            lemma_cells(rows, row + 1, next);
            lemma_cells(rows, next + 1, len);
        },
        None => {},
    }
    lemma_row_before(rows, row);
    match spec_row_before(rows, row) {
        Some(before) => {
            lemma_cells(rows, before, before);
            lemma_cells(rows, before + 1, row);
        },
        None => {
            lemma_cells(rows, 0, row);
        },
    }
}

/// CM-8 and CM-9, in values, on a grid of rows of four, two, no and four
/// cells; and from places that are no cell.
pub proof fn lemma_cm9_in_values()
    ensures
        ({
            let rows = seq![4usize, 2usize, 0usize, 4usize];
            let go = |row: usize, column: usize, step: GridStep|
                spec_grid_move(rows, GridPlace { row, column }, step);
            // Down into a shorter row, over the empty one, and at the end.
            &&& go(0, 3, GridStep::Down) == (GridPlace { row: 1, column: 1 })
            &&& go(0, 1, GridStep::Down) == (GridPlace { row: 1, column: 1 })
            &&& go(1, 1, GridStep::Down) == (GridPlace { row: 3, column: 1 })
            &&& go(3, 2, GridStep::Down) == (GridPlace {
                row: 3,
                column: 2,
            })
            // And up.
            &&& go(3, 3, GridStep::Up) == (GridPlace { row: 1, column: 1 })
            &&& go(1, 0, GridStep::Up) == (GridPlace { row: 0, column: 0 })
            &&& go(0, 2, GridStep::Up) == (GridPlace {
                row: 0,
                column: 2,
            })
            // Beside, round a row's end and at the grid's ends.
            &&& go(0, 0, GridStep::Right) == (GridPlace { row: 0, column: 1 })
            &&& go(1, 1, GridStep::Right) == (GridPlace { row: 3, column: 0 })
            &&& go(3, 0, GridStep::Left) == (GridPlace { row: 1, column: 1 })
            &&& go(0, 0, GridStep::Left) == (GridPlace { row: 0, column: 0 })
            &&& go(3, 3, GridStep::Right) == (GridPlace {
                row: 3,
                column: 3,
            })
            // Past a row's end, in the empty row and past the last row.
            &&& go(0, 4, GridStep::Left) == (GridPlace { row: 0, column: 0 })
            &&& go(2, 0, GridStep::Down) == (GridPlace { row: 0, column: 0 })
            &&& go(4, 0, GridStep::Up) == (GridPlace { row: 0, column: 0 })
        }),
        // The first cell is not in an empty row, and a grid may have none.
        spec_grid_move(seq![0usize, 3usize], GridPlace { row: 0, column: 0 }, GridStep::Left) == (
        GridPlace { row: 1, column: 0 }),
        spec_grid_move(seq![0usize, 0usize], GridPlace { row: 1, column: 5 }, GridStep::Down) == (
        GridPlace { row: 0, column: 0 }),
{
    reveal_with_fuel(spec_row_from, 5);
    reveal_with_fuel(spec_row_before, 5);
}

/// CM-10, in values: all four inputs.
pub proof fn lemma_cm10_in_values()
    ensures
        spec_load_step(false, true) is Show,
        spec_load_step(true, true) is Keep,
        spec_load_step(false, false) is Keep,
        spec_load_step(true, false) is Keep,
{
}

/// CM-11. Storing settles: once a step was carried out, what is stored is the
/// draft, or nothing for an empty one, and there is nothing more to do. An
/// emptied draft never waits, an urgent one never does, and urgency changes
/// when a draft is written and never whether.
pub proof fn lemma_cm11_storing_settles(
    settled: bool,
    empty: bool,
    stored_same: bool,
    stored: bool,
    urgent: bool,
)
    ensures
        spec_store_step(settled, empty, true, !empty, urgent) is Nothing,
        spec_store_step(settled, true, stored_same, false, urgent) is Nothing,
        spec_store_step(settled, true, stored_same, stored, false) == spec_store_step(
            settled,
            true,
            stored_same,
            stored,
            true,
        ),
        !(spec_store_step(settled, empty, stored_same, stored, true) is Later),
        spec_store_step(settled, empty, stored_same, stored, false) is Later <==> spec_store_step(
            settled,
            empty,
            stored_same,
            stored,
            true,
        ) is WriteNow,
        // A draft that was sent: it is emptied while one is stored.
        spec_store_step(true, true, false, true, false) is ClearNow,
        // A first draft, typed and then left alone.
        spec_store_step(true, false, false, false, false) is Later,
        spec_store_step(true, false, false, false, true) is WriteNow,
        // While the draft is not settled nothing is written or removed.
        spec_store_step(false, false, false, false, true) is Nothing,
        spec_store_step(false, true, false, true, true) is Nothing,
{
}

/// CM-12, in values: all eight inputs.
pub proof fn lemma_cm12_in_values()
    ensures
        spec_mirror_step(true, false, false) is Held,
        spec_mirror_step(true, false, true) is Held,
        spec_mirror_step(true, true, false) is Held,
        spec_mirror_step(true, true, true) is Held,
        spec_mirror_step(false, false, true) is Leave,
        spec_mirror_step(false, true, true) is Leave,
        spec_mirror_step(false, true, false) is Wait,
        spec_mirror_step(false, false, false) is Write,
{
}

} // verus!
