// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The timeline filter: which events the feature modules and the generic
//! fallback admit to a timeline, beside what the SDK shows anyway.
//!
//! Component 30 of [verification.md](../../../docs/verification.md),
//! properties EF-1 to EF-11. kyubi gives matrix-sdk-ui a filter of three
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
//! Where a type is declared twice, its first registration decides, as the
//! registry check keeps it (RG-2). When the gates of an open timeline's
//! context are resolved anew, [`rebuild_due`] says whether the timeline is
//! built again: only when the two terms would answer differently (EF-11).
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

/// EF-1. Whether entry `i` is the first registration of the type `name` of
/// kind `kind`: it declares the type and no earlier entry does.
pub closed spec fn spec_first_declaring(
    table: Seq<EventTypeEntry>,
    i: int,
    kind: EventKind,
    name: Seq<char>,
) -> bool {
    &&& 0 <= i < table.len()
    &&& spec_declares(table[i], kind, name)
    &&& forall|j: int| 0 <= j < i ==> !spec_declares(#[trigger] table[j], kind, name)
}

/// EF-2. Whether a module is active for the timeline's context: the list of
/// resolved gates says so. A module the list does not reach is not active.
pub closed spec fn spec_module_active(active: Seq<bool>, module: usize) -> bool {
    module < active.len() && active[module as int]
}

/// EF-2. Term 2, the active claims: the first registration of the type
/// declares it as an item, and its module is active.
pub closed spec fn spec_claimed(
    table: Seq<EventTypeEntry>,
    active: Seq<bool>,
    kind: EventKind,
    name: Seq<char>,
) -> bool {
    exists|i: int|
        #![trigger spec_first_declaring(table, i, kind, name)]
        spec_first_declaring(table, i, kind, name) && table[i].role is Item && spec_module_active(
            active,
            table[i].module,
        )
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
/// plays no part.
pub closed spec fn spec_module_denied(table: Seq<EventTypeEntry>, name: Seq<char>) -> bool {
    exists|i: int|
        #![trigger spec_first_declaring(table, i, EventKind::MessageLike, name)]
        spec_first_declaring(table, i, EventKind::MessageLike, name) && table[i].role is Aggregation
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
        #![trigger spec_first_declaring(table, i, kind, name)]
        0 <= i < n && spec_first_declaring(table, i, kind, name) && table[i].role is Item
            && spec_module_active(active, table[i].module)
}

/// The modules' aggregations over the first `n` entries of the table (EF-3).
spec fn spec_module_denied_upto(table: Seq<EventTypeEntry>, name: Seq<char>, n: int) -> bool {
    exists|i: int|
        #![trigger spec_first_declaring(table, i, EventKind::MessageLike, name)]
        0 <= i < n && spec_first_declaring(table, i, EventKind::MessageLike, name)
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
        ) || (spec_first_declaring(table, n, kind, name) && table[n].role is Item
            && spec_module_active(active, table[n].module)),
        spec_module_denied_upto(table, name, n + 1) <==> spec_module_denied_upto(table, name, n)
            || (spec_first_declaring(table, n, EventKind::MessageLike, name)
            && table[n].role is Aggregation),
        spec_first_declaring(table, n, kind, name) ==> kind == table[n].kind && name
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

/// Whether entry `at` is the first registration of its type (EF-1).
fn first_declaration(table: &[EventTypeEntry], at: usize) -> (first: bool)
    requires
        at < table@.len(),
    ensures
        first == spec_first_declaring(
            table@,
            at as int,
            table@[at as int].kind,
            table@[at as int].name@,
        ),
{
    let entry = &table[at];
    let mut j: usize = 0;
    while j < at
        invariant
            j <= at,
            at < table@.len(),
            *entry == table@[at as int],
            forall|t: int|
                0 <= t < j ==> !spec_declares(#[trigger] table@[t], entry.kind, entry.name@),
        decreases at - j,
    {
        if same_event_kind(table[j].kind, entry.kind) && same_text(
            table[j].name.as_str(),
            entry.name.as_str(),
        ) {
            return false;
        }
        j += 1;
    }
    true
}

/// Computes the claim set of a timeline from the modules' event-type
/// entries, in registration order, and the resolved gates of the timeline's
/// (account, room): `active[m]` says whether module `m` is active there.
///
/// - EF-1: where a type is declared more than once, its first registration
///   decides its role and its module.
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
    let mut at: usize = 0;
    while at < table.len()
        invariant
            at <= table@.len(),
            forall|kind: EventKind, name: Seq<char>|
                #![trigger spec_holds_item(items@, kind, name)]
                spec_holds_item(items@, kind, name) <==> spec_claimed_upto(
                    table@,
                    active@,
                    kind,
                    name,
                    at as int,
                ),
            forall|name: Seq<char>|
                #![trigger spec_holds_name(aggregations@, name)]
                spec_holds_name(aggregations@, name) <==> spec_module_denied_upto(
                    table@,
                    name,
                    at as int,
                ),
        decreases table@.len() - at,
    {
        let entry = &table[at];
        let ghost old_items = items@;
        let ghost old_aggregations = aggregations@;
        let first = first_declaration(table, at);
        let claims_it = first && matches!(entry.role, EventRole::Item) && module_active(
            active,
            entry.module,
        );
        let denies_it = first && matches!(entry.role, EventRole::Aggregation)
            && matches!(
            entry.kind,
            EventKind::MessageLike
        );
        if claims_it {
            items.push(TypeKey { kind: entry.kind, name: entry.name.as_str().to_owned() });
        }
        if denies_it {
            aggregations.push(entry.name.as_str().to_owned());
        }
        proof {
            let n = at as int;
            assert forall|kind: EventKind, name: Seq<char>|
                #![trigger spec_holds_item(items@, kind, name)]
                spec_holds_item(items@, kind, name) <==> spec_claimed_upto(
                    table@,
                    active@,
                    kind,
                    name,
                    n + 1,
                ) by {
                lemma_upto_step(table@, active@, kind, name, n);
                // What the set held before this entry.
                assert(spec_holds_item(old_items, kind, name) <==> spec_claimed_upto(
                    table@,
                    active@,
                    kind,
                    name,
                    n,
                ));
                if claims_it {
                    let key = items@[old_items.len() as int];
                    assert(items@ =~= old_items.push(key));
                    lemma_holds_item_push(old_items, key, kind, name);
                }
            }
            assert forall|name: Seq<char>|
                #![trigger spec_holds_name(aggregations@, name)]
                spec_holds_name(aggregations@, name) <==> spec_module_denied_upto(
                    table@,
                    name,
                    n + 1,
                ) by {
                lemma_upto_step(table@, active@, EventKind::MessageLike, name, n);
                assert(spec_holds_name(old_aggregations, name) <==> spec_module_denied_upto(
                    table@,
                    name,
                    n,
                ));
                if denies_it {
                    let added = aggregations@[old_aggregations.len() as int];
                    assert(aggregations@ =~= old_aggregations.push(added));
                    lemma_holds_name_push(old_aggregations, added, name);
                }
            }
        }
        at += 1;
    }
    let claims = ClaimSet { items, aggregations };
    proof {
        // Over the whole table the two are terms 2 and the modules' deny list.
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
/// - EF-7: a message-like type no module declares, and one whose module is
///   inactive, is admitted unless the deny list holds it, and a type a
///   compiled module declares as an aggregation is never admitted.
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
/// so its role and its module are those of that entry, whatever later
/// entries say.
pub proof fn lemma_ef1_first_registration_decides(
    table: Seq<EventTypeEntry>,
    i: int,
    j: int,
    kind: EventKind,
    name: Seq<char>,
)
    ensures
        spec_first_declaring(table, i, kind, name) <==> 0 <= i < table.len() && table[i].kind
            == kind && table[i].name@ == name && forall|t: int|
            0 <= t < i ==> !((#[trigger] table[t]).kind == kind && table[t].name@ == name),
        spec_first_declaring(table, i, kind, name) && spec_first_declaring(table, j, kind, name)
            ==> i == j,
{
}

/// EF-2. Term 2: a type is claimed exactly when its first registration
/// declares it as an item and that entry's module is active. A module the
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
        spec_first_declaring(table, i, kind, name) ==> (spec_claimed(table, active, kind, name)
            <==> table[i].role is Item && table[i].module < active.len()
            && active[table[i].module as int]),
        (forall|t: int| 0 <= t < table.len() ==> !spec_declares(#[trigger] table[t], kind, name))
            ==> !spec_claimed(table, active, kind, name),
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
/// part, and every name of the table is denied.
pub proof fn lemma_ef3_deny_list(table: Seq<EventTypeEntry>, i: int, name: Seq<char>)
    ensures
        spec_denied(table, name) <==> spec_protocol_denied(name) || spec_module_denied(table, name),
        spec_first_declaring(table, i, EventKind::MessageLike, name) ==> (spec_module_denied(
            table,
            name,
        ) <==> table[i].role is Aggregation),
        (forall|t: int|
            0 <= t < table.len() ==> !spec_declares(
                #[trigger] table[t],
                EventKind::MessageLike,
                name,
            )) ==> !spec_module_denied(table, name),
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
/// type that no entry declares is admitted exactly when the protocol table
/// does not deny it. A type whose first registration is an item of an
/// inactive module is admitted on the same condition, without a claim. A
/// type whose first registration is an aggregation is never admitted,
/// whichever modules are active.
pub proof fn lemma_ef7_fallback_and_aggregations(
    table: Seq<EventTypeEntry>,
    active: Seq<bool>,
    i: int,
    name: Seq<char>,
)
    ensures
        (forall|t: int|
            0 <= t < table.len() ==> !spec_declares(
                #[trigger] table[t],
                EventKind::MessageLike,
                name,
            )) ==> (spec_admits(table, active, EventKind::MessageLike, name)
            <==> !spec_protocol_denied(name)),
        spec_first_declaring(table, i, EventKind::MessageLike, name) && table[i].role is Item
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
    &&& spec_first_declaring(table, i, table[i].kind, table[i].name@)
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
            #![trigger spec_first_declaring(table, i, kind, name)]
            spec_first_declaring(table, i, kind, name) && table[i].role is Item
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
    let mut at: usize = 0;
    while at < table.len()
        invariant
            at <= table@.len(),
            forall|i: int| 0 <= i < at ==> !spec_entry_differs(table@, before@, after@, i),
        decreases table@.len() - at,
    {
        let entry = &table[at];
        let admitted_anyway = matches!(entry.kind, EventKind::MessageLike) && !protocol_denied(
            entry.name.as_str(),
        );
        if !admitted_anyway && matches!(entry.role, EventRole::Item) && module_active(
            before,
            entry.module,
        ) != module_active(after, entry.module) && first_declaration(table, at) {
            proof {
                assert(spec_entry_differs(table@, before@, after@, at as int));
                lemma_filter_differs_by_an_entry(table@, before@, after@);
            }
            return true;
        }
        at += 1;
    }
    proof {
        lemma_filter_differs_by_an_entry(table@, before@, after@);
    }
    false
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
