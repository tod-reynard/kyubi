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
use crate::rich_text::{HtmlToken, Kind, KindModel, RichText, RichToken};
#[cfg(verus_only)]
use crate::rich_text::{
    Limits, RichTokenModel, Theme, spec_ascii_space, spec_cut, spec_input_open, spec_is_inline,
    spec_nothing_to_draw, spec_output_open, spec_sanitized_ok, spec_source, spec_text_bytes,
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
    let mut shown = shown;
    let mut at: usize = 0;
    while at < len
        invariant
            at <= len,
            len <= bytes@.len(),
        decreases len - at,
    {
        let byte = bytes[at];
        if byte == b'\n' && shown {
            return (at, true, true);
        }
        if !white(byte) {
            shown = true;
        }
        at += 1;
    }
    (len, false, shown)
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
        decreases len - at,
    {
        if !white(bytes[at]) {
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
    let space = divided && !parts.is_empty();
    let room = LINE_MAX_PARTS - parts.len();
    if room == 0 || (space && room == 1) {
        return false;
    }
    if space {
        parts.push(LinePart::Space { spoiler: last_spoiler && spoiler });
    }
    parts.push(part);
    true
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
    let mut parts: Vec<LinePart> = Vec::new();
    let mut frames: Vec<Frame> = Vec::new();
    let mut style = LineStyle {
        bold: false,
        italic: false,
        strike: false,
        code: false,
        mention: None,
        spoiler: false,
    };
    // Whether the position is in a quotation, a table or a closed `details`.
    let mut out = false;
    let mut code = CodeLine::Outside;
    // Whether a block or a line started or ended since the last part, and
    // whether that part is inside a spoiler.
    let mut gap = false;
    let mut last_spoiler = false;
    let mut text: usize = 0;
    let mut cut = false;
    let mut blank = true;
    let mut at: usize = 0;
    while at < count && !cut
        invariant
            at <= count,
            count == tokens@.len(),
            text <= LINE_MAX_TEXT,
            parts@.len() <= LINE_MAX_PARTS,
        decreases count - at,
    {
        let ended = matches!(code, CodeLine::Ended);
        // Whether this token put a part on the line, and one that shows.
        let mut placed = false;
        let mut solid = false;
        match &tokens[at] {
            RichToken::Open { kind, .. } => {
                let block = parts_lines(kind);
                let details = matches!(kind, Kind::Details);
                let code_block = matches!(kind, Kind::CodeBlock)
                    && matches!(
                    code,
                    CodeLine::Outside
                );
                // A `details` shows the first `summary` directly inside it, and
                // nothing else.
                let mut opened = None;
                let around = if matches!(kind, Kind::Summary) {
                    frames.pop()
                } else {
                    None
                };
                if let Some(around) = around {
                    if around.details && !around.summed {
                        opened = Some(around.out);
                    }
                    frames.push(Frame { summed: true, ..around });
                }
                gap = gap || block;
                if matches!(kind, Kind::Table) && !out && !ended {
                    placed =
                    put(&mut parts, LinePart::Table { style }, gap, last_spoiler, style.spoiler);
                    cut = !placed;
                }
                solid = placed;
                frames.push(Frame { style, out, details, summed: false, block, code_block });
                if code_block {
                    code = CodeLine::Before;
                }
                style = style_in(kind, at, style);
                out =
                match opened {
                    Some(around) => around,
                    None => out || details || matches!(kind, Kind::Quote | Kind::Table),
                };
            },
            RichToken::Close => {
                if let Some(frame) = frames.pop() {
                    style = frame.style;
                    out = frame.out;
                    if frame.block {
                        gap = true;
                    }
                    if frame.code_block {
                        code = CodeLine::Outside;
                    }
                }
            },
            RichToken::Break { .. } => {
                gap = true;
                if !out && matches!(code, CodeLine::Within) {
                    code = CodeLine::Ended;
                }
            },
            RichToken::Rule { .. } => {
                gap = true;
            },
            RichToken::Image { .. } => {
                if !out && !ended {
                    placed =
                    put(
                        &mut parts,
                        LinePart::Image { at, style },
                        gap,
                        last_spoiler,
                        style.spoiler,
                    );
                    cut = !placed;
                }
                solid = placed;
            },
            RichToken::Text { source, len } => {
                let run = if out || ended {
                    None
                } else {
                    text_at(input, *source)
                };
                if let Some(run) = run {
                    let run = run.as_str();
                    let bytes = run.as_bytes();
                    let len = kept(run, *len);
                    let len = match code {
                        CodeLine::Before | CodeLine::Within => {
                            let within = matches!(code, CodeLine::Within);
                            let (len, over, shown) = first_line(bytes, len, within);
                            code =
                            if over {
                                CodeLine::Ended
                            } else if shown {
                                CodeLine::Within
                            } else {
                                CodeLine::Before
                            };
                            len
                        },
                        _ => len,
                    };
                    let keep = fitting(bytes, len, LINE_MAX_TEXT - text);
                    if keep > 0 {
                        placed =
                        put(
                            &mut parts,
                            LinePart::Text { source: *source, len: keep, style },
                            gap,
                            last_spoiler,
                            style.spoiler,
                        );
                        cut = !placed;
                    }
                    if keep < len {
                        cut = true;
                    }
                    if placed {
                        text += keep;
                        solid = shows(bytes, keep);
                    }
                }
            },
        }
        if placed {
            // A table changes no style, so this is the part's own.
            gap = false;
            last_spoiler = style.spoiler;
        }
        if solid {
            blank = false;
            if matches!(code, CodeLine::Before) {
                code = CodeLine::Within;
            }
        }
        at += 1;
    }
    let shows = if rich.is_empty() {
        LineShows::Body
    } else if blank {
        LineShows::LeftOut
    } else {
        LineShows::Parts
    };
    RichLine { parts, cut: cut || rich.shortened(), shows }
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
}

// ---- OL-2 and the styles ----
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
}

// ---- OL-3: what is left out ----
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
}

// ---- OL-6: where there is a space ----
/// OL-6. The blocks are the kinds that the sanitizer does not count as inlines
/// (HS-5).
pub proof fn lemma_ol6_blocks_are_not_inlines(kind: KindModel)
    ensures
        spec_parts_lines(kind) == !spec_is_inline(kind),
{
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
}

} // verus!
