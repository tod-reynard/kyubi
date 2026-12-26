// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A formatted message on one line, as the quote over a reply shows it
//! (D696).
//!
//! Component 184 of [verification.md](../../../docs/verification.md), "A
//! message on one line", properties OL-1 to OL-8. The sanitizer
//! ([`crate::rich_text`]) says what of a message may be shown, as a tree of
//! blocks and inlines. A line has no room for blocks and nothing on it can be
//! opened, so [`rich_line`] writes that tree out as a row of [`LinePart`]s:
//! the text and the images in their order, with the styles that a line keeps
//! and a space where one block ends and the next begins.
//!
//! What a reader would have to open stays closed: a text or an image inside a
//! spoiler says that it is hidden, and of a `details` only its own summary is
//! on the line, the first `summary` that is its child, as in browsers. A
//! quotation is somebody else's words and is left out, a table is one part
//! that says so, and of a code block there is its first line.
//!
//! Where the parts show nothing, [`RichLine::shows`] says why: the message has
//! nothing to draw and is itself drawn from its plain body, or it has, and
//! the line left it out. The second must never fall back to the plain body,
//! which holds what a `details` folds away.
//!
//! A text part names the input text it comes from and how many of its bytes
//! are kept; the shell slices the text there, on a character boundary, and
//! makes one space of each run of white space, a [`LinePart::Space`] and the
//! white space at the ends of the texts beside it included.
//!
//! The specification reads the tokens by position and not as a run over them:
//! `spec_nodes` says which nodes hold a position, `spec_part` what the token
//! there gives, `spec_row` the parts one after another, and `spec_line` how
//! much of them the limits let through.
use crate::rich_text::{HtmlToken, Kind, KindModel, RichText, RichToken, RichTokenModel};
#[cfg(verus_only)]
use crate::rich_text::{
    Limits, Theme, lemma_hs5_a_cut_is_at_a_character_boundary,
    lemma_hs9_a_token_from_inside_a_spoiler, spec_ascii_space, spec_cut, spec_draws,
    spec_input_open, spec_is_inline, spec_models, spec_nothing_to_draw, spec_output_open,
    spec_sanitized_ok, spec_source, spec_text_bytes, spec_token_text,
};
use vstd::prelude::*;

verus! {

/// The most UTF-8 bytes of text a line holds. A proposed value (D696).
pub const LINE_MAX_TEXT: usize = 512;

/// The most parts a line holds. A proposed value (D696).
pub const LINE_MAX_PARTS: usize = 128;

// ---- The parts, as spec values ----
/// A part of a line, as a spec value.
pub ghost enum LinePartModel {
    /// The first `len` bytes of the input text at `source`.
    Text {
        /// The position of the input text.
        source: int,
        /// How many of its UTF-8 bytes are kept.
        len: int,
        /// How it is drawn.
        style: LineStyle,
    },
    /// The image at `at` of the sanitizer's tokens.
    Image {
        /// Its position among the tokens.
        at: int,
        /// How it is drawn.
        style: LineStyle,
    },
    /// A table.
    Table {
        /// How it is drawn.
        style: LineStyle,
    },
    /// A space where a block or a line ends.
    Space {
        /// Whether both sides of it are inside a spoiler.
        spoiler: bool,
    },
}

/// The models of a list of parts.
pub open spec fn spec_part_models(parts: Seq<LinePart>) -> Seq<LinePartModel> {
    Seq::new(parts.len(), |i: int| parts[i]@)
}

/// OL-2. Whether a part is drawn as something hidden.
pub open spec fn spec_part_covered(part: LinePartModel) -> bool {
    match part {
        LinePartModel::Text { style, .. } => style.spoiler,
        LinePartModel::Image { style, .. } => style.spoiler,
        LinePartModel::Table { style } => style.spoiler,
        LinePartModel::Space { spoiler } => spoiler,
    }
}

/// OL-4. How many bytes of text a part holds.
pub open spec fn spec_part_text(part: LinePartModel) -> int {
    match part {
        LinePartModel::Text { len, .. } => len,
        _ => 0,
    }
}

/// OL-4. How many bytes of text a list of parts holds.
pub open spec fn spec_text_sum(parts: Seq<LinePartModel>) -> int
    decreases parts.len(),
{
    if parts.len() == 0 {
        0
    } else {
        spec_text_sum(parts.drop_last()) + spec_part_text(parts.last())
    }
}

// ---- Which nodes hold a position ----
/// A node of the sanitizer's tree that is open at some position.
pub ghost struct Node {
    /// Its kind.
    pub kind: KindModel,
    /// The position of its `Open` among the tokens.
    pub at: int,
}

/// The nodes that hold the position `upto`, outermost first: those that the
/// first `upto` tokens open and don't close. A `Close` with nothing open is
/// passed over; the sanitizer never writes one.
pub closed spec fn spec_nodes(tokens: Seq<RichTokenModel>, upto: int) -> Seq<Node>
    decreases upto,
{
    if upto <= 0 {
        Seq::empty()
    } else {
        let before = spec_nodes(tokens, upto - 1);
        match tokens[upto - 1] {
            RichTokenModel::Open { kind, .. } => before.push(Node { kind, at: upto - 1 }),
            RichTokenModel::Close => if before.len() == 0 {
                before
            } else {
                before.drop_last()
            },
            _ => before,
        }
    }
}

/// OL-2. Where the innermost Matrix link among these nodes starts.
pub closed spec fn spec_mention(nodes: Seq<Node>) -> Option<usize>
    decreases nodes.len(),
{
    if nodes.len() == 0 {
        None
    } else if nodes.last().kind is MatrixLink {
        Some(nodes.last().at as usize)
    } else {
        spec_mention(nodes.drop_last())
    }
}

/// OL-2 and the other styles. How what stands inside these nodes is drawn:
/// each style exactly when one of them gives it, however many are inside it,
/// and the link that a mention is of.
pub closed spec fn spec_style(nodes: Seq<Node>) -> LineStyle {
    LineStyle {
        bold: exists|i: int| 0 <= i < nodes.len() && (#[trigger] nodes[i]).kind is Bold,
        italic: exists|i: int| 0 <= i < nodes.len() && (#[trigger] nodes[i]).kind is Italic,
        strike: exists|i: int| 0 <= i < nodes.len() && (#[trigger] nodes[i]).kind is Strike,
        code: exists|i: int|
            0 <= i < nodes.len() && ((#[trigger] nodes[i]).kind is Code
                || nodes[i].kind is CodeBlock),
        mention: spec_mention(nodes),
        spoiler: exists|i: int| 0 <= i < nodes.len() && (#[trigger] nodes[i]).kind is Spoiler,
    }
}

/// Where the node starts that the token at `q` stands directly in, if one
/// does.
pub closed spec fn spec_parent(tokens: Seq<RichTokenModel>, q: int) -> Option<int> {
    let nodes = spec_nodes(tokens, q);
    if nodes.len() == 0 {
        None
    } else {
        Some(nodes.last().at)
    }
}

/// OL-3. Whether no `summary` starts directly inside the `details` at `d`
/// before the one at `s`, which is then its own.
pub closed spec fn spec_first_summary(tokens: Seq<RichTokenModel>, d: int, s: int) -> bool {
    forall|q: int|
        d < q < s && #[trigger] spec_parent(tokens, q) == Some(d) ==> spec_kind_at(tokens, q)
            != Some(KindModel::Summary)
}

/// OL-3. Whether what stands directly inside the node at place `i` of these,
/// which are nodes of `tokens`, is left out: a quotation's content, a table's,
/// and a `details`' but for its own `summary`, the first that is its child.
pub closed spec fn spec_leaves_out(tokens: Seq<RichTokenModel>, nodes: Seq<Node>, i: int) -> bool {
    ||| nodes[i].kind is Quote
    ||| nodes[i].kind is Table
    ||| (nodes[i].kind is Details && !(i + 1 < nodes.len() && nodes[i + 1].kind is Summary
        && spec_first_summary(tokens, nodes[i].at, nodes[i + 1].at)))
}

/// OL-3. Whether what stands inside these nodes of `tokens` is left out.
pub closed spec fn spec_left_out(tokens: Seq<RichTokenModel>, nodes: Seq<Node>) -> bool {
    exists|i: int| 0 <= i < nodes.len() && #[trigger] spec_leaves_out(tokens, nodes, i)
}

/// OL-8. Where the outermost code block among these nodes starts.
pub closed spec fn spec_code_block(nodes: Seq<Node>) -> Option<int>
    decreases nodes.len(),
{
    if nodes.len() == 0 {
        None
    } else if spec_code_block(nodes.drop_last()) is Some {
        spec_code_block(nodes.drop_last())
    } else if nodes.last().kind is CodeBlock {
        Some(nodes.last().at)
    } else {
        None
    }
}

// ---- What a text shows ----
/// The bytes of the input text at `source`; none when there is no text.
pub open spec fn spec_bytes_at(input: Seq<HtmlToken>, source: int) -> Seq<u8> {
    if 0 <= source < input.len() {
        spec_text_bytes(input[source])
    } else {
        Seq::empty()
    }
}

/// OL-1. How many bytes of the input text at `source` a text token of `len`
/// bytes shows: `len`, where the text has that many and they end on a
/// character boundary, as the sanitizer's do, and none otherwise.
pub open spec fn spec_kept(input: Seq<HtmlToken>, source: int, len: int) -> int {
    let bytes = spec_bytes_at(input, source);
    if 0 <= len <= bytes.len() && vstd::utf8::is_char_boundary(bytes, len) {
        len
    } else {
        0
    }
}

/// Whether the first `upto` bytes of a text show anything but white space.
pub open spec fn spec_solid(bytes: Seq<u8>, upto: int) -> bool {
    exists|b: int| 0 <= b < upto && b < bytes.len() && !spec_ascii_space(#[trigger] bytes[b])
}

/// OL-8. Where the first line of a code block ends in a text of `len` bytes,
/// looked for from byte `at` on: at the first line break with something shown
/// before it, in this text or, as `shown` says, before it. `len` when it does
/// not end there.
pub closed spec fn spec_line_end(bytes: Seq<u8>, len: int, shown: bool, at: int) -> int
    decreases len - at,
{
    if at >= len {
        len
    } else if bytes[at] == 0x0a && (shown || spec_solid(bytes, at)) {
        at
    } else {
        spec_line_end(bytes, len, shown, at + 1)
    }
}

// ---- What a token gives ----
/// OL-8. Whether the token at `i` shows something of its own: an image or a
/// table, or a text that is not only white space, unless it is left out.
pub closed spec fn spec_shows_at(
    input: Seq<HtmlToken>,
    tokens: Seq<RichTokenModel>,
    i: int,
) -> bool {
    !spec_left_out(tokens, spec_nodes(tokens, i)) && match tokens[i] {
        RichTokenModel::Image { .. } => true,
        RichTokenModel::Open { kind, .. } => kind is Table,
        RichTokenModel::Text { source, len } => spec_solid(
            spec_bytes_at(input, source),
            spec_kept(input, source, len),
        ),
        _ => false,
    }
}

/// OL-8. Whether something shows between the code block's start `s` and `k`.
pub closed spec fn spec_shown_since(
    input: Seq<HtmlToken>,
    tokens: Seq<RichTokenModel>,
    s: int,
    k: int,
) -> bool {
    exists|i: int| s < i < k && #[trigger] spec_shows_at(input, tokens, i)
}

/// OL-8. Whether the first line of the code block that starts at `s` ends in
/// the token at `j`, if it had not before: a line break that follows something
/// shown, unless it is left out.
pub closed spec fn spec_breaks_line(
    input: Seq<HtmlToken>,
    tokens: Seq<RichTokenModel>,
    s: int,
    j: int,
) -> bool {
    !spec_left_out(tokens, spec_nodes(tokens, j)) && match tokens[j] {
        RichTokenModel::Break { .. } => spec_shown_since(input, tokens, s, j),
        RichTokenModel::Text { source, len } => {
            let bytes = spec_bytes_at(input, source);
            let kept = spec_kept(input, source, len);
            spec_line_end(bytes, kept, spec_shown_since(input, tokens, s, j), 0) < kept
        },
        _ => false,
    }
}

/// OL-8. Whether the first line of the code block that starts at `s` ended
/// before the token at `k`.
pub closed spec fn spec_line_over(
    input: Seq<HtmlToken>,
    tokens: Seq<RichTokenModel>,
    s: int,
    k: int,
) -> bool {
    exists|j: int| s < j < k && #[trigger] spec_breaks_line(input, tokens, s, j)
}

/// OL-1, OL-5, OL-8. How many bytes of the text token at `k` belong on the
/// line, which is not left out: all it shows, or in a code block those before
/// the end of its first line.
pub closed spec fn spec_text_shown(
    input: Seq<HtmlToken>,
    tokens: Seq<RichTokenModel>,
    k: int,
    source: int,
    len: int,
) -> int {
    let kept = spec_kept(input, source, len);
    match spec_code_block(spec_nodes(tokens, k)) {
        None => kept,
        Some(s) => spec_line_end(
            spec_bytes_at(input, source),
            kept,
            spec_shown_since(input, tokens, s, k),
            0,
        ),
    }
}

/// OL-1 to OL-3, OL-5, OL-8. The part that the token at `k` gives, if no
/// limit is in its way.
pub closed spec fn spec_part(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, k: int) -> Option<
    LinePartModel,
> {
    let nodes = spec_nodes(tokens, k);
    let style = spec_style(nodes);
    let over = match spec_code_block(nodes) {
        None => false,
        Some(s) => spec_line_over(input, tokens, s, k),
    };
    if spec_left_out(tokens, nodes) || over {
        None
    } else {
        match tokens[k] {
            RichTokenModel::Image { .. } => Some(LinePartModel::Image { at: k, style }),
            RichTokenModel::Open { kind, .. } => if kind is Table {
                Some(LinePartModel::Table { style })
            } else {
                None
            },
            RichTokenModel::Text { source, len } => {
                let shown = spec_text_shown(input, tokens, k, source, len);
                if shown > 0 {
                    Some(LinePartModel::Text { source, len: shown, style })
                } else {
                    None
                }
            },
            _ => None,
        }
    }
}

// ---- The parts one after another ----
/// OL-6. Whether a kind stands on lines of its own, or is a table's cell.
pub open spec fn spec_parts_lines(kind: KindModel) -> bool {
    match kind {
        KindModel::Paragraph
        | KindModel::Heading(_)
        | KindModel::Quote
        | KindModel::BulletList
        | KindModel::OrderedList { .. }
        | KindModel::Item
        | KindModel::CodeBlock
        | KindModel::Table
        | KindModel::Row
        | KindModel::Cell { .. }
        | KindModel::Caption
        | KindModel::Details
        | KindModel::Summary => true,
        _ => false,
    }
}

/// OL-6. Whether a block, a table's cell or a line starts or ends in the
/// token at `i`.
pub closed spec fn spec_divides(tokens: Seq<RichTokenModel>, i: int) -> bool {
    match tokens[i] {
        RichTokenModel::Open { kind, .. } => spec_parts_lines(kind),
        RichTokenModel::Close => {
            let nodes = spec_nodes(tokens, i);
            nodes.len() > 0 && spec_parts_lines(nodes.last().kind)
        },
        RichTokenModel::Break { .. } | RichTokenModel::Rule { .. } => true,
        _ => false,
    }
}

/// OL-6. Whether a space stands between the parts that the tokens at `j` and
/// `k` give, one after the other: something divides them after `j`, up to and
/// with `k`, which is itself the start of a block when it is a table.
pub closed spec fn spec_divided(tokens: Seq<RichTokenModel>, j: int, k: int) -> bool {
    exists|i: int| j < i <= k && #[trigger] spec_divides(tokens, i)
}

/// The last of the first `upto` tokens that gives a part, and -1 when none
/// does.
pub closed spec fn spec_last(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, upto: int) -> int
    decreases upto,
{
    if upto <= 0 {
        -1
    } else if spec_part(input, tokens, upto - 1) is Some {
        upto - 1
    } else {
        spec_last(input, tokens, upto - 1)
    }
}

/// OL-1, OL-5, OL-6. The parts of the first `upto` tokens, if there were no
/// limits: what each token gives, in order, with a space where a block or a
/// line ends between two of them.
pub closed spec fn spec_row(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, upto: int) -> Seq<
    LinePartModel,
>
    decreases upto,
{
    if upto <= 0 {
        Seq::empty()
    } else {
        let before = spec_row(input, tokens, upto - 1);
        match spec_part(input, tokens, upto - 1) {
            None => before,
            Some(part) => spec_with(
                before,
                part,
                spec_divided(tokens, spec_last(input, tokens, upto - 1), upto - 1),
            ),
        }
    }
}

/// OL-2, OL-6. These parts with one more, after a space when it is `divided`
/// from the last of them; never a space at the start. The space is hidden when
/// the parts on both sides of it are.
pub open spec fn spec_with(parts: Seq<LinePartModel>, part: LinePartModel, divided: bool) -> Seq<
    LinePartModel,
> {
    if divided && parts.len() > 0 {
        parts.push(
            LinePartModel::Space {
                spoiler: spec_part_covered(parts.last()) && spec_part_covered(part),
            },
        ).push(part)
    } else {
        parts.push(part)
    }
}

// ---- The limits ----
/// OL-4. Whether a line has room for these parts.
pub open spec fn spec_fits(parts: Seq<LinePartModel>) -> bool {
    parts.len() <= LINE_MAX_PARTS && spec_text_sum(parts) <= LINE_MAX_TEXT
}

/// OL-4, OL-5. How many of the first `n` parts of a row fit, from its start.
pub closed spec fn spec_most(row: Seq<LinePartModel>, n: int) -> int
    decreases n,
{
    if n <= 0 {
        0
    } else if spec_fits(row.take(n)) {
        n
    } else {
        spec_most(row, n - 1)
    }
}

/// OL-4, OL-5, OL-6. As much of a row as a line has room for: all of it when
/// it fits. Otherwise the parts from its start that do, then the start of the
/// text that did not, up to the last character boundary there is room for,
/// and no space at the end.
pub closed spec fn spec_cut_row(input: Seq<HtmlToken>, row: Seq<LinePartModel>) -> Seq<
    LinePartModel,
> {
    let n = spec_most(row, row.len() as int);
    if n == row.len() {
        row
    } else {
        let some = row.take(n);
        let bare = if n > 0 && some.last() is Space {
            some.drop_last()
        } else {
            some
        };
        match row[n] {
            LinePartModel::Text { source, len, style } => {
                let keep = spec_cut(
                    spec_bytes_at(input, source),
                    LINE_MAX_TEXT - spec_text_sum(some),
                );
                if n < LINE_MAX_PARTS && keep > 0 {
                    some.push(LinePartModel::Text { source, len: keep, style })
                } else {
                    bare
                }
            },
            _ => bare,
        }
    }
}

/// OL-1 to OL-6, OL-8. The whole message on one line, if there were no
/// limits.
pub closed spec fn spec_whole(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>) -> Seq<
    LinePartModel,
> {
    spec_row(input, tokens, tokens.len() as int)
}

/// OL-1 to OL-6, OL-8. The message on one line.
pub closed spec fn spec_line(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>) -> Seq<
    LinePartModel,
> {
    spec_cut_row(input, spec_whole(input, tokens))
}

/// OL-7. Whether a part shows something: an image, a table, or a text that is
/// not only white space.
pub closed spec fn spec_part_shows(input: Seq<HtmlToken>, part: LinePartModel) -> bool {
    match part {
        LinePartModel::Text { source, len, .. } => spec_solid(spec_bytes_at(input, source), len),
        LinePartModel::Image { .. } | LinePartModel::Table { .. } => true,
        LinePartModel::Space { .. } => false,
    }
}

/// OL-7. Whether no part shows anything.
pub closed spec fn spec_blank(input: Seq<HtmlToken>, parts: Seq<LinePartModel>) -> bool {
    forall|i: int| 0 <= i < parts.len() ==> !spec_part_shows(input, #[trigger] parts[i])
}

/// OL-7. What the line shows: the message's plain body where the sanitizer
/// had `nothing_to_draw`, whatever the parts are; else that something was left
/// out, where no part shows anything; else the parts.
pub closed spec fn spec_line_shows(
    nothing_to_draw: bool,
    input: Seq<HtmlToken>,
    parts: Seq<LinePartModel>,
) -> LineShows {
    if nothing_to_draw {
        LineShows::Body
    } else if spec_blank(input, parts) {
        LineShows::LeftOut
    } else {
        LineShows::Parts
    }
}

/// OL-2. The link that a part names as the mention it is of.
pub open spec fn spec_part_mention(part: LinePartModel) -> Option<usize> {
    match part {
        LinePartModel::Text { style, .. } => style.mention,
        LinePartModel::Image { style, .. } => style.mention,
        LinePartModel::Table { style } => style.mention,
        LinePartModel::Space { .. } => None,
    }
}

// ---- The rules a second time, by which nodes hold what ----
/// How many more nodes the first `upto` tokens open than they close.
pub closed spec fn spec_level(tokens: Seq<RichTokenModel>, upto: int) -> int
    decreases upto,
{
    if upto <= 0 {
        0
    } else {
        spec_level(tokens, upto - 1) + match tokens[upto - 1] {
            RichTokenModel::Open { .. } => 1int,
            RichTokenModel::Close => -1int,
            _ => 0int,
        }
    }
}

/// Whether the node that opens at `q` holds the position `k`: `k` comes after
/// it, and the level never came back in between to what it was before it.
pub closed spec fn spec_holds(tokens: Seq<RichTokenModel>, q: int, k: int) -> bool {
    &&& 0 <= q < k <= tokens.len()
    &&& tokens[q] is Open
    &&& forall|j: int| q < j <= k ==> #[trigger] spec_level(tokens, j) > spec_level(tokens, q)
}

/// The kind of the node that opens at `q`, if one does.
pub open spec fn spec_kind_at(tokens: Seq<RichTokenModel>, q: int) -> Option<KindModel> {
    match tokens[q] {
        RichTokenModel::Open { kind, .. } => Some(kind),
        _ => None,
    }
}

/// OL-3, said again. Whether a `details` that opens at `d` shows what it holds
/// at `k`: a `summary` in it, one level further in, holds that too, and every
/// `summary` that began at that level before `k` still does, so that none has
/// ended.
pub closed spec fn spec_in_its_summary(tokens: Seq<RichTokenModel>, d: int, k: int) -> bool {
    &&& exists|s: int|
        d < s && #[trigger] spec_holds(tokens, s, k) && spec_kind_at(tokens, s) == Some(
            KindModel::Summary,
        ) && spec_level(tokens, s) == spec_level(tokens, d) + 1
    &&& forall|r: int|
        d < r < k && #[trigger] spec_level(tokens, r) == spec_level(tokens, d) + 1 && spec_kind_at(
            tokens,
            r,
        ) == Some(KindModel::Summary) ==> spec_holds(tokens, r, k)
}

/// OL-8, said again. Whether the token at `j` shows something: an image, a
/// table, or a text with a byte other than white space, not left out. The
/// bytes of white space are written out: they are HTML's.
pub closed spec fn spec_ink_at(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, j: int) -> bool {
    &&& !spec_left_out(tokens, spec_nodes(tokens, j))
    &&& tokens[j] is Image || spec_kind_at(tokens, j) == Some(KindModel::Table) || (
    tokens[j] matches RichTokenModel::Text { source, len } && exists|a: int|
        0 <= a < spec_kept(input, source, len) && spec_is_ink(
            #[trigger] spec_bytes_at(input, source)[a],
        ))
}

/// OL-8, said again. Whether the token at `j` shows something and a line break
/// follows in the one at `i`, which may be the same text. Neither is left out.
pub closed spec fn spec_shown_then_broken(
    input: Seq<HtmlToken>,
    tokens: Seq<RichTokenModel>,
    j: int,
    i: int,
) -> bool {
    &&& !spec_left_out(tokens, spec_nodes(tokens, i))
    &&& if j < i {
        &&& spec_ink_at(input, tokens, j)
        &&& tokens[i] is Break || (tokens[i] matches RichTokenModel::Text { source, len } && exists|
            b: int,
        |
            0 <= b < spec_kept(input, source, len) && #[trigger] spec_bytes_at(input, source)[b]
                == 10)
    } else {
        tokens[i] matches RichTokenModel::Text { source, len } && exists|a: int, b: int|
            0 <= a < b < spec_kept(input, source, len) && spec_is_ink(
                #[trigger] spec_bytes_at(input, source)[a],
            ) && #[trigger] spec_bytes_at(input, source)[b] == 10
    }
}

/// Whether a byte is other than HTML's five bytes of white space, in values.
pub open spec fn spec_is_ink(byte: u8) -> bool {
    byte != 9 && byte != 10 && byte != 12 && byte != 13 && byte != 32
}

/// OL-6, said again. Whether what the tokens at `j` and `k` give stands on two
/// lines: a line break or a rule is between them, or some block holds one and
/// not the other, or starts and ends between them. A table is itself a block.
pub closed spec fn spec_parted(tokens: Seq<RichTokenModel>, j: int, k: int) -> bool {
    ||| exists|i: int| j < i < k && ((#[trigger] tokens[i]) is Break || tokens[i] is Rule)
    ||| exists|q: int|
        0 <= q <= k && #[trigger] spec_kind_at(tokens, q) is Some && !spec_is_inline(
            spec_kind_at(tokens, q)->0,
        ) && (j < q || ((q == j || spec_holds(tokens, q, j)) && !spec_holds(tokens, q, k)))
}

/// OL-1, OL-2. Whether a part is what its token gives, with the spoiler told
/// as the sanitizer's own HS-9 tells it.
pub closed spec fn spec_part_from(
    tokens: Seq<RichTokenModel>,
    part: LinePartModel,
    k: int,
) -> bool {
    match part {
        LinePartModel::Text { source, len, style } => (tokens[k] matches RichTokenModel::Text {
            source: from,
            len: kept,
        } && source == from && 0 < len <= kept) && style.spoiler == spec_output_open(
            tokens.take(k),
        ).contains(true),
        LinePartModel::Image { at, style } => at == k && tokens[k] is Image && style.spoiler
            == spec_output_open(tokens.take(k)).contains(true),
        LinePartModel::Table { style } => spec_kind_at(tokens, k) == Some(KindModel::Table)
            && style.spoiler == spec_output_open(tokens.take(k)).contains(true),
        LinePartModel::Space { .. } => true,
    }
}

/// OL-6. Whether the part at `i` stands as a space may, or needs none before
/// it. A space has the place of the part after it.
pub closed spec fn spec_spaced(
    tokens: Seq<RichTokenModel>,
    parts: Seq<LinePartModel>,
    places: Seq<int>,
    i: int,
) -> bool {
    if parts[i] is Space {
        &&& 0 < i
        &&& i + 1 < parts.len()
        &&& !(parts[i - 1] is Space)
        &&& !(parts[i + 1] is Space)
        &&& places[i] == places[i + 1]
        &&& spec_part_covered(parts[i]) == (spec_part_covered(parts[i - 1]) && spec_part_covered(
            parts[i + 1],
        ))
        &&& spec_parted(tokens, places[i - 1], places[i + 1])
    } else {
        i > 0 && !(parts[i - 1] is Space) ==> !spec_parted(tokens, places[i - 1], places[i])
    }
}

/// OL-1, OL-2, OL-5, OL-6, said of a finished line: `places` names the token
/// each part comes from.
///
/// - The places rise, so the parts are in the message's order and no token
///   gives two (OL-1); each part is what its token gives, covered exactly when
///   a spoiler holds that token (OL-2).
/// - Spaces stand between two parts on different lines and nowhere else
///   (OL-6).
/// - Every token that gives a part has its place, and every part is all that
///   its token gives; when the line is not `whole`, this holds of what stands
///   before the last part and of no more (OL-5).
pub closed spec fn spec_placed(
    input: Seq<HtmlToken>,
    tokens: Seq<RichTokenModel>,
    parts: Seq<LinePartModel>,
    places: Seq<int>,
    whole: bool,
) -> bool {
    &&& places.len() == parts.len()
    &&& forall|i: int| 0 <= i < places.len() ==> 0 <= #[trigger] places[i] < tokens.len()
    &&& forall|i: int, j: int|
        #![trigger places[i], places[j]]
        0 <= i < j < places.len() ==> places[i] < places[j] || (parts[i] is Space && j == i + 1
            && places[i] == places[j])
    &&& forall|i: int|
        0 <= i < parts.len() ==> spec_part_from(tokens, #[trigger] parts[i], places[i])
    &&& forall|i: int| 0 <= i < parts.len() ==> #[trigger] spec_spaced(tokens, parts, places, i)
    &&& forall|i: int|
        0 <= i < parts.len() && !((#[trigger] parts[i]) is Space) ==> {
            let given = spec_part(input, tokens, places[i]);
            given is Some && (whole || i + 1 < parts.len() ==> given == Some(parts[i]))
        }
    &&& forall|k: int|
        0 <= k < tokens.len() && #[trigger] spec_part(input, tokens, k) is Some && (whole || (
        places.len() > 0 && k <= places.last())) ==> places.contains(k)
}

// ---- Types ----
/// How a part of a line is drawn.
#[derive(Clone, Copy)]
pub struct LineStyle {
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Struck through.
    pub strike: bool,
    /// Code, inline or a block's.
    pub code: bool,
    /// Inside a Matrix link, a mention or a link to a room or message: the
    /// position of that link's `Open` among the sanitizer's tokens, the
    /// innermost one's. So the shell can read the link's target, and two
    /// mentions side by side are told apart.
    pub mention: Option<usize>,
    /// Inside a spoiler, which nothing on the line opens.
    pub spoiler: bool,
}

/// A part of a line, in the message's order.
pub enum LinePart {
    /// The first `len` bytes of the input text at `source`, which end on a
    /// character boundary.
    Text {
        /// The position of the input text.
        source: usize,
        /// How many of its UTF-8 bytes are kept.
        len: usize,
        /// How it is drawn.
        style: LineStyle,
    },
    /// The image at `at` of the sanitizer's tokens.
    Image {
        /// Its position among the tokens.
        at: usize,
        /// How it is drawn.
        style: LineStyle,
    },
    /// A table, of which the line shows only that there is one.
    Table {
        /// How it is drawn.
        style: LineStyle,
    },
    /// What parts two blocks or two lines: a space.
    Space {
        /// Whether both sides of it are inside a spoiler.
        spoiler: bool,
    },
}

impl View for LinePart {
    type V = LinePartModel;

    open spec fn view(&self) -> LinePartModel {
        match *self {
            LinePart::Text { source, len, style } => LinePartModel::Text {
                source: source as int,
                len: len as int,
                style,
            },
            LinePart::Image { at, style } => LinePartModel::Image { at: at as int, style },
            LinePart::Table { style } => LinePartModel::Table { style },
            LinePart::Space { spoiler } => LinePartModel::Space { spoiler },
        }
    }
}

/// What the line over a reply shows of a message.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LineShows {
    /// The parts.
    Parts,
    /// The message's plain body, and not the parts: the sanitizer had nothing
    /// to draw ([`RichText::is_empty`]), so that the message itself is drawn
    /// from its body too.
    Body,
    /// That there is a message whose content is not on the line, in words of
    /// the shell's own. Never the plain body: that would show what a `details`
    /// folds away.
    LeftOut,
}

/// A message on one line. Only [`rich_line`] makes one.
pub struct RichLine {
    /// The parts, in order.
    parts: Vec<LinePart>,
    /// Whether a limit cut the line short, or the message before it.
    cut: bool,
    /// What the line shows: the parts, or what instead of them.
    shows: LineShows,
}

impl RichLine {
    /// The parts as spec values.
    pub closed spec fn listed(&self) -> Seq<LinePartModel> {
        spec_part_models(self.parts@)
    }

    /// Whether a limit cut the line short, as a spec value.
    pub closed spec fn limited(&self) -> bool {
        self.cut
    }

    /// What the line shows, as a spec value. `rich_line` states what it is.
    pub closed spec fn showing(&self) -> LineShows {
        self.shows
    }

    /// The parts, in order.
    pub fn parts(&self) -> (parts: &[LinePart])
        ensures
            spec_part_models(parts@) == self.listed(),
    {
        self.parts.as_slice()
    }

    /// Whether a limit cut the line short, or the message before it, as
    /// [`RichText::shortened`] says.
    pub fn cut(&self) -> (cut: bool)
        ensures
            cut == self.limited(),
    {
        self.cut
    }

    /// What the line shows: its parts, or the message's plain body, or that
    /// what the message holds is not on the line. The parts are the same
    /// whatever this says.
    pub fn shows(&self) -> (shows: LineShows)
        ensures
            shows == self.showing(),
    {
        self.shows
    }
}

// ---- The decisions ----
/// How much of the open code block is on the line.
#[derive(Clone, Copy)]
enum CodeLine {
    /// The position is in no code block.
    Outside,
    /// Nothing but white space yet.
    Before,
    /// Some of its first line.
    Within,
    /// Its first line has ended, and the rest is left out.
    Ended,
}

/// What an open node of the tree changed, to be undone at its end.
struct Frame {
    /// The style around it.
    style: LineStyle,
    /// Whether what is around it is left out.
    out: bool,
    /// Whether it is a `details`.
    details: bool,
    /// Whether a `summary` has started directly inside it.
    summed: bool,
    /// Whether it is a block or a table's cell, and so ends a line.
    block: bool,
    /// Whether it is the code block that the position is in, and not one
    /// inside another.
    code_block: bool,
}

// ---- The pass as a run ----
/// What the pass over the tokens knows after some of them. The specification
/// above says of each position what holds it; this says how one token changes
/// that, as the body of `rich_line` does it. `lemma_walk` ties the two.
#[expect(dead_code, reason = "a ghost value: the plain build erases what reads it")]
ghost struct Walk {
    /// What each open node changed, outermost first.
    frames: Seq<Frame>,
    /// The style inside the open nodes.
    style: LineStyle,
    /// Whether the position is left out (OL-3).
    out: bool,
    /// How much of the open code block is on the line (OL-8).
    code: CodeLine,
    /// Whether a block or a line started or ended since the last part (OL-6).
    gap: bool,
    /// The parts so far, if there were no limits.
    row: Seq<LinePartModel>,
}

/// The style inside a node of kind `kind` that starts at `at`.
spec fn spec_style_in(kind: KindModel, at: int, style: LineStyle) -> LineStyle {
    LineStyle {
        bold: style.bold || kind is Bold,
        italic: style.italic || kind is Italic,
        strike: style.strike || kind is Strike,
        code: style.code || kind is Code || kind is CodeBlock,
        mention: if kind is MatrixLink {
            Some(at as usize)
        } else {
            style.mention
        },
        spoiler: style.spoiler || kind is Spoiler,
    }
}

/// How many bytes of a text the walk puts on the line.
spec fn spec_walk_shown(input: Seq<HtmlToken>, w: Walk, source: int, len: int) -> int {
    let kept = spec_kept(input, source, len);
    if w.code is Outside {
        kept
    } else {
        spec_line_end(spec_bytes_at(input, source), kept, w.code is Within, 0)
    }
}

/// The part that the walk gives for the token at `at`.
spec fn spec_given(input: Seq<HtmlToken>, w: Walk, token: RichTokenModel, at: int) -> Option<
    LinePartModel,
> {
    if w.out || w.code is Ended {
        None
    } else {
        match token {
            RichTokenModel::Image { .. } => Some(LinePartModel::Image { at, style: w.style }),
            RichTokenModel::Open { kind, .. } => if kind is Table {
                Some(LinePartModel::Table { style: w.style })
            } else {
                None
            },
            RichTokenModel::Text { source, len } => {
                let shown = spec_walk_shown(input, w, source, len);
                if shown > 0 {
                    Some(LinePartModel::Text { source, len: shown, style: w.style })
                } else {
                    None
                }
            },
            _ => None,
        }
    }
}

/// The frames inside a node of kind `kind` whose own is `frame`: the one
/// around a `summary` says from now on that it has had one.
spec fn spec_frames_in(frames: Seq<Frame>, kind: KindModel, frame: Frame) -> Seq<Frame> {
    if kind is Summary && frames.len() > 0 {
        frames.drop_last().push(Frame { summed: true, ..frames.last() }).push(frame)
    } else {
        frames.push(frame)
    }
}

/// Whether what stands inside a node of kind `kind` is left out: a `details`
/// shows the first `summary` directly inside it, and nothing else.
spec fn spec_out_in(frames: Seq<Frame>, kind: KindModel, out: bool) -> bool {
    if kind is Summary && frames.len() > 0 && frames.last().details && !frames.last().summed {
        frames.last().out
    } else {
        out || kind is Details || kind is Quote || kind is Table
    }
}

/// The frames after a token.
spec fn spec_next_frames(w: Walk, token: RichTokenModel) -> Seq<Frame> {
    match token {
        RichTokenModel::Open { kind, .. } => spec_frames_in(
            w.frames,
            kind,
            Frame {
                style: w.style,
                out: w.out,
                details: kind is Details,
                summed: false,
                block: spec_parts_lines(kind),
                code_block: kind is CodeBlock && w.code is Outside,
            },
        ),
        RichTokenModel::Close => if w.frames.len() == 0 {
            w.frames
        } else {
            w.frames.drop_last()
        },
        _ => w.frames,
    }
}

/// The style after a token.
spec fn spec_next_style(w: Walk, token: RichTokenModel, at: int) -> LineStyle {
    match token {
        RichTokenModel::Open { kind, .. } => spec_style_in(kind, at, w.style),
        RichTokenModel::Close => if w.frames.len() == 0 {
            w.style
        } else {
            w.frames.last().style
        },
        _ => w.style,
    }
}

/// Whether what comes after a token is left out.
spec fn spec_next_out(w: Walk, token: RichTokenModel) -> bool {
    match token {
        RichTokenModel::Open { kind, .. } => spec_out_in(w.frames, kind, w.out),
        RichTokenModel::Close => if w.frames.len() == 0 {
            w.out
        } else {
            w.frames.last().out
        },
        _ => w.out,
    }
}

/// How much of the open code block is on the line after a token.
spec fn spec_next_code(input: Seq<HtmlToken>, w: Walk, token: RichTokenModel, at: int) -> CodeLine {
    match token {
        RichTokenModel::Open { kind, .. } => if kind is CodeBlock && w.code is Outside {
            CodeLine::Before
        } else if spec_given(input, w, token, at) is Some && w.code is Before {
            CodeLine::Within
        } else {
            w.code
        },
        RichTokenModel::Close => if w.frames.len() > 0 && w.frames.last().code_block {
            CodeLine::Outside
        } else {
            w.code
        },
        RichTokenModel::Break { .. } => if !w.out && w.code is Within {
            CodeLine::Ended
        } else {
            w.code
        },
        RichTokenModel::Rule { .. } => w.code,
        RichTokenModel::Image { .. } => if spec_given(input, w, token, at) is Some
            && w.code is Before {
            CodeLine::Within
        } else {
            w.code
        },
        RichTokenModel::Text { source, len } => if w.out || w.code is Outside || w.code is Ended {
            w.code
        } else {
            let end = spec_walk_shown(input, w, source, len);
            if end < spec_kept(input, source, len) {
                CodeLine::Ended
            } else if w.code is Within || spec_solid(spec_bytes_at(input, source), end) {
                CodeLine::Within
            } else {
                CodeLine::Before
            }
        },
    }
}

/// Whether a block or a line starts or ends in a token.
spec fn spec_token_gap(w: Walk, token: RichTokenModel) -> bool {
    match token {
        RichTokenModel::Open { kind, .. } => spec_parts_lines(kind),
        RichTokenModel::Close => w.frames.len() > 0 && w.frames.last().block,
        RichTokenModel::Break { .. } | RichTokenModel::Rule { .. } => true,
        _ => false,
    }
}

/// The parts after a token.
spec fn spec_next_row(input: Seq<HtmlToken>, w: Walk, token: RichTokenModel, at: int) -> Seq<
    LinePartModel,
> {
    match spec_given(input, w, token, at) {
        None => w.row,
        Some(part) => spec_with(w.row, part, w.gap || spec_token_gap(w, token)),
    }
}

/// The walk after the token at `at`.
spec fn spec_next(input: Seq<HtmlToken>, w: Walk, token: RichTokenModel, at: int) -> Walk {
    Walk {
        frames: spec_next_frames(w, token),
        style: spec_next_style(w, token, at),
        out: spec_next_out(w, token),
        code: spec_next_code(input, w, token, at),
        gap: spec_given(input, w, token, at) is None && (w.gap || spec_token_gap(w, token)),
        row: spec_next_row(input, w, token, at),
    }
}

/// The style of what no node holds.
spec fn spec_plain() -> LineStyle {
    LineStyle {
        bold: false,
        italic: false,
        strike: false,
        code: false,
        mention: None,
        spoiler: false,
    }
}

/// The walk before the first token.
spec fn spec_start() -> Walk {
    Walk {
        frames: Seq::empty(),
        style: spec_plain(),
        out: false,
        code: CodeLine::Outside,
        gap: false,
        row: Seq::empty(),
    }
}

/// The walk after the first `upto` tokens.
spec fn spec_walk(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, upto: int) -> Walk
    decreases upto,
{
    if upto <= 0 {
        spec_start()
    } else {
        spec_next(input, spec_walk(input, tokens, upto - 1), tokens[upto - 1], upto - 1)
    }
}

/// What the frame of the node at place `i` holds at the position `k`, by the
/// nodes there.
spec fn spec_frame(tokens: Seq<RichTokenModel>, k: int, i: int) -> Frame {
    let nodes = spec_nodes(tokens, k);
    Frame {
        style: spec_style(nodes.take(i)),
        out: spec_left_out(tokens, nodes.take(i)),
        details: nodes[i].kind is Details,
        summed: !spec_first_summary(tokens, nodes[i].at, k),
        block: spec_parts_lines(nodes[i].kind),
        code_block: nodes[i].kind is CodeBlock && spec_code_block(nodes.take(i)) is None,
    }
}

/// How much of the open code block is on the line at the position `k`, by the
/// tokens before it.
spec fn spec_code_at(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, k: int) -> CodeLine {
    match spec_code_block(spec_nodes(tokens, k)) {
        None => CodeLine::Outside,
        Some(s) => if spec_line_over(input, tokens, s, k) {
            CodeLine::Ended
        } else if spec_shown_since(input, tokens, s, k) {
            CodeLine::Within
        } else {
            CodeLine::Before
        },
    }
}

/// Whether these are the frames of the nodes that hold the position `k`.
spec fn spec_frames_ok(tokens: Seq<RichTokenModel>, k: int, frames: Seq<Frame>) -> bool {
    &&& frames.len() == spec_nodes(tokens, k).len()
    &&& forall|i: int| 0 <= i < frames.len() ==> #[trigger] frames[i] == spec_frame(tokens, k, i)
}

/// Whether a walk knows of the position `k` what the specification says of it.
spec fn spec_walk_ok(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, k: int, w: Walk) -> bool {
    &&& spec_frames_ok(tokens, k, w.frames)
    &&& w.style == spec_style(spec_nodes(tokens, k))
    &&& w.out == spec_left_out(tokens, spec_nodes(tokens, k))
    &&& w.code == spec_code_at(input, tokens, k)
    &&& w.gap == spec_divided(tokens, spec_last(input, tokens, k), k - 1)
    &&& w.row == spec_row(input, tokens, k)
}

// ---- Where the parts of a row and of a line come from ----
/// The place of each part of a row: the token that gives it, and for a space
/// the one that gives the part after it.
spec fn spec_places(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, upto: int) -> Seq<int>
    decreases upto,
{
    if upto <= 0 {
        Seq::empty()
    } else {
        let before = spec_places(input, tokens, upto - 1);
        if spec_part(input, tokens, upto - 1) is None {
            before
        } else {
            spec_places_with(
                before,
                upto - 1,
                spec_divided(tokens, spec_last(input, tokens, upto - 1), upto - 1),
            )
        }
    }
}

/// These places with one more, twice when a space stands before its part.
spec fn spec_places_with(places: Seq<int>, at: int, divided: bool) -> Seq<int> {
    if divided && places.len() > 0 {
        places.push(at).push(at)
    } else {
        places.push(at)
    }
}

/// What `spec_placed` says, of the parts of the first `upto` tokens without
/// any limit.
spec fn spec_row_placed(
    input: Seq<HtmlToken>,
    tokens: Seq<RichTokenModel>,
    upto: int,
    parts: Seq<LinePartModel>,
    places: Seq<int>,
) -> bool {
    &&& places.len() == parts.len()
    &&& forall|i: int| 0 <= i < places.len() ==> 0 <= #[trigger] places[i] < upto
    &&& forall|i: int, j: int|
        #![trigger places[i], places[j]]
        0 <= i < j < places.len() ==> places[i] < places[j] || (parts[i] is Space && j == i + 1
            && places[i] == places[j])
    &&& forall|i: int|
        0 <= i < parts.len() && !((#[trigger] parts[i]) is Space) ==> spec_part(
            input,
            tokens,
            places[i],
        ) == Some(parts[i])
    &&& forall|i: int| 0 <= i < parts.len() ==> #[trigger] spec_spaced(tokens, parts, places, i)
    &&& forall|k: int|
        0 <= k < upto && #[trigger] spec_part(input, tokens, k) is Some ==> places.contains(k)
    &&& parts.len() == 0 ==> spec_last(input, tokens, upto) == -1
    &&& parts.len() > 0 ==> !(parts.last() is Space) && places.last() == spec_last(
        input,
        tokens,
        upto,
    )
}

/// OL-1. Whether the first `len` bytes of the input text at `source` are a
/// start of it that a part may show.
spec fn spec_text_ok(input: Seq<HtmlToken>, source: int, len: int) -> bool {
    0 <= source < input.len() && (input[source] matches HtmlToken::Text(text) && 0 < len
        <= vstd::utf8::encode_utf8(text@).len() && vstd::utf8::is_char_boundary(
        vstd::utf8::encode_utf8(text@),
        len,
    ))
}

/// Whether a part is another one, or a start of it when that is a text.
spec fn spec_alike(input: Seq<HtmlToken>, part: LinePartModel, whole: LinePartModel) -> bool {
    part == whole || match (part, whole) {
        (
            LinePartModel::Text { source, len, style },
            LinePartModel::Text { source: from, len: all, style: drawn },
        ) => source == from && style == drawn && len <= all && spec_text_ok(input, source, len),
        _ => false,
    }
}

/// Whether a line is the start of a row, where of its last part there may be a
/// start alone.
spec fn spec_start_of(
    input: Seq<HtmlToken>,
    line: Seq<LinePartModel>,
    row: Seq<LinePartModel>,
) -> bool {
    &&& line.len() <= row.len()
    &&& forall|i: int| 0 <= i < line.len() - 1 ==> #[trigger] line[i] == row[i]
    &&& line.len() > 0 ==> !(line.last() is Space) && spec_alike(
        input,
        line.last(),
        row[line.len() - 1],
    )
}

/// Where the pass stops, at the first part that has no room: the parts
/// `before` it, with the start of it when it is a text and there is room for
/// that.
spec fn spec_stop(
    input: Seq<HtmlToken>,
    before: Seq<LinePartModel>,
    part: LinePartModel,
    divided: bool,
) -> Seq<LinePartModel> {
    match part {
        LinePartModel::Text { source, len, style } => {
            let keep = spec_cut(
                spec_bytes_at(input, source),
                LINE_MAX_TEXT - spec_text_sum(before),
            );
            if spec_with(before, part, divided).len() <= LINE_MAX_PARTS && keep > 0 {
                spec_with(before, LinePartModel::Text { source, len: keep, style }, divided)
            } else {
                before
            }
        },
        _ => before,
    }
}

// ---- The body ----
/// Whether a byte is ASCII white space, as HTML has it.
fn white(byte: u8) -> (space: bool)
    ensures
        space == spec_ascii_space(byte),
{
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0c | b'\r')
}

/// How many of the first `len` bytes of a text in a code block are on the
/// line: those before the first line break that follows something shown,
/// where `shown` says whether something was before the text. And whether the
/// first line has ended there, and whether it shows anything by then.
fn first_line(bytes: &[u8], len: usize, shown: bool) -> (answer: (usize, bool, bool))
    requires
        len <= bytes@.len(),
    ensures
        answer.0 == spec_line_end(bytes@, len as int, shown, 0),
        answer.0 <= len,
        answer.1 == (answer.0 < len),
        answer.2 == (shown || spec_solid(bytes@, answer.0 as int)),
{
    let mut seen = shown;
    let mut at: usize = 0;
    while at < len
        invariant
            at <= len,
            len <= bytes@.len(),
            seen == (shown || spec_solid(bytes@, at as int)),
            spec_line_end(bytes@, len as int, shown, 0) == spec_line_end(
                bytes@,
                len as int,
                shown,
                at as int,
            ),
        decreases len - at,
    {
        let byte = bytes[at];
        proof {
            lemma_solid_step(bytes@, at as int);
        }
        if byte == b'\n' && seen {
            return (at, true, true);
        }
        if !white(byte) {
            seen = true;
        }
        at += 1;
    }
    (len, false, seen)
}

/// The longest start of a text of at most `room` bytes that ends on a
/// character boundary, of the first `len` bytes, which end on one.
fn fitting(bytes: &[u8], len: usize, room: usize) -> (keep: usize)
    requires
        len <= bytes@.len(),
    ensures
        keep <= len,
        keep <= room,
        keep == (if len <= room {
            len as int
        } else {
            spec_cut(bytes@, room as int)
        }),
{
    if len <= room {
        return len;
    }
    let mut keep = room;
    while keep > 0 && matches!(bytes[keep], 0x80..=0xbf)
        invariant
            keep <= room < len,
            len <= bytes@.len(),
            spec_cut(bytes@, room as int) == spec_cut(bytes@, keep as int),
        decreases keep,
    {
        keep -= 1;
    }
    keep
}

/// How many bytes a text token of `len` bytes shows of its text: `len`, or
/// none when the text has no such start (OL-1).
fn kept(text: &str, len: usize) -> (keep: usize)
    ensures
        keep == (if len <= vstd::utf8::encode_utf8(text@).len() && vstd::utf8::is_char_boundary(
            vstd::utf8::encode_utf8(text@),
            len as int,
        ) {
            len as int
        } else {
            0
        }),
{
    let bytes = text.as_bytes();
    proof {
        vstd::utf8::encode_utf8_valid_utf8(text@);
        vstd::utf8::is_char_boundary_start_end_of_seq(bytes@);
        if len < bytes@.len() {
            vstd::utf8::is_char_boundary_iff_not_is_continuation_byte(bytes@, len as int);
        }
    }
    if len > bytes.len() || (len < bytes.len() && matches!(bytes[len], 0x80..=0xbf)) {
        0
    } else {
        len
    }
}

/// Whether the first `len` bytes of a text show anything but white space.
fn shows(bytes: &[u8], len: usize) -> (shown: bool)
    requires
        len <= bytes@.len(),
    ensures
        shown == spec_solid(bytes@, len as int),
{
    let mut at: usize = 0;
    while at < len
        invariant
            at <= len,
            len <= bytes@.len(),
            !spec_solid(bytes@, at as int),
        decreases len - at,
    {
        proof {
            lemma_solid_step(bytes@, at as int);
        }
        if !white(bytes[at]) {
            assert(0 <= at < len && !spec_ascii_space(bytes@[at as int]));
            return true;
        }
        at += 1;
    }
    false
}

/// The input text at `source`, if there is one.
fn text_at(input: &[HtmlToken], source: usize) -> (text: Option<&String>)
    ensures
        text matches Some(t) ==> source < input@.len() && spec_bytes_at(input@, source as int)
            == vstd::utf8::encode_utf8(t@),
        text is None ==> spec_bytes_at(input@, source as int) == Seq::<u8>::empty(),
{
    if source >= input.len() {
        return None;
    }
    match &input[source] {
        HtmlToken::Text(text) => Some(text),
        _ => None,
    }
}

/// The style inside the node of kind `kind` that starts at `at` and whose
/// surroundings have `style`.
fn style_in(kind: &Kind, at: usize, style: LineStyle) -> (inside: LineStyle)
    ensures
        inside.bold == (style.bold || kind@ is Bold),
        inside.italic == (style.italic || kind@ is Italic),
        inside.strike == (style.strike || kind@ is Strike),
        inside.code == (style.code || kind@ is Code || kind@ is CodeBlock),
        inside.mention == (if kind@ is MatrixLink {
            Some(at)
        } else {
            style.mention
        }),
        inside.spoiler == (style.spoiler || kind@ is Spoiler),
{
    match kind {
        Kind::Bold => LineStyle { bold: true, ..style },
        Kind::Italic => LineStyle { italic: true, ..style },
        Kind::Strike => LineStyle { strike: true, ..style },
        Kind::Code { .. } | Kind::CodeBlock => LineStyle { code: true, ..style },
        Kind::MatrixLink { .. } => LineStyle { mention: Some(at), ..style },
        Kind::Spoiler { .. } => LineStyle { spoiler: true, ..style },
        _ => style,
    }
}

/// Whether a node of kind `kind` stands on lines of its own, or is a table's
/// cell.
fn parts_lines(kind: &Kind) -> (block: bool)
    ensures
        block == spec_parts_lines(kind@),
{
    matches!(
        kind,
        Kind::Paragraph | Kind::Heading(_) | Kind::Quote | Kind::BulletList
            | Kind::OrderedList { .. } | Kind::Item | Kind::CodeBlock | Kind::Table | Kind::Row
            | Kind::Cell { .. } | Kind::Caption | Kind::Details | Kind::Summary
    )
}

/// Puts one more part on the line, after a space when it is `divided` from
/// the last one, if there is room for both. `last_spoiler` and `spoiler` say
/// whether the last part and this one are inside a spoiler. Answers whether
/// there was room; without it nothing changes.
fn put(
    parts: &mut Vec<LinePart>,
    part: LinePart,
    divided: bool,
    last_spoiler: bool,
    spoiler: bool,
) -> (there: bool)
    requires
        old(parts)@.len() <= LINE_MAX_PARTS,
        old(parts)@.len() > 0 ==> last_spoiler == spec_part_covered(old(parts)@.last()@),
        spoiler == spec_part_covered(part@),
    ensures
        there == (spec_with(spec_part_models(old(parts)@), part@, divided).len() <= LINE_MAX_PARTS),
        there ==> spec_part_models(final(parts)@) == spec_with(
            spec_part_models(old(parts)@),
            part@,
            divided,
        ),
        !there ==> final(parts)@ == old(parts)@,
{
    let ghost before = spec_part_models(parts@);
    let space = divided && !parts.is_empty();
    proof {
        if parts@.len() > 0 {
            assert(before.last() == parts@.last()@);
        }
    }
    let room = LINE_MAX_PARTS - parts.len();
    if room == 0 || (space && room == 1) {
        return false;
    }
    if space {
        parts.push(LinePart::Space { spoiler: last_spoiler && spoiler });
    }
    parts.push(part);
    proof {
        assert(spec_part_models(parts@) =~= spec_with(before, part@, divided));
    }
    true
}

/// How many of the first `len` bytes of a text are on the line, where `code`
/// says how much of a code block is there, and how much is after them.
fn text_there(bytes: &[u8], len: usize, code: CodeLine) -> (answer: (usize, CodeLine))
    requires
        len <= bytes@.len(),
        !(code is Ended),
    ensures
        answer.0 <= len,
        answer.0 == (if code is Outside {
            len as int
        } else {
            spec_line_end(bytes@, len as int, code is Within, 0)
        }),
        answer.1 == (if code is Outside {
            code
        } else if answer.0 < len {
            CodeLine::Ended
        } else if code is Within || spec_solid(bytes@, answer.0 as int) {
            CodeLine::Within
        } else {
            CodeLine::Before
        }),
{
    if matches!(code, CodeLine::Outside) {
        return (len, code);
    }
    let (there, over, shown) = first_line(bytes, len, matches!(code, CodeLine::Within));
    if over {
        (there, CodeLine::Ended)
    } else if shown {
        (there, CodeLine::Within)
    } else {
        (there, CodeLine::Before)
    }
}

/// What [`rich_line`] knows on its way over the tokens.
struct Pass {
    /// The parts on the line.
    parts: Vec<LinePart>,
    /// The open nodes, outermost first.
    frames: Vec<Frame>,
    /// The style inside them.
    style: LineStyle,
    /// Whether the position is in a quotation, a table or a closed `details`.
    out: bool,
    /// How much of the open code block is on the line.
    code: CodeLine,
    /// Whether a block or a line started or ended since the last part.
    gap: bool,
    /// Whether that part is inside a spoiler.
    last_spoiler: bool,
    /// How many bytes of text are on the line.
    text: usize,
    /// Whether a part had no room, so that the line ends there.
    cut: bool,
    /// Whether no part shows anything.
    blank: bool,
}

/// Whether the pass is where the walk is, with room for all it has given.
spec fn spec_goes_on(input: Seq<HtmlToken>, w: Walk, pass: Pass) -> bool {
    &&& !pass.cut
    &&& pass.frames@ == w.frames
    &&& pass.style == w.style
    &&& pass.out == w.out
    &&& pass.code == w.code
    &&& pass.gap == w.gap
    &&& spec_part_models(pass.parts@) == w.row
    &&& spec_fits(w.row)
    &&& pass.text == spec_text_sum(w.row)
    &&& w.row.len() > 0 ==> pass.last_spoiler == spec_part_covered(w.row.last())
    &&& pass.blank == spec_blank(input, w.row)
}

/// Whether the pass took one more token as the walk does, or stopped where
/// the walk gives a part that has no room.
spec fn spec_went_on(
    input: Seq<HtmlToken>,
    w: Walk,
    token: RichTokenModel,
    at: int,
    pass: Pass,
) -> bool {
    let next = spec_next(input, w, token, at);
    let given = spec_given(input, w, token, at);
    if pass.cut {
        &&& given is Some
        &&& spec_fits(w.row)
        &&& !spec_fits(next.row)
        &&& spec_part_models(pass.parts@) == spec_stop(
            input,
            w.row,
            given->0,
            w.gap || spec_token_gap(w, token),
        )
        &&& pass.blank == spec_blank(input, spec_part_models(pass.parts@))
    } else {
        spec_goes_on(input, next, pass)
    }
}

/// Whether the pass has the line, cut short.
spec fn spec_has_stopped(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, pass: Pass) -> bool {
    &&& !spec_fits(spec_whole(input, tokens))
    &&& spec_part_models(pass.parts@) == spec_line(input, tokens)
    &&& pass.blank == spec_blank(input, spec_part_models(pass.parts@))
}

impl Pass {
    /// Puts a part with `len` bytes of text on the line, or stops the pass
    /// when it has no room. `solid` says whether the part shows anything.
    fn place(&mut self, part: LinePart, len: usize, solid: bool)
        requires
            !old(self).cut,
            old(self).parts@.len() <= LINE_MAX_PARTS,
            old(self).text + len <= LINE_MAX_TEXT,
            old(self).parts@.len() > 0 ==> old(self).last_spoiler == spec_part_covered(
                spec_part_models(old(self).parts@).last(),
            ),
            old(self).style.spoiler == spec_part_covered(part@),
        ensures
            final(self).frames == old(self).frames,
            final(self).style == old(self).style,
            final(self).out == old(self).out,
            ({
                let before = spec_part_models(old(self).parts@);
                let more = spec_with(before, part@, old(self).gap);
                if more.len() <= LINE_MAX_PARTS {
                    &&& !final(self).cut
                    &&& spec_part_models(final(self).parts@) == more
                    &&& !final(self).gap
                    &&& final(self).last_spoiler == spec_part_covered(part@)
                    &&& final(self).text == old(self).text + len
                    &&& final(self).blank == (old(self).blank && !solid)
                    &&& final(self).code == (if solid && old(self).code is Before {
                        CodeLine::Within
                    } else {
                        old(self).code
                    })
                } else {
                    &&& final(self).cut
                    &&& spec_part_models(final(self).parts@) == before
                    &&& final(self).blank == old(self).blank
                }
            }),
    {
        proof {
            if self.parts@.len() > 0 {
                assert(spec_part_models(self.parts@).last() == self.parts@.last()@);
            }
        }
        let spoiler = self.style.spoiler;
        if put(&mut self.parts, part, self.gap, self.last_spoiler, spoiler) {
            self.gap = false;
            self.last_spoiler = spoiler;
            self.text += len;
            if solid {
                self.blank = false;
                if matches!(self.code, CodeLine::Before) {
                    self.code = CodeLine::Within;
                }
            }
        } else {
            self.cut = true;
        }
    }

    /// The start of a node of kind `kind`, the token at `at`.
    fn open(
        &mut self,
        kind: &Kind,
        at: usize,
        Ghost(input): Ghost<Seq<HtmlToken>>,
        Ghost(w): Ghost<Walk>,
        Ghost(token): Ghost<RichTokenModel>,
    )
        requires
            spec_goes_on(input, w, *old(self)),
            token matches RichTokenModel::Open { kind: opened, .. } && opened == kind@,
        ensures
            spec_went_on(input, w, token, at as int, *final(self)),
    {
        let ghost given = spec_given(input, w, token, at as int);
        proof {
            assert(self.parts@.len() == w.row.len());
            if let Some(part) = given {
                lemma_sum_with(w.row, part, true);
                lemma_blank_with(input, w.row, part, true);
            }
        }
        let block = parts_lines(kind);
        let outside = matches!(self.code, CodeLine::Outside);
        self.gap = self.gap || block;
        if matches!(kind, Kind::Table) && !self.out && !matches!(self.code, CodeLine::Ended) {
            let style = self.style;
            self.place(LinePart::Table { style }, 0, true);
        }
        if matches!(kind, Kind::CodeBlock) && outside {
            self.code = CodeLine::Before;
        }
        self.enter(kind, block, outside);
        assert(!self.cut ==> self.code == spec_next_code(input, w, token, at as int));
        self.style = style_in(kind, at, self.style);
    }

    /// Opens the frame of a node of kind `kind`, which is a `block` or not and
    /// stands `outside` every code block or not; and says what is left out
    /// inside it. A `details` shows the first `summary` directly inside it,
    /// and nothing else.
    fn enter(&mut self, kind: &Kind, block: bool, outside: bool)
        ensures
            final(self).parts == old(self).parts,
            final(self).style == old(self).style,
            final(self).code == old(self).code,
            final(self).gap == old(self).gap,
            final(self).last_spoiler == old(self).last_spoiler,
            final(self).text == old(self).text,
            final(self).cut == old(self).cut,
            final(self).blank == old(self).blank,
            final(self).frames@ == spec_frames_in(
                old(self).frames@,
                kind@,
                Frame {
                    style: old(self).style,
                    out: old(self).out,
                    details: kind@ is Details,
                    summed: false,
                    block,
                    code_block: kind@ is CodeBlock && outside,
                },
            ),
            final(self).out == spec_out_in(old(self).frames@, kind@, old(self).out),
    {
        let ghost before = self.frames@;
        let (style, out) = (self.style, self.out);
        let details = matches!(kind, Kind::Details);
        let mut inside = out || details || matches!(kind, Kind::Quote | Kind::Table);
        let around = if matches!(kind, Kind::Summary) {
            self.frames.pop()
        } else {
            None
        };
        if let Some(around) = around {
            if around.details && !around.summed {
                inside = around.out;
            }
            self.frames.push(Frame { summed: true, ..around });
        }
        let code_block = matches!(kind, Kind::CodeBlock) && outside;
        self.frames.push(Frame { style, out, details, summed: false, block, code_block });
        assert(self.frames@ =~= spec_frames_in(before, kind@, self.frames@.last()));
        self.out = inside;
    }

    /// The end of the innermost node.
    fn close(
        &mut self,
        Ghost(input): Ghost<Seq<HtmlToken>>,
        Ghost(w): Ghost<Walk>,
        Ghost(at): Ghost<int>,
    )
        requires
            spec_goes_on(input, w, *old(self)),
        ensures
            spec_went_on(input, w, RichTokenModel::Close, at, *final(self)),
    {
        let popped = self.frames.pop();
        assert(self.frames@ =~= spec_next_frames(w, RichTokenModel::Close));
        if let Some(frame) = popped {
            self.style = frame.style;
            self.out = frame.out;
            if frame.block {
                self.gap = true;
            }
            if frame.code_block {
                self.code = CodeLine::Outside;
            }
        }
    }

    /// A line break.
    fn end_line(
        &mut self,
        Ghost(input): Ghost<Seq<HtmlToken>>,
        Ghost(w): Ghost<Walk>,
        Ghost(token): Ghost<RichTokenModel>,
        Ghost(at): Ghost<int>,
    )
        requires
            spec_goes_on(input, w, *old(self)),
            token is Break,
        ensures
            spec_went_on(input, w, token, at, *final(self)),
    {
        self.gap = true;
        if !self.out && matches!(self.code, CodeLine::Within) {
            self.code = CodeLine::Ended;
        }
    }

    /// The image at `at`.
    fn image(
        &mut self,
        at: usize,
        Ghost(input): Ghost<Seq<HtmlToken>>,
        Ghost(w): Ghost<Walk>,
        Ghost(token): Ghost<RichTokenModel>,
    )
        requires
            spec_goes_on(input, w, *old(self)),
            token is Image,
        ensures
            spec_went_on(input, w, token, at as int, *final(self)),
    {
        proof {
            assert(self.parts@.len() == w.row.len());
            if let Some(part) = spec_given(input, w, token, at as int) {
                lemma_sum_with(w.row, part, w.gap);
                lemma_blank_with(input, w.row, part, w.gap);
            }
        }
        if !self.out && !matches!(self.code, CodeLine::Ended) {
            let style = self.style;
            self.place(LinePart::Image { at, style }, 0, true);
        }
    }

    /// The first `len` bytes of the input text at `source`.
    fn text(
        &mut self,
        input: &[HtmlToken],
        source: usize,
        len: usize,
        Ghost(w): Ghost<Walk>,
        Ghost(at): Ghost<int>,
    )
        requires
            spec_goes_on(input@, w, *old(self)),
        ensures
            spec_went_on(
                input@,
                w,
                RichTokenModel::Text { source: source as int, len: len as int },
                at,
                *final(self),
            ),
    {
        let ghost token = RichTokenModel::Text { source: source as int, len: len as int };
        let run = if self.out || matches!(self.code, CodeLine::Ended) {
            None
        } else {
            text_at(input, source)
        };
        if let Some(run) = run {
            let run = run.as_str();
            let bytes = run.as_bytes();
            assert(bytes@ == spec_bytes_at(input@, source as int));
            let whole = kept(run, len);
            assert(whole == spec_kept(input@, source as int, len as int));
            let (there, code) = text_there(bytes, whole, self.code);
            assert(there == spec_walk_shown(input@, w, source as int, len as int));
            assert(code == spec_next_code(input@, w, token, at));
            self.code = code;
            let keep = fitting(bytes, there, LINE_MAX_TEXT - self.text);
            let style = self.style;
            proof {
                let all = LinePartModel::Text { source: source as int, len: there as int, style };
                let start = LinePartModel::Text { source: source as int, len: keep as int, style };
                assert(self.parts@.len() == w.row.len());
                lemma_sum_with(w.row, all, w.gap);
                lemma_sum_with(w.row, start, w.gap);
                lemma_blank_with(input@, w.row, start, w.gap);
            }
            if keep > 0 {
                let solid = shows(bytes, keep);
                self.place(LinePart::Text { source, len: keep, style }, keep, solid);
            }
            if keep < there {
                self.cut = true;
            }
        }
    }
}

/// The message `rich`, which the sanitizer made of `input`, on one line of at
/// most [`LINE_MAX_TEXT`] bytes of text and [`LINE_MAX_PARTS`] parts.
///
/// - OL-1: a text part is a start of what the sanitizer kept of an input
///   text, never empty, and ends on a character boundary; the parts are in
///   the message's order, and no token gives two.
/// - OL-2: what is inside a spoiler says so, and so does a space with a
///   spoiler on both sides; and what is inside a Matrix link names it.
/// - OL-3: nothing of a quotation or a table, and of a `details` only its own
///   `summary`, the first that is its child.
/// - OL-4: the two limits.
/// - OL-5: all the rest is there in full, unless [`RichLine::cut`] says that
///   it was cut short, and then what stands before the cut is.
/// - OL-6: one space where a block or a line ends between two parts.
/// - OL-7: [`RichLine::shows`] says [`LineShows::Body`] when the sanitizer had
///   nothing to draw, else [`LineShows::LeftOut`] when no part shows anything.
/// - OL-8: of a code block, its first line.
///
/// It takes any two arguments. A text token that does not fit `input` shows
/// nothing.
pub fn rich_line(input: &[HtmlToken], rich: &RichText) -> (line: RichLine)
    ensures
        line.listed() == spec_line(input@, rich.models()),
        line.limited() == (!spec_fits(spec_whole(input@, rich.models())) || rich.cut_short()),
        line.showing() == spec_line_shows(rich.nothing_to_draw(), input@, line.listed()),
        // OL-1, in the words that the shell relies on.
        forall|i: int|
            0 <= i < line.listed().len() ==> match #[trigger] line.listed()[i] {
                LinePartModel::Text { source, len, .. } => 0 <= source < input@.len() && (
                input@[source] matches HtmlToken::Text(text) && 0 < len <= vstd::utf8::encode_utf8(
                    text@,
                ).len() && vstd::utf8::is_char_boundary(vstd::utf8::encode_utf8(text@), len)),
                LinePartModel::Image { at, .. } => 0 <= at < rich.models().len()
                    && rich.models()[at] is Image,
                _ => true,
            },
        // OL-2. A mention names the start of a Matrix link.
        forall|i: int|
            0 <= i < line.listed().len() ==> (spec_part_mention(
                #[trigger] line.listed()[i],
            ) matches Some(link) ==> link < rich.models().len() && (spec_kind_at(
                rich.models(),
                link as int,
            ) matches Some(KindModel::MatrixLink { .. }))),
        // OL-1, OL-2, OL-5 and OL-6, part by part.
        exists|places: Seq<int>| #[trigger]
            spec_placed(
                input@,
                rich.models(),
                line.listed(),
                places,
                spec_fits(spec_whole(input@, rich.models())),
            ),
        // OL-4.
        line.listed().len() <= 128,
        spec_text_sum(line.listed()) <= 512,
        // OL-5.
        !line.limited() ==> line.listed() == spec_whole(input@, rich.models()),
        rich.cut_short() ==> line.limited(),
        // OL-7, each answer by itself.
        line.showing() is Body <==> rich.nothing_to_draw(),
        line.showing() is LeftOut <==> !rich.nothing_to_draw() && spec_blank(input@, line.listed()),
        line.showing() is Parts <==> !rich.nothing_to_draw() && exists|i: int|
            0 <= i < line.listed().len() && spec_part_shows(input@, #[trigger] line.listed()[i]),
{
    let tokens = rich.tokens();
    let count = tokens.len();
    let ghost models = rich.models();
    let mut pass = Pass {
        parts: Vec::new(),
        frames: Vec::new(),
        style: LineStyle {
            bold: false,
            italic: false,
            strike: false,
            code: false,
            mention: None,
            spoiler: false,
        },
        out: false,
        code: CodeLine::Outside,
        gap: false,
        last_spoiler: false,
        text: 0,
        cut: false,
        blank: true,
    };
    let mut at: usize = 0;
    proof {
        assert(spec_part_models(pass.parts@) =~= Seq::<LinePartModel>::empty());
        assert(pass.frames@ =~= Seq::<Frame>::empty());
        assert(models.len() == tokens@.len());
    }
    while at < count && !pass.cut
        invariant
            at <= count,
            count == tokens@.len(),
            models == spec_models(tokens@),
            pass.cut ==> spec_has_stopped(input@, models, pass),
            !pass.cut ==> spec_goes_on(input@, spec_walk(input@, models, at as int), pass),
        decreases count - at,
    {
        let ghost w = spec_walk(input@, models, at as int);
        let ghost token = models[at as int];
        proof {
            assert(token == tokens@[at as int]@);
        }
        match &tokens[at] {
            RichToken::Open { kind, .. } => {
                pass.open(kind, at, Ghost(input@), Ghost(w), Ghost(token));
            },
            RichToken::Close => {
                pass.close(Ghost(input@), Ghost(w), Ghost(at as int));
            },
            RichToken::Break { .. } => {
                pass.end_line(Ghost(input@), Ghost(w), Ghost(token), Ghost(at as int));
            },
            RichToken::Rule { .. } => {
                pass.gap = true;
            },
            RichToken::Image { .. } => {
                pass.image(at, Ghost(input@), Ghost(w), Ghost(token));
            },
            RichToken::Text { source, len } => {
                pass.text(input, *source, *len, Ghost(w), Ghost(at as int));
            },
        }
        proof {
            assert(spec_went_on(input@, w, token, at as int, pass));
            assert(spec_walk(input@, models, at + 1) == spec_next(input@, w, token, at as int));
            if pass.cut {
                lemma_the_pass_stops(input@, models, at as int);
            }
        }
        at += 1;
    }
    proof {
        if !pass.cut {
            lemma_walk(input@, models, count as int);
            lemma_all_fits(input@, models);
        }
        lemma_line_is_a_start(input@, models);
        lemma_line_in_words(input@, models);
        lemma_rl_every_part_has_its_place(input@, models);
    }
    let shows = if rich.is_empty() {
        LineShows::Body
    } else if pass.blank {
        LineShows::LeftOut
    } else {
        LineShows::Parts
    };
    RichLine { parts: pass.parts, cut: pass.cut || rich.shortened(), shows }
}

// ---- Helper lemmas: the nodes ----
/// The node at place `i` of those that hold the position `k`: it opens before
/// it, and what held its own start are the nodes around it.
proof fn lemma_node(tokens: Seq<RichTokenModel>, k: int, i: int)
    requires
        0 <= k <= tokens.len(),
        0 <= i < spec_nodes(tokens, k).len(),
    ensures
        0 <= spec_nodes(tokens, k)[i].at < k,
        spec_kind_at(tokens, spec_nodes(tokens, k)[i].at) == Some(spec_nodes(tokens, k)[i].kind),
        spec_nodes(tokens, spec_nodes(tokens, k)[i].at) == spec_nodes(tokens, k).take(i),
    decreases k,
{
    let before = spec_nodes(tokens, k - 1);
    let now = spec_nodes(tokens, k);
    if i < before.len() {
        lemma_node(tokens, k - 1, i);
        assert(now[i] == before[i]);
        assert(now.take(i) =~= before.take(i));
    } else {
        assert(now.take(i) =~= before);
    }
}

/// Of two nodes that hold a position the outer one starts first.
proof fn lemma_nodes_rise(tokens: Seq<RichTokenModel>, k: int, i: int, j: int)
    requires
        0 <= k <= tokens.len(),
        0 <= i < j < spec_nodes(tokens, k).len(),
    ensures
        spec_nodes(tokens, k)[i].at < spec_nodes(tokens, k)[j].at,
{
    let at = spec_nodes(tokens, k)[j].at;
    lemma_node(tokens, k, j);
    assert(spec_nodes(tokens, at)[i] == spec_nodes(tokens, k)[i]);
    lemma_node(tokens, at, i);
}

/// A node holds the next position as long as the level stays above its own.
proof fn lemma_holds_step(tokens: Seq<RichTokenModel>, q: int, k: int)
    requires
        0 <= q < k < tokens.len(),
    ensures
        spec_holds(tokens, q, k + 1) == (spec_holds(tokens, q, k) && spec_level(tokens, k + 1)
            > spec_level(tokens, q)),
{
    if spec_holds(tokens, q, k) && spec_level(tokens, k + 1) > spec_level(tokens, q) {
        assert forall|j: int| q < j <= k + 1 implies #[trigger] spec_level(tokens, j) > spec_level(
            tokens,
            q,
        ) by {
            if j <= k {
                assert(spec_level(tokens, j) > spec_level(tokens, q));
            }
        }
    }
    if spec_holds(tokens, q, k + 1) {
        assert forall|j: int| q < j <= k implies #[trigger] spec_level(tokens, j) > spec_level(
            tokens,
            q,
        ) by {}
        assert(spec_level(tokens, k + 1) > spec_level(tokens, q));
    }
}

/// The node that opens at `q` holds `k`, as the levels tell it, exactly when
/// it is among the nodes there, and then the levels between count nodes.
proof fn lemma_holds(tokens: Seq<RichTokenModel>, q: int, k: int)
    requires
        0 <= q < k <= tokens.len(),
        tokens[q] is Open,
    ensures
        spec_holds(tokens, q, k) == (spec_nodes(tokens, q).len() < spec_nodes(tokens, k).len()
            && spec_nodes(tokens, k)[spec_nodes(tokens, q).len() as int].at == q),
        spec_holds(tokens, q, k) ==> spec_nodes(tokens, k).len() - spec_nodes(tokens, q).len()
            == spec_level(tokens, k) - spec_level(tokens, q),
    decreases k,
{
    let n = spec_nodes(tokens, q).len() as int;
    let now = spec_nodes(tokens, k);
    if k == q + 1 {
        assert(spec_level(tokens, k) == spec_level(tokens, q) + 1);
        assert(now == spec_nodes(tokens, q).push(now.last()));
        assert(now[n].at == q);
        assert forall|j: int| q < j <= k implies #[trigger] spec_level(tokens, j) > spec_level(
            tokens,
            q,
        ) by {
            assert(j == k);
        }
        assert(spec_holds(tokens, q, k));
    } else {
        let before = spec_nodes(tokens, k - 1);
        lemma_holds(tokens, q, k - 1);
        lemma_holds_step(tokens, q, k - 1);
        if spec_holds(tokens, q, k - 1) {
            assert(before.len() > n);
            if now.len() > n {
                assert(now[n] == before[n]);
            }
        } else if n < now.len() {
            if n < before.len() {
                assert(now[n] == before[n]);
            } else {
                assert(now[n].at == k - 1);
            }
        }
    }
}

/// A node that holds `k`, as the levels tell it, is among the nodes there, at
/// the place that the nodes around its start leave it.
proof fn lemma_holder(tokens: Seq<RichTokenModel>, q: int, k: int)
    requires
        spec_holds(tokens, q, k),
    ensures
        spec_nodes(tokens, q).len() < spec_nodes(tokens, k).len(),
        spec_nodes(tokens, k)[spec_nodes(tokens, q).len() as int].at == q,
        spec_kind_at(tokens, q) == Some(
            spec_nodes(tokens, k)[spec_nodes(tokens, q).len() as int].kind,
        ),
{
    lemma_holds(tokens, q, k);
    lemma_node(tokens, k, spec_nodes(tokens, q).len() as int);
}

/// Each node at `k` holds it, as the levels tell it.
proof fn lemma_held(tokens: Seq<RichTokenModel>, k: int, i: int)
    requires
        0 <= k <= tokens.len(),
        0 <= i < spec_nodes(tokens, k).len(),
    ensures
        spec_holds(tokens, spec_nodes(tokens, k)[i].at, k),
        spec_nodes(tokens, spec_nodes(tokens, k)[i].at).len() == i,
        spec_kind_at(tokens, spec_nodes(tokens, k)[i].at) == Some(spec_nodes(tokens, k)[i].kind),
        0 <= spec_nodes(tokens, k)[i].at < k,
{
    lemma_node(tokens, k, i);
    lemma_holds(tokens, spec_nodes(tokens, k)[i].at, k);
}

/// What holds a position holds every one between.
proof fn lemma_holds_between(tokens: Seq<RichTokenModel>, q: int, j: int, k: int)
    requires
        spec_holds(tokens, q, k),
        q < j <= k,
    ensures
        spec_holds(tokens, q, j),
{
    assert forall|i: int| q < i <= j implies #[trigger] spec_level(tokens, i) > spec_level(
        tokens,
        q,
    ) by {}
}

/// Within a node, the level is one above the node's own start exactly where
/// that node is the innermost.
proof fn lemma_child(tokens: Seq<RichTokenModel>, d: int, r: int, k: int)
    requires
        spec_holds(tokens, d, k),
        d < r <= k,
    ensures
        (spec_level(tokens, r) == spec_level(tokens, d) + 1) == (spec_parent(tokens, r) == Some(d)),
        spec_level(tokens, r) == spec_level(tokens, d) + 1 ==> spec_nodes(tokens, r).len()
            == spec_nodes(tokens, d).len() + 1,
{
    lemma_holds_between(tokens, d, r, k);
    lemma_holds(tokens, d, r);
    let i = spec_nodes(tokens, d).len() as int;
    let nodes = spec_nodes(tokens, r);
    if spec_parent(tokens, r) == Some(d) && nodes.len() - 1 != i {
        lemma_nodes_rise(tokens, r, i, nodes.len() - 1);
    }
}

// ---- Helper lemmas: the rules over a list of nodes ----
/// The innermost Matrix link of a list of nodes, by its place.
proof fn lemma_mention(nodes: Seq<Node>) -> (i: int)
    ensures
        spec_mention(nodes) is None ==> forall|j: int|
            0 <= j < nodes.len() ==> !((#[trigger] nodes[j]).kind is MatrixLink),
        spec_mention(nodes) matches Some(link) ==> 0 <= i < nodes.len()
            && nodes[i].kind is MatrixLink && link == nodes[i].at as usize && forall|j: int|
            i < j < nodes.len() ==> !((#[trigger] nodes[j]).kind is MatrixLink),
    decreases nodes.len(),
{
    if nodes.len() == 0 {
        0
    } else if nodes.last().kind is MatrixLink {
        nodes.len() - 1
    } else {
        let few = nodes.drop_last();
        let i = lemma_mention(few);
        assert forall|j: int| 0 <= j < nodes.len() - 1 implies few[j] == #[trigger] nodes[j] by {}
        i
    }
}

/// A Matrix link with none after it is the one that a mention is of.
proof fn lemma_mention_is(nodes: Seq<Node>, i: int)
    requires
        0 <= i < nodes.len(),
        nodes[i].kind is MatrixLink,
        forall|j: int| i < j < nodes.len() ==> !((#[trigger] nodes[j]).kind is MatrixLink),
    ensures
        spec_mention(nodes) == Some(nodes[i].at as usize),
    decreases nodes.len(),
{
    if i < nodes.len() - 1 {
        let few = nodes.drop_last();
        assert(!(nodes[nodes.len() - 1].kind is MatrixLink));
        assert(few[i] == nodes[i]);
        assert forall|j: int| i < j < few.len() implies !((
        #[trigger] few[j]).kind is MatrixLink) by {
            assert(few[j] == nodes[j]);
        }
        lemma_mention_is(few, i);
    }
}

/// The outermost code block of a list of nodes, by its place.
proof fn lemma_code_block(nodes: Seq<Node>) -> (i: int)
    ensures
        spec_code_block(nodes) is None ==> forall|j: int|
            0 <= j < nodes.len() ==> !((#[trigger] nodes[j]).kind is CodeBlock),
        spec_code_block(nodes) matches Some(s) ==> 0 <= i < nodes.len()
            && nodes[i].kind is CodeBlock && s == nodes[i].at && forall|j: int|
            0 <= j < i ==> !((#[trigger] nodes[j]).kind is CodeBlock),
    decreases nodes.len(),
{
    if nodes.len() == 0 {
        0
    } else {
        let few = nodes.drop_last();
        let i = lemma_code_block(few);
        assert forall|j: int| 0 <= j < nodes.len() - 1 implies few[j] == #[trigger] nodes[j] by {}
        if spec_code_block(few) is Some {
            i
        } else {
            nodes.len() - 1
        }
    }
}

/// A code block with none around it is the outermost one.
proof fn lemma_code_block_is(nodes: Seq<Node>, i: int)
    requires
        0 <= i < nodes.len(),
        nodes[i].kind is CodeBlock,
        forall|j: int| 0 <= j < i ==> !((#[trigger] nodes[j]).kind is CodeBlock),
    ensures
        spec_code_block(nodes) == Some(nodes[i].at),
{
    let found = lemma_code_block(nodes);
    assert(!(spec_code_block(nodes) is None)) by {
        if spec_code_block(nodes) is None {
            assert(!(nodes[i].kind is CodeBlock));
        }
    }
    if found < i {
        assert(!(nodes[found].kind is CodeBlock));
    } else if i < found {
        assert(!(nodes[i].kind is CodeBlock));
    }
}

/// The style inside one more node.
proof fn lemma_style_push(nodes: Seq<Node>, node: Node)
    ensures
        spec_style(nodes.push(node)) == spec_style_in(node.kind, node.at, spec_style(nodes)),
{
    let more = nodes.push(node);
    assert(more.drop_last() =~= nodes);
    assert(more[nodes.len() as int] == node);
    assert forall|i: int| 0 <= i < nodes.len() implies #[trigger] nodes[i] == more[i] by {}
    let old = spec_style(nodes);
    let new = spec_style(more);
    assert(new.bold == (old.bold || node.kind is Bold));
    assert(new.italic == (old.italic || node.kind is Italic));
    assert(new.strike == (old.strike || node.kind is Strike));
    assert(new.code == (old.code || node.kind is Code || node.kind is CodeBlock));
    assert(new.spoiler == (old.spoiler || node.kind is Spoiler));
    assert(new.mention == spec_style_in(node.kind, node.at, old).mention);
}

/// Whether a `summary` that starts at `s` inside these nodes is the own one of
/// the innermost, a `details`.
spec fn spec_own_summary(tokens: Seq<RichTokenModel>, nodes: Seq<Node>, node: Node) -> bool {
    nodes.len() > 0 && nodes.last().kind is Details && node.kind is Summary && spec_first_summary(
        tokens,
        nodes.last().at,
        node.at,
    )
}

/// OL-3. What one more node leaves out: a `details`' own `summary` opens it,
/// and nothing else does.
proof fn lemma_left_out_push(tokens: Seq<RichTokenModel>, nodes: Seq<Node>, node: Node)
    ensures
        spec_left_out(tokens, nodes.push(node)) == if spec_own_summary(tokens, nodes, node) {
            spec_left_out(tokens, nodes.drop_last())
        } else {
            spec_left_out(tokens, nodes) || node.kind is Details || node.kind is Quote
                || node.kind is Table
        },
{
    let more = nodes.push(node);
    let last = nodes.len() as int;
    assert(more[last] == node);
    assert forall|i: int| 0 <= i < last implies #[trigger] nodes[i] == more[i] by {}
    assert forall|i: int| 0 <= i < last - 1 implies #[trigger] spec_leaves_out(tokens, more, i)
        == spec_leaves_out(tokens, nodes, i) by {
        assert(more[i] == nodes[i]);
        assert(more[i + 1] == nodes[i + 1]);
    }
    assert(spec_leaves_out(tokens, more, last) == (node.kind is Details || node.kind is Quote
        || node.kind is Table));
    if spec_own_summary(tokens, nodes, node) {
        let few = nodes.drop_last();
        assert(!spec_leaves_out(tokens, more, last - 1));
        assert forall|i: int| 0 <= i < last - 1 implies #[trigger] spec_leaves_out(tokens, few, i)
            == spec_leaves_out(tokens, more, i) by {
            assert(few[i] == more[i]);
            assert(more[i + 1] == nodes[i + 1]);
            if i + 1 < few.len() {
                assert(few[i + 1] == more[i + 1]);
            }
        }
        if spec_left_out(tokens, more) {
            let i = choose|i: int|
                0 <= i < more.len() && #[trigger] spec_leaves_out(tokens, more, i);
            assert(spec_leaves_out(tokens, few, i));
        }
        if spec_left_out(tokens, few) {
            let i = choose|i: int| 0 <= i < few.len() && #[trigger] spec_leaves_out(tokens, few, i);
            assert(spec_leaves_out(tokens, more, i));
        }
    } else {
        if last > 0 {
            assert(spec_leaves_out(tokens, more, last - 1) == spec_leaves_out(
                tokens,
                nodes,
                last - 1,
            ));
        }
        if spec_left_out(tokens, more) {
            let i = choose|i: int|
                0 <= i < more.len() && #[trigger] spec_leaves_out(tokens, more, i);
            if i < last {
                assert(spec_leaves_out(tokens, nodes, i));
            }
        }
        if spec_left_out(tokens, nodes) {
            let i = choose|i: int|
                0 <= i < nodes.len() && #[trigger] spec_leaves_out(tokens, nodes, i);
            assert(spec_leaves_out(tokens, more, i));
        }
    }
}

/// OL-8. The outermost code block with one more node.
proof fn lemma_code_block_push(nodes: Seq<Node>, node: Node)
    ensures
        spec_code_block(nodes.push(node)) == if spec_code_block(nodes) is Some {
            spec_code_block(nodes)
        } else if node.kind is CodeBlock {
            Some(node.at)
        } else {
            None
        },
{
    assert(nodes.push(node).drop_last() =~= nodes);
}

// ---- Helper lemmas: one token more ----
/// OL-3. Whether no `summary` has started in a node yet, one token on.
proof fn lemma_first_summary_step(tokens: Seq<RichTokenModel>, d: int, k: int)
    requires
        d < k,
    ensures
        spec_first_summary(tokens, d, k + 1) == (spec_first_summary(tokens, d, k) && !(spec_parent(
            tokens,
            k,
        ) == Some(d) && spec_kind_at(tokens, k) == Some(KindModel::Summary))),
{
    if spec_first_summary(tokens, d, k + 1) {
        assert forall|q: int|
            d < q < k && #[trigger] spec_parent(tokens, q) == Some(d) implies spec_kind_at(
            tokens,
            q,
        ) != Some(KindModel::Summary) by {}
    }
}

/// OL-8. What has shown in a code block, and whether its line has ended, one
/// token on.
proof fn lemma_since_step(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, s: int, k: int)
    requires
        s < k,
    ensures
        spec_shown_since(input, tokens, s, k + 1) == (spec_shown_since(input, tokens, s, k)
            || spec_shows_at(input, tokens, k)),
        spec_line_over(input, tokens, s, k + 1) == (spec_line_over(input, tokens, s, k)
            || spec_breaks_line(input, tokens, s, k)),
{
    if spec_shown_since(input, tokens, s, k) {
        let i = choose|i: int| s < i < k && #[trigger] spec_shows_at(input, tokens, i);
        assert(s < i < k + 1);
    }
    if spec_line_over(input, tokens, s, k) {
        let i = choose|i: int| s < i < k && #[trigger] spec_breaks_line(input, tokens, s, i);
        assert(s < i < k + 1);
    }
}

/// OL-6. Whether something divides, one token on.
proof fn lemma_divided_step(tokens: Seq<RichTokenModel>, j: int, k: int)
    requires
        j < k,
    ensures
        spec_divided(tokens, j, k) == (spec_divided(tokens, j, k - 1) || spec_divides(tokens, k)),
        !spec_divided(tokens, k, k),
{
    if spec_divided(tokens, j, k - 1) {
        let i = choose|i: int| j < i <= k - 1 && #[trigger] spec_divides(tokens, i);
        assert(j < i <= k);
    }
}

/// The last token that gives a part is one of those before.
proof fn lemma_last(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, upto: int)
    requires
        0 <= upto,
    ensures
        -1 <= spec_last(input, tokens, upto) < upto,
    decreases upto,
{
    if upto > 0 {
        lemma_last(input, tokens, upto - 1);
    }
}

// ---- Helper lemmas: the bytes of a text ----
/// OL-8. Where a line ends, from any place on.
proof fn lemma_line_end(bytes: Seq<u8>, len: int, shown: bool, at: int)
    requires
        0 <= at <= len <= bytes.len(),
    ensures
        at <= spec_line_end(bytes, len, shown, at) <= len,
        spec_line_end(bytes, len, shown, at) < len ==> bytes[spec_line_end(bytes, len, shown, at)]
            == 0x0a && (shown || spec_solid(bytes, spec_line_end(bytes, len, shown, at))),
        forall|b: int|
            at <= b < spec_line_end(bytes, len, shown, at) && #[trigger] bytes[b] == 0x0a ==> !shown
                && !spec_solid(bytes, b),
    decreases len - at,
{
    if at < len && !(bytes[at] == 0x0a && (shown || spec_solid(bytes, at))) {
        lemma_line_end(bytes, len, shown, at + 1);
    }
}

/// What the first bytes of a text show, one byte on.
proof fn lemma_solid_step(bytes: Seq<u8>, at: int)
    requires
        0 <= at < bytes.len(),
    ensures
        spec_solid(bytes, at + 1) == (spec_solid(bytes, at) || !spec_ascii_space(bytes[at])),
{
    if spec_solid(bytes, at) {
        let b = choose|b: int|
            0 <= b < at && b < bytes.len() && !spec_ascii_space(#[trigger] bytes[b]);
        assert(0 <= b < at + 1);
    }
    if !spec_ascii_space(bytes[at]) {
        assert(0 <= at < at + 1);
    }
}

/// OL-1. What is kept of a text: nothing, or as many bytes as the token says,
/// and then they are a start of an input text.
proof fn lemma_kept(input: Seq<HtmlToken>, source: int, len: int)
    ensures
        0 <= spec_kept(input, source, len) <= spec_bytes_at(input, source).len(),
        spec_kept(input, source, len) > 0 ==> spec_kept(input, source, len) == len && spec_text_ok(
            input,
            source,
            len,
        ),
{
}

/// OL-1. A start of a text that is kept, up to where a line ends in it, is a
/// start of it too: a line feed is no part of another character.
proof fn lemma_line_end_is_a_boundary(input: Seq<HtmlToken>, source: int, len: int, shown: bool)
    ensures
        ({
            let kept = spec_kept(input, source, len);
            let end = spec_line_end(spec_bytes_at(input, source), kept, shown, 0);
            &&& 0 <= end <= kept
            &&& end > 0 ==> spec_text_ok(input, source, end)
        }),
{
    let kept = spec_kept(input, source, len);
    let bytes = spec_bytes_at(input, source);
    let end = spec_line_end(bytes, kept, shown, 0);
    lemma_kept(input, source, len);
    lemma_line_end(bytes, kept, shown, 0);
    if 0 < end < kept {
        if let HtmlToken::Text(text) = input[source] {
            assert(bytes == vstd::utf8::encode_utf8(text@));
            vstd::utf8::encode_utf8_valid_utf8(text@);
            assert(!vstd::utf8::is_continuation_byte(bytes[end]));
            vstd::utf8::is_char_boundary_iff_not_is_continuation_byte(bytes, end);
        }
    }
}

/// OL-1. A text token that has all bytes of its text shows them all.
proof fn lemma_a_whole_text(input: Seq<HtmlToken>, source: int)
    ensures
        spec_kept(input, source, spec_bytes_at(input, source).len() as int) == spec_bytes_at(
            input,
            source,
        ).len(),
        spec_kept(input, source, 0) == 0,
{
    let bytes = spec_bytes_at(input, source);
    if bytes.len() > 0 {
        if let HtmlToken::Text(text) = input[source] {
            assert(bytes == vstd::utf8::encode_utf8(text@));
            vstd::utf8::encode_utf8_valid_utf8(text@);
            vstd::utf8::is_char_boundary_start_end_of_seq(bytes);
        }
    }
}

/// OL-4. A cut is no later than asked for.
proof fn lemma_cut_is_within(bytes: Seq<u8>, at: int)
    requires
        0 <= at,
    ensures
        0 <= spec_cut(bytes, at) <= at,
    decreases at,
{
    if at > 0 {
        lemma_cut_is_within(bytes, at - 1);
    }
}

/// OL-4. What a cut steps back over is inside a character.
proof fn lemma_cut_skips(bytes: Seq<u8>, at: int)
    requires
        0 <= at < bytes.len(),
    ensures
        forall|b: int|
            spec_cut(bytes, at) < b <= at ==> vstd::utf8::is_continuation_byte(#[trigger] bytes[b]),
    decreases at,
{
    if at > 0 && vstd::utf8::is_continuation_byte(bytes[at]) {
        lemma_cut_skips(bytes, at - 1);
    }
}

// ---- Helper lemmas: what one token gives ----
/// What is known of the part that the token at `k` gives.
proof fn lemma_part(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, k: int)
    requires
        0 <= k < tokens.len(),
    ensures
        spec_part(input, tokens, k) matches Some(part) ==> {
            &&& !(part is Space)
            &&& spec_part_from(tokens, part, k)
            &&& spec_part_text(part) >= 0
            &&& tokens[k] is Text || tokens[k] is Image || spec_kind_at(tokens, k) == Some(
                KindModel::Table,
            )
            &&& (part matches LinePartModel::Text { source, len, .. } ==> spec_text_ok(
                input,
                source,
                len,
            ) && (tokens[k] matches RichTokenModel::Text { len: all, .. } && spec_kept(
                input,
                source,
                all,
            ) == all))
            &&& spec_part_mention(part) == spec_style(spec_nodes(tokens, k)).mention
        },
{
    lemma_ol2_covered_as_the_sanitizer_says(tokens, k);
    if let RichTokenModel::Text { source, len } = tokens[k] {
        lemma_kept(input, source, len);
        if let Some(s) = spec_code_block(spec_nodes(tokens, k)) {
            lemma_line_end_is_a_boundary(input, source, len, spec_shown_since(input, tokens, s, k));
        }
    }
}

/// OL-2. The mention of the part that the token at `k` gives is a Matrix link
/// among the tokens.
proof fn lemma_part_mention(tokens: Seq<RichTokenModel>, k: int)
    requires
        0 <= k < tokens.len() <= usize::MAX,
    ensures
        spec_style(spec_nodes(tokens, k)).mention matches Some(link) ==> link < tokens.len() && (
        spec_kind_at(tokens, link as int) matches Some(KindModel::MatrixLink { .. })),
{
    let nodes = spec_nodes(tokens, k);
    let i = lemma_mention(nodes);
    if spec_mention(nodes) is Some {
        lemma_node(tokens, k, i);
    }
}

// ---- Helper lemmas: the walk is the specification ----
/// What the walk gives for a token is the part that the token gives.
proof fn lemma_given(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, k: int, w: Walk)
    requires
        spec_walk_ok(input, tokens, k, w),
    ensures
        spec_given(input, w, tokens[k], k) == spec_part(input, tokens, k),
{
}

/// The frame of the innermost node.
proof fn lemma_last_frame(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, k: int, w: Walk)
    requires
        spec_walk_ok(input, tokens, k, w),
    ensures
        w.frames.len() == spec_nodes(tokens, k).len(),
        w.frames.len() > 0 ==> w.frames.last() == spec_frame(tokens, k, w.frames.len() - 1),
{
    if w.frames.len() > 0 {
        assert(w.frames[w.frames.len() - 1] == spec_frame(tokens, k, w.frames.len() - 1));
    }
}

/// The frames after one more token.
proof fn lemma_next_frames(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, k: int, w: Walk)
    requires
        0 <= k < tokens.len(),
        spec_walk_ok(input, tokens, k, w),
    ensures
        spec_frames_ok(tokens, k + 1, spec_next_frames(w, tokens[k])),
{
    let nodes = spec_nodes(tokens, k);
    let more = spec_nodes(tokens, k + 1);
    let frames = spec_next_frames(w, tokens[k]);
    let last = nodes.len() - 1;
    lemma_last_frame(input, tokens, k, w);
    assert(frames.len() == more.len());
    assert forall|i: int| 0 <= i < frames.len() implies #[trigger] frames[i] == spec_frame(
        tokens,
        k + 1,
        i,
    ) by {
        if i < nodes.len() {
            assert(more[i] == nodes[i]);
            assert(more.take(i) =~= nodes.take(i));
            assert(w.frames[i] == spec_frame(tokens, k, i));
            lemma_node(tokens, k, i);
            lemma_first_summary_step(tokens, nodes[i].at, k);
            if i < last {
                lemma_nodes_rise(tokens, k, i, last);
                assert(frames[i] == w.frames[i]);
            }
        } else {
            assert(more.take(i) =~= nodes);
            assert(more[i].at == k);
            assert(spec_first_summary(tokens, k, k + 1));
        }
    }
}

/// The style after one more token.
proof fn lemma_next_style(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, k: int, w: Walk)
    requires
        0 <= k < tokens.len(),
        spec_walk_ok(input, tokens, k, w),
    ensures
        spec_next_style(w, tokens[k], k) == spec_style(spec_nodes(tokens, k + 1)),
{
    let nodes = spec_nodes(tokens, k);
    lemma_last_frame(input, tokens, k, w);
    if let RichTokenModel::Open { kind, .. } = tokens[k] {
        lemma_style_push(nodes, Node { kind, at: k });
    }
}

/// OL-3. What is left out after one more token.
proof fn lemma_next_out(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, k: int, w: Walk)
    requires
        0 <= k < tokens.len(),
        spec_walk_ok(input, tokens, k, w),
    ensures
        spec_next_out(w, tokens[k]) == spec_left_out(tokens, spec_nodes(tokens, k + 1)),
{
    let nodes = spec_nodes(tokens, k);
    lemma_last_frame(input, tokens, k, w);
    if let RichTokenModel::Open { kind, .. } = tokens[k] {
        lemma_left_out_push(tokens, nodes, Node { kind, at: k });
    }
}

/// OL-8. The state of the code block after one more token.
proof fn lemma_next_code(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, k: int, w: Walk)
    requires
        0 <= k < tokens.len(),
        spec_walk_ok(input, tokens, k, w),
    ensures
        spec_next_code(input, w, tokens[k], k) == spec_code_at(input, tokens, k + 1),
{
    let nodes = spec_nodes(tokens, k);
    lemma_last_frame(input, tokens, k, w);
    lemma_given(input, tokens, k, w);
    let i = lemma_code_block(nodes);
    if let Some(s) = spec_code_block(nodes) {
        lemma_node(tokens, k, i);
        lemma_since_step(input, tokens, s, k);
        if let RichTokenModel::Text { source, len } = tokens[k] {
            lemma_kept(input, source, len);
            lemma_line_end(
                spec_bytes_at(input, source),
                spec_kept(input, source, len),
                spec_shown_since(input, tokens, s, k),
                0,
            );
        }
    }
    if let RichTokenModel::Open { kind, .. } = tokens[k] {
        lemma_code_block_push(nodes, Node { kind, at: k });
        assert(!spec_shown_since(input, tokens, k, k + 1));
        assert(!spec_line_over(input, tokens, k, k + 1));
    }
}

/// OL-6. The gap after one more token, and whether that token makes one.
proof fn lemma_next_gap(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, k: int, w: Walk)
    requires
        0 <= k < tokens.len(),
        spec_walk_ok(input, tokens, k, w),
    ensures
        (w.gap || spec_token_gap(w, tokens[k])) == spec_divided(
            tokens,
            spec_last(input, tokens, k),
            k,
        ),
        spec_next(input, w, tokens[k], k).gap == spec_divided(
            tokens,
            spec_last(input, tokens, k + 1),
            k,
        ),
{
    lemma_last_frame(input, tokens, k, w);
    lemma_given(input, tokens, k, w);
    lemma_last(input, tokens, k);
    lemma_divided_step(tokens, spec_last(input, tokens, k), k);
    assert(spec_token_gap(w, tokens[k]) == spec_divides(tokens, k));
}

/// The walk after the first `k` tokens knows what the specification says of
/// the position there.
proof fn lemma_walk(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, k: int)
    requires
        0 <= k <= tokens.len(),
    ensures
        spec_walk_ok(input, tokens, k, spec_walk(input, tokens, k)),
    decreases k,
{
    let now = spec_walk(input, tokens, k);
    if k > 0 {
        let w = spec_walk(input, tokens, k - 1);
        lemma_walk(input, tokens, k - 1);
        lemma_given(input, tokens, k - 1, w);
        lemma_next_frames(input, tokens, k - 1, w);
        lemma_next_style(input, tokens, k - 1, w);
        lemma_next_out(input, tokens, k - 1, w);
        lemma_next_code(input, tokens, k - 1, w);
        lemma_next_gap(input, tokens, k - 1, w);
    } else {
        assert(spec_nodes(tokens, 0) == Seq::<Node>::empty());
        assert(now.style == spec_style(spec_nodes(tokens, 0)));
        assert(!spec_left_out(tokens, spec_nodes(tokens, 0)));
        assert(spec_code_at(input, tokens, 0) is Outside);
        assert(!spec_divided(tokens, -1, -1));
    }
}

// ---- Helper lemmas: the parts of a row ----
/// The places of a row with one more part.
proof fn lemma_placed_push(
    input: Seq<HtmlToken>,
    tokens: Seq<RichTokenModel>,
    at: int,
    parts: Seq<LinePartModel>,
    places: Seq<int>,
    part: LinePartModel,
    divided: bool,
)
    requires
        0 <= at < tokens.len(),
        spec_row_placed(input, tokens, at, parts, places),
        spec_part(input, tokens, at) == Some(part),
        !(part is Space),
        parts.len() > 0 ==> divided == spec_parted(tokens, places.last(), at),
    ensures
        spec_row_placed(
            input,
            tokens,
            at + 1,
            spec_with(parts, part, divided),
            spec_places_with(places, at, divided),
        ),
{
    let more = spec_with(parts, part, divided);
    let spots = spec_places_with(places, at, divided);
    let n = parts.len() as int;
    let last = more.len() - 1;
    assert(more.len() == spots.len());
    assert(more[last] == part);
    assert(spots[last] == at);
    assert forall|i: int| 0 <= i < n implies #[trigger] more[i] == parts[i] by {}
    assert forall|i: int| 0 <= i < n implies #[trigger] spots[i] == places[i] by {}
    assert forall|i: int| n <= i < more.len() implies #[trigger] spots[i] == at by {}
    assert forall|i: int| n <= i < last implies (#[trigger] more[i]) is Space by {}
    assert forall|i: int, j: int|
        #![trigger spots[i], spots[j]]
        0 <= i < j < spots.len() implies spots[i] < spots[j] || (more[i] is Space && j == i + 1
        && spots[i] == spots[j]) by {
        if j < n {
            assert(places[i] < places[j] || (parts[i] is Space && j == i + 1 && places[i]
                == places[j]));
        } else if i < n {
            assert(places[i] < at);
        } else {
            assert(more[i] is Space);
        }
    }
    assert forall|i: int| 0 <= i < more.len() && !((#[trigger] more[i]) is Space) implies spec_part(
        input,
        tokens,
        spots[i],
    ) == Some(more[i]) by {
        if i < n {
            assert(more[i] == parts[i]);
        } else {
            assert(i == last);
        }
    }
    assert forall|i: int| 0 <= i < more.len() implies #[trigger] spec_spaced(
        tokens,
        more,
        spots,
        i,
    ) by {
        if i < n {
            assert(spec_spaced(tokens, parts, places, i));
            assert(more[i] == parts[i]);
            if 0 < i {
                assert(more[i - 1] == parts[i - 1]);
                assert(spots[i - 1] == places[i - 1]);
            }
            if i + 1 < n {
                assert(more[i + 1] == parts[i + 1]);
                assert(spots[i + 1] == places[i + 1]);
            }
        } else if n > 0 {
            assert(more[n - 1] == parts[n - 1]);
            assert(spots[n - 1] == places[n - 1]);
            if i < last {
                assert(more[i + 1] == part);
                assert(spots[i + 1] == at);
            }
        }
    }
    assert forall|k: int|
        0 <= k < at + 1 && #[trigger] spec_part(input, tokens, k) is Some implies spots.contains(
        k,
    ) by {
        if k < at {
            assert(places.contains(k));
            let i = choose|i: int| 0 <= i < places.len() && places[i] == k;
            assert(spots[i] == k);
        } else {
            assert(spots[last] == k);
        }
    }
}

/// The parts of the first `k` tokens have the places that `spec_places` names.
proof fn lemma_row_placed(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, k: int)
    requires
        0 <= k <= tokens.len(),
    ensures
        spec_row_placed(
            input,
            tokens,
            k,
            spec_row(input, tokens, k),
            spec_places(input, tokens, k),
        ),
    decreases k,
{
    if k > 0 {
        let at = k - 1;
        let parts = spec_row(input, tokens, at);
        let places = spec_places(input, tokens, at);
        lemma_row_placed(input, tokens, at);
        if let Some(part) = spec_part(input, tokens, at) {
            let before = spec_last(input, tokens, at);
            lemma_part(input, tokens, at);
            if parts.len() > 0 {
                let last = parts.len() - 1;
                assert(!(parts[last] is Space));
                assert(places[last] == before);
                lemma_part(input, tokens, before);
                lemma_ol6_what_divides_two_parts(tokens, before, at);
            }
            lemma_placed_push(
                input,
                tokens,
                at,
                parts,
                places,
                part,
                spec_divided(tokens, before, at),
            );
        } else {
            assert forall|q: int|
                0 <= q < k && #[trigger] spec_part(
                    input,
                    tokens,
                    q,
                ) is Some implies places.contains(q) by {
                assert(q < at);
            }
        }
    }
}

/// Every part of a row holds no less than no text.
proof fn lemma_row_texts(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, k: int)
    requires
        0 <= k <= tokens.len(),
    ensures
        forall|i: int|
            0 <= i < spec_row(input, tokens, k).len() ==> spec_part_text(
                #[trigger] spec_row(input, tokens, k)[i],
            ) >= 0,
{
    let row = spec_row(input, tokens, k);
    let places = spec_places(input, tokens, k);
    lemma_row_placed(input, tokens, k);
    assert forall|i: int| 0 <= i < row.len() implies spec_part_text(#[trigger] row[i]) >= 0 by {
        if !(row[i] is Space) {
            assert(0 <= places[i] < k);
            lemma_part(input, tokens, places[i]);
        }
    }
}

/// The parts of fewer tokens are the start of the parts of more.
proof fn lemma_row_prefix(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, a: int, b: int)
    requires
        0 <= a <= b,
    ensures
        spec_row(input, tokens, a).len() <= spec_row(input, tokens, b).len(),
        spec_row(input, tokens, b).take(spec_row(input, tokens, a).len() as int) == spec_row(
            input,
            tokens,
            a,
        ),
    decreases b,
{
    let few = spec_row(input, tokens, a);
    if a == b {
        assert(few.take(few.len() as int) =~= few);
    } else {
        let before = spec_row(input, tokens, b - 1);
        let row = spec_row(input, tokens, b);
        lemma_row_prefix(input, tokens, a, b - 1);
        assert(before.len() <= row.len());
        assert(row.take(before.len() as int) =~= before);
        assert(row.take(few.len() as int) =~= before.take(few.len() as int));
    }
}

// ---- Helper lemmas: the limits ----
/// The text of a list of parts with one more.
proof fn lemma_sum_push(parts: Seq<LinePartModel>, part: LinePartModel)
    ensures
        spec_text_sum(parts.push(part)) == spec_text_sum(parts) + spec_part_text(part),
{
    assert(parts.push(part).drop_last() =~= parts);
}

/// The text and the number of parts with one more after a space.
proof fn lemma_sum_with(parts: Seq<LinePartModel>, part: LinePartModel, divided: bool)
    ensures
        spec_text_sum(spec_with(parts, part, divided)) == spec_text_sum(parts) + spec_part_text(
            part,
        ),
        spec_with(parts, part, divided).len() == parts.len() + (if divided && parts.len() > 0 {
            2int
        } else {
            1int
        }),
        spec_with(parts, part, divided).last() == part,
{
    if divided && parts.len() > 0 {
        let space = LinePartModel::Space {
            spoiler: spec_part_covered(parts.last()) && spec_part_covered(part),
        };
        lemma_sum_push(parts, space);
        lemma_sum_push(parts.push(space), part);
    } else {
        lemma_sum_push(parts, part);
    }
}

/// More of a row holds no less text.
proof fn lemma_sum_rises(row: Seq<LinePartModel>, a: int, b: int)
    requires
        0 <= a <= b <= row.len(),
        forall|i: int| 0 <= i < row.len() ==> spec_part_text(#[trigger] row[i]) >= 0,
    ensures
        spec_text_sum(row.take(a)) <= spec_text_sum(row.take(b)),
    decreases b,
{
    if a < b {
        lemma_sum_rises(row, a, b - 1);
        assert(row.take(b).drop_last() =~= row.take(b - 1));
        assert(row.take(b).last() == row[b - 1]);
    }
}

/// What `spec_most` finds: a start that fits, and the next longer one, if it
/// is not the last asked for, does not.
proof fn lemma_most_fits(row: Seq<LinePartModel>, n: int)
    requires
        0 <= n <= row.len(),
    ensures
        0 <= spec_most(row, n) <= n,
        spec_fits(row.take(spec_most(row, n))),
        spec_most(row, n) < n ==> !spec_fits(row.take(spec_most(row, n) + 1)),
    decreases n,
{
    if n <= 0 {
        assert(row.take(0).len() == 0);
        assert(spec_text_sum(row.take(0)) == 0);
    } else if !spec_fits(row.take(n)) {
        lemma_most_fits(row, n - 1);
    }
}

/// A start of a row that fits, when the next longer one does not, is the
/// longest that does.
proof fn lemma_most_is(row: Seq<LinePartModel>, n: int, m: int)
    requires
        0 <= m < n <= row.len(),
        spec_fits(row.take(m)),
        !spec_fits(row.take(m + 1)),
        forall|i: int| 0 <= i < row.len() ==> spec_part_text(#[trigger] row[i]) >= 0,
    ensures
        spec_most(row, n) == m,
        !spec_fits(row.take(n)),
    decreases n,
{
    lemma_sum_rises(row, m + 1, n);
    if n - 1 > m {
        lemma_most_is(row, n - 1, m);
    } else {
        assert(spec_most(row, m) == m);
    }
}

/// A row that fits is the line.
proof fn lemma_all_fits(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>)
    requires
        spec_fits(spec_whole(input, tokens)),
    ensures
        spec_line(input, tokens) == spec_whole(input, tokens),
{
    let row = spec_whole(input, tokens);
    assert(row.take(row.len() as int) =~= row);
}

/// OL-4, OL-5. The line of a message whose parts begin with `before` and one
/// more that has no room: where the pass stops.
proof fn lemma_cut_here(
    input: Seq<HtmlToken>,
    row: Seq<LinePartModel>,
    before: Seq<LinePartModel>,
    part: LinePartModel,
    divided: bool,
)
    requires
        spec_fits(before),
        before.len() > 0 ==> !(before.last() is Space),
        !(part is Space),
        spec_with(before, part, divided).len() <= row.len(),
        row.take(spec_with(before, part, divided).len() as int) == spec_with(before, part, divided),
        !spec_fits(spec_with(before, part, divided)),
        forall|i: int| 0 <= i < row.len() ==> spec_part_text(#[trigger] row[i]) >= 0,
    ensures
        spec_cut_row(input, row) == spec_stop(input, before, part, divided),
        !spec_fits(row),
{
    let more = spec_with(before, part, divided);
    let n = before.len() as int;
    lemma_sum_with(before, part, divided);
    assert(forall|i: int| 0 <= i < more.len() ==> #[trigger] more[i] == row[i]) by {
        assert forall|i: int| 0 <= i < more.len() implies #[trigger] more[i] == row[i] by {
            assert(row.take(more.len() as int)[i] == row[i]);
        }
    }
    assert(row.take(n) =~= before);
    assert(row.take(row.len() as int) =~= row);
    if divided && n > 0 {
        let space = LinePartModel::Space {
            spoiler: spec_part_covered(before.last()) && spec_part_covered(part),
        };
        assert(row[n] == space);
        assert(row[n + 1] == part);
        assert(row.take(n + 1) =~= before.push(space));
        lemma_sum_push(before, space);
        assert(row.take(n + 2) =~= more);
        if n + 1 <= LINE_MAX_PARTS {
            lemma_most_is(row, row.len() as int, n + 1);
            assert(before.push(space).drop_last() =~= before);
        } else {
            lemma_most_is(row, row.len() as int, n);
        }
    } else {
        assert(row[n] == part);
        assert(row.take(n + 1) =~= more);
        lemma_most_is(row, row.len() as int, n);
    }
}

/// OL-5. A line is the start of the message's row, and fits.
proof fn lemma_line_is_a_start(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>)
    ensures
        spec_start_of(input, spec_line(input, tokens), spec_whole(input, tokens)),
        spec_fits(spec_line(input, tokens)),
{
    let k = tokens.len() as int;
    let row = spec_whole(input, tokens);
    let places = spec_places(input, tokens, k);
    let line = spec_line(input, tokens);
    let n = spec_most(row, row.len() as int);
    lemma_row_placed(input, tokens, k);
    lemma_row_texts(input, tokens, k);
    lemma_most_fits(row, row.len() as int);
    if n == row.len() {
        assert(row.take(n) =~= row);
    } else {
        let some = row.take(n);
        if n > 0 && some.last() is Space {
            assert(row[n - 1] is Space);
            assert(spec_spaced(tokens, row, places, n - 1));
            lemma_sum_push(some.drop_last(), some.last());
            assert(some.drop_last().push(some.last()) =~= some);
            assert(some.drop_last().last() == row[n - 2]);
        }
        if let LinePartModel::Text { source, len, style } = row[n] {
            let room = LINE_MAX_TEXT - spec_text_sum(some);
            let keep = spec_cut(spec_bytes_at(input, source), room);
            if n < LINE_MAX_PARTS && keep > 0 {
                assert(0 <= places[n] < k);
                lemma_part(input, tokens, places[n]);
                assert(row.take(n + 1) =~= some.push(row[n]));
                lemma_sum_push(some, row[n]);
                lemma_sum_push(some, LinePartModel::Text { source, len: keep, style });
                if let HtmlToken::Text(text) = input[source] {
                    lemma_hs5_a_cut_is_at_a_character_boundary(text@, room);
                }
            }
        }
    }
}

/// OL-1, OL-2, OL-5, OL-6. A start of a message's row has the places of its
/// parts.
proof fn lemma_start_placed(
    input: Seq<HtmlToken>,
    tokens: Seq<RichTokenModel>,
    row: Seq<LinePartModel>,
    places: Seq<int>,
    line: Seq<LinePartModel>,
    whole: bool,
)
    requires
        spec_row_placed(input, tokens, tokens.len() as int, row, places),
        spec_start_of(input, line, row),
        whole ==> line == row,
    ensures
        spec_placed(input, tokens, line, places.take(line.len() as int), whole),
{
    let n = line.len() as int;
    let spots = places.take(n);
    assert forall|i: int| 0 <= i < n implies #[trigger] spots[i] == places[i] by {}
    assert forall|i: int| 0 <= i < n implies ((#[trigger] line[i]) is Space) == (row[i] is Space)
        && spec_part_covered(line[i]) == spec_part_covered(row[i]) by {}
    assert forall|i: int| 0 <= i < n implies spec_part_from(
        tokens,
        #[trigger] line[i],
        spots[i],
    ) by {
        if !(row[i] is Space) {
            assert(0 <= places[i] < tokens.len());
            lemma_part(input, tokens, places[i]);
        }
    }
    assert forall|i: int| 0 <= i < n implies #[trigger] spec_spaced(tokens, line, spots, i) by {
        assert(spec_spaced(tokens, row, places, i));
        assert(spots[i] == places[i]);
        assert((line[i] is Space) == (row[i] is Space));
        if 0 < i {
            assert(spots[i - 1] == places[i - 1]);
            assert((line[i - 1] is Space) == (row[i - 1] is Space));
        }
        if i + 1 < n {
            assert(spots[i + 1] == places[i + 1]);
            assert((line[i + 1] is Space) == (row[i + 1] is Space));
        }
    }
    assert forall|i: int| 0 <= i < n && !((#[trigger] line[i]) is Space) implies {
        let given = spec_part(input, tokens, spots[i]);
        given is Some && (whole || i + 1 < n ==> given == Some(line[i]))
    } by {
        assert(!(row[i] is Space));
    }
    assert forall|k: int|
        0 <= k < tokens.len() && #[trigger] spec_part(input, tokens, k) is Some && (whole || (
        spots.len() > 0 && k <= spots.last())) implies spots.contains(k) by {
        assert(places.contains(k));
        let i = choose|i: int| 0 <= i < places.len() && places[i] == k;
        if i >= n {
            assert(places[n - 1] < places[i] || (row[n - 1] is Space && i == n && places[n - 1]
                == places[i]));
        }
        assert(spots[i] == k);
    }
}

/// OL-1, OL-2. The parts of a line in the words of `rich_line`'s contract.
proof fn lemma_line_in_words(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>)
    requires
        tokens.len() <= usize::MAX,
    ensures
        forall|i: int|
            0 <= i < spec_line(input, tokens).len() ==> match #[trigger] spec_line(
                input,
                tokens,
            )[i] {
                LinePartModel::Text { source, len, .. } => spec_text_ok(input, source, len),
                LinePartModel::Image { at, .. } => 0 <= at < tokens.len() && tokens[at] is Image,
                _ => true,
            },
        forall|i: int|
            0 <= i < spec_line(input, tokens).len() ==> (spec_part_mention(
                #[trigger] spec_line(input, tokens)[i],
            ) matches Some(link) ==> link < tokens.len() && (spec_kind_at(
                tokens,
                link as int,
            ) matches Some(KindModel::MatrixLink { .. }))),
{
    let k = tokens.len() as int;
    let row = spec_whole(input, tokens);
    let places = spec_places(input, tokens, k);
    let line = spec_line(input, tokens);
    lemma_line_is_a_start(input, tokens);
    lemma_row_placed(input, tokens, k);
    assert forall|i: int| 0 <= i < line.len() implies match #[trigger] line[i] {
        LinePartModel::Text { source, len, .. } => spec_text_ok(input, source, len),
        LinePartModel::Image { at, .. } => 0 <= at < tokens.len() && tokens[at] is Image,
        _ => true,
    } by {
        assert(spec_alike(input, line[i], row[i]));
        if !(row[i] is Space) {
            assert(0 <= places[i] < k);
            lemma_part(input, tokens, places[i]);
        }
    }
    assert forall|i: int| 0 <= i < line.len() implies (spec_part_mention(
        #[trigger] line[i],
    ) matches Some(link) ==> link < tokens.len() && (spec_kind_at(tokens, link as int) matches Some(
        KindModel::MatrixLink { .. },
    ))) by {
        assert(spec_alike(input, line[i], row[i]));
        if !(row[i] is Space) {
            assert(0 <= places[i] < k);
            lemma_part(input, tokens, places[i]);
            lemma_part_mention(tokens, places[i]);
        }
    }
}

/// OL-7. Whether parts are blank with one more.
proof fn lemma_blank_with(
    input: Seq<HtmlToken>,
    parts: Seq<LinePartModel>,
    part: LinePartModel,
    divided: bool,
)
    ensures
        spec_blank(input, spec_with(parts, part, divided)) == (spec_blank(input, parts)
            && !spec_part_shows(input, part)),
{
    let more = spec_with(parts, part, divided);
    assert(more[more.len() - 1] == part);
    assert forall|i: int| 0 <= i < parts.len() implies #[trigger] parts[i] == more[i] by {}
    if spec_blank(input, more) {
        assert(!spec_part_shows(input, more[more.len() - 1]));
        assert forall|i: int| 0 <= i < parts.len() implies !spec_part_shows(
            input,
            #[trigger] parts[i],
        ) by {
            assert(!spec_part_shows(input, more[i]));
        }
    }
    if spec_blank(input, parts) && !spec_part_shows(input, part) {
        assert forall|i: int| 0 <= i < more.len() implies !spec_part_shows(
            input,
            #[trigger] more[i],
        ) by {
            if i < parts.len() {
                assert(!spec_part_shows(input, parts[i]));
            }
        }
    }
}

/// OL-4, OL-5. Where the walk gives the first part that has no room, the line
/// ends as `spec_stop` has it.
proof fn lemma_the_pass_stops(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, k: int)
    requires
        0 <= k < tokens.len(),
        ({
            let w = spec_walk(input, tokens, k);
            let given = spec_given(input, w, tokens[k], k);
            &&& spec_fits(w.row)
            &&& given is Some
            &&& !spec_fits(spec_with(w.row, given->0, w.gap || spec_token_gap(w, tokens[k])))
        }),
    ensures
        ({
            let w = spec_walk(input, tokens, k);
            let given = spec_given(input, w, tokens[k], k);
            spec_line(input, tokens) == spec_stop(
                input,
                w.row,
                given->0,
                w.gap || spec_token_gap(w, tokens[k]),
            )
        }),
        !spec_fits(spec_whole(input, tokens)),
{
    let w = spec_walk(input, tokens, k);
    lemma_walk(input, tokens, k);
    lemma_given(input, tokens, k, w);
    lemma_next_gap(input, tokens, k, w);
    lemma_part(input, tokens, k);
    lemma_row_placed(input, tokens, k);
    lemma_row_texts(input, tokens, tokens.len() as int);
    lemma_row_prefix(input, tokens, k + 1, tokens.len() as int);
    lemma_cut_here(
        input,
        spec_whole(input, tokens),
        w.row,
        spec_given(input, w, tokens[k], k)->0,
        w.gap || spec_token_gap(w, tokens[k]),
    );
}

// ---- Helper lemmas: the examples ----
/// The frame of a node of kind `kind`.
spec fn spec_mark(
    kind: KindModel,
    style: LineStyle,
    out: bool,
    summed: bool,
    code_block: bool,
) -> Frame {
    Frame {
        style,
        out,
        details: kind is Details,
        summed,
        block: spec_parts_lines(kind),
        code_block,
    }
}

/// Whether two walks stand alike.
spec fn spec_same(a: Walk, b: Walk) -> bool {
    &&& a.frames =~= b.frames
    &&& a.style == b.style
    &&& a.out == b.out
    &&& a.code == b.code
    &&& a.gap == b.gap
    &&& a.row =~= b.row
}

/// The first texts of an example, of one byte each, show it.
proof fn lemma_letters(input: Seq<HtmlToken>, count: int)
    requires
        forall|i: int| 0 <= i < count ==> (#[trigger] spec_bytes_at(input, i)).len() == 1,
    ensures
        forall|i: int| 0 <= i < count ==> #[trigger] spec_kept(input, i, 1) == 1,
{
    assert forall|i: int| 0 <= i < count implies #[trigger] spec_kept(input, i, 1) == 1 by {
        assert(spec_bytes_at(input, i).len() == 1);
        lemma_a_whole_text(input, i);
    }
}

/// A few parts of a few bytes each fit.
proof fn lemma_few_fit(parts: Seq<LinePartModel>)
    requires
        forall|i: int| 0 <= i < parts.len() ==> spec_part_text(#[trigger] parts[i]) <= 10,
    ensures
        spec_text_sum(parts) <= 10 * parts.len(),
    decreases parts.len(),
{
    if parts.len() > 0 {
        assert(parts.last() == parts[parts.len() - 1]);
        assert forall|i: int| 0 <= i < parts.drop_last().len() implies spec_part_text(
            #[trigger] parts.drop_last()[i],
        ) <= 10 by {
            assert(parts.drop_last()[i] == parts[i]);
        }
        lemma_few_fit(parts.drop_last());
    }
}

/// The line of a message whose walk gives a few short parts.
proof fn lemma_short_line(
    input: Seq<HtmlToken>,
    tokens: Seq<RichTokenModel>,
    parts: Seq<LinePartModel>,
)
    requires
        spec_walk(input, tokens, tokens.len() as int).row == parts,
        parts.len() <= 12,
        forall|i: int| 0 <= i < parts.len() ==> spec_part_text(#[trigger] parts[i]) <= 10,
    ensures
        spec_line(input, tokens) == parts,
{
    lemma_walk(input, tokens, tokens.len() as int);
    lemma_few_fit(parts);
    lemma_all_fits(input, tokens);
}

// ---- OL-1: what a text shows ----
/// OL-1, OL-5. What the sanitizer kept of a text is shown in full: a text
/// token of at least one byte that ends on a character boundary, as HS-5 has
/// every one of them, shows all its bytes, and any other shows none.
pub proof fn lemma_ol1_what_the_sanitizer_kept(input: Seq<HtmlToken>, source: int, len: int)
    ensures
        0 <= spec_kept(input, source, len),
        spec_kept(input, source, len) == len || spec_kept(input, source, len) == 0,
        0 <= source < input.len() && (input[source] matches HtmlToken::Text(text) && 0 <= len
            <= vstd::utf8::encode_utf8(text@).len() && vstd::utf8::is_char_boundary(
            vstd::utf8::encode_utf8(text@),
            len,
        )) ==> spec_kept(input, source, len) == len,
{
    lemma_kept(input, source, len);
}

// ---- OL-2 and the styles ----
/// The sanitizer's own list of the open nodes (HS-9) is this module's, each
/// node as whether it is a spoiler.
proof fn lemma_open_nodes(tokens: Seq<RichTokenModel>, k: int)
    requires
        0 <= k <= tokens.len(),
    ensures
        spec_output_open(tokens.take(k)).len() == spec_nodes(tokens, k).len(),
        forall|i: int|
            #![trigger spec_nodes(tokens, k)[i]]
            #![trigger spec_output_open(tokens.take(k))[i]]
            0 <= i < spec_nodes(tokens, k).len() ==> spec_output_open(tokens.take(k))[i] == (
            spec_nodes(tokens, k)[i].kind is Spoiler),
    decreases k,
{
    if k > 0 {
        lemma_open_nodes(tokens, k - 1);
        assert(tokens.take(k).drop_last() =~= tokens.take(k - 1));
        assert(tokens.take(k).last() == tokens[k - 1]);
        let before = spec_nodes(tokens, k - 1);
        let nodes = spec_nodes(tokens, k);
        let open_before = spec_output_open(tokens.take(k - 1));
        let open = spec_output_open(tokens.take(k));
        assert forall|i: int| 0 <= i < nodes.len() implies open[i] == ((
        #[trigger] nodes[i]).kind is Spoiler) by {
            if i < before.len() {
                assert(nodes[i] == before[i]);
                assert(open[i] == open_before[i]);
            }
        }
    }
}

/// OL-2. A part is covered exactly when a spoiler node holds its token, as the
/// sanitizer's own rule (HS-9) reads the nodes that are open there.
pub proof fn lemma_ol2_covered_as_the_sanitizer_says(tokens: Seq<RichTokenModel>, k: int)
    requires
        0 <= k <= tokens.len(),
    ensures
        spec_style(spec_nodes(tokens, k)).spoiler == spec_output_open(tokens.take(k)).contains(
            true,
        ),
{
    let nodes = spec_nodes(tokens, k);
    let open = spec_output_open(tokens.take(k));
    lemma_open_nodes(tokens, k);
    if spec_style(nodes).spoiler {
        let i = choose|i: int| 0 <= i < nodes.len() && (#[trigger] nodes[i]).kind is Spoiler;
        assert(open[i]);
    }
    if open.contains(true) {
        let i = choose|i: int| 0 <= i < open.len() && open[i] == true;
        assert(nodes[i].kind is Spoiler);
    }
}

/// OL-2 with HS-9, from the message's markup to the line: whatever comes from
/// inside a spoiler element of the message, however deep in it, after however
/// many nodes in it have ended, and under any limits, is covered on the line.
pub proof fn lemma_ol2_what_a_spoiler_element_holds_is_covered(
    input: Seq<HtmlToken>,
    limits: Limits,
    theme: Theme,
    tokens: Seq<RichTokenModel>,
    shortened: bool,
    i: int,
)
    requires
        spec_sanitized_ok(input, limits, theme, tokens, shortened),
        0 <= i < spec_line(input, tokens).len(),
    ensures
        spec_line(input, tokens)[i] matches LinePartModel::Text { source, style, .. } ==> (
        spec_input_open(input, source).contains(true) ==> style.spoiler),
        spec_line(input, tokens)[i] matches LinePartModel::Image { at, style } ==> ((spec_source(
            tokens[at],
        ) matches Some(source) && spec_input_open(input, source).contains(true)) ==> style.spoiler),
{
    let k = tokens.len() as int;
    let row = spec_whole(input, tokens);
    let places = spec_places(input, tokens, k);
    let part = spec_line(input, tokens)[i];
    lemma_line_is_a_start(input, tokens);
    lemma_row_placed(input, tokens, k);
    assert(spec_alike(input, part, row[i]));
    if !(row[i] is Space) {
        let at = places[i];
        assert(0 <= at < k);
        lemma_part(input, tokens, at);
        if let Some(source) = spec_source(tokens[at]) {
            if spec_input_open(input, source).contains(true) {
                lemma_hs9_a_token_from_inside_a_spoiler(
                    input,
                    limits,
                    theme,
                    tokens,
                    shortened,
                    at,
                );
            }
        }
    }
}

/// OL-2 and the other styles, by which nodes hold the position `k`: each style
/// is there exactly when such a node opened before it and has not ended; and a
/// mention is of the last Matrix link that did.
pub proof fn lemma_ol2_the_styles_of_the_nodes_around(tokens: Seq<RichTokenModel>, k: int)
    requires
        0 <= k <= tokens.len(),
    ensures
        spec_style(spec_nodes(tokens, k)).spoiler <==> exists|q: int| #[trigger]
            spec_holds(tokens, q, k) && spec_kind_at(tokens, q)->0 is Spoiler,
        spec_style(spec_nodes(tokens, k)).bold <==> exists|q: int| #[trigger]
            spec_holds(tokens, q, k) && spec_kind_at(tokens, q)->0 is Bold,
        spec_style(spec_nodes(tokens, k)).italic <==> exists|q: int| #[trigger]
            spec_holds(tokens, q, k) && spec_kind_at(tokens, q)->0 is Italic,
        spec_style(spec_nodes(tokens, k)).strike <==> exists|q: int| #[trigger]
            spec_holds(tokens, q, k) && spec_kind_at(tokens, q)->0 is Strike,
        spec_style(spec_nodes(tokens, k)).code <==> exists|q: int| #[trigger]
            spec_holds(tokens, q, k) && (spec_kind_at(tokens, q)->0 is Code || spec_kind_at(
                tokens,
                q,
            )->0 is CodeBlock),
        spec_style(spec_nodes(tokens, k)).mention is None <==> forall|q: int| #[trigger]
            spec_holds(tokens, q, k) ==> !(spec_kind_at(tokens, q)->0 is MatrixLink),
        forall|q: int| #[trigger]
            spec_holds(tokens, q, k) && spec_kind_at(tokens, q)->0 is MatrixLink && (forall|r: int|
                q < r && #[trigger] spec_holds(tokens, r, k) ==> !(spec_kind_at(
                    tokens,
                    r,
                )->0 is MatrixLink)) ==> spec_style(spec_nodes(tokens, k)).mention == Some(
                q as usize,
            ),
{
    let nodes = spec_nodes(tokens, k);
    let style = spec_style(nodes);
    assert forall|q: int| #[trigger] spec_holds(tokens, q, k) implies {
        let i = spec_nodes(tokens, q).len() as int;
        0 <= i < nodes.len() && nodes[i] == (Node { kind: spec_kind_at(tokens, q)->0, at: q })
    } by {
        lemma_holder(tokens, q, k);
    }
    assert forall|i: int| 0 <= i < nodes.len() implies {
        let q = (#[trigger] nodes[i]).at;
        spec_holds(tokens, q, k) && spec_kind_at(tokens, q) == Some(nodes[i].kind)
    } by {
        lemma_held(tokens, k, i);
    }
    let last = lemma_mention(nodes);
    if style.mention is Some {
        assert(spec_holds(tokens, nodes[last].at, k));
    }
    assert forall|q: int| #[trigger]
        spec_holds(tokens, q, k) && spec_kind_at(tokens, q)->0 is MatrixLink && (forall|r: int|
            q < r && #[trigger] spec_holds(tokens, r, k) ==> !(spec_kind_at(
                tokens,
                r,
            )->0 is MatrixLink)) implies style.mention == Some(q as usize) by {
        let i = spec_nodes(tokens, q).len() as int;
        assert(nodes[i].at == q);
        assert forall|j: int| i < j < nodes.len() implies !((
        #[trigger] nodes[j]).kind is MatrixLink) by {
            lemma_nodes_rise(tokens, k, i, j);
            assert(spec_holds(tokens, nodes[j].at, k));
        }
        lemma_mention_is(nodes, i);
    }
}

/// OL-2 by example, of a mention: `<a><b>a</b>b</a><a>c</a>d`, two Matrix links
/// side by side and texts of one byte. What is in the first names the first,
/// also after the bold node in it has ended, `c` names the second though
/// nothing stands between them, and `d` names none.
pub proof fn lemma_ol2_mentions_by_example(
    input: Seq<HtmlToken>,
    first: Seq<char>,
    second: Seq<char>,
    plain: LineStyle,
)
    requires
        forall|i: int| 0 <= i < 4 ==> (#[trigger] spec_bytes_at(input, i)).len() == 1,
        !plain.bold && !plain.italic && !plain.strike && !plain.code && plain.mention is None
            && !plain.spoiler,
    ensures
        spec_line(
            input,
            seq![
                RichTokenModel::Open { kind: KindModel::MatrixLink { href: first }, source: 9 },
                RichTokenModel::Open { kind: KindModel::Bold, source: 9 },
                RichTokenModel::Text { source: 0, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 1, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Open { kind: KindModel::MatrixLink { href: second }, source: 9 },
                RichTokenModel::Text { source: 2, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 3, len: 1 },
            ],
        ) == seq![
            LinePartModel::Text {
                source: 0,
                len: 1,
                style: LineStyle { bold: true, mention: Some(0usize), ..plain },
            },
            LinePartModel::Text {
                source: 1,
                len: 1,
                style: LineStyle { mention: Some(0usize), ..plain },
            },
            LinePartModel::Text {
                source: 2,
                len: 1,
                style: LineStyle { mention: Some(6usize), ..plain },
            },
            LinePartModel::Text { source: 3, len: 1, style: plain },
        ],
{
    lemma_letters(input, 4);
    assert(plain == spec_plain());
    let t = seq![
        RichTokenModel::Open { kind: KindModel::MatrixLink { href: first }, source: 9 },
        RichTokenModel::Open { kind: KindModel::Bold, source: 9 },
        RichTokenModel::Text { source: 0, len: 1 },
        RichTokenModel::Close,
        RichTokenModel::Text { source: 1, len: 1 },
        RichTokenModel::Close,
        RichTokenModel::Open { kind: KindModel::MatrixLink { href: second }, source: 9 },
        RichTokenModel::Text { source: 2, len: 1 },
        RichTokenModel::Close,
        RichTokenModel::Text { source: 3, len: 1 },
    ];
    assert(t.len() == 10);
    let w0 = spec_start();
    assert(spec_walk(input, t, 0) == w0);
    let f_1 = spec_mark(KindModel::MatrixLink { href: first }, plain, false, false, false);
    let style_1 = LineStyle { mention: Some(0usize), ..plain };
    let w1 = Walk { frames: seq![f_1], style: style_1, ..w0 };
    assert(spec_same(spec_walk(input, t, 1), w1));
    let f_2 = spec_mark(KindModel::Bold, style_1, false, false, false);
    let style_2 = LineStyle { mention: Some(0usize), bold: true, ..plain };
    let w2 = Walk { frames: seq![f_1, f_2], style: style_2, ..w1 };
    assert(spec_same(spec_walk(input, t, 2), w2));
    let row_1 = seq![LinePartModel::Text { source: 0, len: 1, style: style_2 }];
    let w3 = Walk { row: row_1, ..w2 };
    assert(spec_same(spec_walk(input, t, 3), w3));
    let w4 = Walk { row: row_1, ..w1 };
    assert(spec_same(spec_walk(input, t, 4), w4));
    let row_2 = seq![
        LinePartModel::Text { source: 0, len: 1, style: style_2 },
        LinePartModel::Text { source: 1, len: 1, style: style_1 },
    ];
    let w5 = Walk { row: row_2, ..w4 };
    assert(spec_same(spec_walk(input, t, 5), w5));
    let w6 = Walk { row: row_2, ..w0 };
    assert(spec_same(spec_walk(input, t, 6), w6));
    let f_3 = spec_mark(KindModel::MatrixLink { href: second }, plain, false, false, false);
    let style_3 = LineStyle { mention: Some(6usize), ..plain };
    let w7 = Walk { frames: seq![f_3], style: style_3, ..w6 };
    assert(spec_same(spec_walk(input, t, 7), w7));
    let row_3 = seq![
        LinePartModel::Text { source: 0, len: 1, style: style_2 },
        LinePartModel::Text { source: 1, len: 1, style: style_1 },
        LinePartModel::Text { source: 2, len: 1, style: style_3 },
    ];
    let w8 = Walk { row: row_3, ..w7 };
    assert(spec_same(spec_walk(input, t, 8), w8));
    let w9 = Walk { row: row_3, ..w6 };
    assert(spec_same(spec_walk(input, t, 9), w9));
    let row_4 = seq![
        LinePartModel::Text { source: 0, len: 1, style: style_2 },
        LinePartModel::Text { source: 1, len: 1, style: style_1 },
        LinePartModel::Text { source: 2, len: 1, style: style_3 },
        LinePartModel::Text { source: 3, len: 1, style: plain },
    ];
    let w10 = Walk { row: row_4, ..w9 };
    assert(spec_same(spec_walk(input, t, 10), w10));
    lemma_short_line(input, t, row_4);
}

/// OL-2 by example, `<spoiler><b>a</b>b<img></spoiler>c` with `a`, `b` and `c`
/// of one byte each: `b` and the image, after the bold node has ended inside
/// the spoiler, are as covered as `a`, and `c` is not.
pub proof fn lemma_ol2_by_example(
    input: Seq<HtmlToken>,
    reason: Option<Seq<char>>,
    src: Seq<char>,
    alt: Option<Seq<char>>,
)
    requires
        spec_bytes_at(input, 2) == seq![0x61u8],
        spec_bytes_at(input, 4) == seq![0x62u8],
        spec_bytes_at(input, 8) == seq![0x63u8],
    ensures
        spec_line(
            input,
            seq![
                RichTokenModel::Open { kind: KindModel::Spoiler { reason }, source: 0 },
                RichTokenModel::Open { kind: KindModel::Bold, source: 1 },
                RichTokenModel::Text { source: 2, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 4, len: 1 },
                RichTokenModel::Image { source: 5, src, alt },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 8, len: 1 },
            ],
        ) == seq![
            LinePartModel::Text {
                source: 2,
                len: 1,
                style: LineStyle {
                    bold: true,
                    italic: false,
                    strike: false,
                    code: false,
                    mention: None,
                    spoiler: true,
                },
            },
            LinePartModel::Text {
                source: 4,
                len: 1,
                style: LineStyle {
                    bold: false,
                    italic: false,
                    strike: false,
                    code: false,
                    mention: None,
                    spoiler: true,
                },
            },
            LinePartModel::Image {
                at: 5,
                style: LineStyle {
                    bold: false,
                    italic: false,
                    strike: false,
                    code: false,
                    mention: None,
                    spoiler: true,
                },
            },
            LinePartModel::Text {
                source: 8,
                len: 1,
                style: LineStyle {
                    bold: false,
                    italic: false,
                    strike: false,
                    code: false,
                    mention: None,
                    spoiler: false,
                },
            },
        ],
{
    lemma_a_whole_text(input, 2);
    lemma_a_whole_text(input, 4);
    lemma_a_whole_text(input, 8);
    let t = seq![
        RichTokenModel::Open { kind: KindModel::Spoiler { reason }, source: 0 },
        RichTokenModel::Open { kind: KindModel::Bold, source: 1 },
        RichTokenModel::Text { source: 2, len: 1 },
        RichTokenModel::Close,
        RichTokenModel::Text { source: 4, len: 1 },
        RichTokenModel::Image { source: 5, src, alt },
        RichTokenModel::Close,
        RichTokenModel::Text { source: 8, len: 1 },
    ];
    assert(t.len() == 8);
    let w0 = spec_start();
    assert(spec_walk(input, t, 0) == w0);
    let f_1 = spec_mark(KindModel::Spoiler { reason }, spec_plain(), false, false, false);
    let style_1 = LineStyle { spoiler: true, ..spec_plain() };
    let w1 = Walk { frames: seq![f_1], style: style_1, ..w0 };
    assert(spec_same(spec_walk(input, t, 1), w1));
    let f_2 = spec_mark(KindModel::Bold, style_1, false, false, false);
    let style_2 = LineStyle { spoiler: true, bold: true, ..spec_plain() };
    let w2 = Walk { frames: seq![f_1, f_2], style: style_2, ..w1 };
    assert(spec_same(spec_walk(input, t, 2), w2));
    let row_1 = seq![LinePartModel::Text { source: 2, len: 1, style: style_2 }];
    let w3 = Walk { row: row_1, ..w2 };
    assert(spec_same(spec_walk(input, t, 3), w3));
    let w4 = Walk { row: row_1, ..w1 };
    assert(spec_same(spec_walk(input, t, 4), w4));
    let row_2 = seq![
        LinePartModel::Text { source: 2, len: 1, style: style_2 },
        LinePartModel::Text { source: 4, len: 1, style: style_1 },
    ];
    let w5 = Walk { row: row_2, ..w4 };
    assert(spec_same(spec_walk(input, t, 5), w5));
    let row_3 = seq![
        LinePartModel::Text { source: 2, len: 1, style: style_2 },
        LinePartModel::Text { source: 4, len: 1, style: style_1 },
        LinePartModel::Image { at: 5, style: style_1 },
    ];
    let w6 = Walk { row: row_3, ..w5 };
    assert(spec_same(spec_walk(input, t, 6), w6));
    let w7 = Walk { row: row_3, ..w0 };
    assert(spec_same(spec_walk(input, t, 7), w7));
    let row_4 = seq![
        LinePartModel::Text { source: 2, len: 1, style: style_2 },
        LinePartModel::Text { source: 4, len: 1, style: style_1 },
        LinePartModel::Image { at: 5, style: style_1 },
        LinePartModel::Text { source: 8, len: 1, style: spec_plain() },
    ];
    let w8 = Walk { row: row_4, ..w7 };
    assert(spec_same(spec_walk(input, t, 8), w8));
    lemma_short_line(input, t, row_4);
}

// ---- OL-3: what is left out ----
/// OL-3. A `details` shows what it holds at `k`, by the levels, exactly when
/// the next node inside it there is the first `summary` that is its child.
proof fn lemma_its_summary(tokens: Seq<RichTokenModel>, d: int, k: int)
    requires
        spec_holds(tokens, d, k),
    ensures
        spec_in_its_summary(tokens, d, k) == ({
            let nodes = spec_nodes(tokens, k);
            let i = spec_nodes(tokens, d).len() as int;
            i + 1 < nodes.len() && nodes[i + 1].kind is Summary && spec_first_summary(
                tokens,
                d,
                nodes[i + 1].at,
            )
        }),
{
    let nodes = spec_nodes(tokens, k);
    let i = spec_nodes(tokens, d).len() as int;
    let own = i + 1 < nodes.len() && nodes[i + 1].kind is Summary && spec_first_summary(
        tokens,
        d,
        nodes[i + 1].at,
    );
    lemma_holder(tokens, d, k);
    if own {
        let s = nodes[i + 1].at;
        lemma_held(tokens, k, i + 1);
        lemma_nodes_rise(tokens, k, i, i + 1);
        lemma_holds_between(tokens, d, s, k);
        lemma_holds(tokens, d, s);
        assert(spec_level(tokens, s) == spec_level(tokens, d) + 1);
        assert forall|r: int|
            d < r < k && #[trigger] spec_level(tokens, r) == spec_level(tokens, d) + 1
                && spec_kind_at(tokens, r) == Some(KindModel::Summary) implies spec_holds(
            tokens,
            r,
            k,
        ) by {
            lemma_child(tokens, d, r, k);
            if r < s {
                assert(spec_parent(tokens, r) == Some(d));
                assert(false);
            }
            if s < r {
                assert(spec_level(tokens, r) > spec_level(tokens, s));
            }
        }
        assert(spec_holds(tokens, s, k));
        assert(spec_in_its_summary(tokens, d, k));
    }
    if spec_in_its_summary(tokens, d, k) {
        let s = choose|s: int|
            d < s && #[trigger] spec_holds(tokens, s, k) && spec_kind_at(tokens, s) == Some(
                KindModel::Summary,
            ) && spec_level(tokens, s) == spec_level(tokens, d) + 1;
        lemma_child(tokens, d, s, k);
        lemma_holder(tokens, s, k);
        assert(nodes[i + 1].at == s);
        assert forall|q: int|
            d < q < s && #[trigger] spec_parent(tokens, q) == Some(d) implies spec_kind_at(
            tokens,
            q,
        ) != Some(KindModel::Summary) by {
            lemma_child(tokens, d, q, k);
            if spec_kind_at(tokens, q) == Some(KindModel::Summary) {
                assert(spec_level(tokens, q) == spec_level(tokens, d) + 1);
                assert(spec_holds(tokens, q, k));
                assert(spec_level(tokens, s) > spec_level(tokens, q));
            }
        }
        assert(own);
    }
}

/// OL-3, by which nodes hold the position `k`: it is left out exactly when a
/// quotation or a table does, or a `details` does and its own `summary`, the
/// first that is its child, does not.
pub proof fn lemma_ol3_what_is_left_out(tokens: Seq<RichTokenModel>, k: int)
    requires
        0 <= k <= tokens.len(),
    ensures
        spec_left_out(tokens, spec_nodes(tokens, k)) <==> exists|q: int| #[trigger]
            spec_holds(tokens, q, k) && (spec_kind_at(tokens, q) == Some(KindModel::Quote)
                || spec_kind_at(tokens, q) == Some(KindModel::Table) || (spec_kind_at(tokens, q)
                == Some(KindModel::Details) && !spec_in_its_summary(tokens, q, k))),
{
    let nodes = spec_nodes(tokens, k);
    if spec_left_out(tokens, nodes) {
        let i = choose|i: int| 0 <= i < nodes.len() && #[trigger] spec_leaves_out(tokens, nodes, i);
        let q = nodes[i].at;
        lemma_held(tokens, k, i);
        if nodes[i].kind is Details {
            lemma_its_summary(tokens, q, k);
        }
        assert(spec_holds(tokens, q, k));
    }
    assert forall|q: int| #[trigger]
        spec_holds(tokens, q, k) && (spec_kind_at(tokens, q) == Some(KindModel::Quote)
            || spec_kind_at(tokens, q) == Some(KindModel::Table) || (spec_kind_at(tokens, q)
            == Some(KindModel::Details) && !spec_in_its_summary(
            tokens,
            q,
            k,
        ))) implies spec_left_out(tokens, nodes) by {
        let i = spec_nodes(tokens, q).len() as int;
        lemma_holder(tokens, q, k);
        if spec_kind_at(tokens, q) == Some(KindModel::Details) {
            lemma_its_summary(tokens, q, k);
        }
        assert(spec_leaves_out(tokens, nodes, i));
    }
}

/// The tokens of the example of OL-3 and OL-6.
spec fn spec_mixed() -> Seq<RichTokenModel> {
    seq![
        RichTokenModel::Open { kind: KindModel::Paragraph, source: 9 },
        RichTokenModel::Text { source: 0, len: 1 },
        RichTokenModel::Close,
        RichTokenModel::Open { kind: KindModel::Quote, source: 9 },
        RichTokenModel::Text { source: 1, len: 1 },
        RichTokenModel::Close,
        RichTokenModel::Open { kind: KindModel::Details, source: 9 },
        RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
        RichTokenModel::Text { source: 2, len: 1 },
        RichTokenModel::Close,
        RichTokenModel::Text { source: 3, len: 1 },
        RichTokenModel::Close,
        RichTokenModel::Text { source: 4, len: 1 },
        RichTokenModel::Open { kind: KindModel::Table, source: 9 },
        RichTokenModel::Text { source: 5, len: 1 },
        RichTokenModel::Close,
        RichTokenModel::Text { source: 6, len: 1 },
    ]
}

/// The walk over the first 6 of them.
proof fn lemma_mixed_begins(input: Seq<HtmlToken>, plain: LineStyle)
    requires
        forall|i: int| 0 <= i < 7 ==> (#[trigger] spec_bytes_at(input, i)).len() == 1,
        plain == spec_plain(),
    ensures
        ({
            let w0 = spec_start();
            let row_1 = seq![LinePartModel::Text { source: 0, len: 1, style: plain }];
            let w3 = Walk { gap: true, row: row_1, ..w0 };
            spec_same(spec_walk(input, spec_mixed(), 6), w3)
        }),
{
    lemma_letters(input, 7);
    let t = spec_mixed();
    assert(t.len() == 17);
    let w0 = spec_start();
    assert(spec_walk(input, t, 0) == w0);
    let f_1 = spec_mark(KindModel::Paragraph, plain, false, false, false);
    let w1 = Walk { frames: seq![f_1], gap: true, ..w0 };
    assert(spec_same(spec_walk(input, t, 1), w1));
    let row_1 = seq![LinePartModel::Text { source: 0, len: 1, style: plain }];
    let w2 = Walk { gap: false, row: row_1, ..w1 };
    assert(spec_same(spec_walk(input, t, 2), w2));
    let w3 = Walk { gap: true, row: row_1, ..w0 };
    assert(spec_same(spec_walk(input, t, 3), w3));
    let f_2 = spec_mark(KindModel::Quote, plain, false, false, false);
    let w4 = Walk { frames: seq![f_2], out: true, ..w3 };
    assert(spec_same(spec_walk(input, t, 4), w4));
    assert(spec_same(spec_walk(input, t, 5), w4));
    assert(spec_same(spec_walk(input, t, 6), w3));
}

/// OL-3 and OL-6 by example, with one-byte texts: of
/// `<p>a</p><blockquote>b</blockquote><details><summary>c</summary>d</details>e<table>f</table>g`
/// the line is `a c e [table] g`, with a space at each of the four places and
/// nowhere else.
pub proof fn lemma_ol3_ol6_by_example(input: Seq<HtmlToken>, plain: LineStyle)
    requires
        forall|i: int| 0 <= i < 7 ==> (#[trigger] spec_bytes_at(input, i)).len() == 1,
        !plain.bold && !plain.italic && !plain.strike && !plain.code && plain.mention is None
            && !plain.spoiler,
    ensures
        spec_line(
            input,
            seq![
                RichTokenModel::Open { kind: KindModel::Paragraph, source: 9 },
                RichTokenModel::Text { source: 0, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Open { kind: KindModel::Quote, source: 9 },
                RichTokenModel::Text { source: 1, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Open { kind: KindModel::Details, source: 9 },
                RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
                RichTokenModel::Text { source: 2, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 3, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 4, len: 1 },
                RichTokenModel::Open { kind: KindModel::Table, source: 9 },
                RichTokenModel::Text { source: 5, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 6, len: 1 },
            ],
        ) == seq![
            LinePartModel::Text { source: 0, len: 1, style: plain },
            LinePartModel::Space { spoiler: false },
            LinePartModel::Text { source: 2, len: 1, style: plain },
            LinePartModel::Space { spoiler: false },
            LinePartModel::Text { source: 4, len: 1, style: plain },
            LinePartModel::Space { spoiler: false },
            LinePartModel::Table { style: plain },
            LinePartModel::Space { spoiler: false },
            LinePartModel::Text { source: 6, len: 1, style: plain },
        ],
{
    lemma_letters(input, 7);
    assert(plain == spec_plain());
    let t = spec_mixed();
    assert(t.len() == 17);
    lemma_mixed_begins(input, plain);
    let w0 = spec_start();
    let row_1 = seq![LinePartModel::Text { source: 0, len: 1, style: plain }];
    let w3 = Walk { gap: true, row: row_1, ..w0 };
    let f_2 = spec_mark(KindModel::Quote, plain, false, false, false);
    let w4 = Walk { frames: seq![f_2], out: true, ..w3 };
    let f_3 = spec_mark(KindModel::Details, plain, false, false, false);
    let w7 = Walk { frames: seq![f_3], ..w4 };
    assert(spec_same(spec_walk(input, t, 7), w7));
    let f_4 = spec_mark(KindModel::Details, plain, false, true, false);
    let f_5 = spec_mark(KindModel::Summary, plain, true, false, false);
    let w8 = Walk { frames: seq![f_4, f_5], ..w3 };
    assert(spec_same(spec_walk(input, t, 8), w8));
    let row_2 = seq![
        LinePartModel::Text { source: 0, len: 1, style: plain },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Text { source: 2, len: 1, style: plain },
    ];
    let w9 = Walk { gap: false, row: row_2, ..w8 };
    assert(spec_same(spec_walk(input, t, 9), w9));
    let w10 = Walk { frames: seq![f_4], row: row_2, ..w7 };
    assert(spec_same(spec_walk(input, t, 10), w10));
    assert(spec_same(spec_walk(input, t, 11), w10));
    let w12 = Walk { row: row_2, ..w3 };
    assert(spec_same(spec_walk(input, t, 12), w12));
    let row_3 = seq![
        LinePartModel::Text { source: 0, len: 1, style: plain },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Text { source: 2, len: 1, style: plain },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Text { source: 4, len: 1, style: plain },
    ];
    let w13 = Walk { row: row_3, ..w0 };
    assert(spec_same(spec_walk(input, t, 13), w13));
    let row_4 = seq![
        LinePartModel::Text { source: 0, len: 1, style: plain },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Text { source: 2, len: 1, style: plain },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Text { source: 4, len: 1, style: plain },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Table { style: plain },
    ];
    let f_6 = spec_mark(KindModel::Table, plain, false, false, false);
    let w14 = Walk { frames: seq![f_6], out: true, row: row_4, ..w13 };
    assert(spec_same(spec_walk(input, t, 14), w14));
    assert(spec_same(spec_walk(input, t, 15), w14));
    let w16 = Walk { row: row_4, ..w12 };
    assert(spec_same(spec_walk(input, t, 16), w16));
    let row_5 = seq![
        LinePartModel::Text { source: 0, len: 1, style: plain },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Text { source: 2, len: 1, style: plain },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Text { source: 4, len: 1, style: plain },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Table { style: plain },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Text { source: 6, len: 1, style: plain },
    ];
    let w17 = Walk { row: row_5, ..w13 };
    assert(spec_same(spec_walk(input, t, 17), w17));
    lemma_short_line(input, t, row_5);
}

/// The tokens of the example of a `details` in a `summary`.
spec fn spec_nested() -> Seq<RichTokenModel> {
    seq![
        RichTokenModel::Open { kind: KindModel::Details, source: 9 },
        RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
        RichTokenModel::Text { source: 0, len: 1 },
        RichTokenModel::Open { kind: KindModel::Details, source: 9 },
        RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
        RichTokenModel::Text { source: 1, len: 1 },
        RichTokenModel::Close,
        RichTokenModel::Text { source: 2, len: 1 },
        RichTokenModel::Close,
        RichTokenModel::Text { source: 3, len: 1 },
        RichTokenModel::Close,
        RichTokenModel::Text { source: 4, len: 1 },
        RichTokenModel::Close,
        RichTokenModel::Text { source: 5, len: 1 },
    ]
}

/// The walk over the first 9 of them.
proof fn lemma_nested_begins(input: Seq<HtmlToken>, plain: LineStyle)
    requires
        forall|i: int| 0 <= i < 6 ==> (#[trigger] spec_bytes_at(input, i)).len() == 1,
        plain == spec_plain(),
    ensures
        ({
            let w0 = spec_start();
            let f_2 = spec_mark(KindModel::Details, plain, false, true, false);
            let f_3 = spec_mark(KindModel::Summary, plain, true, false, false);
            let w2 = Walk { frames: seq![f_2, f_3], gap: true, ..w0 };
            let row_2 = seq![
                LinePartModel::Text { source: 0, len: 1, style: plain },
                LinePartModel::Space { spoiler: false },
                LinePartModel::Text { source: 1, len: 1, style: plain },
            ];
            let w9 = Walk { row: row_2, ..w2 };
            spec_same(spec_walk(input, spec_nested(), 9), w9)
        }),
{
    lemma_letters(input, 6);
    let t = spec_nested();
    assert(t.len() == 14);
    let w0 = spec_start();
    assert(spec_walk(input, t, 0) == w0);
    let f_1 = spec_mark(KindModel::Details, plain, false, false, false);
    let w1 = Walk { frames: seq![f_1], out: true, gap: true, ..w0 };
    assert(spec_same(spec_walk(input, t, 1), w1));
    let f_2 = spec_mark(KindModel::Details, plain, false, true, false);
    let f_3 = spec_mark(KindModel::Summary, plain, true, false, false);
    let w2 = Walk { frames: seq![f_2, f_3], gap: true, ..w0 };
    assert(spec_same(spec_walk(input, t, 2), w2));
    let row_1 = seq![LinePartModel::Text { source: 0, len: 1, style: plain }];
    let w3 = Walk { gap: false, row: row_1, ..w2 };
    assert(spec_same(spec_walk(input, t, 3), w3));
    let w4 = Walk { frames: seq![f_2, f_3, f_1], row: row_1, ..w1 };
    assert(spec_same(spec_walk(input, t, 4), w4));
    let w5 = Walk { frames: seq![f_2, f_3, f_2, f_3], gap: true, ..w3 };
    assert(spec_same(spec_walk(input, t, 5), w5));
    let row_2 = seq![
        LinePartModel::Text { source: 0, len: 1, style: plain },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Text { source: 1, len: 1, style: plain },
    ];
    let w6 = Walk { gap: false, row: row_2, ..w5 };
    assert(spec_same(spec_walk(input, t, 6), w6));
    let w7 = Walk { frames: seq![f_2, f_3, f_2], row: row_2, ..w4 };
    assert(spec_same(spec_walk(input, t, 7), w7));
    assert(spec_same(spec_walk(input, t, 8), w7));
    let w9 = Walk { row: row_2, ..w2 };
    assert(spec_same(spec_walk(input, t, 9), w9));
}

/// OL-3. The example of `<details><summary>a</summary>b<summary>c</summary></details>d`.
proof fn lemma_own_summary_second(input: Seq<HtmlToken>, plain: LineStyle)
    requires
        forall|i: int| 0 <= i < 6 ==> (#[trigger] spec_bytes_at(input, i)).len() == 1,
        plain == spec_plain(),
    ensures
        spec_line(
            input,
            seq![
                RichTokenModel::Open { kind: KindModel::Details, source: 9 },
                RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
                RichTokenModel::Text { source: 0, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 1, len: 1 },
                RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
                RichTokenModel::Text { source: 2, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Close,
                RichTokenModel::Text { source: 3, len: 1 },
            ],
        ) == seq![
            LinePartModel::Text { source: 0, len: 1, style: plain },
            LinePartModel::Space { spoiler: false },
            LinePartModel::Text { source: 3, len: 1, style: plain },
        ],
{
    lemma_letters(input, 6);
    let t = seq![
        RichTokenModel::Open { kind: KindModel::Details, source: 9 },
        RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
        RichTokenModel::Text { source: 0, len: 1 },
        RichTokenModel::Close,
        RichTokenModel::Text { source: 1, len: 1 },
        RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
        RichTokenModel::Text { source: 2, len: 1 },
        RichTokenModel::Close,
        RichTokenModel::Close,
        RichTokenModel::Text { source: 3, len: 1 },
    ];
    assert(t.len() == 10);
    let w0 = spec_start();
    assert(spec_walk(input, t, 0) == w0);
    let f_1 = spec_mark(KindModel::Details, plain, false, false, false);
    let w1 = Walk { frames: seq![f_1], out: true, gap: true, ..w0 };
    assert(spec_same(spec_walk(input, t, 1), w1));
    let f_2 = spec_mark(KindModel::Details, plain, false, true, false);
    let f_3 = spec_mark(KindModel::Summary, plain, true, false, false);
    let w2 = Walk { frames: seq![f_2, f_3], gap: true, ..w0 };
    assert(spec_same(spec_walk(input, t, 2), w2));
    let row_1 = seq![LinePartModel::Text { source: 0, len: 1, style: plain }];
    let w3 = Walk { gap: false, row: row_1, ..w2 };
    assert(spec_same(spec_walk(input, t, 3), w3));
    let w4 = Walk { frames: seq![f_2], row: row_1, ..w1 };
    assert(spec_same(spec_walk(input, t, 4), w4));
    assert(spec_same(spec_walk(input, t, 5), w4));
    let w6 = Walk { out: true, gap: true, ..w3 };
    assert(spec_same(spec_walk(input, t, 6), w6));
    assert(spec_same(spec_walk(input, t, 7), w6));
    assert(spec_same(spec_walk(input, t, 8), w4));
    let w9 = Walk { gap: true, row: row_1, ..w0 };
    assert(spec_same(spec_walk(input, t, 9), w9));
    let row_2 = seq![
        LinePartModel::Text { source: 0, len: 1, style: plain },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Text { source: 3, len: 1, style: plain },
    ];
    let w10 = Walk { row: row_2, ..w0 };
    assert(spec_same(spec_walk(input, t, 10), w10));
    lemma_short_line(input, t, row_2);
}

/// OL-3. The example of a `details` in a `summary`.
proof fn lemma_own_summary_nested(input: Seq<HtmlToken>, plain: LineStyle)
    requires
        forall|i: int| 0 <= i < 6 ==> (#[trigger] spec_bytes_at(input, i)).len() == 1,
        plain == spec_plain(),
    ensures
        spec_line(
            input,
            seq![
                RichTokenModel::Open { kind: KindModel::Details, source: 9 },
                RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
                RichTokenModel::Text { source: 0, len: 1 },
                RichTokenModel::Open { kind: KindModel::Details, source: 9 },
                RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
                RichTokenModel::Text { source: 1, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 2, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 3, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 4, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 5, len: 1 },
            ],
        ) == seq![
            LinePartModel::Text { source: 0, len: 1, style: plain },
            LinePartModel::Space { spoiler: false },
            LinePartModel::Text { source: 1, len: 1, style: plain },
            LinePartModel::Space { spoiler: false },
            LinePartModel::Text { source: 3, len: 1, style: plain },
            LinePartModel::Space { spoiler: false },
            LinePartModel::Text { source: 5, len: 1, style: plain },
        ],
{
    lemma_letters(input, 6);
    let t = spec_nested();
    assert(t.len() == 14);
    lemma_nested_begins(input, plain);
    let w0 = spec_start();
    let f_1 = spec_mark(KindModel::Details, plain, false, false, false);
    let w1 = Walk { frames: seq![f_1], out: true, gap: true, ..w0 };
    let f_2 = spec_mark(KindModel::Details, plain, false, true, false);
    let f_3 = spec_mark(KindModel::Summary, plain, true, false, false);
    let w2 = Walk { frames: seq![f_2, f_3], gap: true, ..w0 };
    let row_1 = seq![LinePartModel::Text { source: 0, len: 1, style: plain }];
    let w3 = Walk { gap: false, row: row_1, ..w2 };
    let w4 = Walk { frames: seq![f_2, f_3, f_1], row: row_1, ..w1 };
    let row_2 = seq![
        LinePartModel::Text { source: 0, len: 1, style: plain },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Text { source: 1, len: 1, style: plain },
    ];
    let w7 = Walk { frames: seq![f_2, f_3, f_2], row: row_2, ..w4 };
    let row_3 = seq![
        LinePartModel::Text { source: 0, len: 1, style: plain },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Text { source: 1, len: 1, style: plain },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Text { source: 3, len: 1, style: plain },
    ];
    let w10 = Walk { row: row_3, ..w3 };
    assert(spec_same(spec_walk(input, t, 10), w10));
    let w11 = Walk { frames: seq![f_2], row: row_3, ..w7 };
    assert(spec_same(spec_walk(input, t, 11), w11));
    assert(spec_same(spec_walk(input, t, 12), w11));
    let w13 = Walk { gap: true, row: row_3, ..w0 };
    assert(spec_same(spec_walk(input, t, 13), w13));
    let row_4 = seq![
        LinePartModel::Text { source: 0, len: 1, style: plain },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Text { source: 1, len: 1, style: plain },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Text { source: 3, len: 1, style: plain },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Text { source: 5, len: 1, style: plain },
    ];
    let w14 = Walk { row: row_4, ..w0 };
    assert(spec_same(spec_walk(input, t, 14), w14));
    lemma_short_line(input, t, row_4);
}

/// OL-3. The example of a `summary` that is no child.
proof fn lemma_own_summary_further_in(input: Seq<HtmlToken>, plain: LineStyle)
    requires
        forall|i: int| 0 <= i < 6 ==> (#[trigger] spec_bytes_at(input, i)).len() == 1,
        plain == spec_plain(),
    ensures
        spec_line(
            input,
            seq![
                RichTokenModel::Open { kind: KindModel::Details, source: 9 },
                RichTokenModel::Open { kind: KindModel::Bold, source: 9 },
                RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
                RichTokenModel::Text { source: 0, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Close,
                RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
                RichTokenModel::Text { source: 1, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Close,
                RichTokenModel::Text { source: 2, len: 1 },
            ],
        ) == seq![
            LinePartModel::Text { source: 1, len: 1, style: plain },
            LinePartModel::Space { spoiler: false },
            LinePartModel::Text { source: 2, len: 1, style: plain },
        ],
{
    lemma_letters(input, 6);
    let t = seq![
        RichTokenModel::Open { kind: KindModel::Details, source: 9 },
        RichTokenModel::Open { kind: KindModel::Bold, source: 9 },
        RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
        RichTokenModel::Text { source: 0, len: 1 },
        RichTokenModel::Close,
        RichTokenModel::Close,
        RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
        RichTokenModel::Text { source: 1, len: 1 },
        RichTokenModel::Close,
        RichTokenModel::Close,
        RichTokenModel::Text { source: 2, len: 1 },
    ];
    assert(t.len() == 11);
    let w0 = spec_start();
    assert(spec_walk(input, t, 0) == w0);
    let f_1 = spec_mark(KindModel::Details, plain, false, false, false);
    let w1 = Walk { frames: seq![f_1], out: true, gap: true, ..w0 };
    assert(spec_same(spec_walk(input, t, 1), w1));
    let f_2 = spec_mark(KindModel::Bold, plain, true, false, false);
    let style_1 = LineStyle { bold: true, ..plain };
    let w2 = Walk { frames: seq![f_1, f_2], style: style_1, ..w1 };
    assert(spec_same(spec_walk(input, t, 2), w2));
    let f_3 = spec_mark(KindModel::Bold, plain, true, true, false);
    let f_4 = spec_mark(KindModel::Summary, style_1, true, false, false);
    let w3 = Walk { frames: seq![f_1, f_3, f_4], ..w2 };
    assert(spec_same(spec_walk(input, t, 3), w3));
    assert(spec_same(spec_walk(input, t, 4), w3));
    let w5 = Walk { frames: seq![f_1, f_3], ..w3 };
    assert(spec_same(spec_walk(input, t, 5), w5));
    assert(spec_same(spec_walk(input, t, 6), w1));
    let f_5 = spec_mark(KindModel::Details, plain, false, true, false);
    let f_6 = spec_mark(KindModel::Summary, plain, true, false, false);
    let w7 = Walk { frames: seq![f_5, f_6], gap: true, ..w0 };
    assert(spec_same(spec_walk(input, t, 7), w7));
    let row_1 = seq![LinePartModel::Text { source: 1, len: 1, style: plain }];
    let w8 = Walk { gap: false, row: row_1, ..w7 };
    assert(spec_same(spec_walk(input, t, 8), w8));
    let w9 = Walk { frames: seq![f_5], row: row_1, ..w1 };
    assert(spec_same(spec_walk(input, t, 9), w9));
    let w10 = Walk { gap: true, row: row_1, ..w0 };
    assert(spec_same(spec_walk(input, t, 10), w10));
    let row_2 = seq![
        LinePartModel::Text { source: 1, len: 1, style: plain },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Text { source: 2, len: 1, style: plain },
    ];
    let w11 = Walk { row: row_2, ..w0 };
    assert(spec_same(spec_walk(input, t, 11), w11));
    lemma_short_line(input, t, row_2);
}

/// OL-3 by example, of which `summary` is a `details`' own, with one-byte
/// texts:
///
/// - `<details><summary>a</summary>b<summary>c</summary></details>d` is `a d`:
///   the second is folded away like the rest.
/// - `<details><summary>a<details><summary>b</summary>c</details>d</summary>e</details>f`
///   is `a b d f`: a `details` in a summary shows its own, and the summary
///   around it goes on after it.
/// - `<details><b><summary>a</summary></b><summary>b</summary></details>c` is
///   `b c`: the first one is not a child of the `details`.
pub proof fn lemma_ol3_its_own_summary_by_example(input: Seq<HtmlToken>, plain: LineStyle)
    requires
        forall|i: int| 0 <= i < 6 ==> (#[trigger] spec_bytes_at(input, i)).len() == 1,
        !plain.bold && !plain.italic && !plain.strike && !plain.code && plain.mention is None
            && !plain.spoiler,
    ensures
        spec_line(
            input,
            seq![
                RichTokenModel::Open { kind: KindModel::Details, source: 9 },
                RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
                RichTokenModel::Text { source: 0, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 1, len: 1 },
                RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
                RichTokenModel::Text { source: 2, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Close,
                RichTokenModel::Text { source: 3, len: 1 },
            ],
        ) == seq![
            LinePartModel::Text { source: 0, len: 1, style: plain },
            LinePartModel::Space { spoiler: false },
            LinePartModel::Text { source: 3, len: 1, style: plain },
        ],
        spec_line(
            input,
            seq![
                RichTokenModel::Open { kind: KindModel::Details, source: 9 },
                RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
                RichTokenModel::Text { source: 0, len: 1 },
                RichTokenModel::Open { kind: KindModel::Details, source: 9 },
                RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
                RichTokenModel::Text { source: 1, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 2, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 3, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 4, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 5, len: 1 },
            ],
        ) == seq![
            LinePartModel::Text { source: 0, len: 1, style: plain },
            LinePartModel::Space { spoiler: false },
            LinePartModel::Text { source: 1, len: 1, style: plain },
            LinePartModel::Space { spoiler: false },
            LinePartModel::Text { source: 3, len: 1, style: plain },
            LinePartModel::Space { spoiler: false },
            LinePartModel::Text { source: 5, len: 1, style: plain },
        ],
        spec_line(
            input,
            seq![
                RichTokenModel::Open { kind: KindModel::Details, source: 9 },
                RichTokenModel::Open { kind: KindModel::Bold, source: 9 },
                RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
                RichTokenModel::Text { source: 0, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Close,
                RichTokenModel::Open { kind: KindModel::Summary, source: 9 },
                RichTokenModel::Text { source: 1, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Close,
                RichTokenModel::Text { source: 2, len: 1 },
            ],
        ) == seq![
            LinePartModel::Text { source: 1, len: 1, style: plain },
            LinePartModel::Space { spoiler: false },
            LinePartModel::Text { source: 2, len: 1, style: plain },
        ],
{
    assert(plain == spec_plain());
    lemma_own_summary_second(input, plain);
    lemma_own_summary_nested(input, plain);
    lemma_own_summary_further_in(input, plain);
}

// ---- OL-4, OL-5: the limits and what is there without them ----
/// OL-4. A text is cut as late as it can be: at a character boundary, with
/// none after it up to the room there is.
pub proof fn lemma_ol4_a_text_is_cut_as_late_as_it_can(text: Seq<char>, room: int)
    requires
        0 <= room < vstd::utf8::encode_utf8(text).len(),
    ensures
        0 <= spec_cut(vstd::utf8::encode_utf8(text), room) <= room,
        vstd::utf8::is_char_boundary(
            vstd::utf8::encode_utf8(text),
            spec_cut(vstd::utf8::encode_utf8(text), room),
        ),
        forall|b: int|
            spec_cut(vstd::utf8::encode_utf8(text), room) < b <= room
                ==> !#[trigger] vstd::utf8::is_char_boundary(vstd::utf8::encode_utf8(text), b),
{
    let bytes = vstd::utf8::encode_utf8(text);
    lemma_hs5_a_cut_is_at_a_character_boundary(text, room);
    lemma_cut_skips(bytes, room);
    vstd::utf8::encode_utf8_valid_utf8(text);
    assert forall|b: int|
        spec_cut(bytes, room) < b <= room implies !#[trigger] vstd::utf8::is_char_boundary(
        bytes,
        b,
    ) by {
        assert(vstd::utf8::is_continuation_byte(bytes[b]));
        vstd::utf8::is_char_boundary_iff_not_is_continuation_byte(bytes, b);
    }
}

/// OL-5. What no code block holds is on the line in full unless OL-3 leaves
/// it out: every image, every table as one part, and every text with all that
/// the sanitizer kept of it.
pub proof fn lemma_ol5_all_the_rest_is_there(
    input: Seq<HtmlToken>,
    tokens: Seq<RichTokenModel>,
    k: int,
)
    requires
        0 <= k < tokens.len(),
        !spec_left_out(tokens, spec_nodes(tokens, k)),
        forall|q: int| #[trigger]
            spec_holds(tokens, q, k) ==> spec_kind_at(tokens, q) != Some(KindModel::CodeBlock),
    ensures
        tokens[k] is Image ==> (spec_part(input, tokens, k) matches Some(
            LinePartModel::Image { .. },
        )),
        spec_kind_at(tokens, k) == Some(KindModel::Table) ==> (spec_part(
            input,
            tokens,
            k,
        ) matches Some(LinePartModel::Table { .. })),
        forall|source: int, len: int|
            tokens[k] == (RichTokenModel::Text { source, len }) && #[trigger] spec_kept(
                input,
                source,
                len,
            ) > 0 ==> (spec_part(input, tokens, k) matches Some(
                LinePartModel::Text { source: from, len: shown, .. },
            ) && from == source && shown == len),
{
    let nodes = spec_nodes(tokens, k);
    let i = lemma_code_block(nodes);
    if spec_code_block(nodes) is Some {
        lemma_held(tokens, k, i);
        assert(spec_kind_at(tokens, nodes[i].at) == Some(KindModel::CodeBlock));
    }
    if let RichTokenModel::Text { source, len } = tokens[k] {
        lemma_kept(input, source, len);
    }
}

/// OL-4, OL-5. A line is cut only where it is full: it holds all the parts
/// there is room for, or 127 where the next one would need a space and itself,
/// or the next text would run past 512 bytes.
pub proof fn lemma_ol5_a_cut_is_at_a_limit(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>)
    requires
        spec_line(input, tokens) != spec_whole(input, tokens),
    ensures
        !spec_fits(spec_whole(input, tokens)),
        spec_line(input, tokens).len() < spec_whole(input, tokens).len() || spec_text_sum(
            spec_line(input, tokens),
        ) < spec_text_sum(spec_whole(input, tokens)),
        spec_line(input, tokens).len() >= 127 || exists|n: int|
            0 < n <= spec_whole(input, tokens).len() && spec_line(input, tokens).len() <= n
                <= spec_line(input, tokens).len() + 2 && 512 < #[trigger] spec_text_sum(
                spec_whole(input, tokens).take(n),
            ),
{
    let k = tokens.len() as int;
    let row = spec_whole(input, tokens);
    let line = spec_line(input, tokens);
    let n = spec_most(row, row.len() as int);
    let some = row.take(n);
    if spec_fits(row) {
        lemma_all_fits(input, tokens);
    }
    assert(row.take(row.len() as int) =~= row);
    lemma_most_fits(row, row.len() as int);
    lemma_line_is_a_start(input, tokens);
    assert(n < row.len());
    let next = row.take(n + 1);
    assert(next =~= some.push(row[n]));
    lemma_sum_push(some, row[n]);
    assert(line.len() <= n + 1 && n <= line.len() + 1);
    if line.len() == row.len() {
        assert(n + 1 == row.len());
        assert(next =~= row);
        if let LinePartModel::Text { source, len, style } = row[n] {
            let keep = spec_cut(spec_bytes_at(input, source), LINE_MAX_TEXT - spec_text_sum(some));
            lemma_cut_is_within(spec_bytes_at(input, source), LINE_MAX_TEXT - spec_text_sum(some));
            lemma_sum_push(some, LinePartModel::Text { source, len: keep, style });
        }
    }
    if n < LINE_MAX_PARTS {
        assert(512 < spec_text_sum(row.take(n + 1)));
    }
}

/// OL-4, OL-5 by example. After one letter there is room for 511 bytes, which
/// falls inside the 256th of 300 letters of two bytes each: the line holds the
/// first 255, and nothing of what comes after, though a letter would fit.
pub proof fn lemma_ol4_ol5_by_example(input: Seq<HtmlToken>, plain: LineStyle)
    requires
        spec_bytes_at(input, 0) == seq![0x61u8],
        spec_bytes_at(input, 1).len() == 600,
        forall|i: int|
            0 <= i < 600 ==> #[trigger] spec_bytes_at(input, 1)[i] == (if i % 2 == 0 {
                0xc3u8
            } else {
                0xa9u8
            }),
        !plain.bold && !plain.italic && !plain.strike && !plain.code && plain.mention is None
            && !plain.spoiler,
    ensures
        ({
            let tokens = seq![
                RichTokenModel::Text { source: 0, len: 1 },
                RichTokenModel::Text { source: 1, len: 600 },
                RichTokenModel::Text { source: 0, len: 1 },
            ];
            &&& !spec_fits(spec_whole(input, tokens))
            &&& spec_line(input, tokens) == seq![
                LinePartModel::Text { source: 0, len: 1, style: plain },
                LinePartModel::Text { source: 1, len: 510, style: plain },
            ]
        }),
{
    let t = seq![
        RichTokenModel::Text { source: 0, len: 1 },
        RichTokenModel::Text { source: 1, len: 600 },
        RichTokenModel::Text { source: 0, len: 1 },
    ];
    let one = LinePartModel::Text { source: 0, len: 1, style: plain };
    let long = LinePartModel::Text { source: 1, len: 600, style: plain };
    let bytes = spec_bytes_at(input, 1);
    let row = spec_whole(input, t);
    assert(t.len() == 3);
    assert(spec_bytes_at(input, 0).len() == 1);
    lemma_a_whole_text(input, 0);
    lemma_a_whole_text(input, 1);
    assert(plain == spec_plain());
    assert(spec_walk(input, t, 0) == spec_start());
    assert(spec_same(spec_walk(input, t, 1), Walk { row: seq![one], ..spec_start() }));
    assert(spec_same(spec_walk(input, t, 2), Walk { row: seq![one, long], ..spec_start() }));
    assert(spec_same(spec_walk(input, t, 3), Walk { row: seq![one, long, one], ..spec_start() }));
    lemma_walk(input, t, 3);
    assert(row =~= seq![one, long, one]);
    lemma_few_fit(seq![one]);
    lemma_sum_push(Seq::empty(), one);
    assert(Seq::empty().push(one) =~= seq![one]);
    assert(spec_text_sum(seq![one]) == 1);
    lemma_sum_with(seq![one], long, false);
    assert(row.take(2) =~= spec_with(seq![one], long, false));
    lemma_cut_here(input, row, seq![one], long, false);
    assert(vstd::utf8::is_continuation_byte(bytes[511]));
    assert(!vstd::utf8::is_continuation_byte(bytes[510]));
    assert(spec_cut(bytes, 510) == 510);
    assert(spec_cut(bytes, 511) == 510);
    assert(spec_line(input, t) =~= seq![
        one,
        LinePartModel::Text { source: 1, len: 510, style: plain },
    ]);
}

// ---- OL-6: where there is a space ----
/// OL-6. The blocks are the kinds that the sanitizer does not count as inlines
/// (HS-5).
pub proof fn lemma_ol6_blocks_are_not_inlines(kind: KindModel)
    ensures
        spec_parts_lines(kind) == !spec_is_inline(kind),
{
}

/// The `Close` of a node that holds `a` and not `k` any more, which has the
/// node as the innermost one.
proof fn lemma_where_it_ends(tokens: Seq<RichTokenModel>, q: int, a: int, k: int) -> (i: int)
    requires
        spec_holds(tokens, q, a),
        a <= k <= tokens.len(),
        !spec_holds(tokens, q, k),
    ensures
        a <= i < k,
        tokens[i] is Close,
        spec_nodes(tokens, i).len() > 0,
        spec_kind_at(tokens, q) == Some(spec_nodes(tokens, i).last().kind),
    decreases k - a,
{
    lemma_holds_step(tokens, q, a);
    if spec_holds(tokens, q, a + 1) {
        lemma_where_it_ends(tokens, q, a + 1, k)
    } else {
        lemma_holder(tokens, q, a);
        lemma_holds(tokens, q, a);
        a
    }
}

/// OL-6, by which blocks hold what: two tokens that give parts stand on two
/// lines exactly when a line break or a rule is between them, or a block holds
/// the one and not the other, or lies between them.
pub proof fn lemma_ol6_what_divides_two_parts(tokens: Seq<RichTokenModel>, j: int, k: int)
    requires
        0 <= j < k < tokens.len(),
        tokens[j] is Text || tokens[j] is Image || spec_kind_at(tokens, j) == Some(
            KindModel::Table,
        ),
        tokens[k] is Text || tokens[k] is Image || spec_kind_at(tokens, k) == Some(
            KindModel::Table,
        ),
    ensures
        spec_divided(tokens, j, k) == spec_parted(tokens, j, k),
{
    if spec_divided(tokens, j, k) {
        let i = choose|i: int| j < i <= k && #[trigger] spec_divides(tokens, i);
        match tokens[i] {
            RichTokenModel::Open { kind, .. } => {
                lemma_ol6_blocks_are_not_inlines(kind);
                assert(spec_kind_at(tokens, i) is Some);
            },
            RichTokenModel::Close => {
                let nodes = spec_nodes(tokens, i);
                let q = nodes.last().at;
                let last = nodes.len() - 1;
                lemma_ol6_blocks_are_not_inlines(nodes.last().kind);
                lemma_held(tokens, i, last);
                if q < j {
                    lemma_holds_between(tokens, q, j, i);
                }
                assert(!spec_holds(tokens, q, i + 1)) by {
                    lemma_holds(tokens, q, i + 1);
                    assert(spec_nodes(tokens, i + 1).len() == last);
                }
                assert(!spec_holds(tokens, q, k)) by {
                    if spec_holds(tokens, q, k) {
                        lemma_holds_between(tokens, q, i + 1, k);
                    }
                }
                assert(spec_kind_at(tokens, q) is Some);
            },
            _ => {
                assert(i < k);
            },
        }
        assert(spec_parted(tokens, j, k));
    }
    if spec_parted(tokens, j, k) {
        if exists|i: int| j < i < k && ((#[trigger] tokens[i]) is Break || tokens[i] is Rule) {
            let i = choose|i: int|
                j < i < k && ((#[trigger] tokens[i]) is Break || tokens[i] is Rule);
            assert(spec_divides(tokens, i));
        } else {
            let q = choose|q: int|
                0 <= q <= k && #[trigger] spec_kind_at(tokens, q) is Some && !spec_is_inline(
                    spec_kind_at(tokens, q)->0,
                ) && (j < q || ((q == j || spec_holds(tokens, q, j)) && !spec_holds(tokens, q, k)));
            lemma_ol6_blocks_are_not_inlines(spec_kind_at(tokens, q)->0);
            if j < q {
                assert(spec_divides(tokens, q));
            } else {
                assert(spec_holds(tokens, q, j + 1)) by {
                    lemma_holds(tokens, q, j + 1);
                    if q < j {
                        lemma_holds(tokens, q, j);
                        lemma_holds_step(tokens, q, j);
                    }
                }
                let i = lemma_where_it_ends(tokens, q, j + 1, k);
                assert(spec_divides(tokens, i));
            }
        }
        assert(spec_divided(tokens, j, k));
    }
}

/// OL-1 to OL-3, OL-5 and OL-6, of the finished line: its parts have places
/// among the tokens as `spec_placed` says.
pub proof fn lemma_rl_every_part_has_its_place(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>)
    ensures
        exists|places: Seq<int>| #[trigger]
            spec_placed(
                input,
                tokens,
                spec_line(input, tokens),
                places,
                spec_fits(spec_whole(input, tokens)),
            ),
{
    let k = tokens.len() as int;
    let line = spec_line(input, tokens);
    let whole = spec_fits(spec_whole(input, tokens));
    let places = spec_places(input, tokens, k).take(line.len() as int);
    lemma_row_placed(input, tokens, k);
    lemma_line_is_a_start(input, tokens);
    if whole {
        lemma_all_fits(input, tokens);
    }
    lemma_start_placed(
        input,
        tokens,
        spec_whole(input, tokens),
        spec_places(input, tokens, k),
        line,
        whole,
    );
    assert(spec_placed(input, tokens, line, places, whole));
}

// ---- OL-7: nothing to show ----
/// OL-7 in values: no part shows anything exactly when there is no image and no
/// table and the texts are of HTML's five bytes of white space alone.
pub proof fn lemma_ol7_by_bytes(input: Seq<HtmlToken>, parts: Seq<LinePartModel>)
    ensures
        spec_blank(input, parts) <==> forall|i: int|
            0 <= i < parts.len() ==> match #[trigger] parts[i] {
                LinePartModel::Image { .. } | LinePartModel::Table { .. } => false,
                LinePartModel::Text { source, len, .. } => forall|b: int|
                    0 <= b < len && b < spec_bytes_at(input, source).len() ==> {
                        let byte = #[trigger] spec_bytes_at(input, source)[b];
                        byte == 9 || byte == 10 || byte == 12 || byte == 13 || byte == 32
                    },
                LinePartModel::Space { .. } => true,
            },
{
    if spec_blank(input, parts) {
        assert forall|i: int| 0 <= i < parts.len() implies match #[trigger] parts[i] {
            LinePartModel::Image { .. } | LinePartModel::Table { .. } => false,
            LinePartModel::Text { source, len, .. } => forall|b: int|
                0 <= b < len && b < spec_bytes_at(input, source).len() ==> {
                    let byte = #[trigger] spec_bytes_at(input, source)[b];
                    byte == 9 || byte == 10 || byte == 12 || byte == 13 || byte == 32
                },
            LinePartModel::Space { .. } => true,
        } by {
            assert(!spec_part_shows(input, parts[i]));
        }
    } else {
        let i = choose|i: int| 0 <= i < parts.len() && spec_part_shows(input, #[trigger] parts[i]);
        if let LinePartModel::Text { source, len, .. } = parts[i] {
            let bytes = spec_bytes_at(input, source);
            let b = choose|b: int|
                0 <= b < len && b < bytes.len() && !spec_ascii_space(#[trigger] bytes[b]);
            assert(spec_bytes_at(input, source)[b] == bytes[b]);
        }
    }
}

/// OL-7 with HS-8: of a message with nothing to draw the line answers `Body`,
/// and no part that shows is lost by it, but for the word that there is a
/// table: to the sanitizer that is a block, and here it has no content.
pub proof fn lemma_ol7_nothing_to_draw_shows_nothing(
    input: Seq<HtmlToken>,
    tokens: Seq<RichTokenModel>,
)
    requires
        spec_nothing_to_draw(input, tokens),
    ensures
        forall|i: int|
            0 <= i < spec_line(input, tokens).len() ==> !spec_part_shows(
                input,
                #[trigger] spec_line(input, tokens)[i],
            ) || spec_line(input, tokens)[i] is Table,
        spec_line_shows(
            spec_nothing_to_draw(input, tokens),
            input,
            spec_line(input, tokens),
        ) is Body,
{
    let k = tokens.len() as int;
    let row = spec_whole(input, tokens);
    let places = spec_places(input, tokens, k);
    let line = spec_line(input, tokens);
    lemma_line_is_a_start(input, tokens);
    lemma_row_placed(input, tokens, k);
    assert forall|i: int| 0 <= i < line.len() implies !spec_part_shows(input, #[trigger] line[i])
        || line[i] is Table by {
        assert(spec_alike(input, line[i], row[i]));
        if !(row[i] is Space) {
            let at = places[i];
            assert(0 <= at < k);
            lemma_part(input, tokens, at);
            assert(!spec_draws(input, tokens[at]));
            if let LinePartModel::Text { source, len, .. } = line[i] {
                if spec_part_shows(input, line[i]) {
                    let bytes = spec_bytes_at(input, source);
                    let b = choose|b: int|
                        0 <= b < len && b < bytes.len() && !spec_ascii_space(#[trigger] bytes[b]);
                    if let RichTokenModel::Text { len: all, .. } = tokens[at] {
                        lemma_kept(input, source, all);
                        assert(spec_token_text(input, tokens[at])[b] == bytes[b]);
                    }
                }
            }
        }
    }
}

/// OL-7 by example, with the text `a`: `<details>a</details>` and `<hr>` draw
/// something and have no part, so the line says that something was left out;
/// `<table></table>` has a part and draws nothing, so the line says the plain
/// body; and `a` is shown by its part.
pub proof fn lemma_ol7_by_example(input: Seq<HtmlToken>, plain: LineStyle)
    requires
        spec_bytes_at(input, 0) == seq![0x61u8],
        !plain.bold && !plain.italic && !plain.strike && !plain.code && plain.mention is None
            && !plain.spoiler,
    ensures
        ({
            let folded = seq![
                RichTokenModel::Open { kind: KindModel::Details, source: 9 },
                RichTokenModel::Text { source: 0, len: 1 },
                RichTokenModel::Close,
            ];
            let parts = spec_line(input, folded);
            &&& parts.len() == 0
            &&& spec_line_shows(spec_nothing_to_draw(input, folded), input, parts) is LeftOut
        }),
        ({
            let rule = seq![RichTokenModel::Rule { source: 9 }];
            let parts = spec_line(input, rule);
            &&& parts.len() == 0
            &&& spec_line_shows(spec_nothing_to_draw(input, rule), input, parts) is LeftOut
        }),
        ({
            let table = seq![
                RichTokenModel::Open { kind: KindModel::Table, source: 9 },
                RichTokenModel::Close,
            ];
            let parts = spec_line(input, table);
            &&& parts == seq![LinePartModel::Table { style: plain }]
            &&& spec_line_shows(spec_nothing_to_draw(input, table), input, parts) is Body
        }),
        ({
            let letter = seq![RichTokenModel::Text { source: 0, len: 1 }];
            let parts = spec_line(input, letter);
            &&& parts == seq![LinePartModel::Text { source: 0, len: 1, style: plain }]
            &&& spec_line_shows(spec_nothing_to_draw(input, letter), input, parts) is Parts
        }),
{
    let bytes = spec_bytes_at(input, 0);
    let folded = seq![
        RichTokenModel::Open { kind: KindModel::Details, source: 9 },
        RichTokenModel::Text { source: 0, len: 1 },
        RichTokenModel::Close,
    ];
    let rule = seq![RichTokenModel::Rule { source: 9 }];
    let table = seq![
        RichTokenModel::Open { kind: KindModel::Table, source: 9 },
        RichTokenModel::Close,
    ];
    let letter = seq![RichTokenModel::Text { source: 0, len: 1 }];
    let part = LinePartModel::Text { source: 0, len: 1, style: plain };
    assert(bytes.len() == 1 && bytes[0] == 0x61u8);
    assert(folded.len() == 3 && rule.len() == 1 && table.len() == 2 && letter.len() == 1);
    lemma_a_whole_text(input, 0);
    assert(plain == spec_plain());
    assert(spec_walk(input, folded, 0) == spec_start());
    assert(spec_walk(input, folded, 1).out);
    assert(spec_walk(input, folded, 1).row =~= Seq::<LinePartModel>::empty());
    assert(spec_walk(input, folded, 2).row =~= Seq::<LinePartModel>::empty());
    assert(spec_walk(input, folded, 3).row =~= Seq::<LinePartModel>::empty());
    lemma_short_line(input, folded, spec_walk(input, folded, 3).row);
    assert(spec_token_text(input, folded[1])[0] == 0x61u8);
    assert(spec_draws(input, folded[1]));
    assert(spec_walk(input, rule, 0) == spec_start());
    assert(spec_walk(input, rule, 1).row =~= Seq::<LinePartModel>::empty());
    lemma_short_line(input, rule, spec_walk(input, rule, 1).row);
    assert(spec_draws(input, rule[0]));
    assert(spec_walk(input, table, 0) == spec_start());
    assert(spec_walk(input, table, 1).row =~= seq![LinePartModel::Table { style: plain }]);
    assert(spec_walk(input, table, 2).row =~= seq![LinePartModel::Table { style: plain }]);
    lemma_short_line(input, table, spec_walk(input, table, 2).row);
    assert(spec_nothing_to_draw(input, table));
    assert(spec_walk(input, letter, 0) == spec_start());
    assert(spec_walk(input, letter, 1).row =~= seq![part]);
    lemma_short_line(input, letter, spec_walk(input, letter, 1).row);
    assert(spec_token_text(input, letter[0])[0] == 0x61u8);
    assert(spec_draws(input, letter[0]));
    assert(!spec_ascii_space(bytes[0]));
    assert(spec_part_shows(input, spec_line(input, letter)[0]));
}

// ---- OL-8: the first line of a code block ----
/// OL-8 of one text, in values: it is on the line up to its first line feed
/// with something other than white space before it, and whole without one.
pub proof fn lemma_ol8_where_the_first_line_ends(bytes: Seq<u8>, len: int, shown: bool)
    requires
        0 <= len <= bytes.len(),
    ensures
        ({
            let end = spec_line_end(bytes, len, shown, 0);
            &&& 0 <= end <= len
            &&& end < len ==> bytes[end] == 10 && (shown || exists|a: int|
                0 <= a < end && spec_is_ink(#[trigger] bytes[a]))
            &&& forall|b: int|
                0 <= b < end && #[trigger] bytes[b] == 10 ==> !shown && forall|a: int|
                    0 <= a < b ==> !spec_is_ink(#[trigger] bytes[a])
        }),
{
    let end = spec_line_end(bytes, len, shown, 0);
    lemma_line_end(bytes, len, shown, 0);
    if end < len && !shown {
        let a = choose|a: int|
            0 <= a < end && a < bytes.len() && !spec_ascii_space(#[trigger] bytes[a]);
        assert(spec_is_ink(bytes[a]));
    }
    assert forall|b: int| 0 <= b < end && #[trigger] bytes[b] == 10 implies !shown && forall|a: int|

        0 <= a < b ==> !spec_is_ink(#[trigger] bytes[a]) by {
        assert(!spec_solid(bytes, b));
        assert forall|a: int| 0 <= a < b implies !spec_is_ink(#[trigger] bytes[a]) by {
            assert(spec_ascii_space(bytes[a]));
        }
    }
}

/// OL-8. What shows, in the two ways of saying it.
proof fn lemma_ink(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, j: int)
    ensures
        spec_ink_at(input, tokens, j) == spec_shows_at(input, tokens, j),
{
    if let RichTokenModel::Text { source, len } = tokens[j] {
        let bytes = spec_bytes_at(input, source);
        let kept = spec_kept(input, source, len);
        lemma_kept(input, source, len);
        if spec_solid(bytes, kept) {
            let b = choose|b: int|
                0 <= b < kept && b < bytes.len() && !spec_ascii_space(#[trigger] bytes[b]);
            assert(spec_is_ink(bytes[b]));
        }
        if exists|a: int| 0 <= a < kept && spec_is_ink(#[trigger] bytes[a]) {
            let a = choose|a: int| 0 <= a < kept && spec_is_ink(#[trigger] bytes[a]);
            assert(!spec_ascii_space(bytes[a]));
        }
    }
}

/// OL-8. A line break after something shown ends the line, in the token at
/// `i`.
proof fn lemma_breaks(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, s: int, j: int, i: int)
    requires
        s < j <= i,
        spec_shown_then_broken(input, tokens, j, i),
    ensures
        spec_breaks_line(input, tokens, s, i),
{
    lemma_ink(input, tokens, j);
    if j < i {
        assert(spec_shown_since(input, tokens, s, i));
    }
    if let RichTokenModel::Text { source, len } = tokens[i] {
        let bytes = spec_bytes_at(input, source);
        let kept = spec_kept(input, source, len);
        let shown = spec_shown_since(input, tokens, s, i);
        lemma_kept(input, source, len);
        lemma_line_end(bytes, kept, shown, 0);
        if j < i {
            let b = choose|b: int| 0 <= b < kept && #[trigger] bytes[b] == 10;
            assert(bytes[b] == 0x0a);
        } else {
            let (a, b) = choose|a: int, b: int|
                0 <= a < b < kept && spec_is_ink(#[trigger] bytes[a]) && #[trigger] bytes[b] == 10;
            assert(!spec_ascii_space(bytes[a]));
            assert(spec_solid(bytes, b));
            assert(bytes[b] == 0x0a);
        }
    }
}

/// OL-8. Where the line ends in the token at `i`, something showed before.
proof fn lemma_broken(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>, s: int, i: int) -> (j:
    int)
    requires
        s < i,
        spec_breaks_line(input, tokens, s, i),
    ensures
        s < j <= i,
        spec_shown_then_broken(input, tokens, j, i),
{
    let shown = spec_shown_since(input, tokens, s, i);
    let before = choose|j: int| s < j < i && #[trigger] spec_shows_at(input, tokens, j);
    lemma_ink(input, tokens, before);
    if let RichTokenModel::Text { source, len } = tokens[i] {
        let bytes = spec_bytes_at(input, source);
        let kept = spec_kept(input, source, len);
        let end = spec_line_end(bytes, kept, shown, 0);
        lemma_kept(input, source, len);
        lemma_line_end(bytes, kept, shown, 0);
        assert(bytes[end] == 10);
        if !shown {
            let a = choose|a: int|
                0 <= a < end && a < bytes.len() && !spec_ascii_space(#[trigger] bytes[a]);
            assert(spec_is_ink(bytes[a]));
            assert(0 <= a < end < kept);
        }
    }
    if shown {
        before
    } else {
        i
    }
}

/// OL-8 between the tokens of a code block, by the nodes that hold them. `s`
/// is the outermost code block that holds `k`. Once something showed in it and
/// a line break followed, neither of them left out, nothing at `k` is on the
/// line; an image or a table that OL-3 keeps is missing for no other reason;
/// and once something showed in it before `k`, what is on the line of a text
/// at `k` holds no line feed, not even as its first byte.
pub proof fn lemma_ol8_nothing_after_the_first_line(
    input: Seq<HtmlToken>,
    tokens: Seq<RichTokenModel>,
    s: int,
    k: int,
)
    requires
        0 <= k < tokens.len(),
        spec_holds(tokens, s, k),
        spec_kind_at(tokens, s) == Some(KindModel::CodeBlock),
        forall|q: int| #[trigger]
            spec_holds(tokens, q, k) && q < s ==> spec_kind_at(tokens, q) != Some(
                KindModel::CodeBlock,
            ),
    ensures
        (exists|j: int, i: int|
            s < j <= i < k && #[trigger] spec_shown_then_broken(input, tokens, j, i)) ==> spec_part(
            input,
            tokens,
            k,
        ) is None,
        (tokens[k] is Image || spec_kind_at(tokens, k) == Some(KindModel::Table)) && !spec_left_out(
            tokens,
            spec_nodes(tokens, k),
        ) && spec_part(input, tokens, k) is None ==> exists|j: int, i: int|
            s < j <= i < k && #[trigger] spec_shown_then_broken(input, tokens, j, i),
        (exists|j: int| s < j < k && #[trigger] spec_ink_at(input, tokens, j)) ==> (spec_part(
            input,
            tokens,
            k,
        ) matches Some(LinePartModel::Text { source, len, .. }) ==> forall|b: int|
            0 <= b < len ==> #[trigger] spec_bytes_at(input, source)[b] != 10),
{
    let nodes = spec_nodes(tokens, k);
    let i0 = spec_nodes(tokens, s).len() as int;
    lemma_holder(tokens, s, k);
    assert forall|j: int| 0 <= j < i0 implies !((#[trigger] nodes[j]).kind is CodeBlock) by {
        lemma_held(tokens, k, j);
        lemma_nodes_rise(tokens, k, j, i0);
        assert(spec_holds(tokens, nodes[j].at, k) && nodes[j].at < s);
    }
    lemma_code_block_is(nodes, i0);
    assert(spec_code_block(nodes) == Some(s));
    if exists|j: int, i: int|
        s < j <= i < k && #[trigger] spec_shown_then_broken(input, tokens, j, i) {
        let (j, i) = choose|j: int, i: int|
            s < j <= i < k && #[trigger] spec_shown_then_broken(input, tokens, j, i);
        lemma_breaks(input, tokens, s, j, i);
        assert(spec_line_over(input, tokens, s, k));
    }
    if spec_line_over(input, tokens, s, k) {
        let i = choose|i: int| s < i < k && #[trigger] spec_breaks_line(input, tokens, s, i);
        let j = lemma_broken(input, tokens, s, i);
        assert(spec_shown_then_broken(input, tokens, j, i));
    }
    if exists|j: int| s < j < k && #[trigger] spec_ink_at(input, tokens, j) {
        let j = choose|j: int| s < j < k && #[trigger] spec_ink_at(input, tokens, j);
        lemma_ink(input, tokens, j);
        assert(spec_shown_since(input, tokens, s, k));
        if let RichTokenModel::Text { source, len } = tokens[k] {
            lemma_kept(input, source, len);
            lemma_line_end(spec_bytes_at(input, source), spec_kept(input, source, len), true, 0);
        }
    }
}

/// OL-8. The example of a text of two lines.
proof fn lemma_first_line_text(input: Seq<HtmlToken>, plain: LineStyle, code: LineStyle)
    requires
        spec_bytes_at(input, 0) == seq![0x0au8, 0x20u8, 0x61u8, 0x0au8, 0x62u8],
        spec_bytes_at(input, 1) == seq![0x63u8],
        spec_bytes_at(input, 2) == seq![0x64u8],
        plain == spec_plain(),
        code == (LineStyle { code: true, ..plain }),
    ensures
        spec_line(
            input,
            seq![
                RichTokenModel::Open { kind: KindModel::CodeBlock, source: 9 },
                RichTokenModel::Open { kind: KindModel::Code { language: None }, source: 9 },
                RichTokenModel::Text { source: 0, len: 5 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 1, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 2, len: 1 },
            ],
        ) == seq![
            LinePartModel::Text { source: 0, len: 3, style: code },
            LinePartModel::Space { spoiler: false },
            LinePartModel::Text { source: 2, len: 1, style: plain },
        ],
{
    assert(plain == spec_plain());
    assert(code == (LineStyle { code: true, ..spec_plain() }));
    let bytes0 = spec_bytes_at(input, 0);
    assert(bytes0.len() == 5);
    lemma_a_whole_text(input, 0);
    assert(bytes0[0] == 0xa);
    assert(bytes0[1] == 0x20);
    assert(bytes0[2] == 0x61);
    assert(bytes0[3] == 0xa);
    assert(bytes0[4] == 0x62);
    assert(!spec_solid(bytes0, 0));
    assert(spec_line_end(bytes0, 5, false, 3) == 3) by {
        assert(!spec_ascii_space(bytes0[2]));
        assert(spec_solid(bytes0, 3));
    }
    assert(spec_line_end(bytes0, 5, false, 2) == 3);
    assert(spec_line_end(bytes0, 5, false, 1) == 3);
    assert(spec_line_end(bytes0, 5, false, 0) == 3);
    let bytes1 = spec_bytes_at(input, 1);
    assert(bytes1.len() == 1);
    lemma_a_whole_text(input, 1);
    assert(bytes1[0] == 0x63);
    assert(!spec_solid(bytes1, 0));
    assert(spec_line_end(bytes1, 1, false, 1) == 1);
    assert(spec_line_end(bytes1, 1, false, 0) == 1);
    assert(spec_solid(bytes1, 1)) by {
        assert(!spec_ascii_space(bytes1[0]));
    }
    lemma_a_whole_text(input, 2);
    let t = seq![
        RichTokenModel::Open { kind: KindModel::CodeBlock, source: 9 },
        RichTokenModel::Open { kind: KindModel::Code { language: None }, source: 9 },
        RichTokenModel::Text { source: 0, len: 5 },
        RichTokenModel::Close,
        RichTokenModel::Text { source: 1, len: 1 },
        RichTokenModel::Close,
        RichTokenModel::Text { source: 2, len: 1 },
    ];
    assert(t.len() == 7);
    let w0 = spec_start();
    assert(spec_walk(input, t, 0) == w0);
    let f_1 = spec_mark(KindModel::CodeBlock, plain, false, false, true);
    let style_1 = LineStyle { code: true, ..plain };
    let w1 = Walk { frames: seq![f_1], style: style_1, code: CodeLine::Before, gap: true, ..w0 };
    assert(spec_same(spec_walk(input, t, 1), w1));
    let f_2 = spec_mark(KindModel::Code { language: None }, style_1, false, false, false);
    let w2 = Walk { frames: seq![f_1, f_2], ..w1 };
    assert(spec_same(spec_walk(input, t, 2), w2));
    let row_1 = seq![LinePartModel::Text { source: 0, len: 3, style: style_1 }];
    let w3 = Walk { code: CodeLine::Ended, gap: false, row: row_1, ..w2 };
    assert(spec_same(spec_walk(input, t, 3), w3));
    let w4 = Walk { frames: seq![f_1], ..w3 };
    assert(spec_same(spec_walk(input, t, 4), w4));
    assert(spec_same(spec_walk(input, t, 5), w4));
    let w6 = Walk { gap: true, row: row_1, ..w0 };
    assert(spec_same(spec_walk(input, t, 6), w6));
    let row_2 = seq![
        LinePartModel::Text { source: 0, len: 3, style: style_1 },
        LinePartModel::Space { spoiler: false },
        LinePartModel::Text { source: 2, len: 1, style: plain },
    ];
    let w7 = Walk { row: row_2, ..w0 };
    assert(spec_same(spec_walk(input, t, 7), w7));
    lemma_short_line(input, t, row_2);
}

/// OL-8. The example of a `br`.
proof fn lemma_first_line_break(input: Seq<HtmlToken>, plain: LineStyle, code: LineStyle)
    requires
        spec_bytes_at(input, 1) == seq![0x63u8],
        spec_bytes_at(input, 2) == seq![0x64u8],
        plain == spec_plain(),
        code == (LineStyle { code: true, ..plain }),
    ensures
        spec_line(
            input,
            seq![
                RichTokenModel::Open { kind: KindModel::CodeBlock, source: 9 },
                RichTokenModel::Text { source: 1, len: 1 },
                RichTokenModel::Break { source: 9 },
                RichTokenModel::Text { source: 2, len: 1 },
                RichTokenModel::Close,
            ],
        ) == seq![LinePartModel::Text { source: 1, len: 1, style: code }],
{
    assert(plain == spec_plain());
    assert(code == (LineStyle { code: true, ..spec_plain() }));
    let bytes1 = spec_bytes_at(input, 1);
    assert(bytes1.len() == 1);
    lemma_a_whole_text(input, 1);
    assert(bytes1[0] == 0x63);
    assert(!spec_solid(bytes1, 0));
    assert(spec_line_end(bytes1, 1, false, 1) == 1);
    assert(spec_line_end(bytes1, 1, false, 0) == 1);
    assert(spec_solid(bytes1, 1)) by {
        assert(!spec_ascii_space(bytes1[0]));
    }
    lemma_a_whole_text(input, 2);
    let t = seq![
        RichTokenModel::Open { kind: KindModel::CodeBlock, source: 9 },
        RichTokenModel::Text { source: 1, len: 1 },
        RichTokenModel::Break { source: 9 },
        RichTokenModel::Text { source: 2, len: 1 },
        RichTokenModel::Close,
    ];
    assert(t.len() == 5);
    let w0 = spec_start();
    assert(spec_walk(input, t, 0) == w0);
    let f_1 = spec_mark(KindModel::CodeBlock, plain, false, false, true);
    let style_1 = LineStyle { code: true, ..plain };
    let w1 = Walk { frames: seq![f_1], style: style_1, code: CodeLine::Before, gap: true, ..w0 };
    assert(spec_same(spec_walk(input, t, 1), w1));
    let row_1 = seq![LinePartModel::Text { source: 1, len: 1, style: style_1 }];
    let w2 = Walk { code: CodeLine::Within, gap: false, row: row_1, ..w1 };
    assert(spec_same(spec_walk(input, t, 2), w2));
    let w3 = Walk { code: CodeLine::Ended, gap: true, ..w2 };
    assert(spec_same(spec_walk(input, t, 3), w3));
    assert(spec_same(spec_walk(input, t, 4), w3));
    let w5 = Walk { gap: true, row: row_1, ..w0 };
    assert(spec_same(spec_walk(input, t, 5), w5));
    lemma_short_line(input, t, row_1);
}

/// OL-8. The example of a text that begins with the end of the line.
proof fn lemma_first_line_leading_feed(input: Seq<HtmlToken>, plain: LineStyle, code: LineStyle)
    requires
        spec_bytes_at(input, 3) == seq![0x6cu8, 0x65u8, 0x74u8, 0x20u8, 0x78u8, 0x3bu8],
        spec_bytes_at(input, 4) == seq![0x0au8, 0x6cu8, 0x65u8, 0x74u8, 0x20u8, 0x79u8, 0x3bu8],
        plain == spec_plain(),
        code == (LineStyle { code: true, ..plain }),
    ensures
        spec_line(
            input,
            seq![
                RichTokenModel::Open { kind: KindModel::CodeBlock, source: 9 },
                RichTokenModel::Open { kind: KindModel::Code { language: None }, source: 9 },
                RichTokenModel::Text { source: 3, len: 6 },
                RichTokenModel::Text { source: 4, len: 7 },
                RichTokenModel::Close,
                RichTokenModel::Close,
            ],
        ) == seq![LinePartModel::Text { source: 3, len: 6, style: code }],
{
    assert(plain == spec_plain());
    assert(code == (LineStyle { code: true, ..spec_plain() }));
    let bytes3 = spec_bytes_at(input, 3);
    assert(bytes3.len() == 6);
    lemma_a_whole_text(input, 3);
    assert(bytes3[0] == 0x6c);
    assert(bytes3[1] == 0x65);
    assert(bytes3[2] == 0x74);
    assert(bytes3[3] == 0x20);
    assert(bytes3[4] == 0x78);
    assert(bytes3[5] == 0x3b);
    assert(!spec_solid(bytes3, 0));
    assert(spec_line_end(bytes3, 6, false, 6) == 6);
    assert(spec_line_end(bytes3, 6, false, 5) == 6);
    assert(spec_line_end(bytes3, 6, false, 4) == 6);
    assert(spec_line_end(bytes3, 6, false, 3) == 6);
    assert(spec_line_end(bytes3, 6, false, 2) == 6);
    assert(spec_line_end(bytes3, 6, false, 1) == 6);
    assert(spec_line_end(bytes3, 6, false, 0) == 6);
    assert(spec_solid(bytes3, 6)) by {
        assert(!spec_ascii_space(bytes3[0]));
    }
    let bytes4 = spec_bytes_at(input, 4);
    assert(bytes4.len() == 7);
    lemma_a_whole_text(input, 4);
    assert(bytes4[0] == 0x0a);
    assert(spec_line_end(bytes4, 7, true, 0) == 0);
    let t = seq![
        RichTokenModel::Open { kind: KindModel::CodeBlock, source: 9 },
        RichTokenModel::Open { kind: KindModel::Code { language: None }, source: 9 },
        RichTokenModel::Text { source: 3, len: 6 },
        RichTokenModel::Text { source: 4, len: 7 },
        RichTokenModel::Close,
        RichTokenModel::Close,
    ];
    assert(t.len() == 6);
    let w0 = spec_start();
    assert(spec_walk(input, t, 0) == w0);
    let f_1 = spec_mark(KindModel::CodeBlock, plain, false, false, true);
    let style_1 = LineStyle { code: true, ..plain };
    let w1 = Walk { frames: seq![f_1], style: style_1, code: CodeLine::Before, gap: true, ..w0 };
    assert(spec_same(spec_walk(input, t, 1), w1));
    let f_2 = spec_mark(KindModel::Code { language: None }, style_1, false, false, false);
    let w2 = Walk { frames: seq![f_1, f_2], ..w1 };
    assert(spec_same(spec_walk(input, t, 2), w2));
    let row_1 = seq![LinePartModel::Text { source: 3, len: 6, style: style_1 }];
    let w3 = Walk { code: CodeLine::Within, gap: false, row: row_1, ..w2 };
    assert(spec_same(spec_walk(input, t, 3), w3));
    let w4 = Walk { code: CodeLine::Ended, ..w3 };
    assert(spec_same(spec_walk(input, t, 4), w4));
    let w5 = Walk { frames: seq![f_1], ..w4 };
    assert(spec_same(spec_walk(input, t, 5), w5));
    let w6 = Walk { gap: true, row: row_1, ..w0 };
    assert(spec_same(spec_walk(input, t, 6), w6));
    lemma_short_line(input, t, row_1);
}

/// OL-8 by example, with the texts `\n a\nb`, `c` and `d`: of
/// `<pre><code>\n a\nb</code>c</pre>d` the line is `\n a`, as code, and `d`;
/// of `<pre>c<br>d</pre>` it is `c`; and of
/// `<pre><code><span>let x;</span>\nlet y;</code></pre>`, whose `span` is no
/// node, it is `let x;` alone: the second text begins with the line feed that
/// ends the line.
pub proof fn lemma_ol8_by_example(input: Seq<HtmlToken>, plain: LineStyle, code: LineStyle)
    requires
        spec_bytes_at(input, 0) == seq![0x0au8, 0x20u8, 0x61u8, 0x0au8, 0x62u8],
        spec_bytes_at(input, 1) == seq![0x63u8],
        spec_bytes_at(input, 2) == seq![0x64u8],
        spec_bytes_at(input, 3) == seq![0x6cu8, 0x65u8, 0x74u8, 0x20u8, 0x78u8, 0x3bu8],
        spec_bytes_at(input, 4) == seq![0x0au8, 0x6cu8, 0x65u8, 0x74u8, 0x20u8, 0x79u8, 0x3bu8],
        !plain.bold && !plain.italic && !plain.strike && !plain.code && plain.mention is None
            && !plain.spoiler,
        code == (LineStyle { code: true, ..plain }),
    ensures
        spec_line(
            input,
            seq![
                RichTokenModel::Open { kind: KindModel::CodeBlock, source: 9 },
                RichTokenModel::Open { kind: KindModel::Code { language: None }, source: 9 },
                RichTokenModel::Text { source: 0, len: 5 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 1, len: 1 },
                RichTokenModel::Close,
                RichTokenModel::Text { source: 2, len: 1 },
            ],
        ) == seq![
            LinePartModel::Text { source: 0, len: 3, style: code },
            LinePartModel::Space { spoiler: false },
            LinePartModel::Text { source: 2, len: 1, style: plain },
        ],
        spec_line(
            input,
            seq![
                RichTokenModel::Open { kind: KindModel::CodeBlock, source: 9 },
                RichTokenModel::Text { source: 1, len: 1 },
                RichTokenModel::Break { source: 9 },
                RichTokenModel::Text { source: 2, len: 1 },
                RichTokenModel::Close,
            ],
        ) == seq![LinePartModel::Text { source: 1, len: 1, style: code }],
        spec_line(
            input,
            seq![
                RichTokenModel::Open { kind: KindModel::CodeBlock, source: 9 },
                RichTokenModel::Open { kind: KindModel::Code { language: None }, source: 9 },
                RichTokenModel::Text { source: 3, len: 6 },
                RichTokenModel::Text { source: 4, len: 7 },
                RichTokenModel::Close,
                RichTokenModel::Close,
            ],
        ) == seq![LinePartModel::Text { source: 3, len: 6, style: code }],
{
    assert(plain == spec_plain());
    lemma_first_line_text(input, plain, code);
    lemma_first_line_break(input, plain, code);
    lemma_first_line_leading_feed(input, plain, code);
}

} // verus!
