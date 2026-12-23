// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the rules of Vim keys come to: statements about every text, place and
//! command that do not follow the rules' own words (component 123, the second
//! statements beside the examples of `cases`).
use vstd::prelude::*;

#[cfg(verus_only)]
use super::*;

verus! {

/// VI-3. At most two presses of `escape` lead from any mode and any pending
/// keys to Normal with nothing pending: the first drops the pending keys or
/// is the command, and the command always ends in Normal.
pub proof fn lemma_vi3_two_escapes_lead_to_normal(
    t: Seq<Cell>,
    place: Place,
    p: Pending,
    last: Option<Find>,
    reg: Seq<Cell>,
    reg_lines: bool,
    read_only: bool,
)
    requires
        t.len() <= TEXT_MAX,
    ensures
        ({
            let escape = Command { count: None, register: None, act: Act::Escape };
            let first = spec_press(p, place.mode, Key::Escape);
            &&& first == Press::Do(escape) || first == Press::Cancel && spec_press(
                spec_no_keys(),
                place.mode,
                Key::Escape,
            ) == Press::Do(escape)
            &&& spec_apply(t, place, escape, last, reg, reg_lines, read_only).place.mode
                == Mode::Normal
        }),
{
    hide(spec_move);
    hide(spec_operate);
    hide(spec_put);
    hide(spec_join);
    hide(spec_replace);
    hide(spec_overtype);
    hide(spec_enter);
    hide(spec_motion_under);
}

/// VI-5. The n-th marked place on from `from` is the marked one with `n - 1`
/// marked ones from `from` up to it, and there is none exactly when fewer
/// than `n` are marked there; the same the other way.
pub proof fn lemma_vi5_the_nth_marked_place(t: Seq<Cell>, m: Mark, from: int, n: int, j: int)
    requires
        0 <= from <= t.len(),
        n >= 1,
    ensures
        spec_next(t, m, from, n) == Some(j) <==> {
            &&& from <= j <= t.len()
            &&& spec_marked(t, m, j)
            &&& spec_marks(t, m, from, j) == n - 1
        },
        spec_next(t, m, from, n) is None <==> spec_marks(t, m, from, t.len() as int + 1) < n,
        spec_prev(t, m, from, n) == Some(j) <==> {
            &&& 0 <= j <= from
            &&& spec_marked(t, m, j)
            &&& spec_marks(t, m, j + 1, from + 1) == n - 1
        },
        spec_prev(t, m, from, n) is None <==> spec_marks(t, m, 0, from + 1) < n,
{
}

/// VI-5. A line is what stands between two breaks: it begins at the text's
/// start or behind a break, ends at a break or the text's end, and holds
/// none. Its text begins behind the blanks it begins with, and a caret rests
/// on one of its characters unless it has none.
pub proof fn lemma_vi5_a_line(t: Seq<Cell>, i: int)
    requires
        0 <= i <= t.len(),
    ensures
        ({
            let start = spec_line_start(t, i);
            let end = spec_line_end(t, i);
            let text = spec_first_text(t, i);
            let rest = spec_rest(t, i);
            &&& 0 <= start <= i <= end <= t.len()
            &&& start == 0 || t[start - 1].ch == '\n'
            &&& end == t.len() || t[end].ch == '\n'
            &&& forall|k: int| start <= k < end ==> (#[trigger] t[k]).ch != '\n'
            &&& start <= text <= end
            &&& forall|k: int| start <= k < text ==> (#[trigger] t[k]).class == 0
            &&& text == end || t[text].class != 0
            &&& start <= rest <= i
            &&& i < end ==> rest == i
            &&& i == end && start < end ==> rest == end - 1
        }),
{
}

/// VI-6. A motion leads to a place in the text, on the side its key says:
/// `h`, `l`, `0`, `f`, `F`, `t` and `T` stay in the line, `j` and `k` leave
/// it, and `w`, `b` and `{` never stay where they are.
pub proof fn lemma_vi6_where_a_motion_can_lead(
    t: Seq<Cell>,
    at: int,
    goal: Goal,
    m: Motion,
    count: Option<u32>,
    last: Option<Find>,
    visual: bool,
)
    requires
        0 <= at <= t.len(),
    ensures
        spec_motion(t, at, goal, m, count, last, visual) matches Some((to, _)) ==> {
            let start = spec_line_start(t, at);
            let end = spec_line_end(t, at);
            &&& 0 <= to <= t.len()
            &&& match m {
                Motion::Left | Motion::LineStart => start <= to <= at,
                Motion::Right => at <= to <= end,
                Motion::Down => to > end,
                Motion::Up => to < start,
                Motion::LineEnd => to >= end && (to == t.len() || t[to].ch == '\n'),
                Motion::Word { .. } => to > at,
                Motion::WordBack { .. } | Motion::ParaBack => to < at,
                Motion::Find(f) => {
                    let found = if !f.till {
                        to
                    } else if f.back {
                        to - 1
                    } else {
                        to + 1
                    };
                    &&& start <= found < end && t[found].ch == f.ch
                    &&& if f.back {
                        found < at && to <= at
                    } else {
                        found > at && to >= at
                    }
                },
                _ => true,
            }
        },
{
}

/// VI-8. What stands inside a word object, a quotation and a pair of
/// brackets, and what stands at both its ends.
pub proof fn lemma_vi8_what_an_object_names(t: Seq<Cell>, at: int, object: Object, around: bool)
    requires
        0 <= at <= t.len() <= usize::MAX,
    ensures
        spec_object(t, at, object, around) matches Some(s) ==> {
            let start = spec_line_start(t, at);
            let end = spec_line_end(t, at);
            &&& s.from <= s.to <= t.len()
            &&& !s.lines
            &&& around ==> s.from < s.to
            &&& match object {
                Object::Word { big } => {
                    &&& start <= s.from <= at <= s.to <= end
                    &&& at < end ==> at < s.to
                    &&& !around ==> forall|k: int|
                        s.from <= k < s.to ==> #[trigger] spec_kind(t, k, big) == spec_kind(
                            t,
                            at,
                            big,
                        )
                },
                Object::Quote(quote) => {
                    &&& start <= s.from && s.to <= end
                    &&& !around ==> {
                        &&& start < s.from && at <= s.to < end
                        &&& t[s.from - 1].ch == quote && t[s.to as int].ch == quote
                        &&& forall|k: int| s.from <= k < s.to ==> (#[trigger] t[k]).ch != quote
                    }
                },
                Object::Bracket(open) => {
                    let from = if around {
                        s.from as int
                    } else {
                        s.from - 1
                    };
                    let to = if around {
                        s.to - 1
                    } else {
                        s.to as int
                    };
                    &&& 0 <= from <= at <= to < t.len()
                    &&& t[from].ch == open && t[to].ch == spec_closer(open)
                    &&& spec_times(t, open, from + 1, to) == spec_times(
                        t,
                        spec_closer(open),
                        from + 1,
                        to,
                    )
                },
            }
        },
{
}

/// VI-9. A count before `>` and `<` in Visual moves the lines that are
/// selected by two blanks for each, and by 40 for 20 and any more.
pub proof fn lemma_vi9_a_count_in_visual(
    t: Seq<Cell>,
    place: Place,
    n: u32,
    right: bool,
    reg: Seq<Cell>,
    reg_lines: bool,
)
    requires
        t.len() <= TEXT_MAX,
        place.mode == Mode::Visual || place.mode == Mode::VisualLine,
        1 <= n,
    ensures
        ({
            let op = if right {
                Operator::Indent
            } else {
                Operator::Outdent
            };
            let c = Command {
                count: Some(n),
                register: None,
                act: Act::Operate(op, Target::Selection),
            };
            let s = spec_selection(t, place);
            let first = spec_line_start(t, s.from as int);
            let last = spec_line_end(t, spec_max(s.from as int, s.to - 1));
            spec_apply(t, place, c, None, reg, reg_lines, false).edit == Some(
                Change {
                    from: first,
                    to: last,
                    with: spec_shifted(
                        t,
                        first,
                        last,
                        right,
                        if n < 20 {
                            2 * n
                        } else {
                            40
                        },
                    ),
                },
            )
        }),
{
    hide(spec_move);
    hide(spec_put);
    hide(spec_join);
    hide(spec_replace);
    hide(spec_overtype);
    hide(spec_enter);
    hide(spec_motion_under);
}

/// VI-10. A put adds at most [`PUT_MAX`] cells, cells of the register and
/// breaks alone, and as many copies as the count says where they fit.
pub proof fn lemma_vi10_a_put_is_capped(
    t: Seq<Cell>,
    p: Place,
    reg: Seq<Cell>,
    lines: bool,
    before: bool,
    n: int,
)
    requires
        t.len() <= TEXT_MAX,
        p == spec_seen(t, p),
        n >= 1,
    ensures
        spec_put(t, p, reg, lines, before, n).edit matches Some(edit) ==> {
            &&& edit.with.len() <= PUT_MAX
            &&& forall|k: int|
                0 <= k < edit.with.len() ==> (#[trigger] edit.with[k] matches Piece::Put(_))
                    || lines && edit.with[k] == Piece::New('\n')
            &&& n * (reg.len() + 1) < PUT_MAX && !lines ==> edit.with.len() == n * reg.len()
        },
        spec_put(t, p, reg, lines, before, n).edit is None <==> reg.len() + 1 >= PUT_MAX
            || reg.len() == 0 && !lines,
{
}

/// VI-13. What stands after a command is valid for the text as it is after
/// it: the edit is a stretch of the old text, its pieces are cells of that
/// stretch and of the register, a caret in Normal rests on a character or an
/// empty line, and in every other mode both ends are in the text.
pub proof fn lemma_vi13_what_stands_after_a_command(
    t: Seq<Cell>,
    place: Place,
    c: Command,
    last: Option<Find>,
    reg: Seq<Cell>,
    reg_lines: bool,
    read_only: bool,
)
    ensures
        ({
            let done = spec_apply(t, place, c, last, reg, reg_lines, read_only);
            let after = match done.edit {
                None => t,
                Some(edit) => spec_after(t, reg, edit),
            };
            let caret = done.place.caret as int;
            &&& done.edit matches Some(edit) ==> {
                &&& 0 <= edit.from <= edit.to <= t.len()
                &&& forall|k: int|
                    0 <= k < edit.with.len() ==> match #[trigger] edit.with[k] {
                        Piece::Old(i) | Piece::Swap(i) | Piece::Lower(i) | Piece::Upper(i) => {
                            edit.from <= i < edit.to
                        },
                        Piece::Put(i) => i < reg.len(),
                        Piece::New(_) => true,
                    }
            }
            &&& caret <= after.len() && done.place.anchor <= after.len()
            &&& done.place.mode == Mode::Normal ==> {
                ||| caret < after.len() && after[caret].ch != '\n'
                ||| caret == 0
                ||| after[caret - 1].ch == '\n'
            }
        }),
{
}

/// VI-14. The text changes only by a command that changes text, and never
/// when it is read alone; Insert and Replace are entered only by the commands
/// that say so, and never then; and the shell undoes, does again, repeats and
/// sends only for the command that says so, and never then.
pub proof fn lemma_vi14_what_can_change(
    t: Seq<Cell>,
    place: Place,
    c: Command,
    last: Option<Find>,
    reg: Seq<Cell>,
    reg_lines: bool,
    read_only: bool,
)
    ensures
        ({
            let done = spec_apply(t, place, c, last, reg, reg_lines, read_only);
            &&& done.edit is Some ==> !read_only && match c.act {
                Act::Operate(op, _) => op != Operator::Yank,
                Act::Put { .. } | Act::ReplaceWith(_) | Act::SwapCase | Act::Join => true,
                Act::Insert(at) => at == InsertAt::Below || at == InsertAt::Above,
                _ => false,
            }
            &&& done.place.mode != place.mode && done.place.mode == Mode::Insert ==> !read_only
                && match c.act {
                Act::Operate(op, _) => op == Operator::Change,
                Act::Insert(_) => true,
                _ => false,
            }
            &&& done.place.mode != place.mode && done.place.mode == Mode::Replace ==> !read_only
                && c.act == Act::Overtype
            &&& match done.then {
                Then::Undo => !read_only && c.act == Act::Undo,
                Then::Redo => !read_only && c.act == Act::Redo,
                Then::Repeat => !read_only && c.act == Act::Repeat,
                Then::Send => !read_only && c.act == Act::Send,
                _ => true,
            }
        }),
{
}

/// VI-15. What is yanked is exactly the stretch that was removed, or named by
/// `y`; whole lines may go with one break beside them. What an operator
/// removes, and what `p` takes the place of, is always yanked; nothing empty
/// is, and neither is what `P` takes the place of.
pub proof fn lemma_vi15_what_is_yanked(
    t: Seq<Cell>,
    place: Place,
    c: Command,
    last: Option<Find>,
    reg: Seq<Cell>,
    reg_lines: bool,
    read_only: bool,
)
    ensures
        ({
            let done = spec_apply(t, place, c, last, reg, reg_lines, read_only);
            &&& done.yank matches Some(s) ==> {
                &&& s.from <= s.to <= t.len()
                &&& s.from < s.to || s.lines
                &&& s.lines ==> {
                    &&& s.from == 0 || t[s.from - 1].ch == '\n'
                    &&& s.to == t.len() || t[s.to as int].ch == '\n'
                }
                &&& match done.edit {
                    None => c.act matches Act::Operate(Operator::Yank, _),
                    Some(edit) => {
                        ||| edit.from == s.from && edit.to == s.to
                        ||| s.lines && edit.from == s.from && edit.to == s.to + 1
                        ||| s.lines && edit.from == s.from - 1 && edit.to == s.to
                    },
                }
            }
            &&& done.edit matches Some(edit) ==> edit.from < edit.to && match c.act {
                Act::Operate(op, _) => op == Operator::Delete || op == Operator::Change,
                Act::Put { before } => !before,
                _ => false,
            } ==> done.yank is Some
            &&& done.yank is Some ==> match c.act {
                Act::Operate(op, _) => op == Operator::Yank || op == Operator::Delete || op
                    == Operator::Change,
                Act::Put { before } => !before,
                _ => false,
            }
        }),
{
}

/// VI-17. What a command takes out of a text reaches the clipboard only where
/// a deletion or a change names `+` or `*`; what a put took the place of never
/// does, nor any register that has a name. What reaches it without a change of
/// the text was yanked by `y`, with no name, `"`, `+` or `*`.
pub proof fn lemma_vi17_what_reaches_the_clipboard(
    t: Seq<Cell>,
    place: Place,
    c: Command,
    last: Option<Find>,
    reg: Seq<Cell>,
    reg_lines: bool,
    read_only: bool,
)
    ensures
        ({
            let done = spec_apply(t, place, c, last, reg, reg_lines, read_only);
            let kept = spec_stores(c);
            let named = c.register == Some('+') || c.register == Some('*');
            done.yank is Some ==> {
                &&& kept.clipboard && done.edit is Some ==> named && match c.act {
                    Act::Operate(op, _) => op == Operator::Delete || op == Operator::Change,
                    _ => false,
                }
                &&& kept.clipboard && done.edit is None ==> (named || c.register is None
                    || c.register == Some('"')) && match c.act {
                    Act::Operate(op, _) => op == Operator::Yank,
                    _ => false,
                }
                &&& c.act is Put ==> !kept.clipboard && !kept.zero && kept.named is None
            }
        }),
{
    hide(spec_apply);
    lemma_vi14_what_can_change(t, place, c, last, reg, reg_lines, read_only);
    lemma_vi15_what_is_yanked(t, place, c, last, reg, reg_lines, read_only);
}

/// VI-19. Text added at a place is typed there, however long it is, and
/// whatever its characters are.
pub proof fn lemma_vi19_what_was_added_was_typed(before: Seq<Cell>, added: Seq<Cell>, at: int)
    requires
        0 <= at <= before.len(),
    ensures
        spec_typed(
            before,
            before.subrange(0, at) + added + before.subrange(at, before.len() as int),
            at,
        ),
{
}

} // verus!
