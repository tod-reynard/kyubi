// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which servers a link to a room or a message names, for whoever follows it
//! to join through (D1320).
//!
//! Component 221 of [verification.md](../../../docs/verification.md),
//! properties VS-1 to VS-10. The shell lists the servers it knows of in the
//! room, each with what the room itself and its members say of it, and asks
//! [`choose`]. Where the answer says that more should be known first, it
//! reads the whole member list and asks again.
//!
//! What a room publishes, its addresses, is the same whoever copies the link.
//! What this device knows of the members is not: it holds the user's own
//! accounts always and of the others those who wrote lately. So a server of
//! the user's own is named for the room's addresses alone, unless
//! `privacy.links.own_server` says otherwise.
use vstd::prelude::*;

verus! {

/// VS-1. How many servers a link names at most.
pub const MOST: usize = 3;

/// VS-4. The power level from which somebody is taken to stay in a room.
pub const LEADS_FROM: i64 = 50;

/// `privacy.links.own_server`: whether a link may name a server of the user's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnServer {
    /// Never, also where the link then names none.
    Never,
    /// Where an address of the room is on it; otherwise only where no other
    /// server is there, and after a question.
    Ask,
    /// Like any other server.
    Allow,
}

/// Whose server it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    /// None of the user's accounts is on it.
    Others,
    /// An account of the user's is on it, but not the one that is asked.
    User,
    /// The account that is asked is on it.
    Asked,
}

/// One server, as the room and its members have it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Server {
    /// The first of the room's addresses that is on it, counted from 0, the
    /// main address; `None` where none is.
    pub address: Option<u32>,
    /// The highest power level of the members on it that are known.
    pub power: i64,
    /// How many joined members on it are known.
    pub people: u32,
    /// Whose it is.
    pub whose: Whose,
    /// Whether the room's server ACL lets it in and it has a name, not an IP
    /// address alone.
    pub open: bool,
}

/// What a link names.
#[derive(Debug, PartialEq, Eq)]
pub struct Choice {
    /// The servers, by their place in the list that was given, the best first.
    pub servers: Vec<usize>,
    /// Whether the user has to agree first: all of them are the user's own.
    pub asks: bool,
    /// Whether the whole member list should be read and the question asked
    /// again: so far nothing but the user's own servers is known, or nobody on
    /// one that an address of the room names.
    pub unsure: bool,
}

/// VS-2. Whether a server can let somebody into the room, as far as is known.
/// With the whole member list, somebody has to be on it.
pub closed spec fn spec_there(server: Server, complete: bool) -> bool {
    server.open && (server.people > 0 || (server.address is Some && !complete))
}

/// VS-2 and VS-3. Whether a link may name a server without a question for it.
pub closed spec fn spec_may(server: Server, complete: bool, own: OwnServer) -> bool {
    &&& spec_there(server, complete)
    &&& match own {
        OwnServer::Never => server.whose is Others,
        OwnServer::Ask => server.whose is Others || server.address is Some,
        OwnServer::Allow => true,
    }
}

/// VS-4. Whether `a` has the more powerful member of two servers, or as
/// powerful a one and more people, or stands first.
pub open spec fn spec_leads(servers: Seq<Server>, a: int, b: int) -> bool {
    ||| servers[a].power > servers[b].power
    ||| servers[a].power == servers[b].power && servers[a].people > servers[b].people
    ||| servers[a].power == servers[b].power && servers[a].people == servers[b].people && a < b
}

/// VS-4. Whether a server can be the one of the most powerful member.
pub closed spec fn spec_could_lead(server: Server, complete: bool, own: OwnServer) -> bool {
    spec_may(server, complete, own) && server.power >= LEADS_FROM
}

/// VS-4. Whether `k` is the server of the most powerful member, of all that a
/// link may name.
pub closed spec fn spec_leader(
    servers: Seq<Server>,
    complete: bool,
    own: OwnServer,
    k: int,
) -> bool {
    &&& 0 <= k < servers.len()
    &&& spec_could_lead(servers[k], complete, own)
    &&& forall|j: int|
        0 <= j < servers.len() && j != k && #[trigger] spec_could_lead(servers[j], complete, own)
            ==> spec_leads(servers, k, j)
}

/// VS-4. The first thing servers are ordered by: the place of the room's
/// address, then the most powerful member's server, then all others.
pub closed spec fn spec_class(servers: Seq<Server>, complete: bool, own: OwnServer, k: int) -> int {
    match servers[k].address {
        Some(place) => place as int,
        None => if spec_leader(servers, complete, own, k) {
            0x1_0000_0000
        } else {
            0x1_0000_0001
        },
    }
}

/// VS-4. Whether `a` is the better server to name.
pub closed spec fn spec_before(
    servers: Seq<Server>,
    complete: bool,
    own: OwnServer,
    a: int,
    b: int,
) -> bool {
    let first = spec_class(servers, complete, own, a);
    let second = spec_class(servers, complete, own, b);
    ||| first < second
    ||| first == second && servers[a].people > servers[b].people
    ||| first == second && servers[a].people == servers[b].people && a < b
}

/// VS-1 to VS-4. Whether `chosen` is the best of the servers that a link may
/// name, in their order, and as many as there are up to [`MOST`].
pub closed spec fn spec_best(
    servers: Seq<Server>,
    complete: bool,
    own: OwnServer,
    chosen: Seq<usize>,
) -> bool {
    &&& chosen.len() <= MOST
    &&& forall|i: int|
        0 <= i < chosen.len() ==> (#[trigger] chosen[i]) < servers.len() && spec_may(
            servers[chosen[i] as int],
            complete,
            own,
        )
    &&& forall|i: int, j: int|
        0 <= i < j < chosen.len() ==> spec_before(
            servers,
            complete,
            own,
            #[trigger] chosen[i] as int,
            #[trigger] chosen[j] as int,
        )
    &&& forall|k: int|
        0 <= k < servers.len() && #[trigger] spec_may(servers[k], complete, own)
            && !chosen.contains(k as usize) ==> chosen.len() == MOST && forall|i: int|
            0 <= i < chosen.len() ==> spec_before(
                servers,
                complete,
                own,
                #[trigger] chosen[i] as int,
                k,
            )
}

/// VS-5. Whether `k` is the first server of the account that is asked.
pub closed spec fn spec_asked(servers: Seq<Server>, complete: bool, k: int) -> bool {
    &&& 0 <= k < servers.len()
    &&& servers[k].whose is Asked && spec_there(servers[k], complete)
    &&& forall|j: int|
        0 <= j < k ==> !((#[trigger] servers[j]).whose is Asked && spec_there(servers[j], complete))
}

/// VS-1 to VS-5. What a link names: the best of the servers it may name, and
/// under [`OwnServer::Ask`], where there is none, the asked account's own.
pub closed spec fn spec_servers(
    servers: Seq<Server>,
    complete: bool,
    own: OwnServer,
    chosen: Seq<usize>,
) -> bool {
    let none = forall|k: int|
        0 <= k < servers.len() ==> !#[trigger] spec_may(servers[k], complete, own);
    if own is Ask && none && exists|k: int| spec_asked(servers, complete, k) {
        chosen.len() == 1 && spec_asked(servers, complete, chosen[0] as int)
    } else {
        spec_best(servers, complete, own, chosen)
    }
}

/// VS-6. Whether none of `chosen` is a server that the user has no account on.
pub open spec fn spec_only_own(servers: Seq<Server>, chosen: Seq<usize>) -> bool {
    forall|i: int| 0 <= i < chosen.len() ==> !(servers[#[trigger] chosen[i] as int].whose is Others)
}

/// VS-7. Whether nobody is known to be on one of `chosen`.
pub open spec fn spec_unmet(servers: Seq<Server>, chosen: Seq<usize>) -> bool {
    exists|i: int| 0 <= i < chosen.len() && servers[#[trigger] chosen[i] as int].people == 0
}

/// Whether a server can let somebody in (VS-2).
fn there(server: &Server, complete: bool) -> (there: bool)
    ensures
        there == spec_there(*server, complete),
{
    server.open && (server.people > 0 || (server.address.is_some() && !complete))
}

/// Whether a link may name a server without a question for it (VS-2, VS-3).
fn may(server: &Server, complete: bool, own: OwnServer) -> (may: bool)
    ensures
        may == spec_may(*server, complete, own),
{
    there(server, complete) && match own {
        OwnServer::Never => matches!(server.whose, Whose::Others),
        OwnServer::Ask => matches!(server.whose, Whose::Others) || server.address.is_some(),
        OwnServer::Allow => true,
    }
}

/// The server of the most powerful member (VS-4).
fn leader(servers: &[Server], complete: bool, own: OwnServer) -> (leader: Option<usize>)
    ensures
        match leader {
            Some(k) => spec_leader(servers@, complete, own, k as int),
            None => forall|k: int|
                0 <= k < servers.len() ==> !#[trigger] spec_could_lead(servers[k], complete, own),
        },
{
    let mut best: Option<usize> = None;
    for k in 0..servers.len()
        invariant
            match best {
                Some(b) => {
                    &&& b < k
                    &&& spec_could_lead(servers[b as int], complete, own)
                    &&& forall|j: int|
                        0 <= j < k && j != b && #[trigger] spec_could_lead(
                            servers[j],
                            complete,
                            own,
                        ) ==> spec_leads(servers@, b as int, j)
                },
                None => forall|j: int|
                    0 <= j < k ==> !#[trigger] spec_could_lead(servers[j], complete, own),
            },
    {
        let server = &servers[k];
        if may(server, complete, own) && server.power >= LEADS_FROM {
            let better = match best {
                None => true,
                Some(b) => server.power > servers[b].power || (server.power == servers[b].power
                    && server.people > servers[b].people),
            };
            if better {
                best = Some(k);
            }
        }
    }
    best
}

/// The first thing servers are ordered by (VS-4).
fn class(servers: &[Server], leader: Option<usize>, k: usize) -> (class: u64)
    requires
        k < servers.len(),
    ensures
        class == match servers[k as int].address {
            Some(place) => place as int,
            None => if leader == Some(k) {
                0x1_0000_0000
            } else {
                0x1_0000_0001
            },
        },
{
    match servers[k].address {
        Some(place) => u64::from(place),
        None => match leader {
            Some(first) if first == k => 0x1_0000_0000,
            _ => 0x1_0000_0001,
        },
    }
}

/// Whether `k` is in `chosen`.
#[expect(clippy::ptr_arg, reason = "the list is the `Vec` that `choose` is building")]
fn holds(chosen: &Vec<usize>, k: usize) -> (holds: bool)
    ensures
        holds == chosen@.contains(k),
{
    // `while` loops here and below: clippy's `needless_range_loop` refuses a
    // `for` over the indices.
    let mut i = 0;
    while i < chosen.len()
        invariant
            i <= chosen.len(),
            forall|j: int| 0 <= j < i ==> chosen[j] != k,
        decreases chosen.len() - i,
    {
        if chosen[i] == k {
            return true;
        }
        i += 1;
    }
    false
}

/// The best server that a link may name and that `chosen` has not (VS-4).
fn next(
    servers: &[Server],
    complete: bool,
    own: OwnServer,
    leader: Option<usize>,
    chosen: &Vec<usize>,
) -> (next: Option<usize>)
    requires
        match leader {
            Some(k) => spec_leader(servers@, complete, own, k as int),
            None => forall|k: int|
                0 <= k < servers.len() ==> !#[trigger] spec_could_lead(servers[k], complete, own),
        },
    ensures
        match next {
            Some(b) => {
                &&& b < servers.len()
                &&& spec_may(servers[b as int], complete, own)
                &&& !chosen@.contains(b)
                &&& forall|k: int|
                    0 <= k < servers.len() && k != b && #[trigger] spec_may(
                        servers[k],
                        complete,
                        own,
                    ) && !chosen@.contains(k as usize) ==> spec_before(
                        servers@,
                        complete,
                        own,
                        b as int,
                        k,
                    )
            },
            None => forall|k: int|
                0 <= k < servers.len() && #[trigger] spec_may(servers[k], complete, own)
                    ==> chosen@.contains(k as usize),
        },
{
    let mut best: Option<usize> = None;
    for k in 0..servers.len()
        invariant
            match leader {
                Some(l) => spec_leader(servers@, complete, own, l as int),
                None => forall|l: int|
                    0 <= l < servers.len() ==> !#[trigger] spec_could_lead(
                        servers[l],
                        complete,
                        own,
                    ),
            },
            match best {
                Some(b) => {
                    &&& b < k
                    &&& spec_may(servers[b as int], complete, own)
                    &&& !chosen@.contains(b)
                    &&& forall|j: int|
                        0 <= j < k && j != b && #[trigger] spec_may(servers[j], complete, own)
                            && !chosen@.contains(j as usize) ==> spec_before(
                            servers@,
                            complete,
                            own,
                            b as int,
                            j,
                        )
                },
                None => forall|j: int|
                    0 <= j < k && #[trigger] spec_may(servers[j], complete, own)
                        ==> chosen@.contains(j as usize),
            },
    {
        if may(&servers[k], complete, own) && !holds(chosen, k) {
            let better = match best {
                None => true,
                Some(b) => {
                    let (first, second) = (class(servers, leader, k), class(servers, leader, b));
                    first < second || (first == second && servers[k].people > servers[b].people)
                },
            };
            if better {
                best = Some(k);
            }
        }
    }
    best
}

/// The first server of the account that is asked (VS-5).
fn asked(servers: &[Server], complete: bool) -> (asked: Option<usize>)
    ensures
        match asked {
            Some(k) => spec_asked(servers@, complete, k as int),
            None => forall|k: int| !spec_asked(servers@, complete, k),
        },
{
    let mut k = 0;
    while k < servers.len()
        invariant
            k <= servers.len(),
            forall|j: int|
                0 <= j < k ==> !((#[trigger] servers[j]).whose is Asked && spec_there(
                    servers[j],
                    complete,
                )),
        decreases servers.len() - k,
    {
        if matches!(servers[k].whose, Whose::Asked) && there(&servers[k], complete) {
            return Some(k);
        }
        k += 1;
    }
    None
}

/// Says which of `servers` a link names. `complete` is whether the whole
/// member list of the room is known, and `own` is the resolved
/// `privacy.links.own_server`.
///
/// - VS-1: at most three servers, none twice, each one of the list.
/// - VS-2: each is let in by the room and has a name, and somebody is on it,
///   or may be while the member list is not known.
/// - VS-3: a server of the user's own is named only where the setting allows
///   it, or an address of the room is on it, or after a question.
/// - VS-4: the servers of the room's addresses come first, in their order;
///   then that of the most powerful member, from level 50; then those with
///   the most people. None that is left out is better than one named.
/// - VS-5: where a link may name none, and the setting is `ask`, it names that
///   of the account that is asked.
/// - VS-6: the user is asked exactly where the setting is `ask` and the link
///   names servers of the user's own alone.
/// - VS-7: the member list should be read exactly where it is not known and
///   the link names a server on which nobody is known, or none but the user's
///   own, unless the setting lets it.
/// - VS-8: the function has no precondition and never panics.
pub fn choose(servers: &[Server], complete: bool, own: OwnServer) -> (choice: Choice)
    ensures
        spec_servers(servers@, complete, own, choice.servers@),
        // VS-1.
        choice.servers.len() <= 3,
        forall|i: int|
            0 <= i < choice.servers.len() ==> (#[trigger] choice.servers[i]) < servers.len(),
        choice.servers@.no_duplicates(),
        // VS-2.
        forall|i: int|
            0 <= i < choice.servers.len() ==> {
                let server = servers[#[trigger] choice.servers[i] as int];
                &&& server.open
                &&& server.people == 0 ==> !complete && server.address is Some
            },
        // VS-3.
        forall|i: int|
            0 <= i < choice.servers.len() && !(
            servers[#[trigger] choice.servers[i] as int].whose is Others) ==> {
                ||| own is Allow
                ||| own is Ask && servers[choice.servers[i] as int].address is Some
                ||| own is Ask && choice.asks && choice.servers.len() == 1
            },
        // VS-6.
        choice.asks <==> own is Ask && choice.servers.len() > 0 && spec_only_own(
            servers@,
            choice.servers@,
        ),
        // VS-7.
        choice.unsure <==> !complete && {
            ||| spec_unmet(servers@, choice.servers@)
            ||| spec_only_own(servers@, choice.servers@) && (own is Allow ==> choice.servers.len()
                == 0)
        },
{
    let leader = leader(servers, complete, own);
    let mut chosen: Vec<usize> = Vec::new();
    let mut full = false;
    while chosen.len() < MOST && !full
        invariant
            match leader {
                Some(k) => spec_leader(servers@, complete, own, k as int),
                None => forall|k: int|
                    0 <= k < servers.len() ==> !#[trigger] spec_could_lead(
                        servers[k],
                        complete,
                        own,
                    ),
            },
            chosen.len() <= MOST,
            chosen@.no_duplicates(),
            forall|i: int|
                0 <= i < chosen.len() ==> (#[trigger] chosen[i]) < servers.len() && spec_may(
                    servers[chosen[i] as int],
                    complete,
                    own,
                ),
            forall|i: int, j: int|
                0 <= i < j < chosen.len() ==> spec_before(
                    servers@,
                    complete,
                    own,
                    #[trigger] chosen[i] as int,
                    #[trigger] chosen[j] as int,
                ),
            forall|k: int, i: int|
                0 <= k < servers.len() && 0 <= i < chosen.len() && #[trigger] spec_may(
                    servers[k],
                    complete,
                    own,
                ) && !chosen@.contains(k as usize) ==> spec_before(
                    servers@,
                    complete,
                    own,
                    #[trigger] chosen[i] as int,
                    k,
                ),
            full ==> forall|k: int|
                0 <= k < servers.len() && #[trigger] spec_may(servers[k], complete, own)
                    ==> chosen@.contains(k as usize),
        decreases
                MOST - chosen.len(),
                (if full {
                    0int
                } else {
                    1int
                }),
    {
        match next(servers, complete, own, leader, &chosen) {
            Some(best) => {
                let ghost before = chosen@;
                proof {
                    let after = before.push(best);
                    assert(forall|k: usize| after.contains(k) <==> before.contains(k) || k == best)
                        by {
                        assert(after[before.len() as int] == best);
                        assert forall|k: usize| before.contains(k) implies after.contains(k) by {
                            let i = before.index_of(k);
                            assert(after[i] == k);
                        }
                    }
                }
                chosen.push(best);
            },
            None => full = true,
        }
    }
    assert(spec_best(servers@, complete, own, chosen@));
    if chosen.is_empty() && matches!(own, OwnServer::Ask) {
        if let Some(k) = asked(servers, complete) {
            chosen.push(k);
            assert(spec_asked(servers@, complete, chosen@[0] as int));
        }
    } else if matches!(own, OwnServer::Ask) {
        assert(spec_may(servers[chosen@[0] as int], complete, own));
    }
    assert(spec_servers(servers@, complete, own, chosen@));
    let mut only_own = true;
    let mut unmet = false;
    for i in 0..chosen.len()
        invariant
            forall|i: int| 0 <= i < chosen.len() ==> (#[trigger] chosen[i]) < servers.len(),
            only_own <==> forall|j: int|
                0 <= j < i ==> !(servers[#[trigger] chosen[j] as int].whose is Others),
            unmet <==> exists|j: int|
                0 <= j < i && servers[#[trigger] chosen[j] as int].people == 0,
    {
        if matches!(servers[chosen[i]].whose, Whose::Others) {
            only_own = false;
        }
        if servers[chosen[i]].people == 0 {
            unmet = true;
        }
    }
    let none = chosen.is_empty();
    Choice {
        asks: matches!(own, OwnServer::Ask) && !none && only_own,
        unsure: !complete && (unmet || (only_own && (none || !matches!(own, OwnServer::Allow)))),
        servers: chosen,
    }
}

/// Says whether a link in a message may name a room by its main address, which
/// is on a server of `whose`.
///
/// - VS-9: it may, but for an address on a server of the user's own where the
///   setting is `never`. The address is the same for everybody.
/// - VS-8: the function has no precondition and never panics.
pub fn by_address(whose: Whose, own: OwnServer) -> (may: bool)
    ensures
        may <==> (own is Never ==> whose is Others),
        // VS-9 in literal terms.
        whose is Others ==> may,
        !(own is Never) ==> may,
        whose is Asked && own is Never ==> !may,
        whose is User && own is Never ==> !may,
{
    match (whose, own) {
        (Whose::Others, _) | (_, OwnServer::Ask | OwnServer::Allow) => true,
        (Whose::User | Whose::Asked, OwnServer::Never) => false,
    }
}

/// The servers that a link in a message names, which asks nobody. `another` is
/// whether an account may send it that isn't the one that was asked.
///
/// - VS-10: those of the choice, but none where the user would have to agree
///   and another account may be the sender. Who sends a message names their
///   own server with it, and no other account's.
/// - VS-8: the function has no precondition and never panics.
pub fn in_message(choice: Choice, another: bool) -> (servers: Vec<usize>)
    ensures
        servers@ == if choice.asks && another {
            Seq::empty()
        } else {
            choice.servers@
        },
        // VS-10 in literal terms.
        choice.asks && another ==> servers.len() == 0,
        !another ==> servers@ == choice.servers@,
        !choice.asks ==> servers@ == choice.servers@,
{
    if choice.asks && another {
        Vec::new()
    } else {
        choice.servers
    }
}

/// VS-4. There is one best choice, so the answer follows from the list, the
/// setting and whether the members are known.
pub proof fn lemma_vs4_one_answer(
    servers: Seq<Server>,
    complete: bool,
    own: OwnServer,
    one: Seq<usize>,
    other: Seq<usize>,
)
    requires
        servers.len() <= usize::MAX,
        spec_servers(servers, complete, own, one),
        spec_servers(servers, complete, own, other),
    ensures
        one == other,
{
    let none = forall|k: int|
        0 <= k < servers.len() ==> !#[trigger] spec_may(servers[k], complete, own);
    if own is Ask && none && exists|k: int| spec_asked(servers, complete, k) {
        assert(one =~= other);
    } else {
        lemma_prefix(servers, complete, own, one, other, one.len() as int);
        lemma_prefix(servers, complete, own, other, one, other.len() as int);
        assert(one =~= other);
    }
}

/// The first `n` of one best choice are the first of any other.
proof fn lemma_prefix(
    servers: Seq<Server>,
    complete: bool,
    own: OwnServer,
    one: Seq<usize>,
    other: Seq<usize>,
    n: int,
)
    requires
        servers.len() <= usize::MAX,
        spec_best(servers, complete, own, one),
        spec_best(servers, complete, own, other),
        0 <= n <= one.len(),
    ensures
        n <= other.len(),
        forall|i: int| 0 <= i < n ==> one[i] == other[i],
    decreases n,
{
    if n > 0 {
        lemma_prefix(servers, complete, own, one, other, n - 1);
        let a = one[n - 1];
        assert(spec_may(servers[a as int], complete, own));
        if other.len() < n {
            assert(!other.contains(a)) by {
                if other.contains(a) {
                    let i = other.index_of(a);
                    assert(one[i] == a);
                    assert(spec_before(servers, complete, own, one[i] as int, one[n - 1] as int));
                }
            }
            assert(false);
        }
        let b = other[n - 1];
        assert(spec_may(servers[b as int], complete, own));
        if a != b {
            assert(spec_before(servers, complete, own, b as int, a as int)) by {
                if other.contains(a) {
                    let i = other.index_of(a);
                    if i < n - 1 {
                        assert(one[i] == a);
                        assert(spec_before(
                            servers,
                            complete,
                            own,
                            one[i] as int,
                            one[n - 1] as int,
                        ));
                    }
                    assert(spec_before(
                        servers,
                        complete,
                        own,
                        other[n - 1] as int,
                        other[i] as int,
                    ));
                }
            }
            assert(spec_before(servers, complete, own, a as int, b as int)) by {
                if one.contains(b) {
                    let i = one.index_of(b);
                    if i < n - 1 {
                        assert(other[i] == b);
                        assert(spec_before(
                            servers,
                            complete,
                            own,
                            other[i] as int,
                            other[n - 1] as int,
                        ));
                    }
                    assert(spec_before(servers, complete, own, one[n - 1] as int, one[i] as int));
                }
            }
        }
    }
}

/// Who leads is the same in two lists whose servers that could are the same.
proof fn lemma_same_leader(
    servers: Seq<Server>,
    others: Seq<Server>,
    complete: bool,
    own: OwnServer,
    k: int,
)
    requires
        servers.len() == others.len(),
        spec_leader(servers, complete, own, k),
        forall|j: int|
            0 <= j < servers.len() ==> #[trigger] spec_could_lead(servers[j], complete, own)
                == spec_could_lead(others[j], complete, own),
        forall|j: int|
            0 <= j < servers.len() && #[trigger] spec_could_lead(servers[j], complete, own)
                ==> servers[j] == others[j],
    ensures
        spec_leader(others, complete, own, k),
{
    assert forall|j: int|
        0 <= j < others.len() && j != k && #[trigger] spec_could_lead(
            others[j],
            complete,
            own,
        ) implies spec_leads(others, k, j) by {
        assert(spec_could_lead(servers[j], complete, own));
        assert(spec_could_lead(servers[k], complete, own));
    }
}

/// VS-3. A link says nothing of the user's own servers. Where it names another
/// server, and the setting is not `allow`, it stays the same whatever becomes
/// of the members on servers of the user's own that no address of the room is
/// on: how many they are and how powerful. Nobody at all is as if the server were
/// not listed.
pub proof fn lemma_vs3_own_servers_change_nothing(
    servers: Seq<Server>,
    others: Seq<Server>,
    complete: bool,
    own: OwnServer,
    chosen: Seq<usize>,
)
    requires
        !(own is Allow),
        spec_servers(servers, complete, own, chosen),
        !spec_only_own(servers, chosen),
        servers.len() == others.len(),
        forall|k: int|
            0 <= k < servers.len() ==> (#[trigger] servers[k] == others[k] || {
                &&& !(servers[k].whose is Others) && servers[k].address is None
                &&& !(others[k].whose is Others) && others[k].address is None
            }),
    ensures
        spec_servers(others, complete, own, chosen),
{
    assert forall|k: int| 0 <= k < servers.len() implies #[trigger] spec_may(
        servers[k],
        complete,
        own,
    ) == spec_may(others[k], complete, own) by {
        assert(servers[k] == servers[k]);
    }
    assert forall|k: int| 0 <= k < servers.len() implies #[trigger] spec_could_lead(
        servers[k],
        complete,
        own,
    ) == spec_could_lead(others[k], complete, own) && (spec_could_lead(servers[k], complete, own)
        ==> servers[k] == others[k]) by {
        assert(spec_may(servers[k], complete, own) == spec_may(others[k], complete, own));
    }
    assert forall|k: int| 0 <= k < servers.len() implies spec_leader(servers, complete, own, k)
        == #[trigger] spec_leader(others, complete, own, k) by {
        if spec_leader(servers, complete, own, k) {
            lemma_same_leader(servers, others, complete, own, k);
        }
        if spec_leader(others, complete, own, k) {
            lemma_same_leader(others, servers, complete, own, k);
        }
    }
    assert forall|k: int|
        0 <= k < servers.len() && #[trigger] spec_may(servers[k], complete, own) implies servers[k]
        == others[k] && spec_class(servers, complete, own, k) == spec_class(
        others,
        complete,
        own,
        k,
    ) by {
        assert(spec_leader(servers, complete, own, k) == spec_leader(others, complete, own, k));
    }
    let c = choose|i: int|
        0 <= i < chosen.len() && servers[#[trigger] chosen[i] as int].whose is Others;
    assert(spec_best(servers, complete, own, chosen));
    assert(spec_may(servers[chosen[c] as int], complete, own));
    assert forall|k: int|
        0 <= k < others.len() && #[trigger] spec_may(others[k], complete, own) && !chosen.contains(
            k as usize,
        ) implies chosen.len() == MOST && forall|i: int|
        0 <= i < chosen.len() ==> spec_before(
            others,
            complete,
            own,
            #[trigger] chosen[i] as int,
            k,
        ) by {
        assert(spec_may(servers[k], complete, own));
        assert forall|i: int| 0 <= i < chosen.len() implies spec_before(
            others,
            complete,
            own,
            #[trigger] chosen[i] as int,
            k,
        ) by {
            assert(spec_may(servers[chosen[i] as int], complete, own));
        }
    }
    assert(spec_best(others, complete, own, chosen));
}

/// Of a list of at most four servers, `best` is what is chosen.
proof fn lemma_example(
    servers: Seq<Server>,
    complete: bool,
    own: OwnServer,
    chosen: Seq<usize>,
    best: Seq<usize>,
)
    requires
        servers.len() <= 4,
        spec_servers(servers, complete, own, best),
    ensures
        spec_servers(servers, complete, own, chosen) ==> chosen == best,
{
    if spec_servers(servers, complete, own, chosen) {
        lemma_vs4_one_answer(servers, complete, own, chosen, best);
    }
}

/// VS-3 to VS-7 in values. The account's own server has the most people and
/// the most powerful of them, as where only its own members are known.
pub proof fn lemma_vs3_examples(chosen: Seq<usize>)
    ensures
        ({
            let high = Server {
                address: Some(0),
                power: 100,
                people: 1,
                whose: Whose::Others,
                open: true,
            };
            let own = Server {
                address: None,
                power: 100,
                people: 9,
                whose: Whose::Asked,
                open: true,
            };
            let big = Server {
                address: None,
                power: 0,
                people: 7,
                whose: Whose::Others,
                open: true,
            };
            let led = Server {
                address: None,
                power: 50,
                people: 1,
                whose: Whose::Others,
                open: true,
            };
            let small = Server {
                address: None,
                power: 49,
                people: 2,
                whose: Whose::Others,
                open: true,
            };
            let named = Server {
                address: Some(1),
                power: 0,
                people: 1,
                whose: Whose::Others,
                open: true,
            };
            let main = Server {
                address: Some(0),
                power: 0,
                people: 1,
                whose: Whose::User,
                open: true,
            };
            let shut = Server {
                address: Some(0),
                power: 100,
                people: 9,
                whose: Whose::Others,
                open: false,
            };
            let gone = Server {
                address: Some(0),
                power: 0,
                people: 0,
                whose: Whose::Others,
                open: true,
            };
            // The most powerful member's server, then by people. The own one
            // is left out.
            &&& spec_servers(seq![own, small, big, led], true, OwnServer::Ask, chosen) ==> chosen
                == seq![
                3usize,
                2,
                1,
            ]
            // As the specification recommends it, with the own one.
            &&& spec_servers(seq![own, small, big, led], true, OwnServer::Allow, chosen) ==> chosen
                == seq![
                0usize,
                2,
                1,
            ]
            // The room's addresses first, the main one before the others, also
            // where it is on a server of the user's.
            &&& spec_servers(seq![big, named, main, own], true, OwnServer::Ask, chosen) ==> chosen
                == seq![2usize, 1, 0]
            &&& spec_servers(seq![big, named, main, own], true, OwnServer::Never, chosen) ==> chosen
                == seq![
                1usize,
                0,
            ]
            // A server that the room shuts out, or that nobody is on any more.
            &&& spec_servers(seq![shut, gone, small], true, OwnServer::Ask, chosen) ==> chosen
                == seq![2usize]
            // Whether anybody is on it is not known.
            &&& spec_servers(seq![shut, gone, small], false, OwnServer::Ask, chosen) ==> chosen
                == seq![
                1usize,
                2,
            ]
            // The most powerful member is on the address's server, which is
            // named already, so the others go by people alone.
            &&& spec_servers(seq![high, led, big, small], true, OwnServer::Ask, chosen) ==> chosen
                == seq![0usize, 2, 3]
            // Nobody else is there.
            &&& spec_servers(seq![own], true, OwnServer::Ask, chosen) ==> chosen == seq![0usize]
            &&& spec_servers(seq![own], true, OwnServer::Never, chosen) ==> chosen == Seq::<
                usize,
            >::empty()
        }),
{
    let high = Server { address: Some(0), power: 100, people: 1, whose: Whose::Others, open: true };
    let own = Server { address: None, power: 100, people: 9, whose: Whose::Asked, open: true };
    let big = Server { address: None, power: 0, people: 7, whose: Whose::Others, open: true };
    let led = Server { address: None, power: 50, people: 1, whose: Whose::Others, open: true };
    let small = Server { address: None, power: 49, people: 2, whose: Whose::Others, open: true };
    let named = Server { address: Some(1), power: 0, people: 1, whose: Whose::Others, open: true };
    let main = Server { address: Some(0), power: 0, people: 1, whose: Whose::User, open: true };
    let shut = Server {
        address: Some(0),
        power: 100,
        people: 9,
        whose: Whose::Others,
        open: false,
    };
    let gone = Server { address: Some(0), power: 0, people: 0, whose: Whose::Others, open: true };
    let all = seq![own, small, big, led];
    assert(spec_leader(all, true, OwnServer::Ask, 3));
    assert(spec_best(all, true, OwnServer::Ask, seq![3, 2, 1])) by {
        assert(seq![3usize, 2, 1][0] == 3);
        assert(seq![3usize, 2, 1][1] == 2);
        assert(seq![3usize, 2, 1][2] == 1);
    }
    assert(spec_may(all[3], true, OwnServer::Ask));
    lemma_example(all, true, OwnServer::Ask, chosen, seq![3, 2, 1]);
    assert(spec_leader(all, true, OwnServer::Allow, 0));
    assert(!spec_leader(all, true, OwnServer::Allow, 3)) by {
        assert(spec_could_lead(all[0], true, OwnServer::Allow));
    }
    assert(spec_best(all, true, OwnServer::Allow, seq![0, 2, 1])) by {
        assert(seq![0usize, 2, 1][0] == 0);
        assert(seq![0usize, 2, 1][1] == 2);
        assert(seq![0usize, 2, 1][2] == 1);
    }
    lemma_example(all, true, OwnServer::Allow, chosen, seq![0, 2, 1]);
    lemma_example(seq![big, named, main, own], true, OwnServer::Ask, chosen, seq![2, 1, 0]);
    lemma_example(seq![big, named, main, own], true, OwnServer::Never, chosen, seq![1, 0]);
    let past = seq![shut, gone, small];
    assert(spec_best(past, true, OwnServer::Ask, seq![2])) by {
        assert(seq![2usize][0] == 2);
        assert(!spec_may(past[0], true, OwnServer::Ask));
        assert(!spec_may(past[1], true, OwnServer::Ask));
    }
    assert(spec_may(past[2], true, OwnServer::Ask));
    lemma_example(past, true, OwnServer::Ask, chosen, seq![2]);
    lemma_example(seq![shut, gone, small], false, OwnServer::Ask, chosen, seq![1, 2]);
    let met = seq![high, led, big, small];
    assert(spec_leader(met, true, OwnServer::Ask, 0));
    assert(!spec_leader(met, true, OwnServer::Ask, 1)) by {
        assert(spec_could_lead(met[0], true, OwnServer::Ask));
    }
    assert(spec_best(met, true, OwnServer::Ask, seq![0, 2, 3])) by {
        assert(seq![0usize, 2, 3][0] == 0);
        assert(seq![0usize, 2, 3][1] == 2);
        assert(seq![0usize, 2, 3][2] == 3);
    }
    assert(spec_may(met[0], true, OwnServer::Ask));
    lemma_example(met, true, OwnServer::Ask, chosen, seq![0, 2, 3]);
    lemma_example(seq![own], true, OwnServer::Ask, chosen, seq![0]);
    lemma_example(seq![own], true, OwnServer::Never, chosen, seq![]);
}

} // verus!
