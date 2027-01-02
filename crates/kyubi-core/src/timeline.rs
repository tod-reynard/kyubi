// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The timeline filter: which events the feature modules and the generic
//! fallback admit to a timeline, beside what the SDK shows anyway.
//!
//! Component 30 of [verification.md](../../../docs/verification.md),
//! properties EF-1 to EF-12. kyubi gives matrix-sdk-ui a filter of three
//! terms
//! ([features-and-mscs.md](../../../docs/features-and-mscs.md#timeline-filter-composition)).
//! The first is the SDK's own `default_event_filter`, a library call the
//! shell makes. The other two are decided here, over plain data (D15):
//!
//! - term 2, the active claims: an event whose type a module active for the
//!   timeline's (account, room) declares as an item is admitted;
//! - term 3, the fallback: any other message-like event is admitted, to be
//!   drawn by the generic fallback, unless its type is on the deny list.
//!
//! The deny list is the fixed table of protocol types below
//! ([`protocol_denied`]) and every type a compiled module declares as an
//! aggregation, whether or not the module is active.
//!
//! The shell flattens the modules' event-type tables into one list of
//! [`EventTypeEntry`], one entry for each name of each type, in registration
//! order. [`claim_set`] reads it once for a timeline, with which modules are
//! active there, and [`admits`] answers for each event from the claim set.
//! Where a type is declared as an item or an aggregation twice, its first
//! registration decides, as the registry check keeps it (RG-2). An entry a
//! module only reads (`EventRole::Hidden`) is not a registration, as the
//! registry check never sees one: it claims nothing, denies nothing, and
//! does not decide the role of a type another entry declares (EF-1, finding
//! G-1 of the 2026-12-16 audit). When the gates of an open timeline's
//! context are resolved anew, [`rebuild_due`] says whether the timeline is
//! built again: only when the two terms would answer differently (EF-11).
//!
//! Beside the filter, the module says what a batch of the list's diffs did:
//! [`refills_first_screen`] whether it replaced the list (EF-10), and
//! [`asks_for_first_screen`] whether the account then asks for a page, since
//! too few rows are left (EF-12).
//!
//! Event types here are type strings, some of them from the wire. None is
//! written to a log.
use crate::registry::{EventKind, same_event_kind, same_text};
use vstd::prelude::*;

verus! {

/// EF-1. Whether a table entry declares the type `name` of kind `kind`.
pub closed spec fn spec_declares(entry: EventTypeEntry, kind: EventKind, name: Seq<char>) -> bool {
    entry.kind == kind && entry.name@ == name
}

/// EF-1. Whether a table entry registers the type `name` of kind `kind`: it
/// declares the type as an item or an aggregation. An entry the module only
/// reads (`Hidden`) registers nothing, since the registry check is never
/// given one (features-and-mscs.md, "two modules may read the same state").
pub closed spec fn spec_registers(entry: EventTypeEntry, kind: EventKind, name: Seq<char>) -> bool {
    spec_declares(entry, kind, name) && !(entry.role is Hidden)
}

/// EF-1. Whether entry `i` is the first registration of the type `name` of
/// kind `kind`: it registers the type and no earlier entry does. `Hidden`
/// entries, before it or after it, play no part.
pub closed spec fn spec_first_registration(
    table: Seq<EventTypeEntry>,
    i: int,
    kind: EventKind,
    name: Seq<char>,
) -> bool {
    &&& 0 <= i < table.len()
    &&& spec_registers(table[i], kind, name)
    &&& forall|j: int| 0 <= j < i ==> !spec_registers(#[trigger] table[j], kind, name)
}

/// EF-2. Whether a module is active for the timeline's context: the list of
/// resolved gates says so. A module the list does not reach is not active.
pub closed spec fn spec_module_active(active: Seq<bool>, module: usize) -> bool {
    module < active.len() && active[module as int]
}

/// EF-2. Term 2, the active claims: the first registration of the type
/// declares it as an item, and its module is active. A `Hidden` entry is no
/// registration, so it neither claims a type nor stops another module's
/// item from claiming it.
pub closed spec fn spec_claimed(
    table: Seq<EventTypeEntry>,
    active: Seq<bool>,
    kind: EventKind,
    name: Seq<char>,
) -> bool {
    exists|i: int|
        #![trigger spec_first_registration(table, i, kind, name)]
        spec_first_registration(table, i, kind, name) && table[i].role is Item
            && spec_module_active(active, table[i].module)
}

/// EF-3. The protocol deny table: the message-like types ruma knows that
/// are protocol traffic and that the SDK neither shows nor aggregates. They
/// are the steps of a verification after its request, the signalling of a
/// legacy call after its invite, the deprecated call notification, the
/// extensible encrypted event and the stable poll responses and ends.
pub closed spec fn spec_protocol_denied(name: Seq<char>) -> bool {
    ||| name == "m.key.verification.ready"@
    ||| name == "m.key.verification.start"@
    ||| name == "m.key.verification.cancel"@
    ||| name == "m.key.verification.accept"@
    ||| name == "m.key.verification.key"@
    ||| name == "m.key.verification.mac"@
    ||| name == "m.key.verification.done"@
    ||| name == "m.call.answer"@
    ||| name == "m.call.hangup"@
    ||| name == "m.call.candidates"@
    ||| name == "m.call.negotiate"@
    ||| name == "m.call.reject"@
    ||| name == "m.call.select_answer"@
    ||| name == "m.call.sdp_stream_metadata_changed"@
    ||| name == "org.matrix.call.sdp_stream_metadata_changed"@
    ||| name == "m.call.notify"@
    ||| name == "org.matrix.msc4075.call.notify"@
    ||| name == "m.encrypted"@
    ||| name == "org.matrix.msc1767.encrypted"@
    ||| name == "m.poll.response"@
    ||| name == "m.poll.end"@
}

/// EF-3. Whether a compiled module declares a message-like type as an
/// aggregation: its first registration says so. Which modules are active
/// plays no part, and a `Hidden` entry of the same type, before or after
/// it, changes nothing.
pub closed spec fn spec_module_denied(table: Seq<EventTypeEntry>, name: Seq<char>) -> bool {
    exists|i: int|
        #![trigger spec_first_registration(table, i, EventKind::MessageLike, name)]
        spec_first_registration(table, i, EventKind::MessageLike, name)
            && table[i].role is Aggregation
}

/// EF-3. The deny list: the protocol table and the modules' aggregations.
pub closed spec fn spec_denied(table: Seq<EventTypeEntry>, name: Seq<char>) -> bool {
    spec_protocol_denied(name) || spec_module_denied(table, name)
}

/// EF-4. Terms 2 and 3 of the filter: an event is admitted when an active
/// module claims its type, and otherwise when it is message-like and its
/// type is not on the deny list.
pub closed spec fn spec_admits(
    table: Seq<EventTypeEntry>,
    active: Seq<bool>,
    kind: EventKind,
    name: Seq<char>,
) -> bool {
    spec_claimed(table, active, kind, name) || (kind is MessageLike && !spec_denied(table, name))
}

/// Whether a list of types holds the type `name` of kind `kind`.
spec fn spec_holds_item(items: Seq<TypeKey>, kind: EventKind, name: Seq<char>) -> bool {
    exists|k: int|
        0 <= k < items.len() && (#[trigger] items[k]).kind == kind && items[k].name@ == name
}

/// Whether a list of names holds `name`.
spec fn spec_holds_name(names: Seq<String>, name: Seq<char>) -> bool {
    exists|k: int| 0 <= k < names.len() && (#[trigger] names[k])@ == name
}

/// The role of an event type in a module's table (`EventRole`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EventRole {
    /// The event becomes its own timeline item and needs a renderer.
    Item,
    /// The event relates to another and is never an item.
    Aggregation,
    /// The module reads the event and it is not rendered.
    Hidden,
}

/// One name of one event type that a compiled module declares. A type with
/// a stable name and unstable ones has an entry for each.
pub struct EventTypeEntry {
    /// The type's kind.
    pub kind: EventKind,
    /// The name: a stable or an unstable type string.
    pub name: String,
    /// The type's role.
    pub role: EventRole,
    /// The declaring module, as its position in the list of resolved gates
    /// that [`claim_set`] is given.
    pub module: usize,
}

/// The facts of an event that the filter reads: its kind and its type.
pub struct EventFacts {
    /// Whether the event is message-like or a state event.
    pub kind: EventKind,
    /// The event's type string.
    pub event_type: String,
}

/// A type by kind and name.
struct TypeKey {
    /// The type's kind.
    kind: EventKind,
    /// The type's name.
    name: String,
}

/// The claim set of one timeline: the item types of the modules active for
/// its (account, room), and the types the compiled modules declare as
/// aggregations. Its fields are private: the only way to one is
/// [`claim_set`].
pub struct ClaimSet {
    /// The claimed item types.
    items: Vec<TypeKey>,
    /// The message-like types declared as aggregations.
    aggregations: Vec<String>,
}

impl ClaimSet {
    /// EF-2. Whether the set holds a type as a claimed item.
    pub closed spec fn claims(&self, kind: EventKind, name: Seq<char>) -> bool {
        spec_holds_item(self.items@, kind, name)
    }

    /// EF-3. Whether the set holds a type as a module's aggregation.
    pub closed spec fn denies(&self, name: Seq<char>) -> bool {
        spec_holds_name(self.aggregations@, name)
    }

    /// EF-2, EF-3. Whether the set is the claim set of a table and a list of
    /// resolved gates: it holds as items exactly the types term 2 claims,
    /// and as aggregations exactly the types the modules deny.
    pub closed spec fn built_from(&self, table: Seq<EventTypeEntry>, active: Seq<bool>) -> bool {
        &&& forall|kind: EventKind, name: Seq<char>|
            #![trigger self.claims(kind, name)]
            #![trigger spec_claimed(table, active, kind, name)]
            self.claims(kind, name) <==> spec_claimed(table, active, kind, name)
        &&& forall|name: Seq<char>|
            #![trigger self.denies(name)]
            #![trigger spec_module_denied(table, name)]
            self.denies(name) <==> spec_module_denied(table, name)
    }

    /// EF-4. What [`admits`] answers from a claim set: a claimed item, or a
    /// message-like event whose type neither the protocol table nor the set
    /// denies.
    pub closed spec fn admits(&self, kind: EventKind, name: Seq<char>) -> bool {
        self.claims(kind, name) || (kind is MessageLike && !spec_protocol_denied(name)
            && !self.denies(name))
    }
}

/// Whether a type is on the protocol deny table (EF-3).
///
/// The table is fixed: the message-like types of ruma-events 0.36.0 that
/// are protocol traffic and that matrix-sdk-ui 0.20 neither shows nor
/// aggregates, under every name ruma knows them by. A test in
/// `kyubi-matrix` pins it against ruma's list of message-like types. The
/// function has no precondition and never panics.
pub fn protocol_denied(name: &str) -> (denied: bool)
    ensures
        denied == spec_protocol_denied(name@),
{
    same_text(name, "m.key.verification.ready") || same_text(name, "m.key.verification.start")
        || same_text(name, "m.key.verification.cancel") || same_text(
        name,
        "m.key.verification.accept",
    ) || same_text(name, "m.key.verification.key") || same_text(name, "m.key.verification.mac")
        || same_text(name, "m.key.verification.done") || same_text(name, "m.call.answer")
        || same_text(name, "m.call.hangup") || same_text(name, "m.call.candidates") || same_text(
        name,
        "m.call.negotiate",
    ) || same_text(name, "m.call.reject") || same_text(name, "m.call.select_answer") || same_text(
        name,
        "m.call.sdp_stream_metadata_changed",
    ) || same_text(name, "org.matrix.call.sdp_stream_metadata_changed") || same_text(
        name,
        "m.call.notify",
    ) || same_text(name, "org.matrix.msc4075.call.notify") || same_text(name, "m.encrypted")
        || same_text(name, "org.matrix.msc1767.encrypted") || same_text(name, "m.poll.response")
        || same_text(name, "m.poll.end")
}

/// The protocol deny table as a list, for the test that pins it against
/// ruma's message-like types (EF-3): a type is on the table exactly when the
/// list holds it. The function has no precondition and never panics.
#[expect(clippy::vec_init_then_push, reason = "Verus's API-safety check rejects `vec!`")]
pub fn protocol_deny_list() -> (list: Vec<&'static str>)
    ensures
        forall|name: Seq<char>|
            #![trigger spec_protocol_denied(name)]
            spec_protocol_denied(name) <==> exists|i: int|
                0 <= i < list@.len() && (#[trigger] list@[i])@ == name,
{
    let mut list: Vec<&'static str> = Vec::new();
    list.push("m.key.verification.ready");
    list.push("m.key.verification.start");
    list.push("m.key.verification.cancel");
    list.push("m.key.verification.accept");
    list.push("m.key.verification.key");
    list.push("m.key.verification.mac");
    list.push("m.key.verification.done");
    list.push("m.call.answer");
    list.push("m.call.hangup");
    list.push("m.call.candidates");
    list.push("m.call.negotiate");
    list.push("m.call.reject");
    list.push("m.call.select_answer");
    list.push("m.call.sdp_stream_metadata_changed");
    list.push("org.matrix.call.sdp_stream_metadata_changed");
    list.push("m.call.notify");
    list.push("org.matrix.msc4075.call.notify");
    list.push("m.encrypted");
    list.push("org.matrix.msc1767.encrypted");
    list.push("m.poll.response");
    list.push("m.poll.end");
    proof {
        // The list, entry by entry.
        assert(list@.len() == 21);
        assert(list@[0]@ == "m.key.verification.ready"@);
        assert(list@[1]@ == "m.key.verification.start"@);
        assert(list@[2]@ == "m.key.verification.cancel"@);
        assert(list@[3]@ == "m.key.verification.accept"@);
        assert(list@[4]@ == "m.key.verification.key"@);
        assert(list@[5]@ == "m.key.verification.mac"@);
        assert(list@[6]@ == "m.key.verification.done"@);
        assert(list@[7]@ == "m.call.answer"@);
        assert(list@[8]@ == "m.call.hangup"@);
        assert(list@[9]@ == "m.call.candidates"@);
        assert(list@[10]@ == "m.call.negotiate"@);
        assert(list@[11]@ == "m.call.reject"@);
        assert(list@[12]@ == "m.call.select_answer"@);
        assert(list@[13]@ == "m.call.sdp_stream_metadata_changed"@);
        assert(list@[14]@ == "org.matrix.call.sdp_stream_metadata_changed"@);
        assert(list@[15]@ == "m.call.notify"@);
        assert(list@[16]@ == "org.matrix.msc4075.call.notify"@);
        assert(list@[17]@ == "m.encrypted"@);
        assert(list@[18]@ == "org.matrix.msc1767.encrypted"@);
        assert(list@[19]@ == "m.poll.response"@);
        assert(list@[20]@ == "m.poll.end"@);
        assert forall|name: Seq<char>|
            #![trigger spec_protocol_denied(name)]
            spec_protocol_denied(name) <==> exists|i: int|
                0 <= i < list@.len() && (#[trigger] list@[i])@ == name by {
            if spec_protocol_denied(name) {
                if name == "m.key.verification.ready"@ {
                    assert(list@[0]@ == name);
                } else if name == "m.key.verification.start"@ {
                    assert(list@[1]@ == name);
                } else if name == "m.key.verification.cancel"@ {
                    assert(list@[2]@ == name);
                } else if name == "m.key.verification.accept"@ {
                    assert(list@[3]@ == name);
                } else if name == "m.key.verification.key"@ {
                    assert(list@[4]@ == name);
                } else if name == "m.key.verification.mac"@ {
                    assert(list@[5]@ == name);
                } else if name == "m.key.verification.done"@ {
                    assert(list@[6]@ == name);
                } else if name == "m.call.answer"@ {
                    assert(list@[7]@ == name);
                } else if name == "m.call.hangup"@ {
                    assert(list@[8]@ == name);
                } else if name == "m.call.candidates"@ {
                    assert(list@[9]@ == name);
                } else if name == "m.call.negotiate"@ {
                    assert(list@[10]@ == name);
                } else if name == "m.call.reject"@ {
                    assert(list@[11]@ == name);
                } else if name == "m.call.select_answer"@ {
                    assert(list@[12]@ == name);
                } else if name == "m.call.sdp_stream_metadata_changed"@ {
                    assert(list@[13]@ == name);
                } else if name == "org.matrix.call.sdp_stream_metadata_changed"@ {
                    assert(list@[14]@ == name);
                } else if name == "m.call.notify"@ {
                    assert(list@[15]@ == name);
                } else if name == "org.matrix.msc4075.call.notify"@ {
                    assert(list@[16]@ == name);
                } else if name == "m.encrypted"@ {
                    assert(list@[17]@ == name);
                } else if name == "org.matrix.msc1767.encrypted"@ {
                    assert(list@[18]@ == name);
                } else if name == "m.poll.response"@ {
                    assert(list@[19]@ == name);
                } else if name == "m.poll.end"@ {
                    assert(list@[20]@ == name);
                }
            }
        }
    }
    list
}

/// Term 2 over the first `n` entries of the table (EF-2).
spec fn spec_claimed_upto(
    table: Seq<EventTypeEntry>,
    active: Seq<bool>,
    kind: EventKind,
    name: Seq<char>,
    n: int,
) -> bool {
    exists|i: int|
        #![trigger spec_first_registration(table, i, kind, name)]
        0 <= i < n && spec_first_registration(table, i, kind, name) && table[i].role is Item
            && spec_module_active(active, table[i].module)
}

/// The modules' aggregations over the first `n` entries of the table (EF-3).
spec fn spec_module_denied_upto(table: Seq<EventTypeEntry>, name: Seq<char>, n: int) -> bool {
    exists|i: int|
        #![trigger spec_first_registration(table, i, EventKind::MessageLike, name)]
        0 <= i < n && spec_first_registration(table, i, EventKind::MessageLike, name)
            && table[i].role is Aggregation
}

/// A list of types with one more holds what it held, and the new type.
proof fn lemma_holds_item_push(items: Seq<TypeKey>, key: TypeKey, kind: EventKind, name: Seq<char>)
    ensures
        spec_holds_item(items.push(key), kind, name) <==> spec_holds_item(items, kind, name) || (
        key.kind == kind && key.name@ == name),
{
    let grown = items.push(key);
    if spec_holds_item(items, kind, name) {
        let k = choose|k: int|
            0 <= k < items.len() && (#[trigger] items[k]).kind == kind && items[k].name@ == name;
        assert(grown[k] == items[k]);
    }
    if key.kind == kind && key.name@ == name {
        assert(grown[items.len() as int] == key);
    }
    if spec_holds_item(grown, kind, name) {
        let k = choose|k: int|
            0 <= k < grown.len() && (#[trigger] grown[k]).kind == kind && grown[k].name@ == name;
        if k < items.len() {
            assert(items[k] == grown[k]);
        }
    }
}

/// A list of names with one more holds what it held, and the new name.
proof fn lemma_holds_name_push(names: Seq<String>, added: String, name: Seq<char>)
    ensures
        spec_holds_name(names.push(added), name) <==> spec_holds_name(names, name) || added@
            == name,
{
    let grown = names.push(added);
    if spec_holds_name(names, name) {
        let k = choose|k: int| 0 <= k < names.len() && (#[trigger] names[k])@ == name;
        assert(grown[k] == names[k]);
    }
    if added@ == name {
        assert(grown[names.len() as int] == added);
    }
    if spec_holds_name(grown, name) {
        let k = choose|k: int| 0 <= k < grown.len() && (#[trigger] grown[k])@ == name;
        if k < names.len() {
            assert(names[k] == grown[k]);
        }
    }
}

/// What one more entry adds to term 2 and to the modules' aggregations: the
/// entry's own type, when it is its first registration.
proof fn lemma_upto_step(
    table: Seq<EventTypeEntry>,
    active: Seq<bool>,
    kind: EventKind,
    name: Seq<char>,
    n: int,
)
    requires
        0 <= n < table.len(),
    ensures
        spec_claimed_upto(table, active, kind, name, n + 1) <==> spec_claimed_upto(
            table,
            active,
            kind,
            name,
            n,
        ) || (spec_first_registration(table, n, kind, name) && table[n].role is Item
            && spec_module_active(active, table[n].module)),
        spec_module_denied_upto(table, name, n + 1) <==> spec_module_denied_upto(table, name, n)
            || (spec_first_registration(table, n, EventKind::MessageLike, name)
            && table[n].role is Aggregation),
        spec_first_registration(table, n, kind, name) ==> kind == table[n].kind && name
            == table[n].name@,
{
}

/// Whether a module is active for the timeline's context (EF-2).
fn module_active(active: &[bool], module: usize) -> (is_active: bool)
    ensures
        is_active == spec_module_active(active@, module),
{
    module < active.len() && active[module]
}

/// Whether entry `at` registers the type `name` of kind `kind` (EF-1): it
/// declares the type, and not as one its module only reads.
fn registers_at(table: &[EventTypeEntry], at: usize, kind: EventKind, name: &str) -> (registers:
    bool)
    requires
        at < table@.len(),
    ensures
        registers == spec_registers(table@[at as int], kind, name@),
{
    let entry = &table[at];
    !matches!(entry.role, EventRole::Hidden) && same_event_kind(entry.kind, kind) && same_text(
        entry.name.as_str(),
        name,
    )
}

/// Whether entry `at` is the first registration of its own type (EF-1): it
/// is not `Hidden`, and no earlier entry registers its type.
fn first_registration(table: &[EventTypeEntry], at: usize) -> (first: bool)
    requires
        at < table@.len(),
    ensures
        first == spec_first_registration(
            table@,
            at as int,
            table@[at as int].kind,
            table@[at as int].name@,
        ),
{
    let entry = &table[at];
    if matches!(entry.role, EventRole::Hidden) {
        return false;
    }
    for j in it: 0..at
        invariant
            at < table@.len(),
            *entry == table@[at as int],
            forall|t: int|
                0 <= t < it.index() ==> !spec_registers(
                    #[trigger] table@[t],
                    entry.kind,
                    entry.name@,
                ),
    {
        if registers_at(table, j, entry.kind, entry.name.as_str()) {
            return false;
        }
    }
    true
}

/// Computes the claim set of a timeline from the modules' event-type
/// entries, in registration order, and the resolved gates of the timeline's
/// (account, room): `active[m]` says whether module `m` is active there.
///
/// - EF-1: where a type is declared as an item or an aggregation more than
///   once, its first registration decides its role and its module. An entry
///   a module only reads (`Hidden`) is no registration: it claims nothing,
///   denies nothing, and does not decide the role of a type another entry
///   declares, before it or after it.
/// - EF-2: the set claims exactly the types whose first registration is an
///   item of an active module. A module the gates do not list is not active.
/// - EF-3: the set denies exactly the message-like types whose first
///   registration is an aggregation, whether or not its module is active.
/// - EF-9: the function has no precondition and never panics.
pub fn claim_set(table: &[EventTypeEntry], active: &[bool]) -> (claims: ClaimSet)
    ensures
        claims.built_from(table@, active@),
        // EF-2. The claimed items.
        forall|kind: EventKind, name: Seq<char>|
            #![trigger claims.claims(kind, name)]
            claims.claims(kind, name) <==> spec_claimed(table@, active@, kind, name),
        // EF-3. The modules' aggregations.
        forall|name: Seq<char>|
            #![trigger claims.denies(name)]
            claims.denies(name) <==> spec_module_denied(table@, name),
{
    let mut items: Vec<TypeKey> = Vec::new();
    let mut aggregations: Vec<String> = Vec::new();
    for at in it: 0..table.len()
        invariant
            forall|kind: EventKind, name: Seq<char>|
                #![trigger spec_holds_item(items@, kind, name)]
                spec_holds_item(items@, kind, name) <==> spec_claimed_upto(
                    table@,
                    active@,
                    kind,
                    name,
                    it.index(),
                ),
            forall|name: Seq<char>|
                #![trigger spec_holds_name(aggregations@, name)]
                spec_holds_name(aggregations@, name) <==> spec_module_denied_upto(
                    table@,
                    name,
                    it.index(),
                ),
    {
        let entry = &table[at];
        let first = first_registration(table, at);
        let claims_it = first && matches!(entry.role, EventRole::Item) && module_active(
            active,
            entry.module,
        );
        let denies_it = first && matches!(entry.role, EventRole::Aggregation)
            && matches!(entry.kind, EventKind::MessageLike);
        proof {
            // What the sets hold if this entry adds nothing to them.
            let n = at as int;
            assert forall|kind: EventKind, name: Seq<char>|
                #![trigger spec_holds_item(items@, kind, name)]
                !claims_it ==> (spec_holds_item(items@, kind, name) <==> spec_claimed_upto(
                    table@,
                    active@,
                    kind,
                    name,
                    n + 1,
                )) by {
                lemma_upto_step(table@, active@, kind, name, n);
            }
            assert forall|name: Seq<char>|
                #![trigger spec_holds_name(aggregations@, name)]
                !denies_it ==> (spec_holds_name(aggregations@, name) <==> spec_module_denied_upto(
                    table@,
                    name,
                    n + 1,
                )) by {
                lemma_upto_step(table@, active@, EventKind::MessageLike, name, n);
            }
        }
        if claims_it {
            let key = TypeKey { kind: entry.kind, name: entry.name.as_str().to_owned() };
            proof {
                let n = at as int;
                assert forall|kind: EventKind, name: Seq<char>|
                    #![trigger spec_holds_item(items@.push(key), kind, name)]
                    spec_holds_item(items@.push(key), kind, name) <==> spec_claimed_upto(
                        table@,
                        active@,
                        kind,
                        name,
                        n + 1,
                    ) by {
                    lemma_upto_step(table@, active@, kind, name, n);
                    lemma_holds_item_push(items@, key, kind, name);
                }
            }
            items.push(key);
        }
        if denies_it {
            let added = entry.name.as_str().to_owned();
            proof {
                let n = at as int;
                assert forall|name: Seq<char>|
                    #![trigger spec_holds_name(aggregations@.push(added), name)]
                    spec_holds_name(aggregations@.push(added), name) <==> spec_module_denied_upto(
                        table@,
                        name,
                        n + 1,
                    ) by {
                    lemma_upto_step(table@, active@, EventKind::MessageLike, name, n);
                    lemma_holds_name_push(aggregations@, added, name);
                }
            }
            aggregations.push(added);
        }
    }
    let claims = ClaimSet { items, aggregations };
    proof {
        // Over the whole table the two are term 2 and the modules' deny list.
        assert forall|kind: EventKind, name: Seq<char>|
            #![trigger claims.claims(kind, name)]
            #![trigger spec_claimed(table@, active@, kind, name)]
            claims.claims(kind, name) <==> spec_claimed(table@, active@, kind, name) by {
            assert(spec_holds_item(claims.items@, kind, name) <==> spec_claimed_upto(
                table@,
                active@,
                kind,
                name,
                table@.len() as int,
            ));
        }
        assert forall|name: Seq<char>|
            #![trigger claims.denies(name)]
            #![trigger spec_module_denied(table@, name)]
            claims.denies(name) <==> spec_module_denied(table@, name) by {
            assert(spec_holds_name(claims.aggregations@, name) <==> spec_module_denied_upto(
                table@,
                name,
                table@.len() as int,
            ));
        }
    }
    claims
}

/// Whether the set holds a type as a claimed item (EF-2).
fn holds_item(claims: &ClaimSet, kind: EventKind, name: &str) -> (holds: bool)
    ensures
        holds == claims.claims(kind, name@),
{
    let items = claims.items.as_slice();
    let mut at: usize = 0;
    while at < items.len()
        invariant
            items@ == claims.items@,
            at <= items@.len(),
            forall|k: int|
                0 <= k < at ==> !((#[trigger] items@[k]).kind == kind && items@[k].name@ == name@),
        decreases items@.len() - at,
    {
        if same_event_kind(items[at].kind, kind) && same_text(items[at].name.as_str(), name) {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether the set holds a type as a module's aggregation (EF-3).
fn holds_aggregation(claims: &ClaimSet, name: &str) -> (holds: bool)
    ensures
        holds == claims.denies(name@),
{
    let aggregations = claims.aggregations.as_slice();
    let mut at: usize = 0;
    while at < aggregations.len()
        invariant
            aggregations@ == claims.aggregations@,
            at <= aggregations@.len(),
            forall|k: int| 0 <= k < at ==> !((#[trigger] aggregations@[k])@ == name@),
        decreases aggregations@.len() - at,
    {
        if same_text(aggregations[at].as_str(), name) {
            return true;
        }
        at += 1;
    }
    false
}

/// Decides terms 2 and 3 of the timeline filter for one event: whether the
/// modules or the generic fallback admit it. The shell's filter closure
/// answers `default_event_filter(..) || admits(..)`.
///
/// - EF-4: an event is admitted exactly when an active module claims its
///   type as an item, or it is message-like and its type is on neither the
///   protocol deny table nor the modules' list of aggregations.
/// - EF-5: the claim is tested first, as the closure is written: a type an
///   active module claims is admitted even when the deny table lists it.
/// - EF-6: an event that is not message-like is admitted only by a claim.
/// - EF-7: a message-like type no module registers (no entry names it, or
///   only `Hidden` entries do), and one whose item's module is inactive, is
///   admitted unless the deny list holds it, and a type a compiled module
///   registers as an aggregation is never admitted.
/// - EF-9: the function has no precondition, never panics, and its answer
///   depends only on the event's kind and type and the claim set.
pub fn admits(facts: &EventFacts, claims: &ClaimSet) -> (admitted: bool)
    ensures
        admitted == claims.admits(facts.kind, facts.event_type@),
        // EF-4. For the claim set of a table, the answer is the table's.
        forall|table: Seq<EventTypeEntry>, active: Seq<bool>|
            #![trigger claims.built_from(table, active)]
            claims.built_from(table, active) ==> admitted == spec_admits(
                table,
                active,
                facts.kind,
                facts.event_type@,
            ),
        // EF-5. A claim admits, whatever the deny list says.
        claims.claims(facts.kind, facts.event_type@) ==> admitted,
        // EF-6. Only a claim admits an event that is not message-like.
        !(facts.kind is MessageLike) ==> (admitted <==> claims.claims(
            facts.kind,
            facts.event_type@,
        )),
        // EF-3, EF-7. Without a claim, the deny list keeps an event out.
        !claims.claims(facts.kind, facts.event_type@) && (spec_protocol_denied(facts.event_type@)
            || claims.denies(facts.event_type@)) ==> !admitted,
        // EF-7. The fallback: any other message-like event is admitted.
        facts.kind is MessageLike && !spec_protocol_denied(facts.event_type@) && !claims.denies(
            facts.event_type@,
        ) ==> admitted,
{
    let name = facts.event_type.as_str();
    if holds_item(claims, facts.kind, name) {
        return true;
    }
    if !matches!(facts.kind, EventKind::MessageLike) {
        return false;
    }
    !protocol_denied(name) && !holds_aggregation(claims, name)
}

/// EF-1. First registered wins: a type has at most one first registration,
/// the first entry that declares it as an item or an aggregation, so its
/// role and its module are those of that entry, whatever later entries say.
/// An entry a module only reads (`Hidden`) is never one.
pub proof fn lemma_ef1_first_registration_decides(
    table: Seq<EventTypeEntry>,
    i: int,
    j: int,
    kind: EventKind,
    name: Seq<char>,
)
    ensures
        spec_first_registration(table, i, kind, name) <==> 0 <= i < table.len() && table[i].kind
            == kind && table[i].name@ == name && !(table[i].role is Hidden) && forall|t: int|
            0 <= t < i ==> !((#[trigger] table[t]).kind == kind && table[t].name@ == name && !(
            table[t].role is Hidden)),
        spec_first_registration(table, i, kind, name) && spec_first_registration(
            table,
            j,
            kind,
            name,
        ) ==> i == j,
        0 <= i < table.len() && table[i].role is Hidden ==> !spec_first_registration(
            table,
            i,
            kind,
            name,
        ),
{
}

/// EF-1, EF-2, EF-3, EF-11 in the literal cases of finding G-1 (2026-12-16
/// audit): of two entries of one type, one `Hidden` and one that declares
/// the type, in either order, the declaring entry decides. A message-like
/// aggregation is never admitted, whichever modules are active; an item is
/// claimed exactly while its own module is active, and a change of that
/// module's gate alone makes a rebuild due for a type the fallback does not
/// admit. A `Hidden` entry alone claims nothing and denies nothing, and its
/// module's gate makes no rebuild due.
pub proof fn lemma_ef1_a_read_entry_decides_nothing(
    hidden: EventTypeEntry,
    declared: EventTypeEntry,
    active: Seq<bool>,
    before: Seq<bool>,
    after: Seq<bool>,
)
    requires
        hidden.role is Hidden,
        hidden.kind == declared.kind,
        hidden.name@ == declared.name@,
    ensures
// [(MessageLike, x, Hidden, m0), (MessageLike, x, Aggregation, m1)],
// any gates, event (MessageLike, x): not admitted. So with the
// entries the other way round.

        declared.kind is MessageLike && declared.role is Aggregation ==> !spec_admits(
            seq![hidden, declared],
            active,
            EventKind::MessageLike,
            declared.name@,
        ) && !spec_admits(seq![declared, hidden], active, EventKind::MessageLike, declared.name@),
        // [(State, y, Hidden, m0), (State, y, Item, m1)], m1 active: "y" is
        // claimed and admitted.
        declared.role is Item && declared.module < active.len() && active[declared.module as int]
            ==> spec_claimed(seq![hidden, declared], active, declared.kind, declared.name@)
            && spec_admits(seq![hidden, declared], active, declared.kind, declared.name@)
            && spec_claimed(seq![declared, hidden], active, declared.kind, declared.name@),
        // The same with m1 inactive, whatever m0's gate says: not claimed.
        declared.role is Item && !(declared.module < active.len() && active[declared.module as int])
            ==> !spec_claimed(seq![hidden, declared], active, declared.kind, declared.name@)
            && !spec_claimed(seq![declared, hidden], active, declared.kind, declared.name@),
        // A rebuild: due when only m1's gate changes, for a state item.
        declared.role is Item && !(declared.kind is MessageLike) && (declared.module < before.len()
            && before[declared.module as int]) != (declared.module < after.len()
            && after[declared.module as int]) ==> spec_filter_differs(
            seq![hidden, declared],
            before,
            after,
        ),
        // ... and never when m1's gate is the same under both lists.
        (declared.module < before.len() && before[declared.module as int]) == (declared.module
            < after.len() && after[declared.module as int]) ==> !spec_filter_differs(
            seq![hidden, declared],
            before,
            after,
        ),
        // A `Hidden` entry alone: no claim, no denial, no rebuild.
        !spec_claimed(seq![hidden], active, hidden.kind, hidden.name@),
        !spec_module_denied(seq![hidden], hidden.name@),
        !spec_filter_differs(seq![hidden], before, after),
{
    let kind = declared.kind;
    let name = declared.name@;
    let one = seq![hidden, declared];
    let two = seq![declared, hidden];
    let alone = seq![hidden];
    lemma_two_entries(one, 1, active, kind, name);
    lemma_two_entries(two, 0, active, kind, name);
    lemma_two_entries(one, 1, before, kind, name);
    lemma_two_entries(one, 1, after, kind, name);
    lemma_hidden_alone(alone, active, kind, name);
    // The rebuild when only m1's gate changes: the type itself answers
    // differently.
    if declared.role is Item && !(declared.kind is MessageLike) && (declared.module < before.len()
        && before[declared.module as int]) != (declared.module < after.len()
        && after[declared.module as int]) {
        assert(spec_admits(one, before, kind, name) != spec_admits(one, after, kind, name));
    }
    // No rebuild when m1's gate is the same: no type answers differently.

    if (declared.module < before.len() && before[declared.module as int]) == (declared.module
        < after.len() && after[declared.module as int]) && spec_filter_differs(one, before, after) {
        let (k, n) = choose|k: EventKind, n: Seq<char>|
            #![trigger spec_admits(one, before, k, n)]
            spec_admits(one, before, k, n) != spec_admits(one, after, k, n);
        lemma_two_entries(one, 1, before, k, n);
        lemma_two_entries(one, 1, after, k, n);
    }
    // No rebuild for a `Hidden` entry alone.

    if spec_filter_differs(alone, before, after) {
        let (k, n) = choose|k: EventKind, n: Seq<char>|
            #![trigger spec_admits(alone, before, k, n)]
            spec_admits(alone, before, k, n) != spec_admits(alone, after, k, n);
        lemma_hidden_alone(alone, before, k, n);
        lemma_hidden_alone(alone, after, k, n);
    }
}

/// A table of two entries, one of them `Hidden`, claims and denies as the
/// other entry alone would (EF-1).
proof fn lemma_two_entries(
    table: Seq<EventTypeEntry>,
    d: int,
    active: Seq<bool>,
    kind: EventKind,
    name: Seq<char>,
)
    requires
        table.len() == 2,
        d == 0 || d == 1,
        table[1 - d].role is Hidden,
    ensures
        spec_claimed(table, active, kind, name) <==> spec_registers(table[d], kind, name)
            && table[d].role is Item && spec_module_active(active, table[d].module),
        spec_module_denied(table, name) <==> spec_registers(table[d], EventKind::MessageLike, name)
            && table[d].role is Aggregation,
{
    let h = 1 - d;
    assert(!spec_registers(table[h], kind, name));
    assert(!spec_registers(table[h], EventKind::MessageLike, name));
    if spec_registers(table[d], kind, name) {
        assert(spec_first_registration(table, d, kind, name));
    }
    if spec_registers(table[d], EventKind::MessageLike, name) {
        assert(spec_first_registration(table, d, EventKind::MessageLike, name));
    }
    if spec_claimed(table, active, kind, name) {
        let i = choose|i: int|
            #![trigger spec_first_registration(table, i, kind, name)]
            spec_first_registration(table, i, kind, name) && table[i].role is Item
                && spec_module_active(active, table[i].module);
        assert(i == d);
    }
    if spec_module_denied(table, name) {
        let i = choose|i: int|
            #![trigger spec_first_registration(table, i, EventKind::MessageLike, name)]
            spec_first_registration(table, i, EventKind::MessageLike, name)
                && table[i].role is Aggregation;
        assert(i == d);
    }
}

/// A table of one `Hidden` entry claims nothing and denies nothing (EF-1).
proof fn lemma_hidden_alone(
    table: Seq<EventTypeEntry>,
    active: Seq<bool>,
    kind: EventKind,
    name: Seq<char>,
)
    requires
        table.len() == 1,
        table[0].role is Hidden,
    ensures
        !spec_claimed(table, active, kind, name),
        !spec_module_denied(table, name),
{
    if spec_claimed(table, active, kind, name) {
        let i = choose|i: int|
            #![trigger spec_first_registration(table, i, kind, name)]
            spec_first_registration(table, i, kind, name) && table[i].role is Item
                && spec_module_active(active, table[i].module);
    }
    if spec_module_denied(table, name) {
        let i = choose|i: int|
            #![trigger spec_first_registration(table, i, EventKind::MessageLike, name)]
            spec_first_registration(table, i, EventKind::MessageLike, name)
                && table[i].role is Aggregation;
    }
}

/// Where entry `j` of a table stands once an entry is put in at `k`.
spec fn spec_shifted(j: int, k: int) -> int {
    if j < k {
        j
    } else {
        j + 1
    }
}

/// Where entry `j` of a table with an entry put in at `k` stood before.
spec fn spec_unshifted(j: int, k: int) -> int {
    if j < k {
        j
    } else {
        j - 1
    }
}

/// A `Hidden` entry put in at `k` keeps each first registration, one place
/// further on when it came at or after `k` (EF-1).
proof fn lemma_insert_keeps_a_registration(
    table: Seq<EventTypeEntry>,
    k: int,
    hidden: EventTypeEntry,
    j: int,
    kind: EventKind,
    name: Seq<char>,
)
    requires
        0 <= k <= table.len(),
        hidden.role is Hidden,
        spec_first_registration(table, j, kind, name),
    ensures
        spec_first_registration(table.insert(k, hidden), spec_shifted(j, k), kind, name),
        table.insert(k, hidden)[spec_shifted(j, k)] == table[j],
{
    let grown = table.insert(k, hidden);
    let at = spec_shifted(j, k);
    assert forall|l: int| 0 <= l < at implies !spec_registers(#[trigger] grown[l], kind, name) by {}
}

/// A first registration of a table with a `Hidden` entry put in at `k` is
/// never that entry, and was a first registration before (EF-1).
proof fn lemma_insert_adds_no_registration(
    table: Seq<EventTypeEntry>,
    k: int,
    hidden: EventTypeEntry,
    j: int,
    kind: EventKind,
    name: Seq<char>,
)
    requires
        0 <= k <= table.len(),
        hidden.role is Hidden,
        spec_first_registration(table.insert(k, hidden), j, kind, name),
    ensures
        j != k,
        spec_first_registration(table, spec_unshifted(j, k), kind, name),
        table[spec_unshifted(j, k)] == table.insert(k, hidden)[j],
{
    let grown = table.insert(k, hidden);
    table.insert_ensures(k, hidden);
    assert(grown[k] == hidden);
    let at = spec_unshifted(j, k);
    if j > k {
        assert(grown[(j - 1) + 1] == table[j - 1]);
    }
    assert(table[at] == grown[j]);
    assert forall|l: int| 0 <= l < at implies !spec_registers(#[trigger] table[l], kind, name) by {
        if l < k {
            assert(grown[l] == table[l]);
        } else {
            assert(grown[l + 1] == table[l]);
        }
    }
}

/// An entry pushed after a table changes no first registration of a type
/// the table already registers (EF-1).
proof fn lemma_push_keeps_registrations(
    table: Seq<EventTypeEntry>,
    later: EventTypeEntry,
    i: int,
    j: int,
    kind: EventKind,
    name: Seq<char>,
)
    requires
        0 <= i < table.len(),
        spec_registers(table[i], kind, name),
    ensures
        spec_first_registration(table.push(later), j, kind, name) <==> spec_first_registration(
            table,
            j,
            kind,
            name,
        ),
        spec_first_registration(table, j, kind, name) ==> table.push(later)[j] == table[j],
{
    let longer = table.push(later);
    assert(longer[i] == table[i]);
    if spec_first_registration(table, j, kind, name) {
        assert(longer[j] == table[j]);
        assert forall|l: int| 0 <= l < j implies !spec_registers(
            #[trigger] longer[l],
            kind,
            name,
        ) by {
            assert(longer[l] == table[l]);
        }
    }
    if spec_first_registration(longer, j, kind, name) {
        assert(j < table.len());
        assert(longer[j] == table[j]);
        assert forall|l: int| 0 <= l < j implies !spec_registers(
            #[trigger] table[l],
            kind,
            name,
        ) by {
            assert(longer[l] == table[l]);
        }
    }
}

/// EF-1. The `Hidden` entries of a table change no answer: an entry a
/// module only reads, put anywhere in the table, leaves term 2, the
/// modules' deny list and the filter's answer as they were for every type
/// and every list of gates. And once a type is registered, a later entry of
/// it, whatever its role and module, changes none of them either.
pub proof fn lemma_ef1_read_entries_change_no_answer(
    table: Seq<EventTypeEntry>,
    k: int,
    hidden: EventTypeEntry,
    later: EventTypeEntry,
    i: int,
    active: Seq<bool>,
    kind: EventKind,
    name: Seq<char>,
)
    requires
        0 <= k <= table.len(),
        hidden.role is Hidden,
    ensures
        spec_claimed(table.insert(k, hidden), active, kind, name) == spec_claimed(
            table,
            active,
            kind,
            name,
        ),
        spec_module_denied(table.insert(k, hidden), name) == spec_module_denied(table, name),
        spec_admits(table.insert(k, hidden), active, kind, name) == spec_admits(
            table,
            active,
            kind,
            name,
        ),
        // First registered wins: entry i registers the type, so an entry
        // added after the table changes nothing for it.
        0 <= i < table.len() && table[i].kind == kind && table[i].name@ == name && !(
        table[i].role is Hidden) ==> spec_claimed(table.push(later), active, kind, name)
            == spec_claimed(table, active, kind, name) && (kind is MessageLike ==> (
        spec_module_denied(table.push(later), name) == spec_module_denied(table, name))),
{
    let grown = table.insert(k, hidden);
    let mk = EventKind::MessageLike;
    // Term 2, each way.
    if spec_claimed(table, active, kind, name) {
        let j = choose|j: int|
            #![trigger spec_first_registration(table, j, kind, name)]
            spec_first_registration(table, j, kind, name) && table[j].role is Item
                && spec_module_active(active, table[j].module);
        lemma_insert_keeps_a_registration(table, k, hidden, j, kind, name);
    }
    if spec_claimed(grown, active, kind, name) {
        let j = choose|j: int|
            #![trigger spec_first_registration(grown, j, kind, name)]
            spec_first_registration(grown, j, kind, name) && grown[j].role is Item
                && spec_module_active(active, grown[j].module);
        lemma_insert_adds_no_registration(table, k, hidden, j, kind, name);
    }
    // The modules' deny list, each way.

    if spec_module_denied(table, name) {
        let j = choose|j: int|
            #![trigger spec_first_registration(table, j, mk, name)]
            spec_first_registration(table, j, mk, name) && table[j].role is Aggregation;
        lemma_insert_keeps_a_registration(table, k, hidden, j, mk, name);
    }
    if spec_module_denied(grown, name) {
        let j = choose|j: int|
            #![trigger spec_first_registration(grown, j, mk, name)]
            spec_first_registration(grown, j, mk, name) && grown[j].role is Aggregation;
        lemma_insert_adds_no_registration(table, k, hidden, j, mk, name);
    }
    // An entry after a registered type.

    if 0 <= i < table.len() && table[i].kind == kind && table[i].name@ == name && !(
    table[i].role is Hidden) {
        let longer = table.push(later);
        if spec_claimed(table, active, kind, name) {
            let j = choose|j: int|
                #![trigger spec_first_registration(table, j, kind, name)]
                spec_first_registration(table, j, kind, name) && table[j].role is Item
                    && spec_module_active(active, table[j].module);
            lemma_push_keeps_registrations(table, later, i, j, kind, name);
        }
        if spec_claimed(longer, active, kind, name) {
            let j = choose|j: int|
                #![trigger spec_first_registration(longer, j, kind, name)]
                spec_first_registration(longer, j, kind, name) && longer[j].role is Item
                    && spec_module_active(active, longer[j].module);
            lemma_push_keeps_registrations(table, later, i, j, kind, name);
        }
        if kind is MessageLike {
            if spec_module_denied(table, name) {
                let j = choose|j: int|
                    #![trigger spec_first_registration(table, j, mk, name)]
                    spec_first_registration(table, j, mk, name) && table[j].role is Aggregation;
                lemma_push_keeps_registrations(table, later, i, j, mk, name);
            }
            if spec_module_denied(longer, name) {
                let j = choose|j: int|
                    #![trigger spec_first_registration(longer, j, mk, name)]
                    spec_first_registration(longer, j, mk, name) && longer[j].role is Aggregation;
                lemma_push_keeps_registrations(table, later, i, j, mk, name);
            }
        }
    }
}

/// EF-2. Term 2: a type is claimed exactly when its first registration
/// declares it as an item and that entry's module is active. A type that
/// only `Hidden` entries name, or none, is not claimed. A module the
/// resolved gates do not list is not active, so with no active module
/// nothing is claimed.
pub proof fn lemma_ef2_active_claims(
    table: Seq<EventTypeEntry>,
    active: Seq<bool>,
    i: int,
    kind: EventKind,
    name: Seq<char>,
)
    ensures
        spec_first_registration(table, i, kind, name) ==> (spec_claimed(table, active, kind, name)
            <==> table[i].role is Item && table[i].module < active.len()
            && active[table[i].module as int]),
        (forall|t: int|
            0 <= t < table.len() ==> !((#[trigger] table[t]).kind == kind && table[t].name@ == name
                && !(table[t].role is Hidden))) ==> !spec_claimed(table, active, kind, name),
        (forall|m: int| 0 <= m < active.len() ==> !#[trigger] active[m]) ==> !spec_claimed(
            table,
            active,
            kind,
            name,
        ),
{
}

/// EF-3. The deny list: the protocol table and the message-like types whose
/// first registration is an aggregation. Which modules are active plays no
/// part, a type that only `Hidden` entries name is not denied by the
/// modules, and every name of the table is denied.
pub proof fn lemma_ef3_deny_list(table: Seq<EventTypeEntry>, i: int, name: Seq<char>)
    ensures
        spec_denied(table, name) <==> spec_protocol_denied(name) || spec_module_denied(table, name),
        spec_first_registration(table, i, EventKind::MessageLike, name) ==> (spec_module_denied(
            table,
            name,
        ) <==> table[i].role is Aggregation),
        (forall|t: int|
            0 <= t < table.len() ==> !((#[trigger] table[t]).kind is MessageLike && table[t].name@
                == name && !(table[t].role is Hidden))) ==> !spec_module_denied(table, name),
        // Every aggregation a compiled module declares, after no earlier
        // item or aggregation of its type, is denied: `Hidden` entries before
        // it change nothing.
        0 <= i < table.len() && table[i].kind is MessageLike && table[i].name@ == name
            && table[i].role is Aggregation && (forall|t: int|
            0 <= t < i ==> (#[trigger] table[t]).kind is MessageLike && table[t].name@ == name
                ==> table[t].role is Hidden) ==> spec_module_denied(table, name),
        spec_protocol_denied("m.key.verification.ready"@),
        spec_protocol_denied("m.key.verification.start"@),
        spec_protocol_denied("m.key.verification.cancel"@),
        spec_protocol_denied("m.key.verification.accept"@),
        spec_protocol_denied("m.key.verification.key"@),
        spec_protocol_denied("m.key.verification.mac"@),
        spec_protocol_denied("m.key.verification.done"@),
        spec_protocol_denied("m.call.answer"@),
        spec_protocol_denied("m.call.hangup"@),
        spec_protocol_denied("m.call.candidates"@),
        spec_protocol_denied("m.call.negotiate"@),
        spec_protocol_denied("m.call.reject"@),
        spec_protocol_denied("m.call.select_answer"@),
        spec_protocol_denied("m.call.sdp_stream_metadata_changed"@),
        spec_protocol_denied("org.matrix.call.sdp_stream_metadata_changed"@),
        spec_protocol_denied("m.call.notify"@),
        spec_protocol_denied("org.matrix.msc4075.call.notify"@),
        spec_protocol_denied("m.encrypted"@),
        spec_protocol_denied("org.matrix.msc1767.encrypted"@),
        spec_protocol_denied("m.poll.response"@),
        spec_protocol_denied("m.poll.end"@),
{
    // An aggregation after only `Hidden` entries of its type is its first
    // registration.
    if 0 <= i < table.len() && table[i].kind is MessageLike && table[i].name@ == name
        && table[i].role is Aggregation && (forall|t: int|
        0 <= t < i ==> (#[trigger] table[t]).kind is MessageLike && table[t].name@ == name
            ==> table[t].role is Hidden) {
        assert(spec_first_registration(table, i, EventKind::MessageLike, name));
    }
}

/// EF-4, EF-5, EF-6. The filter's terms 2 and 3: a claim admits, whatever
/// the deny list says; without a claim only a message-like event is
/// admitted, and only when its type is not denied.
pub proof fn lemma_ef4_claim_first_then_fallback(
    table: Seq<EventTypeEntry>,
    active: Seq<bool>,
    kind: EventKind,
    name: Seq<char>,
)
    ensures
        spec_admits(table, active, kind, name) <==> spec_claimed(table, active, kind, name) || (
        kind is MessageLike && !spec_denied(table, name)),
        // EF-5. The claim is tested first.
        spec_claimed(table, active, kind, name) ==> spec_admits(table, active, kind, name),
        // EF-6. Only a claim admits an event that is not message-like.
        !(kind is MessageLike) ==> (spec_admits(table, active, kind, name) <==> spec_claimed(
            table,
            active,
            kind,
            name,
        )),
{
}

/// EF-7. What reaches the fallback and what never shows. A message-like
/// type that no entry registers (none names it, or only `Hidden` entries
/// do) is admitted exactly when the protocol table does not deny it. A
/// type whose first registration is an item of an inactive module is
/// admitted on the same condition, without a claim. A type whose first
/// registration is an aggregation is never admitted, whichever modules are
/// active.
pub proof fn lemma_ef7_fallback_and_aggregations(
    table: Seq<EventTypeEntry>,
    active: Seq<bool>,
    i: int,
    name: Seq<char>,
)
    ensures
        (forall|t: int|
            0 <= t < table.len() ==> !((#[trigger] table[t]).kind is MessageLike && table[t].name@
                == name && !(table[t].role is Hidden))) ==> (spec_admits(
            table,
            active,
            EventKind::MessageLike,
            name,
        ) <==> !spec_protocol_denied(name)),
        spec_first_registration(table, i, EventKind::MessageLike, name) && table[i].role is Item
            && !spec_module_active(active, table[i].module) ==> !spec_claimed(
            table,
            active,
            EventKind::MessageLike,
            name,
        ) && (spec_admits(table, active, EventKind::MessageLike, name) <==> !spec_protocol_denied(
            name,
        )),
        spec_module_denied(table, name) ==> !spec_admits(
            table,
            active,
            EventKind::MessageLike,
            name,
        ),
{
}

/// EF-8. A claim set answers as its table does: for the claim set of a
/// table and a list of resolved gates, what [`admits`] answers from the set
/// is what terms 2 and 3 say of the table.
pub proof fn lemma_ef8_claim_set_answers_as_its_table(
    claims: ClaimSet,
    table: Seq<EventTypeEntry>,
    active: Seq<bool>,
    kind: EventKind,
    name: Seq<char>,
)
    requires
        claims.built_from(table, active),
    ensures
        claims.claims(kind, name) <==> spec_claimed(table, active, kind, name),
        claims.denies(name) <==> spec_module_denied(table, name),
        claims.admits(kind, name) <==> spec_admits(table, active, kind, name),
{
}

/// EF-10. Whether a diff replaces the whole list: a clear or a reset.
pub closed spec fn spec_replaces_list(kind: DiffKind) -> bool {
    kind is Clear || kind is Reset
}

/// EF-10. Whether a batch of diffs replaces the whole list: one of its
/// diffs does.
pub closed spec fn spec_refills(batch: Seq<DiffKind>) -> bool {
    exists|i: int| 0 <= i < batch.len() && spec_replaces_list(#[trigger] batch[i])
}

/// The kind of one diff of a timeline's list, by the names of
/// `eyeball_im::VectorDiff`'s variants (eyeball-im 0.9.1). The values a diff
/// carries stay in the shell.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DiffKind {
    /// `VectorDiff::Append`.
    Append,
    /// `VectorDiff::Clear`.
    Clear,
    /// `VectorDiff::PushFront`.
    PushFront,
    /// `VectorDiff::PushBack`.
    PushBack,
    /// `VectorDiff::PopFront`.
    PopFront,
    /// `VectorDiff::PopBack`.
    PopBack,
    /// `VectorDiff::Insert`.
    Insert,
    /// `VectorDiff::Set`.
    Set,
    /// `VectorDiff::Remove`.
    Remove,
    /// `VectorDiff::Truncate`.
    Truncate,
    /// `VectorDiff::Reset`.
    Reset,
}

/// Decides whether a timeline's first screen is filled again after a batch
/// of the SDK's diffs, given by their kinds in order.
///
/// EF-10: exactly when the batch holds a clear or a reset, which replace
/// the whole list. matrix-sdk 0.20.0's event cache does that after a limited
/// sync with a gap, and the timeline then shows only the room's last chunk
/// until something paginates back. No other diff asks for a refill, and an
/// empty batch asks for none. The function has no precondition and never
/// panics.
pub fn refills_first_screen(batch: &[DiffKind]) -> (refill: bool)
    ensures
        refill == spec_refills(batch@),
        refill <==> exists|i: int|
            0 <= i < batch@.len() && ((#[trigger] batch@[i]) is Clear || batch@[i] is Reset),
        batch@.len() == 0 ==> !refill,
{
    let mut i: usize = 0;
    while i < batch.len()
        invariant
            i <= batch@.len(),
            forall|j: int| 0 <= j < i ==> !spec_replaces_list(#[trigger] batch@[j]),
        decreases batch@.len() - i,
    {
        if matches!(batch[i], DiffKind::Clear | DiffKind::Reset) {
            assert(spec_replaces_list(batch@[i as int]));
            return true;
        }
        i += 1;
    }
    false
}

/// EF-10. A refill follows a replaced list and nothing else: a batch asks
/// for one exactly when it holds a clear or a reset; a batch of other diffs,
/// however long, asks for none; and adding diffs to a batch that asks for
/// one never withdraws it.
pub proof fn lemma_ef10_a_refill_follows_a_replaced_list(
    batch: Seq<DiffKind>,
    more: Seq<DiffKind>,
    kind: DiffKind,
)
    ensures
        spec_replaces_list(kind) <==> kind is Clear || kind is Reset,
        spec_refills(batch) <==> exists|i: int|
            0 <= i < batch.len() && ((#[trigger] batch[i]) is Clear || batch[i] is Reset),
        !spec_refills(Seq::empty()),
        spec_refills(seq![kind]) <==> kind is Clear || kind is Reset,
        spec_refills(batch) ==> spec_refills(batch + more) && spec_refills(more + batch),
{
    if spec_refills(seq![kind]) {
        let i = choose|i: int|
            0 <= i < seq![kind].len() && spec_replaces_list(#[trigger] seq![kind][i]);
        assert(seq![kind][i] == kind);
    }
    if kind is Clear || kind is Reset {
        assert(spec_replaces_list(seq![kind][0]));
    }
    if spec_refills(batch) {
        let i = choose|i: int| 0 <= i < batch.len() && spec_replaces_list(#[trigger] batch[i]);
        assert((batch + more)[i] == batch[i]);
        assert((more + batch)[more.len() + i] == batch[i]);
    }
}

/// EF-12. Whether a batch of diffs asks for the first screen: the timeline
/// asked for one before, and the batch replaces the whole list (EF-10) and
/// leaves fewer than `screen` rows in it.
pub closed spec fn spec_asks_for_first_screen(
    batch: Seq<DiffKind>,
    rows: int,
    screen: int,
    fetched: bool,
) -> bool {
    fetched && spec_refills(batch) && rows < screen
}

/// Decides whether an open timeline asks for its first screen again after a
/// batch of the SDK's diffs, given by their kinds in order. `rows` is how
/// many rows the list holds once the whole batch is applied, of every kind
/// of row, `screen` how many make a first screen, and `fetched` whether the
/// account's turn to ask for this timeline's first screen has come (D333).
///
/// EF-12: exactly when that turn has come, the batch holds a clear or a reset
/// and fewer than `screen` rows are left. Before its turn a timeline asks for
/// nothing, since the turn asks for the first screen anyway. A list the SDK cut
/// short after a gap is filled again. A list given again whole, as eyeball-im
/// 0.9.1 gives it with one reset to a reader that fell behind, asks for nothing
/// where it still holds a first screen. The kinds cannot tell the two apart,
/// since the reset of a reader that fell behind can hide a cut, so the count
/// decides for both.
/// The function has no precondition and never panics.
pub fn asks_for_first_screen(batch: &[DiffKind], rows: usize, screen: usize, fetched: bool) -> (ask:
    bool)
    ensures
        ask == spec_asks_for_first_screen(batch@, rows as int, screen as int, fetched),
        // EF-12 in literal terms: the turn has come, a clear or a reset, and
        // too few rows.
        ask <==> fetched && rows < screen && exists|i: int|
            0 <= i < batch@.len() && ((#[trigger] batch@[i]) is Clear || batch@[i] is Reset),
{
    // The frozen spec's stub.
    let _ = (batch, rows, screen, fetched);
    false
}

/// EF-12 in values, with a first screen of 30 rows. A list given again with
/// 50 rows, or with 30, asks for nothing, and one of 29 asks, by a reset as
/// by a clear with what follows it. A cut that leaves two rows asks, and so
/// does one that leaves none. A short list that no diff replaced asks for
/// nothing: neither a new message in a room of two rows, nor the rows of the
/// refill itself, nor rows taken away one by one. And a list replaced before
/// the account's turn asks for nothing, however short it is.
pub proof fn lemma_ef12_first_screens_in_values()
    ensures
        !spec_asks_for_first_screen(seq![DiffKind::Reset], 50, 30, true),
        !spec_asks_for_first_screen(seq![DiffKind::Reset], 30, 30, true),
        spec_asks_for_first_screen(seq![DiffKind::Reset], 29, 30, true),
        !spec_asks_for_first_screen(seq![DiffKind::Clear, DiffKind::Append], 30, 30, true),
        spec_asks_for_first_screen(seq![DiffKind::Clear, DiffKind::Append], 29, 30, true),
        spec_asks_for_first_screen(
            seq![DiffKind::Set, DiffKind::Clear, DiffKind::PushBack, DiffKind::PushBack],
            2,
            30,
            true,
        ),
        spec_asks_for_first_screen(seq![DiffKind::Clear], 0, 30, true),
        !spec_asks_for_first_screen(seq![DiffKind::PushBack], 2, 30, true),
        !spec_asks_for_first_screen(seq![DiffKind::PushFront, DiffKind::PushFront], 4, 30, true),
        !spec_asks_for_first_screen(seq![DiffKind::PopFront, DiffKind::Remove], 28, 30, true),
        !spec_asks_for_first_screen(seq![DiffKind::Truncate], 0, 30, true),
        !spec_asks_for_first_screen(Seq::empty(), 0, 30, true),
        !spec_asks_for_first_screen(seq![DiffKind::Clear, DiffKind::Append], 20, 30, false),
        !spec_asks_for_first_screen(seq![DiffKind::Clear], 0, 30, false),
{
    assert(spec_replaces_list(seq![DiffKind::Reset][0]));
    assert(spec_replaces_list(seq![DiffKind::Clear][0]));
    assert(spec_replaces_list(seq![DiffKind::Clear, DiffKind::Append][0]));
    assert(spec_replaces_list(
        seq![DiffKind::Set, DiffKind::Clear, DiffKind::PushBack, DiffKind::PushBack][1],
    ));
}

/// EF-12. The count takes requests away and never adds one: what asks for a
/// first screen replaced the list (EF-10). Where a batch asks, it asks with
/// fewer rows left too, and where it does not for want of missing rows, it
/// does not with more. Two batches that both replaced the list get one
/// answer for one count, whichever diffs did it. Before the account's turn
/// nothing asks.
pub proof fn lemma_ef12_the_count_decides_for_a_replaced_list(
    batch: Seq<DiffKind>,
    other: Seq<DiffKind>,
    rows: int,
    fewer: int,
    screen: int,
    fetched: bool,
)
    ensures
        spec_asks_for_first_screen(batch, rows, screen, fetched) ==> spec_refills(batch),
        fetched && spec_refills(batch) && !spec_asks_for_first_screen(batch, rows, screen, fetched)
            ==> rows >= screen,
        fewer <= rows && spec_asks_for_first_screen(batch, rows, screen, fetched)
            ==> spec_asks_for_first_screen(batch, fewer, screen, fetched),
        spec_refills(batch) && spec_refills(other) ==> spec_asks_for_first_screen(
            batch,
            rows,
            screen,
            fetched,
        ) == spec_asks_for_first_screen(other, rows, screen, fetched),
        !spec_asks_for_first_screen(batch, screen, screen, fetched),
        !spec_asks_for_first_screen(batch, rows, screen, false),
{
}

/// EF-11. Whether terms 2 and 3 of the filter answer differently for some
/// event under two lists of resolved gates: some type, a kind and a name, is
/// admitted under one and not under the other.
pub closed spec fn spec_filter_differs(
    table: Seq<EventTypeEntry>,
    before: Seq<bool>,
    after: Seq<bool>,
) -> bool {
    exists|kind: EventKind, name: Seq<char>|
        #![trigger spec_admits(table, before, kind, name)]
        spec_admits(table, before, kind, name) != spec_admits(table, after, kind, name)
}

/// Decides whether an open timeline is built again after its (account,
/// room)'s gates were resolved anew: `before` holds the resolved gates the
/// timeline's filter was built with, `after` the new ones, and `table` the
/// modules' event-type entries, as [`claim_set`] takes them.
///
/// EF-11: exactly when terms 2 and 3 of the filter answer differently for
/// some event under the two lists. Which modules are active may change, and
/// the claim set with it, without that: a message-like type the protocol
/// table does not deny is admitted whether a module claims it or the
/// fallback draws it. The function has no precondition and never panics.
pub fn rebuild_due(table: &[EventTypeEntry], before: &[bool], after: &[bool]) -> (due: bool)
    ensures
        due == spec_filter_differs(table@, before@, after@),
        // EF-11. Without a rebuild the filter in place answers as a new one
        // would, for every event.
        !due ==> forall|kind: EventKind, name: Seq<char>|
            #![trigger spec_admits(table@, before@, kind, name)]
            spec_admits(table@, before@, kind, name) == spec_admits(table@, after@, kind, name),
{
    for at in it: 0..table.len()
        invariant
            forall|i: int| 0 <= i < it.index() ==> !spec_entry_differs(table@, before@, after@, i),
    {
        let entry = &table[at];
        let admitted_anyway = matches!(entry.kind, EventKind::MessageLike) && !protocol_denied(
            entry.name.as_str(),
        );
        if !admitted_anyway && matches!(entry.role, EventRole::Item) && module_active(
            before,
            entry.module,
        ) != module_active(after, entry.module) && first_registration(table, at) {
            proof {
                assert(spec_entry_differs(table@, before@, after@, at as int));
                lemma_filter_differs_by_an_entry(table@, before@, after@);
            }
            return true;
        }
    }
    proof {
        lemma_filter_differs_by_an_entry(table@, before@, after@);
    }
    false
}

/// EF-11. Whether entry `i` makes the filter answer differently: it is the
/// first registration of its type, it declares an item, its module is
/// active under one list of gates and not under the other, and the fallback
/// does not admit the type whoever claims it.
spec fn spec_entry_differs(
    table: Seq<EventTypeEntry>,
    before: Seq<bool>,
    after: Seq<bool>,
    i: int,
) -> bool {
    &&& 0 <= i < table.len()
    &&& spec_first_registration(table, i, table[i].kind, table[i].name@)
    &&& table[i].role is Item
    &&& spec_module_active(before, table[i].module) != spec_module_active(after, table[i].module)
    &&& !(table[i].kind is MessageLike && !spec_protocol_denied(table[i].name@))
}

/// The filter answers differently under two lists of gates exactly when
/// some entry of the table makes it (EF-11).
proof fn lemma_filter_differs_by_an_entry(
    table: Seq<EventTypeEntry>,
    before: Seq<bool>,
    after: Seq<bool>,
)
    ensures
        spec_filter_differs(table, before, after) <==> exists|i: int|
            spec_entry_differs(table, before, after, i),
{
    if spec_filter_differs(table, before, after) {
        let (kind, name) = choose|kind: EventKind, name: Seq<char>|
            #![trigger spec_admits(table, before, kind, name)]
            spec_admits(table, before, kind, name) != spec_admits(table, after, kind, name);
        // The fallback term is the same under both lists, so the claim is
        // what differs, and its first registration is one entry.
        let gates = if spec_claimed(table, before, kind, name) {
            before
        } else {
            after
        };
        let i = choose|i: int|
            #![trigger spec_first_registration(table, i, kind, name)]
            spec_first_registration(table, i, kind, name) && table[i].role is Item
                && spec_module_active(gates, table[i].module);
        assert(spec_entry_differs(table, before, after, i));
    }
    if exists|i: int| spec_entry_differs(table, before, after, i) {
        let i = choose|i: int| spec_entry_differs(table, before, after, i);
        let kind = table[i].kind;
        let name = table[i].name@;
        assert(spec_admits(table, before, kind, name) != spec_admits(table, after, kind, name));
    }
}

/// EF-11. A rebuild follows a changed answer and nothing else. Without one
/// every type is admitted under the new gates exactly as under the old. An
/// answer that changed is a claim that changed, so a rebuild is due only
/// when the claim set differs, and never between equal lists of gates. A
/// message-like type the protocol table does not deny never makes one due.
pub proof fn lemma_ef11_a_rebuild_follows_a_changed_answer(
    table: Seq<EventTypeEntry>,
    before: Seq<bool>,
    after: Seq<bool>,
    kind: EventKind,
    name: Seq<char>,
)
    ensures
        !spec_filter_differs(table, before, after) ==> spec_admits(table, before, kind, name)
            == spec_admits(table, after, kind, name),
        spec_admits(table, before, kind, name) != spec_admits(table, after, kind, name)
            ==> spec_filter_differs(table, before, after) && spec_claimed(table, before, kind, name)
            != spec_claimed(table, after, kind, name),
        !spec_filter_differs(table, before, before),
        spec_filter_differs(table, before, after) == spec_filter_differs(table, after, before),
        kind is MessageLike && !spec_protocol_denied(name) ==> spec_admits(
            table,
            before,
            kind,
            name,
        ) == spec_admits(table, after, kind, name),
{
    if spec_filter_differs(table, before, after) {
        let (k, n) = choose|k: EventKind, n: Seq<char>|
            #![trigger spec_admits(table, before, k, n)]
            spec_admits(table, before, k, n) != spec_admits(table, after, k, n);
    }
    if spec_filter_differs(table, after, before) {
        let (k, n) = choose|k: EventKind, n: Seq<char>|
            #![trigger spec_admits(table, after, k, n)]
            spec_admits(table, after, k, n) != spec_admits(table, before, k, n);
    }
}

/// EF-11. The filter in place still answers: when no rebuild is due, the
/// claim set a timeline was built with admits every event exactly as the
/// claim set of the new gates would.
pub proof fn lemma_ef11_the_filter_in_place_still_answers(
    built_with: ClaimSet,
    anew: ClaimSet,
    table: Seq<EventTypeEntry>,
    before: Seq<bool>,
    after: Seq<bool>,
    kind: EventKind,
    name: Seq<char>,
)
    requires
        built_with.built_from(table, before),
        anew.built_from(table, after),
        !spec_filter_differs(table, before, after),
    ensures
        built_with.admits(kind, name) == anew.admits(kind, name),
{
    assert(spec_admits(table, before, kind, name) == spec_admits(table, after, kind, name));
}

} // verus!
