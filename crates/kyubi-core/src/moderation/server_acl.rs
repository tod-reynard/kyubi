// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A room's server access list, `m.room.server_acl`: which servers it lets
//! in, what an edit makes of it, and whether that edit may be sent.
//!
//! Component 115 of [verification.md](../../../../docs/verification.md),
//! "Moderation", for D472 of
//! [architecture.md](../../../../docs/architecture.md#decision-records),
//! properties MO-16 to MO-21 and MO-23.
//!
//! - [`acl_step`] says what an edit of the list leads to: a refusal, a
//!   question, or an [`AclPermit`], which holds the list to send. One that does
//!   not let the account's own server in is refused, and no permit for it
//!   exists, whatever the user answers: the other servers drop everything that
//!   server sends from then on, the correction included;
//! - [`admits`] says whether a list lets a server in, as the servers in the
//!   room judge it, and [`edited`] what an edit makes of the list the room
//!   holds at that moment, so that an edit another administrator made meanwhile
//!   stays: for a view that shows whom an edit would shut out;
//! - [`entry_fault`] finds the entries no server's name can ever match, as
//!   they are typed.
//!
//! Every room can hold thousands of entries, written by whoever administers
//! it. `glob_matches` must therefore take no more steps than about the
//! entry's length times the name's: no attempt at every way to share a name
//! out among several `*`.
//!
//! Entries and names are the bytes of a server's name: nothing here is
//! written to a log.
#[cfg(verus_only)]
use super::spec_places;
use super::{EditRefusal, Own, names_hold, reaches, same_bytes};
use vstd::prelude::*;

verus! {

/// MO-16. A byte in lower case: `A` to `Z` become `a` to `z`, and every other
/// byte stays.
pub closed spec fn spec_folded(byte: u8) -> u8 {
    if 0x41 <= byte <= 0x5a {
        (byte + 0x20) as u8
    } else {
        byte
    }
}

/// MO-16. Whether an entry matches a name, read from its first byte on: a `*`
/// (`0x2a`) stands for nothing or takes one more byte of the name, a `?`
/// (`0x3f`) takes one byte, and any other byte takes the same one but for its
/// case.
pub closed spec fn spec_glob(pattern: Seq<u8>, name: Seq<u8>) -> bool
    decreases pattern.len() + name.len(),
{
    if pattern.len() == 0 {
        name.len() == 0
    } else if pattern[0] == 0x2a {
        ||| spec_glob(pattern.drop_first(), name)
        ||| name.len() > 0 && spec_glob(pattern, name.drop_first())
    } else {
        &&& name.len() > 0
        &&& pattern[0] == 0x3f || spec_folded(pattern[0]) == spec_folded(name[0])
        &&& spec_glob(pattern.drop_first(), name.drop_first())
    }
}

/// MO-16, in other words than `spec_glob`: whether `ends` shares the name out
/// among the bytes of the entry. The byte `i` of the entry stands for the
/// name's bytes from `ends[i]` up to `ends[i + 1]`: any number of them for a
/// `*`, and one for every other, the same one but for its case unless it is a
/// `?`.
pub open spec fn spec_shares(pattern: Seq<u8>, name: Seq<u8>, ends: Seq<int>) -> bool {
    &&& ends.len() == pattern.len() + 1
    &&& ends[0] == 0
    &&& ends[pattern.len() as int] == name.len()
    &&& forall|i: int|
        0 <= i < pattern.len() ==> {
            &&& 0 <= #[trigger] ends[i] <= ends[i + 1] <= name.len()
            &&& pattern[i] != 0x2a ==> ends[i + 1] == ends[i] + 1
            &&& pattern[i] != 0x2a && pattern[i] != 0x3f ==> spec_folded(pattern[i]) == spec_folded(
                name[ends[i]],
            )
        }
}

/// MO-17. Whether an entry of a list matches a name.
pub closed spec fn spec_any_matches(entries: Seq<Seq<u8>>, name: Seq<u8>) -> bool {
    exists|i: int| 0 <= i < entries.len() && spec_glob(#[trigger] entries[i], name)
}

/// MO-17. Whether a list lets a server in: without a list every server;
/// otherwise not one named by an IP address where those are kept out, not one
/// an entry of `deny` matches, and of the rest those an entry of `allow`
/// matches.
pub closed spec fn spec_admits(acl: Option<AclModel>, host: HostModel) -> bool {
    match acl {
        None => true,
        Some(acl) => if host.ip && !acl.ip_literals {
            false
        } else if spec_any_matches(acl.deny, host.name) {
            false
        } else {
            spec_any_matches(acl.allow, host.name)
        },
    }
}

/// MO-18. Whether a byte is a wildcard: `*` or `?`.
pub closed spec fn spec_is_wild(byte: u8) -> bool {
    byte == 0x2a || byte == 0x3f
}

/// MO-18. Whether a byte can stand in a DNS name or an IPv4 address: an ASCII
/// letter or digit, `-` or `.`.
pub closed spec fn spec_is_dns_byte(byte: u8) -> bool {
    ||| 0x30 <= byte <= 0x39
    ||| 0x41 <= byte <= 0x5a
    ||| 0x61 <= byte <= 0x7a
    ||| byte == 0x2d
    ||| byte == 0x2e
}

/// MO-18. Whether a byte can stand in an IPv6 address: an ASCII digit, a
/// letter from `a` to `f` in either case, `:` or `.`.
pub closed spec fn spec_is_ipv6_byte(byte: u8) -> bool {
    ||| 0x30 <= byte <= 0x39
    ||| 0x41 <= byte <= 0x46
    ||| 0x61 <= byte <= 0x66
    ||| byte == 0x3a
    ||| byte == 0x2e
}

/// MO-18. Whether an entry has the form of a DNS name or an IPv4 address with
/// wildcards.
pub closed spec fn spec_name_form(entry: Seq<u8>) -> bool {
    &&& entry.len() > 0
    &&& forall|i: int|
        0 <= i < entry.len() ==> spec_is_dns_byte(#[trigger] entry[i]) || spec_is_wild(entry[i])
}

/// MO-18. Whether an entry has the form of an IPv6 address in its brackets
/// with wildcards, where a wildcard may stand for a bracket too: it begins
/// with `[` (`0x5b`) or a wildcard and ends with `]` (`0x5d`) or one, only
/// `*` stand before a `[` and after a `]`, and every other byte is one of an
/// IPv6 address or a wildcard.
pub closed spec fn spec_bracket_form(entry: Seq<u8>) -> bool {
    &&& entry.len() > 0
    &&& entry[0] == 0x5b || spec_is_wild(entry[0])
    &&& entry.last() == 0x5d || spec_is_wild(entry.last())
    &&& forall|i: int|
        0 <= i < entry.len() ==> {
            ||| #[trigger] entry[i] == 0x5b && forall|j: int| 0 <= j < i ==> entry[j] == 0x2a
            ||| entry[i] == 0x5d && forall|j: int| i < j < entry.len() ==> entry[j] == 0x2a
            ||| spec_is_ipv6_byte(entry[i])
            ||| spec_is_wild(entry[i])
        }
}

/// MO-18. Whether an entry holds a byte that no server's name and no port
/// has: none of a DNS name's or an IPv6 address's, no wildcard and no
/// bracket.
pub closed spec fn spec_holds_foreign(entry: Seq<u8>) -> bool {
    exists|i: int|
        0 <= i < entry.len() && !spec_is_dns_byte(#[trigger] entry[i]) && !spec_is_wild(entry[i])
            && entry[i] != 0x3a && entry[i] != 0x5b && entry[i] != 0x5d
}

/// MO-18. Whether a pair of brackets has opened and closed before a place of
/// an entry.
pub closed spec fn spec_brackets_closed(entry: Seq<u8>, at: int) -> bool {
    exists|i: int, j: int|
        0 <= i < j < at && #[trigger] entry[i] == 0x5b && #[trigger] entry[j] == 0x5d
}

/// MO-18. Whether an entry holds what a port would be: a colon with no `[`
/// before it, or something other than a `*` after a pair of brackets.
pub closed spec fn spec_holds_port(entry: Seq<u8>) -> bool {
    exists|at: int|
        0 <= at < entry.len() && {
            ||| #[trigger] entry[at] == 0x3a && forall|i: int| 0 <= i < at ==> entry[i] != 0x5b
            ||| entry[at] != 0x2a && spec_brackets_closed(entry, at)
        }
}

/// MO-18. What is wrong with an entry; `None` for one in one of the two
/// forms.
pub closed spec fn spec_entry_fault(entry: Seq<u8>) -> Option<EntryFault> {
    if entry.len() == 0 {
        Some(EntryFault::Empty)
    } else if spec_name_form(entry) || spec_bracket_form(entry) {
        None
    } else if !spec_holds_foreign(entry) && spec_holds_port(entry) {
        Some(EntryFault::Port)
    } else {
        Some(EntryFault::Character)
    }
}

/// MO-18. Whether these bytes could be the name of a server, without its
/// port, as the Matrix specification writes one: a DNS name or an IPv4
/// address, or an IPv6 address in brackets. It is wider than the
/// specification, which also bounds the length.
pub open spec fn spec_could_be_host(name: Seq<u8>) -> bool {
    ||| name.len() > 0 && forall|i: int|
        0 <= i < name.len() ==> spec_is_dns_byte(#[trigger] name[i])
    ||| {
        &&& name.len() >= 2
        &&& name[0] == 0x5b
        &&& name[name.len() - 1] == 0x5d
        &&& forall|i: int| 0 < i < name.len() - 1 ==> spec_is_ipv6_byte(#[trigger] name[i])
    }
}

/// MO-19. Whether two entries are the same but for the case of ASCII letters.
pub closed spec fn spec_same_entry(one: Seq<u8>, other: Seq<u8>) -> bool {
    &&& one.len() == other.len()
    &&& forall|i: int|
        0 <= i < one.len() ==> spec_folded(#[trigger] one[i]) == spec_folded(other[i])
}

/// MO-19. Whether a list holds an entry, in any case.
pub closed spec fn spec_holds(entries: Seq<Seq<u8>>, entry: Seq<u8>) -> bool {
    exists|i: int| 0 <= i < entries.len() && spec_same_entry(#[trigger] entries[i], entry)
}

/// MO-19. A list without the entries that `remove` holds; the others keep
/// their order.
pub closed spec fn spec_without(entries: Seq<Seq<u8>>, remove: Seq<Seq<u8>>) -> Seq<Seq<u8>> {
    entries.filter(|entry: Seq<u8>| !spec_holds(remove, entry))
}

/// MO-19, in other words than `spec_without`: whether `kept` is what stays of
/// a list. `places` holds the places of exactly the entries that `remove`
/// does not hold, in their order, and `kept` those entries as they were.
pub open spec fn spec_stays(
    entries: Seq<Seq<u8>>,
    remove: Seq<Seq<u8>>,
    kept: Seq<Seq<u8>>,
    places: Seq<int>,
) -> bool {
    &&& kept.len() == places.len()
    &&& forall|k: int|
        0 <= k < places.len() ==> 0 <= #[trigger] places[k] < entries.len() && kept[k]
            == entries[places[k]]
    &&& forall|k: int, l: int|
        0 <= k < l < places.len() ==> #[trigger] places[k] < #[trigger] places[l]
    &&& forall|at: int|
        0 <= at < entries.len() ==> (#[trigger] places.contains(at) <==> !spec_holds(
            remove,
            entries[at],
        ))
}

/// MO-19. A list with the entries of `add` after it, one after another, each
/// unless the list holds it by then.
pub closed spec fn spec_with(entries: Seq<Seq<u8>>, add: Seq<Seq<u8>>) -> Seq<Seq<u8>>
    decreases add.len(),
{
    if add.len() == 0 {
        entries
    } else {
        let before = spec_with(entries, add.drop_last());
        if spec_holds(before, add.last()) {
            before
        } else {
            before.push(add.last())
        }
    }
}

/// MO-19. The edit of nothing.
pub open spec fn spec_no_edit() -> AclEditModel {
    AclEditModel {
        allow_add: seq![],
        allow_remove: seq![],
        deny_add: seq![],
        deny_remove: seq![],
        ip_literals: None,
    }
}

/// MO-19. The list an edit starts from: the room's own, and for a room
/// without one the list that means the same, `*` allowed, nothing denied and
/// IP addresses let in.
pub closed spec fn spec_held(acl: Option<AclModel>) -> AclModel {
    match acl {
        Some(acl) => acl,
        None => AclModel { allow: seq![seq![0x2a]], deny: seq![], ip_literals: true },
    }
}

/// MO-19. A list after an edit: in each half the removals first and then the
/// additions.
pub closed spec fn spec_edited(acl: Option<AclModel>, edit: AclEditModel) -> AclModel {
    let held = spec_held(acl);
    AclModel {
        allow: spec_with(spec_without(held.allow, edit.allow_remove), edit.allow_add),
        deny: spec_with(spec_without(held.deny, edit.deny_remove), edit.deny_add),
        ip_literals: match edit.ip_literals {
            Some(ip_literals) => ip_literals,
            None => held.ip_literals,
        },
    }
}

/// MO-20. Whether a list newly shuts a server out: the room lets it in now,
/// and the list would not.
pub closed spec fn spec_newly_out(acl: Option<AclModel>, new: AclModel, host: HostModel) -> bool {
    spec_admits(acl, host) && !spec_admits(Some(new), host)
}

/// The bytes of each entry of a list.
pub open spec fn spec_entries(entries: Seq<Vec<u8>>) -> Seq<Seq<u8>> {
    entries.map_values(|entry: Vec<u8>| entry@)
}

/// The room's list as the specification reads it.
pub open spec fn spec_acl(acl: Option<&ServerAcl>) -> Option<AclModel> {
    match acl {
        Some(acl) => Some(acl@),
        None => None,
    }
}

/// A server access list, as the room's state holds it or as an edit leaves
/// it. Entries are the bytes of the event's strings.
pub struct ServerAcl {
    /// The entries whose servers are let in.
    pub allow: Vec<Vec<u8>>,
    /// The entries whose servers are kept out, allowed or not.
    pub deny: Vec<Vec<u8>>,
    /// Whether servers named by an IP address are let in at all.
    pub ip_literals: bool,
}

/// A [`ServerAcl`] as the specification reads it.
#[verifier::ext_equal]
pub ghost struct AclModel {
    /// The entries whose servers are let in.
    pub allow: Seq<Seq<u8>>,
    /// The entries whose servers are kept out.
    pub deny: Seq<Seq<u8>>,
    /// Whether servers named by an IP address are let in at all.
    pub ip_literals: bool,
}

impl View for ServerAcl {
    type V = AclModel;

    open spec fn view(&self) -> AclModel {
        AclModel {
            allow: spec_entries(self.allow@),
            deny: spec_entries(self.deny@),
            ip_literals: self.ip_literals,
        }
    }
}

/// A server that may take part in a room.
pub struct Host {
    /// Its name without the port; an IPv6 address with its brackets.
    pub name: Vec<u8>,
    /// Whether the name is an IP address.
    pub ip: bool,
}

/// A [`Host`] as the specification reads it.
#[verifier::ext_equal]
pub ghost struct HostModel {
    /// Its name.
    pub name: Seq<u8>,
    /// Whether the name is an IP address.
    pub ip: bool,
}

impl View for Host {
    type V = HostModel;

    open spec fn view(&self) -> HostModel {
        HostModel { name: self.name@, ip: self.ip }
    }
}

/// What an edit changes in a list. Everything else stays.
pub struct AclEdit {
    /// The entries to add to `allow`.
    pub allow_add: Vec<Vec<u8>>,
    /// The entries to take out of `allow`.
    pub allow_remove: Vec<Vec<u8>>,
    /// The entries to add to `deny`.
    pub deny_add: Vec<Vec<u8>>,
    /// The entries to take out of `deny`.
    pub deny_remove: Vec<Vec<u8>>,
    /// What `ip_literals` is set to; `None` leaves it.
    pub ip_literals: Option<bool>,
}

/// An [`AclEdit`] as the specification reads it.
#[verifier::ext_equal]
pub ghost struct AclEditModel {
    /// The entries to add to `allow`.
    pub allow_add: Seq<Seq<u8>>,
    /// The entries to take out of `allow`.
    pub allow_remove: Seq<Seq<u8>>,
    /// The entries to add to `deny`.
    pub deny_add: Seq<Seq<u8>>,
    /// The entries to take out of `deny`.
    pub deny_remove: Seq<Seq<u8>>,
    /// What `ip_literals` is set to.
    pub ip_literals: Option<bool>,
}

impl View for AclEdit {
    type V = AclEditModel;

    open spec fn view(&self) -> AclEditModel {
        AclEditModel {
            allow_add: spec_entries(self.allow_add@),
            allow_remove: spec_entries(self.allow_remove@),
            deny_add: spec_entries(self.deny_add@),
            deny_remove: spec_entries(self.deny_remove@),
            ip_literals: self.ip_literals,
        }
    }
}

/// What is wrong with an entry as typed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EntryFault {
    /// It is empty.
    Empty,
    /// It has a port, or is an IPv6 address without its brackets.
    Port,
    /// It holds a character that no server's name has there, or lacks a
    /// bracket.
    Character,
}

/// The room's member servers as the specification reads them.
pub open spec fn spec_hosts(servers: Seq<Host>) -> Seq<HostModel> {
    servers.map_values(|server: Host| server@)
}

/// What the user agreed to about an edit of a server access list.
pub struct ServersAgreed {
    /// The room the question was about.
    pub room: u64,
    /// The names of the servers that would be shut out.
    pub names: Vec<Vec<u8>>,
}

/// A [`ServersAgreed`] as the specification reads it.
#[verifier::ext_equal]
pub ghost struct ServersAgreedModel {
    /// The room the question was about.
    pub room: u64,
    /// The names of the servers that would be shut out.
    pub names: Seq<Seq<u8>>,
}

impl View for ServersAgreed {
    type V = ServersAgreedModel;

    open spec fn view(&self) -> ServersAgreedModel {
        ServersAgreedModel { room: self.room, names: spec_entries(self.names@) }
    }
}

/// The agreement as the specification reads it.
pub open spec fn spec_agreed(agreed: Option<&ServersAgreed>) -> Option<ServersAgreedModel> {
    match agreed {
        Some(agreed) => Some(agreed@),
        None => None,
    }
}

/// One of the two halves of a list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AclHalf {
    /// `allow`.
    Allow,
    /// `deny`.
    Deny,
}

/// MO-18. The first entry with a fault, by its place, and the fault.
pub closed spec fn spec_first_fault(entries: Seq<Seq<u8>>) -> Option<(int, EntryFault)>
    decreases entries.len(),
{
    if entries.len() == 0 {
        None
    } else {
        let before = spec_first_fault(entries.drop_last());
        match (before, spec_entry_fault(entries.last())) {
            (Some(_), _) => before,
            (None, Some(fault)) => Some((entries.len() - 1, fault)),
            (None, None) => None,
        }
    }
}

/// MO-18 and MO-23. The first addition with a fault: its half, its place among
/// that half's additions and the fault, those to `allow` before those to
/// `deny`.
pub closed spec fn spec_faulty(edit: AclEditModel) -> Option<(AclHalf, int, EntryFault)> {
    match (spec_first_fault(edit.allow_add), spec_first_fault(edit.deny_add)) {
        (Some((at, fault)), _) => Some((AclHalf::Allow, at, fault)),
        (None, Some((at, fault))) => Some((AclHalf::Deny, at, fault)),
        (None, None) => None,
    }
}

/// MO-20. The places of the servers a list newly shuts out, rising.
pub closed spec fn spec_all_newly_out(
    acl: Option<AclModel>,
    new: AclModel,
    servers: Seq<HostModel>,
) -> Seq<int>
    decreases servers.len(),
{
    if servers.len() == 0 {
        seq![]
    } else {
        let before = spec_all_newly_out(acl, new, servers.drop_last());
        if spec_newly_out(acl, new, servers.last()) {
            before.push(servers.len() - 1)
        } else {
            before
        }
    }
}

/// MO-23. Whether nobody is newly shut out, or the user agreed for this room
/// to every server that is, by its name.
pub closed spec fn spec_acl_answered(
    room: u64,
    servers: Seq<HostModel>,
    out: Seq<int>,
    agreed: Option<ServersAgreedModel>,
) -> bool {
    ||| out.len() == 0
    ||| agreed matches Some(agreed) && agreed.room == room && forall|k: int|
        0 <= k < out.len() ==> agreed.names.contains(servers[#[trigger] out[k]].name)
}

/// MO-18 to MO-20 and MO-23. What an edit of the list leads to.
pub closed spec fn spec_acl_step(room: u64, facts: AclFacts) -> AclStepModel {
    let new = spec_edited(facts.acl, facts.edit);
    let out = spec_all_newly_out(facts.acl, new, facts.servers);
    let faulty = spec_faulty(facts.edit);
    if !facts.own.joined {
        AclStepModel::Refuse(EditRefusal::NotInRoom)
    } else if !super::spec_reaches(facts.own.power, facts.needed) {
        AclStepModel::Refuse(EditRefusal::Level(facts.needed))
    } else if faulty is Some {
        AclStepModel::Entry((faulty->0).0, (faulty->0).1, (faulty->0).2)
    } else if new =~~= spec_held(facts.acl) {
        AclStepModel::Refuse(EditRefusal::Unchanged)
    } else if !spec_admits(Some(new), facts.host) {
        AclStepModel::ShutsOutOwn
    } else if !spec_acl_answered(room, facts.servers, out, facts.agreed) {
        AclStepModel::Ask(out)
    } else {
        AclStepModel::Do(AclChange { room, list: new })
    }
}

/// What an [`AclPermit`] names.
#[verifier::ext_equal]
pub ghost struct AclChange {
    /// The room.
    pub room: u64,
    /// The list it gets.
    pub list: AclModel,
}

/// The facts [`acl_step`] was given, besides the room.
#[verifier::ext_equal]
pub ghost struct AclFacts {
    /// The account in the room.
    pub own: Own,
    /// The level the room asks for.
    pub needed: i64,
    /// The list the room held.
    pub acl: Option<AclModel>,
    /// The edit.
    pub edit: AclEditModel,
    /// The account's own server.
    pub host: HostModel,
    /// The servers of the room's members.
    pub servers: Seq<HostModel>,
    /// What the user had agreed to.
    pub agreed: Option<ServersAgreedModel>,
}

/// What an edit of the list leads to, as the specification reads it: an
/// [`AclStep`] with what its permit names in the permit's place.
#[verifier::ext_equal]
pub ghost enum AclStepModel {
    /// [`AclStep::Refuse`].
    Refuse(EditRefusal),
    /// [`AclStep::Entry`].
    Entry(AclHalf, int, EntryFault),
    /// [`AclStep::ShutsOutOwn`].
    ShutsOutOwn,
    /// [`AclStep::Ask`].
    Ask(Seq<int>),
    /// [`AclStep::Do`].
    Do(AclChange),
}

/// The permission to give one room one server access list. Its fields are
/// private and it cannot be copied: the only way to one is [`acl_step`], and
/// the call that sends the event takes it by value.
pub struct AclPermit {
    /// The room.
    room: u64,
    /// The list as edited.
    list: ServerAcl,
    /// The facts the permit was issued under. It is ghost state, erased from
    /// the built code.
    _issued: Ghost<AclFacts>,
}

impl View for AclPermit {
    type V = AclChange;

    closed spec fn view(&self) -> AclChange {
        AclChange { room: self.room, list: self.list@ }
    }
}

impl AclPermit {
    /// The facts this permit was issued under.
    pub closed spec fn issued_under(self) -> AclFacts {
        self._issued@
    }

    /// MO-23. The facts the permit was issued under lead to the list it holds.
    #[verifier::type_invariant]
    spec fn issued_for_this_list(self) -> bool {
        spec_acl_step(self.room, self._issued@) == AclStepModel::Do(self@)
    }

    /// The room that gets the list. The call that takes the permit checks that
    /// it writes to this room.
    ///
    /// MO-23: the permit satisfies its invariant.
    pub fn room(&self) -> (room: u64)
        ensures
            room == self@.room,
            spec_acl_step(room, self.issued_under()) == AclStepModel::Do(self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.room
    }

    /// The list to send.
    ///
    /// MO-23: it is the room's list with the edit applied, and it lets the
    /// account's own server in.
    pub fn list(&self) -> (list: &ServerAcl)
        ensures
            list@ == self@.list,
            list@ == spec_edited(self.issued_under().acl, self.issued_under().edit),
            spec_admits(Some(list@), self.issued_under().host),
    {
        proof {
            use_type_invariant(self);
        }
        &self.list
    }
}

/// What an edit of the list leads to. It is not `Copy` and not `Clone`, since
/// it may carry a permit.
pub enum AclStep {
    /// Nothing is sent, and the user is told why.
    Refuse(EditRefusal),
    /// Nothing is sent: no server's name could match the entry at this place
    /// among the additions to this half. It is the first such one, those to
    /// `allow` before those to `deny`.
    Entry(AclHalf, usize, EntryFault),
    /// Nothing is sent: the list would not let the account's own server in, and
    /// no answer of the user's sends it.
    ShutsOutOwn,
    /// Nothing is sent yet: the user is asked first. The places of the servers
    /// that would newly be shut out, rising. The same edit comes again when
    /// they agree, with those servers' names in a [`ServersAgreed`].
    Ask(Vec<usize>),
    /// Send the list the permit holds.
    Do(AclPermit),
}

impl View for AclStep {
    type V = AclStepModel;

    closed spec fn view(&self) -> AclStepModel {
        match self {
            AclStep::Refuse(refusal) => AclStepModel::Refuse(*refusal),
            AclStep::Entry(half, at, fault) => AclStepModel::Entry(*half, *at as int, *fault),
            AclStep::ShutsOutOwn => AclStepModel::ShutsOutOwn,
            AclStep::Ask(out) => AclStepModel::Ask(out@.map_values(|at: usize| at as int)),
            AclStep::Do(permit) => AclStepModel::Do(permit@),
        }
    }
}

/// `*`, any run of bytes.
const STAR: u8 = 0x2a;

/// `?`, any one byte.
const ANY: u8 = 0x3f;

/// A byte in lower case, as `spec_folded`.
fn folded(byte: u8) -> (lower: u8)
    ensures
        lower == spec_folded(byte),
{
    match byte {
        0x41..=0x5a => byte + 0x20,
        _ => byte,
    }
}

/// Where `glob_matches` stands: `at` in the entry and `taken` in the name,
/// and the last `*` it met, as the place after it and how much of the name was
/// taken when what follows it was tried last. Since then each byte of the
/// entry took one of the name.
spec fn spec_on_its_way(
    pattern: Seq<u8>,
    name: Seq<u8>,
    at: int,
    taken: int,
    star: Option<(usize, usize)>,
) -> bool {
    &&& 0 <= at <= pattern.len()
    &&& 0 <= taken <= name.len()
    &&& star matches Some((after, from)) ==> {
        &&& 1 <= after <= at
        &&& pattern[after - 1] == 0x2a
        &&& taken - from == at - after
        &&& forall|i: int| after <= i < at ==> #[trigger] pattern[i] != 0x2a
    }
}

/// Whether a match is still possible from where `glob_matches` stands: what
/// is left of the entry matches what is left of the name, or the last `*`
/// takes more than it was tried with.
#[verifier::opaque]
spec fn spec_still_matches(
    pattern: Seq<u8>,
    name: Seq<u8>,
    at: int,
    taken: int,
    star: Option<(usize, usize)>,
) -> bool {
    ||| spec_glob(pattern.skip(at), name.skip(taken))
    ||| {
        &&& star matches Some((after, from))
        &&& from < name.len()
        &&& spec_glob(pattern.skip(after - 1), name.skip(from + 1))
    }
}

/// Says whether an entry matches a server's name, both without a port.
///
/// - MO-16: `*` stands for any run of bytes, none included, `?` for exactly
///   one byte, and every other byte for itself, an ASCII letter in either
///   case. The entry matches the whole name and never a part of it.
/// - It takes about as many steps as the entry's length times the name's, for
///   any entry. That is not proved.
/// - MO-21: the function has no precondition and never panics.
fn glob_matches(pattern: &[u8], name: &[u8]) -> (matches: bool)
    ensures
        matches == spec_glob(pattern@, name@),
        // Again, without the recursion.
        matches <==> exists|ends: Seq<int>| #[trigger] spec_shares(pattern@, name@, ends),
{
    hide(spec_glob);
    let mut at: usize = 0;
    let mut taken: usize = 0;
    // The last `*` met: the place after it in the entry, and how much of the
    // name was taken when what follows it was tried last. When that fails,
    // the `*` takes one byte more. An earlier `*` never has to take more:
    // whatever it could take, the later one can take instead.
    let mut star: Option<(usize, usize)> = None;
    proof {
        lemma_matching_begins(pattern@, name@);
        lemma_mo16_a_match_shares_the_name_out(pattern@, name@);
    }
    while taken < name.len()
        invariant
            spec_on_its_way(pattern@, name@, at as int, taken as int, star),
            spec_glob(pattern@, name@) == spec_still_matches(
                pattern@,
                name@,
                at as int,
                taken as int,
                star,
            ),
            spec_glob(pattern@, name@) <==> exists|ends: Seq<int>| #[trigger]
                spec_shares(pattern@, name@, ends),
        decreases
                name@.len() + 1 - (match star {
                    Some((_, from)) => from + 1,
                    None => 0,
                }),
                pattern@.len() - at,
    {
        if at < pattern.len() && pattern[at] == STAR {
            proof {
                lemma_matching_meets_a_star(pattern@, name@, at, taken, star);
            }
            star = Some((at + 1, taken));
            at += 1;
        } else if at < pattern.len() && (pattern[at] == ANY || folded(pattern[at]) == folded(
            name[taken],
        )) {
            proof {
                lemma_matching_takes_a_byte(pattern@, name@, at, taken, star);
            }
            at += 1;
            taken += 1;
        } else {
            proof {
                lemma_matching_goes_back(pattern@, name@, at, taken, star);
            }
            let Some((after, from)) = star else {
                return false;
            };
            star = Some((after, from + 1));
            at = after;
            taken = from + 1;
        }
    }
    proof {
        lemma_matching_took_the_name(pattern@, name@, at, taken, star);
    }
    while at < pattern.len() && pattern[at] == STAR
        invariant
            at <= pattern@.len(),
            spec_glob(pattern@, name@) == spec_glob(pattern@.skip(at as int), seq![]),
            spec_glob(pattern@, name@) <==> exists|ends: Seq<int>| #[trigger]
                spec_shares(pattern@, name@, ends),
        decreases pattern@.len() - at,
    {
        proof {
            lemma_matching_nothing_more(pattern@, at as int);
        }
        at += 1;
    }
    proof {
        lemma_matching_nothing_more(pattern@, at as int);
    }
    at == pattern.len()
}

/// Whether an entry of a list matches a name, as `spec_any_matches`.
fn any_matches(entries: &[Vec<u8>], name: &[u8]) -> (matched: bool)
    ensures
        matched == spec_any_matches(spec_entries(entries@), name@),
        matched <==> exists|i: int|
            0 <= i < entries@.len() && spec_glob(#[trigger] entries@[i]@, name@),
{
    let ghost all = spec_entries(entries@);
    let mut at: usize = 0;
    while at < entries.len()
        invariant
            at <= entries@.len(),
            all == spec_entries(entries@),
            forall|i: int| 0 <= i < at ==> !spec_glob(#[trigger] entries@[i]@, name@),
        decreases entries@.len() - at,
    {
        if glob_matches(&entries[at], name) {
            assert(all[at as int] == entries@[at as int]@);
            return true;
        }
        at += 1;
    }
    assert forall|i: int| 0 <= i < all.len() implies !spec_glob(#[trigger] all[i], name@) by {
        assert(all[i] == entries@[i]@);
    }
    false
}

/// Says whether a list lets a server in; `None` is a room without a list.
///
/// - MO-17: a room without a list lets every server in. A list lets a server
///   in exactly when it is not named by an IP address or those are let in, no
///   entry of `deny` matches it, and an entry of `allow` does.
/// - MO-21: the function has no precondition and never panics.
pub fn admits(acl: Option<&ServerAcl>, host: &Host) -> (admitted: bool)
    ensures
        admitted == spec_admits(spec_acl(acl), host@),
        acl is None ==> admitted,
        acl matches Some(list) ==> (admitted <==> {
            &&& host.ip ==> list.ip_literals
            &&& forall|i: int|
                0 <= i < list.deny@.len() ==> !spec_glob(#[trigger] list.deny@[i]@, host.name@)
            &&& exists|i: int|
                0 <= i < list.allow@.len() && spec_glob(#[trigger] list.allow@[i]@, host.name@)
        }),
{
    match acl {
        None => true,
        Some(list) => (list.ip_literals || !host.ip) && !any_matches(&list.deny, &host.name)
            && any_matches(&list.allow, &host.name),
    }
}

/// Whether a byte is a wildcard, as `spec_is_wild`.
fn is_wild(byte: u8) -> (wild: bool)
    ensures
        wild == spec_is_wild(byte),
{
    byte == STAR || byte == ANY
}

/// Whether a byte can stand in a DNS name or an IPv4 address, as
/// `spec_is_dns_byte`.
fn is_dns_byte(byte: u8) -> (dns: bool)
    ensures
        dns == spec_is_dns_byte(byte),
{
    matches!(byte, 0x30..=0x39 | 0x41..=0x5a | 0x61..=0x7a | 0x2d | 0x2e)
}

/// Whether a byte can stand in an IPv6 address, as `spec_is_ipv6_byte`.
fn is_ipv6_byte(byte: u8) -> (ipv6: bool)
    ensures
        ipv6 == spec_is_ipv6_byte(byte),
{
    matches!(byte, 0x30..=0x39 | 0x41..=0x46 | 0x61..=0x66 | 0x3a | 0x2e)
}

/// Whether an entry has the form of a DNS name, as `spec_name_form`.
fn is_name_form(entry: &[u8]) -> (form: bool)
    ensures
        form == spec_name_form(entry@),
{
    let mut at: usize = 0;
    while at < entry.len()
        invariant
            at <= entry@.len(),
            forall|i: int|
                0 <= i < at ==> spec_is_dns_byte(#[trigger] entry@[i]) || spec_is_wild(entry@[i]),
        decreases entry@.len() - at,
    {
        if !is_dns_byte(entry[at]) && !is_wild(entry[at]) {
            return false;
        }
        at += 1;
    }
    !entry.is_empty()
}

/// Whether an entry has the form of an IPv6 address in its brackets, as
/// `spec_bracket_form`.
fn is_bracket_form(entry: &[u8]) -> (form: bool)
    ensures
        form == spec_bracket_form(entry@),
{
    if entry.is_empty() {
        return false;
    }
    let first = entry[0];
    let last = entry[entry.len() - 1];
    if first != 0x5b && !is_wild(first) || last != 0x5d && !is_wild(last) {
        return false;
    }
    let mut only_stars = true;
    let mut closed = false;
    let ghost mut close: int = 0;
    let mut at: usize = 0;
    while at < entry.len()
        invariant
            at <= entry@.len(),
            entry@.len() > 0,
            entry@[0] == 0x5b || spec_is_wild(entry@[0]),
            entry@.last() == 0x5d || spec_is_wild(entry@.last()),
            only_stars <==> forall|i: int| 0 <= i < at ==> #[trigger] entry@[i] == 0x2a,
            closed ==> 0 <= close < at && entry@[close] == 0x5d,
            !closed ==> forall|i: int| 0 <= i < at ==> #[trigger] entry@[i] != 0x5d,
            forall|i: int|
                0 <= i < at ==> {
                    ||| #[trigger] entry@[i] == 0x5b && forall|j: int|
                        0 <= j < i ==> entry@[j] == 0x2a
                    ||| entry@[i] == 0x5d && forall|j: int| i < j < at ==> entry@[j] == 0x2a
                    ||| spec_is_ipv6_byte(entry@[i])
                    ||| spec_is_wild(entry@[i])
                },
        decreases entry@.len() - at,
    {
        let byte = entry[at];
        if closed && byte != STAR {
            assert(entry@[close] == 0x5d && entry@[at as int] != 0x2a);
            return false;
        }
        if byte == 0x5b {
            if !only_stars {
                return false;
            }
        } else if byte == 0x5d {
            proof {
                close = at as int;
            }
            closed = true;
        } else if !is_ipv6_byte(byte) && !is_wild(byte) {
            return false;
        }
        only_stars = only_stars && byte == STAR;
        at += 1;
    }
    true
}

/// Whether an entry holds a byte that no name and no port has, as
/// `spec_holds_foreign`.
fn holds_foreign(entry: &[u8]) -> (foreign: bool)
    ensures
        foreign == spec_holds_foreign(entry@),
{
    let mut at: usize = 0;
    while at < entry.len()
        invariant
            at <= entry@.len(),
            forall|i: int|
                0 <= i < at ==> spec_is_dns_byte(#[trigger] entry@[i]) || spec_is_wild(entry@[i])
                    || entry@[i] == 0x3a || entry@[i] == 0x5b || entry@[i] == 0x5d,
        decreases entry@.len() - at,
    {
        let byte = entry[at];
        if !is_dns_byte(byte) && !is_wild(byte) && !matches!(byte, 0x3a | 0x5b | 0x5d) {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether an entry holds what a port would be, as `spec_holds_port`.
fn holds_port(entry: &[u8]) -> (port: bool)
    ensures
        port == spec_holds_port(entry@),
{
    let mut opened = false;
    let mut closed = false;
    let mut at: usize = 0;
    while at < entry.len()
        invariant
            at <= entry@.len(),
            opened <==> exists|i: int| 0 <= i < at && #[trigger] entry@[i] == 0x5b,
            closed <==> spec_brackets_closed(entry@, at as int),
            forall|k: int|
                0 <= k < at ==> !{
                    ||| #[trigger] entry@[k] == 0x3a && forall|i: int|
                        0 <= i < k ==> entry@[i] != 0x5b
                    ||| entry@[k] != 0x2a && spec_brackets_closed(entry@, k)
                },
        decreases entry@.len() - at,
    {
        let byte = entry[at];
        if byte == 0x3a && !opened || byte != STAR && closed {
            return true;
        }
        proof {
            let next = at + 1;
            if opened && byte == 0x5d {
                let i = choose|i: int| 0 <= i < at && #[trigger] entry@[i] == 0x5b;
                assert(entry@[i] == 0x5b && entry@[at as int] == 0x5d);
                assert(spec_brackets_closed(entry@, next));
            }
        }
        closed = closed || opened && byte == 0x5d;
        opened = opened || byte == 0x5b;
        at += 1;
    }
    false
}

/// Says what is wrong with an entry as typed; `None` when something written
/// like a server's name, of whatever length, could match it.
///
/// - MO-18: an entry has a fault exactly when nothing written like a server's
///   name can match it (`lemma_mo18_a_fault_is_an_entry_no_host_matches`).
///   The specification's bounds on the length are not looked at: `[1]` and a
///   name of 300 letters match nobody and are no fault. It is `Empty` when
///   nothing was typed; `Port` when it has a colon outside brackets, or
///   something after them, and no character that is wrong anywhere; and
///   `Character` otherwise.
/// - MO-21: the function has no precondition and never panics.
pub fn entry_fault(entry: &[u8]) -> (fault: Option<EntryFault>)
    ensures
        fault == spec_entry_fault(entry@),
        fault == Some(EntryFault::Empty) <==> entry@.len() == 0,
        // The entries people mostly type.
        entry@.len() > 0 && (forall|i: int|
            0 <= i < entry@.len() ==> spec_is_dns_byte(#[trigger] entry@[i]) || entry@[i] == 0x2a)
            ==> fault is None,
{
    if entry.is_empty() {
        Some(EntryFault::Empty)
    } else if is_name_form(entry) || is_bracket_form(entry) {
        None
    } else if !holds_foreign(entry) && holds_port(entry) {
        Some(EntryFault::Port)
    } else {
        Some(EntryFault::Character)
    }
}

/// Whether two entries are the same but for the case of ASCII letters, as
/// `spec_same_entry`.
fn same_entry(one: &[u8], other: &[u8]) -> (same: bool)
    ensures
        same == spec_same_entry(one@, other@),
{
    if one.len() != other.len() {
        return false;
    }
    let mut at: usize = 0;
    while at < one.len()
        invariant
            one@.len() == other@.len(),
            at <= one@.len(),
            forall|i: int|
                0 <= i < at ==> spec_folded(#[trigger] one@[i]) == spec_folded(other@[i]),
        decreases one@.len() - at,
    {
        if folded(one[at]) != folded(other[at]) {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether a list holds an entry in any case, as `spec_holds`.
fn holds(entries: &[Vec<u8>], entry: &[u8]) -> (held: bool)
    ensures
        held == spec_holds(spec_entries(entries@), entry@),
{
    let ghost all = spec_entries(entries@);
    let mut at: usize = 0;
    while at < entries.len()
        invariant
            at <= entries@.len(),
            all == spec_entries(entries@),
            forall|i: int| 0 <= i < at ==> !spec_same_entry(#[trigger] all[i], entry@),
        decreases entries@.len() - at,
    {
        assert(all[at as int] == entries@[at as int]@);
        if same_entry(&entries[at], entry) {
            return true;
        }
        at += 1;
    }
    false
}

/// A copy of an entry.
fn copy_of(entry: &[u8]) -> (copy: Vec<u8>)
    ensures
        copy@ == entry@,
{
    let mut copy: Vec<u8> = Vec::with_capacity(entry.len());
    let mut at: usize = 0;
    while at < entry.len()
        invariant
            at <= entry@.len(),
            copy@ =~= entry@.take(at as int),
        decreases entry@.len() - at,
    {
        copy.push(entry[at]);
        at += 1;
    }
    assert(copy@ =~= entry@);
    copy
}

/// A list without the entries that `remove` holds, as `spec_without`.
fn without(entries: &[Vec<u8>], remove: &[Vec<u8>]) -> (kept: Vec<Vec<u8>>)
    ensures
        spec_entries(kept@) == spec_without(spec_entries(entries@), spec_entries(remove@)),
{
    let ghost all = spec_entries(entries@);
    let ghost gone = spec_entries(remove@);
    let mut kept: Vec<Vec<u8>> = Vec::new();
    let mut at: usize = 0;
    proof {
        lemma_without_nothing(gone);
        assert(all.take(0) =~= seq![]);
    }
    while at < entries.len()
        invariant
            at <= entries@.len(),
            all == spec_entries(entries@),
            gone == spec_entries(remove@),
            spec_entries(kept@) =~= spec_without(all.take(at as int), gone),
        decreases entries@.len() - at,
    {
        proof {
            assert(all.take(at + 1) =~= all.take(at as int).push(entries@[at as int]@));
            lemma_without_push(all.take(at as int), entries@[at as int]@, gone);
        }
        if !holds(remove, &entries[at]) {
            kept.push(copy_of(&entries[at]));
        }
        at += 1;
    }
    assert(all.take(at as int) =~= all);
    kept
}

/// A list with each addition it does not hold by then after it, as
/// `spec_with`.
fn with(entries: Vec<Vec<u8>>, add: &[Vec<u8>]) -> (list: Vec<Vec<u8>>)
    ensures
        spec_entries(list@) == spec_with(spec_entries(entries@), spec_entries(add@)),
{
    let ghost before = spec_entries(entries@);
    let ghost all = spec_entries(add@);
    let mut list = entries;
    let mut at: usize = 0;
    assert(all.take(0) =~= seq![]);
    while at < add.len()
        invariant
            at <= add@.len(),
            all == spec_entries(add@),
            spec_entries(list@) =~= spec_with(before, all.take(at as int)),
        decreases add@.len() - at,
    {
        proof {
            assert(all.take(at + 1).drop_last() =~= all.take(at as int));
            assert(all.take(at + 1).last() == add@[at as int]@);
        }
        if !holds(&list, &add[at]) {
            list.push(copy_of(&add[at]));
        }
        at += 1;
    }
    assert(all.take(at as int) =~= all);
    list
}

/// The list a room without one counts as holding, as `spec_held`.
fn open_list() -> (list: ServerAcl)
    ensures
        list@ == spec_held(None),
        list.ip_literals,
{
    let list = ServerAcl { allow: vec![vec![STAR]], deny: Vec::new(), ip_literals: true };
    proof {
        assert(list.allow@[0]@ =~= seq![0x2a]);
        assert(list@.allow =~= seq![seq![0x2a]]);
        assert(list@.deny =~= seq![]);
    }
    list
}

/// Applies an edit to a list.
fn edited_list(held: &ServerAcl, edit: &AclEdit) -> (new: ServerAcl)
    ensures
        new@ == spec_edited(Some(held@), edit@),
        new.ip_literals == match edit.ip_literals {
            Some(ip_literals) => ip_literals,
            None => held.ip_literals,
        },
{
    ServerAcl {
        allow: with(without(&held.allow, &edit.allow_remove), &edit.allow_add),
        deny: with(without(&held.deny, &edit.deny_remove), &edit.deny_add),
        ip_literals: edit.ip_literals.unwrap_or(held.ip_literals),
    }
}

/// Applies an edit to the list the room holds now; `None` is a room without
/// one, which counts as `*` allowed, nothing denied and IP addresses let in.
///
/// - MO-19: in `allow` and in `deny`, first every entry that the removals
///   hold goes, in whatever case it is written; then each addition that the
///   list does not hold by then comes after it, in the order given. The
///   entries that stay keep their order and their spelling. `ip_literals`
///   changes only where the edit sets it.
/// - It looks for no fault in the additions; [`acl_step`] does.
/// - MO-21: the function has no precondition and never panics.
pub fn edited(acl: Option<&ServerAcl>, edit: &AclEdit) -> (new: ServerAcl)
    ensures
        new@ == spec_edited(spec_acl(acl), edit@),
        new.ip_literals == match (edit.ip_literals, acl) {
            (Some(ip_literals), _) => ip_literals,
            (None, Some(list)) => list.ip_literals,
            (None, None) => true,
        },
{
    match acl {
        Some(held) => edited_list(held, edit),
        None => edited_list(&open_list(), edit),
    }
}

/// The first addition with a fault, as `spec_first_fault`.
fn first_fault(entries: &[Vec<u8>]) -> (faulty: Option<(usize, EntryFault)>)
    ensures
        faulty matches Some((at, fault)) ==> spec_first_fault(spec_entries(entries@)) == Some(
            (at as int, fault),
        ),
        faulty is None ==> spec_first_fault(spec_entries(entries@)) is None,
{
    let ghost all = spec_entries(entries@);
    let mut at: usize = 0;
    while at < entries.len()
        invariant
            at <= entries@.len(),
            all == spec_entries(entries@),
            forall|i: int| 0 <= i < at ==> spec_entry_fault(#[trigger] all[i]) is None,
        decreases entries@.len() - at,
    {
        assert(all[at as int] == entries@[at as int]@);
        if let Some(fault) = entry_fault(&entries[at]) {
            proof {
                lemma_first_fault(all);
            }
            return Some((at, fault));
        }
        at += 1;
    }
    proof {
        lemma_first_fault(all);
    }
    None
}

/// Whether two lists hold the same entries, spelled the same, in the same
/// order.
fn same_entries(one: &[Vec<u8>], other: &[Vec<u8>]) -> (same: bool)
    ensures
        same == (spec_entries(one@) == spec_entries(other@)),
{
    let ghost ours = spec_entries(one@);
    let ghost theirs = spec_entries(other@);
    if one.len() != other.len() {
        assert(ours.len() != theirs.len());
        return false;
    }
    let mut at: usize = 0;
    while at < one.len()
        invariant
            one@.len() == other@.len(),
            at <= one@.len(),
            ours == spec_entries(one@),
            theirs == spec_entries(other@),
            forall|i: int| 0 <= i < at ==> #[trigger] ours[i] == theirs[i],
        decreases one@.len() - at,
    {
        assert(ours[at as int] == one@[at as int]@ && theirs[at as int] == other@[at as int]@);
        if !same_bytes(&one[at], &other[at]) {
            return false;
        }
        at += 1;
    }
    assert(ours =~= theirs);
    true
}

/// Whether two lists are the same as written.
fn same_list(one: &ServerAcl, other: &ServerAcl) -> (same: bool)
    ensures
        same == (one@ =~~= other@),
{
    same_entries(&one.allow, &other.allow) && same_entries(&one.deny, &other.deny)
        && one.ip_literals == other.ip_literals
}

/// The places of the servers a list newly shuts out, as
/// `spec_all_newly_out`.
fn all_newly_out(acl: Option<&ServerAcl>, new: &ServerAcl, servers: &[Host]) -> (out: Vec<usize>)
    ensures
        spec_places(out@) == spec_all_newly_out(spec_acl(acl), new@, spec_hosts(servers@)),
{
    let ghost all = spec_hosts(servers@);
    let mut out: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    while at < servers.len()
        invariant
            at <= servers@.len(),
            all == spec_hosts(servers@),
            spec_places(out@) =~= spec_all_newly_out(spec_acl(acl), new@, all.take(at as int)),
        decreases servers@.len() - at,
    {
        proof {
            assert(all.take(at + 1).drop_last() =~= all.take(at as int));
            assert(all.take(at + 1).last() == servers@[at as int]@);
        }
        if admits(acl, &servers[at]) && !admits(Some(new), &servers[at]) {
            out.push(at);
        }
        at += 1;
    }
    assert(all.take(at as int) =~= all);
    out
}

/// Whether nobody is newly shut out, or the user agreed to every server that
/// is, as `spec_acl_answered`.
fn acl_answered(
    room: u64,
    servers: &[Host],
    out: &[usize],
    agreed: Option<&ServersAgreed>,
) -> (answered: bool)
    requires
        forall|k: int| 0 <= k < out@.len() ==> #[trigger] out@[k] < servers@.len(),
    ensures
        answered == spec_acl_answered(
            room,
            spec_hosts(servers@),
            spec_places(out@),
            spec_agreed(agreed),
        ),
{
    if out.is_empty() {
        return true;
    }
    let Some(given) = agreed else {
        return false;
    };
    if given.room != room {
        return false;
    }
    let ghost all = spec_hosts(servers@);
    let ghost places = spec_places(out@);
    let mut k: usize = 0;
    while k < out.len()
        invariant
            k <= out@.len(),
            all == spec_hosts(servers@),
            places == spec_places(out@),
            agreed == Some(given),
            forall|i: int| 0 <= i < out@.len() ==> #[trigger] out@[i] < servers@.len(),
            forall|i: int| 0 <= i < k ==> given@.names.contains(all[#[trigger] places[i]].name),
        decreases out@.len() - k,
    {
        assert(all[places[k as int]].name == servers@[out@[k as int] as int].name@);
        if !names_hold(&given.names, &servers[out[k]].name) {
            return false;
        }
        k += 1;
    }
    true
}

/// Decides what an edit of a room's server access list leads to. `needed` is
/// the level the room asks for to send `m.room.server_acl`, `acl` the list it
/// holds, read just before, `host` the account's own server, `servers` those of
/// the room's members, and `agreed` what the user agreed to, with the room they
/// were asked about.
///
/// - MO-18: `Entry` names the first addition no server's name could match, by
///   its half and its place there, those to `allow` before those to `deny`.
/// - MO-20: `Unchanged` exactly when the edited list is the one the room holds,
///   entry by entry; a room without one holds `*` allowed, nothing denied and
///   IP addresses let in. `ShutsOutOwn` when the edited list does not let the
///   account's own server in. `Ask` holds exactly the places of those `servers`
///   that the room lets in now and the edited list does not, each once, in
///   order.
/// - MO-23: of several refusals the first is given, in the order `NotInRoom`,
///   `Level`, `Entry`, `Unchanged`, `ShutsOutOwn`. An agreement answers when it
///   is for this room and holds the name of every server newly shut out, byte for byte. The permit
///   holds this room and the edited list, which lets the account's own server
///   in, and was issued under these facts.
/// - MO-21: the function has no precondition and never panics.
#[expect(clippy::too_many_arguments, reason = "each is one plain fact of the room or the ask")]
pub fn acl_step(
    room: u64,
    own: Own,
    needed: i64,
    acl: Option<&ServerAcl>,
    edit: &AclEdit,
    host: &Host,
    servers: &[Host],
    agreed: Option<&ServersAgreed>,
) -> (answer: AclStep)
    ensures
        answer@ == spec_acl_step(
            room,
            AclFacts {
                own,
                needed,
                acl: spec_acl(acl),
                edit: edit@,
                host: host@,
                servers: spec_hosts(servers@),
                agreed: spec_agreed(agreed),
            },
        ),
        // MO-23. The reasons before the list is looked at.
        answer == AclStep::Refuse(EditRefusal::NotInRoom) <==> !own.joined,
        answer == AclStep::Refuse(EditRefusal::Level(needed)) <==> own.joined && own.power is Level
            && own.power->Level_0 < needed,
        // MO-18. The first addition with a fault; past it there is none.
        answer matches AclStep::Entry(half, at, fault) ==> {
            let added = match half {
                AclHalf::Allow => edit.allow_add@,
                AclHalf::Deny => edit.deny_add@,
            };
            &&& at < added.len() && spec_entry_fault(added[at as int]@) == Some(fault)
            &&& forall|i: int| 0 <= i < at ==> spec_entry_fault(#[trigger] added[i]@) is None
            &&& half is Deny ==> forall|i: int|
                0 <= i < edit.allow_add@.len() ==> spec_entry_fault(
                    #[trigger] edit.allow_add@[i]@,
                ) is None
        },
        answer is ShutsOutOwn || answer is Ask || answer is Do ==> {
            &&& forall|i: int|
                0 <= i < edit.allow_add@.len() ==> spec_entry_fault(
                    #[trigger] edit.allow_add@[i]@,
                ) is None
            &&& forall|i: int|
                0 <= i < edit.deny_add@.len() ==> spec_entry_fault(
                    #[trigger] edit.deny_add@[i]@,
                ) is None
        },
        // MO-20. An edit that leaves the list as it is is neither asked about,
        // sent, nor blamed for whom the room's list shuts out.
        answer == AclStep::Refuse(EditRefusal::Unchanged) ==> spec_edited(spec_acl(acl), edit@)
            =~~= spec_held(spec_acl(acl)),
        answer is ShutsOutOwn || answer is Ask || answer is Do ==> !(spec_edited(
            spec_acl(acl),
            edit@,
        ) =~~= spec_held(spec_acl(acl))),
        // MO-20. Shutting the account's own server out is never a question.
        answer is ShutsOutOwn ==> !spec_admits(Some(spec_edited(spec_acl(acl), edit@)), host@),
        answer is Ask || answer is Do ==> spec_admits(
            Some(spec_edited(spec_acl(acl), edit@)),
            host@,
        ),
        // MO-20. Who is named.
        answer matches AclStep::Ask(out) ==> {
            let new = Some(spec_edited(spec_acl(acl), edit@));
            &&& out@.len() > 0
            &&& forall|i: usize| #[trigger]
                out@.contains(i) <==> i < servers@.len() && spec_admits(
                    spec_acl(acl),
                    servers@[i as int]@,
                ) && !spec_admits(new, servers@[i as int]@)
            &&& forall|a: int, b: int|
                0 <= a < b < out@.len() ==> #[trigger] out@[a] < #[trigger] out@[b]
            &&& forall|k: int|
                0 <= k < out@.len() ==> servers@[(#[trigger] out@[k]) as int]@ != host@
        },
        // MO-23. Without the user's word for each of them, given for this room,
        // nothing is sent.
        answer is Do ==> forall|i: int|
            0 <= i < servers@.len() && spec_admits(spec_acl(acl), (#[trigger] servers@[i])@)
                && !spec_admits(Some(spec_edited(spec_acl(acl), edit@)), servers@[i]@)
                ==> agreed is Some && agreed->0.room == room && exists|j: int|
                0 <= j < agreed->0.names@.len() && (#[trigger] agreed->0.names@[j])@
                    == servers@[i].name@,
        // MO-23. What is sent is the edited list.
        answer matches AclStep::Do(permit) ==> permit@ == (AclChange {
            room,
            list: spec_edited(spec_acl(acl), edit@),
        }) && permit.issued_under() == (AclFacts {
            own,
            needed,
            acl: spec_acl(acl),
            edit: edit@,
            host: host@,
            servers: spec_hosts(servers@),
            agreed: spec_agreed(agreed),
        }),
{
    let ghost held = spec_acl(acl);
    let ghost facts = AclFacts {
        own,
        needed,
        acl: held,
        edit: edit@,
        host: host@,
        servers: spec_hosts(servers@),
        agreed: spec_agreed(agreed),
    };
    if !own.joined {
        return AclStep::Refuse(EditRefusal::NotInRoom);
    }
    if !reaches(own.power, needed) {
        return AclStep::Refuse(EditRefusal::Level(needed));
    }
    proof {
        lemma_first_fault(edit@.allow_add);
        lemma_first_fault(edit@.deny_add);
        assert forall|i: int| 0 <= i < edit.allow_add@.len() implies edit@.allow_add[i]
            == #[trigger] edit.allow_add@[i]@ by {}
        assert forall|i: int| 0 <= i < edit.deny_add@.len() implies edit@.deny_add[i]
            == #[trigger] edit.deny_add@[i]@ by {}
    }
    if let Some((at, fault)) = first_fault(&edit.allow_add) {
        return AclStep::Entry(AclHalf::Allow, at, fault);
    }
    if let Some((at, fault)) = first_fault(&edit.deny_add) {
        return AclStep::Entry(AclHalf::Deny, at, fault);
    }
    let new = edited(acl, edit);
    let unchanged = match acl {
        Some(list) => same_list(&new, list),
        None => same_list(&new, &open_list()),
    };
    if unchanged {
        return AclStep::Refuse(EditRefusal::Unchanged);
    }
    if !admits(Some(&new), host) {
        return AclStep::ShutsOutOwn;
    }
    let out = all_newly_out(acl, &new, servers);
    let ghost all = spec_hosts(servers@);
    let ghost places = spec_all_newly_out(held, new@, all);
    proof {
        lemma_all_newly_out(held, new@, all);
        assert forall|i: int| 0 <= i < servers@.len() implies all[i]
            == #[trigger] servers@[i]@ by {}
        assert(out@.map_values(|at: usize| at as int) =~= places);
        assert forall|k: int| 0 <= k < out@.len() implies #[trigger] out@[k] < servers@.len()
            && servers@[out@[k] as int]@ != host@ by {
            assert(places[k] == out@[k]);
            assert(places.contains(places[k]));
        }
        assert forall|i: usize| #[trigger] out@.contains(i) <==> places.contains(i as int) by {
            if out@.contains(i) {
                let k = out@.index_of(i);
                assert(places[k] == i);
            }
            if places.contains(i as int) {
                let k = places.index_of(i as int);
                assert(out@[k] == i);
            }
        }
        assert forall|a: int, b: int| 0 <= a < b < out@.len() implies #[trigger] out@[a]
            < #[trigger] out@[b] by {
            assert(places[a] < places[b]);
        }
    }
    if !acl_answered(room, servers, &out, agreed) {
        return AclStep::Ask(out);
    }
    proof {
        assert forall|i: int|
            0 <= i < servers@.len() && spec_admits(held, (#[trigger] servers@[i])@) && !spec_admits(
                Some(new@),
                servers@[i]@,
            ) implies agreed is Some && agreed->0.room == room && exists|j: int|
            0 <= j < agreed->0.names@.len() && (#[trigger] agreed->0.names@[j])@
                == servers@[i].name@ by {
            assert(all[i] == servers@[i]@);
            assert(places.contains(i));
            let k = places.index_of(i);
            assert(places[k] == i);
            let names = agreed->0@.names;
            assert(names.contains(all[places[k]].name));
            let j = names.index_of(all[i].name);
            assert(agreed->0.names@[j]@ == servers@[i].name@);
        }
    }
    AclStep::Do(AclPermit { room, list: new, _issued: Ghost(facts) })
}

/// MO-16. The case of a letter, in values: `A`, `Z`, and the bytes beside
/// them, `@`, `[`, `` ` `` and `{`.
pub proof fn lemma_mo16_folding_in_values()
    ensures
        spec_folded(0x41) == 0x61,
        spec_folded(0x5a) == 0x7a,
        spec_folded(0x61) == 0x61,
        spec_folded(0x40) == 0x40,
        spec_folded(0x5b) == 0x5b,
        spec_folded(0x60) == 0x60,
        spec_folded(0x7b) == 0x7b,
        spec_folded(0x2e) == 0x2e,
        spec_folded(0xc1) == 0xc1,
{
}

/// MO-16. An entry matches a name exactly when the name can be shared out
/// among the entry's bytes.
pub proof fn lemma_mo16_a_match_shares_the_name_out(pattern: Seq<u8>, name: Seq<u8>)
    ensures
        spec_glob(pattern, name) <==> exists|ends: Seq<int>| #[trigger]
            spec_shares(pattern, name, ends),
{
    if spec_glob(pattern, name) {
        let ends = lemma_shares_of_a_match(pattern, name);
        assert(spec_shares(pattern, name, ends));
    }
    if exists|ends: Seq<int>| #[trigger] spec_shares(pattern, name, ends) {
        let ends = choose|ends: Seq<int>| #[trigger] spec_shares(pattern, name, ends);
        lemma_shares_make_a_match(pattern, name, ends);
    }
}

/// MO-16. An entry without a wildcard matches its own name, in any case, and
/// no other: not a longer one it is a part of.
pub proof fn lemma_mo16_without_wildcards_only_the_name_itself(pattern: Seq<u8>, name: Seq<u8>)
    requires
        forall|i: int|
            0 <= i < pattern.len() ==> #[trigger] pattern[i] != 0x2a && pattern[i] != 0x3f,
    ensures
        spec_glob(pattern, name) <==> {
            &&& pattern.len() == name.len()
            &&& forall|i: int|
                0 <= i < pattern.len() ==> spec_folded(#[trigger] pattern[i]) == spec_folded(
                    name[i],
                )
        },
{
    lemma_plain_entry(pattern, name);
}

/// MO-16. `*` and a rest, such as `*.evil.example`, matches exactly the names
/// that end in what the rest matches, and `*` alone matches every name.
pub proof fn lemma_mo16_a_star_takes_any_run(rest: Seq<u8>, name: Seq<u8>)
    ensures
        spec_glob(seq![0x2a], name),
        spec_glob(seq![0x2a] + rest, name) <==> exists|at: int|
            0 <= at <= name.len() && spec_glob(rest, #[trigger] name.skip(at)),
{
    lemma_star_matches_all(name);
    let entry = seq![0x2au8] + rest;
    assert(entry.skip(1) =~= rest);
    assert(entry.drop_first() =~= rest);
    if spec_glob(entry, name) {
        let at = lemma_after_a_star(entry, name, 0);
        assert(spec_glob(rest, name.skip(at)));
    }
    if exists|at: int| 0 <= at <= name.len() && spec_glob(rest, #[trigger] name.skip(at)) {
        let at = choose|at: int| 0 <= at <= name.len() && spec_glob(rest, #[trigger] name.skip(at));
        assert(spec_glob(entry, name.skip(at)));
        lemma_star_takes_more(entry, name, at);
    }
}

/// MO-16. Matching in values, with `a.b` for `evil.example`: D472's worked
/// cases among them.
pub proof fn lemma_mo16_matching_in_values()
    ensures
        ({
            let domain = seq![b'a', b'.', b'b'];
            let below = seq![b'm', b'.', b'a', b'.', b'b'];
            let beside = seq![b'x', b'a', b'.', b'b'];
            &&& spec_glob(domain, domain)
            &&& spec_glob(seq![b'A', b'.', b'b'], domain)
            &&& spec_glob(
                domain,
                seq![b'a', b'.', b'B'],
            )
            // `evil.example` does not cover `matrix.evil.example`.
            &&& !spec_glob(
                domain,
                below,
            )
            // `*.evil.example` covers it, and not `evil.example` itself.
            &&& spec_glob(seq![b'*', b'.', b'a', b'.', b'b'], below)
            &&& !spec_glob(seq![b'*', b'.', b'a', b'.', b'b'], domain)
            &&& !spec_glob(seq![b'*', b'.', b'a', b'.', b'b'], beside)
            &&& spec_glob(
                seq![b'*', b'a', b'.', b'b'],
                beside,
            )
            // The full stop is a full stop.
            &&& !spec_glob(
                domain,
                seq![b'a', b'x', b'b'],
            )
            // `?` is one byte, never none.
            &&& spec_glob(seq![b'a', b'?', b'b'], domain)
            &&& !spec_glob(seq![b'a', b'?', b'.', b'b'], domain)
            &&& !spec_glob(
                seq![b'?'],
                seq![],
            )
            // `*` is any number of bytes, none included, anywhere.
            &&& spec_glob(seq![b'a', b'*', b'.', b'b'], domain)
            &&& spec_glob(seq![b'*', b'b', b'*'], domain)
            &&& spec_glob(seq![b'*'], seq![])
            &&& !spec_glob(
                seq![b'*', b'c'],
                domain,
            )
            // Nothing matches a name but no name.
            &&& spec_glob(seq![], seq![])
            &&& !spec_glob(seq![], domain)
            // An entry with a port.
            &&& !spec_glob(seq![b'a', b'.', b'b', b':', b'1'], domain)
        }),
{
    assert(({
        let domain = seq![b'a', b'.', b'b'];
        let below = seq![b'm', b'.', b'a', b'.', b'b'];
        let beside = seq![b'x', b'a', b'.', b'b'];
        &&& spec_glob(domain, domain)
        &&& spec_glob(seq![b'A', b'.', b'b'], domain)
        &&& spec_glob(
            domain,
            seq![b'a', b'.', b'B'],
        )
        // `evil.example` does not cover `matrix.evil.example`.
        &&& !spec_glob(
            domain,
            below,
        )
        // `*.evil.example` covers it, and not `evil.example` itself.
        &&& spec_glob(seq![b'*', b'.', b'a', b'.', b'b'], below)
        &&& !spec_glob(seq![b'*', b'.', b'a', b'.', b'b'], domain)
        &&& !spec_glob(seq![b'*', b'.', b'a', b'.', b'b'], beside)
        &&& spec_glob(
            seq![b'*', b'a', b'.', b'b'],
            beside,
        )
        // The full stop is a full stop.
        &&& !spec_glob(
            domain,
            seq![b'a', b'x', b'b'],
        )
        // `?` is one byte, never none.
        &&& spec_glob(seq![b'a', b'?', b'b'], domain)
        &&& !spec_glob(seq![b'a', b'?', b'.', b'b'], domain)
        &&& !spec_glob(
            seq![b'?'],
            seq![],
        )
        // `*` is any number of bytes, none included, anywhere.
        &&& spec_glob(seq![b'a', b'*', b'.', b'b'], domain)
        &&& spec_glob(seq![b'*', b'b', b'*'], domain)
        &&& spec_glob(seq![b'*'], seq![])
        &&& !spec_glob(
            seq![b'*', b'c'],
            domain,
        )
        // Nothing matches a name but no name.
        &&& spec_glob(seq![], seq![])
        &&& !spec_glob(seq![], domain)
        // An entry with a port.
        &&& !spec_glob(seq![b'a', b'.', b'b', b':', b'1'], domain)
    })) by (compute);
}

/// MO-17. Which servers a list lets in, in the design's terms: an absent list
/// lets everyone in; one with nothing allowed lets nobody in; `deny` comes
/// before `allow`; and an IP address is let in only where they are, whatever
/// is allowed.
pub proof fn lemma_mo17_who_is_let_in(acl: AclModel, host: HostModel)
    ensures
        spec_admits(None, host),
        acl.allow.len() == 0 ==> !spec_admits(Some(acl), host),
        spec_admits(Some(AclModel { allow: acl.allow.push(seq![0x2a]), ..acl }), host) <==> {
            &&& host.ip ==> acl.ip_literals
            &&& !spec_any_matches(acl.deny, host.name)
        },
        !spec_admits(Some(AclModel { deny: acl.deny.push(seq![0x2a]), ..acl }), host),
        !spec_admits(Some(AclModel { deny: acl.deny.push(host.name), ..acl }), host),
        host.ip ==> !spec_admits(Some(AclModel { ip_literals: false, ..acl }), host),
        !host.ip ==> spec_admits(Some(AclModel { ip_literals: false, ..acl }), host) == spec_admits(
            Some(AclModel { ip_literals: true, ..acl }),
            host,
        ),
{
    let star = seq![0x2au8];
    let l = acl.allow.push(star);
    let d = acl.deny.push(star);
    let e = acl.deny.push(host.name);
    lemma_matches_itself(host.name);
    lemma_star_matches_all(host.name);
    assert(l[acl.allow.len() as int] == star);
    assert(spec_glob(l[acl.allow.len() as int], host.name));
    assert(d[acl.deny.len() as int] == star);
    assert(spec_glob(d[acl.deny.len() as int], host.name));
    assert(e[acl.deny.len() as int] == host.name);
    assert(spec_glob(e[acl.deny.len() as int], host.name));

}

/// MO-17. One more entry of `allow` shuts nobody out, one more of `deny` lets
/// nobody in, and the order of the entries does not matter.
pub proof fn lemma_mo17_more_allowed_and_more_denied(acl: AclModel, entry: Seq<u8>, host: HostModel)
    ensures
        spec_admits(Some(acl), host) ==> spec_admits(
            Some(AclModel { allow: acl.allow.push(entry), ..acl }),
            host,
        ),
        spec_admits(Some(AclModel { deny: acl.deny.push(entry), ..acl }), host) <==> spec_admits(
            Some(acl),
            host,
        ) && !spec_glob(entry, host.name),
        spec_admits(
            Some(AclModel { allow: acl.allow.reverse(), deny: acl.deny.reverse(), ..acl }),
            host,
        ) == spec_admits(Some(acl), host),
{
    let l = acl.allow.push(entry);
    let d = acl.deny.push(entry);
    assert forall|i: int| 0 <= i < acl.allow.len() implies l[i] == acl.allow[i] by {}
    if spec_any_matches(acl.allow, host.name) {
        let i = choose|i: int|
            0 <= i < acl.allow.len() && spec_glob(#[trigger] acl.allow[i], host.name);
        assert(spec_glob(l[i], host.name));
    }
    if spec_any_matches(acl.deny, host.name) {
        let i = choose|i: int|
            0 <= i < acl.deny.len() && spec_glob(#[trigger] acl.deny[i], host.name);
        assert(spec_glob(d[i], host.name));
    }
    assert(d[acl.deny.len() as int] == entry);
    lemma_reversed_matches_the_same(acl.allow, host.name);
    lemma_reversed_matches_the_same(acl.deny, host.name);

}

/// MO-18. An entry has a fault exactly when nothing written like a server's
/// name, of whatever length, can match it.
pub proof fn lemma_mo18_a_fault_is_an_entry_no_host_matches(entry: Seq<u8>)
    ensures
        spec_entry_fault(entry) is Some <==> forall|name: Seq<u8>| #[trigger]
            spec_could_be_host(name) ==> !spec_glob(entry, name),
{
    if spec_entry_fault(entry) is Some {
        assert forall|name: Seq<u8>| #[trigger] spec_could_be_host(name) implies !spec_glob(
            entry,
            name,
        ) by {
            if spec_glob(entry, name) {
                lemma_a_match_of_a_host_has_a_form(entry, name);
            }
        }
    } else {
        let name = if spec_name_form(entry) {
            lemma_a_name_form_matches(entry)
        } else {
            lemma_a_bracket_form_matches(entry)
        };
        assert(spec_could_be_host(name) && spec_glob(entry, name));
    }
}

/// MO-18. Faults in values.
pub proof fn lemma_mo18_faults_in_values()
    ensures
        ({
            let port = Some(EntryFault::Port);
            let character = Some(EntryFault::Character);
            &&& spec_entry_fault(seq![]) == Some(
                EntryFault::Empty,
            )
            // `a.b`, `*.a.b`, `*`, `?`, `A-1.b` and `1.1.1.1` are fine.
            &&& spec_entry_fault(seq![b'a', b'.', b'b']) is None
            &&& spec_entry_fault(seq![b'*', b'.', b'a', b'.', b'b']) is None
            &&& spec_entry_fault(seq![b'*']) is None
            &&& spec_entry_fault(seq![b'?']) is None
            &&& spec_entry_fault(seq![b'A', b'-', b'1', b'.', b'b']) is None
            &&& spec_entry_fault(
                seq![b'1', b'.', b'1', b'.', b'1', b'.', b'1'],
            ) is None
            // So are `[::1]`, `[2:*]`, `[2:*`, `[::1]*` and `*:*`, which match
            // IPv6 addresses.
            &&& spec_entry_fault(seq![b'[', b':', b':', b'1', b']']) is None
            &&& spec_entry_fault(seq![b'[', b'2', b':', b'*', b']']) is None
            &&& spec_entry_fault(seq![b'[', b'2', b':', b'*']) is None
            &&& spec_entry_fault(seq![b'[', b':', b':', b'1', b']', b'*']) is None
            &&& spec_entry_fault(
                seq![b'*', b':', b'*'],
            ) is None
            // `a.b:80`, `*:80`, `[::1]:80`, `[::1]80`, and `2::1` without its
            // brackets.
            &&& spec_entry_fault(seq![b'a', b'.', b'b', b':', b'8', b'0']) == port
            &&& spec_entry_fault(seq![b'*', b':', b'8', b'0']) == port
            &&& spec_entry_fault(seq![b'[', b':', b':', b'1', b']', b':', b'8', b'0']) == port
            &&& spec_entry_fault(seq![b'[', b':', b':', b'1', b']', b'8', b'0']) == port
            &&& spec_entry_fault(seq![b'2', b':', b':', b'1'])
                == port  // `a b`, `a_b`, `@a:b`, `a:
            //b`, an umlaut, `[::1`, `::1]`,
            // `[a.g]` and `a[1]`.
            &&& spec_entry_fault(seq![b'a', b' ', b'b']) == character
            &&& spec_entry_fault(seq![b'a', b'_', b'b']) == character
            &&& spec_entry_fault(seq![b'@', b'a', b':', b'b']) == character
            &&& spec_entry_fault(seq![b'a', b':', b'/', b'/', b'b']) == character
            &&& spec_entry_fault(seq![0xc3, 0xbc]) == character
            &&& spec_entry_fault(seq![b'[', b':', b':', b'1']) == character
            &&& spec_entry_fault(seq![b'[', b'a', b'.', b'g', b']']) == character
            &&& spec_entry_fault(seq![b'a', b'[', b'1', b']']) == character
        }),
{
}

/// MO-19. What a list holds after an edit, in any case: in each half what was
/// added there, whether or not it was taken out too, and what was there and
/// not taken out. An edit of nothing leaves the list as it is.
pub proof fn lemma_mo19_what_an_edited_list_holds(acl: AclModel, edit: AclEditModel, entry: Seq<u8>)
    ensures
        ({
            let new = spec_edited(Some(acl), edit);
            &&& spec_holds(new.allow, entry) <==> {
                ||| spec_holds(edit.allow_add, entry)
                ||| spec_holds(acl.allow, entry) && !spec_holds(edit.allow_remove, entry)
            }
            &&& spec_holds(new.deny, entry) <==> {
                ||| spec_holds(edit.deny_add, entry)
                ||| spec_holds(acl.deny, entry) && !spec_holds(edit.deny_remove, entry)
            }
            &&& new.ip_literals <==> edit.ip_literals == Some(true) || edit.ip_literals is None
                && acl.ip_literals
        }),
        spec_edited(Some(acl), spec_no_edit()) == acl,
{
    lemma_edited_half_holds(acl.allow, edit.allow_remove, edit.allow_add, entry);
    lemma_edited_half_holds(acl.deny, edit.deny_remove, edit.deny_add, entry);
    lemma_nothing_edited(acl.allow);
    lemma_nothing_edited(acl.deny);

}

/// MO-19. Where the entries stand after an edit. The ones that stay come
/// first, in the order and the spelling they had. The new ones follow, each
/// spelled as one of the additions, and none the same as one before it. And
/// an edit that changes nothing in a half leaves it as it is, entries held
/// twice included.
pub proof fn lemma_mo19_what_stays_stays_as_it_is(
    entries: Seq<Seq<u8>>,
    remove: Seq<Seq<u8>>,
    add: Seq<Seq<u8>>,
)
    ensures
        ({
            let kept = spec_without(entries, remove);
            let new = spec_with(kept, add);
            &&& kept.len() <= new.len() <= kept.len() + add.len()
            &&& new.take(kept.len() as int) == kept
            &&& forall|i: int|
                kept.len() <= i < new.len() ==> add.contains(#[trigger] new[i]) && !spec_holds(
                    new.take(i),
                    new[i],
                )
            &&& exists|places: Seq<int>| #[trigger] spec_stays(entries, remove, kept, places)
        }),
        spec_with(spec_without(entries, seq![]), seq![]) == entries,
{
    let kept = spec_without(entries, remove);
    lemma_what_is_added(kept, add);
    let places = lemma_places_of_what_stays(entries, remove);
    assert(spec_stays(entries, remove, kept, places));
    lemma_nothing_edited(entries);
}

/// MO-19. Edits in values, of the list `a`, `B`, `a`, `c`.
pub proof fn lemma_mo19_edits_in_values()
    ensures
        ({
            let a = seq![b'a'];
            let b = seq![b'b'];
            let big_a = seq![b'A'];
            let big_b = seq![b'B'];
            let c = seq![b'c'];
            let d = seq![b'd'];
            let entries = seq![a, big_b, a, c];
            let acl = AclModel { allow: entries, deny: seq![d], ip_literals: false };
            let after = |remove: Seq<Seq<u8>>, add: Seq<Seq<u8>>|
                spec_edited(
                    Some(acl),
                    AclEditModel { allow_remove: remove, allow_add: add, ..spec_no_edit() },
                ).allow;
            &&& after(seq![], seq![d]) =~= seq![a, big_b, a, c, d]
            &&& after(seq![], seq![b]) =~= entries
            &&& after(seq![b], seq![]) =~= seq![a, a, c]
            &&& after(seq![big_a], seq![]) =~= seq![big_b, c]
            &&& after(seq![big_b], seq![b]) =~= seq![a, a, c, b]
            &&& after(seq![d], seq![]) =~= entries
            &&& after(seq![], seq![d, seq![b'D'], b]) =~= seq![a, big_b, a, c, d]
        }),
{
    let a = seq![b'a'];
    let b = seq![b'b'];
    let big_b = seq![b'B'];
    let c = seq![b'c'];
    let d = seq![b'd'];
    let big_d = seq![b'D'];
    let entries = seq![a, big_b, a, c];
    lemma_removals_in_values();
    lemma_holds_one_byte();
    lemma_with_one_more(entries, seq![], d);
    lemma_with_one_more(entries, seq![], b);
    lemma_with_one_more(seq![a, a, c], seq![], b);
    assert(seq![d, big_d] =~= seq![d].push(big_d));
    assert(seq![d, big_d, b] =~= seq![d, big_d].push(b));
    assert(seq![a, big_b, a, c, d] =~= entries.push(d));
    lemma_with_one_more(entries, seq![d], big_d);
    lemma_with_one_more(entries, seq![d, big_d], b);
}

/// MO-19. The list a room without one counts as holding lets in whom no list
/// does, which is everyone. A first entry of `deny` there shuts out what it
/// matches and nobody else.
pub proof fn lemma_mo19_a_room_without_a_list(entry: Seq<u8>, host: HostModel)
    ensures
        spec_admits(Some(spec_held(None)), host) == spec_admits(None, host),
        ({
            let edit = AclEditModel { deny_add: seq![entry], ..spec_no_edit() };
            spec_admits(Some(spec_edited(None, edit)), host) <==> !spec_glob(entry, host.name)
        }),
{
    lemma_star_matches_all(host.name);
    let h = spec_held(None);
    assert(h.allow[0] == seq![0x2au8]);
    assert(spec_glob(h.allow[0], host.name));
    let edit = AclEditModel { deny_add: seq![entry], ..spec_no_edit() };
    lemma_mo19_what_an_edited_list_holds(h, spec_no_edit(), entry);
    reveal_with_fuel(spec_with, 3);
    reveal_with_fuel(Seq::filter, 3);
    let n = spec_edited(None, edit);
    assert(n.allow =~= h.allow);
    assert(n.deny =~= seq![entry]);
    assert(n.deny[0] == entry);
    assert(spec_any_matches(n.allow, host.name));
    if spec_glob(entry, host.name) {
        assert(spec_any_matches(n.deny, host.name));
    }
}

/// MO-20. Which edits shut a server out: never one that only adds to `allow`,
/// takes out of `deny` and lets IP addresses in; and one that shuts out what
/// was let in added an entry of `deny` that matches the server, or took an
/// entry out of `allow`, or keeps IP addresses out and the server is one.
pub proof fn lemma_mo20_what_shuts_a_server_out(
    acl: Option<AclModel>,
    edit: AclEditModel,
    host: HostModel,
)
    ensures
        spec_newly_out(acl, spec_edited(acl, edit), host) ==> {
            ||| spec_any_matches(edit.deny_add, host.name)
            ||| edit.allow_remove.len() > 0
            ||| host.ip && edit.ip_literals == Some(false)
        },
{
    let h = spec_held(acl);
    let n = spec_edited(acl, edit);
    lemma_star_matches_all(host.name);
    if acl is None {
        assert(h.allow[0] == seq![0x2au8]);
        assert(spec_glob(h.allow[0], host.name));
    }
    if edit.allow_remove.len() == 0 {
        assert(edit.allow_remove =~= seq![]);
        lemma_nothing_edited(h.allow);
        lemma_what_is_added(h.allow, edit.allow_add);
        if spec_any_matches(h.allow, host.name) {
            let i = choose|i: int|
                0 <= i < h.allow.len() && spec_glob(#[trigger] h.allow[i], host.name);
            assert(n.allow[i] == n.allow.take(h.allow.len() as int)[i]);
            assert(spec_glob(n.allow[i], host.name));
        }
    }
    if spec_any_matches(n.deny, host.name) {
        let i = choose|i: int| 0 <= i < n.deny.len() && spec_glob(#[trigger] n.deny[i], host.name);
        lemma_where_entries_come_from(h.deny, edit.deny_remove, edit.deny_add);
        assert(h.deny.contains(n.deny[i]) || edit.deny_add.contains(n.deny[i]));
        if edit.deny_add.contains(n.deny[i]) {
            let j = edit.deny_add.index_of(n.deny[i]);
            assert(spec_glob(edit.deny_add[j], host.name));
        } else {
            let j = h.deny.index_of(n.deny[i]);
            assert(spec_glob(h.deny[j], host.name));
        }
    }
}

/// MO-20. Who is newly shut out, in values, by a room's list that allows `a`
/// and `b` and denies `b`: one that was let in and no longer is, and neither
/// one that never was nor one that stays let in, nor one that comes in.
pub proof fn lemma_mo20_newly_out_in_values()
    ensures
        ({
            let a = seq![b'a'];
            let b = seq![b'b'];
            let c = seq![b'c'];
            let acl = AclModel { allow: seq![a, b], deny: seq![b], ip_literals: true };
            let open = AclModel { allow: seq![seq![b'*']], deny: seq![], ip_literals: true };
            let out = |acl: Option<AclModel>, new: AclModel, name: Seq<u8>, ip: bool|
                spec_newly_out(acl, new, HostModel { name, ip });
            &&& out(Some(acl), AclModel { deny: seq![b, a], ..acl }, a, false)
            &&& out(Some(acl), AclModel { allow: seq![b], ..acl }, a, false)
            &&& out(Some(acl), AclModel { ip_literals: false, ..acl }, a, true)
            &&& !out(Some(acl), AclModel { ip_literals: false, ..acl }, a, false)
            &&& !out(Some(acl), AclModel { deny: seq![b, c], ..acl }, a, false)
            &&& !out(Some(acl), AclModel { deny: seq![b, a], ..acl }, b, false)
            &&& !out(Some(acl), AclModel { deny: seq![b, c], ..acl }, c, false)
            &&& !out(Some(acl), open, b, false)
            &&& out(None, acl, b, false)
            &&& out(None, acl, c, false)
            &&& !out(None, acl, a, false)
        }),
{
    let a = seq![b'a'];
    let b = seq![b'b'];
    let c = seq![b'c'];
    let star = seq![b'*'];
    lemma_matches_one_more();
    lemma_star_matches_all(a);
    lemma_star_matches_all(b);
    assert({
        &&& spec_glob(seq![b'a'], seq![b'a'])
        &&& spec_glob(seq![b'b'], seq![b'b'])
        &&& !spec_glob(seq![b'a'], seq![b'b'])
        &&& !spec_glob(seq![b'a'], seq![b'c'])
        &&& !spec_glob(seq![b'b'], seq![b'a'])
        &&& !spec_glob(seq![b'b'], seq![b'c'])
        &&& !spec_glob(seq![b'c'], seq![b'a'])
    }) by (compute);
}

/// MO-23. The first reason. Below the level asked for, that is what is said
/// of any edit; a faulty addition is named before what the list would do, one
/// to `allow` before one to `deny`, each by its place in its own half; and an
/// edit of nothing is `Unchanged`, even in a room whose list shuts the
/// account's own server out already.
pub proof fn lemma_mo23_the_first_reason(room: u64, facts: AclFacts, i: int, j: int)
    requires
        facts.own.joined,
    ensures
        ({
            let short = facts.own.power is Level && facts.own.power->Level_0 < facts.needed;
            let step = spec_acl_step(room, facts);
            let faulty = |added: Seq<Seq<u8>>, at: int|
                0 <= at < added.len() && spec_entry_fault(added[at]) is Some;
            &&& short ==> step == AclStepModel::Refuse(EditRefusal::Level(facts.needed))
            &&& !short && faulty(facts.edit.allow_add, i) ==> {
                &&& step is Entry && step->Entry_0 is Allow
                &&& step->Entry_1 <= i
            }
            &&& !short && facts.edit.allow_add.len() == 0 && faulty(facts.edit.deny_add, j) ==> {
                &&& step is Entry && step->Entry_0 is Deny
                &&& step->Entry_1 <= j
            }
            &&& !short ==> spec_acl_step(room, AclFacts { edit: spec_no_edit(), ..facts })
                == AclStepModel::Refuse(EditRefusal::Unchanged)
        }),
{
    let new = spec_edited(facts.acl, facts.edit);
    let o = spec_all_newly_out(facts.acl, new, facts.servers);
    lemma_all_newly_out(facts.acl, new, facts.servers);
    lemma_first_fault(facts.edit.allow_add);
    lemma_first_fault(facts.edit.deny_add);
    let e = AclFacts { edit: spec_no_edit(), ..facts };
    lemma_first_fault(seq![]);
    let h = spec_held(facts.acl);
    lemma_nothing_edited(h.allow);
    lemma_nothing_edited(h.deny);
}

/// MO-23. D472's "there is no answer that does it anyway": an edit whose
/// result does not let the account's own server in leads to no permit,
/// whatever the user agreed to and whoever else is in the room, and what they
/// agreed to makes no difference to the answer.
pub proof fn lemma_mo23_no_answer_shuts_the_own_server_out(
    room: u64,
    facts: AclFacts,
    agreed: Option<ServersAgreedModel>,
    servers: Seq<HostModel>,
)
    requires
        !spec_admits(Some(spec_edited(facts.acl, facts.edit)), facts.host),
    ensures
        ({
            let step = spec_acl_step(room, AclFacts { agreed, servers, ..facts });
            &&& !(step is Do) && !(step is Ask)
            &&& step == spec_acl_step(room, facts)
        }),
{
}

/// MO-23. Agreeing answers the question that was asked: the names of all the
/// servers it held lead to the list. An agreement that leaves one out, such as
/// one with a member in the room only since, answers nothing, nor does one for
/// another room, whatever it names; and none undoes a refusal.
pub proof fn lemma_mo23_agreeing_answers_what_was_asked(
    room: u64,
    facts: AclFacts,
    agreed: ServersAgreedModel,
)
    ensures
        ({
            let step = |agreed: Option<ServersAgreedModel>|
                spec_acl_step(room, AclFacts { agreed, ..facts });
            &&& step(None) matches AclStepModel::Ask(out) ==> {
                &&& step(
                    Some(
                        ServersAgreedModel {
                            room,
                            names: out.map_values(|at: int| facts.servers[at].name),
                        },
                    ),
                ) is Do
                &&& (exists|k: int|
                    0 <= k < out.len() && !agreed.names.contains(
                        facts.servers[#[trigger] out[k]].name,
                    )) ==> step(Some(agreed)) == step(None)
            }
            &&& agreed.room != room ==> step(Some(agreed)) == step(None)
            &&& !(step(None) is Ask) ==> step(Some(agreed)) == step(None)
        }),
{
    let new = spec_edited(facts.acl, facts.edit);
    let o = spec_all_newly_out(facts.acl, new, facts.servers);
    lemma_all_newly_out(facts.acl, new, facts.servers);
    lemma_first_fault(facts.edit.allow_add);
    lemma_first_fault(facts.edit.deny_add);
    let names = o.map_values(|at: int| facts.servers[at].name);
    assert forall|k: int| 0 <= k < o.len() implies names.contains(
        facts.servers[#[trigger] o[k]].name,
    ) by {
        assert(names[k] == facts.servers[o[k]].name);
    }
}

/// MO-23. What a permit for a list stands for, in literal terms: the account
/// is in the room and has the level; the list is the room's with the edit
/// applied, another one than the room's, lets the account's own server in and
/// allows something; no addition has a fault; and the user agreed for this room
/// and by name to every member's server that was let in and no longer is.
pub proof fn lemma_mo23_what_a_list_permit_stands_for(facts: AclFacts, change: AclChange)
    requires
        spec_acl_step(change.room, facts) == AclStepModel::Do(change),
    ensures
        facts.own.joined,
        facts.own.power is Creator || facts.own.power->Level_0 >= facts.needed,
        change.list == spec_edited(facts.acl, facts.edit),
        change.list != spec_held(facts.acl),
        spec_admits(Some(change.list), facts.host),
        change.list.allow.len() > 0,
        forall|i: int|
            0 <= i < facts.edit.allow_add.len() ==> spec_entry_fault(
                #[trigger] facts.edit.allow_add[i],
            ) is None,
        forall|i: int|
            0 <= i < facts.edit.deny_add.len() ==> spec_entry_fault(
                #[trigger] facts.edit.deny_add[i],
            ) is None,
        forall|i: int|
            0 <= i < facts.servers.len() && spec_admits(facts.acl, #[trigger] facts.servers[i])
                && !spec_admits(Some(change.list), facts.servers[i]) ==> facts.agreed is Some
                && facts.agreed->0.room == change.room && facts.agreed->0.names.contains(
                facts.servers[i].name,
            ),
{
    let new = spec_edited(facts.acl, facts.edit);
    let o = spec_all_newly_out(facts.acl, new, facts.servers);
    lemma_all_newly_out(facts.acl, new, facts.servers);
    lemma_first_fault(facts.edit.allow_add);
    lemma_first_fault(facts.edit.deny_add);
    assert forall|i: int|
        0 <= i < facts.servers.len() && spec_admits(facts.acl, #[trigger] facts.servers[i])
            && !spec_admits(Some(change.list), facts.servers[i]) implies facts.agreed is Some
        && facts.agreed->0.room == change.room && facts.agreed->0.names.contains(
        facts.servers[i].name,
    ) by {
        assert(o.contains(i));
        let k = choose|k: int| 0 <= k < o.len() && o[k] == i;
        assert(facts.servers[o[k]].name == facts.servers[i].name);
    }
}

/// `glob_matches` begins at the first bytes, with no `*` met.
proof fn lemma_matching_begins(pattern: Seq<u8>, name: Seq<u8>)
    ensures
        spec_still_matches(pattern, name, 0, 0, None) == spec_glob(pattern, name),
{
    reveal(spec_still_matches);
    assert(pattern.skip(0) =~= pattern);
    assert(name.skip(0) =~= name);
}

/// Going on from a `*` of the entry loses no match and finds none that is
/// not one, though the `*` before it is forgotten.
proof fn lemma_matching_meets_a_star(
    pattern: Seq<u8>,
    name: Seq<u8>,
    at: usize,
    taken: usize,
    star: Option<(usize, usize)>,
)
    requires
        spec_on_its_way(pattern, name, at as int, taken as int, star),
        at < pattern.len() <= usize::MAX,
        taken < name.len(),
        pattern[at as int] == 0x2a,
    ensures
        spec_still_matches(pattern, name, at + 1, taken as int, Some(((at + 1) as usize, taken)))
            == spec_still_matches(pattern, name, at as int, taken as int, star),
{
    reveal(spec_still_matches);
    assert(pattern.skip(at as int).drop_first() =~= pattern.skip(at + 1));
    assert(name.skip(taken as int).drop_first() =~= name.skip(taken + 1));
    if let Some((after, from)) = star {
        if spec_glob(pattern.skip(after - 1), name.skip(from + 1)) {
            lemma_later_star_makes_up(
                pattern,
                name,
                after as int,
                from as int,
                at as int,
                taken as int,
            );
        }
    }
}

/// Nor does a byte of the entry that takes one of the name.
proof fn lemma_matching_takes_a_byte(
    pattern: Seq<u8>,
    name: Seq<u8>,
    at: usize,
    taken: usize,
    star: Option<(usize, usize)>,
)
    requires
        spec_on_its_way(pattern, name, at as int, taken as int, star),
        at < pattern.len(),
        taken < name.len(),
        pattern[at as int] != 0x2a,
        pattern[at as int] == 0x3f || spec_folded(pattern[at as int]) == spec_folded(
            name[taken as int],
        ),
    ensures
        spec_still_matches(pattern, name, at + 1, taken + 1, star) == spec_still_matches(
            pattern,
            name,
            at as int,
            taken as int,
            star,
        ),
{
    reveal(spec_still_matches);
    assert(pattern.skip(at as int).drop_first() =~= pattern.skip(at + 1));
    assert(name.skip(taken as int).drop_first() =~= name.skip(taken + 1));
}

/// Where the entry's byte does not take the name's, or the entry is at its
/// end, only the last `*` can help, by taking one byte more.
proof fn lemma_matching_goes_back(
    pattern: Seq<u8>,
    name: Seq<u8>,
    at: usize,
    taken: usize,
    star: Option<(usize, usize)>,
)
    requires
        spec_on_its_way(pattern, name, at as int, taken as int, star),
        taken < name.len() <= usize::MAX,
        at < pattern.len() ==> pattern[at as int] != 0x2a && pattern[at as int] != 0x3f
            && spec_folded(pattern[at as int]) != spec_folded(name[taken as int]),
    ensures
        star is None ==> !spec_still_matches(pattern, name, at as int, taken as int, star),
        star matches Some((after, from)) ==> spec_still_matches(
            pattern,
            name,
            after as int,
            from + 1,
            Some((after, (from + 1) as usize)),
        ) == spec_still_matches(pattern, name, at as int, taken as int, star),
{
    reveal(spec_still_matches);
    if at < pattern.len() {
        assert(pattern.skip(at as int)[0] == pattern[at as int]);
        assert(name.skip(taken as int)[0] == name[taken as int]);
    }
    assert(!spec_glob(pattern.skip(at as int), name.skip(taken as int)));
    if let Some((after, from)) = star {
        let entry = pattern.skip(after - 1);
        let left = name.skip(from + 1);
        assert(entry[0] == 0x2a);
        assert(entry.drop_first() =~= pattern.skip(after as int));
        if from + 1 < name.len() {
            assert(left.drop_first() =~= name.skip(from + 2));
        }
    }
}

/// Once the whole name is taken, no `*` can take more, and what is left of
/// the entry has to match nothing.
proof fn lemma_matching_took_the_name(
    pattern: Seq<u8>,
    name: Seq<u8>,
    at: usize,
    taken: usize,
    star: Option<(usize, usize)>,
)
    requires
        spec_on_its_way(pattern, name, at as int, taken as int, star),
        taken == name.len(),
    ensures
        spec_still_matches(pattern, name, at as int, taken as int, star) == spec_glob(
            pattern.skip(at as int),
            seq![],
        ),
{
    reveal(spec_still_matches);
    assert(name.skip(taken as int) =~= seq![]);
    if let Some((after, from)) = star {
        let entry = pattern.skip(after - 1);
        if from < name.len() && spec_glob(entry, name.skip(from + 1)) {
            assert forall|i: int| 1 <= i <= at - after implies #[trigger] entry[i] != 0x2a by {
                assert(entry[i] == pattern[after - 1 + i]);
            }
            let _ = lemma_after_a_star(entry, name.skip(from + 1), at - after);
        }
    }
}

/// What is left of an entry matches nothing exactly when it is `*` to its
/// end.
proof fn lemma_matching_nothing_more(pattern: Seq<u8>, at: int)
    requires
        0 <= at <= pattern.len(),
    ensures
        at == pattern.len() ==> spec_glob(pattern.skip(at), seq![]),
        at < pattern.len() && pattern[at] != 0x2a ==> !spec_glob(pattern.skip(at), seq![]),
        at < pattern.len() && pattern[at] == 0x2a ==> spec_glob(pattern.skip(at), seq![])
            == spec_glob(pattern.skip(at + 1), seq![]),
{
    if at < pattern.len() {
        assert(pattern.skip(at)[0] == pattern[at]);
        assert(pattern.skip(at).drop_first() =~= pattern.skip(at + 1));
    }
}

/// Of an entry that begins with a `*` and matches, the `fixed` bytes after
/// the `*`, of which none is one, take a byte each, and what comes after them
/// matches what is left from the place `at` on.
proof fn lemma_after_a_star(pattern: Seq<u8>, name: Seq<u8>, fixed: int) -> (at: int)
    requires
        0 <= fixed < pattern.len(),
        pattern[0] == 0x2a,
        forall|i: int| 1 <= i <= fixed ==> #[trigger] pattern[i] != 0x2a,
        spec_glob(pattern, name),
    ensures
        fixed <= at <= name.len(),
        spec_glob(pattern.skip(1 + fixed), name.skip(at)),
    decreases name.len(),
{
    let rest = pattern.drop_first();
    if spec_glob(rest, name) {
        assert forall|i: int| 0 <= i < fixed implies #[trigger] rest[i] != 0x2a by {
            assert(rest[i] == pattern[i + 1]);
        }
        lemma_after_fixed_bytes(rest, name, fixed);
        assert(rest.skip(fixed) =~= pattern.skip(1 + fixed));
        fixed
    } else {
        let at = lemma_after_a_star(pattern, name.drop_first(), fixed);
        assert(name.drop_first().skip(at) =~= name.skip(at + 1));
        at + 1
    }
}

/// Of an entry that matches, the first `fixed` bytes, of which none is a `*`,
/// take a byte each, and the rest matches what is left.
proof fn lemma_after_fixed_bytes(pattern: Seq<u8>, name: Seq<u8>, fixed: int)
    requires
        0 <= fixed <= pattern.len(),
        forall|i: int| 0 <= i < fixed ==> #[trigger] pattern[i] != 0x2a,
        spec_glob(pattern, name),
    ensures
        fixed <= name.len(),
        spec_glob(pattern.skip(fixed), name.skip(fixed)),
    decreases fixed,
{
    if fixed == 0 {
        assert(pattern.skip(0) =~= pattern);
        assert(name.skip(0) =~= name);
    } else {
        let rest = pattern.drop_first();
        let left = name.drop_first();
        assert(pattern[0] != 0x2a);
        assert forall|i: int| 0 <= i < fixed - 1 implies #[trigger] rest[i] != 0x2a by {
            assert(rest[i] == pattern[i + 1]);
        }
        lemma_after_fixed_bytes(rest, left, fixed - 1);
        assert(rest.skip(fixed - 1) =~= pattern.skip(fixed));
        assert(left.skip(fixed - 1) =~= name.skip(fixed));
    }
}

/// An entry that begins with a `*` and matches a name from the place `at` on
/// matches the whole name.
proof fn lemma_star_takes_more(pattern: Seq<u8>, name: Seq<u8>, at: int)
    requires
        pattern.len() > 0,
        pattern[0] == 0x2a,
        0 <= at <= name.len(),
        spec_glob(pattern, name.skip(at)),
    ensures
        spec_glob(pattern, name),
    decreases at,
{
    if at == 0 {
        assert(name.skip(0) =~= name);
    } else {
        assert(name.drop_first().skip(at - 1) =~= name.skip(at));
        lemma_star_takes_more(pattern, name.drop_first(), at - 1);
    }
}

/// Why `glob_matches` goes back only to the last `*`. At a `*` at the place
/// `at`, with `taken` bytes of the name taken, a match in which the `*` before
/// `after` takes more than the `from` bytes it was tried with leaves one in
/// which the `*` at `at` takes them.
proof fn lemma_later_star_makes_up(
    pattern: Seq<u8>,
    name: Seq<u8>,
    after: int,
    from: int,
    at: int,
    taken: int,
)
    requires
        1 <= after <= at < pattern.len(),
        0 <= from < name.len(),
        taken <= name.len(),
        taken - from == at - after,
        pattern[after - 1] == 0x2a,
        pattern[at] == 0x2a,
        forall|i: int| after <= i < at ==> #[trigger] pattern[i] != 0x2a,
        spec_glob(pattern.skip(after - 1), name.skip(from + 1)),
    ensures
        spec_glob(pattern.skip(at), name.skip(taken)),
{
    let entry = pattern.skip(after - 1);
    let left = name.skip(from + 1);
    let fixed = at - after;
    assert forall|i: int| 1 <= i <= fixed implies #[trigger] entry[i] != 0x2a by {
        assert(entry[i] == pattern[after - 1 + i]);
    }
    let more = lemma_after_a_star(entry, left, fixed);
    assert(entry.skip(1 + fixed) =~= pattern.skip(at));
    assert(left.skip(more) =~= name.skip(taken).skip(more + 1 - fixed));
    lemma_star_takes_more(pattern.skip(at), name.skip(taken), more + 1 - fixed);
}

/// The shares of a match: what each byte of the entry stands for.
proof fn lemma_shares_of_a_match(pattern: Seq<u8>, name: Seq<u8>) -> (ends: Seq<int>)
    requires
        spec_glob(pattern, name),
    ensures
        spec_shares(pattern, name, ends),
    decreases pattern.len() + name.len(),
{
    if pattern.len() == 0 {
        seq![0int]
    } else if pattern[0] == 0x2a && !spec_glob(pattern.drop_first(), name) {
        let rest = lemma_shares_of_a_match(pattern, name.drop_first());
        let ends = Seq::new(
            rest.len(),
            |i: int|
                if i == 0 {
                    0int
                } else {
                    rest[i] + 1
                },
        );
        assert forall|i: int| 0 <= i < pattern.len() implies {
            &&& 0 <= #[trigger] ends[i] <= ends[i + 1] <= name.len()
            &&& pattern[i] != 0x2a ==> ends[i + 1] == ends[i] + 1
            &&& pattern[i] != 0x2a && pattern[i] != 0x3f ==> spec_folded(pattern[i]) == spec_folded(
                name[ends[i]],
            )
        } by {
            let _ = rest[i];
            let _ = rest[i + 1];
        }
        ends
    } else {
        let taken = if pattern[0] == 0x2a {
            0int
        } else {
            1int
        };
        let rest = {
            assert(name.skip(0) =~= name);
            assert(name.len() > 0 ==> name.skip(1) =~= name.drop_first());
            lemma_shares_of_a_match(pattern.drop_first(), name.skip(taken))
        };
        let ends = Seq::new(
            rest.len() + 1,
            |i: int|
                if i == 0 {
                    0int
                } else {
                    rest[i - 1] + taken
                },
        );
        assert forall|i: int| 0 <= i < pattern.len() implies {
            &&& 0 <= #[trigger] ends[i] <= ends[i + 1] <= name.len()
            &&& pattern[i] != 0x2a ==> ends[i + 1] == ends[i] + 1
            &&& pattern[i] != 0x2a && pattern[i] != 0x3f ==> spec_folded(pattern[i]) == spec_folded(
                name[ends[i]],
            )
        } by {
            if i > 0 {
                let _ = rest[i - 1];
                assert(pattern.drop_first()[i - 1] == pattern[i]);
            }
        }
        ends
    }
}

/// Shares rise from byte to byte.
proof fn lemma_shares_rise(pattern: Seq<u8>, name: Seq<u8>, ends: Seq<int>, i: int, j: int)
    requires
        spec_shares(pattern, name, ends),
        0 <= i <= j <= pattern.len(),
    ensures
        0 <= ends[i] <= ends[j] <= name.len(),
    decreases j - i,
{
    if i < j {
        lemma_shares_rise(pattern, name, ends, i, j - 1);
        assert(ends[j - 1] <= ends[j - 1 + 1]);
    } else if i < pattern.len() {
        assert(ends[i] <= ends[i + 1]);
    }
}

/// A name shared out among the bytes of an entry is matched by it.
proof fn lemma_shares_make_a_match(pattern: Seq<u8>, name: Seq<u8>, ends: Seq<int>)
    requires
        spec_shares(pattern, name, ends),
    ensures
        spec_glob(pattern, name),
    decreases pattern.len() + name.len(),
{
    if pattern.len() > 0 {
        assert(ends[0] == 0 && ends[0int + 1] >= 0);
        if pattern[0] == 0x2a && ends[1] > 0 {
            let fewer = lemma_shares_without_a_byte(pattern, name, ends);
            lemma_shares_make_a_match(pattern, name.drop_first(), fewer);
        } else {
            let later = lemma_shares_of_the_rest(pattern, name, ends);
            lemma_shares_make_a_match(pattern.drop_first(), name.skip(ends[1]), later);
            assert(name.skip(0) =~= name);
            assert(name.len() > 0 ==> name.skip(1) =~= name.drop_first());
        }
    }
}

/// The shares of a name without its first byte, which a `*` in front took.
proof fn lemma_shares_without_a_byte(pattern: Seq<u8>, name: Seq<u8>, ends: Seq<int>) -> (fewer:
    Seq<int>)
    requires
        spec_shares(pattern, name, ends),
        pattern.len() > 0,
        pattern[0] == 0x2a,
        ends[1] > 0,
    ensures
        name.len() > 0,
        spec_shares(pattern, name.drop_first(), fewer),
{
    let left = name.drop_first();
    let fewer = Seq::new(
        ends.len(),
        |i: int|
            if i == 0 {
                0int
            } else {
                ends[i] - 1
            },
    );
    lemma_shares_rise(pattern, name, ends, 1, pattern.len() as int);
    assert forall|i: int| 0 <= i < pattern.len() implies {
        &&& 0 <= #[trigger] fewer[i] <= fewer[i + 1] <= left.len()
        &&& pattern[i] != 0x2a ==> fewer[i + 1] == fewer[i] + 1
        &&& pattern[i] != 0x2a && pattern[i] != 0x3f ==> spec_folded(pattern[i]) == spec_folded(
            left[fewer[i]],
        )
    } by {
        assert(ends[i] <= ends[i + 1]);
        lemma_shares_rise(pattern, name, ends, 1, i + 1);
        if i > 0 {
            lemma_shares_rise(pattern, name, ends, 1, i);
        }
    }
    fewer
}

/// The shares of what the first byte of an entry leaves.
proof fn lemma_shares_of_the_rest(pattern: Seq<u8>, name: Seq<u8>, ends: Seq<int>) -> (later: Seq<
    int,
>)
    requires
        spec_shares(pattern, name, ends),
        pattern.len() > 0,
    ensures
        0 <= ends[1] <= name.len(),
        spec_shares(pattern.drop_first(), name.skip(ends[1]), later),
{
    let taken = ends[1];
    let rest = pattern.drop_first();
    let left = name.skip(taken);
    let later = Seq::new((ends.len() - 1) as nat, |i: int| ends[i + 1] - taken);
    lemma_shares_rise(pattern, name, ends, 1, pattern.len() as int);
    assert forall|i: int| 0 <= i < rest.len() implies {
        &&& 0 <= #[trigger] later[i] <= later[i + 1] <= left.len()
        &&& rest[i] != 0x2a ==> later[i + 1] == later[i] + 1
        &&& rest[i] != 0x2a && rest[i] != 0x3f ==> spec_folded(rest[i]) == spec_folded(
            left[later[i]],
        )
    } by {
        assert(ends[i + 1] <= ends[i + 1 + 1]);
        lemma_shares_rise(pattern, name, ends, 1, i + 1);
    }
    later
}

/// Every name matches itself taken as an entry.
proof fn lemma_matches_itself(name: Seq<u8>)
    ensures
        spec_glob(name, name),
    decreases name.len(),
{
    if name.len() > 0 {
        lemma_matches_itself(name.drop_first());
        assert(spec_glob(name.drop_first(), name.drop_first()));
        if name[0] == 0x2a {
            assert(spec_glob(name, name.drop_first()));
        }
    }
}

/// `*` matches every name.
proof fn lemma_star_matches_all(name: Seq<u8>)
    ensures
        spec_glob(seq![0x2au8], name),
    decreases name.len(),
{
    if name.len() > 0 {
        lemma_star_matches_all(name.drop_first());
    } else {
        assert(spec_glob(seq![0x2au8].drop_first(), name));
    }
}

/// The order of a list's entries does not matter to whether one matches.
proof fn lemma_reversed_matches_the_same(entries: Seq<Seq<u8>>, name: Seq<u8>)
    ensures
        spec_any_matches(entries.reverse(), name) == spec_any_matches(entries, name),
{
    let turned = entries.reverse();
    if spec_any_matches(entries, name) {
        let i = choose|i: int| 0 <= i < entries.len() && spec_glob(#[trigger] entries[i], name);
        assert(turned[entries.len() - 1 - i] == entries[i]);
    }
    if spec_any_matches(turned, name) {
        let i = choose|i: int| 0 <= i < turned.len() && spec_glob(#[trigger] turned[i], name);
        assert(entries[entries.len() - 1 - i] == turned[i]);
    }
}

/// Whether an entry matches a name in a list with one entry more, and in an
/// empty one.
proof fn lemma_matches_one_more()
    ensures
        forall|name: Seq<u8>| !#[trigger] spec_any_matches(seq![], name),
        forall|entries: Seq<Seq<u8>>, entry: Seq<u8>, name: Seq<u8>| #[trigger]
            spec_any_matches(entries.push(entry), name) <==> spec_any_matches(entries, name)
                || spec_glob(entry, name),
{
    assert forall|entries: Seq<Seq<u8>>, entry: Seq<u8>, name: Seq<u8>| #[trigger]
        spec_any_matches(entries.push(entry), name) <==> spec_any_matches(entries, name)
            || spec_glob(entry, name) by {
        let more = entries.push(entry);
        assert(more[entries.len() as int] == entry);
        if spec_any_matches(entries, name) {
            let i = choose|i: int| 0 <= i < entries.len() && spec_glob(#[trigger] entries[i], name);
            assert(more[i] == entries[i]);
        }
        if spec_any_matches(more, name) {
            let i = choose|i: int| 0 <= i < more.len() && spec_glob(#[trigger] more[i], name);
            if i < entries.len() {
                assert(more[i] == entries[i]);
            }
        }
    }
}

/// An entry of which each byte is a wildcard or stands for the byte at its
/// place in a name, but for `*` after the name's end, matches the name.
proof fn lemma_matches_place_by_place(pattern: Seq<u8>, name: Seq<u8>)
    requires
        name.len() <= pattern.len(),
        forall|i: int|
            0 <= i < name.len() ==> spec_is_wild(#[trigger] pattern[i]) || pattern[i] == name[i],
        forall|i: int| name.len() <= i < pattern.len() ==> #[trigger] pattern[i] == 0x2a,
    ensures
        spec_glob(pattern, name),
    decreases pattern.len(),
{
    if pattern.len() > 0 {
        let rest = pattern.drop_first();
        let left = if name.len() > 0 {
            name.drop_first()
        } else {
            name
        };
        assert forall|i: int| 0 <= i < left.len() implies spec_is_wild(#[trigger] rest[i])
            || rest[i] == left[i] by {
            assert(rest[i] == pattern[i + 1]);
        }
        assert forall|i: int| left.len() <= i < rest.len() implies #[trigger] rest[i] == 0x2a by {
            assert(rest[i] == pattern[i + 1]);
        }
        lemma_matches_place_by_place(rest, left);
        if name.len() > 0 && pattern[0] == 0x2a {
            // The `*` takes the byte, and then nothing.
            assert(spec_glob(pattern, left));
        }
    }
}

/// `*` before an entry that matches change nothing.
proof fn lemma_stars_before_a_match(pattern: Seq<u8>, name: Seq<u8>, stars: int)
    requires
        0 <= stars <= pattern.len(),
        forall|i: int| 0 <= i < stars ==> #[trigger] pattern[i] == 0x2a,
        spec_glob(pattern.skip(stars), name),
    ensures
        spec_glob(pattern, name),
    decreases stars,
{
    if stars == 0 {
        assert(pattern.skip(0) =~= pattern);
    } else {
        let rest = pattern.drop_first();
        assert forall|i: int| 0 <= i < stars - 1 implies #[trigger] rest[i] == 0x2a by {
            assert(rest[i] == pattern[i + 1]);
        }
        assert(rest.skip(stars - 1) =~= pattern.skip(stars));
        lemma_stars_before_a_match(rest, name, stars - 1);
    }
}

/// MO-18. The name of a server that an entry in the form of a DNS name
/// matches: the entry with an `a` for each wildcard.
proof fn lemma_a_name_form_matches(entry: Seq<u8>) -> (name: Seq<u8>)
    requires
        spec_name_form(entry),
    ensures
        spec_could_be_host(name),
        spec_glob(entry, name),
{
    let name = Seq::new(
        entry.len(),
        |i: int|
            if spec_is_wild(entry[i]) {
                0x61u8
            } else {
                entry[i]
            },
    );
    assert forall|i: int| 0 <= i < name.len() implies spec_is_dns_byte(#[trigger] name[i]) by {
        let _ = entry[i];
    }
    lemma_matches_place_by_place(entry, name);
    name
}

/// MO-18. The name of a server that an entry in the form of an address in
/// brackets matches: from its `[`, or the first byte where it has none, to
/// its `]`, or the last byte, with a `1` for each wildcard between.
proof fn lemma_a_bracket_form_matches(entry: Seq<u8>) -> (name: Seq<u8>)
    requires
        spec_bracket_form(entry),
        !spec_name_form(entry),
    ensures
        spec_could_be_host(name),
        spec_glob(entry, name),
{
    let open = if entry.contains(0x5b) {
        entry.index_of(0x5b)
    } else {
        0
    };
    let close = if entry.contains(0x5d) {
        entry.index_of(0x5d)
    } else {
        entry.len() - 1
    };
    if entry.contains(0x5b) {
        assert(entry[open] == 0x5b);
    }
    if entry.contains(0x5d) {
        assert(entry[close] == 0x5d);
    }
    if entry.contains(0x5d) && !entry.contains(0x5b) {
        assert(close != 0);
    }
    if entry.contains(0x5b) && !entry.contains(0x5d) {
        assert(open != entry.len() - 1);
    }
    if entry.contains(0x5b) && entry.contains(0x5d) {
        if close < open {
            assert(entry[close] == 0x2a);
        }
    }
    if entry.len() == 1 {
        assert(spec_is_wild(entry[0]));
        assert(spec_name_form(entry));
    }
    assert(open < close);
    let name = Seq::new(
        (close - open + 1) as nat,
        |i: int|
            if i == 0 {
                0x5bu8
            } else if i == close - open {
                0x5du8
            } else if spec_is_wild(entry[open + i]) {
                0x31u8
            } else {
                entry[open + i]
            },
    );
    assert forall|i: int| 0 < i < name.len() - 1 implies spec_is_ipv6_byte(#[trigger] name[i]) by {
        let at = open + i;
        let byte = entry[at];
        assert(0 <= at < entry.len());
        if byte == 0x5b {
            assert(entry.contains(byte));
            assert(entry[open] == 0x2a);
        }
        if byte == 0x5d {
            assert(entry.contains(byte));
            assert(entry[close] == 0x2a);
        }
    }
    assert(spec_could_be_host(name));
    let rest = entry.skip(open);
    assert forall|i: int| 0 <= i < name.len() implies spec_is_wild(#[trigger] rest[i]) || rest[i]
        == name[i] by {
        assert(rest[i] == entry[open + i]);
    }
    assert forall|i: int| name.len() <= i < rest.len() implies #[trigger] rest[i] == 0x2a by {
        assert(rest[i] == entry[open + i]);
        assert(entry[close] == 0x5d);
    }
    lemma_matches_place_by_place(rest, name);
    assert forall|i: int| 0 <= i < open implies #[trigger] entry[i] == 0x2a by {
        assert(entry[open] == 0x5b);
    }
    lemma_stars_before_a_match(entry, name, open);
    name
}

/// MO-18. An entry that matches what could be a server's name has one of the
/// two forms.
proof fn lemma_a_match_of_a_host_has_a_form(entry: Seq<u8>, name: Seq<u8>)
    requires
        spec_could_be_host(name),
        spec_glob(entry, name),
    ensures
        entry.len() > 0,
        spec_name_form(entry) || spec_bracket_form(entry),
{
    let ends = lemma_shares_of_a_match(entry, name);
    assert(entry.len() > 0);
    if forall|i: int| 0 <= i < name.len() ==> spec_is_dns_byte(#[trigger] name[i]) {
        assert forall|i: int| 0 <= i < entry.len() implies spec_is_dns_byte(#[trigger] entry[i])
            || spec_is_wild(entry[i]) by {
            assert(ends[i] <= ends[i + 1]);
            if !spec_is_wild(entry[i]) {
                assert(spec_is_dns_byte(name[ends[i]]));
            }
        }
        assert(spec_name_form(entry));
    } else {
        let last = name.len() - 1;
        assert forall|i: int| 0 <= i < entry.len() implies {
            ||| #[trigger] entry[i] == 0x5b && forall|j: int| 0 <= j < i ==> entry[j] == 0x2a
            ||| entry[i] == 0x5d && forall|j: int| i < j < entry.len() ==> entry[j] == 0x2a
            ||| spec_is_ipv6_byte(entry[i])
            ||| spec_is_wild(entry[i])
        } by {
            assert(ends[i] <= ends[i + 1]);
            if !spec_is_wild(entry[i]) {
                if ends[i] == 0 {
                    assert forall|j: int| 0 <= j < i implies entry[j] == 0x2a by {
                        assert(ends[j] <= ends[j + 1]);
                        lemma_shares_rise(entry, name, ends, j + 1, i);
                    }
                } else if ends[i] == last {
                    assert forall|j: int| i < j < entry.len() implies entry[j] == 0x2a by {
                        assert(ends[j] <= ends[j + 1]);
                        lemma_shares_rise(entry, name, ends, i + 1, j);
                    }
                } else {
                    assert(spec_is_ipv6_byte(name[ends[i]]));
                }
            }
        }
        assert(ends[0] <= ends[0int + 1]);
        assert(ends[entry.len() - 1] <= ends[entry.len() - 1 + 1]);
        assert(spec_bracket_form(entry));
    }
}

/// Two entries being the same but for case is symmetric and transitive.
proof fn lemma_same_entry(one: Seq<u8>, other: Seq<u8>, third: Seq<u8>)
    ensures
        spec_same_entry(one, other) == spec_same_entry(other, one),
        spec_same_entry(one, one),
        spec_same_entry(one, other) && spec_same_entry(other, third) ==> spec_same_entry(
            one,
            third,
        ),
{
    if spec_same_entry(one, other) {
        assert forall|i: int| 0 <= i < other.len() implies spec_folded(#[trigger] other[i])
            == spec_folded(one[i]) by {
            let _ = one[i];
        }
    }
    if spec_same_entry(other, one) {
        assert forall|i: int| 0 <= i < one.len() implies spec_folded(#[trigger] one[i])
            == spec_folded(other[i]) by {
            let _ = other[i];
        }
    }
    if spec_same_entry(one, other) && spec_same_entry(other, third) {
        assert forall|i: int| 0 <= i < one.len() implies spec_folded(#[trigger] one[i])
            == spec_folded(third[i]) by {
            let _ = other[i];
        }
    }
}

/// A list holds an entry in one case exactly when it does in another.
proof fn lemma_holds_in_any_case(entries: Seq<Seq<u8>>, one: Seq<u8>, other: Seq<u8>)
    requires
        spec_same_entry(one, other),
    ensures
        spec_holds(entries, one) == spec_holds(entries, other),
{
    lemma_same_entry(one, other, one);
    if spec_holds(entries, one) {
        let i = choose|i: int|
            0 <= i < entries.len() && spec_same_entry(#[trigger] entries[i], one);
        lemma_same_entry(entries[i], one, other);
        assert(spec_same_entry(entries[i], other));
    }
    if spec_holds(entries, other) {
        let i = choose|i: int|
            0 <= i < entries.len() && spec_same_entry(#[trigger] entries[i], other);
        lemma_same_entry(entries[i], other, one);
        assert(spec_same_entry(entries[i], one));
    }
}

/// What a list with one entry more holds.
proof fn lemma_holds_one_more(entries: Seq<Seq<u8>>, more: Seq<u8>, entry: Seq<u8>)
    ensures
        spec_holds(entries.push(more), entry) <==> spec_holds(entries, entry) || spec_same_entry(
            more,
            entry,
        ),
{
    let all = entries.push(more);
    assert(all[entries.len() as int] == more);
    if spec_holds(entries, entry) {
        let i = choose|i: int|
            0 <= i < entries.len() && spec_same_entry(#[trigger] entries[i], entry);
        assert(all[i] == entries[i]);
    }
    if spec_holds(all, entry) {
        let i = choose|i: int| 0 <= i < all.len() && spec_same_entry(#[trigger] all[i], entry);
        if i < entries.len() {
            assert(all[i] == entries[i]);
        }
    }
}

/// What the short lists of `lemma_mo19_edits_in_values` hold.
proof fn lemma_holds_one_byte()
    ensures
        forall|entry: Seq<u8>| !#[trigger] spec_holds(seq![], entry),
        forall|entries: Seq<Seq<u8>>, more: Seq<u8>, entry: Seq<u8>| #[trigger]
            spec_holds(entries.push(more), entry) <==> spec_holds(entries, entry)
                || spec_same_entry(more, entry),
        forall|a: u8, b: u8| #[trigger]
            spec_same_entry(seq![a], seq![b]) <==> spec_folded(a) == spec_folded(b),
{
    assert forall|entries: Seq<Seq<u8>>, more: Seq<u8>, entry: Seq<u8>| #[trigger]
        spec_holds(entries.push(more), entry) <==> spec_holds(entries, entry) || spec_same_entry(
            more,
            entry,
        ) by {
        lemma_holds_one_more(entries, more, entry);
    }
    assert forall|a: u8, b: u8| #[trigger]
        spec_same_entry(seq![a], seq![b]) <==> spec_folded(a) == spec_folded(b) by {
        assert(seq![a][0] == a && seq![b][0] == b);
    }
}

/// Nothing stays of an empty list.
proof fn lemma_without_nothing(remove: Seq<Seq<u8>>)
    ensures
        spec_without(seq![], remove) == Seq::<Seq<u8>>::empty(),
{
    reveal(Seq::filter);
}

/// What stays of a list with one entry more.
proof fn lemma_without_push(entries: Seq<Seq<u8>>, entry: Seq<u8>, remove: Seq<Seq<u8>>)
    ensures
        spec_without(entries.push(entry), remove) == if spec_holds(remove, entry) {
            spec_without(entries, remove)
        } else {
            spec_without(entries, remove).push(entry)
        },
{
    reveal(Seq::filter);
    assert(entries.push(entry).drop_last() =~= entries);
}

/// The places of what stays of a list.
proof fn lemma_places_of_what_stays(entries: Seq<Seq<u8>>, remove: Seq<Seq<u8>>) -> (places: Seq<
    int,
>)
    ensures
        spec_stays(entries, remove, spec_without(entries, remove), places),
    decreases entries.len(),
{
    if entries.len() == 0 {
        assert(entries =~= seq![]);
        lemma_without_nothing(remove);
        seq![]
    } else {
        let rest = entries.drop_last();
        let entry = entries.last();
        let before = lemma_places_of_what_stays(rest, remove);
        assert(entries =~= rest.push(entry));
        lemma_without_push(rest, entry, remove);
        let kept = spec_without(entries, remove);
        let places = if spec_holds(remove, entry) {
            before
        } else {
            before.push(rest.len() as int)
        };
        assert forall|k: int| 0 <= k < places.len() implies 0 <= #[trigger] places[k]
            < entries.len() && kept[k] == entries[places[k]] by {
            if k < before.len() {
                assert(places[k] == before[k]);
            }
        }
        assert forall|k: int, l: int| 0 <= k < l < places.len() implies #[trigger] places[k]
            < #[trigger] places[l] by {
            assert(places[k] == before[k]);
            if l < before.len() {
                assert(places[l] == before[l]);
            }
        }
        assert forall|at: int| 0 <= at < entries.len() implies (#[trigger] places.contains(at)
            <==> !spec_holds(remove, entries[at])) by {
            if at < rest.len() {
                assert(rest[at] == entries[at]);
                assert(before.contains(at) <==> !spec_holds(remove, rest[at]));
                if before.contains(at) {
                    let k = before.index_of(at);
                    assert(places[k] == at);
                }
                if places.contains(at) {
                    let k = places.index_of(at);
                    assert(before[k] == at);
                }
            } else {
                if places.contains(at) {
                    let k = places.index_of(at);
                    if k < before.len() {
                        assert(before[k] < rest.len());
                    }
                }
                if !spec_holds(remove, entry) {
                    assert(places[before.len() as int] == at);
                }
            }
        }
        places
    }
}

/// What additions make of a list: it stays in front, and each entry after it
/// is an addition that nothing before it is the same as.
proof fn lemma_what_is_added(kept: Seq<Seq<u8>>, add: Seq<Seq<u8>>)
    ensures
        kept.len() <= spec_with(kept, add).len() <= kept.len() + add.len(),
        spec_with(kept, add).take(kept.len() as int) == kept,
        forall|i: int|
            kept.len() <= i < spec_with(kept, add).len() ==> add.contains(
                #[trigger] spec_with(kept, add)[i],
            ) && !spec_holds(spec_with(kept, add).take(i), spec_with(kept, add)[i]),
    decreases add.len(),
{
    let new = spec_with(kept, add);
    if add.len() == 0 {
        assert(kept.take(kept.len() as int) =~= kept);
    } else {
        let fewer = add.drop_last();
        lemma_what_is_added(kept, fewer);
        let before = spec_with(kept, fewer);
        assert(new.take(kept.len() as int) =~= before.take(kept.len() as int));
        assert forall|i: int| kept.len() <= i < new.len() implies add.contains(#[trigger] new[i])
            && !spec_holds(new.take(i), new[i]) by {
            assert(new.take(i) =~= before.take(i));
            if i < before.len() {
                assert(new[i] == before[i]);
                let j = fewer.index_of(before[i]);
                assert(add[j] == new[i]);
            } else {
                assert(before.take(i) =~= before);
                assert(add[add.len() - 1] == new[i]);
            }
        }
    }
}

/// An edit of nothing leaves one half of a list as it is.
proof fn lemma_nothing_edited(entries: Seq<Seq<u8>>)
    ensures
        spec_with(spec_without(entries, seq![]), seq![]) == entries,
    decreases entries.len(),
{
    if entries.len() == 0 {
        assert(entries =~= seq![]);
        lemma_without_nothing(seq![]);
    } else {
        lemma_nothing_edited(entries.drop_last());
        lemma_without_push(entries.drop_last(), entries.last(), seq![]);
        assert(entries.drop_last().push(entries.last()) =~= entries);
    }
}

/// What stays of a list holds an entry exactly when the list does and the
/// removals do not.
proof fn lemma_what_stays_holds(entries: Seq<Seq<u8>>, remove: Seq<Seq<u8>>, entry: Seq<u8>)
    ensures
        spec_holds(spec_without(entries, remove), entry) <==> spec_holds(entries, entry)
            && !spec_holds(remove, entry),
    decreases entries.len(),
{
    if entries.len() == 0 {
        assert(entries =~= seq![]);
        lemma_without_nothing(remove);
    } else {
        let rest = entries.drop_last();
        let last = entries.last();
        assert(entries =~= rest.push(last));
        lemma_what_stays_holds(rest, remove, entry);
        lemma_without_push(rest, last, remove);
        lemma_holds_one_more(rest, last, entry);
        lemma_holds_one_more(spec_without(rest, remove), last, entry);
        if spec_same_entry(last, entry) {
            lemma_holds_in_any_case(remove, last, entry);
        }
    }
}

/// What one half of a list holds after an edit.
proof fn lemma_edited_half_holds(
    entries: Seq<Seq<u8>>,
    remove: Seq<Seq<u8>>,
    add: Seq<Seq<u8>>,
    entry: Seq<u8>,
)
    ensures
        spec_holds(spec_with(spec_without(entries, remove), add), entry) <==> spec_holds(add, entry)
            || spec_holds(entries, entry) && !spec_holds(remove, entry),
    decreases add.len(),
{
    if add.len() == 0 {
        lemma_what_stays_holds(entries, remove, entry);
    } else {
        let fewer = add.drop_last();
        let last = add.last();
        let before = spec_with(spec_without(entries, remove), fewer);
        lemma_edited_half_holds(entries, remove, fewer, entry);
        assert(add =~= fewer.push(last));
        lemma_holds_one_more(fewer, last, entry);
        lemma_holds_one_more(before, last, entry);
        if spec_same_entry(last, entry) {
            lemma_holds_in_any_case(before, last, entry);
        }
    }
}

/// Every entry of one half of a list after an edit was there or was added.
proof fn lemma_where_entries_come_from(
    entries: Seq<Seq<u8>>,
    remove: Seq<Seq<u8>>,
    add: Seq<Seq<u8>>,
)
    ensures
        forall|i: int|
            0 <= i < spec_with(spec_without(entries, remove), add).len() ==> entries.contains(
                #[trigger] spec_with(spec_without(entries, remove), add)[i],
            ) || add.contains(spec_with(spec_without(entries, remove), add)[i]),
{
    let kept = spec_without(entries, remove);
    let new = spec_with(kept, add);
    lemma_what_is_added(kept, add);
    let places = lemma_places_of_what_stays(entries, remove);
    assert forall|i: int| 0 <= i < new.len() implies entries.contains(#[trigger] new[i])
        || add.contains(new[i]) by {
        if i < kept.len() {
            assert(new[i] == new.take(kept.len() as int)[i]);
            assert(kept[i] == entries[places[i]]);
        }
    }
}

/// The places of the servers newly shut out are those servers' and no
/// others, rising.
proof fn lemma_all_newly_out(acl: Option<AclModel>, new: AclModel, servers: Seq<HostModel>)
    ensures
        forall|i: int| #[trigger]
            spec_all_newly_out(acl, new, servers).contains(i) <==> 0 <= i < servers.len()
                && spec_newly_out(acl, new, servers[i]),
        forall|a: int, b: int|
            0 <= a < b < spec_all_newly_out(acl, new, servers).len()
                ==> #[trigger] spec_all_newly_out(acl, new, servers)[a]
                < #[trigger] spec_all_newly_out(acl, new, servers)[b],
        forall|a: int|
            0 <= a < spec_all_newly_out(acl, new, servers).len() ==> 0
                <= #[trigger] spec_all_newly_out(acl, new, servers)[a] < servers.len(),
    decreases servers.len(),
{
    let out = spec_all_newly_out(acl, new, servers);
    if servers.len() > 0 {
        let fewer = servers.drop_last();
        lemma_all_newly_out(acl, new, fewer);
        let before = spec_all_newly_out(acl, new, fewer);
        assert forall|i: int| #[trigger]
            out.contains(i) <==> 0 <= i < servers.len() && spec_newly_out(acl, new, servers[i]) by {
            if out.contains(i) {
                let k = out.index_of(i);
                if k < before.len() {
                    assert(before[k] == i);
                    assert(before.contains(i));
                    assert(fewer[i] == servers[i]);
                }
            }
            if 0 <= i < servers.len() && spec_newly_out(acl, new, servers[i]) {
                if i < fewer.len() {
                    assert(fewer[i] == servers[i]);
                    assert(before.contains(i));
                    let k = before.index_of(i);
                    assert(out[k] == i);
                } else {
                    assert(out[out.len() - 1] == i);
                }
            }
        }
    }
}

/// The first fault is one, and no entry before it has any.
proof fn lemma_first_fault(entries: Seq<Seq<u8>>)
    ensures
        spec_first_fault(entries) is None <==> forall|i: int|
            0 <= i < entries.len() ==> spec_entry_fault(#[trigger] entries[i]) is None,
        spec_first_fault(entries) matches Some((at, fault)) ==> 0 <= at < entries.len()
            && spec_entry_fault(entries[at]) == Some(fault) && forall|i: int|
            0 <= i < at ==> spec_entry_fault(#[trigger] entries[i]) is None,
    decreases entries.len(),
{
    if entries.len() > 0 {
        let fewer = entries.drop_last();
        lemma_first_fault(fewer);
        assert(entries.last() == entries[entries.len() - 1]);
        assert forall|i: int| 0 <= i < fewer.len() implies #[trigger] entries[i] == fewer[i] by {}
        if let Some((at, _)) = spec_first_fault(fewer) {
            assert(fewer[at] == entries[at]);
        }
        assert forall|i: int| 0 <= i < fewer.len() implies #[trigger] fewer[i] == entries[i] by {}
    }
}

/// An entry without a wildcard matches its own name in any case and no other.
proof fn lemma_plain_entry(pattern: Seq<u8>, name: Seq<u8>)
    requires
        forall|i: int|
            0 <= i < pattern.len() ==> #[trigger] pattern[i] != 0x2a && pattern[i] != 0x3f,
    ensures
        spec_glob(pattern, name) <==> {
            &&& pattern.len() == name.len()
            &&& forall|i: int|
                0 <= i < pattern.len() ==> spec_folded(#[trigger] pattern[i]) == spec_folded(
                    name[i],
                )
        },
    decreases pattern.len(),
{
    if pattern.len() > 0 && name.len() > 0 {
        let rest = pattern.drop_first();
        let left = name.drop_first();
        assert forall|i: int| 0 <= i < rest.len() implies #[trigger] rest[i] != 0x2a && rest[i]
            != 0x3f by {
            assert(rest[i] == pattern[i + 1]);
        }
        lemma_plain_entry(rest, left);
        if spec_glob(pattern, name) {
            assert forall|i: int| 0 <= i < pattern.len() implies spec_folded(#[trigger] pattern[i])
                == spec_folded(name[i]) by {
                if i > 0 {
                    assert(spec_folded(rest[i - 1]) == spec_folded(left[i - 1]));
                }
            }
        }
        if pattern.len() == name.len() && forall|i: int|
            0 <= i < pattern.len() ==> spec_folded(#[trigger] pattern[i]) == spec_folded(name[i]) {
            assert forall|i: int| 0 <= i < rest.len() implies spec_folded(#[trigger] rest[i])
                == spec_folded(left[i]) by {
                assert(rest[i] == pattern[i + 1]);
            }
            assert(spec_folded(pattern[0]) == spec_folded(name[0]));
        }
    } else if pattern.len() > 0 {
        assert(pattern[0] != 0x2a);
    }
}

/// What stays of the list `a`, `B`, `a`, `c` of `lemma_mo19_edits_in_values`.
proof fn lemma_removals_in_values()
    ensures
        ({
            let a = seq![b'a'];
            let big_b = seq![b'B'];
            let c = seq![b'c'];
            let entries = seq![a, big_b, a, c];
            &&& spec_without(entries, seq![]) == entries
            &&& spec_without(entries, seq![seq![b'b']]) == seq![a, a, c]
            &&& spec_without(entries, seq![seq![b'A']]) == seq![big_b, c]
            &&& spec_without(entries, seq![big_b]) == seq![a, a, c]
            &&& spec_without(entries, seq![seq![b'd']]) == entries
        }),
{
    let a = seq![b'a'];
    let big_b = seq![b'B'];
    let c = seq![b'c'];
    lemma_holds_one_byte();
    lemma_what_stays_of_four(a, big_b, a, c, seq![]);
    lemma_what_stays_of_four(a, big_b, a, c, seq![seq![b'b']]);
    lemma_what_stays_of_four(a, big_b, a, c, seq![seq![b'A']]);
    lemma_what_stays_of_four(a, big_b, a, c, seq![big_b]);
    lemma_what_stays_of_four(a, big_b, a, c, seq![seq![b'd']]);
}

/// What stays of a list of four, one entry after another.
proof fn lemma_what_stays_of_four(
    one: Seq<u8>,
    two: Seq<u8>,
    three: Seq<u8>,
    four: Seq<u8>,
    remove: Seq<Seq<u8>>,
)
    ensures
        spec_without(seq![one, two, three, four], remove) == ({
            let first = if spec_holds(remove, one) {
                seq![]
            } else {
                seq![one]
            };
            let second = if spec_holds(remove, two) {
                first
            } else {
                first.push(two)
            };
            let third = if spec_holds(remove, three) {
                second
            } else {
                second.push(three)
            };
            if spec_holds(remove, four) {
                third
            } else {
                third.push(four)
            }
        }),
{
    assert(seq![one, two] =~= seq![one].push(two));
    assert(seq![one, two, three] =~= seq![one, two].push(three));
    assert(seq![one, two, three, four] =~= seq![one, two, three].push(four));
    lemma_without_nothing(remove);
    lemma_without_push(seq![], one, remove);
    lemma_without_push(seq![one], two, remove);
    lemma_without_push(seq![one, two], three, remove);
    lemma_without_push(seq![one, two, three], four, remove);
}

/// A list with one addition more.
proof fn lemma_with_one_more(entries: Seq<Seq<u8>>, add: Seq<Seq<u8>>, entry: Seq<u8>)
    ensures
        spec_with(entries, seq![]) == entries,
        spec_with(entries, add.push(entry)) == ({
            let before = spec_with(entries, add);
            if spec_holds(before, entry) {
                before
            } else {
                before.push(entry)
            }
        }),
{
    assert(add.push(entry).drop_last() =~= add);
}

} // verus!
