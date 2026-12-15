// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Key contexts and key groups: what the startup check finds wrong among the
//! key-context identifiers and key-group prefixes the feature modules
//! declare, and the identifiers their binding fragments name.
//!
//! Component 29 of [verification.md](../../../../docs/verification.md),
//! properties RG-13 to RG-16. A module "names its key prefixes for the
//! which-key overlay" and "declares the key-context identifiers it adds", and
//! a fragment's predicate "uses the key contexts that ui-and-keyboard.md
//! defines"
//! ([features-and-mscs.md](../../../../docs/features-and-mscs.md#key-binding-fragments)).
//! Beside the duplicate check ([`check_registry`](super::check_registry)) the
//! startup check asks here (D15):
//!
//! - [`check_contexts`]: which declared contexts and which group prefixes
//!   are given a second time, which declared contexts the core defines
//!   already, and which identifiers a fragment names that neither the core
//!   nor the fragment's own module defines;
//! - [`contexts_outcome`]: what startup does with that report: nothing when
//!   it is empty, a refusal to start in a debug build, and otherwise a
//!   diagnostic.
//!
//! Reading a predicate's identifiers is parsing, and spelling a prefix's
//! keystrokes is GPUI's; both stay in the shell. The names are ones kyubi's
//! own code declares. None is a Matrix identifier of a user, a room or a
//! server.
use super::same_text;
use vstd::prelude::*;

verus! {

/// RG-13. Whether entry `i` is the first of `names` with its text: no
/// earlier entry has the same text, whichever module gave it.
pub closed spec fn spec_first_named(names: Seq<ModuleName>, i: int) -> bool {
    0 <= i < names.len() && forall|j: int|
        0 <= j < i ==> (#[trigger] names[j]).name@ != names[i].name@
}

/// RG-13. What a reported second naming says: `at` is an entry that is not
/// the first with its text, and `first` is the first entry with that text.
pub closed spec fn spec_named_twice(names: Seq<ModuleName>, twice: Twice) -> bool {
    &&& twice.first < twice.at < names.len()
    &&& spec_first_named(names, twice.first as int)
    &&& names[twice.first as int].name@ == names[twice.at as int].name@
}

/// RG-14. Whether the core defines the key-context identifier `name`.
pub closed spec fn spec_core_defines(core: Seq<String>, name: Seq<char>) -> bool {
    exists|c: int| 0 <= c < core.len() && (#[trigger] core[c])@ == name
}

/// RG-14. What a reported declaration of a core context says: `at` is a
/// declared context, and `core` is the first of the core's identifiers with
/// its text.
pub closed spec fn spec_core_defined(
    core: Seq<String>,
    declared: Seq<ModuleName>,
    found: CoreDefined,
) -> bool {
    &&& found.at < declared.len()
    &&& found.core < core.len()
    &&& core[found.core as int]@ == declared[found.at as int].name@
    &&& forall|c: int|
        0 <= c < found.core ==> (#[trigger] core[c])@ != declared[found.at as int].name@
}

/// RG-15. Whether module `module` declares the key-context identifier
/// `name`.
pub closed spec fn spec_module_declares(
    declared: Seq<ModuleName>,
    module: usize,
    name: Seq<char>,
) -> bool {
    exists|d: int|
        0 <= d < declared.len() && (#[trigger] declared[d]).module == module && declared[d].name@
            == name
}

/// RG-15. Whether entry `n` of `named` is unknown: an identifier a fragment's
/// predicate names that the core does not define and the fragment's own
/// module does not declare.
pub closed spec fn spec_unknown(
    core: Seq<String>,
    declared: Seq<ModuleName>,
    named: Seq<ModuleName>,
    n: int,
) -> bool {
    &&& 0 <= n < named.len()
    &&& !spec_core_defines(core, named[n].name@)
    &&& !spec_module_declares(declared, named[n].module, named[n].name@)
}

/// RG-16. Whether a report names nothing.
pub closed spec fn spec_contexts_clean(check: ContextCheck) -> bool {
    &&& check.declared_twice@.len() == 0
    &&& check.core_defined@.len() == 0
    &&& check.groups_twice@.len() == 0
    &&& check.unknown@.len() == 0
}

/// RG-16. What startup does with a report: nothing when it names nothing; a
/// refusal to start in a debug build; otherwise a diagnostic.
pub closed spec fn spec_contexts_outcome(check: ContextCheck, debug_build: bool) -> ContextOutcome {
    if spec_contexts_clean(check) {
        ContextOutcome::Clean
    } else if debug_build {
        ContextOutcome::Refuse
    } else {
        ContextOutcome::Diagnostic
    }
}

/// A name a module gave: a key-context identifier it declares, a key-group
/// prefix it names, or an identifier one of its fragments' predicates names.
pub struct ModuleName {
    /// The module, by its position among the registered modules.
    pub module: usize,
    /// The name, as text.
    pub name: String,
}

/// A name given a second time.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Twice {
    /// The position of the entry that is not the first with its text.
    pub at: usize,
    /// The position of the first entry with that text.
    pub first: usize,
}

/// A context a module declares that the core defines.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CoreDefined {
    /// The position of the declared context.
    pub at: usize,
    /// The position of the first of the core's identifiers with its text.
    pub core: usize,
}

/// What the check of the modules' key contexts and key groups found. Each
/// list is in ascending order of the position it reports.
pub struct ContextCheck {
    /// The declared contexts that are not the first declaration of their
    /// identifier.
    pub declared_twice: Vec<Twice>,
    /// The declared contexts the core defines.
    pub core_defined: Vec<CoreDefined>,
    /// The key groups that are not the first of their prefix.
    pub groups_twice: Vec<Twice>,
    /// The positions of the named identifiers that neither the core nor the
    /// fragment's own module defines.
    pub unknown: Vec<usize>,
}

/// What startup does with a [`ContextCheck`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ContextOutcome {
    /// Nothing is reported.
    Clean,
    /// A release build: write a diagnostic for what is reported, and start
    /// with every declaration, group and fragment as given.
    Diagnostic,
    /// A debug build: refuse to start.
    Refuse,
}

/// The position of the first entry of `names` with the text of entry `at`
/// (RG-13).
fn first_named_of(names: &[ModuleName], at: usize) -> (first: usize)
    requires
        at < names@.len(),
    ensures
        first <= at,
        spec_first_named(names@, first as int),
        names@[first as int].name@ == names@[at as int].name@,
        first == at <==> spec_first_named(names@, at as int),
{
    let mut j: usize = 0;
    while j < at
        invariant
            j <= at,
            at < names@.len(),
            forall|t: int| 0 <= t < j ==> (#[trigger] names@[t]).name@ != names@[at as int].name@,
        decreases at - j,
    {
        if same_text(names[j].name.as_str(), names[at].name.as_str()) {
            return j;
        }
        j += 1;
    }
    at
}

/// The entries of `names` that are not the first of their text, each with
/// the first entry of that text, in order (RG-13).
fn named_twice(names: &[ModuleName]) -> (twice: Vec<Twice>)
    ensures
        forall|k: int| 0 <= k < twice@.len() ==> spec_named_twice(names@, #[trigger] twice@[k]),
        forall|i: int|
            #![trigger spec_first_named(names@, i)]
            0 <= i < names@.len() && !spec_first_named(names@, i) ==> exists|k: int|
                0 <= k < twice@.len() && (#[trigger] twice@[k]).at == i,
        forall|a: int, b: int|
            #![trigger twice@[a], twice@[b]]
            0 <= a < b < twice@.len() ==> twice@[a].at < twice@[b].at,
{
    let mut twice: Vec<Twice> = Vec::new();
    let mut at: usize = 0;
    while at < names.len()
        invariant
            at <= names@.len(),
            forall|k: int|
                0 <= k < twice@.len() ==> (#[trigger] twice@[k]).at < at && spec_named_twice(
                    names@,
                    twice@[k],
                ),
            forall|i: int|
                #![trigger spec_first_named(names@, i)]
                0 <= i < at && !spec_first_named(names@, i) ==> exists|k: int|
                    0 <= k < twice@.len() && (#[trigger] twice@[k]).at == i,
            forall|a: int, b: int|
                #![trigger twice@[a], twice@[b]]
                0 <= a < b < twice@.len() ==> twice@[a].at < twice@[b].at,
        decreases names@.len() - at,
    {
        let first = first_named_of(names, at);
        let ghost old_twice = twice@;
        if first < at {
            twice.push(Twice { at, first });
        }
        proof {
            if first < at {
                // Every entry so far that is not the first of its text is
                // still reported.
                assert forall|i: int|
                    #![trigger spec_first_named(names@, i)]
                    0 <= i < at + 1 && !spec_first_named(names@, i) implies exists|k: int|
                    0 <= k < twice@.len() && (#[trigger] twice@[k]).at == i by {
                    if i < at {
                        let k = choose|k: int|
                            0 <= k < old_twice.len() && (#[trigger] old_twice[k]).at == i;
                        assert(twice@[k].at == i);
                    } else {
                        assert(twice@[old_twice.len() as int].at == i);
                    }
                }
            }
        }
        at += 1;
    }
    twice
}

/// The position of the first of the core's identifiers with the text
/// `name`, if one has it (RG-14).
fn core_place(core: &[String], name: &str) -> (place: Option<usize>)
    ensures
        match place {
            Some(c) => c < core@.len() && core@[c as int]@ == name@ && forall|t: int|
                0 <= t < c ==> (#[trigger] core@[t])@ != name@,
            None => forall|t: int| 0 <= t < core@.len() ==> (#[trigger] core@[t])@ != name@,
        },
{
    let mut c: usize = 0;
    while c < core.len()
        invariant
            c <= core@.len(),
            forall|t: int| 0 <= t < c ==> (#[trigger] core@[t])@ != name@,
        decreases core@.len() - c,
    {
        if same_text(core[c].as_str(), name) {
            return Some(c);
        }
        c += 1;
    }
    None
}

/// The declared contexts whose text one of the core's identifiers has, each
/// with the first such identifier, in order (RG-14).
fn defined_by_core(core: &[String], declared: &[ModuleName]) -> (found: Vec<CoreDefined>)
    ensures
        forall|k: int|
            0 <= k < found@.len() ==> spec_core_defined(core@, declared@, #[trigger] found@[k]),
        forall|i: int|
            #![trigger declared@[i]]
            0 <= i < declared@.len() && spec_core_defines(core@, declared@[i].name@) ==> exists|
                k: int,
            |
                0 <= k < found@.len() && (#[trigger] found@[k]).at == i,
        forall|a: int, b: int|
            #![trigger found@[a], found@[b]]
            0 <= a < b < found@.len() ==> found@[a].at < found@[b].at,
{
    let mut found: Vec<CoreDefined> = Vec::new();
    let mut at: usize = 0;
    while at < declared.len()
        invariant
            at <= declared@.len(),
            forall|k: int|
                0 <= k < found@.len() ==> (#[trigger] found@[k]).at < at && spec_core_defined(
                    core@,
                    declared@,
                    found@[k],
                ),
            forall|i: int|
                #![trigger declared@[i]]
                0 <= i < at && spec_core_defines(core@, declared@[i].name@) ==> exists|k: int|
                    0 <= k < found@.len() && (#[trigger] found@[k]).at == i,
            forall|a: int, b: int|
                #![trigger found@[a], found@[b]]
                0 <= a < b < found@.len() ==> found@[a].at < found@[b].at,
        decreases declared@.len() - at,
    {
        let place = core_place(core, declared[at].name.as_str());
        let ghost old_found = found@;
        if let Some(c) = place {
            found.push(CoreDefined { at, core: c });
        }
        proof {
            if let Some(c) = place {
                // Every declaration so far with a core identifier's text is
                // still reported.
                assert forall|i: int|
                    #![trigger declared@[i]]
                    0 <= i < at + 1 && spec_core_defines(core@, declared@[i].name@) implies exists|
                    k: int,
                |
                    0 <= k < found@.len() && (#[trigger] found@[k]).at == i by {
                    if i < at {
                        let k = choose|k: int|
                            0 <= k < old_found.len() && (#[trigger] old_found[k]).at == i;
                        assert(found@[k].at == i);
                    } else {
                        assert(found@[old_found.len() as int].at == i);
                    }
                }
            }
        }
        at += 1;
    }
    found
}

/// Whether module `module` declares a key-context identifier with the text
/// `name` (RG-15).
fn module_declares(declared: &[ModuleName], module: usize, name: &str) -> (declares: bool)
    ensures
        declares == spec_module_declares(declared@, module, name@),
{
    let mut d: usize = 0;
    while d < declared.len()
        invariant
            d <= declared@.len(),
            forall|t: int|
                0 <= t < d ==> !((#[trigger] declared@[t]).module == module && declared@[t].name@
                    == name@),
        decreases declared@.len() - d,
    {
        if declared[d].module == module && same_text(declared[d].name.as_str(), name) {
            return true;
        }
        d += 1;
    }
    false
}

/// The positions of the named identifiers that neither the core nor the
/// fragment's own module defines, in order (RG-15).
fn unknown_named(core: &[String], declared: &[ModuleName], named: &[ModuleName]) -> (unknown: Vec<
    usize,
>)
    ensures
        forall|k: int|
            0 <= k < unknown@.len() ==> spec_unknown(
                core@,
                declared@,
                named@,
                (#[trigger] unknown@[k]) as int,
            ),
        forall|n: int|
            #![trigger spec_unknown(core@, declared@, named@, n)]
            spec_unknown(core@, declared@, named@, n) ==> exists|k: int|
                0 <= k < unknown@.len() && #[trigger] unknown@[k] == n,
        forall|a: int, b: int|
            #![trigger unknown@[a], unknown@[b]]
            0 <= a < b < unknown@.len() ==> unknown@[a] < unknown@[b],
{
    let mut unknown: Vec<usize> = Vec::new();
    let mut n: usize = 0;
    while n < named.len()
        invariant
            n <= named@.len(),
            forall|k: int|
                0 <= k < unknown@.len() ==> (#[trigger] unknown@[k]) < n && spec_unknown(
                    core@,
                    declared@,
                    named@,
                    unknown@[k] as int,
                ),
            forall|m: int|
                #![trigger spec_unknown(core@, declared@, named@, m)]
                m < n && spec_unknown(core@, declared@, named@, m) ==> exists|k: int|
                    0 <= k < unknown@.len() && #[trigger] unknown@[k] == m,
            forall|a: int, b: int|
                #![trigger unknown@[a], unknown@[b]]
                0 <= a < b < unknown@.len() ==> unknown@[a] < unknown@[b],
        decreases named@.len() - n,
    {
        let name = named[n].name.as_str();
        let in_core = core_place(core, name).is_some();
        let in_module = module_declares(declared, named[n].module, name);
        let ghost old_unknown = unknown@;
        if !in_core && !in_module {
            unknown.push(n);
        }
        proof {
            if !in_core && !in_module {
                // Every unknown identifier so far is still reported.
                assert forall|m: int|
                    #![trigger spec_unknown(core@, declared@, named@, m)]
                    m < n + 1 && spec_unknown(core@, declared@, named@, m) implies exists|k: int|
                    0 <= k < unknown@.len() && #[trigger] unknown@[k] == m by {
                    if m < n {
                        let k = choose|k: int|
                            0 <= k < old_unknown.len() && #[trigger] old_unknown[k] == m;
                        assert(unknown@[k] == m);
                    } else {
                        assert(unknown@[old_unknown.len() as int] == m);
                    }
                }
            }
        }
        n += 1;
    }
    unknown
}

/// Checks the key-context identifiers and key-group prefixes the modules
/// declare. `core` lists the key-context identifiers the core defines.
/// `declared` lists every module's declared key-context identifiers, `groups`
/// every module's key-group prefixes and `named` every identifier that a
/// binding fragment's predicate names, each in registration order and with
/// the module that gave it; a fragment that names several identifiers has an
/// entry for each. Texts are compared as they are given.
///
/// - RG-13: a declared context is reported when an earlier entry declares
///   the same identifier, and a key group when an earlier one names the same
///   prefix, whichever module gave either; each with the first entry of its
///   text.
/// - RG-14: a declared context is reported when the core defines its
///   identifier, with the first of the core's identifiers of that text.
/// - RG-15: a named identifier is reported when the core does not define it
///   and the module of its fragment does not declare it.
/// - Each list reports every such entry once, in registration order, and
///   nothing else. The function has no precondition and never panics.
pub fn check_contexts(
    core: &[String],
    declared: &[ModuleName],
    groups: &[ModuleName],
    named: &[ModuleName],
) -> (r: ContextCheck)
    ensures
        forall|k: int|
            0 <= k < r.declared_twice@.len() ==> spec_named_twice(
                declared@,
                #[trigger] r.declared_twice@[k],
            ),
        forall|i: int|
            #![trigger spec_first_named(declared@, i)]
            0 <= i < declared@.len() && !spec_first_named(declared@, i) ==> exists|k: int|
                0 <= k < r.declared_twice@.len() && (#[trigger] r.declared_twice@[k]).at == i,
        forall|a: int, b: int|
            #![trigger r.declared_twice@[a], r.declared_twice@[b]]
            0 <= a < b < r.declared_twice@.len() ==> r.declared_twice@[a].at
                < r.declared_twice@[b].at,
        // RG-13. The three clauses above: declared contexts given a second
        // time, each once, in order, with the first declaration of its
        // identifier. The next three: key groups whose prefix is given a
        // second time, likewise.
        forall|k: int|
            0 <= k < r.groups_twice@.len() ==> spec_named_twice(
                groups@,
                #[trigger] r.groups_twice@[k],
            ),
        forall|i: int|
            #![trigger spec_first_named(groups@, i)]
            0 <= i < groups@.len() && !spec_first_named(groups@, i) ==> exists|k: int|
                0 <= k < r.groups_twice@.len() && (#[trigger] r.groups_twice@[k]).at == i,
        forall|a: int, b: int|
            #![trigger r.groups_twice@[a], r.groups_twice@[b]]
            0 <= a < b < r.groups_twice@.len() ==> r.groups_twice@[a].at < r.groups_twice@[b].at,
        // RG-14. Declared contexts the core defines: each once, in order,
        // with the first of the core's identifiers of its text.
        forall|k: int|
            0 <= k < r.core_defined@.len() ==> spec_core_defined(
                core@,
                declared@,
                #[trigger] r.core_defined@[k],
            ),
        forall|i: int|
            #![trigger declared@[i]]
            0 <= i < declared@.len() && spec_core_defines(core@, declared@[i].name@) ==> exists|
                k: int,
            |
                0 <= k < r.core_defined@.len() && (#[trigger] r.core_defined@[k]).at == i,
        forall|a: int, b: int|
            #![trigger r.core_defined@[a], r.core_defined@[b]]
            0 <= a < b < r.core_defined@.len() ==> r.core_defined@[a].at < r.core_defined@[b].at,
        // RG-15. Named identifiers nobody the fragment may name defines:
        // each once, in order.
        forall|k: int|
            0 <= k < r.unknown@.len() ==> spec_unknown(
                core@,
                declared@,
                named@,
                (#[trigger] r.unknown@[k]) as int,
            ),
        forall|n: int|
            #![trigger spec_unknown(core@, declared@, named@, n)]
            spec_unknown(core@, declared@, named@, n) ==> exists|k: int|
                0 <= k < r.unknown@.len() && #[trigger] r.unknown@[k] == n,
        forall|a: int, b: int|
            #![trigger r.unknown@[a], r.unknown@[b]]
            0 <= a < b < r.unknown@.len() ==> r.unknown@[a] < r.unknown@[b],
        // The same in literal terms. A reported second naming names two
        // entries of one text, the earlier of which no entry precedes with
        // that text.
        forall|k: int|
            #![trigger r.declared_twice@[k]]
            0 <= k < r.declared_twice@.len() ==> {
                let t = r.declared_twice@[k];
                &&& t.first < t.at < declared@.len()
                &&& declared@[t.first as int].name@ == declared@[t.at as int].name@
            },
        forall|k: int|
            #![trigger r.groups_twice@[k]]
            0 <= k < r.groups_twice@.len() ==> {
                let t = r.groups_twice@[k];
                &&& t.first < t.at < groups@.len()
                &&& groups@[t.first as int].name@ == groups@[t.at as int].name@
            },
        // And every later entry of a text is reported, whichever module
        // gave either entry.
        forall|i: int, j: int|
            #![trigger declared@[i], declared@[j]]
            0 <= j < i < declared@.len() && declared@[j].name@ == declared@[i].name@ ==> exists|
                k: int,
            |
                0 <= k < r.declared_twice@.len() && (#[trigger] r.declared_twice@[k]).at == i,
        forall|i: int, j: int|
            #![trigger groups@[i], groups@[j]]
            0 <= j < i < groups@.len() && groups@[j].name@ == groups@[i].name@ ==> exists|k: int|
                0 <= k < r.groups_twice@.len() && (#[trigger] r.groups_twice@[k]).at == i,
        // Nothing is reported twice exactly when no two entries have one
        // text.
        r.declared_twice@.len() == 0 <==> forall|i: int, j: int|
            #![trigger declared@[i], declared@[j]]
            0 <= i < j < declared@.len() ==> declared@[i].name@ != declared@[j].name@,
        r.groups_twice@.len() == 0 <==> forall|i: int, j: int|
            #![trigger groups@[i], groups@[j]]
            0 <= i < j < groups@.len() ==> groups@[i].name@ != groups@[j].name@,
        // A reported declaration has the text of the core's identifier it
        // names.
        forall|k: int|
            #![trigger r.core_defined@[k]]
            0 <= k < r.core_defined@.len() ==> {
                let found = r.core_defined@[k];
                &&& found.at < declared@.len()
                &&& found.core < core@.len()
                &&& core@[found.core as int]@ == declared@[found.at as int].name@
            },
        // The identifier it names is the first of the core's with that
        // text: no identifier of the core before it has the declaration's
        // text, where the core lists one text twice.
        forall|k: int, c: int|
            #![trigger r.core_defined@[k], core@[c]]
            0 <= k < r.core_defined@.len() && 0 <= c < r.core_defined@[k].core ==> core@[c]@
                != declared@[r.core_defined@[k].at as int].name@,
        // And every declaration with the text of one of the core's
        // identifiers is reported.
        forall|i: int, c: int|
            #![trigger declared@[i], core@[c]]
            0 <= i < declared@.len() && 0 <= c < core@.len() && core@[c]@ == declared@[i].name@
                ==> exists|k: int|
                0 <= k < r.core_defined@.len() && (#[trigger] r.core_defined@[k]).at == i,
        // No identifier of the core, and no declaration of the fragment's
        // own module, has the text of a reported named identifier; a
        // declaration of another module does not make it known.
        forall|k: int, c: int|
            #![trigger r.unknown@[k], core@[c]]
            0 <= k < r.unknown@.len() && 0 <= c < core@.len() ==> r.unknown@[k] < named@.len()
                && core@[c]@ != named@[r.unknown@[k] as int].name@,
        forall|k: int, d: int|
            #![trigger r.unknown@[k], declared@[d]]
            0 <= k < r.unknown@.len() && 0 <= d < declared@.len() && declared@[d].module
                == named@[r.unknown@[k] as int].module ==> declared@[d].name@
                != named@[r.unknown@[k] as int].name@,
        // And every named identifier whose text no identifier of the core
        // has, and no declaration of its own module, is reported, whatever
        // another module declares (a reading). The clause stands over what
        // the report contains; it was frozen over a place of the report,
        // and the two `lemma_rg15_unknown_*` lemmas show it is that clause.
        forall|n: usize|
            #![trigger r.unknown@.contains(n)]
            n < named@.len() && (forall|c: int|
                0 <= c < core@.len() ==> (#[trigger] core@[c])@ != named@[n as int].name@) && (
            forall|d: int|
                0 <= d < declared@.len() && (#[trigger] declared@[d]).module
                    == named@[n as int].module ==> declared@[d].name@ != named@[n as int].name@)
                ==> r.unknown@.contains(n),
        // With no fragment naming anything, nothing is unknown.
        named@.len() == 0 ==> r.unknown@.len() == 0,
{
    let r = ContextCheck {
        declared_twice: named_twice(declared),
        core_defined: defined_by_core(core, declared),
        groups_twice: named_twice(groups),
        unknown: unknown_named(core, declared, named),
    };
    proof {
        lemma_twice_in_literal_terms(declared@, r.declared_twice@);
        lemma_twice_in_literal_terms(groups@, r.groups_twice@);
        lemma_core_defined_in_literal_terms(core@, declared@, r.core_defined@);
        lemma_unknown_in_literal_terms(core@, declared@, named@, r.unknown@);
    }
    r
}

/// Decides what startup does with the report of [`check_contexts`].
/// `debug_build` says whether the build has debug assertions on.
///
/// RG-16: with nothing reported, nothing. With something reported, a debug
/// build refuses to start, and a release build writes a diagnostic and
/// starts with every declaration, group and fragment as given. The function
/// has no precondition and never panics.
pub fn contexts_outcome(check: &ContextCheck, debug_build: bool) -> (o: ContextOutcome)
    ensures
        o == spec_contexts_outcome(*check, debug_build),
        o is Clean <==> check.declared_twice@.len() == 0 && check.core_defined@.len() == 0
            && check.groups_twice@.len() == 0 && check.unknown@.len() == 0,
        o is Refuse <==> debug_build && (check.declared_twice@.len() > 0
            || check.core_defined@.len() > 0 || check.groups_twice@.len() > 0
            || check.unknown@.len() > 0),
        o is Diagnostic <==> !debug_build && (check.declared_twice@.len() > 0
            || check.core_defined@.len() > 0 || check.groups_twice@.len() > 0
            || check.unknown@.len() > 0),
{
    if check.declared_twice.is_empty() && check.core_defined.is_empty()
        && check.groups_twice.is_empty() && check.unknown.is_empty() {
        ContextOutcome::Clean
    } else if debug_build {
        ContextOutcome::Refuse
    } else {
        ContextOutcome::Diagnostic
    }
}

/// RG-13, in values. Of three names where the second has the first's text
/// and the third another, only the second is given twice, and it is reported
/// against the first; a module that gives one name twice is reported like
/// two modules that give it once each.
pub proof fn lemma_rg13_cases(a: ModuleName, b: ModuleName, c: ModuleName)
    requires
        a.name@ == b.name@,
        a.name@ != c.name@,
    ensures
        spec_first_named(seq![a, b, c], 0),
        !spec_first_named(seq![a, b, c], 1),
        spec_first_named(seq![a, b, c], 2),
        spec_named_twice(seq![a, b, c], Twice { at: 1, first: 0 }),
        !spec_named_twice(seq![a, b, c], Twice { at: 2, first: 0 }),
        !spec_named_twice(seq![a, b, c], Twice { at: 0, first: 0 }),
        // The same entry twice.
        !spec_first_named(seq![a, a], 1),
        spec_named_twice(seq![a, a], Twice { at: 1, first: 0 }),
        // A third naming is reported against the first, not the second.
        spec_named_twice(seq![a, c, b, a], Twice { at: 3, first: 0 }),
        !spec_named_twice(seq![a, c, b, a], Twice { at: 3, first: 2 }),
{
}

/// RG-13. The module plays no part in a second naming: an entry is the first
/// of its text exactly when no earlier entry has that text, and a reported
/// second naming always names an earlier entry of the same text, which is
/// itself not reported.
pub proof fn lemma_rg13_one_first_naming(names: Seq<ModuleName>, i: int, twice: Twice)
    ensures
        spec_first_named(names, i) <==> 0 <= i < names.len() && forall|j: int|
            0 <= j < i ==> (#[trigger] names[j]).name@ != names[i].name@,
        spec_named_twice(names, twice) ==> !spec_first_named(names, twice.at as int)
            && spec_first_named(names, twice.first as int) && names[twice.first as int].name@
            == names[twice.at as int].name@,
        names.len() > 0 ==> spec_first_named(names, 0),
{
}

/// RG-14, in values, where the core lists one text twice. The core's first
/// and third identifiers have one text and its second another. Two entries
/// declare the first text, one declares the second, and one a text the core
/// does not have. A declaration of the first text is reported with the
/// core's first identifier and not with its third, though both have the
/// text; the second declaration of that text is reported as the first is,
/// since a context declared a second time is still one the core defines;
/// the declaration of the second text is reported with the second
/// identifier; and the declaration the core does not define is reported
/// with none.
pub proof fn lemma_rg14_cases(
    core_a: String,
    core_b: String,
    core_a_again: String,
    declares_a: ModuleName,
    own: ModuleName,
    declares_a_again: ModuleName,
    declares_b: ModuleName,
)
    requires
        core_a_again@ == core_a@,
        core_b@ != core_a@,
        declares_a.name@ == core_a@,
        declares_a_again.name@ == core_a@,
        declares_b.name@ == core_b@,
        own.name@ != core_a@,
        own.name@ != core_b@,
    ensures
        ({
            let core = seq![core_a, core_b, core_a_again];
            let declared = seq![declares_a, own, declares_a_again, declares_b];
            // The first of the core's two identifiers of the text is the
            // one named, not the later one, and not one of another text.
            &&& spec_core_defined(core, declared, CoreDefined { at: 0, core: 0 })
            &&& !spec_core_defined(core, declared, CoreDefined { at: 0, core: 2 })
            &&& !spec_core_defined(
                core,
                declared,
                CoreDefined { at: 0, core: 1 },
            )
            // A second declaration of the context is reported like the
            // first.
            &&& spec_core_defines(core, declares_a_again.name@)
            &&& spec_core_defined(core, declared, CoreDefined { at: 2, core: 0 })
            &&& !spec_core_defined(
                core,
                declared,
                CoreDefined { at: 2, core: 2 },
            )
            // Each declaration is reported with the identifier of its own
            // text.
            &&& spec_core_defined(core, declared, CoreDefined { at: 3, core: 1 })
            &&& !spec_core_defined(
                core,
                declared,
                CoreDefined { at: 3, core: 0 },
            )
            // A declaration the core does not define is reported with none.
            &&& !spec_core_defines(core, own.name@)
            &&& !spec_core_defined(core, declared, CoreDefined { at: 1, core: 0 })
            &&& !spec_core_defined(core, declared, CoreDefined { at: 1, core: 1 })
            &&& !spec_core_defined(
                core,
                declared,
                CoreDefined { at: 1, core: 2 },
            )
            // No place outside either list is reported.
            &&& !spec_core_defined(core, declared, CoreDefined { at: 4, core: 0 })
            &&& !spec_core_defined(core, declared, CoreDefined { at: 0, core: 3 })
        }),
{
}

/// RG-14 and RG-15, in values. With the core defining the first name and one
/// module declaring the second: a module that declares the first name
/// declares a context of the core; a fragment of the declaring module that
/// names either is known; a fragment of another module that names the second
/// is unknown, since another module's declaration does not count; and a
/// fragment that names a third name is unknown for every module.
pub proof fn lemma_rg15_cases(
    core_name: String,
    own: ModuleName,
    clash: ModuleName,
    names_core: ModuleName,
    names_own: ModuleName,
    names_other: ModuleName,
    names_third: ModuleName,
)
    requires
        own.module == 1,
        own.name@ != core_name@,
        clash.module == 2,
        clash.name@ == core_name@,
        names_core.module == 1,
        names_core.name@ == core_name@,
        names_own.module == 1,
        names_own.name@ == own.name@,
        names_other.module == 2,
        names_other.name@ == own.name@,
        names_third.name@ != core_name@,
        names_third.name@ != own.name@,
    ensures
        ({
            let core = seq![core_name];
            let declared = seq![own, clash];
            let named = seq![names_core, names_own, names_other, names_third];
            &&& spec_core_defines(core, clash.name@)
            &&& !spec_core_defines(core, own.name@)
            &&& spec_core_defined(core, declared, CoreDefined { at: 1, core: 0 })
            &&& !spec_core_defined(core, declared, CoreDefined { at: 0, core: 0 })
            &&& !spec_unknown(core, declared, named, 0)
            &&& !spec_unknown(core, declared, named, 1)
            &&& spec_unknown(core, declared, named, 2)
            &&& spec_unknown(core, declared, named, 3)
        }),
{
    // The core's one identifier, the witness of what the core defines.
    assert(seq![core_name][0] == core_name);
}

/// RG-15. An identifier is known by the core or by its own module alone: one
/// the core defines is never unknown; one its fragment's module declares is
/// never unknown; with no core identifier and no declaration every named
/// identifier is unknown; and one that the core does not define and only
/// other modules declare is unknown.
pub proof fn lemma_rg15_known_by_the_core_or_its_own_module(
    core: Seq<String>,
    declared: Seq<ModuleName>,
    named: Seq<ModuleName>,
    n: int,
    c: int,
    d: int,
)
    requires
        0 <= n < named.len(),
    ensures
        0 <= c < core.len() && core[c]@ == named[n].name@ ==> !spec_unknown(
            core,
            declared,
            named,
            n,
        ),
        0 <= d < declared.len() && declared[d].module == named[n].module && declared[d].name@
            == named[n].name@ ==> !spec_unknown(core, declared, named, n),
        spec_unknown(Seq::<String>::empty(), Seq::<ModuleName>::empty(), named, n),
        // Another module's declaration does not make it known (a reading).
        (forall|c: int| 0 <= c < core.len() ==> (#[trigger] core[c])@ != named[n].name@) && (forall|
            d: int,
        |
            0 <= d < declared.len() && (#[trigger] declared[d]).name@ == named[n].name@
                ==> declared[d].module != named[n].module) ==> spec_unknown(
            core,
            declared,
            named,
            n,
        ),
{
}

/// RG-15, the restatement of 2026-12-15, one way. `check_contexts`'s
/// clause on the named identifiers that are reported was frozen over a
/// place of the report, "some place of the report holds `n`", and stands
/// over what the report contains now. Whatever the lists and the report,
/// the clause over a place (required, as it was frozen) gives the clause
/// the contract states (ensured): a position that some place of the report
/// holds is one the report contains. The frozen clause is a precondition
/// and not the left side of an implication, so that a proof holds it as a
/// fact and can use it at a place the proof names.
pub proof fn lemma_rg15_unknown_by_place_gives_contains(
    core: Seq<String>,
    declared: Seq<ModuleName>,
    named: Seq<ModuleName>,
    unknown: Seq<usize>,
)
    requires
        forall|n: int|
            #![trigger named[n]]
            0 <= n < named.len() && (forall|c: int|
                0 <= c < core.len() ==> (#[trigger] core[c])@ != named[n].name@) && (forall|d: int|
                0 <= d < declared.len() && (#[trigger] declared[d]).module == named[n].module
                    ==> declared[d].name@ != named[n].name@) ==> exists|k: int|
                0 <= k < unknown.len() && #[trigger] unknown[k] == n,
    ensures
        forall|n: usize|
            #![trigger unknown.contains(n)]
            n < named.len() && (forall|c: int|
                0 <= c < core.len() ==> (#[trigger] core[c])@ != named[n as int].name@) && (forall|
                d: int,
            |
                0 <= d < declared.len() && (#[trigger] declared[d]).module == named[n as int].module
                    ==> declared[d].name@ != named[n as int].name@) ==> unknown.contains(n),
{
    assert forall|n: usize|
        #![trigger unknown.contains(n)]
        n < named.len() && (forall|c: int|
            0 <= c < core.len() ==> (#[trigger] core[c])@ != named[n as int].name@) && (forall|
            d: int,
        |
            0 <= d < declared.len() && (#[trigger] declared[d]).module == named[n as int].module
                ==> declared[d].name@ != named[n as int].name@) implies unknown.contains(n) by {
        // The required clause is triggered on the entry, so name it.
        assert(named[n as int].name@.len() >= 0);
    }
}

/// RG-15, the restatement of 2026-12-15, the other way. The clause the
/// contract states (required) gives, at any place `n` of the named
/// identifiers that no identifier of the core and no declaration of its own
/// module has the text of, what the clause over a place of the report said
/// of that place (ensured): a position the report contains stands at one
/// of its places. Holding at every place, this is the clause over a place
/// itself. The contract counts the named identifiers by `usize` and the
/// frozen clause counted them by `int`. They are the same places, since a
/// slice holds no more than `usize::MAX` entries, which the lemma requires
/// of `named`. It is stated a place at a time because that clause, as a
/// goal, names its place only inside its two nested `forall`s and its
/// `exists`, so a proof of it has no term to start from: the fault the
/// restatement removes.
pub proof fn lemma_rg15_unknown_contains_gives_by_place(
    core: Seq<String>,
    declared: Seq<ModuleName>,
    named: Seq<ModuleName>,
    unknown: Seq<usize>,
    n: int,
)
    requires
        forall|m: usize|
            #![trigger unknown.contains(m)]
            m < named.len() && (forall|c: int|
                0 <= c < core.len() ==> (#[trigger] core[c])@ != named[m as int].name@) && (forall|
                d: int,
            |
                0 <= d < declared.len() && (#[trigger] declared[d]).module == named[m as int].module
                    ==> declared[d].name@ != named[m as int].name@) ==> unknown.contains(m),
        named.len() <= usize::MAX,
        0 <= n < named.len(),
        forall|c: int| 0 <= c < core.len() ==> (#[trigger] core[c])@ != named[n].name@,
        forall|d: int|
            0 <= d < declared.len() && (#[trigger] declared[d]).module == named[n].module
                ==> declared[d].name@ != named[n].name@,
    ensures
        exists|k: int| 0 <= k < unknown.len() && #[trigger] unknown[k] == n,
{
    // The required clause is triggered on what the report contains.
    assert(unknown.contains(n as usize));
}

/// RG-16. The outcome: nothing reported is clean in every build; anything
/// reported refuses a debug build and leaves a release build with a
/// diagnostic; and no report refuses a release build.
pub proof fn lemma_rg16_outcome(check: ContextCheck, debug_build: bool)
    ensures
        spec_contexts_clean(check) <==> check.declared_twice@.len() == 0
            && check.core_defined@.len() == 0 && check.groups_twice@.len() == 0
            && check.unknown@.len() == 0,
        spec_contexts_clean(check) ==> spec_contexts_outcome(check, debug_build) is Clean,
        !spec_contexts_clean(check) ==> spec_contexts_outcome(check, true) is Refuse,
        !spec_contexts_clean(check) ==> spec_contexts_outcome(check, false) is Diagnostic,
        !(spec_contexts_outcome(check, false) is Refuse),
{
}

/// RG-13 in literal terms: a list of second namings that `check_contexts`'s
/// predicate clauses describe names two entries of one text in each, names
/// every later entry of a text, and is empty exactly when no two entries
/// have one text.
proof fn lemma_twice_in_literal_terms(names: Seq<ModuleName>, twice: Seq<Twice>)
    requires
        forall|k: int| 0 <= k < twice.len() ==> spec_named_twice(names, #[trigger] twice[k]),
        forall|i: int|
            #![trigger spec_first_named(names, i)]
            0 <= i < names.len() && !spec_first_named(names, i) ==> exists|k: int|
                0 <= k < twice.len() && (#[trigger] twice[k]).at == i,
    ensures
        forall|k: int|
            #![trigger twice[k]]
            0 <= k < twice.len() ==> {
                let t = twice[k];
                &&& t.first < t.at < names.len()
                &&& names[t.first as int].name@ == names[t.at as int].name@
            },
        forall|i: int, j: int|
            #![trigger names[i], names[j]]
            0 <= j < i < names.len() && names[j].name@ == names[i].name@ ==> exists|k: int|
                0 <= k < twice.len() && (#[trigger] twice[k]).at == i,
        twice.len() == 0 <==> forall|i: int, j: int|
            #![trigger names[i], names[j]]
            0 <= i < j < names.len() ==> names[i].name@ != names[j].name@,
{
    assert forall|i: int, j: int|
        #![trigger names[i], names[j]]
        0 <= j < i < names.len() && names[j].name@ == names[i].name@ implies exists|k: int|
        0 <= k < twice.len() && (#[trigger] twice[k]).at == i by {
        // Entry `j` comes before entry `i` with its text.
        assert(!spec_first_named(names, i));
    }
    if twice.len() > 0 {
        // The first report names two entries of one text.
        assert(spec_named_twice(names, twice[0]));
    }
}

/// RG-14 in literal terms: a list of declarations of core contexts that
/// `check_contexts`'s predicate clauses describe gives each the text of the
/// core identifier it names, and names every declaration with the text of
/// one of the core's identifiers.
proof fn lemma_core_defined_in_literal_terms(
    core: Seq<String>,
    declared: Seq<ModuleName>,
    found: Seq<CoreDefined>,
)
    requires
        forall|k: int|
            0 <= k < found.len() ==> spec_core_defined(core, declared, #[trigger] found[k]),
        forall|i: int|
            #![trigger declared[i]]
            0 <= i < declared.len() && spec_core_defines(core, declared[i].name@) ==> exists|k: int|

                0 <= k < found.len() && (#[trigger] found[k]).at == i,
    ensures
        forall|k: int|
            #![trigger found[k]]
            0 <= k < found.len() ==> {
                let f = found[k];
                &&& f.at < declared.len()
                &&& f.core < core.len()
                &&& core[f.core as int]@ == declared[f.at as int].name@
            },
        forall|i: int, c: int|
            #![trigger declared[i], core[c]]
            0 <= i < declared.len() && 0 <= c < core.len() && core[c]@ == declared[i].name@
                ==> exists|k: int| 0 <= k < found.len() && (#[trigger] found[k]).at == i,
{
}

/// RG-15 in literal terms: a list of unknown identifiers that
/// `check_contexts`'s predicate clauses describe names identifiers whose
/// text no core identifier and no declaration of their own module has, and
/// names every such identifier.
proof fn lemma_unknown_in_literal_terms(
    core: Seq<String>,
    declared: Seq<ModuleName>,
    named: Seq<ModuleName>,
    unknown: Seq<usize>,
)
    requires
        forall|k: int|
            0 <= k < unknown.len() ==> spec_unknown(
                core,
                declared,
                named,
                (#[trigger] unknown[k]) as int,
            ),
        forall|n: int|
            #![trigger spec_unknown(core, declared, named, n)]
            spec_unknown(core, declared, named, n) ==> exists|k: int|
                0 <= k < unknown.len() && #[trigger] unknown[k] == n,
    ensures
        forall|k: int, c: int|
            #![trigger unknown[k], core[c]]
            0 <= k < unknown.len() && 0 <= c < core.len() ==> unknown[k] < named.len() && core[c]@
                != named[unknown[k] as int].name@,
        forall|k: int, d: int|
            #![trigger unknown[k], declared[d]]
            0 <= k < unknown.len() && 0 <= d < declared.len() && declared[d].module
                == named[unknown[k] as int].module ==> declared[d].name@
                != named[unknown[k] as int].name@,
        forall|n: usize|
            #![trigger unknown.contains(n)]
            n < named.len() && (forall|c: int|
                0 <= c < core.len() ==> (#[trigger] core[c])@ != named[n as int].name@) && (forall|
                d: int,
            |
                0 <= d < declared.len() && (#[trigger] declared[d]).module == named[n as int].module
                    ==> declared[d].name@ != named[n as int].name@) ==> unknown.contains(n),
        named.len() == 0 ==> unknown.len() == 0,
{
    assert forall|n: usize|
        #![trigger unknown.contains(n)]
        n < named.len() && (forall|c: int|
            0 <= c < core.len() ==> (#[trigger] core[c])@ != named[n as int].name@) && (forall|
            d: int,
        |
            0 <= d < declared.len() && (#[trigger] declared[d]).module == named[n as int].module
                ==> declared[d].name@ != named[n as int].name@) implies unknown.contains(n) by {
        // Neither the core nor the identifier's own module defines it, and
        // the predicate clause reports such a place.
        assert(spec_unknown(core, declared, named, n as int));
    }
    if unknown.len() > 0 {
        // A reported identifier is one of the named ones.
        assert(spec_unknown(core, declared, named, unknown[0] as int));
    }
}

} // verus!
