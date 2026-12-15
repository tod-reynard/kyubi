// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Registry duplicates: which registrations of the feature modules are kept
//! when two of them name the same thing.
//!
//! Component 29 of [verification.md](../../../docs/verification.md),
//! properties RG-1 to RG-8 and RG-11, RG-9 and RG-10 in its `declaration`
//! submodule and RG-13 to RG-16 in its `contexts` submodule. At startup
//! `kyubi` collects what every linked
//! module registers: its ID, its event types, its action names, its
//! renderer keys, its slash commands and its default key bindings. Before
//! it freezes the registries it passes them here, in registration order,
//! as [`RegistryKey`]s (D10, D15):
//!
//! - [`check_registry`] keeps the first registration of each key and reports
//!   every later one, with the position of the registration it lost to;
//! - [`outcome`] says what startup does with the report: nothing when it is
//!   empty, a refusal to start in a debug build and whenever two renderers
//!   hold one key, and otherwise a diagnostic and "first registered wins".
//!
//! A key is a kind and a name, and for a default binding its key context
//! too (RG-11). The names are ones kyubi's own code declares: a module ID,
//! an action name, an event type, a renderer key, a command's name, a
//! binding's keystrokes. None is a Matrix identifier of a user, a room or a
//! server.
use vstd::prelude::*;

mod contexts;
mod declaration;

pub use contexts::{
    ContextCheck, ContextOutcome, CoreDefined, ModuleName, Twice, check_contexts, contexts_outcome,
};
pub use declaration::{
    DeclarationFaults, DeclaredClass, DeclaredEgress, DeclaredSwitch, EntryQuery, FlagDefault,
    FlagFields, FlagMerge, FlagRead, Maturity, ModuleDeclaration, RegisteredMerge,
    check_declaration, flag_as_read, sound,
};

verus! {

/// RG-1, RG-11. Whether two registered keys are the same: they name the
/// same kind of thing by the same name, and two default bindings also have
/// the same context. For every other kind the context plays no part.
pub closed spec fn spec_same_key(a: RegistryKey, b: RegistryKey) -> bool {
    a.kind == b.kind && a.name@ == b.name@ && (a.kind is Binding ==> a.context@ == b.context@)
}

/// RG-2. Whether entry `i` is the first registration of its key: no earlier
/// entry has the same key.
pub closed spec fn spec_first(keys: Seq<RegistryKey>, i: int) -> bool {
    0 <= i < keys.len() && forall|j: int| 0 <= j < i ==> !spec_same_key(#[trigger] keys[j], keys[i])
}

/// RG-4. What a reported duplicate says: it names a registration that is
/// not the first of its key, the first registration of that key, which is
/// kept, and what the key names.
pub closed spec fn spec_reported(keys: Seq<RegistryKey>, duplicate: Duplicate) -> bool {
    &&& duplicate.first < duplicate.index < keys.len()
    &&& spec_first(keys, duplicate.first as int)
    &&& spec_same_key(keys[duplicate.first as int], keys[duplicate.index as int])
    &&& duplicate.kind == keys[duplicate.index as int].kind
}

/// RG-5. Whether no key is registered twice.
pub closed spec fn spec_duplicate_free(keys: Seq<RegistryKey>) -> bool {
    forall|i: int, j: int|
        #![trigger keys[i], keys[j]]
        0 <= i < j < keys.len() ==> !spec_same_key(keys[i], keys[j])
}

/// RG-7. Whether a report names a renderer key: two renderers were
/// registered for one key.
pub closed spec fn spec_renderer_clash(duplicates: Seq<Duplicate>) -> bool {
    exists|d: int| 0 <= d < duplicates.len() && (#[trigger] duplicates[d]).kind is Renderer
}

/// RG-6, RG-7. What startup does with a report: nothing when it is empty; a
/// refusal to start in a debug build, and in every build when two renderers
/// hold one key; otherwise a diagnostic, and the first registration wins.
pub closed spec fn spec_outcome(duplicates: Seq<Duplicate>, debug_build: bool) -> RegistryOutcome {
    if duplicates.len() == 0 {
        RegistryOutcome::Clean
    } else if debug_build || spec_renderer_clash(duplicates) {
        RegistryOutcome::Refuse
    } else {
        RegistryOutcome::FirstWins
    }
}

/// The kind of an event type, as a module's table gives it (`EventKind`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    /// A message-like event.
    MessageLike,
    /// A state event.
    State,
    /// Room account data.
    RoomAccountData,
    /// Global account data.
    GlobalAccountData,
    /// A to-device event.
    ToDevice,
    /// An ephemeral event.
    Ephemeral,
}

/// What a renderer key is looked up by.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RendererSlot {
    /// The kind of content the SDK already understands
    /// (`RendererKey::Content`).
    Content,
    /// An event type (`RendererKey::EventType`).
    EventType,
    /// The `msgtype` of an `m.room.message` (`RendererKey::MsgType`).
    MsgType,
}

/// What a registered name names. Names of different kinds never clash.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    /// A module ID.
    Module,
    /// An event type of a kind, under one of its names.
    Event(EventKind),
    /// An action name, `<id>::Name`.
    Action,
    /// A renderer key of a slot.
    Renderer(RendererSlot),
    /// A slash command of the composer, by its name without the slash.
    Command,
    /// A default key binding: keystrokes in a key context.
    Binding,
}

/// One registration: what it names, and the name.
pub struct RegistryKey {
    /// What the name names.
    pub kind: KeyKind,
    /// The name, as kyubi's code declares it. A binding's name is its
    /// keystrokes.
    pub name: String,
    /// The key context of a binding, as its fragment writes the predicate.
    /// It is read for bindings alone; every other registration leaves it
    /// empty.
    pub context: String,
}

/// A registration that lost to an earlier one of the same key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Duplicate {
    /// The position of the registration that is dropped.
    pub index: usize,
    /// The position of the first registration of the same key, which is
    /// kept.
    pub first: usize,
    /// What the key names.
    pub kind: KeyKind,
}

/// The answer of [`check_registry`]: positions in the list it was given.
pub struct RegistryCheck {
    /// The registrations that are kept: the first of each key, in
    /// registration order.
    pub kept: Vec<usize>,
    /// The registrations that are dropped, in registration order.
    pub duplicates: Vec<Duplicate>,
}

/// What startup does with a report.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RegistryOutcome {
    /// No key is registered twice: the registries are frozen as given.
    Clean,
    /// A key is registered twice: a diagnostic is written, and the
    /// registries are frozen from the kept registrations alone.
    FirstWins,
    /// A key is registered twice and kyubi does not start.
    Refuse,
}

/// Whether two strings are the same. It compares their UTF-8 bytes: under
/// `-V check-api-safety` the pinned Verus panics on a call to `String`'s `==`
/// (verification-ledger.md, 2026-11-29, component 19). Copied from `gate.rs`
/// with its proof.
pub(crate) fn same_text(left: &str, right: &str) -> (same: bool)
    ensures
        same == (left@ == right@),
{
    let left_bytes = left.as_bytes();
    let right_bytes = right.as_bytes();
    if left_bytes.len() != right_bytes.len() {
        return false;
    }
    let mut at: usize = 0;
    while at < left_bytes.len()
        invariant
            left_bytes@ == vstd::utf8::encode_utf8(left@),
            right_bytes@ == vstd::utf8::encode_utf8(right@),
            left_bytes@.len() == right_bytes@.len(),
            at <= left_bytes@.len(),
            forall|t: int| 0 <= t < at ==> left_bytes@[t] == right_bytes@[t],
        decreases left_bytes@.len() - at,
    {
        if left_bytes[at] != right_bytes[at] {
            return false;
        }
        at += 1;
    }
    proof {
        // Equal encodings decode to equal strings.
        assert(left_bytes@ =~= right_bytes@);
        vstd::utf8::encode_utf8_decode_utf8(left@);
        vstd::utf8::encode_utf8_decode_utf8(right@);
    }
    true
}

/// Whether two event kinds are the same.
pub(crate) fn same_event_kind(a: EventKind, b: EventKind) -> (same: bool)
    ensures
        same == (a == b),
{
    matches!(
        (a, b),
        (EventKind::MessageLike, EventKind::MessageLike)
            | (EventKind::State, EventKind::State)
            | (EventKind::RoomAccountData, EventKind::RoomAccountData)
            | (EventKind::GlobalAccountData, EventKind::GlobalAccountData)
            | (EventKind::ToDevice, EventKind::ToDevice)
            | (EventKind::Ephemeral, EventKind::Ephemeral)
    )
}

/// Whether two renderer slots are the same.
fn same_slot(a: RendererSlot, b: RendererSlot) -> (same: bool)
    ensures
        same == (a == b),
{
    matches!(
        (a, b),
        (RendererSlot::Content, RendererSlot::Content)
            | (RendererSlot::EventType, RendererSlot::EventType)
            | (RendererSlot::MsgType, RendererSlot::MsgType)
    )
}

/// Whether two key kinds are the same.
fn same_kind(a: KeyKind, b: KeyKind) -> (same: bool)
    ensures
        same == (a == b),
{
    match (a, b) {
        (KeyKind::Module, KeyKind::Module)
        | (KeyKind::Action, KeyKind::Action)
        | (KeyKind::Command, KeyKind::Command)
        | (KeyKind::Binding, KeyKind::Binding) => true,
        (KeyKind::Event(left), KeyKind::Event(right)) => same_event_kind(left, right),
        (KeyKind::Renderer(left), KeyKind::Renderer(right)) => same_slot(left, right),
        _ => false,
    }
}

/// Whether two registered keys are the same (RG-1, RG-11).
fn same_key(a: &RegistryKey, b: &RegistryKey) -> (same: bool)
    ensures
        same == spec_same_key(*a, *b),
{
    same_kind(a.kind, b.kind) && same_text(a.name.as_str(), b.name.as_str()) && (
    !matches!(
        a.kind,
        KeyKind::Binding
    ) || same_text(
        a.context.as_str(),
        b.context.as_str(),
    ))
}

/// The position of the first registration of the key of entry `at` (RG-2).
fn first_of(keys: &[RegistryKey], at: usize) -> (first: usize)
    requires
        at < keys@.len(),
    ensures
        first <= at,
        spec_first(keys@, first as int),
        first == at || spec_same_key(keys@[first as int], keys@[at as int]),
        first == at <==> spec_first(keys@, at as int),
{
    let mut j: usize = 0;
    while j < at
        invariant
            j <= at,
            at < keys@.len(),
            forall|t: int| 0 <= t < j ==> !spec_same_key(#[trigger] keys@[t], keys@[at as int]),
        decreases at - j,
    {
        if same_key(&keys[j], &keys[at]) {
            return j;
        }
        j += 1;
    }
    at
}

/// Finds the keys registered twice in `keys`, which lists every
/// registration in registration order.
///
/// - RG-2: the kept registrations are exactly the first registration of each
///   key, in registration order.
/// - RG-3: no two kept registrations have the same key.
/// - RG-4: every registration that is not kept is reported, once, in
///   registration order, with the first registration of its key, which is
///   kept, and with what the key names; and nothing else is reported.
/// - RG-5: every registration is kept or reported, never both, and nothing
///   is reported exactly when no key is registered twice.
/// - RG-8: the function has no precondition and never panics.
pub fn check_registry(keys: &[RegistryKey]) -> (r: RegistryCheck)
    ensures
// RG-2. Kept: the first registrations, each once, in order.

        forall|k: int| 0 <= k < r.kept@.len() ==> spec_first(keys@, (#[trigger] r.kept@[k]) as int),
        forall|i: int|
            #![trigger spec_first(keys@, i)]
            spec_first(keys@, i) ==> exists|k: int|
                0 <= k < r.kept@.len() && #[trigger] r.kept@[k] == i,
        forall|a: int, b: int|
            #![trigger r.kept@[a], r.kept@[b]]
            0 <= a < b < r.kept@.len() ==> r.kept@[a] < r.kept@[b],
        // RG-3. No two kept registrations have the same key.
        forall|a: int, b: int|
            #![trigger r.kept@[a], r.kept@[b]]
            0 <= a < b < r.kept@.len() ==> !spec_same_key(
                keys@[r.kept@[a] as int],
                keys@[r.kept@[b] as int],
            ),
        // RG-4. Reported: the other registrations, each once, in order, each
        // with the first registration of its key.
        forall|d: int|
            0 <= d < r.duplicates@.len() ==> spec_reported(keys@, #[trigger] r.duplicates@[d]),
        forall|i: int|
            #![trigger spec_first(keys@, i)]
            0 <= i < keys@.len() && !spec_first(keys@, i) ==> exists|d: int|
                0 <= d < r.duplicates@.len() && (#[trigger] r.duplicates@[d]).index == i,
        forall|a: int, b: int|
            #![trigger r.duplicates@[a], r.duplicates@[b]]
            0 <= a < b < r.duplicates@.len() ==> r.duplicates@[a].index < r.duplicates@[b].index,
        // RG-5. Every registration is kept or reported, and a clean report
        // means no key is registered twice.
        r.kept@.len() + r.duplicates@.len() == keys@.len(),
        r.duplicates@.len() == 0 <==> spec_duplicate_free(keys@),
{
    let mut kept: Vec<usize> = Vec::new();
    let mut duplicates: Vec<Duplicate> = Vec::new();
    let mut at: usize = 0;
    while at < keys.len()
        invariant
            at <= keys@.len(),
            kept@.len() + duplicates@.len() == at,
            forall|k: int|
                0 <= k < kept@.len() ==> (#[trigger] kept@[k]) < at && spec_first(
                    keys@,
                    kept@[k] as int,
                ),
            forall|i: int|
                #![trigger spec_first(keys@, i)]
                0 <= i < at && spec_first(keys@, i) ==> exists|k: int|
                    0 <= k < kept@.len() && #[trigger] kept@[k] == i,
            forall|a: int, b: int|
                #![trigger kept@[a], kept@[b]]
                0 <= a < b < kept@.len() ==> kept@[a] < kept@[b],
            forall|d: int|
                0 <= d < duplicates@.len() ==> (#[trigger] duplicates@[d]).index < at
                    && spec_reported(keys@, duplicates@[d]),
            forall|i: int|
                #![trigger spec_first(keys@, i)]
                0 <= i < at && !spec_first(keys@, i) ==> exists|d: int|
                    0 <= d < duplicates@.len() && (#[trigger] duplicates@[d]).index == i,
            forall|a: int, b: int|
                #![trigger duplicates@[a], duplicates@[b]]
                0 <= a < b < duplicates@.len() ==> duplicates@[a].index < duplicates@[b].index,
        decreases keys@.len() - at,
    {
        let first = first_of(keys, at);
        let ghost old_kept = kept@;
        let ghost old_duplicates = duplicates@;
        if first == at {
            kept.push(at);
        } else {
            duplicates.push(Duplicate { index: at, first, kind: keys[at].kind });
        }
        proof {
            if first == at {
                // Every first registration so far is still kept.
                assert forall|i: int|
                    #![trigger spec_first(keys@, i)]
                    0 <= i < at + 1 && spec_first(keys@, i) implies exists|k: int|
                    0 <= k < kept@.len() && #[trigger] kept@[k] == i by {
                    if i < at {
                        let k = choose|k: int|
                            0 <= k < old_kept.len() && #[trigger] old_kept[k] == i;
                        assert(kept@[k] == i);
                    } else {
                        assert(kept@[old_kept.len() as int] == i);
                    }
                }
            } else {
                assert(spec_reported(keys@, duplicates@[old_duplicates.len() as int]));
                // Every other registration so far is still reported.
                assert forall|i: int|
                    #![trigger spec_first(keys@, i)]
                    0 <= i < at + 1 && !spec_first(keys@, i) implies exists|d: int|
                    0 <= d < duplicates@.len() && (#[trigger] duplicates@[d]).index == i by {
                    if i < at {
                        let d = choose|d: int|
                            0 <= d < old_duplicates.len() && (#[trigger] old_duplicates[d]).index
                                == i;
                        assert(duplicates@[d].index == i);
                    } else {
                        assert(duplicates@[old_duplicates.len() as int].index == i);
                    }
                }
            }
        }
        at += 1;
    }
    proof {
        if duplicates@.len() == 0 {
            // Nothing reported: every registration is the first of its key.
            assert forall|i: int, j: int|
                #![trigger keys@[i], keys@[j]]
                0 <= i < j < keys@.len() implies !spec_same_key(keys@[i], keys@[j]) by {
                assert(spec_first(keys@, j));
            }
        } else {
            // A reported registration has the key of an earlier one.
            assert(spec_reported(keys@, duplicates@[0]));
        }
    }
    let ghost kept_list = kept@;
    let r = RegistryCheck { kept, duplicates };
    proof {
        // The answer holds the list the loop built.
        assert forall|i: int| #![trigger spec_first(keys@, i)] spec_first(keys@, i) implies exists|
            k: int,
        |
            0 <= k < r.kept@.len() && #[trigger] r.kept@[k] == i by {
            let k = choose|k: int| 0 <= k < kept_list.len() && #[trigger] kept_list[k] == i;
            assert(r.kept@[k] == i);
        }
    }
    r
}

/// Decides what startup does with a report of duplicates.
///
/// - RG-6: with nothing reported the registries are frozen as given. With
///   something reported, a debug build refuses to start, and a release
///   build writes a diagnostic and keeps the first registration of each
///   key.
/// - RG-7: when two renderers hold one key, every build refuses to start,
///   so that the order modules register in never changes what a row is
///   drawn with.
/// - RG-8: the function has no precondition and never panics.
pub fn outcome(check: &RegistryCheck, debug_build: bool) -> (o: RegistryOutcome)
    ensures
        o == spec_outcome(check.duplicates@, debug_build),
        // RG-6. Clean exactly when nothing is reported.
        o is Clean <==> check.duplicates@.len() == 0,
        debug_build && check.duplicates@.len() > 0 ==> o is Refuse,
        o is FirstWins ==> !debug_build,
        // RG-7. A renderer clash is refused in every build.
        (exists|d: int|
            0 <= d < check.duplicates@.len() && (#[trigger] check.duplicates@[d]).kind is Renderer)
            ==> o is Refuse,
        o is FirstWins ==> forall|d: int|
            0 <= d < check.duplicates@.len() ==> !((
            #[trigger] check.duplicates@[d]).kind is Renderer),
{
    let duplicates = check.duplicates.as_slice();
    let reported = duplicates.len();
    if reported == 0 {
        return RegistryOutcome::Clean;
    }
    if debug_build {
        return RegistryOutcome::Refuse;
    }
    let mut at: usize = 0;
    while at < duplicates.len()
        invariant
            duplicates@ == check.duplicates@,
            at <= duplicates@.len(),
            forall|d: int| 0 <= d < at ==> !((#[trigger] duplicates@[d]).kind is Renderer),
        decreases duplicates@.len() - at,
    {
        if matches!(duplicates[at].kind, KeyKind::Renderer(_)) {
            return RegistryOutcome::Refuse;
        }
        at += 1;
    }
    RegistryOutcome::FirstWins
}

/// RG-1. Keys: two keys are the same exactly when they name the same kind
/// of thing by the same name (and, for two bindings, in the same context,
/// RG-11), so a module ID, an action name, an event type of one kind and a
/// renderer key of one slot never clash with each other. Being the same key
/// is reflexive, symmetric and transitive.
pub proof fn lemma_rg1_same_key(a: RegistryKey, b: RegistryKey, c: RegistryKey)
    ensures
        !(a.kind is Binding) ==> (spec_same_key(a, b) <==> a.kind == b.kind && a.name@ == b.name@),
        spec_same_key(a, b) ==> a.kind == b.kind && a.name@ == b.name@,
        spec_same_key(a, a),
        spec_same_key(a, b) ==> spec_same_key(b, a),
        spec_same_key(a, b) && spec_same_key(b, c) ==> spec_same_key(a, c),
{
}

/// RG-11. Commands and bindings: a slash command is a key by its name, and
/// clashes with no action, module ID, event type or renderer key of that
/// name. Two default bindings are the same key exactly when they have the
/// same keystrokes in the same context, so one keystroke may be bound in two
/// contexts. For every kind but a binding the context plays no part.
pub proof fn lemma_rg11_commands_and_bindings(a: RegistryKey, b: RegistryKey)
    ensures
        a.kind is Command ==> (spec_same_key(a, b) <==> b.kind is Command && a.name@ == b.name@),
        a.kind is Binding ==> (spec_same_key(a, b) <==> b.kind is Binding && a.name@ == b.name@
            && a.context@ == b.context@),
        a.kind is Binding && b.kind is Binding && a.context@ != b.context@ ==> !spec_same_key(a, b),
        !(a.kind is Binding) && a.kind == b.kind && a.name@ == b.name@ ==> spec_same_key(a, b),
{
}

/// RG-2. First registrations: an entry is the first registration of its key
/// exactly when no earlier entry has the same key. Every entry has one first
/// registration of its key, at or before it, and no key has two.
pub proof fn lemma_rg2_one_first_registration(keys: Seq<RegistryKey>, i: int, f: int, g: int)
    requires
        0 <= i < keys.len(),
    ensures
        spec_first(keys, i) <==> forall|j: int|
            0 <= j < i ==> !spec_same_key(#[trigger] keys[j], keys[i]),
        spec_first(keys, 0),
        exists|first: int|
            #![trigger spec_first(keys, first)]
            0 <= first <= i && spec_first(keys, first) && spec_same_key(keys[first], keys[i]),
        spec_first(keys, f) && spec_first(keys, g) && spec_same_key(keys[f], keys[g]) ==> f == g,
{
    let first = lemma_first_exists(keys, i);
    assert(spec_first(keys, first));
}

/// Every entry has a first registration of its key, at or before it (RG-2).
proof fn lemma_first_exists(keys: Seq<RegistryKey>, i: int) -> (first: int)
    requires
        0 <= i < keys.len(),
    ensures
        0 <= first <= i,
        spec_first(keys, first),
        spec_same_key(keys[first], keys[i]),
    decreases i,
{
    if spec_first(keys, i) {
        i
    } else {
        let j = choose|j: int| 0 <= j < i && spec_same_key(#[trigger] keys[j], keys[i]);
        lemma_first_exists(keys, j)
    }
}

/// RG-5. A list is free of duplicates exactly when every entry is the first
/// registration of its key.
pub proof fn lemma_rg5_duplicate_free_is_all_first(keys: Seq<RegistryKey>)
    ensures
        spec_duplicate_free(keys) <==> forall|i: int|
            #![trigger spec_first(keys, i)]
            0 <= i < keys.len() ==> spec_first(keys, i),
        spec_duplicate_free(keys) <==> forall|i: int, j: int|
            #![trigger keys[i], keys[j]]
            0 <= i < j < keys.len() ==> !spec_same_key(keys[i], keys[j]),
{
    if spec_duplicate_free(keys) {
        assert forall|i: int|
            #![trigger spec_first(keys, i)]
            0 <= i < keys.len() implies spec_first(keys, i) by {
            assert forall|j: int| 0 <= j < i implies !spec_same_key(
                #[trigger] keys[j],
                keys[i],
            ) by {
                assert(!spec_same_key(keys[j], keys[i]));
            }
        }
    }
    if forall|i: int| #![trigger spec_first(keys, i)] 0 <= i < keys.len() ==> spec_first(keys, i) {
        assert forall|i: int, j: int|
            #![trigger keys[i], keys[j]]
            0 <= i < j < keys.len() implies !spec_same_key(keys[i], keys[j]) by {
            assert(spec_first(keys, j));
        }
    }
}

/// RG-4. What a report says of a duplicate: it lost to an earlier
/// registration of the same key, that one is the first of its key, and the
/// duplicate itself is not.
pub proof fn lemma_rg4_reported(keys: Seq<RegistryKey>, duplicate: Duplicate)
    requires
        spec_reported(keys, duplicate),
    ensures
        duplicate.first < duplicate.index < keys.len(),
        spec_first(keys, duplicate.first as int),
        !spec_first(keys, duplicate.index as int),
        spec_same_key(keys[duplicate.first as int], keys[duplicate.index as int]),
        duplicate.kind == keys[duplicate.index as int].kind,
        duplicate.kind == keys[duplicate.first as int].kind,
{
}

/// RG-6, RG-7. The outcome: clean exactly when nothing is reported; a
/// refusal in a debug build that has a report, and in every build when a
/// renderer key is reported; otherwise first registered wins.
pub proof fn lemma_rg6_outcome(duplicates: Seq<Duplicate>, debug_build: bool)
    ensures
        spec_outcome(duplicates, debug_build) is Clean <==> duplicates.len() == 0,
        spec_outcome(duplicates, debug_build) is Refuse <==> duplicates.len() > 0 && (debug_build
            || spec_renderer_clash(duplicates)),
        spec_outcome(duplicates, debug_build) is FirstWins <==> duplicates.len() > 0 && !debug_build
            && !spec_renderer_clash(duplicates),
        spec_renderer_clash(duplicates) <==> exists|d: int|
            0 <= d < duplicates.len() && (#[trigger] duplicates[d]).kind is Renderer,
        spec_renderer_clash(duplicates) ==> spec_outcome(duplicates, debug_build) is Refuse,
{
}

} // verus!
