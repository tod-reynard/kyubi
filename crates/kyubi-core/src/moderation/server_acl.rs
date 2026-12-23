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
use super::{EditRefusal, Own};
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
    // The verus-specifier's stub (the ledger's entry "Moderation").
    let _ = (pattern, name);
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
    // The verus-specifier's stub (the ledger's entry "Moderation").
    let _ = (acl, glob_matches(&host.name, &host.name));
    false
}

/// Says what is wrong with an entry as typed; `None` when some server's name
/// could match it.
///
/// - MO-18: an entry has a fault exactly when no server's name can match it
///   (`lemma_mo18_a_fault_is_an_entry_no_host_matches`). It is `Empty` when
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
    // The verus-specifier's stub (the ledger's entry "Moderation").
    let _ = entry;
    None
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
    // The verus-specifier's stub (the ledger's entry "Moderation").
    let _ = (acl, edit);
    ServerAcl { allow: Vec::new(), deny: Vec::new(), ip_literals: false }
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
    // The verus-specifier's stub (the ledger's entry "Moderation").
    let _ = (room, own, needed, acl, edit, host, servers, agreed);
    AclStep::Refuse(EditRefusal::NotInRoom)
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
}

/// MO-16. `*` and a rest, such as `*.evil.example`, matches exactly the names
/// that end in what the rest matches, and `*` alone matches every name.
pub proof fn lemma_mo16_a_star_takes_any_run(rest: Seq<u8>, name: Seq<u8>)
    ensures
        spec_glob(seq![0x2a], name),
        spec_glob(seq![0x2a] + rest, name) <==> exists|at: int|
            0 <= at <= name.len() && spec_glob(rest, #[trigger] name.skip(at)),
{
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
}

/// MO-18. An entry has a fault exactly when no server's name can match it.
pub proof fn lemma_mo18_a_fault_is_an_entry_no_host_matches(entry: Seq<u8>)
    ensures
        spec_entry_fault(entry) is Some <==> forall|name: Seq<u8>| #[trigger]
            spec_could_be_host(name) ==> !spec_glob(entry, name),
{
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
}

} // verus!
