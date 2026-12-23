// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The names of a profile's saved layouts (D480): whether a layout may be
//! saved or renamed as typed, and which layout a name means.
//!
//! Component 116 of [verification.md](../../../docs/verification.md),
//! properties SV-1 to SV-6. The shell tidies what was typed (no white space
//! at the ends, one space for each run of it), and passes the name as it will
//! be kept, as its code points. The core counts them and checks the spaces
//! itself: it refuses a name the shell has not tidied.
//!
//! The shell also folds the case of every name into code points (EX-3), and
//! two names are one name exactly when they fold to the same ones. The fold
//! meant takes each character to upper case and what that gives to lower case,
//! so that a final sigma is a sigma and a sharp s is two s: ΟΔΟΣ and οδος are
//! one name, and so are STRASSE and straße. It is not the fold the command
//! palette matches with, which keeps both pairs apart. The answers hold
//! indices into the lists the shell passes.
//!
//! Names are a user's text: nothing here is written to a log.
use vstd::prelude::*;

verus! {

/// The folded names of a list, as sequences.
pub open spec fn spec_names(list: Seq<Vec<u32>>) -> Seq<Seq<u32>> {
    Seq::new(list.len(), |i: int| list[i]@)
}

/// SV-2 to SV-4. The first place of a name in a list, the place `but` left
/// out if there is one.
pub closed spec fn spec_first(name: Seq<u32>, names: Seq<Seq<u32>>, but: Option<int>) -> Option<int>
    decreases names.len(),
{
    if names.len() == 0 {
        None
    } else {
        let before = spec_first(name, names.drop_last(), but);
        if before is Some {
            before
        } else if names.last() == name && but != Some(names.len() - 1) {
            Some(names.len() - 1)
        } else {
            None
        }
    }
}

/// SV-1. Whether each space (U+0020) of a text stands behind a character that
/// is none.
pub closed spec fn spec_spaces_follow(text: Seq<u32>) -> bool
    decreases text.len(),
{
    if text.len() == 0 {
        true
    } else {
        &&& spec_spaces_follow(text.drop_last())
        &&& text.last() == 0x20 ==> text.len() > 1 && text.drop_last().last() != 0x20
    }
}

/// SV-1. Whether a text has single spaces and none at its ends.
pub closed spec fn spec_spaced(text: Seq<u32>) -> bool {
    &&& spec_spaces_follow(text)
    &&& text.len() > 0 ==> text.last() != 0x20
}

/// SV-1. What is wrong with a name whatever other layouts there are, the
/// first of the four that holds; `None` when nothing is.
pub closed spec fn spec_name_fault(
    typed: Seq<u32>,
    name: Seq<u32>,
    reserved: Seq<Seq<u32>>,
) -> Option<NameFault> {
    if typed.len() == 0 || name.len() == 0 {
        Some(NameFault::Empty)
    } else if typed.len() > LAYOUT_NAME_MAX {
        Some(NameFault::TooLong)
    } else if !spec_spaced(typed) {
        Some(NameFault::Spaces)
    } else if spec_first(name, reserved, None) is Some {
        Some(NameFault::Reserved)
    } else {
        None
    }
}

/// SV-2. What saving under a name does.
pub closed spec fn spec_save(
    typed: Seq<u32>,
    name: Seq<u32>,
    saved: Seq<Seq<u32>>,
    reserved: Seq<Seq<u32>>,
    replace: bool,
) -> SaveStep {
    if let Some(fault) = spec_name_fault(typed, name, reserved) {
        SaveStep::Refused(fault)
    } else if let Some(i) = spec_first(name, saved, None) {
        if replace {
            SaveStep::Replace(i as usize)
        } else {
            SaveStep::Ask(i as usize)
        }
    } else if saved.len() >= LAYOUTS_MAX {
        SaveStep::Full
    } else {
        SaveStep::Add
    }
}

/// SV-3. What renaming the layout `at` does.
pub closed spec fn spec_rename(
    at: usize,
    typed: Seq<u32>,
    name: Seq<u32>,
    saved: Seq<Seq<u32>>,
    reserved: Seq<Seq<u32>>,
) -> RenameStep {
    if at >= saved.len() {
        RenameStep::Gone
    } else if let Some(fault) = spec_name_fault(typed, name, reserved) {
        RenameStep::Refused(fault)
    } else if let Some(i) = spec_first(name, saved, Some(at as int)) {
        RenameStep::Taken(i as usize)
    } else {
        RenameStep::Rename
    }
}

/// SV-4. Which layout a name means.
pub closed spec fn spec_named(
    name: Seq<u32>,
    saved: Seq<Seq<u32>>,
    reserved: Seq<Seq<u32>>,
) -> Named {
    if name.len() == 0 {
        Named::Nothing
    } else if let Some(i) = spec_first(name, reserved, None) {
        Named::Reserved(i as usize)
    } else if let Some(i) = spec_first(name, saved, None) {
        Named::Saved(i as usize)
    } else {
        Named::Nothing
    }
}

/// Whether a list holds a name, in the terms of the list itself.
pub open spec fn spec_among(name: Seq<u32>, list: Seq<Vec<u32>>) -> bool {
    exists|i: int| 0 <= i < list.len() && #[trigger] list[i]@ == name
}

/// Whether `i` is the first place of a name in a list, in the terms of the
/// list itself.
pub open spec fn spec_first_at(name: Seq<u32>, list: Seq<Vec<u32>>, i: int) -> bool {
    &&& 0 <= i < list.len()
    &&& list[i]@ == name
    &&& forall|j: int| 0 <= j < i ==> #[trigger] list[j]@ != name
}

/// SV-1, in literal terms: no space (U+0020) first, none last, and none beside
/// another.
pub open spec fn spec_single_spaces(text: Seq<u32>) -> bool {
    &&& text.len() > 0 ==> text[0] != 0x20 && text[text.len() - 1] != 0x20
    &&& forall|i: int, j: int|
        #![trigger text[i], text[j]]
        0 <= i < j < text.len() && j == i + 1 ==> !(text[i] == 0x20 && text[j] == 0x20)
}

/// SV-1, in literal terms: a name of 1 to 40 characters, with single spaces
/// and none at the ends, that is not reserved.
pub open spec fn spec_may_name(typed: Seq<u32>, name: Seq<u32>, reserved: Seq<Vec<u32>>) -> bool {
    &&& 0 < typed.len() <= 40
    &&& spec_single_spaces(typed)
    &&& name.len() > 0
    &&& !spec_among(name, reserved)
}

/// SV-5. Whether the names of a profile's layouts are as D480 has them. `kept`
/// holds them as they are kept and `saved` folded, in one order: at most 100;
/// each of 1 to 40 characters, with single spaces and none at the ends; and
/// folded, none empty, none reserved, and no two the same.
pub open spec fn spec_as_designed(
    kept: Seq<Seq<u32>>,
    saved: Seq<Seq<u32>>,
    reserved: Seq<Seq<u32>>,
) -> bool {
    &&& saved.len() <= 100
    &&& kept.len() == saved.len()
    &&& forall|i: int|
        0 <= i < kept.len() ==> 0 < (#[trigger] kept[i]).len() <= 40 && spec_single_spaces(kept[i])
    &&& forall|i: int| 0 <= i < saved.len() ==> (#[trigger] saved[i]).len() > 0
    &&& forall|i: int, r: int|
        0 <= i < saved.len() && 0 <= r < reserved.len() ==> #[trigger] saved[i]
            != #[trigger] reserved[r]
    &&& forall|i: int, j: int|
        0 <= i < j < saved.len() ==> #[trigger] saved[i] != #[trigger] saved[j]
}

/// The most characters a saved layout's name has (D480).
pub const LAYOUT_NAME_MAX: usize = 40;

/// The most layouts a profile keeps (D480).
pub const LAYOUTS_MAX: usize = 100;

/// Why no layout may have a name, whatever other layouts there are.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NameFault {
    /// Nothing is typed.
    Empty,
    /// It has more than [`LAYOUT_NAME_MAX`] characters.
    TooLong,
    /// It has a space first, last or beside another. The shell tidies a name
    /// before it asks, so the user never meets this one.
    Spaces,
    /// It is the name of a preset, or `previous`.
    Reserved,
}

/// What saving a layout under a name does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SaveStep {
    /// Nothing: no layout may have the name.
    Refused(NameFault),
    /// Nothing: the name is a new one, and the profile keeps
    /// [`LAYOUTS_MAX`] layouts or more already.
    Full,
    /// It is added behind the others.
    Add,
    /// Nothing yet: the user is asked whether to replace this layout, which
    /// has the name.
    Ask(usize),
    /// It takes the place of this layout, which has the name.
    Replace(usize),
}

/// What renaming a saved layout does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RenameStep {
    /// Nothing: there is no such layout.
    Gone,
    /// Nothing: no layout may have the name.
    Refused(NameFault),
    /// Nothing: this other layout has the name.
    Taken(usize),
    /// The layout gets the name.
    Rename,
}

/// Which layout a name means.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Named {
    /// This one of the reserved names: a preset, or `previous`.
    Reserved(usize),
    /// This saved layout.
    Saved(usize),
    /// None.
    Nothing,
}

/// Decides what saving a layout under a name does.
///
/// `typed` is the name as it will be kept, tidied, one code point for each
/// character, `name` is that with its case folded, `saved` holds the folded names of the profile's
/// layouts in their order, and `reserved` the folded names no layout may
/// have. `replace` says that the layout of that name may be replaced: the
/// user has answered yes, or an automation asked for it.
///
/// - SV-1: a name that is empty, longer than 40 characters, with a space at an
///   end or beside another, or reserved is refused, with the first of these
///   reasons that holds.
/// - SV-2: a name that a layout has asks about the first such layout, or with
///   `replace` replaces it, however many layouts there are. A new name adds
///   a layout, with `replace` or without, unless there are 100 already.
/// - SV-6: the function has no precondition and never panics.
pub fn save_step(
    typed: &[u32],
    name: &[u32],
    saved: &[Vec<u32>],
    reserved: &[Vec<u32>],
    replace: bool,
) -> (r: SaveStep)
    ensures
        r == spec_save(typed@, name@, spec_names(saved@), spec_names(reserved@), replace),
        // SV-1. Each fault, exactly when it holds and none before it does.
        r == SaveStep::Refused(NameFault::Empty) <==> typed@.len() == 0 || name@.len() == 0,
        r == SaveStep::Refused(NameFault::TooLong) <==> typed@.len() > 40 && name@.len() > 0,
        r == SaveStep::Refused(NameFault::Spaces) <==> 0 < typed@.len() <= 40 && name@.len() > 0
            && !spec_single_spaces(typed@),
        r == SaveStep::Refused(NameFault::Reserved) <==> 0 < typed@.len() <= 40 && name@.len() > 0
            && spec_single_spaces(typed@) && spec_among(name@, reserved@),
        // SV-2. A new name adds a layout while there are fewer than 100.
        r is Full <==> spec_may_name(typed@, name@, reserved@) && !spec_among(name@, saved@)
            && saved@.len() >= 100,
        r is Add <==> spec_may_name(typed@, name@, reserved@) && !spec_among(name@, saved@)
            && saved@.len() < 100,
        // Of a name that is taken the first layout is meant, and it is
        // replaced only with leave.
        forall|i: usize| #[trigger]
            spec_first_at(name@, saved@, i as int) && spec_may_name(typed@, name@, reserved@) ==> r
                == if replace {
                SaveStep::Replace(i)
            } else {
                SaveStep::Ask(i)
            },
{
    let _ = (typed, name, saved, reserved, replace);
    SaveStep::Refused(NameFault::Empty)
}

/// Decides what renaming the saved layout `at` does. The arguments are those
/// of [`save_step`].
///
/// - SV-1: a name that is empty, longer than 40 characters, with a space at an
///   end or beside another, or reserved is refused, with the first of these
///   reasons that holds.
/// - SV-3: without a layout at `at` nothing is renamed, whatever the name. A
///   name another layout has is refused, and names the first other one. Any
///   other name is given to the layout, its own among them, and however many
///   layouts there are.
/// - SV-6: the function has no precondition and never panics.
pub fn rename_step(
    at: usize,
    typed: &[u32],
    name: &[u32],
    saved: &[Vec<u32>],
    reserved: &[Vec<u32>],
) -> (r: RenameStep)
    ensures
        r == spec_rename(at, typed@, name@, spec_names(saved@), spec_names(reserved@)),
        // SV-3. No such layout, before anything else.
        r is Gone <==> at >= saved@.len(),
        // SV-1. Each fault, exactly when it holds and none before it does.
        r == RenameStep::Refused(NameFault::Empty) <==> at < saved@.len() && (typed@.len() == 0
            || name@.len() == 0),
        r == RenameStep::Refused(NameFault::TooLong) <==> at < saved@.len() && typed@.len() > 40
            && name@.len() > 0,
        r == RenameStep::Refused(NameFault::Spaces) <==> at < saved@.len() && 0 < typed@.len() <= 40
            && name@.len() > 0 && !spec_single_spaces(typed@),
        r == RenameStep::Refused(NameFault::Reserved) <==> at < saved@.len() && 0 < typed@.len()
            <= 40 && name@.len() > 0 && spec_single_spaces(typed@) && spec_among(name@, reserved@),
        // SV-3. It is renamed exactly when no other layout has the name,
        r is Rename <==> at < saved@.len() && spec_may_name(typed@, name@, reserved@) && forall|
            i: int,
        |
            0 <= i < saved@.len() && i != at ==> #[trigger] saved@[i]@ != name@,
        // and otherwise the first other one that has it is named.
        r matches RenameStep::Taken(i) ==> {
            &&& i < saved@.len() && i != at
            &&& saved@[i as int]@ == name@
            &&& forall|j: int| 0 <= j < i && j != at ==> #[trigger] saved@[j]@ != name@
        },
{
    let _ = (at, typed, name, saved, reserved);
    RenameStep::Gone
}

/// Decides which layout a name means that is given to open one. The
/// arguments are those of [`save_step`].
///
/// - SV-4: a reserved name means what it is reserved for, also where a saved
///   layout has it; any other name the first saved layout that has it. An
///   empty name, and one that nothing has, mean nothing.
/// - SV-6: the function has no precondition and never panics.
pub fn layout_named(name: &[u32], saved: &[Vec<u32>], reserved: &[Vec<u32>]) -> (r: Named)
    ensures
        r == spec_named(name@, spec_names(saved@), spec_names(reserved@)),
        // SV-4. An empty name, and one that nothing has.
        r is Nothing <==> name@.len() == 0 || (!spec_among(name@, reserved@) && !spec_among(
            name@,
            saved@,
        )),
        // The first of each, and a saved one only where none is reserved.
        r matches Named::Reserved(i) ==> spec_first_at(name@, reserved@, i as int),
        r matches Named::Saved(i) ==> spec_first_at(name@, saved@, i as int) && !spec_among(
            name@,
            reserved@,
        ),
{
    let _ = (name, saved, reserved);
    Named::Nothing
}

/// SV-1. What single spaces are, by words: a text without a space has them,
/// and two texts put together with one space between them have them exactly
/// when neither is empty and both have them.
pub proof fn lemma_sv1_words_stand_one_space_apart(a: Seq<u32>, b: Seq<u32>)
    ensures
        !a.contains(0x20) ==> spec_spaced(a),
        spec_spaced(a.push(0x20) + b) <==> a.len() > 0 && b.len() > 0 && spec_spaced(a)
            && spec_spaced(b),
{
}

/// SV-1, by example: "a b" may be a name, and "a  b", " a", "a " and " " may
/// not. Only U+0020 is judged: a no-break space the shell left is none.
pub proof fn lemma_sv1_spaces_by_example(name: Seq<u32>, reserved: Seq<Seq<u32>>)
    requires
        name.len() > 0,
        !reserved.contains(name),
    ensures
        spec_name_fault(seq![0x61, 0x20, 0x62], name, reserved) is None,
        spec_name_fault(seq![0x61, 0x20, 0x20, 0x62], name, reserved) == Some(NameFault::Spaces),
        spec_name_fault(seq![0x20, 0x61], name, reserved) == Some(NameFault::Spaces),
        spec_name_fault(seq![0x61, 0x20], name, reserved) == Some(NameFault::Spaces),
        spec_name_fault(seq![0x20], name, reserved) == Some(NameFault::Spaces),
        spec_name_fault(seq![0x61, 0xa0, 0xa0, 0x62], name, reserved) is None,
{
}

/// SV-5. Names that are as D480 has them stay so, whatever is saved, replaced
/// or renamed: an added name goes behind the others, a layout replaced had the
/// name but for its case, and it and a layout renamed get it as typed.
pub proof fn lemma_sv5_the_names_stay_as_designed(
    at: usize,
    typed: Seq<u32>,
    name: Seq<u32>,
    kept: Seq<Seq<u32>>,
    saved: Seq<Seq<u32>>,
    reserved: Seq<Seq<u32>>,
    replace: bool,
)
    requires
        spec_as_designed(kept, saved, reserved),
    ensures
        spec_save(typed, name, saved, reserved, replace) is Add ==> spec_as_designed(
            kept.push(typed),
            saved.push(name),
            reserved,
        ),
        spec_save(typed, name, saved, reserved, replace) matches SaveStep::Replace(i) ==> {
            &&& i < saved.len()
            &&& saved[i as int] == name
            &&& spec_as_designed(kept.update(i as int, typed), saved, reserved)
        },
        spec_rename(at, typed, name, saved, reserved) is Rename ==> spec_as_designed(
            kept.update(at as int, typed),
            saved.update(at as int, name),
            reserved,
        ),
{
}

/// SV-4, by SV-2 and SV-3. What was saved or renamed opens by the name it was
/// given, even beside names that no save would have left: a layout added, one
/// replaced or asked about, and one renamed.
pub proof fn lemma_sv4_a_layout_opens_by_the_name_it_was_given(
    at: usize,
    typed: Seq<u32>,
    name: Seq<u32>,
    saved: Seq<Seq<u32>>,
    reserved: Seq<Seq<u32>>,
    replace: bool,
)
    ensures
        spec_save(typed, name, saved, reserved, replace) is Add ==> spec_named(
            name,
            saved.push(name),
            reserved,
        ) == Named::Saved(saved.len() as usize),
        spec_save(typed, name, saved, reserved, replace) matches SaveStep::Replace(i)
            ==> spec_named(name, saved, reserved) == Named::Saved(i),
        spec_save(typed, name, saved, reserved, replace) matches SaveStep::Ask(i) ==> spec_named(
            name,
            saved,
            reserved,
        ) == Named::Saved(i),
        spec_rename(at, typed, name, saved, reserved) is Rename ==> spec_named(
            name,
            saved.update(at as int, name),
            reserved,
        ) == Named::Saved(at),
{
}

/// SV-3 and SV-4. Where the names are as D480 has them, each layout opens by
/// its own name, and may be renamed to it, as it is kept or in another case.
pub proof fn lemma_sv3_a_layout_keeps_its_own_name(
    at: usize,
    typed: Seq<u32>,
    kept: Seq<Seq<u32>>,
    saved: Seq<Seq<u32>>,
    reserved: Seq<Seq<u32>>,
)
    requires
        spec_as_designed(kept, saved, reserved),
        at < saved.len(),
        0 < typed.len() <= 40,
        spec_single_spaces(typed),
    ensures
        spec_rename(at, kept[at as int], saved[at as int], saved, reserved) is Rename,
        spec_rename(at, typed, saved[at as int], saved, reserved) is Rename,
        spec_named(saved[at as int], saved, reserved) == Named::Saved(at),
{
}

} // verus!
