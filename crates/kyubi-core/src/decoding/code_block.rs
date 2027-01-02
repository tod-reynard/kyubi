// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Drawings in code blocks: which code block of a message is drawn, what
//! stands in its place and what is offered with it, what a press does, on which
//! ground a drawing stands, how large it is, and what a message reads as without
//! its markup.
//!
//! Component 161 of [verification.md](../../../../docs/verification.md),
//! "Received drawings", properties DS-8 to DS-13, for D932 and D933 of
//! [architecture.md](../../../../docs/architecture.md#decision-records). Such a
//! block is drawn by the rules of every received drawing ([`super::drawing`]),
//! from the text that is shown as its code. The shell asks:
//!
//! - [`draws_block`] of each code block of a formatted body, in their order,
//!   once. A block that gets no is code like any other, and nothing else here
//!   is asked about it.
//! - [`asks_by_itself`] whether the account is asked for a drawing that nobody
//!   pressed for, and [`asks_for_colours`] whether it is asked once more for one
//!   that is here, since the theme has other colours.
//! - [`block_shown`] what stands in the block's place, and what is offered.
//! - [`pressed`] what follows when the reader takes the offer, and [`key_press`]
//!   and [`pressed_by_key`] what follows the key, which is for all blocks of a
//!   message.
//! - [`on_white`] of every drawing that is shown, that of an image message too.
//! - [`drawing_place`] how large a drawing is in the timeline and how much of it
//!   is shown there, that of an image message too, and that one also before it is
//!   drawn, by the size its event declares.
//! - [`without_drawings`] of a message's `body` wherever it is a line of text:
//!   a notification, a list, a label.
use vstd::prelude::*;

#[cfg(verus_only)]
use vstd::arithmetic::div_mod::{
    lemma_div_multiples_vanish_quotient, lemma_div_pos_is_pos, lemma_fundamental_div_mod,
    lemma_mod_bound,
};

use super::drawing::opens_as_a_drawing;
#[cfg(verus_only)]
use super::drawing::{
    lemma_ds6_files_in_values, lemma_ds14_as_it_is_or_packed, spec_opens_as_a_drawing,
    spec_opens_at,
};
use crate::media_limits::MediaLimits;
#[cfg(verus_only)]
use crate::media_limits::{lemma_bl4_the_defaults_in_values, spec_default_limits};
#[cfg(verus_only)]
use crate::text_file::spec_folded;
use crate::text_file::{characters, folded};

verus! {

/// DS-8. The most code blocks of one message that are drawn: eight.
pub const MOST_DRAWN_BLOCKS: u32 = 8;

/// DS-13. The most logical pixels a drawing is wide in the timeline: 600.
pub const MOST_DRAWING_WIDTH: u32 = 600;

/// DS-13. The most logical pixels a drawing is high in the timeline: 400.
pub const MOST_DRAWING_HEIGHT: u32 = 400;

/// DS-13. The most logical pixels a drawing may be high, at a width of at most
/// [`MOST_DRAWING_WIDTH`], to be shown whole: 600. What is higher is cut.
pub const MOST_WHOLE_HEIGHT: u32 = 600;

/// DS-13. The most logical pixels that count of what a drawing's longer side is
/// said to have: 3840.
pub const MOST_OWN_SIDE: u32 = 3_840;

/// How far the drawing of a block is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BlockState {
    /// The account was not asked for it yet. A tile stands in the drawing's
    /// place.
    Unasked,
    /// The account was asked, by itself or by a press, and has not answered. The
    /// tile stands there still.
    Asked,
    /// It is here. After a change of the theme it stays so in the old colours,
    /// until it is here in the new ones ([`asks_for_colours`]).
    Ready,
    /// The media settings have it wait for a press.
    Held,
    /// It was asked for, and there is none: the file was refused, or it took too
    /// long. That kyubi had no process or no memory for it is no such end: the
    /// block is [`BlockState::Asked`] until there is one.
    Failed,
}

/// What is known of one block that [`draws_block`] said yes to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct BlockFacts {
    /// Whether some of the block is inside a spoiler that is masked now.
    pub masked: bool,
    /// How far its drawing is.
    pub state: BlockState,
    /// Whether the reader asked for the code in the drawing's place. False
    /// until a press says otherwise ([`Pressed::code_asked`]).
    pub code_asked: bool,
}

/// What stands in a block's place.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stands {
    /// The drawing, or the tile that stands for one that is waited for.
    Drawing,
    /// The code, as every code block is shown, and masked where it is in a
    /// masked spoiler.
    Code,
}

/// What is offered with a block.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Offer {
    /// Nothing.
    Nothing,
    /// "Show code", under a drawing or its tile.
    ShowCode,
    /// "Show drawing", under code whose drawing is here or waited for.
    ShowDrawing,
    /// To draw it, where it waits for a press.
    Draw,
    /// To try once more, where there is no drawing.
    DrawAgain,
}

/// A block as it is shown.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct BlockShown {
    /// What stands in its place.
    pub stands: Stands,
    /// What is offered with it.
    pub offer: Offer,
}

/// What a press leaves of one block.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Pressed {
    /// The block's [`BlockFacts::code_asked`] from now on.
    pub code_asked: bool,
    /// Whether the account is asked for the drawing, as the reader's own wish,
    /// for which no setting has it wait. The block is [`BlockState::Asked`]
    /// then.
    pub draws: bool,
}

/// What the key does for all blocks of a message together.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KeyPress {
    /// It takes every offer to show a drawing or to draw one that was held.
    Drawings,
    /// It takes every offer to show the code.
    Code,
    /// It takes every offer to try again.
    Again,
    /// There is nothing to do.
    Nothing,
}

/// DS-13. Where a drawing stands in the timeline, and how much of it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DrawingPlace {
    /// How wide the place is, in logical pixels.
    pub width: u32,
    /// How high it is, in logical pixels.
    pub height: u32,
    /// How many rows of the drawing's pixels, from the top, fill the place. All
    /// of them where nothing is cut.
    pub rows: u32,
}

/// DS-8. Whether a code block is drawn: its language is `svg`, its text is
/// small enough and begins as DS-6 has a drawing begin that is not packed, and
/// fewer than eight blocks before it are drawn.
pub closed spec fn spec_draws_block(
    language: Seq<char>,
    text: Seq<u8>,
    before: u32,
    limits: MediaLimits,
) -> bool {
    &&& spec_folded(language) == "svg"@
    &&& text.len() <= limits.spec_svg_bytes()
    &&& spec_opens_as_a_drawing(text)
    &&& before < MOST_DRAWN_BLOCKS
}

/// DS-9. What stands in a block's place and what is offered.
pub closed spec fn spec_block_shown(facts: BlockFacts) -> BlockShown {
    if facts.masked {
        BlockShown { stands: Stands::Code, offer: Offer::Nothing }
    } else {
        match facts.state {
            BlockState::Held => BlockShown { stands: Stands::Code, offer: Offer::Draw },
            BlockState::Failed => BlockShown { stands: Stands::Code, offer: Offer::DrawAgain },
            BlockState::Unasked | BlockState::Asked | BlockState::Ready => if facts.code_asked {
                BlockShown { stands: Stands::Code, offer: Offer::ShowDrawing }
            } else {
                BlockShown { stands: Stands::Drawing, offer: Offer::ShowCode }
            },
        }
    }
}

/// DS-9. Whether a drawing is asked for without a press.
pub closed spec fn spec_asks_by_itself(facts: BlockFacts) -> bool {
    !facts.masked && facts.state == BlockState::Unasked
}

/// DS-9. Whether a drawing that is here is asked for once more, in the colours
/// that the theme has now.
pub closed spec fn spec_asks_for_colours(facts: BlockFacts, asked_in_these: bool) -> bool {
    !facts.masked && facts.state == BlockState::Ready && !asked_in_these
}

/// DS-10. What taking the offer of a block leaves.
pub closed spec fn spec_pressed(facts: BlockFacts) -> Pressed {
    match spec_block_shown(facts).offer {
        Offer::Nothing => Pressed { code_asked: facts.code_asked, draws: false },
        Offer::ShowCode => Pressed { code_asked: true, draws: false },
        Offer::ShowDrawing => Pressed { code_asked: false, draws: false },
        Offer::Draw | Offer::DrawAgain => Pressed { code_asked: false, draws: true },
    }
}

/// DS-10. Which press of the key takes an offer.
pub closed spec fn spec_taken_by(offer: Offer) -> KeyPress {
    match offer {
        Offer::ShowDrawing | Offer::Draw => KeyPress::Drawings,
        Offer::ShowCode => KeyPress::Code,
        Offer::DrawAgain => KeyPress::Again,
        Offer::Nothing => KeyPress::Nothing,
    }
}

/// DS-10. Whether a press of the key takes the offer of any of the blocks.
pub closed spec fn spec_any_taken_by(blocks: Seq<BlockFacts>, press: KeyPress) -> bool {
    exists|i: int|
        0 <= i < blocks.len() && spec_taken_by(spec_block_shown(#[trigger] blocks[i]).offer)
            == press
}

/// DS-10. What the key does: the first of the three that takes any offer.
pub closed spec fn spec_key_press(blocks: Seq<BlockFacts>) -> KeyPress {
    if spec_any_taken_by(blocks, KeyPress::Drawings) {
        KeyPress::Drawings
    } else if spec_any_taken_by(blocks, KeyPress::Code) {
        KeyPress::Code
    } else if spec_any_taken_by(blocks, KeyPress::Again) {
        KeyPress::Again
    } else {
        KeyPress::Nothing
    }
}

/// DS-10. What a press of the key leaves of one block: what a press on its
/// offer does where the key takes that, and else what there was.
pub closed spec fn spec_pressed_by_key(facts: BlockFacts, press: KeyPress) -> Pressed {
    if spec_taken_by(spec_block_shown(facts).offer) == press {
        spec_pressed(facts)
    } else {
        Pressed { code_asked: facts.code_asked, draws: false }
    }
}

/// DS-10. A block after a press, for the lemmas: as [`Pressed`] has the shell
/// set it.
pub closed spec fn spec_after(facts: BlockFacts, pressed: Pressed) -> BlockFacts {
    BlockFacts {
        masked: facts.masked,
        state: if pressed.draws {
            BlockState::Asked
        } else {
            facts.state
        },
        code_asked: pressed.code_asked,
    }
}

/// DS-11. Whether a drawing stands on white.
pub closed spec fn spec_on_white(follows_theme: bool, dark: bool) -> bool {
    dark && !follows_theme
}

/// DS-13. A number of pixels, of which there is at least one.
pub closed spec fn spec_at_least_one(pixels: int) -> int {
    if pixels < 1 {
        1
    } else {
        pixels
    }
}

/// DS-13. The size a drawing of `w` by `h` pixels gives itself, whose longer
/// side is `own`: the shorter in proportion.
pub closed spec fn spec_own_size(w: int, h: int, own: int) -> (int, int) {
    if w >= h {
        (own, spec_at_least_one(own * h / w))
    } else {
        (spec_at_least_one(own * w / h), own)
    }
}

/// DS-13. That size, shrunk to a width of 600 where it is wider.
pub closed spec fn spec_narrowed(w: int, h: int, own: int) -> (int, int) {
    let size = spec_own_size(w, h, own);
    if size.0 <= MOST_DRAWING_WIDTH {
        size
    } else {
        (MOST_DRAWING_WIDTH as int, spec_at_least_one(MOST_DRAWING_WIDTH * h / w))
    }
}

/// DS-13. Where a drawing stands: whole as it is, whole and shrunk to the
/// greatest height, or the upper part of it at two thirds of its size.
pub closed spec fn spec_drawing_place(pixels: (u32, u32), own: u32) -> DrawingPlace {
    let w = spec_at_least_one(pixels.0 as int);
    let h = spec_at_least_one(pixels.1 as int);
    let own = if own > MOST_OWN_SIDE {
        MOST_OWN_SIDE as int
    } else {
        spec_at_least_one(own as int)
    };
    let size = spec_narrowed(w, h, own);
    if size.1 <= MOST_DRAWING_HEIGHT {
        DrawingPlace { width: size.0 as u32, height: size.1 as u32, rows: h as u32 }
    } else if size.1 <= MOST_WHOLE_HEIGHT {
        DrawingPlace {
            width: spec_at_least_one(MOST_DRAWING_HEIGHT * w / h) as u32,
            height: MOST_DRAWING_HEIGHT,
            rows: h as u32,
        }
    } else {
        DrawingPlace {
            width: spec_at_least_one(2 * size.0 / 3) as u32,
            height: MOST_DRAWING_HEIGHT,
            rows: spec_at_least_one(h * MOST_WHOLE_HEIGHT / size.1) as u32,
        }
    }
}

/// DS-13, in proportions and with no division: how large a place is that a
/// drawing of so many pixels gets, and how much of it is there.
pub closed spec fn spec_well_placed(pixels: (u32, u32), own: u32, r: DrawingPlace) -> bool {
    let w = if pixels.0 == 0 {
        1
    } else {
        pixels.0 as int
    };
    let h = if pixels.1 == 0 {
        1
    } else {
        pixels.1 as int
    };
    let longer = if own == 0 {
        1
    } else if own > 3840 {
        3840
    } else {
        own as int
    };
    // Higher than wide, over 600 by what it says, and where it is wider than 600
    // then, still over 600 high at that width.
    let cut = longer > 600 && w < h && (longer * w >= 601 * h ==> 600 * h >= 601 * w);
    let whole = r.rows == h;
    // All rows exactly where it is not cut. A single row can't be.
    &&& whole <==> h == 1
        || !cut
    // Never larger than it says, and whole no smaller than it has to be.
    &&& r.width <= longer && r.height <= longer
    &&& !cut ==> {
        ||| r.width == longer
        ||| r.height == longer
        ||| r.width == 600
        ||| r.height == 400
    }
    // Whole, it has its shape: one side is less than a pixel from what the other
    // asks for.
    &&& !cut ==> {
        ||| (r.height - 1) * w < r.width * h < (r.height + 1) * w
        ||| (r.width - 1) * h < r.height * w < (r.width + 1) * h
    }
    // Cut, it is as high as may be, and at most two thirds of its size, and the
    // rows that are shown have their shape: the width is less than a pixel over
    // what they ask for, and less than two under what one row more would.
    &&& cut ==> {
        &&& r.height == 400
        &&& 3 * r.width <= 2 * longer && 3 * r.width
            <= 1200
        // And no smaller than two thirds, and no more rows than 600 of its
        // height, by whether it is wider than 600 by what it says.
        &&& longer * w >= 601 * h ==> r.width == 400
        &&& longer * w < 601 * h ==> {
            &&& (3 * r.width + 5) * h > 2 * longer * w
            &&& r.rows > 1 ==> r.rows * longer <= 600 * h
            &&& 600 * h < (r.rows + 1) * longer
        }
        &&& r.rows > 1 ==> (r.width - 1) * r.rows < 400 * w
        &&& 400 * w < (r.width + 2) * (r.rows + 1)
    }
}

/// DS-12. The blank characters of a line: space, tab and carriage return.
pub closed spec fn spec_blank(c: char) -> bool {
    c == ' ' || c == '\t' || c == '\r'
}

/// DS-12. How many of `c` a text begins with.
pub closed spec fn spec_run(text: Seq<char>, c: char) -> nat
    decreases text.len(),
{
    if text.len() > 0 && text[0] == c {
        1 + spec_run(text.drop_first(), c)
    } else {
        0
    }
}

/// DS-12. The first line of a text, without its line break.
pub closed spec fn spec_line(text: Seq<char>) -> Seq<char>
    decreases text.len(),
{
    if text.len() == 0 || text[0] == '\n' {
        Seq::empty()
    } else {
        seq![text[0]] + spec_line(text.drop_first())
    }
}

/// DS-12. What a text holds before its first blank character.
pub closed spec fn spec_to_blank(text: Seq<char>) -> Seq<char>
    decreases text.len(),
{
    if text.len() == 0 || spec_blank(text[0]) {
        Seq::empty()
    } else {
        seq![text[0]] + spec_to_blank(text.drop_first())
    }
}

/// DS-12. The first word of a text, past the blank characters it begins with.
pub closed spec fn spec_first_word(text: Seq<char>) -> Seq<char>
    decreases text.len(),
{
    if text.len() > 0 && spec_blank(text[0]) {
        spec_first_word(text.drop_first())
    } else {
        spec_to_blank(text)
    }
}

/// DS-12. How many backticks a line begins with after at most three spaces.
/// None after more.
pub closed spec fn spec_ticks(line: Seq<char>) -> nat {
    let spaces = spec_run(line, ' ');
    if spaces <= 3 {
        spec_run(line.skip(spaces as int), '`')
    } else {
        0
    }
}

/// DS-12. What stands on a line behind those backticks.
pub closed spec fn spec_info(line: Seq<char>) -> Seq<char> {
    line.skip((spec_run(line, ' ') + spec_ticks(line)) as int)
}

/// DS-12. Whether a line opens a fence: at least three backticks, and none
/// behind them.
pub closed spec fn spec_opens(line: Seq<char>) -> bool {
    spec_ticks(line) >= 3 && !spec_info(line).contains('`')
}

/// DS-12. Whether the fence that a line opens is tagged `svg`.
pub closed spec fn spec_tagged_svg(line: Seq<char>) -> bool {
    spec_folded(spec_first_word(spec_info(line))) == "svg"@
}

/// DS-12. Whether a line closes a fence of so many backticks: at least as many,
/// and only blank characters behind them.
pub closed spec fn spec_closes(line: Seq<char>, ticks: nat) -> bool {
    &&& spec_ticks(line) >= ticks
    &&& forall|k: int| 0 <= k < spec_info(line).len() ==> spec_blank(#[trigger] spec_info(line)[k])
}

/// DS-12. How much of `text`, which is what follows the opening line of a fence
/// and so begins with a line break or is empty, belongs to the fence: up to the
/// end of the first line that closes it, or all.
pub closed spec fn spec_fenced(text: Seq<char>, ticks: nat) -> nat
    decreases text.len(),
{
    if text.len() == 0 {
        0
    } else {
        let line = spec_line(text.drop_first());
        let past = 1 + line.len();
        if spec_closes(line, ticks) || past >= text.len() {
            past
        } else {
            past + spec_fenced(text.skip(past as int), ticks)
        }
    }
}

/// DS-12. A text with one word in place of each fence tagged `svg`. Any other
/// fence is passed over whole, so that nothing in it opens one.
pub closed spec fn spec_without_drawings(text: Seq<char>) -> Seq<char>
    decreases text.len(),
    via spec_without_drawings_ends
{
    let line = spec_line(text);
    if spec_opens(line) {
        let end = (line.len() + spec_fenced(text.skip(line.len() as int), spec_ticks(line))) as int;
        let said = if spec_tagged_svg(line) {
            "Drawing"@
        } else {
            text.take(end)
        };
        said + spec_without_drawings(text.skip(end))
    } else if line.len() < text.len() {
        text.take(line.len() as int + 1) + spec_without_drawings(text.skip(line.len() as int + 1))
    } else {
        text
    }
}

/// DS-12, by places: from `from` to `to` stands a whole line of a text, without
/// its line break.
pub closed spec fn spec_line_at(text: Seq<char>, from: int, to: int) -> bool {
    &&& 0 <= from <= to <= text.len()
    &&& from > 0 ==> text[from - 1] == '\n'
    &&& to < text.len() ==> text[to] == '\n'
    &&& forall|k: int| from <= k < to ==> #[trigger] text[k] != '\n'
}

/// DS-12, by places: a line has `spaces` spaces, at most three, and then `ticks`
/// backticks, at least three, and none after them.
pub closed spec fn spec_fence_at(line: Seq<char>, spaces: int, ticks: int) -> bool {
    &&& 0 <= spaces <= 3 <= ticks
    &&& spaces + ticks <= line.len()
    &&& forall|k: int| 0 <= k < spaces ==> #[trigger] line[k] == ' '
    &&& forall|k: int| spaces <= k < spaces + ticks ==> #[trigger] line[k] == '`'
    &&& forall|k: int| spaces + ticks <= k < line.len() ==> #[trigger] line[k] != '`'
}

/// DS-12, by places: such a line has at `at` the letters s, v and g, each small
/// or capital, blank characters alone between the backticks and them, and behind
/// them a blank character or the end.
pub closed spec fn spec_svg_at(line: Seq<char>, spaces: int, ticks: int, at: int) -> bool {
    &&& spec_fence_at(line, spaces, ticks)
    &&& spaces + ticks <= at && at + 3 <= line.len()
    &&& forall|k: int|
        spaces + ticks <= k < at || k == at + 3 < line.len() ==> {
            ||| #[trigger] line[k] == ' '
            ||| line[k] == '\t'
            ||| line[k] == '\r'
        }
    &&& line[at] == 's' || line[at] == 'S'
    &&& line[at + 1] == 'v' || line[at + 1] == 'V'
    &&& line[at + 2] == 'g' || line[at + 2] == 'G'
}

/// DS-12, by places: a line opens a fence tagged `svg`.
pub closed spec fn spec_svg_line(line: Seq<char>) -> bool {
    exists|spaces: int, ticks: int, at: int| #[trigger] spec_svg_at(line, spaces, ticks, at)
}

/// DS-12, by places: a line closes a fence of `ticks` backticks.
pub closed spec fn spec_closing_line(line: Seq<char>, ticks: int) -> bool {
    exists|spaces: int, own: int|
        {
            &&& #[trigger] spec_fence_at(line, spaces, own)
            &&& own >= ticks
            &&& forall|k: int|
                spaces + own <= k < line.len() ==> {
                    ||| #[trigger] line[k] == ' '
                    ||| line[k] == '\t'
                    ||| line[k] == '\r'
                }
        }
}

/// Decides whether a code block of a message's formatted body is drawn.
/// `language` is the one its class names, `text` the bytes of the text that is
/// shown as its code, and `before` how many blocks before it in the message got
/// a yes here, whether they are masked or not.
///
/// - DS-8: exactly when the language is `svg` in any ASCII case and nothing
///   else, the text has at most [`MediaLimits::svg_bytes`] bytes and begins as a
///   file that is drawn as it is ([`super::drawing::is_drawing`]): a text is never
///   a packed one. And `before` is under [`MOST_DRAWN_BLOCKS`].
/// - DS-5: no precondition, never panics.
pub fn draws_block(language: &str, text: &[u8], before: u32, limits: &MediaLimits) -> (r: bool)
    ensures
        r == spec_draws_block(language@, text@, before, *limits),
        // DS-8. In literal terms, and the text by places.
        r <==> {
            &&& language@.len() == 3
            &&& language@[0] == 's' || language@[0] == 'S'
            &&& language@[1] == 'v' || language@[1] == 'V'
            &&& language@[2] == 'g' || language@[2] == 'G'
            &&& text@.len() <= limits.spec_svg_bytes()
            &&& exists|at: int| #[trigger] spec_opens_at(text@, at)
            &&& before < 8
        },
{
    before < MOST_DRAWN_BLOCKS && text.len() as u64 <= limits.svg_bytes() && names_svg(language)
        && opens_as_a_drawing(text)
}

/// Whether a language is `svg` in any ASCII case, and nothing else (DS-8).
fn names_svg(language: &str) -> (r: bool)
    ensures
        r == (spec_folded(language@) == "svg"@),
        r <==> {
            &&& language@.len() == 3
            &&& language@[0] == 's' || language@[0] == 'S'
            &&& language@[1] == 'v' || language@[1] == 'V'
            &&& language@[2] == 'g' || language@[2] == 'G'
        },
{
    proof {
        lemma_svg_letters(language@);
    }
    let language = characters(language);
    assert(language@.subrange(0, language@.len() as int) =~= language@);
    folded(language.as_slice(), 0, language.len()).as_str() == "svg"
}

/// Says what stands in a block's place and what is offered with it.
///
/// - DS-9: the drawing, or the tile that stands for it, exactly when it is here
///   or waited for, no part of the block is masked and the reader did not ask for
///   the code. With it "show code" is offered, and with the code to show the
///   drawing that is here or waited for, to draw one that is held, or to try
///   again one that failed. Of a masked block alone nothing is offered.
/// - DS-5: no precondition, never panics.
pub fn block_shown(facts: BlockFacts) -> (r: BlockShown)
    ensures
        r == spec_block_shown(facts),
        // DS-9. The drawing, and each offer, exactly when.
        r.stands == Stands::Drawing <==> !facts.masked && !facts.code_asked && (facts.state
            != BlockState::Held && facts.state != BlockState::Failed),
        r.offer == Offer::ShowCode <==> r.stands == Stands::Drawing,
        r.offer == Offer::ShowDrawing <==> !facts.masked && facts.code_asked && (facts.state
            != BlockState::Held && facts.state != BlockState::Failed),
        r.offer == Offer::Draw <==> !facts.masked && facts.state == BlockState::Held,
        r.offer == Offer::DrawAgain <==> !facts.masked && facts.state == BlockState::Failed,
        r.offer == Offer::Nothing <==> facts.masked,
{
    if facts.masked {
        return BlockShown { stands: Stands::Code, offer: Offer::Nothing };
    }
    match facts.state {
        BlockState::Held => BlockShown { stands: Stands::Code, offer: Offer::Draw },
        BlockState::Failed => BlockShown { stands: Stands::Code, offer: Offer::DrawAgain },
        BlockState::Unasked | BlockState::Asked | BlockState::Ready => if facts.code_asked {
            BlockShown { stands: Stands::Code, offer: Offer::ShowDrawing }
        } else {
            BlockShown { stands: Stands::Drawing, offer: Offer::ShowCode }
        },
    }
}

/// Decides whether the account is asked for a block's drawing without a press.
///
/// - DS-9: exactly when it was not asked yet and no part of the block is masked.
///   So nothing in a masked spoiler is drawn, nothing that is held or failed is
///   drawn unasked, and what was asked for once is not asked for again. Having
///   asked for the code does not count: to show the drawing is offered then, and
///   it would never come.
/// - DS-5: no precondition, never panics.
pub fn asks_by_itself(facts: BlockFacts) -> (r: bool)
    ensures
        r == spec_asks_by_itself(facts),
        // DS-9. Each answer in literal terms.
        facts.masked ==> !r,
        facts.state == BlockState::Asked || facts.state == BlockState::Ready ==> !r,
        facts.state == BlockState::Held || facts.state == BlockState::Failed ==> !r,
        !facts.masked && facts.state == BlockState::Unasked ==> r,
{
    !facts.masked && matches!(facts.state, BlockState::Unasked)
}

/// Decides whether the account is asked once more for a drawing that is here,
/// because the theme has other colours now. `asked_in_these` is whether it was
/// asked for this drawing in the colours the theme has now, whatever came of it.
/// Such a question is not held: the drawing was shown before.
///
/// - DS-9: exactly for one that is here, was not asked for in these colours, and
///   has no part in a masked spoiler. So one that is masked while the theme
///   changes is asked for when it is unmasked, and one that comes in the old
///   colours when it has come. What failed is not tried again for a new theme.
/// - DS-5: no precondition, never panics.
pub fn asks_for_colours(facts: BlockFacts, asked_in_these: bool) -> (r: bool)
    ensures
        r == spec_asks_for_colours(facts, asked_in_these),
        // DS-9. Each answer in literal terms.
        facts.masked || asked_in_these ==> !r,
        facts.state == BlockState::Unasked || facts.state == BlockState::Asked ==> !r,
        facts.state == BlockState::Held || facts.state == BlockState::Failed ==> !r,
        !facts.masked && !asked_in_these && facts.state == BlockState::Ready ==> r,
{
    !facts.masked && !asked_in_these && matches!(facts.state, BlockState::Ready)
}

/// Decides what follows when the reader takes the offer of one block, by a press
/// on it.
///
/// - DS-10: "show code" asks for the code and "show drawing" no longer does, and
///   neither has anything drawn. To draw and to try again ask the account, and
///   the code is no longer asked for. Without an offer nothing changes.
/// - DS-5: no precondition, never panics.
pub fn pressed(facts: BlockFacts) -> (r: Pressed)
    ensures
        r == spec_pressed(facts),
        // DS-10. From the facts themselves, and no offer named.
        r.draws <==> !facts.masked && (facts.state == BlockState::Held || facts.state
            == BlockState::Failed),
        r.code_asked <==> if facts.masked {
            facts.code_asked
        } else {
            !facts.code_asked && (facts.state != BlockState::Held && facts.state
                != BlockState::Failed)
        },
{
    match block_shown(facts).offer {
        Offer::Nothing => Pressed { code_asked: facts.code_asked, draws: false },
        Offer::ShowCode => Pressed { code_asked: true, draws: false },
        Offer::ShowDrawing => Pressed { code_asked: false, draws: false },
        Offer::Draw | Offer::DrawAgain => Pressed { code_asked: false, draws: true },
    }
}

/// Decides what the key does for the message whose drawn blocks are `blocks`.
/// The same says what a menu or the palette calls it, and that there is nothing
/// to do. What it leaves of each block [`pressed_by_key`] says.
///
/// - DS-10: it shows drawings where any block offers to show one or to draw one
///   that is held; else the code, where any drawing or its tile stands; else it
///   tries again what failed; and else does nothing. So a block that failed keeps
///   the key from neither the code nor the drawing of another.
/// - DS-5: no precondition, never panics.
pub fn key_press(blocks: &[BlockFacts]) -> (r: KeyPress)
    ensures
        r == spec_key_press(blocks@),
        // DS-10. From the facts themselves. Drawings: one that is held, or that
        // is here or waited for behind its code.
        r == KeyPress::Drawings <==> exists|i: int|
            0 <= i < blocks@.len() && {
                let facts = #[trigger] blocks@[i];
                &&& !facts.masked
                &&& facts.state == BlockState::Held || facts.code_asked && (facts.state
                    != BlockState::Held && facts.state != BlockState::Failed)
            },
        // Nothing: all are masked.
        r == KeyPress::Nothing <==> forall|i: int|
            0 <= i < blocks@.len() ==> (#[trigger] blocks@[i]).masked,
        // Again: something is not masked, and all that is not failed.
        r == KeyPress::Again <==> {
            &&& exists|i: int| 0 <= i < blocks@.len() && !(#[trigger] blocks@[i]).masked
            &&& forall|i: int|
                0 <= i < blocks@.len() ==> (#[trigger] blocks@[i]).masked || blocks@[i].state
                    == BlockState::Failed
        },
{
    let mut code = false;
    let mut again = false;
    let mut at: usize = 0;
    while at < blocks.len()
        invariant
            at <= blocks@.len(),
            !spec_any_taken_by(blocks@.take(at as int), KeyPress::Drawings),
            code == spec_any_taken_by(blocks@.take(at as int), KeyPress::Code),
            again == spec_any_taken_by(blocks@.take(at as int), KeyPress::Again),
        decreases blocks@.len() - at,
    {
        proof {
            lemma_the_key_of(blocks@[at as int], blocks@.take(at as int));
            assert(blocks@.take(at + 1) =~= blocks@.take(at as int).push(blocks@[at as int]));
        }
        match taken_by(block_shown(blocks[at]).offer) {
            KeyPress::Drawings => {
                return KeyPress::Drawings;
            },
            KeyPress::Code => {
                code = true;
            },
            KeyPress::Again => {
                again = true;
            },
            KeyPress::Nothing => {},
        }
        at += 1;
    }
    assert(blocks@.take(at as int) =~= blocks@);
    if code {
        KeyPress::Code
    } else if again {
        KeyPress::Again
    } else {
        KeyPress::Nothing
    }
}

/// Which press of the key takes an offer (DS-10).
fn taken_by(offer: Offer) -> (r: KeyPress)
    ensures
        r == spec_taken_by(offer),
{
    match offer {
        Offer::ShowDrawing | Offer::Draw => KeyPress::Drawings,
        Offer::ShowCode => KeyPress::Code,
        Offer::DrawAgain => KeyPress::Again,
        Offer::Nothing => KeyPress::Nothing,
    }
}

/// Decides what a press of the key leaves of one block of the message, where
/// `press` is what [`key_press`] answered for all of them.
///
/// - DS-10: the same as a press on the block's own offer ([`pressed`]) where the
///   key takes that, and no change where it does not.
/// - DS-5: no precondition, never panics.
pub fn pressed_by_key(facts: BlockFacts, press: KeyPress) -> (r: Pressed)
    ensures
        r == spec_pressed_by_key(facts, press),
        // DS-10. From the facts themselves.
        r.draws <==> !facts.masked && (facts.state == BlockState::Held && press
            == KeyPress::Drawings || facts.state == BlockState::Failed && press == KeyPress::Again),
        r.code_asked != facts.code_asked <==> !facts.masked && if facts.code_asked {
            ||| press == KeyPress::Drawings && facts.state != BlockState::Failed
            ||| press == KeyPress::Again && facts.state == BlockState::Failed
        } else {
            press == KeyPress::Code && (facts.state != BlockState::Held && facts.state
                != BlockState::Failed)
        },
{
    let taken = match taken_by(block_shown(facts).offer) {
        KeyPress::Drawings => matches!(press, KeyPress::Drawings),
        KeyPress::Code => matches!(press, KeyPress::Code),
        KeyPress::Again => matches!(press, KeyPress::Again),
        KeyPress::Nothing => matches!(press, KeyPress::Nothing),
    };
    if taken {
        pressed(facts)
    } else {
        Pressed { code_asked: facts.code_asked, draws: false }
    }
}

/// Decides whether a drawing stands on a white ground. `follows_theme` is what
/// the decoding process said of the file, whether it uses any name that the
/// theme fills in, and `dark` whether the reader's theme is a dark one.
///
/// - DS-11: exactly for one that uses none, in a dark theme.
/// - DS-5: no precondition, never panics.
pub fn on_white(follows_theme: bool, dark: bool) -> (r: bool)
    ensures
        r == spec_on_white(follows_theme, dark),
        // DS-11. Case by case.
        !dark ==> !r,
        follows_theme ==> !r,
        dark && !follows_theme ==> r,
{
    dark && !follows_theme
}

/// Decides where a drawing stands in the timeline, and how much of it. `pixels`
/// is its width and height in pixels, as drawn or, before that, as its event
/// declares it, of which the shape counts and the number of rows. `own` is how
/// many logical pixels its longer side has, by the file itself or by the event.
/// Neither is trusted: any numbers will do, and 0 counts as 1.
///
/// - DS-13: a drawing is as large as it says, up to 3840 pixels, and shrunk to a
///   width of 600 where it is wider. One that is then at most 400 high stands as
///   it is, and one of at most 600 whole, shrunk to a height of 400. Of a higher
///   one the upper 400 stand there, at two thirds of that size. Sides and rows
///   are rounded down, and are at least 1. What is shown keeps its shape to
///   within a pixel where it is whole, and to within two pixels and one row where
///   it is cut.
/// - DS-5: no precondition, never panics.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a side is at most 600 and the rows are at most the drawing's, which the proof shows"
)]
pub fn drawing_place(pixels: (u32, u32), own: u32) -> (r: DrawingPlace)
    ensures
        r == spec_drawing_place(pixels, own),
        // DS-13. Within its bounds, whatever is said.
        1 <= r.width <= 600 && 1 <= r.height <= 400,
        1 <= r.rows && (r.rows <= pixels.1 || r.rows == 1),
        // DS-13. The size and what is cut in proportions, with no division.
        spec_well_placed(pixels, own, r),
{
    proof {
        lemma_ds13_every_drawing(pixels, own);
    }
    let w = at_least_one(u64::from(pixels.0));
    let h = at_least_one(u64::from(pixels.1));
    let own = if own > MOST_OWN_SIDE {
        u64::from(MOST_OWN_SIDE)
    } else {
        at_least_one(u64::from(own))
    };
    let (width, height) = narrowed(w, h, own);
    if height <= u64::from(MOST_DRAWING_HEIGHT) {
        DrawingPlace { width: width as u32, height: height as u32, rows: h as u32 }
    } else if height <= u64::from(MOST_WHOLE_HEIGHT) {
        DrawingPlace {
            width: at_least_one(u64::from(MOST_DRAWING_HEIGHT) * w / h) as u32,
            height: MOST_DRAWING_HEIGHT,
            rows: h as u32,
        }
    } else {
        DrawingPlace {
            width: at_least_one(2 * width / 3) as u32,
            height: MOST_DRAWING_HEIGHT,
            rows: at_least_one(h * u64::from(MOST_WHOLE_HEIGHT) / height) as u32,
        }
    }
}

/// A number of pixels, of which there is at least one (DS-13).
fn at_least_one(pixels: u64) -> (r: u64)
    ensures
        r == spec_at_least_one(pixels as int),
{
    if pixels < 1 {
        1
    } else {
        pixels
    }
}

/// The size that a drawing of `w` by `h` pixels gives itself, whose longer side
/// is `own`, shrunk to the greatest width where it is wider (DS-13).
fn narrowed(w: u64, h: u64, own: u64) -> (size: (u64, u64))
    requires
        1 <= w <= u32::MAX,
        1 <= h <= u32::MAX,
        1 <= own <= 3840,
    ensures
        (size.0 as int, size.1 as int) == spec_narrowed(w as int, h as int, own as int),
        1 <= size.0 <= 600,
        1 <= size.1 <= 3840,
{
    proof {
        lemma_narrowed(w as int, h as int, own as int);
    }
    assert(own * h <= 3840 * u32::MAX && own * w <= 3840 * u32::MAX) by (nonlinear_arith)
        requires
            w <= u32::MAX,
            h <= u32::MAX,
            own <= 3840,
    ;
    let (width, height) = if w >= h {
        (own, at_least_one(own * h / w))
    } else {
        (at_least_one(own * w / h), own)
    };
    if width <= u64::from(MOST_DRAWING_WIDTH) {
        (width, height)
    } else {
        (u64::from(MOST_DRAWING_WIDTH), at_least_one(u64::from(MOST_DRAWING_WIDTH) * h / w))
    }
}

/// A message's `body` as it reads where it is a line of text, without the markup
/// of its drawings. What is copied, quoted or edited is the body itself.
///
/// - DS-12: each fence tagged `svg`, from its opening line to its closing one, or
///   to the end where none closes it, is the one word `Drawing`. All else stays
///   as it is, other fences and what is in them too, and a body without such a
///   fence comes back equal.
/// - DS-5: no precondition, never panics.
pub fn without_drawings(body: &str) -> (r: String)
    ensures
        r@ == spec_without_drawings(body@),
        // DS-12. By places: a body none of whose lines opens a drawing's fence.
        (forall|from: int, to: int| #[trigger]
            spec_line_at(body@, from, to) ==> !spec_svg_line(body@.subrange(from, to))) ==> r@
            == body@,
        // DS-12. Never longer than the body, but for the one letter that
        // `Drawing` has more than a fence of three backticks and its tag.
        r@.len() <= body@.len() + 1,
{
    hide(spec_without_drawings);
    let text = characters(body);
    let text = text.as_slice();
    let mut read = String::new();
    let mut at: usize = 0;
    proof {
        assert(text@.skip(0) =~= text@);
    }
    while at < text.len()
        invariant
            at <= text@.len(),
            read@ + spec_without_drawings(text@.skip(at as int)) == spec_without_drawings(text@),
        decreases text@.len() - at,
    {
        let ghost left = text@.skip(at as int);
        let to = line_end(text, at);
        let (ticks, info) = fence(text, at, to);
        let ghost line = spec_line(left);
        if ticks >= 3 && !has_backtick(text, info, to) {
            let end = fence_end(text, to, ticks);
            assert(left.skip(line.len() as int) =~= text@.skip(to as int));
            assert(left.skip(end - at) =~= text@.skip(end as int));
            proof {
                lemma_read_a_fence(left, end - at);
            }
            if tagged_svg(text, info, to) {
                read.push_str("Drawing");
            } else {
                push_part(&mut read, text, at, end);
            }
            at = end;
        } else {
            let next = if to < text.len() {
                to + 1
            } else {
                to
            };
            push_part(&mut read, text, at, next);
            proof {
                lemma_read_a_line(left);
                assert(left.skip(next - at) =~= text@.skip(next as int));
            }
            at = next;
        }
    }
    proof {
        lemma_no_backtick(text@.skip(at as int));
        lemma_no_longer(body@);
        if forall|from: int, to: int| #[trigger]
            spec_line_at(body@, from, to) ==> !spec_svg_line(body@.subrange(from, to)) {
            lemma_without_a_drawing(body@);
        }
    }
    read
}

/// Puts the characters from `from` to `to` behind a text.
fn push_part(read: &mut String, text: &[char], from: usize, to: usize)
    requires
        from <= to <= text@.len(),
    ensures
        final(read)@ == old(read)@ + text@.subrange(from as int, to as int),
{
    let mut at = from;
    while at < to
        invariant
            from <= at <= to <= text@.len(),
            read@ =~= old(read)@ + text@.subrange(from as int, at as int),
        decreases to - at,
    {
        read.push(text[at]);
        at += 1;
    }
}

/// Where the line ends that begins at `from`: at its line break, or at the end
/// of the text (DS-12).
fn line_end(text: &[char], from: usize) -> (to: usize)
    requires
        from <= text@.len(),
    ensures
        from <= to <= text@.len(),
        text@.subrange(from as int, to as int) == spec_line(text@.skip(from as int)),
{
    let mut at = from;
    while at < text.len() && text[at] != '\n'
        invariant
            from <= at <= text@.len(),
            text@.subrange(from as int, at as int) + spec_line(text@.skip(at as int)) =~= spec_line(
                text@.skip(from as int),
            ),
        decreases text@.len() - at,
    {
        assert(text@.skip(at as int).drop_first() =~= text@.skip(at + 1));
        at += 1;
    }
    at
}

/// Where the run of `c` ends that a line has at `from`; the line ends at `to`
/// (DS-12).
fn run_end(text: &[char], from: usize, to: usize, c: char) -> (end: usize)
    requires
        from <= to <= text@.len(),
    ensures
        from <= end <= to,
        end - from == spec_run(text@.subrange(from as int, to as int), c),
{
    let mut at = from;
    while at < to && text[at] == c
        invariant
            from <= at <= to <= text@.len(),
            (at - from) + spec_run(text@.subrange(at as int, to as int), c) == spec_run(
                text@.subrange(from as int, to as int),
                c,
            ),
        decreases to - at,
    {
        assert(text@.subrange(at as int, to as int).drop_first() =~= text@.subrange(
            at + 1,
            to as int,
        ));
        at += 1;
    }
    at
}

/// How many backticks the line from `from` to `to` begins with, after at most
/// three spaces, and where what stands behind them begins (DS-12).
fn fence(text: &[char], from: usize, to: usize) -> (r: (usize, usize))
    requires
        from <= to <= text@.len(),
    ensures
        ({
            let line = text@.subrange(from as int, to as int);
            &&& r.0 == spec_ticks(line)
            &&& from <= r.1 <= to
            &&& text@.subrange(r.1 as int, to as int) == spec_info(line)
        }),
{
    let start = run_end(text, from, to, ' ');
    let ghost line = text@.subrange(from as int, to as int);
    assert(line.skip(start - from) =~= text@.subrange(start as int, to as int));
    if start - from <= 3 {
        let info = run_end(text, start, to, '`');
        (info - start, info)
    } else {
        (0, start)
    }
}

/// Whether a backtick stands from `from` to `to` (DS-12).
fn has_backtick(text: &[char], from: usize, to: usize) -> (r: bool)
    requires
        from <= to <= text@.len(),
    ensures
        r == text@.subrange(from as int, to as int).contains('`'),
{
    let mut at = from;
    while at < to
        invariant
            from <= at <= to <= text@.len(),
            forall|k: int| from <= k < at ==> #[trigger] text@[k] != '`',
        decreases to - at,
    {
        if text[at] == '`' {
            assert(text@.subrange(from as int, to as int)[at - from] == '`');
            return true;
        }
        at += 1;
    }
    false
}

/// Whether a character is a blank one of a line (DS-12).
fn blank(c: char) -> (r: bool)
    ensures
        r == spec_blank(c),
{
    matches!(c, ' ' | '\t' | '\r')
}

/// Whether the first word from `from` to `to` is `svg`, in any ASCII case
/// (DS-12).
fn tagged_svg(text: &[char], from: usize, to: usize) -> (r: bool)
    requires
        from <= to <= text@.len(),
    ensures
        r == (spec_folded(spec_first_word(text@.subrange(from as int, to as int))) == "svg"@),
{
    let mut word = from;
    while word < to && blank(text[word])
        invariant
            from <= word <= to <= text@.len(),
            spec_first_word(text@.subrange(word as int, to as int)) == spec_first_word(
                text@.subrange(from as int, to as int),
            ),
        decreases to - word,
    {
        assert(text@.subrange(word as int, to as int).drop_first() =~= text@.subrange(
            word + 1,
            to as int,
        ));
        word += 1;
    }
    let mut end = word;
    while end < to && !blank(text[end])
        invariant
            word <= end <= to <= text@.len(),
            text@.subrange(word as int, end as int) + spec_to_blank(
                text@.subrange(end as int, to as int),
            ) =~= spec_to_blank(text@.subrange(word as int, to as int)),
        decreases to - end,
    {
        assert(text@.subrange(end as int, to as int).drop_first() =~= text@.subrange(
            end + 1,
            to as int,
        ));
        end += 1;
    }
    folded(text, word, end).as_str() == "svg"
}

/// Whether the line from `from` to `to` closes a fence of so many backticks
/// (DS-12).
fn closes(text: &[char], from: usize, to: usize, ticks: usize) -> (r: bool)
    requires
        from <= to <= text@.len(),
    ensures
        r == spec_closes(text@.subrange(from as int, to as int), ticks as nat),
{
    let (own, info) = fence(text, from, to);
    if own < ticks {
        return false;
    }
    let ghost behind = text@.subrange(info as int, to as int);
    let mut at = info;
    while at < to
        invariant
            info <= at <= to <= text@.len(),
            behind == text@.subrange(info as int, to as int),
            behind == spec_info(text@.subrange(from as int, to as int)),
            forall|k: int| 0 <= k < at - info ==> spec_blank(#[trigger] behind[k]),
        decreases to - at,
    {
        if !blank(text[at]) {
            assert(!spec_blank(behind[at - info]));
            return false;
        }
        at += 1;
    }
    true
}

/// Where a fence of so many backticks ends, whose opening line ends at `from`
/// (DS-12). It looks at each character behind that line at most a fixed number
/// of times, up to the end it finds.
fn fence_end(text: &[char], from: usize, ticks: usize) -> (end: usize)
    requires
        from <= text@.len(),
    ensures
        from <= end <= text@.len(),
        end - from == spec_fenced(text@.skip(from as int), ticks as nat),
        from < text@.len() ==> from < end,
{
    let mut at = from;
    while at < text.len()
        invariant
            from <= at <= text@.len(),
            (at - from) + spec_fenced(text@.skip(at as int), ticks as nat) == spec_fenced(
                text@.skip(from as int),
                ticks as nat,
            ),
        decreases text@.len() - at,
    {
        let to = line_end(text, at + 1);
        assert(text@.skip(at as int).drop_first() =~= text@.skip(at + 1));
        assert(text@.skip(at as int).skip(to - at) =~= text@.skip(to as int));
        if closes(text, at + 1, to, ticks) {
            return to;
        }
        at = to;
    }
    at
}

/// DS-8. Blocks, in values, all with the text `<svg`: the language in small
/// letters, capitals and both, for the first block and the eighth; a ninth and
/// one past all counting; and other languages, among them none, a longer one, one
/// with a space, a type, and one whose first letter only looks like an s. Then a
/// drawing's language with a text that is empty or does not begin as a drawing.
pub proof fn lemma_ds8_blocks_in_values()
    ensures
        ({
            let limits = spec_default_limits();
            let text = seq![0x3Cu8, 0x73, 0x76, 0x67];
            let drawn = |language: &str, before: u32|
                spec_draws_block(language@, text, before, limits);
            &&& MOST_DRAWN_BLOCKS == 8
            &&& drawn("svg", 0)
            &&& drawn("SVG", 0)
            &&& drawn("Svg", 7)
            &&& !drawn("svg", 8)
            &&& !drawn("svg", u32::MAX)
            &&& !drawn("", 0)
            &&& !drawn("xml", 0)
            &&& !drawn("svgz", 0)
            &&& !drawn("svg ", 0)
            &&& !drawn("image/svg+xml", 0)
            &&& !drawn("\u{17f}vg", 0)
            &&& !spec_draws_block("svg"@, seq![], 0, limits)
            &&& !spec_draws_block("svg"@, seq![0x73u8, 0x76, 0x67, 0x3C], 0, limits)
            &&& !spec_draws_block("svg"@, seq![0x1Fu8, 0x8B, 0x08], 0, limits)
        }),
{
    lemma_bl4_the_defaults_in_values();
    lemma_ds6_files_in_values();
    lemma_ds14_as_it_is_or_packed(seq![0x3Cu8, 0x73, 0x76, 0x67]);
    lemma_ds14_as_it_is_or_packed(seq![]);
    lemma_ds14_as_it_is_or_packed(seq![0x73u8, 0x76, 0x67, 0x3C]);
    lemma_ds14_as_it_is_or_packed(seq![0x1Fu8, 0x8B, 0x08]);
    reveal_strlit("svg");
    reveal_strlit("SVG");
    reveal_strlit("Svg");
    reveal_strlit("");
    reveal_strlit("xml");
    reveal_strlit("svgz");
    reveal_strlit("svg ");
    reveal_strlit("image/svg+xml");
    reveal_strlit("\u{17f}vg");
    lemma_svg_letters("svg"@);
    lemma_svg_letters("SVG"@);
    lemma_svg_letters("Svg"@);
    lemma_svg_letters(""@);
    lemma_svg_letters("xml"@);
    lemma_svg_letters("svgz"@);
    lemma_svg_letters("svg "@);
    lemma_svg_letters("image/svg+xml"@);
    lemma_svg_letters("\u{17f}vg"@);
}

/// DS-9. Nothing of a masked block is given away: how far its drawing is, and
/// what was pressed before, change nothing of what stands there. And a drawing
/// that comes takes its tile's place and moves nothing else: while it is waited
/// for, the same stands there and is offered as when it is here. Only one that
/// fails leaves its place to the code.
pub proof fn lemma_ds9_what_is_not_there_yet(a: BlockFacts, b: BlockFacts)
    ensures
        a.masked && b.masked ==> spec_block_shown(a) == spec_block_shown(b),
        a.masked ==> !spec_asks_by_itself(a) && !spec_pressed(a).draws,
        forall|asked: bool| a.masked ==> !#[trigger] spec_asks_for_colours(a, asked),
        spec_asks_by_itself(a) ==> {
            let asked = BlockFacts { state: BlockState::Asked, ..a };
            let come = BlockFacts { state: BlockState::Ready, ..a };
            let failed = BlockFacts { state: BlockState::Failed, ..a };
            &&& !spec_asks_by_itself(asked) && !spec_asks_by_itself(come)
            &&& spec_block_shown(a) == spec_block_shown(asked)
            &&& spec_block_shown(a) == spec_block_shown(come)
            &&& spec_block_shown(failed) == (BlockShown {
                stands: Stands::Code,
                offer: Offer::DrawAgain,
            })
        },
{
}

/// DS-10. A press by what it brings about. Where the drawing is here or waited
/// for and nothing is masked, it takes the place of the code or the code its, and
/// a second press takes that back. Where a drawing is asked for, its tile stands
/// there at once, and it does once it has come. Without an offer nothing changes.
pub proof fn lemma_ds10_a_press_and_what_follows(facts: BlockFacts)
    ensures
        ({
            let after = spec_after(facts, spec_pressed(facts));
            let again = spec_after(after, spec_pressed(after));
            let come = BlockFacts { state: BlockState::Ready, ..after };
            &&& !facts.masked && (facts.state != BlockState::Held && facts.state
                != BlockState::Failed) ==> {
                &&& spec_block_shown(after).stands != spec_block_shown(facts).stands
                &&& after.state == facts.state
                &&& again == facts
            }
            &&& spec_pressed(facts).draws ==> {
                &&& after.state == BlockState::Asked
                &&& !spec_asks_by_itself(after)
                &&& spec_block_shown(after).stands == Stands::Drawing
                &&& spec_block_shown(come).stands == Stands::Drawing
            }
            &&& spec_block_shown(facts).offer == Offer::Nothing ==> after == facts
        }),
{
}

/// DS-10. What the key brings about: after it, every block of the message that is
/// not masked and did not fail stands as the others do. All stand as drawings or
/// their tiles, or all as code, whatever else the message holds.
pub proof fn lemma_ds10_the_key_moves_all_one_way(blocks: Seq<BlockFacts>, i: int)
    requires
        0 <= i < blocks.len(),
        !blocks[i].masked,
        blocks[i].state != BlockState::Failed,
    ensures
        ({
            let press = spec_key_press(blocks);
            let after = spec_after(blocks[i], spec_pressed_by_key(blocks[i], press));
            &&& press == KeyPress::Drawings || press == KeyPress::Code
            &&& press == KeyPress::Drawings <==> spec_block_shown(after).stands == Stands::Drawing
        }),
{
    let press = spec_taken_by(spec_block_shown(blocks[i]).offer);
    assert(spec_any_taken_by(blocks, press));
}

/// DS-10. The key, in values, for a message with no drawn block, with one of each
/// kind, and with two or three.
pub proof fn lemma_ds10_the_key_in_values()
    ensures
        ({
            let key = |blocks: Seq<BlockFacts>| spec_key_press(blocks);
            let block = |state: BlockState, code_asked: bool|
                BlockFacts { masked: false, state, code_asked };
            let drawing = block(BlockState::Ready, false);
            let code = block(BlockState::Ready, true);
            let held = block(BlockState::Held, false);
            let failed = block(BlockState::Failed, false);
            let waiting = block(BlockState::Unasked, false);
            let awaited = block(BlockState::Asked, true);
            let masked = BlockFacts { masked: true, ..code };
            &&& key(seq![]) == KeyPress::Nothing
            &&& key(seq![drawing]) == KeyPress::Code
            &&& key(seq![code]) == KeyPress::Drawings
            &&& key(seq![held]) == KeyPress::Drawings
            &&& key(seq![failed]) == KeyPress::Again
            &&& key(seq![waiting]) == KeyPress::Code
            &&& key(seq![awaited]) == KeyPress::Drawings
            &&& key(seq![masked]) == KeyPress::Nothing
            &&& key(seq![failed, drawing]) == KeyPress::Code
            &&& key(seq![failed, code]) == KeyPress::Drawings
            &&& key(seq![drawing, code]) == KeyPress::Drawings
            &&& key(seq![drawing, held]) == KeyPress::Drawings
            &&& key(seq![masked, drawing]) == KeyPress::Code
            &&& key(seq![waiting, code]) == KeyPress::Drawings
            &&& key(seq![masked, failed]) == KeyPress::Again
            &&& key(seq![masked, failed, waiting])
                == KeyPress::Code
            // The one that failed is left alone while the key moves others.
            &&& spec_pressed_by_key(failed, KeyPress::Drawings) == (Pressed {
                code_asked: false,
                draws: false,
            })
            &&& spec_pressed_by_key(failed, KeyPress::Again) == (Pressed {
                code_asked: false,
                draws: true,
            })
            &&& spec_pressed_by_key(held, KeyPress::Drawings) == (Pressed {
                code_asked: false,
                draws: true,
            })
        }),
{
    let block = |state: BlockState, code_asked: bool|
        BlockFacts { masked: false, state, code_asked };
    let drawing = block(BlockState::Ready, false);
    let code = block(BlockState::Ready, true);
    let held = block(BlockState::Held, false);
    let failed = block(BlockState::Failed, false);
    let waiting = block(BlockState::Unasked, false);
    let awaited = block(BlockState::Asked, true);
    let masked = BlockFacts { masked: true, ..code };
    lemma_the_key_of(drawing, seq![]);
    lemma_the_key_of(code, seq![]);
    lemma_the_key_of(held, seq![]);
    lemma_the_key_of(failed, seq![]);
    lemma_the_key_of(waiting, seq![]);
    lemma_the_key_of(awaited, seq![]);
    lemma_the_key_of(masked, seq![]);
    lemma_the_key_of(drawing, seq![failed]);
    lemma_the_key_of(code, seq![failed]);
    lemma_the_key_of(code, seq![drawing]);
    lemma_the_key_of(held, seq![drawing]);
    lemma_the_key_of(drawing, seq![masked]);
    lemma_the_key_of(code, seq![waiting]);
    lemma_the_key_of(failed, seq![masked]);
    lemma_the_key_of(waiting, seq![masked, failed]);
    assert(seq![drawing] =~= seq![].push(drawing));
    assert(seq![failed, drawing] =~= seq![failed].push(drawing));
    assert(seq![failed, code] =~= seq![failed].push(code));
    assert(seq![drawing, code] =~= seq![drawing].push(code));
    assert(seq![drawing, held] =~= seq![drawing].push(held));
    assert(seq![masked, drawing] =~= seq![masked].push(drawing));
    assert(seq![waiting, code] =~= seq![waiting].push(code));
    assert(seq![masked, failed] =~= seq![masked].push(failed));
    assert(seq![masked, failed, waiting] =~= seq![masked, failed].push(waiting));
}

/// DS-10. What one more block changes of which presses take an offer.
proof fn lemma_the_key_of(block: BlockFacts, others: Seq<BlockFacts>)
    ensures
        forall|press: KeyPress| #[trigger]
            spec_any_taken_by(others.push(block), press) <==> spec_any_taken_by(others, press)
                || spec_taken_by(spec_block_shown(block).offer) == press,
{
    let all = others.push(block);
    assert forall|press: KeyPress| #[trigger]
        spec_any_taken_by(all, press) <==> spec_any_taken_by(others, press) || spec_taken_by(
            spec_block_shown(block).offer,
        ) == press by {
        assert(all[others.len() as int] == block);
        if spec_any_taken_by(others, press) {
            let i = choose|i: int|
                0 <= i < others.len() && spec_taken_by(spec_block_shown(#[trigger] others[i]).offer)
                    == press;
            assert(all[i] == others[i]);
        }
        if spec_any_taken_by(all, press) {
            let i = choose|i: int|
                0 <= i < all.len() && spec_taken_by(spec_block_shown(#[trigger] all[i]).offer)
                    == press;
            if i < others.len() {
                assert(others[i] == all[i]);
            }
        }
    }
}

/// DS-11. The ground, in values, and what it goes by: a drawing that follows the
/// theme has none in any, and one that does not has it in dark ones alone.
pub proof fn lemma_ds11_the_ground_in_values()
    ensures
        spec_on_white(false, true),
        !spec_on_white(false, false),
        !spec_on_white(true, true),
        !spec_on_white(true, false),
{
}

/// DS-13. Drawings, in values. An icon of 24 by 24, also when it was drawn with
/// many pixels; one of 5 by 3; just as large as may be; a slide; a wide one, and
/// one that is a line. Then heights over 400, whole up to 600 and cut from 601
/// on, in proportion or square; a flowchart; and a photo's shape. Then lines
/// down, one of them longer than counts, and numbers that say nothing: no pixels
/// and no size, and one pixel that calls itself as large as can be.
pub proof fn lemma_ds13_drawings_in_values()
    ensures
        ({
            let place = |w: u32, h: u32, own: u32| spec_drawing_place((w, h), own);
            let at = |width: u32, height: u32, rows: u32| DrawingPlace { width, height, rows };
            &&& place(24, 24, 24) == at(24, 24, 24)
            &&& place(2560, 2560, 24) == at(24, 24, 2560)
            &&& place(5, 3, 5) == at(5, 3, 3)
            &&& place(600, 400, 600) == at(600, 400, 400)
            &&& place(1920, 1080, 1920) == at(600, 337, 1080)
            &&& place(4000, 500, 4000) == at(600, 75, 500)
            &&& place(2560, 1, 3840) == at(600, 1, 1)
            &&& place(300, 450, 450) == at(266, 400, 450)
            &&& place(300, 600, 600) == at(200, 400, 600)
            &&& place(300, 601, 601) == at(200, 400, 600)
            &&& place(600, 600, 600) == at(400, 400, 600)
            &&& place(1024, 1024, 1024) == at(400, 400, 1024)
            &&& place(266, 848, 848) == at(177, 400, 600)
            &&& place(1600, 1200, 1600) == at(533, 400, 1200)
            &&& place(1, 3840, 3840) == at(1, 400, 600)
            &&& place(1, 10_000, 10_000) == at(1, 400, 1562)
            &&& place(0, 0, 0) == at(1, 1, 1)
            &&& place(1, 1, u32::MAX) == at(400, 400, 1)
        }),
{
    assert(({
        let place = |w: u32, h: u32, own: u32| spec_drawing_place((w, h), own);
        let at = |width: u32, height: u32, rows: u32| DrawingPlace { width, height, rows };
        &&& place(24, 24, 24) == at(24, 24, 24)
        &&& place(2560, 2560, 24) == at(24, 24, 2560)
        &&& place(5, 3, 5) == at(5, 3, 3)
        &&& place(600, 400, 600) == at(600, 400, 400)
        &&& place(1920, 1080, 1920) == at(600, 337, 1080)
        &&& place(4000, 500, 4000) == at(600, 75, 500)
        &&& place(2560, 1, 3840) == at(600, 1, 1)
        &&& place(300, 450, 450) == at(266, 400, 450)
        &&& place(300, 600, 600) == at(200, 400, 600)
        &&& place(300, 601, 601) == at(200, 400, 600)
        &&& place(600, 600, 600) == at(400, 400, 600)
        &&& place(1024, 1024, 1024) == at(400, 400, 1024)
        &&& place(266, 848, 848) == at(177, 400, 600)
        &&& place(1600, 1200, 1600) == at(533, 400, 1200)
        &&& place(1, 3840, 3840) == at(1, 400, 600)
        &&& place(1, 10_000, 10_000) == at(1, 400, 1562)
        &&& place(0, 0, 0) == at(1, 1, 1)
        &&& place(1, 1, u32::MAX) == at(400, 400, 1)
    })) by (compute_only);
}

/// DS-13. A square is always whole, whatever it says of its size, and so is
/// what is wider than it is high: the greatest width is the greatest height
/// that is shrunk whole.
pub proof fn lemma_ds13_no_square_is_cut(pixels: (u32, u32), own: u32)
    requires
        pixels.0 >= pixels.1,
    ensures
        spec_drawing_place(pixels, own).rows == spec_at_least_one(pixels.1 as int),
{
    lemma_ds13_every_drawing(pixels, own);
}

/// DS-13. Only the shape counts for the place: as many pixels as a drawing may
/// be drawn with, in the same shape and with the same size of its own it stands
/// in the same place. So nothing moves when a drawing comes that is what its
/// event declared.
pub proof fn lemma_ds13_the_shape_alone(a: (u32, u32), b: (u32, u32), own: u32)
    requires
        a.0 > 0 && a.1 > 0 && b.0 > 0 && b.1 > 0,
        a.0 * b.1 == b.0 * a.1,
    ensures
        spec_drawing_place(a, own).width == spec_drawing_place(b, own).width,
        spec_drawing_place(a, own).height == spec_drawing_place(b, own).height,
{
    let (w, h) = (a.0 as int, a.1 as int);
    let (w2, h2) = (b.0 as int, b.1 as int);
    let own = if own > MOST_OWN_SIDE {
        MOST_OWN_SIDE as int
    } else {
        spec_at_least_one(own as int)
    };
    assert(w * h2 == w2 * h) by (nonlinear_arith)
        requires
            a.0 * b.1 == b.0 * a.1,
            w == a.0,
            h == a.1,
            w2 == b.0,
            h2 == b.1,
    ;
    assert(w >= h <==> w2 >= h2) by (nonlinear_arith)
        requires
            w * h2 == w2 * h,
            w > 0,
            h > 0,
            w2 > 0,
            h2 > 0,
    ;
    assert(h * w2 == h2 * w) by (nonlinear_arith)
        requires
            w * h2 == w2 * h,
    ;
    lemma_same_share(own, w, h, w2, h2);
    lemma_same_share(own, h, w, h2, w2);
    lemma_same_share(600, h, w, h2, w2);
    lemma_same_share(400, w, h, w2, h2);
}

/// DS-13. A share of a number, rounded down, is told by the proportion alone.
proof fn lemma_same_share(n: int, a: int, b: int, a2: int, b2: int)
    requires
        n >= 0 && a > 0 && b > 0 && a2 > 0 && b2 > 0,
        a * b2 == a2 * b,
    ensures
        n * a / b == n * a2 / b2,
{
    assert(n * a >= 0 && n * a2 >= 0) by (nonlinear_arith)
        requires
            n >= 0 && a > 0 && a2 > 0,
    ;
    assert((n * a) * b2 == (n * a2) * b) by (nonlinear_arith)
        requires
            a * b2 == a2 * b,
    ;
    lemma_div_multiples_vanish_quotient(b2, n * a, b);
    lemma_div_multiples_vanish_quotient(b, n * a2, b2);
    assert(b2 * (n * a) == b * (n * a2) && b2 * b == b * b2) by (nonlinear_arith)
        requires
            (n * a) * b2 == (n * a2) * b,
    ;
}

/// DS-13. The side that goes with another of `n` pixels, where `a` and `b` are
/// the drawing's own: less than one pixel from the true one, and not over it but
/// where it is 1.
proof fn lemma_side(n: int, a: int, b: int)
    requires
        n >= 1 && a >= 1 && b >= 1,
    ensures
        ({
            let side = spec_at_least_one(n * a / b);
            &&& (side - 1) * b < n * a < (side + 1) * b
            &&& side > 1 ==> side * b <= n * a
            &&& a <= b ==> side <= n
            &&& side > 600 <==> n * a >= 601 * b
        }),
{
    let q = n * a / b;
    lemma_fundamental_div_mod(n * a, b);
    lemma_mod_bound(n * a, b);
    assert(n * a >= 1) by (nonlinear_arith)
        requires
            n >= 1 && a >= 1,
    ;
    lemma_div_pos_is_pos(n * a, b);
    assert(q * b <= n * a < (q + 1) * b && (q - 1) * b < n * a) by (nonlinear_arith)
        requires
            n * a == b * q + (n * a) % b,
            0 <= (n * a) % b < b,
    ;
    assert(a <= b ==> q <= n) by (nonlinear_arith)
        requires
            q * b <= n * a,
            n >= 1 && b >= 1,
    ;
    assert(q > 600 <==> n * a >= 601 * b) by (nonlinear_arith)
        requires
            q * b <= n * a < (q + 1) * b,
            b >= 1,
    ;
    if q == 0 {
        assert((1 - 1) * b == 0 && (0 + 1) * b == b && (1 + 1) * b == 2 * b) by (nonlinear_arith);
    }
}

/// DS-13. Every drawing gets the place that the proportions ask for.
pub proof fn lemma_ds13_every_drawing(pixels: (u32, u32), own: u32)
    ensures
        ({
            let place = spec_drawing_place(pixels, own);
            &&& 1 <= place.width <= 600
            &&& 1 <= place.height <= 400
            &&& 1 <= place.rows && (place.rows <= pixels.1 || place.rows == 1)
            &&& spec_well_placed(pixels, own, place)
        }),
{
    let w = spec_at_least_one(pixels.0 as int);
    let h = spec_at_least_one(pixels.1 as int);
    let longer = if own > MOST_OWN_SIDE {
        MOST_OWN_SIDE as int
    } else {
        spec_at_least_one(own as int)
    };
    let (width, height) = spec_narrowed(w, h, longer);
    lemma_narrowed(w, h, longer);
    if 400 < height <= 600 {
        lemma_side(400, w, h);
        let shrunk = spec_at_least_one(400 * w / h);
        assert(shrunk <= width) by (nonlinear_arith)
            requires
                shrunk > 1 ==> shrunk * h <= 400 * w,
                height * w < (width + 1) * h,
                height > 400,
                width >= 1 && w >= 1 && h >= 1,
        ;
    } else if height > 600 {
        lemma_cut(w, h, width, height);
        lemma_side(longer, w, h);
        if longer * w < 601 * h {
            lemma_side(h, 600, height);
            let shown = spec_at_least_one(2 * width / 3);
            assert(width == spec_at_least_one(longer * w / h) && height == longer);
            assert((3 * shown + 5) * h > 2 * longer * w) by (nonlinear_arith)
                requires
                    3 * shown >= 2 * width - 2,
                    longer * w < (width + 1) * h,
                    h >= 1,
            ;
        }
    }
}

/// DS-13. What is known of a size that is no wider than 600: its bounds, when it
/// is over 600 high, and its shape.
proof fn lemma_narrowed(w: int, h: int, own: int)
    requires
        w >= 1 && h >= 1,
        1 <= own <= 3840,
    ensures
        ({
            let (width, height) = spec_narrowed(w, h, own);
            &&& 1 <= width <= 600 && width <= own
            &&& 1 <= height <= own
            &&& width == own || height == own || width == 600
            &&& height > 600 <==> own > 600 && w < h && (own * w >= 601 * h ==> 600 * h >= 601 * w)
            &&& (height - 1) * w < width * h < (height + 1) * w || (width - 1) * h < height * w < (
            width + 1) * h
            &&& height > 1 ==> height * w < (width + 1) * h
            &&& width > 1 && height > 600 ==> 2 * (width * h) < 2 * (height * w) + 3 * h
        }),
{
    let (width, height) = spec_narrowed(w, h, own);
    lemma_side(own, h, w);
    lemma_side(own, w, h);
    lemma_side(600, h, w);
    if w >= h {
        assert(600 * h < 601 * w && (own <= 600 ==> own * h < 601 * w)) by (nonlinear_arith)
            requires
                w >= h >= 1,
        ;
    }
    if w < h && spec_own_size(w, h, own).0 <= 600 {
        assert(width > 1 ==> 2 * (width * h) < 2 * (height * w) + 3 * h);
    } else {
        // The height follows the width.
        assert(width * h == if w >= h && own <= 600 {
            own * h
        } else {
            600 * h
        });
        assert(height > 1 ==> height * w < (width + 1) * h) by (nonlinear_arith)
            requires
                height > 1 ==> height * w <= width * h,
                h >= 1,
        ;
        assert(height > 600 ==> 2 * (width * h) < 2 * (height * w) + 3 * h) by (nonlinear_arith)
            requires
                width * h < (height + 1) * w,
                height > 600 ==> width * h >= 601 * w,
                width <= 600,
                w >= 1 && h >= 1,
        ;
        assert(own * h >= width * h && 600 * h >= width * h) by (nonlinear_arith)
            requires
                own >= width,
                600 >= width,
                h >= 1,
        ;
        if w < h {
            let side = spec_own_size(w, h, own).0;
            assert(height <= own) by (nonlinear_arith)
                requires
                    side > 600,
                    side * h <= own * w,
                    height > 1 ==> height * w <= 600 * h,
                    w >= 1 && h >= 1 && own >= 1,
            ;
        }
    }
}

/// DS-13. A size over 600 high, cut: the width and the rows go together.
proof fn lemma_cut(w: int, h: int, width: int, height: int)
    requires
        w >= 1 && h >= 1,
        1 <= width <= 600,
        height > 600,
        height * w < (width + 1) * h,
        width > 1 ==> 2 * (width * h) < 2 * (height * w) + 3 * h,
    ensures
        ({
            let shown = spec_at_least_one(2 * width / 3);
            let rows = spec_at_least_one(h * 600 / height);
            &&& 1 <= rows <= h
            &&& rows == h ==> h == 1
            &&& rows > 1 ==> (shown - 1) * rows < 400 * w
            &&& 400 * w < (shown + 2) * (rows + 1)
        }),
{
    let shown = spec_at_least_one(2 * width / 3);
    let rows = spec_at_least_one(h * 600 / height);
    lemma_side(h, 600, height);
    assert(rows == h ==> h == 1) by (nonlinear_arith)
        requires
            rows > 1 ==> rows * height <= h * 600,
            height > 600,
            h >= 1,
    ;
    if rows > 1 && shown > 1 {
        assert((shown - 1) * rows < 400 * w) by {
            // Three times the left, times the height, against 1200 * w * height.
            assert(3 * (shown - 1) <= 2 * width - 3);
            assert((3 * (shown - 1)) * (rows * height) <= (2 * width - 3) * (h * 600))
                by (nonlinear_arith)
                requires
                    0 <= 3 * (shown - 1) <= 2 * width - 3,
                    0 <= rows * height <= h * 600,
            ;
            assert((2 * width - 3) * (h * 600) < (1200 * w) * height) by (nonlinear_arith)
                requires
                    2 * (width * h) < 2 * (height * w) + 3 * h,
            ;
            assert((3 * ((shown - 1) * rows)) * height == (3 * (shown - 1)) * (rows * height))
                by (nonlinear_arith);
            assert(3 * ((shown - 1) * rows) < 1200 * w) by (nonlinear_arith)
                requires
                    (3 * ((shown - 1) * rows)) * height < (1200 * w) * height,
                    height > 0,
            ;
        }
    } else if rows > 1 {
        assert((shown - 1) * rows == 0) by (nonlinear_arith)
            requires
                shown == 1,
        ;
    }
    assert(400 * w < (shown + 2) * (rows + 1)) by {
        assert(3 * (shown + 2) >= 2 * width + 4);
        assert((3 * (shown + 2)) * ((rows + 1) * height) >= (2 * width + 4) * (h * 600))
            by (nonlinear_arith)
            requires
                3 * (shown + 2) >= 2 * width + 4 >= 0,
                (rows + 1) * height >= h * 600 >= 0,
        ;
        assert((2 * width + 4) * (h * 600) > (1200 * w) * height) by (nonlinear_arith)
            requires
                height * w < (width + 1) * h,
                h >= 1,
        ;
        assert((3 * ((shown + 2) * (rows + 1))) * height == (3 * (shown + 2)) * ((rows + 1)
            * height)) by (nonlinear_arith);
        assert(3 * ((shown + 2) * (rows + 1)) > 1200 * w) by (nonlinear_arith)
            requires
                (3 * ((shown + 2) * (rows + 1))) * height > (1200 * w) * height,
                height > 0,
        ;
    }
}

/// DS-12. The run of a character a text begins with, by places.
proof fn lemma_run(text: Seq<char>, c: char)
    ensures
        spec_run(text, c) <= text.len(),
        forall|k: int| 0 <= k < spec_run(text, c) ==> #[trigger] text[k] == c,
        spec_run(text, c) < text.len() ==> text[spec_run(text, c) as int] != c,
    decreases text.len(),
{
    if text.len() > 0 && text[0] == c {
        lemma_run(text.drop_first(), c);
        assert forall|k: int| 0 <= k < spec_run(text, c) implies #[trigger] text[k] == c by {
            if k > 0 {
                assert(text.drop_first()[k - 1] == text[k]);
            }
        }
    }
}

/// DS-12. The first line of a text, by places.
proof fn lemma_line(text: Seq<char>)
    ensures
        spec_line(text).len() <= text.len(),
        spec_line(text) == text.take(spec_line(text).len() as int),
        spec_line_at(text, 0, spec_line(text).len() as int),
    decreases text.len(),
{
    if text.len() > 0 && text[0] != '\n' {
        let rest = text.drop_first();
        let n = spec_line(text).len();
        lemma_line(rest);
        assert(spec_line(text) =~= text.take(n as int));
        assert forall|k: int| 0 <= k < n implies #[trigger] text[k] != '\n' by {
            if k > 0 {
                assert(rest[k - 1] == text[k]);
            }
        }
        if n < text.len() {
            assert(rest[n - 1] == text[n as int]);
        }
    } else {
        assert(spec_line(text) =~= text.take(0));
    }
}

/// DS-12. A whole line at the beginning of a text is its first line.
proof fn lemma_line_is(text: Seq<char>, to: int)
    requires
        spec_line_at(text, 0, to),
    ensures
        spec_line(text) == text.take(to),
{
    lemma_line(text);
    let n = spec_line(text).len() as int;
    if n < to {
        assert(text[n] != '\n');
    } else if to < n {
        assert(text[to] != '\n');
    }
}

/// DS-12. A line that has a fence by places has it by the walk, with the same
/// numbers.
proof fn lemma_fence_by_places(line: Seq<char>, spaces: int, ticks: int)
    requires
        spec_fence_at(line, spaces, ticks),
    ensures
        spec_run(line, ' ') == spaces,
        spec_ticks(line) == ticks,
        spec_info(line) == line.skip(spaces + ticks),
        spec_opens(line),
{
    lemma_run(line, ' ');
    let own = spec_run(line, ' ') as int;
    assert(line[spaces] == '`');
    if own < spaces {
        assert(line[own] == ' ');
    }
    let behind = line.skip(spaces);
    lemma_run(behind, '`');
    let run = spec_run(behind, '`') as int;
    if run < ticks {
        assert(behind[run] == line[spaces + run]);
    } else if run > ticks {
        assert(behind[ticks] == line[spaces + ticks]);
    }
    assert forall|k: int| 0 <= k < spec_info(line).len() implies #[trigger] spec_info(line)[k]
        != '`' by {
        assert(spec_info(line)[k] == line[spaces + ticks + k]);
    }
}

/// DS-12. A line that opens a fence by the walk does so by places.
proof fn lemma_opens_at(line: Seq<char>)
    requires
        spec_ticks(line) >= 3,
    ensures
        spec_run(line, ' ') + spec_ticks(line) <= line.len(),
        spec_run(line, ' ') <= 3,
        forall|k: int| 0 <= k < spec_run(line, ' ') ==> #[trigger] line[k] == ' ',
        !spec_info(line).contains('`') ==> spec_fence_at(
            line,
            spec_run(line, ' ') as int,
            spec_ticks(line) as int,
        ),
{
    lemma_run(line, ' ');
    let spaces = spec_run(line, ' ') as int;
    let ticks = spec_ticks(line) as int;
    let behind = line.skip(spaces);
    lemma_run(behind, '`');
    if !spec_info(line).contains('`') {
        assert forall|k: int| spaces <= k < spaces + ticks implies #[trigger] line[k] == '`' by {
            assert(behind[k - spaces] == line[k]);
        }
        assert forall|k: int| spaces + ticks <= k < line.len() implies #[trigger] line[k]
            != '`' by {
            assert(spec_info(line)[k - spaces - ticks] == line[k]);
        }
    }
}

/// DS-12. A line closes a fence by the walk exactly when it does by places.
proof fn lemma_closes(line: Seq<char>, ticks: nat)
    requires
        ticks >= 3,
    ensures
        spec_closes(line, ticks) <==> spec_closing_line(line, ticks as int),
{
    let info = spec_info(line);
    if spec_closes(line, ticks) {
        assert(!info.contains('`'));
        lemma_opens_at(line);
        let spaces = spec_run(line, ' ') as int;
        let own = spec_ticks(line) as int;
        assert forall|k: int| spaces + own <= k < line.len() implies {
            ||| #[trigger] line[k] == ' '
            ||| line[k] == '\t'
            ||| line[k] == '\r'
        } by {
            assert(spec_blank(info[k - spaces - own]));
        }
    }
    if spec_closing_line(line, ticks as int) {
        let (spaces, own) = choose|spaces: int, own: int|
            {
                &&& #[trigger] spec_fence_at(line, spaces, own)
                &&& own >= ticks
                &&& forall|k: int|
                    spaces + own <= k < line.len() ==> {
                        ||| #[trigger] line[k] == ' '
                        ||| line[k] == '\t'
                        ||| line[k] == '\r'
                    }
            };
        lemma_fence_by_places(line, spaces, own);
        assert forall|k: int| 0 <= k < info.len() implies spec_blank(#[trigger] info[k]) by {
            assert(info[k] == line[spaces + own + k]);
        }
    }
}

/// DS-12. The first word of a text, by places.
proof fn lemma_first_word(text: Seq<char>) -> (at: int)
    ensures
        0 <= at,
        at + spec_first_word(text).len() <= text.len(),
        spec_first_word(text) == text.subrange(at, at + spec_first_word(text).len()),
        forall|k: int| 0 <= k < at ==> spec_blank(#[trigger] text[k]),
        at < text.len() ==> !spec_blank(text[at]),
        forall|k: int|
            at <= k < at + spec_first_word(text).len() ==> !spec_blank(#[trigger] text[k]),
        at + spec_first_word(text).len() < text.len() ==> spec_blank(
            text[at + spec_first_word(text).len()],
        ),
    decreases text.len(),
{
    if text.len() > 0 && spec_blank(text[0]) {
        let rest = text.drop_first();
        let at = lemma_first_word(rest);
        let n = spec_first_word(text).len();
        assert(rest.subrange(at, at + n) =~= text.subrange(at + 1, at + 1 + n));
        assert forall|k: int| 0 <= k < at + 1 implies spec_blank(#[trigger] text[k]) by {
            if k > 0 {
                assert(rest[k - 1] == text[k]);
            }
        }
        assert forall|k: int| at + 1 <= k < at + 1 + n implies !spec_blank(#[trigger] text[k]) by {
            assert(rest[k - 1] == text[k]);
        }
        at + 1
    } else {
        lemma_to_blank(text);
        0
    }
}

/// DS-12. What a text holds before its first blank, by places.
proof fn lemma_to_blank(text: Seq<char>)
    ensures
        spec_to_blank(text).len() <= text.len(),
        spec_to_blank(text) == text.subrange(0, spec_to_blank(text).len() as int),
        forall|k: int| 0 <= k < spec_to_blank(text).len() ==> !spec_blank(#[trigger] text[k]),
        spec_to_blank(text).len() < text.len() ==> spec_blank(
            text[spec_to_blank(text).len() as int],
        ),
    decreases text.len(),
{
    let n = spec_to_blank(text).len() as int;
    if text.len() > 0 && !spec_blank(text[0]) {
        let rest = text.drop_first();
        lemma_to_blank(rest);
        assert(spec_to_blank(text) =~= text.subrange(0, n));
        assert forall|k: int| 0 <= k < n implies !spec_blank(#[trigger] text[k]) by {
            if k > 0 {
                assert(rest[k - 1] == text[k]);
            }
        }
        if n < text.len() {
            assert(rest[n - 1] == text[n]);
        }
    } else {
        assert(spec_to_blank(text) =~= text.subrange(0, 0));
    }
}

/// DS-12. Three characters whose small letters are s, v and g, each as itself or
/// as its capital.
proof fn lemma_svg_letters(word: Seq<char>)
    ensures
        spec_folded(word) == "svg"@ <==> {
            &&& word.len() == 3
            &&& word[0] == 's' || word[0] == 'S'
            &&& word[1] == 'v' || word[1] == 'V'
            &&& word[2] == 'g' || word[2] == 'G'
        },
{
    reveal_strlit("svg");
    let small = spec_folded(word);
    if small == "svg"@ {
        assert(small.len() == 3);
        assert(small[0] == 's' && small[1] == 'v' && small[2] == 'g');
    }
    if word.len() == 3 && (word[0] == 's' || word[0] == 'S') && (word[1] == 'v' || word[1] == 'V')
        && (word[2] == 'g' || word[2] == 'G') {
        assert(small =~= "svg"@);
    }
}

/// DS-12. A line opens a fence tagged `svg` by the walk exactly when it does by
/// places.
proof fn lemma_svg_line(line: Seq<char>)
    ensures
        spec_svg_line(line) <==> spec_opens(line) && spec_tagged_svg(line),
        spec_svg_line(line) ==> line.len() >= 6,
{
    let info = spec_info(line);
    let word = spec_first_word(info);
    let at = lemma_first_word(info);
    lemma_svg_letters(word);
    if spec_opens(line) && spec_tagged_svg(line) {
        lemma_opens_at(line);
        let spaces = spec_run(line, ' ') as int;
        let ticks = spec_ticks(line) as int;
        let from = spaces + ticks;
        assert forall|k: int|
            from <= k < from + at || k == from + at + 3 && k < line.len() implies {
            ||| #[trigger] line[k] == ' '
            ||| line[k] == '\t'
            ||| line[k] == '\r'
        } by {
            assert(info[k - from] == line[k]);
        }
        assert(word[0] == line[from + at] && word[1] == line[from + at + 1] && word[2] == line[from
            + at + 2]);
        assert(spec_svg_at(line, spaces, ticks, from + at));
    }
    if spec_svg_line(line) {
        let (spaces, ticks, there) = choose|spaces: int, ticks: int, there: int| #[trigger]
            spec_svg_at(line, spaces, ticks, there);
        lemma_fence_by_places(line, spaces, ticks);
        let from = spaces + ticks;
        let own = there - from;
        assert forall|k: int| 0 <= k < info.len() implies #[trigger] info[k] == line[from + k] by {}
        if at < own {
            assert(spec_blank(line[from + at]));
        }
        if own < at {
            assert(spec_blank(info[own]));
        }
        assert(at == own);
        assert(!spec_blank(info[own]) && !spec_blank(info[own + 1]) && !spec_blank(info[own + 2]));
        if word.len() > 3 {
            assert(!spec_blank(info[own + 3]));
            assert(spec_blank(line[there + 3]));
        }
        assert(word.len() == 3);
        assert(word[0] == info[own] && word[1] == info[own + 1] && word[2] == info[own + 2]);
    }
}

/// DS-12. A fence ends within the text; and where it does not reach the text's
/// end, a line of backticks closed it.
proof fn lemma_fenced(text: Seq<char>, ticks: nat)
    ensures
        spec_fenced(text, ticks) <= text.len(),
        0 < spec_fenced(text, ticks) < text.len() ==> {
            &&& spec_fenced(text, ticks) >= 1 + ticks
            &&& text[spec_fenced(text, ticks) as int] == '\n'
        },
        spec_fenced(text, ticks) == 0 ==> text.len() == 0,
    decreases text.len(),
{
    if text.len() > 0 {
        let rest = text.drop_first();
        let line = spec_line(rest);
        let past = 1 + line.len();
        lemma_line(rest);
        if past < text.len() {
            assert(text[past as int] == rest[line.len() as int]);
        }
        if spec_closes(line, ticks) {
            lemma_run(line, ' ');
            lemma_run(line.skip(spec_run(line, ' ') as int), '`');
        } else if past < text.len() {
            lemma_fenced(text.skip(past as int), ticks);
        }
    }
}

/// DS-12. The walk over a text ends, since a fence has at least its backticks.
#[via_fn]
proof fn spec_without_drawings_ends(text: Seq<char>) {
    let line = spec_line(text);
    lemma_line(text);
    if spec_opens(line) {
        lemma_opens_at(line);
        lemma_fenced(text.skip(line.len() as int), spec_ticks(line));
    }
}

/// DS-12. A text without a drawing's fence is as it was. The text may begin
/// where a fence ended, so at the line break behind it.
proof fn lemma_without_a_drawing(text: Seq<char>)
    requires
        forall|from: int, to: int| #[trigger]
            spec_line_at(text, from, to) ==> !spec_svg_line(text.subrange(from, to)),
    ensures
        spec_without_drawings(text) == text,
    decreases text.len(),
{
    let line = spec_line(text);
    lemma_line(text);
    lemma_svg_line(line);
    assert(text.subrange(0, line.len() as int) =~= line);
    let behind = text.skip(line.len() as int);
    let end = if spec_opens(line) {
        lemma_opens_at(line);
        lemma_fenced(behind, spec_ticks(line));
        line.len() + spec_fenced(behind, spec_ticks(line))
    } else {
        line.len() + 1
    } as int;
    if end <= text.len() {
        let rest = text.skip(end);
        assert forall|from: int, to: int| #[trigger]
            spec_line_at(rest, from, to) implies !spec_svg_line(rest.subrange(from, to)) by {
            lemma_svg_line(rest.subrange(from, to));
            if from < to {
                if from == 0 {
                    assert(rest[0] != '\n');
                    if spec_opens(line) {
                        assert(rest[0] == behind[end - line.len()]);
                    } else {
                        assert(text[end - 1] == '\n');
                    }
                } else {
                    assert(rest[from - 1] == text[end + from - 1]);
                }
                if to < rest.len() {
                    assert(rest[to] == text[end + to]);
                }
                assert forall|k: int| end + from <= k < end + to implies #[trigger] text[k]
                    != '\n' by {
                    assert(rest[k - end] == text[k]);
                }
                assert(spec_line_at(text, end + from, end + to));
                assert(rest.subrange(from, to) =~= text.subrange(end + from, end + to));
            }
        }
        lemma_without_a_drawing(rest);
        assert(text.take(end) + rest =~= text);
    }
}

/// DS-12. How much longer a text may become: by one, and not where something
/// follows its last fence.
proof fn lemma_no_longer(text: Seq<char>)
    ensures
        spec_without_drawings(text).len() <= text.len() + 1,
    decreases text.len(),
{
    let line = spec_line(text);
    lemma_line(text);
    lemma_svg_line(line);
    reveal_strlit("Drawing");
    if spec_opens(line) {
        let behind = text.skip(line.len() as int);
        lemma_opens_at(line);
        lemma_fenced(behind, spec_ticks(line));
        let end = (line.len() + spec_fenced(behind, spec_ticks(line))) as int;
        lemma_no_longer(text.skip(end));
        if end == text.len() {
            assert(spec_without_drawings(text.skip(end)) =~= text.skip(end)) by {
                assert(text.skip(end).len() == 0);
                assert(spec_line(text.skip(end)).len() == 0);
                lemma_line(text.skip(end));
                if spec_opens(spec_line(text.skip(end))) {
                    lemma_opens_at(spec_line(text.skip(end)));
                }
            }
        }
    } else if line.len() < text.len() {
        lemma_no_longer(text.skip(line.len() as int + 1));
    }
}

/// DS-12. What begins no fence is copied: a text of whole lines, of which none
/// opens one, goes ahead of whatever follows it.
proof fn lemma_copied_before(before: Seq<char>, rest: Seq<char>)
    requires
        before.len() > 0 ==> before.last() == '\n',
        !before.contains('`'),
    ensures
        spec_without_drawings(before + rest) == before + spec_without_drawings(rest),
    decreases before.len(),
{
    let text = before + rest;
    if before.len() == 0 {
        assert(text =~= rest);
        assert(before + spec_without_drawings(rest) =~= spec_without_drawings(rest));
    } else {
        let line = spec_line(before);
        let n = line.len() as int;
        lemma_line(before);
        assert(n < before.len());
        assert(before[n] == '\n');
        assert(text[n] == '\n');
        assert(spec_line_at(text, 0, n)) by {
            assert forall|k: int| 0 <= k < n implies #[trigger] text[k] != '\n' by {
                assert(text[k] == before[k]);
            }
        }
        lemma_line_is(text, n);
        assert(text.take(n) =~= line);
        if spec_opens(line) {
            lemma_opens_at(line);
            let spaces = spec_run(line, ' ') as int;
            assert(line[spaces] == '`');
            assert(before[spaces] == '`');
        }
        let left = before.skip(n + 1);
        assert forall|k: int| 0 <= k < left.len() implies #[trigger] left[k] != '`' by {
            assert(left[k] == before[n + 1 + k]);
        }
        if left.len() > 0 {
            assert(left.last() == before.last());
        }
        lemma_copied_before(left, rest);
        assert(text.skip(n + 1) =~= left + rest);
        assert(text.take(n + 1) + (left + spec_without_drawings(rest)) =~= before
            + spec_without_drawings(rest));
    }
}

/// DS-12, by places: whether no whole line of a text closes a fence of so many
/// backticks.
pub closed spec fn spec_left_open(inside: Seq<char>, ticks: int) -> bool {
    forall|from: int, to: int| #[trigger]
        spec_line_at(inside, from, to) ==> !spec_closing_line(inside.subrange(from, to), ticks)
}

/// DS-12. A fence takes in its lines and the first that closes it.
proof fn lemma_fenced_to(inside: Seq<char>, close: Seq<char>, after: Seq<char>, ticks: nat)
    requires
        ticks >= 3,
        inside.len() > 0 ==> inside[0] == '\n',
        spec_left_open(inside, ticks as int),
        close.len() == 0 ==> after.len() == 0,
        close.len() > 0 ==> {
            &&& inside.len() > 0 && inside.last() == '\n'
            &&& !close.contains('\n')
            &&& spec_closing_line(close, ticks as int)
        },
        after.len() > 0 ==> after[0] == '\n',
    ensures
        spec_fenced(inside + close + after, ticks) == inside.len() + close.len(),
    decreases inside.len(),
{
    let text = inside + close + after;
    if inside.len() > 0 {
        let first = inside.drop_first();
        let rest = text.drop_first();
        assert(text[0] == '\n');
        if inside.len() == 1 {
            assert(rest =~= close + after);
            assert(spec_line_at(rest, 0, close.len() as int)) by {
                assert forall|k: int| 0 <= k < close.len() implies #[trigger] rest[k] != '\n' by {
                    assert(rest[k] == close[k]);
                }
            }
            lemma_line_is(rest, close.len() as int);
            assert(rest.take(close.len() as int) =~= close);
            if close.len() > 0 {
                lemma_closes(close, ticks);
            }
        } else {
            let line = spec_line(first);
            let n = line.len() as int;
            lemma_line(first);
            assert(spec_line_at(inside, 1, 1 + n)) by {
                assert forall|k: int| 1 <= k < 1 + n implies #[trigger] inside[k] != '\n' by {
                    assert(first[k - 1] == inside[k]);
                }
                if n < first.len() {
                    assert(first[n] == inside[n + 1]);
                }
            }
            assert(inside.subrange(1, 1 + n) =~= line);
            lemma_closes(line, ticks);
            if close.len() > 0 {
                assert(first.last() == '\n');
                assert(n < first.len());
            }
            assert(spec_line_at(rest, 0, n)) by {
                assert forall|k: int| 0 <= k < n implies #[trigger] rest[k] != '\n' by {
                    assert(rest[k] == first[k]);
                }
                if n < first.len() {
                    assert(rest[n] == first[n]);
                } else {
                    assert(rest.len() == n);
                }
            }
            lemma_line_is(rest, n);
            assert(rest.take(n) =~= line);
            if n < first.len() {
                let left = inside.skip(1 + n);
                assert(left[0] == first[n]);
                assert forall|from: int, to: int| #[trigger]
                    spec_line_at(left, from, to) implies !spec_closing_line(
                    left.subrange(from, to),
                    ticks as int,
                ) by {
                    lemma_closes(left.subrange(from, to), ticks);
                    if from < to {
                        assert(left[from] != '\n');
                        assert(left[from - 1] == inside[n + from]);
                        if to < left.len() {
                            assert(left[to] == inside[1 + n + to]);
                        }
                        assert forall|k: int|
                            1 + n + from <= k < 1 + n + to implies #[trigger] inside[k] != '\n' by {
                            assert(left[k - 1 - n] == inside[k]);
                        }
                        assert(spec_line_at(inside, 1 + n + from, 1 + n + to));
                        assert(left.subrange(from, to) =~= inside.subrange(
                            1 + n + from,
                            1 + n + to,
                        ));
                    }
                }
                lemma_fenced_to(left, close, after, ticks);
                assert(text.skip(1 + n) =~= left + close + after);
            }
        }
    }
}

/// DS-12. The first line of a text that is one line and what follows it.
proof fn lemma_first_line(line: Seq<char>, behind: Seq<char>)
    requires
        !line.contains('\n'),
        behind.len() > 0 ==> behind[0] == '\n',
    ensures
        spec_line(line + behind) == line,
{
    let text = line + behind;
    let n = line.len() as int;
    assert forall|k: int| 0 <= k < n implies #[trigger] text[k] != '\n' by {
        assert(text[k] == line[k]);
    }
    lemma_line_is(text, n);
    assert(text.take(n) =~= line);
}

/// DS-12. A text whose first line opens a fence, by where that ends.
proof fn lemma_read_a_fence(text: Seq<char>, end: int)
    requires
        spec_opens(spec_line(text)),
        end == spec_line(text).len() + spec_fenced(
            text.skip(spec_line(text).len() as int),
            spec_ticks(spec_line(text)),
        ),
    ensures
        spec_without_drawings(text) == if spec_tagged_svg(spec_line(text)) {
            "Drawing"@ + spec_without_drawings(text.skip(end))
        } else {
            text.take(end) + spec_without_drawings(text.skip(end))
        },
{
}

/// DS-12. A text whose first line opens no fence, by where that ends.
proof fn lemma_read_a_line(text: Seq<char>)
    requires
        !spec_opens(spec_line(text)),
    ensures
        ({
            let to = spec_line(text).len() as int;
            let end = if to < text.len() {
                to + 1
            } else {
                to
            };
            spec_without_drawings(text) == text.take(end) + spec_without_drawings(text.skip(end))
        }),
{
    lemma_line(text);
    let to = spec_line(text).len() as int;
    if to == text.len() {
        lemma_no_backtick(text.skip(to));
        assert(text.take(to) + text.skip(to) =~= text);
    }
}

/// DS-12. A text that begins with a fence, by its parts.
proof fn lemma_a_fence_first(
    open: Seq<char>,
    behind: Seq<char>,
    fenced: int,
    spaces: int,
    ticks: int,
)
    requires
        !open.contains('\n'),
        spec_fence_at(open, spaces, ticks),
        behind.len() > 0 ==> behind[0] == '\n',
        spec_fenced(behind, ticks as nat) == fenced,
    ensures
        spec_without_drawings(open + behind) == if spec_svg_line(open) {
            "Drawing"@ + spec_without_drawings(behind.skip(fenced))
        } else {
            (open + behind.take(fenced)) + spec_without_drawings(behind.skip(fenced))
        },
{
    hide(spec_without_drawings);
    hide(spec_fence_at);
    let text = open + behind;
    let n = open.len() as int;
    lemma_first_line(open, behind);
    lemma_fence_by_places(open, spaces, ticks);
    lemma_svg_line(open);
    lemma_fenced(behind, ticks as nat);
    assert(text.skip(n) =~= behind);
    lemma_read_a_fence(text, n + fenced);
    assert(text.skip(n + fenced) =~= behind.skip(fenced));
    assert(text.take(n + fenced) =~= open + behind.take(fenced));
}

/// Five texts one after the other, grouped in two ways.
proof fn lemma_regrouped(a: Seq<char>, b: Seq<char>, c: Seq<char>, d: Seq<char>, e: Seq<char>)
    ensures
        a + b + c + d + e == a + (b + (c + d + e)),
        a + b + c + d + e == a + ((b + (c + d)) + e),
{
    assert(a + b + c + d + e =~= a + (b + (c + d + e)));
    assert(a + b + c + d + e =~= a + ((b + (c + d)) + e));
}

/// DS-12. The rule once more, by a message's parts: ahead of a fence stand whole
/// lines without a backtick, or nothing; then comes its opening line, then what
/// is inside from the line break on, in which no line closes it, and then the
/// line that does, or the end of the message. A drawing's fence is the one word,
/// any other stays, and what follows is read as if it stood alone.
pub proof fn lemma_ds12_a_fence_among_its_neighbours(
    before: Seq<char>,
    open: Seq<char>,
    inside: Seq<char>,
    close: Seq<char>,
    after: Seq<char>,
    spaces: int,
    ticks: int,
)
    requires
        before.len() > 0 ==> before.last() == '\n',
        !before.contains('`'),
        !open.contains('\n'),
        spec_fence_at(open, spaces, ticks),
        inside.len() > 0 ==> inside[0] == '\n',
        spec_left_open(inside, ticks),
        close.len() == 0 ==> after.len() == 0,
        close.len() > 0 ==> {
            &&& inside.len() > 0 && inside.last() == '\n'
            &&& !close.contains('\n')
            &&& spec_closing_line(close, ticks)
        },
        after.len() > 0 ==> after[0] == '\n',
    ensures
        spec_without_drawings(before + open + inside + close + after) == if spec_svg_line(open) {
            before + "Drawing"@ + spec_without_drawings(after)
        } else {
            before + open + inside + close + spec_without_drawings(after)
        },
{
    hide(spec_without_drawings);
    let behind = inside + close + after;
    let fenced = (inside.len() + close.len()) as int;
    let read = spec_without_drawings(after);
    lemma_fenced_to(inside, close, after, ticks as nat);
    lemma_a_fence_first(open, behind, fenced, spaces, ticks);
    lemma_copied_before(before, open + behind);
    assert(behind.skip(fenced) =~= after);
    assert(behind.take(fenced) =~= inside + close);
    lemma_regrouped(before, open, inside, close, after);
    lemma_regrouped(before, open, inside, close, read);
    assert(before + ("Drawing"@ + read) =~= before + "Drawing"@ + read);
}

/// DS-12. A text without a backtick has no fence.
proof fn lemma_no_backtick(text: Seq<char>)
    requires
        !text.contains('`'),
    ensures
        spec_without_drawings(text) == text,
        spec_left_open(text, 3),
        spec_left_open(text, 4),
{
    assert forall|from: int, to: int, spaces: int, ticks: int|
        #![trigger spec_line_at(text, from, to), spec_fence_at(text.subrange(from, to), spaces, ticks)]
        spec_line_at(text, from, to) implies !spec_fence_at(
        text.subrange(from, to),
        spaces,
        ticks,
    ) by {
        let line = text.subrange(from, to);
        if spec_fence_at(line, spaces, ticks) {
            assert(line[spaces] == '`');
            assert(text[from + spaces] == '`');
        }
    }
    lemma_without_a_drawing(text);
}

/// DS-12. A text of one line that opens no drawing's fence stays.
proof fn lemma_one_line(text: Seq<char>)
    requires
        !text.contains('\n'),
        !(spec_opens(text) && spec_tagged_svg(text)),
    ensures
        spec_without_drawings(text) == text,
{
    lemma_svg_line(text);
    assert forall|from: int, to: int| #[trigger]
        spec_line_at(text, from, to) implies !spec_svg_line(text.subrange(from, to)) by {
        if from > 0 {
            assert(text[from - 1] == '\n');
        }
        if to < text.len() {
            assert(text[to] == '\n');
        }
        assert(text.subrange(from, to) =~= text);
    }
    lemma_without_a_drawing(text);
}

/// DS-12. One line, that closes no fence, leaves it open.
proof fn lemma_one_inside(inside: Seq<char>, ticks: int)
    requires
        inside.len() >= 2,
        inside[0] == '\n',
        inside.last() == '\n',
        forall|k: int| 1 <= k < inside.len() - 1 ==> #[trigger] inside[k] != '\n',
        !spec_closing_line(inside.subrange(1, inside.len() - 1), ticks),
    ensures
        spec_left_open(inside, ticks),
{
    assert forall|from: int, to: int| #[trigger]
        spec_line_at(inside, from, to) implies !spec_closing_line(
        inside.subrange(from, to),
        ticks,
    ) by {
        if from < to {
            assert(inside[from] != '\n');
            if from > 1 {
                assert(inside[from - 1] == '\n');
            }
            if to < inside.len() - 1 {
                assert(inside[to] == '\n');
            }
            assert(inside[to - 1] != '\n');
        }
    }
}

/// DS-12, in values: what a body reads as. An empty one; a drawing between two
/// lines; one that nothing closes, in capitals; one with everything a fence may
/// have, three spaces before it, a second word, line breaks of Windows, and more
/// backticks and a tab at its end; one of four backticks, which three do not
/// close, and one that backticks with a word behind them do not;
/// Mermaid's code, which stays, before a drawing; and a fence that shows how to
/// write one, which stays whole. Then lines that open no drawing's fence: with
/// four spaces, two backticks, a longer word, a backtick behind, tildes, a
/// quotation's mark, another first word, and code within a line.
pub proof fn lemma_ds12_bodies_in_values()
    ensures
        ({
            let reads = |body: &str, text: &str| spec_without_drawings(body@) == text@;
            &&& reads("", "")
            &&& reads("a\n```svg\n<svg/>\n```\nb", "a\nDrawing\nb")
            &&& reads("```SVG\n<svg/>\n", "Drawing")
            &&& reads("   ``` svg x\r\n<svg/>\r\n````\t\r\nb", "Drawing\nb")
            &&& reads("````svg\n```\n````", "Drawing")
            &&& reads("```svg\n``` x\n```", "Drawing")
            &&& reads("```mermaid\npie\n```\n```svg\n<svg/>\n```", "```mermaid\npie\n```\nDrawing")
            &&& reads("````md\n```svg\n````\nb", "````md\n```svg\n````\nb")
            &&& reads("    ```svg", "    ```svg")
            &&& reads("``svg", "``svg")
            &&& reads("```svgz", "```svgz")
            &&& reads("```svg`", "```svg`")
            &&& reads("~~~svg", "~~~svg")
            &&& reads("> ```svg", "> ```svg")
            &&& reads("```html svg", "```html svg")
            &&& reads("a ```svg```", "a ```svg```")
        }),
{
    reveal_strlit("");
    lemma_no_backtick(""@);
    lemma_ds12_between_two_lines();
    lemma_ds12_left_open();
    lemma_ds12_with_all_it_may_have();
    lemma_ds12_of_four_backticks();
    lemma_ds12_with_a_word_after_backticks();
    lemma_ds12_after_mermaid();
    lemma_ds12_within_a_fence();
    lemma_ds12_lines_in_values();
}

/// DS-12, in values: a drawing between two lines.
proof fn lemma_ds12_between_two_lines()
    ensures
        spec_without_drawings("a\n```svg\n<svg/>\n```\nb"@) == "a\nDrawing\nb"@,
{
    hide(spec_without_drawings);
    hide(spec_left_open);
    reveal_strlit("Drawing");
    reveal_strlit("a\n");
    reveal_strlit("```svg");
    reveal_strlit("\n<svg/>\n");
    reveal_strlit("```");
    reveal_strlit("\nb");
    reveal_strlit("a\n```svg\n<svg/>\n```\nb");
    reveal_strlit("a\nDrawing\nb");
    let (before, open, inside, close, after) = ("a\n"@, "```svg"@, "\n<svg/>\n"@, "```"@, "\nb"@);
    assert(spec_fence_at(open, 0, 3));
    assert(spec_svg_at(open, 0, 3, 3));
    assert(spec_fence_at(close, 0, 3));
    assert(spec_closing_line(close, 3));
    lemma_no_backtick(inside);
    lemma_no_backtick(after);
    lemma_ds12_a_fence_among_its_neighbours(before, open, inside, close, after, 0, 3);
    assert("a\n```svg\n<svg/>\n```\nb"@ =~= before + open + inside + close + after);
    assert("a\nDrawing\nb"@ =~= before + "Drawing"@ + after);
}

/// DS-12, in values: a drawing that nothing closes, in capitals.
proof fn lemma_ds12_left_open()
    ensures
        spec_without_drawings("```SVG\n<svg/>\n"@) == "Drawing"@,
{
    hide(spec_without_drawings);
    hide(spec_left_open);
    reveal_strlit("");
    reveal_strlit("```SVG");
    reveal_strlit("\n<svg/>\n");
    reveal_strlit("```SVG\n<svg/>\n");
    reveal_strlit("Drawing");
    let (before, open, inside, close, after) = (""@, "```SVG"@, "\n<svg/>\n"@, ""@, ""@);
    assert(spec_fence_at(open, 0, 3));
    assert(spec_svg_at(open, 0, 3, 3));
    lemma_no_backtick(inside);
    lemma_no_backtick(after);
    lemma_ds12_a_fence_among_its_neighbours(before, open, inside, close, after, 0, 3);
    assert("```SVG\n<svg/>\n"@ =~= before + open + inside + close + after);
    assert("Drawing"@ =~= before + "Drawing"@ + after);
}

/// DS-12, in values: a drawing with everything a fence may have.
proof fn lemma_ds12_with_all_it_may_have()
    ensures
        spec_without_drawings("   ``` svg x\r\n<svg/>\r\n````\t\r\nb"@) == "Drawing\nb"@,
{
    hide(spec_without_drawings);
    hide(spec_left_open);
    reveal_strlit("Drawing");
    reveal_strlit("");
    reveal_strlit("   ``` svg x\r");
    reveal_strlit("\n<svg/>\r\n");
    reveal_strlit("````\t\r");
    reveal_strlit("\nb");
    reveal_strlit("   ``` svg x\r\n<svg/>\r\n````\t\r\nb");
    reveal_strlit("Drawing\nb");
    let (before, open, inside, close, after) = (
        ""@,
        "   ``` svg x\r"@,
        "\n<svg/>\r\n"@,
        "````\t\r"@,
        "\nb"@,
    );
    assert(spec_fence_at(open, 3, 3));
    assert(spec_svg_at(open, 3, 3, 7));
    assert(spec_fence_at(close, 0, 4));
    assert(spec_closing_line(close, 3));
    lemma_no_backtick(inside);
    lemma_no_backtick(after);
    lemma_ds12_a_fence_among_its_neighbours(before, open, inside, close, after, 3, 3);
    assert("   ``` svg x\r\n<svg/>\r\n````\t\r\nb"@ =~= before + open + inside + close + after);
    assert("Drawing\nb"@ =~= before + "Drawing"@ + after);
}

/// DS-12, in values: a drawing whose fence has four backticks.
proof fn lemma_ds12_of_four_backticks()
    ensures
        spec_without_drawings("````svg\n```\n````"@) == "Drawing"@,
{
    hide(spec_without_drawings);
    hide(spec_left_open);
    reveal_strlit("");
    reveal_strlit("````svg");
    reveal_strlit("\n```\n");
    reveal_strlit("````");
    reveal_strlit("````svg\n```\n````");
    reveal_strlit("Drawing");
    let (before, open, inside, close, after) = (""@, "````svg"@, "\n```\n"@, "````"@, ""@);
    assert(spec_fence_at(open, 0, 4));
    assert(spec_svg_at(open, 0, 4, 4));
    assert(spec_fence_at(close, 0, 4));
    assert(spec_closing_line(close, 4));
    let line = inside.subrange(1, inside.len() - 1);
    assert(spec_fence_at(line, 0, 3));
    lemma_fence_by_places(line, 0, 3);
    lemma_closes(line, 4);
    lemma_one_inside(inside, 4);
    lemma_no_backtick(after);
    lemma_ds12_a_fence_among_its_neighbours(before, open, inside, close, after, 0, 4);
    assert("````svg\n```\n````"@ =~= before + open + inside + close + after);
    assert("Drawing"@ =~= before + "Drawing"@ + after);
}

/// DS-12, in values: backticks with a word behind them close nothing.
proof fn lemma_ds12_with_a_word_after_backticks()
    ensures
        spec_without_drawings("```svg\n``` x\n```"@) == "Drawing"@,
{
    hide(spec_without_drawings);
    hide(spec_left_open);
    reveal_strlit("");
    reveal_strlit("```svg");
    reveal_strlit("\n``` x\n");
    reveal_strlit("```");
    reveal_strlit("```svg\n``` x\n```");
    reveal_strlit("Drawing");
    let (before, open, inside, close, after) = (""@, "```svg"@, "\n``` x\n"@, "```"@, ""@);
    assert(spec_fence_at(open, 0, 3));
    assert(spec_svg_at(open, 0, 3, 3));
    assert(spec_fence_at(close, 0, 3));
    assert(spec_closing_line(close, 3));
    let line = inside.subrange(1, inside.len() - 1);
    assert(spec_fence_at(line, 0, 3));
    lemma_fence_by_places(line, 0, 3);
    assert(spec_info(line)[1] == 'x');
    lemma_closes(line, 3);
    lemma_one_inside(inside, 3);
    lemma_no_backtick(after);
    lemma_ds12_a_fence_among_its_neighbours(before, open, inside, close, after, 0, 3);
    assert("```svg\n``` x\n```"@ =~= before + open + inside + close + after);
    assert("Drawing"@ =~= before + "Drawing"@ + after);
}

/// DS-12, in values: a drawing behind the end of another fence.
proof fn lemma_ds12_behind_a_line_break()
    ensures
        spec_without_drawings("\n```svg\n<svg/>\n```"@) == "\nDrawing"@,
{
    hide(spec_without_drawings);
    hide(spec_left_open);
    reveal_strlit("Drawing");
    reveal_strlit("\n");
    reveal_strlit("```svg");
    reveal_strlit("\n<svg/>\n");
    reveal_strlit("```");
    reveal_strlit("");
    reveal_strlit("\n```svg\n<svg/>\n```");
    reveal_strlit("\nDrawing");
    let (before, open, inside, close, after) = ("\n"@, "```svg"@, "\n<svg/>\n"@, "```"@, ""@);
    assert(spec_fence_at(open, 0, 3));
    assert(spec_svg_at(open, 0, 3, 3));
    assert(spec_fence_at(close, 0, 3));
    assert(spec_closing_line(close, 3));
    lemma_no_backtick(inside);
    lemma_no_backtick(after);
    lemma_ds12_a_fence_among_its_neighbours(before, open, inside, close, after, 0, 3);
    assert("\n```svg\n<svg/>\n```"@ =~= before + open + inside + close + after);
    assert("\nDrawing"@ =~= before + "Drawing"@ + after);
}

/// DS-12, in values: Mermaid's code before a drawing.
proof fn lemma_ds12_after_mermaid()
    ensures
        spec_without_drawings("```mermaid\npie\n```\n```svg\n<svg/>\n```"@)
            == "```mermaid\npie\n```\nDrawing"@,
{
    hide(spec_without_drawings);
    hide(spec_left_open);
    lemma_ds12_behind_a_line_break();
    reveal_strlit("\nDrawing");
    reveal_strlit("");
    reveal_strlit("```mermaid");
    reveal_strlit("\npie\n");
    reveal_strlit("```");
    reveal_strlit("\n```svg\n<svg/>\n```");
    reveal_strlit("```mermaid\npie\n```\n```svg\n<svg/>\n```");
    reveal_strlit("```mermaid\npie\n```\nDrawing");
    let (before, open, inside, close, after) = (
        ""@,
        "```mermaid"@,
        "\npie\n"@,
        "```"@,
        "\n```svg\n<svg/>\n```"@,
    );
    assert(spec_fence_at(open, 0, 3));
    lemma_svg_line(open);
    assert forall|spaces: int, ticks: int, at: int|
        !#[trigger] spec_svg_at(open, spaces, ticks, at) by {
        if spec_fence_at(open, spaces, ticks) {
            lemma_fence_by_places(open, spaces, ticks);
            lemma_fence_by_places(open, 0, 3);
            assert(open[3] == 'm');
        }
    }
    assert(spec_fence_at(close, 0, 3));
    assert(spec_closing_line(close, 3));
    lemma_no_backtick(inside);
    lemma_ds12_a_fence_among_its_neighbours(before, open, inside, close, after, 0, 3);
    assert("```mermaid\npie\n```\n```svg\n<svg/>\n```"@ =~= before + open + inside + close + after);
    assert("```mermaid\npie\n```\nDrawing"@ =~= before + open + inside + close + "\nDrawing"@);
}

/// DS-12, in values: a fence within another.
proof fn lemma_ds12_within_a_fence()
    ensures
        spec_without_drawings("````md\n```svg\n````\nb"@) == "````md\n```svg\n````\nb"@,
{
    hide(spec_without_drawings);
    hide(spec_left_open);
    reveal_strlit("");
    reveal_strlit("````md");
    reveal_strlit("\n```svg\n");
    reveal_strlit("````");
    reveal_strlit("\nb");
    reveal_strlit("````md\n```svg\n````\nb");
    let (before, open, inside, close, after) = (""@, "````md"@, "\n```svg\n"@, "````"@, "\nb"@);
    assert(spec_fence_at(open, 0, 4));
    lemma_svg_line(open);
    assert(open.len() == 6);
    assert forall|spaces: int, ticks: int, at: int|
        !#[trigger] spec_svg_at(open, spaces, ticks, at) by {
        if spec_fence_at(open, spaces, ticks) {
            lemma_fence_by_places(open, spaces, ticks);
            lemma_fence_by_places(open, 0, 4);
        }
    }
    assert(spec_fence_at(close, 0, 4));
    assert(spec_closing_line(close, 4));
    let line = inside.subrange(1, inside.len() - 1);
    assert(spec_fence_at(line, 0, 3));
    lemma_fence_by_places(line, 0, 3);
    lemma_closes(line, 4);
    lemma_one_inside(inside, 4);
    lemma_no_backtick(after);
    lemma_ds12_a_fence_among_its_neighbours(before, open, inside, close, after, 0, 4);
    assert("````md\n```svg\n````\nb"@ =~= before + open + inside + close + after);
    assert("````md\n```svg\n````\nb"@ =~= before + open + inside + close + after);
}

/// DS-12. The lines in values that open no drawing's fence.
proof fn lemma_ds12_lines_in_values()
    ensures
        ({
            let stays = |body: &str| spec_without_drawings(body@) == body@;
            &&& stays("    ```svg")
            &&& stays("``svg")
            &&& stays("```svgz")
            &&& stays("```svg`")
            &&& stays("~~~svg")
            &&& stays("> ```svg")
            &&& stays("```html svg")
            &&& stays("a ```svg```")
        }),
{
    reveal_strlit("    ```svg");
    lemma_stays("    ```svg"@);
    reveal_strlit("``svg");
    lemma_stays("``svg"@);
    reveal_strlit("```svgz");
    lemma_stays("```svgz"@);
    reveal_strlit("```svg`");
    lemma_stays("```svg`"@);
    reveal_strlit("~~~svg");
    lemma_stays("~~~svg"@);
    reveal_strlit("> ```svg");
    lemma_stays("> ```svg"@);
    reveal_strlit("```html svg");
    lemma_stays("```html svg"@);
    reveal_strlit("a ```svg```");
    lemma_stays("a ```svg```"@);
}

/// DS-12. A line that opens no drawing's fence by places stays. A fence of such
/// a line would have at most three spaces, and its first backticks up to the
/// first other character.
proof fn lemma_stays(line: Seq<char>)
    requires
        !line.contains('\n'),
        line.len() >= 5,
        ({
            // No backtick where a fence has one.
            ||| line[0] != ' ' && line[0] != '`'
            ||| line[0] == ' ' && line[1] == ' ' && line[2] == ' ' && line[3] == ' '
            ||| line[0] == '`' && line[1] == '`' && line[2]
                != '`'
            // Three backticks, and behind them no lone word of the tag.
            ||| {
                &&& line[0] == '`' && line[1] == '`' && line[2] == '`' && line[3] != '`'
                &&& !spec_blank(line[3])
                &&& {
                    ||| line[3] != 's' && line[3] != 'S'
                    ||| line.len() > 6 && !spec_blank(line[6])
                }
            }
        }),
    ensures
        spec_without_drawings(line) == line,
{
    assert forall|spaces: int, ticks: int, at: int|
        !#[trigger] spec_svg_at(line, spaces, ticks, at) by {
        if spec_svg_at(line, spaces, ticks, at) {
            assert(line[spaces] == '`' && line[spaces + 1] == '`' && line[spaces + 2] == '`');
            if spaces > 0 {
                assert(line[0] == ' ');
            } else {
                if ticks > 3 {
                    assert(line[3] == '`');
                }
                if at > 3 {
                    assert(spec_blank(line[3]));
                }
            }
        }
    }
    lemma_svg_line(line);
    lemma_one_line(line);
}

} // verus!
