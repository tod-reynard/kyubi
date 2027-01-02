// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings editor's list of sections, and what folds in it (D1192).
//!
//! Component 195 of [verification.md](../../../docs/verification.md),
//! properties OU-1 to OU-7.
//!
//! [`outline`] gives the list's entries: a heading for each area, its
//! sections under it unless the area is folded, and which entry is marked.
//! [`fold_toggled`] folds or unfolds one area, and [`all_toggled`] all that
//! are listed. An area is its rank in `kyubi_settings::areas::AREAS`, a
//! section its place among those given, and the folds are a list of areas in
//! which only what it holds counts.
use vstd::prelude::*;

verus! {

/// A section of the settings that the editor lists under its query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListedSection {
    /// The rank of the section's area.
    pub area: usize,
    /// Whether the area has no sections at all, as Labs: this entry stands for
    /// the area itself, has no heading and never folds. An area with a single
    /// section is not meant; that one stands under its heading.
    pub alone: bool,
}

/// An entry of the list of sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutlineEntry {
    /// The heading of an area.
    Area {
        /// The area's rank.
        area: usize,
        /// Whether the area's sections are in the list.
        open: bool,
    },
    /// A section.
    Section {
        /// The section's place among those given.
        at: usize,
    },
}

/// The list of sections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outline {
    /// The entries, the first to draw first.
    pub entries: Vec<OutlineEntry>,
    /// The place in `entries` of the one that is marked.
    pub marked: Option<usize>,
}

/// OU-1. Whether the heading of its area stands right before the section at
/// place `at`: the first section of its area that is not alone.
pub closed spec fn spec_headed(sections: Seq<ListedSection>, at: int) -> bool {
    &&& !sections[at].alone
    &&& forall|i: int|
        0 <= i < at && !(#[trigger] sections[i]).alone ==> sections[i].area != sections[at].area
}

/// OU-2. Whether an area's sections are in the list: it is not folded, or a
/// search is on.
pub closed spec fn spec_open(folded: Seq<usize>, searching: bool, area: usize) -> bool {
    searching || !folded.contains(area)
}

/// OU-2. Whether a section is in the list: it is alone, or its area is open.
pub closed spec fn spec_shown(section: ListedSection, folded: Seq<usize>, searching: bool) -> bool {
    section.alone || spec_open(folded, searching, section.area)
}

/// OU-1 to OU-3. The entries of the first `count` sections.
pub closed spec fn spec_entries(
    sections: Seq<ListedSection>,
    folded: Seq<usize>,
    searching: bool,
    count: int,
) -> Seq<OutlineEntry>
    decreases count,
{
    if count <= 0 {
        Seq::empty()
    } else {
        let at = count - 1;
        let area = sections[at].area;
        let before = spec_entries(sections, folded, searching, at);
        let headed = if spec_headed(sections, at) {
            before.push(OutlineEntry::Area { area, open: spec_open(folded, searching, area) })
        } else {
            before
        };
        if spec_shown(sections[at], folded, searching) {
            headed.push(OutlineEntry::Section { at: at as usize })
        } else {
            headed
        }
    }
}

/// OU-4. The entry that is marked when `here` is in view: the section, or its
/// area's heading where the section is not in the list.
pub closed spec fn spec_marked(
    sections: Seq<ListedSection>,
    folded: Seq<usize>,
    searching: bool,
    here: Option<usize>,
) -> Option<OutlineEntry> {
    match here {
        Some(at) if at < sections.len() => if spec_shown(sections[at as int], folded, searching) {
            Some(OutlineEntry::Section { at })
        } else {
            Some(OutlineEntry::Area { area: sections[at as int].area, open: false })
        },
        _ => None,
    }
}

/// OU-5. Whether `area` is folded after the fold of `pressed` was turned
/// over, which a search prevents.
pub closed spec fn spec_folded_after_one(
    folded: Seq<usize>,
    pressed: usize,
    searching: bool,
    area: usize,
) -> bool {
    folded.contains(area) != (area == pressed && !searching)
}

/// OU-6. Whether an area has a section listed that is not alone, and so a
/// heading.
pub closed spec fn spec_foldable(sections: Seq<ListedSection>, area: usize) -> bool {
    exists|i: int|
        0 <= i < sections.len() && #[trigger] sections[i] == (ListedSection { area, alone: false })
}

/// OU-6. Whether `area` is folded after all were folded, or unfolded where
/// none was open, which a search prevents.
pub closed spec fn spec_folded_after_all(
    sections: Seq<ListedSection>,
    folded: Seq<usize>,
    searching: bool,
    area: usize,
) -> bool {
    if !searching && spec_foldable(sections, area) {
        exists|open: usize| #[trigger] spec_foldable(sections, open) && !folded.contains(open)
    } else {
        folded.contains(area)
    }
}

/// Lists the editor's sections under their areas. `sections` are those with a
/// setting under the query, in the editor's order; `folded` the areas that
/// are folded; `searching` whether a search is on; `here` the place of the
/// section in view.
///
/// - OU-1: an area with a section that is not alone has one heading, right
///   before the first such section, folded or not.
/// - OU-2: a section is in the list exactly when it is alone, its area is not
///   folded or a search is on. A heading says whether its area's are.
/// - OU-3: the sections keep their order.
/// - OU-4: the mark is on the section in view, or on its area's heading where
///   the section is not in the list. Without a section in view none is marked.
/// - OU-7: the function has no precondition and never panics.
#[expect(clippy::ptr_arg, reason = "the frozen signature takes the `Vec`")]
pub fn outline(
    sections: &Vec<ListedSection>,
    folded: &Vec<usize>,
    searching: bool,
    here: Option<usize>,
) -> (answer: Outline)
    ensures
        answer.entries@ == spec_entries(sections@, folded@, searching, sections@.len() as int),
        answer.marked is None <==> spec_marked(sections@, folded@, searching, here) is None,
        answer.marked matches Some(m) ==> m < answer.entries@.len() && spec_marked(
            sections@,
            folded@,
            searching,
            here,
        ) == Some(answer.entries@[m as int]),
        // OU-1 and OU-2. The headings: of each area with a section that is not
        // alone, and of no other; open unless the area is folded, and while
        // searching.
        forall|area: usize, open: bool| #[trigger]
            answer.entries@.contains(OutlineEntry::Area { area, open }) <==> {
                &&& open == (searching || !folded@.contains(area))
                &&& exists|i: int|
                    0 <= i < sections@.len() && !(#[trigger] sections@[i]).alone
                        && sections@[i].area == area
            },
        // OU-1. No area has two.
        forall|j: int, k: int|
            0 <= j < k < answer.entries@.len() ==> ((
            #[trigger] answer.entries@[j]) matches OutlineEntry::Area { area: one, .. } ==> (
            #[trigger] answer.entries@[k]) matches OutlineEntry::Area { area: other, .. } ==> one
                != other),
        // OU-2. The sections.
        forall|at: usize| #[trigger]
            answer.entries@.contains(OutlineEntry::Section { at }) <==> at < sections@.len() && (
            sections@[at as int].alone || searching || !folded@.contains(
                sections@[at as int].area,
            )),
        // OU-3. The sections rise, so none is there twice.
        forall|j: int, k: int|
            0 <= j < k < answer.entries@.len() ==> ((
            #[trigger] answer.entries@[j]) matches OutlineEntry::Section { at: one } ==> (
            #[trigger] answer.entries@[k]) matches OutlineEntry::Section { at: other } ==> one
                < other),
        // OU-1. Before a heading stands no section of its area but one that is
        // alone, and none that comes after one of its area.
        forall|j: int, k: int, i: int|
            0 <= j < k < answer.entries@.len() ==> ((
            #[trigger] answer.entries@[j]) matches OutlineEntry::Section { at } ==> (
            #[trigger] answer.entries@[k]) matches OutlineEntry::Area { area, .. } ==> 0 <= i <= at
                && !(#[trigger] sections@[i]).alone ==> sections@[i].area != area),
        // OU-1. After a heading stands no section that comes before the first
        // of its area.
        forall|j: int, k: int|
            0 <= j < k < answer.entries@.len() ==> ((
            #[trigger] answer.entries@[j]) matches OutlineEntry::Area { area, .. } ==> (
            #[trigger] answer.entries@[k]) matches OutlineEntry::Section { at } ==> exists|i: int|
                0 <= i <= at && !(#[trigger] sections@[i]).alone && sections@[i].area == area),
        // OU-1. Of two headings the first is of the area that begins first.
        forall|j: int, k: int|
            0 <= j < k < answer.entries@.len() ==> ((
            #[trigger] answer.entries@[j]) matches OutlineEntry::Area { area: one, .. } ==> (
            #[trigger] answer.entries@[k]) matches OutlineEntry::Area { area: other, .. }
                ==> exists|i: int|
                0 <= i < sections@.len() && !(#[trigger] sections@[i]).alone && sections@[i].area
                    == one && forall|h: int|
                    0 <= h <= i && !(#[trigger] sections@[h]).alone ==> sections@[h].area != other),
        // OU-4. None is marked exactly without a section in view.
        answer.marked is None <==> (here matches Some(at) ==> at >= sections@.len()),
        // OU-4. The section in view where it is in the list, and else the
        // heading of its area.
        answer.marked matches Some(m) ==> here matches Some(at) ==> {
            ||| answer.entries@[m as int] == OutlineEntry::Section { at }
            ||| {
                &&& !answer.entries@.contains(OutlineEntry::Section { at })
                &&& answer.entries@[m as int] matches OutlineEntry::Area { area, .. } && area
                    == sections@[at as int].area
            }
        },
{
    let mut entries: Vec<OutlineEntry> = Vec::new();
    let mut at: usize = 0;
    while at < sections.len()
        invariant
            at <= sections@.len(),
            entries@ == spec_entries(sections@, folded@, searching, at as int),
        decreases sections@.len() - at,
    {
        let section = sections[at];
        let open = searching || !lists(folded, section.area);
        if headed(sections, at) {
            entries.push(OutlineEntry::Area { area: section.area, open });
        }
        if section.alone || open {
            entries.push(OutlineEntry::Section { at });
        }
        at += 1;
    }
    proof {
        lemma_entries(sections@, folded@, searching, sections@.len() as int);
    }
    let marked = match here {
        Some(at) if at < sections.len() => {
            let section = sections[at];
            if section.alone || searching || !lists(folded, section.area) {
                place(&entries, OutlineEntry::Section { at })
            } else {
                place(&entries, OutlineEntry::Area { area: section.area, open: false })
            }
        },
        _ => None,
    };
    Outline { entries, marked }
}

/// Whether `list` has `wanted`.
fn lists(list: &[usize], wanted: usize) -> (r: bool)
    ensures
        r == list@.contains(wanted),
{
    let mut i: usize = 0;
    while i < list.len()
        invariant
            i <= list@.len(),
            forall|k: int| 0 <= k < i ==> list@[k] != wanted,
        decreases list@.len() - i,
    {
        if list[i] == wanted {
            return true;
        }
        i += 1;
    }
    false
}

/// Whether the heading of its area stands right before the section at `at`.
fn headed(sections: &[ListedSection], at: usize) -> (r: bool)
    requires
        at < sections@.len(),
    ensures
        r == spec_headed(sections@, at as int),
{
    if sections[at].alone {
        return false;
    }
    let mut i: usize = 0;
    while i < at
        invariant
            i <= at < sections@.len(),
            forall|k: int|
                0 <= k < i && !(#[trigger] sections@[k]).alone ==> sections@[k].area
                    != sections@[at as int].area,
        decreases at - i,
    {
        if !sections[i].alone && sections[i].area == sections[at].area {
            return false;
        }
        i += 1;
    }
    true
}

/// The first place of `wanted` in `entries`.
fn place(entries: &[OutlineEntry], wanted: OutlineEntry) -> (r: Option<usize>)
    ensures
        r matches Some(m) ==> m < entries@.len() && entries@[m as int] == wanted,
        r is None ==> !entries@.contains(wanted),
{
    let mut i: usize = 0;
    while i < entries.len()
        invariant
            i <= entries@.len(),
            forall|k: int| 0 <= k < i ==> entries@[k] != wanted,
        decreases entries@.len() - i,
    {
        let same = match (entries[i], wanted) {
            (
                OutlineEntry::Area { area, open },
                OutlineEntry::Area { area: other, open: as_open },
            ) => area == other && open == as_open,
            (OutlineEntry::Section { at }, OutlineEntry::Section { at: other }) => at == other,
            _ => false,
        };
        if same {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// OU-1 and OU-3. What the clauses of [`outline`] on two entries say of
/// `one` that stands before `other`.
spec fn spec_in_order(
    sections: Seq<ListedSection>,
    one: OutlineEntry,
    other: OutlineEntry,
) -> bool {
    match (one, other) {
        (OutlineEntry::Area { area: one, .. }, OutlineEntry::Area { area: other, .. }) => one
            != other && exists|i: int|
            0 <= i < sections.len() && !(#[trigger] sections[i]).alone && sections[i].area == one
                && forall|h: int|
                0 <= h <= i && !(#[trigger] sections[h]).alone ==> sections[h].area != other,
        (OutlineEntry::Area { area, .. }, OutlineEntry::Section { at }) => exists|i: int|
            0 <= i <= at && !(#[trigger] sections[i]).alone && sections[i].area == area,
        (OutlineEntry::Section { at }, OutlineEntry::Area { area, .. }) => forall|i: int|
            0 <= i <= at && !(#[trigger] sections[i]).alone ==> sections[i].area != area,
        (OutlineEntry::Section { at: one }, OutlineEntry::Section { at: other }) => one < other,
    }
}

/// OU-1 to OU-3. The literal clauses of [`outline`], of the entries of the
/// first `count` sections.
proof fn lemma_entries(
    sections: Seq<ListedSection>,
    folded: Seq<usize>,
    searching: bool,
    count: int,
)
    requires
        0 <= count <= sections.len() <= usize::MAX,
    ensures
        ({
            let entries = spec_entries(sections, folded, searching, count);
            // Every entry is one of these, and each of these is there.
            &&& forall|j: int|
                0 <= j < entries.len() ==> match #[trigger] entries[j] {
                    OutlineEntry::Area { area, open } => open == spec_open(folded, searching, area)
                        && exists|i: int|
                        0 <= i < count && !(#[trigger] sections[i]).alone && sections[i].area
                            == area,
                    OutlineEntry::Section { at } => at < count && spec_shown(
                        sections[at as int],
                        folded,
                        searching,
                    ),
                }
            &&& forall|i: int|
                0 <= i < count && !(#[trigger] sections[i]).alone ==> entries.contains(
                    OutlineEntry::Area {
                        area: sections[i].area,
                        open: spec_open(folded, searching, sections[i].area),
                    },
                )
            &&& forall|at: usize|
                at < count && spec_shown(sections[at as int], folded, searching)
                    ==> #[trigger] entries.contains(
                    OutlineEntry::Section { at },
                )
            // Any two of them.
            &&& forall|j: int, k: int|
                0 <= j < k < entries.len() ==> spec_in_order(
                    sections,
                    #[trigger] entries[j],
                    #[trigger] entries[k],
                )
        }),
    decreases count,
{
    if count > 0 {
        let at = count - 1;
        lemma_entries(sections, folded, searching, at);
        let before = spec_entries(sections, folded, searching, at);
        let entries = spec_entries(sections, folded, searching, count);
        assert forall|e: OutlineEntry| before.contains(e) implies #[trigger] entries.contains(
            e,
        ) by {
            assert(entries[before.index_of(e)] == e);
        }
        if spec_headed(sections, at) {
            assert(entries[before.len() as int] is Area);
        }
        if spec_shown(sections[at], folded, searching) {
            assert(entries.last() == (OutlineEntry::Section { at: at as usize }));
        }
    }
}

/// Turns the fold of one area over: folds it when it is open, unfolds it when
/// it is folded, and leaves every other as it is. While a search is on it
/// changes nothing, since the list shows no fold then.
///
/// OU-5. Where `folded` has no area twice, neither has the answer. OU-7: the
/// function has no precondition and never panics.
#[expect(clippy::ptr_arg, reason = "the frozen signature takes the `Vec`")]
pub fn fold_toggled(folded: &Vec<usize>, area: usize, searching: bool) -> (answer: Vec<usize>)
    ensures
        forall|other: usize| #[trigger]
            answer@.contains(other) <==> spec_folded_after_one(folded@, area, searching, other),
        !searching ==> (answer@.contains(area) <==> !folded@.contains(area)),
        forall|other: usize|
            other != area ==> (#[trigger] answer@.contains(other) <==> folded@.contains(other)),
        // While a search is on, no fold changes.
        searching ==> forall|other: usize| #[trigger]
            answer@.contains(other) <==> folded@.contains(other),
        folded@.no_duplicates() ==> answer@.no_duplicates(),
{
    let mut answer: Vec<usize> = Vec::new();
    let mut i: usize = 0;
    while i < folded.len()
        invariant
            i <= folded@.len(),
            forall|other: usize| #[trigger]
                answer@.contains(other) <==> folded@.take(i as int).contains(other) && (searching
                    || other != area),
            folded@.no_duplicates() ==> answer@.no_duplicates(),
        decreases folded@.len() - i,
    {
        proof {
            lemma_take_one_more(folded@, i as int);
        }
        if searching || folded[i] != area {
            push(&mut answer, folded[i]);
        }
        i += 1;
    }
    assert(folded@.take(i as int) == folded@);
    if !searching && !lists(folded, area) {
        push(&mut answer, area);
    }
    answer
}

/// Adds `area` at the end of `list`.
fn push(list: &mut Vec<usize>, area: usize)
    ensures
        forall|other: usize| #[trigger]
            final(list)@.contains(other) <==> old(list)@.contains(other) || other == area,
        old(list)@.no_duplicates() && !old(list)@.contains(area) ==> final(list)@.no_duplicates(),
{
    proof {
        let after = list@.push(area);
        lemma_take_one_more(after, list@.len() as int);
        assert(after.take(list@.len() as int) == list@ && after.take(after.len() as int) == after);
    }
    list.push(area);
}

/// What the first `count + 1` of `list` have: what the first `count` have,
/// and the next, which is new where `list` has nothing twice.
proof fn lemma_take_one_more(list: Seq<usize>, count: int)
    requires
        0 <= count < list.len(),
    ensures
        forall|other: usize| #[trigger]
            list.take(count + 1).contains(other) <==> list.take(count).contains(other) || other
                == list[count],
        list.no_duplicates() ==> !list.take(count).contains(list[count]),
{
    assert(list.take(count + 1)[count] == list[count]);
}

/// Folds every area that has a heading, or unfolds them all where none of
/// them is open. While a search is on it changes nothing.
///
/// OU-6. An area whose sections are not listed, or that has none, stays as it
/// is. Where `folded` has no area twice, neither has the answer.
/// OU-7: the function has no precondition and never panics.
#[expect(clippy::ptr_arg, reason = "the frozen signature takes the `Vec`")]
pub fn all_toggled(sections: &Vec<ListedSection>, folded: &Vec<usize>, searching: bool) -> (answer:
    Vec<usize>)
    ensures
        forall|area: usize| #[trigger]
            answer@.contains(area) <==> spec_folded_after_all(sections@, folded@, searching, area),
        // Where one of them is open, all are folded.
        !searching && (exists|i: int|
            0 <= i < sections@.len() && !(#[trigger] sections@[i]).alone && !folded@.contains(
                sections@[i].area,
            )) ==> forall|i: int|
            0 <= i < sections@.len() && !(#[trigger] sections@[i]).alone ==> answer@.contains(
                sections@[i].area,
            ),
        // Where all of them are folded, all are open.
        !searching && (forall|i: int|
            0 <= i < sections@.len() && !(#[trigger] sections@[i]).alone ==> folded@.contains(
                sections@[i].area,
            )) ==> forall|i: int|
            0 <= i < sections@.len() && !(#[trigger] sections@[i]).alone ==> !answer@.contains(
                sections@[i].area,
            ),
        // Any other area stays as it is.
        forall|area: usize|
            (forall|i: int|
                0 <= i < sections@.len() && !(#[trigger] sections@[i]).alone ==> sections@[i].area
                    != area) ==> (#[trigger] answer@.contains(area) <==> folded@.contains(area)),
        // While a search is on, no fold changes.
        searching ==> forall|area: usize| #[trigger]
            answer@.contains(area) <==> folded@.contains(area),
        folded@.no_duplicates() ==> answer@.no_duplicates(),
{
    if searching {
        return folded.clone();
    }
    let mut all = folded.clone();
    let mut any_open = false;
    let mut i: usize = 0;
    while i < sections.len()
        invariant
            i <= sections@.len(),
            forall|area: usize| #[trigger]
                all@.contains(area) <==> folded@.contains(area) || exists|k: int|
                    0 <= k < i && !(#[trigger] sections@[k]).alone && sections@[k].area == area,
            any_open <==> exists|k: int|
                0 <= k < i && !(#[trigger] sections@[k]).alone && !folded@.contains(
                    sections@[k].area,
                ),
            folded@.no_duplicates() ==> all@.no_duplicates(),
        decreases sections@.len() - i,
    {
        let section = sections[i];
        if !section.alone && !lists(&all, section.area) {
            push(&mut all, section.area);
            any_open = true;
        }
        i += 1;
    }
    if any_open {
        proof {
            let k = choose|k: int|
                0 <= k < sections@.len() && !(#[trigger] sections@[k]).alone && !folded@.contains(
                    sections@[k].area,
                );
            assert(spec_foldable(sections@, sections@[k].area));
        }
        return all;
    }
    let mut rest: Vec<usize> = Vec::new();
    let mut i: usize = 0;
    while i < folded.len()
        invariant
            i <= folded@.len(),
            forall|area: usize| #[trigger]
                rest@.contains(area) <==> folded@.take(i as int).contains(area) && !spec_foldable(
                    sections@,
                    area,
                ),
            folded@.no_duplicates() ==> rest@.no_duplicates(),
        decreases folded@.len() - i,
    {
        proof {
            lemma_take_one_more(folded@, i as int);
        }
        if !foldable(sections, folded[i]) {
            push(&mut rest, folded[i]);
        }
        i += 1;
    }
    assert(folded@.take(i as int) == folded@);
    rest
}

/// Whether an area has a heading.
fn foldable(sections: &[ListedSection], area: usize) -> (r: bool)
    ensures
        r == spec_foldable(sections@, area),
{
    let mut i: usize = 0;
    while i < sections.len()
        invariant
            i <= sections@.len(),
            forall|k: int|
                0 <= k < i && !(#[trigger] sections@[k]).alone ==> sections@[k].area != area,
        decreases sections@.len() - i,
    {
        if !sections[i].alone && sections[i].area == area {
            return true;
        }
        i += 1;
    }
    false
}

/// A section under a heading, for the examples below.
pub closed spec fn spec_under(area: usize) -> ListedSection {
    ListedSection { area, alone: false }
}

/// OU-1 to OU-3. D1192's list in values: areas 3 and 5 with two sections and
/// one, and Labs, area 9, which has none.
pub proof fn lemma_ou1_lists_in_values()
    ensures
        ({
            let labs = ListedSection { area: 9, alone: true };
            let sections = seq![spec_under(3), spec_under(3), spec_under(5), labs];
            let all_open = seq![
                OutlineEntry::Area { area: 3, open: true },
                OutlineEntry::Section { at: 0 },
                OutlineEntry::Section { at: 1 },
                OutlineEntry::Area { area: 5, open: true },
                OutlineEntry::Section { at: 2 },
                OutlineEntry::Section { at: 3 },
            ];
            // All open.
            &&& spec_entries(sections, seq![], false, 4)
                == all_open
            // One folded, and Labs, which does not fold.
            &&& spec_entries(sections, seq![9usize, 3usize], false, 4) == seq![
                OutlineEntry::Area { area: 3, open: false },
                OutlineEntry::Area { area: 5, open: true },
                OutlineEntry::Section { at: 2 },
                OutlineEntry::Section { at: 3 },
            ]
            // The same folds while a search is on.
            &&& spec_entries(sections, seq![9usize, 3usize], true, 4) == all_open
        }),
        // An area that comes again has no second heading.
        spec_entries(seq![spec_under(3), spec_under(5), spec_under(3)], seq![5usize], false, 3)
            == seq![
            OutlineEntry::Area { area: 3, open: true },
            OutlineEntry::Section { at: 0 },
            OutlineEntry::Area { area: 5, open: false },
            OutlineEntry::Section { at: 2 },
        ],
{
    reveal_with_fuel(spec_entries, 5);
    assert(seq![5usize][0] == 5);
}

/// OU-2. While a search is on, the list is the one without folds, whatever is
/// folded.
pub proof fn lemma_ou2_a_search_reads_no_folds(
    sections: Seq<ListedSection>,
    folded: Seq<usize>,
    count: int,
)
    requires
        0 <= count <= sections.len(),
    ensures
        spec_entries(sections, folded, true, count) == spec_entries(
            sections,
            Seq::empty(),
            false,
            count,
        ),
    decreases count,
{
    if count > 0 {
        lemma_ou2_a_search_reads_no_folds(sections, folded, count - 1);
    }
}

/// OU-5. The fold of an area turned over twice is as it never was.
pub proof fn lemma_ou5_twice_is_never(
    folded: Seq<usize>,
    once: Seq<usize>,
    twice: Seq<usize>,
    pressed: usize,
    searching: bool,
)
    requires
        forall|area: usize| #[trigger]
            once.contains(area) <==> spec_folded_after_one(folded, pressed, searching, area),
        forall|area: usize| #[trigger]
            twice.contains(area) <==> spec_folded_after_one(once, pressed, searching, area),
    ensures
        forall|area: usize| #[trigger] twice.contains(area) <==> folded.contains(area),
{
}

} // verus!
