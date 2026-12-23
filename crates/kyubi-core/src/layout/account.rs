// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Edits that follow an account: `close_account`, which removes every
//! trace of a removed account from the workspace (LT-32), and
//! `replace_context`, which swaps a panel for one of another context when
//! the user sends as another account (LT-31).
use super::arena::Arena;
use super::drops::insert_ascending;
#[cfg(verus_only)]
use super::edit::*;
#[cfg(verus_only)]
use super::frame::*;
#[cfg(verus_only)]
use super::links::*;
#[cfg(verus_only)]
use super::local::*;
#[cfg(verus_only)]
use super::model::*;
use super::moves::is_start;
use super::open::OpenOut;
#[cfg(verus_only)]
use super::open::*;
#[cfg(verus_only)]
use super::ops::*;
#[cfg(verus_only)]
use super::props::lemma_lt4_closes_in_order_leave_the_rest;
#[cfg(verus_only)]
use super::repair::*;
#[cfg(verus_only)]
use super::shape::{
    lemma_centre_root_holds, lemma_made_start, lemma_no_second_start, lemma_start_stays,
};
#[cfg(verus_only)]
use super::trace::{
    CloseTrace, ascending, closes_in_order, lemma_ascending_distinct, lemma_trace_push, trace_upto,
};
#[cfg(verus_only)]
use super::util::*;
use super::util::{get, vec_copy};
#[cfg(verus_only)]
use super::*;
use super::{
    AcctRef, ClosedPanel, ContextKey, EditError, Layout, Link, PanelAccounts, PanelFacts, PanelId,
};
#[cfg(verus_only)]
use super::{NodeId, OpenedAs};
use vstd::prelude::*;

verus! {

/// The context of a panel with these facts names account `a` alone.
pub open spec fn bound_to(facts: PanelFacts, a: AcctRef) -> bool {
    facts.accounts == PanelAccounts::One(a)
}

/// LT-32 (L1-1): every panel of the centre names account `a` alone, so
/// that `close_account(a)` empties the centre and a start panel must take
/// its panels' place. A start panel names no account (WF-10), so a centre
/// that holds one is never emptied.
pub open spec fn centre_bound_to(m: LayoutModel, a: AcctRef) -> bool {
    forall|q: PanelId| #[trigger]
        m.info.contains_key(q) && m.panel_region(q) is Centre ==> bound_to(m.info[q].facts, a)
}

/// The jump-list entries that do not name account `a`.
pub open spec fn facts_not_of(a: AcctRef) -> spec_fn(PanelFacts) -> bool {
    |f: PanelFacts| !bound_to(f, a)
}

/// The closed-list entries that do not name account `a`.
pub open spec fn entry_not_of(a: AcctRef) -> spec_fn(ClosedPanel) -> bool {
    |e: ClosedPanel| !bound_to(e.facts, a)
}

/// What `close_account(a)` does to the arrangement (LT-32): exactly the
/// panels bound to `a` are removed, by `close`'s rules. Every panel that
/// stays keeps its facts, its group, its region and, unless the panel that
/// opened it is gone, its mark (LT-20, LT-30); any panel that joins is a
/// fresh start panel, made when the centre lost its last panel; no dock's
/// size changes; and focus, zoom, the focus history and the docks are as
/// the closes leave them ([`closes_leave`]).
pub open spec fn close_account_post(
    m: LayoutModel,
    m2: LayoutModel,
    a: AcctRef,
    next: nat,
    next2: nat,
    start_key: ContextKey,
) -> bool {
    &&& forall|q: PanelId| #[trigger]
        m.info.contains_key(q) ==> (m2.info.contains_key(q) <==> !bound_to(m.info[q].facts, a))
    &&& forall|q: PanelId| #[trigger]
        m2.info.contains_key(q) && !m.info.contains_key(q) ==> next <= q.spec_raw() < next2
            && m2.info[q].facts == start_facts(start_key)
    &&& survivors_stay(m, m2)
    &&& marks_stay(m, m2)
    &&& closes_leave(m, m2)
    &&& next <= next2
    &&& m2.dock_size == m.dock_size
}

/// LT-32: `close_account(a)` takes the arrangement `m` to `m2` one panel
/// after another, each closed by `close`'s rules ([`closes_in_order`]).
/// The panels closed are those bound to `a`, each once, lowest `PanelId`
/// first ([`ascending`]), as a load drops panels. So the trees, their
/// weights and every tab that stays are what those closes leave, and one
/// arrangement gives one result.
pub open spec fn account_closed_in_steps(
    m: LayoutModel,
    m2: LayoutModel,
    a: AcctRef,
    next: nat,
    next2: nat,
    start_key: ContextKey,
) -> bool {
    exists|t: CloseTrace, victims: Seq<PanelId>| #[trigger]
        closes_in_order(t, m, m2, victims, next, next2, start_key) && ascending(victims) && forall|
            q: PanelId,
        |
            victims.contains(q) <==> m.info.contains_key(q) && bound_to(m.info[q].facts, a)
}

/// The workspace after `close_account(a)` installed the arrangement `now`
/// (LT-32): the entries of the closed list and of the jump list that name
/// `a` are gone, the position in the jump list is among the entries that
/// stay, the undo and redo stacks are empty, so that no undo brings back a
/// panel of the removed account, and the panel counter is at `next`.
pub open spec fn account_closed(
    w: WorkspaceModel,
    now: LayoutModel,
    a: AcctRef,
    next: nat,
) -> WorkspaceModel {
    let jumps = keep(w.jumps, facts_not_of(a));
    let at = keep(w.jumps.take(w.jump_at as int), facts_not_of(a)).len();
    WorkspaceModel {
        now,
        undo: Seq::empty(),
        redo: Seq::empty(),
        closed: keep(w.closed, entry_not_of(a)),
        jumps: jumps_after(jumps, at, now),
        jump_at: jump_at_after(jumps, at, now),
        next_panel: next,
        resize_run: None,
        retired: retired_after(w, now),
        ..w
    }
}

/// Whether these accounts are account `a` alone.
fn is_bound(accounts: PanelAccounts, a: AcctRef) -> (r: bool)
    ensures
        r == (accounts == PanelAccounts::One(a)),
{
    match accounts {
        PanelAccounts::One(x) => x.same(a),
        _ => false,
    }
}

impl Arena {
    /// `close_account`: closes every panel bound to account `a`, by
    /// `close`'s rules (LT-32). Returns the panel counter afterwards.
    #[expect(
        clippy::many_single_char_names,
        reason = "the names are those of the property's statement in docs/verification.md"
    )]
    pub(crate) fn close_account_op(
        &mut self,
        a: AcctRef,
        next_panel: u64,
        start_key: ContextKey,
    ) -> (r: Result<u64, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(next2) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& close_account_post(
                        old(self)@,
                        final(self)@,
                        a,
                        next_panel as nat,
                        next2 as nat,
                        start_key,
                    )
                    &&& account_closed_in_steps(
                        old(self)@,
                        final(self)@,
                        a,
                        next_panel as nat,
                        next2 as nat,
                        start_key,
                    )
                    &&& final(self)@.panels_below(next2 as nat)
                },
                Err(e) => e is Exhausted && next_panel == u64::MAX && centre_bound_to(
                    old(self)@,
                    a,
                ),
            },
    {
        let ghost m = self@;
        let ids = self.panel_ids();
        let mut victims: Vec<PanelId> = Vec::new();
        let mut i: usize = 0;
        while i < ids.len()
            invariant
                i <= ids@.len(),
                self.repr_ok(),
                self@ == m,
                ids@.no_duplicates(),
                forall|q: PanelId| ids@.contains(q) <==> m.info.contains_key(q),
                ascending(victims@),
                forall|q: PanelId|
                    victims@.contains(q) <==> ids@.take(i as int).contains(q) && bound_to(
                        m.info[q].facts,
                        a,
                    ),
            decreases ids@.len() - i,
        {
            let q0 = get(&ids, i);
            proof {
                assert(ids@.contains(ids@[i as int]));
                lemma_push_contains(ids@.take(i as int), q0);
                assert(ids@.take(i as int + 1) =~= ids@.take(i as int).push(q0));
                if ids@.take(i as int).contains(q0) {
                    let x = choose|x: int|
                        0 <= x < ids@.take(i as int).len() && ids@.take(i as int)[x] == q0;
                    assert(ids@[x] == ids@[i as int]);
                }
            }
            if is_bound(self.panel_facts(q0).accounts, a) {
                victims = insert_ascending(victims.as_slice(), q0);
            }
            i += 1;
        }
        proof {
            assert(ids@.take(ids@.len() as int) =~= ids@);
            lemma_ascending_distinct(victims@);
        }
        let mut np = next_panel;
        let mut k: usize = 0;
        let ghost mut first: Option<PanelId> = None;
        let ghost mut t = CloseTrace {
            mids: seq![m],
            starts: Seq::empty(),
            nexts: seq![next_panel as nat],
        };
        while k < victims.len()
            invariant
                trace_upto(
                    t,
                    m,
                    self@,
                    victims@,
                    k as int,
                    next_panel as nat,
                    np as nat,
                    start_key,
                ),
                self.aged(*old(self)),
                k <= victims@.len(),
                self.repr_ok(),
                self@.wf(),
                m.wf(),
                m.panels_below(next_panel as nat),
                self@.panels_below(np as nat),
                next_panel <= np,
                victims@.no_duplicates(),
                forall|q: PanelId|
                    victims@.contains(q) <==> m.info.contains_key(q) && bound_to(
                        m.info[q].facts,
                        a,
                    ),
                forall|q: PanelId| #[trigger]
                    m.info.contains_key(q) ==> (self@.info.contains_key(q) <==> !victims@.take(
                        k as int,
                    ).contains(q)),
                forall|q: PanelId| #[trigger]
                    self@.info.contains_key(q) && !m.info.contains_key(q) ==> next_panel
                        <= q.spec_raw() < np && self@.info[q].facts == start_facts(start_key),
                survivors_stay(m, self@),
                self@.dock_size == m.dock_size,
                m == old(self)@,
                first is None ==> np == next_panel,
                first matches Some(s) ==> self@.info.contains_key(s) && !m.info.contains_key(s)
                    && self@.panel_region(s) is Centre,
            decreases victims@.len() - k,
        {
            let p = get(&victims, k);
            let ghost c = self@;
            proof {
                assert(victims@.contains(victims@[k as int]));
                lemma_push_contains(victims@.take(k as int), p);
                assert(victims@.take(k as int + 1) =~= victims@.take(k as int).push(p));
                if victims@.take(k as int).contains(p) {
                    let x = choose|x: int|
                        0 <= x < victims@.take(k as int).len() && victims@.take(k as int)[x] == p;
                    assert(victims@[x] == victims@[k as int]);
                }
                assert(c.info.contains_key(p));
                c.lemma_panel(p);
                m.lemma_panel(p);
            }
            let out = match self.close_op(p, np, start_key) {
                Ok(out) => out,
                Err(e) => {
                    proof {
                        assert(c.info[p].facts == m.info[p].facts);
                        assert(last_centre_panel(c, p));
                        if let Some(s) = first {
                            lemma_no_second_start(c, m, p, s);
                        }
                        // The centre has no panel left but `p`.

                        assert forall|q: PanelId| #[trigger]
                            m.info.contains_key(q) && m.panel_region(q) is Centre implies bound_to(
                            m.info[q].facts,
                            a,
                        ) by {
                            if c.info.contains_key(q) {
                                lemma_centre_root_holds(c, c.info[p].group, q);
                                assert(q == p);
                            } else {
                                let x = choose|x: int|
                                    0 <= x < victims@.take(k as int).len() && victims@.take(
                                        k as int,
                                    )[x] == q;
                                assert(victims@[x] == q);
                            }
                            assert(victims@.contains(q));
                        }
                    }
                    return Err(e);
                },
            };
            proof {
                match first {
                    Some(s) => {
                        lemma_start_stays(m, c, self@, p, s, np as nat, start_key, out.start);
                    },
                    None => {
                        if out.start is Some {
                            lemma_made_start(c, self@, p, np as nat, start_key, out.start);
                            first = out.start;
                        }
                    },
                }
            }
            proof {
                let c2 = self@;
                let g = c.info[p].group;
                assert forall|q: PanelId| #[trigger]
                    m.info.contains_key(q) && c2.info.contains_key(q) implies c2.info[q].facts
                    == m.info[q].facts && c2.info[q].group == m.info[q].group
                    && c2.nodes[c2.info[q].group].region == m.nodes[m.info[q].group].region by {
                    assert(c.info.contains_key(q));
                    c.lemma_panel(q);
                    c2.lemma_panel(q);
                    let gq = c.info[q].group;
                    if gq == g {
                    } else {
                        assert(c.is_group(gq));
                    }
                }
                t =
                lemma_trace_push(
                    t,
                    m,
                    c,
                    c2,
                    victims@,
                    k as int,
                    next_panel as nat,
                    np as nat,
                    start_key,
                    out.start,
                );
            }
            if out.start.is_some() {
                np += 1;
            }
            k += 1;
        }
        proof {
            assert(victims@.take(victims@.len() as int) =~= victims@);
            assert(closes_in_order(t, m, self@, victims@, next_panel as nat, np as nat, start_key));
            lemma_lt4_closes_in_order_leave_the_rest(
                t,
                m,
                self@,
                victims@,
                next_panel as nat,
                np as nat,
                start_key,
            );
        }
        Ok(np)
    }
}

/// Panel `x`, with `p` read as its successor `n`.
pub open spec fn swap_panel(x: PanelId, p: PanelId, n: PanelId) -> PanelId {
    if x == p {
        n
    } else {
        x
    }
}

/// A mark, with the opener `p` read as its successor `n`.
pub open spec fn swap_opener(mark: Option<(PanelId, OpenedAs)>, p: PanelId, n: PanelId) -> Option<
    (PanelId, OpenedAs),
> {
    match mark {
        Some((q, k)) => Some((swap_panel(q, p, n), k)),
        None => None,
    }
}

/// A link, with every end that is `p` read as its successor `n`.
pub open spec fn swap_link(l: Link, p: PanelId, n: PanelId) -> Link {
    match l {
        Link::Target { from, to } => Link::Target { from: swap_panel(from, p, n), to },
        Link::Filter { from, to } => Link::Filter {
            from: swap_panel(from, p, n),
            to: swap_panel(to, p, n),
        },
    }
}

/// The links with every end that is `p` rewritten to name `n` (LT-31).
pub open spec fn swapped_links(links: ISet<Link>, p: PanelId, n: PanelId) -> ISet<Link> {
    ISet::new(|l: Link| exists|l0: Link| links.contains(l0) && #[trigger] swap_link(l0, p, n) == l)
}

/// LT-31: the arrangement with panel `p` replaced by the new panel `n`,
/// which has `facts`: `n` is in `p`'s group at `p`'s tab index, and every
/// link end and every mark that named `p` names `n`; `n` also carries the
/// mark `p` carried.
pub open spec fn swapped(m: LayoutModel, p: PanelId, n: PanelId, facts: PanelFacts) -> LayoutModel {
    let g = m.info[p].group;
    let i = m.tabs(g).index_of(p);
    LayoutModel {
        nodes: with_kind(
            m,
            g,
            KindModel::TabGroup {
                panels: m.tabs(g).update(i, n),
                active: m.nodes[g].kind->active,
                collapsed: m.nodes[g].kind->collapsed,
            },
        ),
        info: IMap::new(
            |x: PanelId| x == n || (m.info.contains_key(x) && x != p),
            |x: PanelId|
                if x == n {
                    PanelInfoModel {
                        facts,
                        opened_by: swap_opener(m.info[p].opened_by, p, n),
                        group: g,
                    }
                } else {
                    PanelInfoModel {
                        opened_by: swap_opener(m.info[x].opened_by, p, n),
                        ..m.info[x]
                    }
                },
        ),
        links: swapped_links(m.links, p, n),
        ..m
    }
}

/// What `replace_context` does when it makes the panel `n` (LT-31). The
/// result is [`swapped`], except that a mark or a link the new panel's
/// role cannot carry is dropped (WF-11, WF-12). So `n` is a preview when
/// `p` was one, focused or not (LT-20, D99). Focus, zoom, the focus history
/// and the docks are as they were.
pub open spec fn replaced_post(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    n: PanelId,
    facts: PanelFacts,
    next: nat,
) -> bool {
    let s = swapped(m, p, n, facts);
    &&& n.spec_raw() == next
    &&& !m.info.contains_key(n)
    &&& m2.nodes == s.nodes
    &&& m2.roots == m.roots
    &&& m2.dock_size == m.dock_size
    &&& m2.dock_visibility == m.dock_visibility
    &&& m2.focus == m.focus
    &&& m2.zoomed == m.zoomed
    &&& m2.mru == m.mru
    &&& info_kept(s, m2)
    &&& forall|x: PanelId| #[trigger]
        s.info.contains_key(x) && s.mark_ok(x) ==> m2.info[x].opened_by == s.info[x].opened_by
    &&& m2.links == repaired_links(m2, s.links, None, None, false)
}

/// What `replace_context(p, facts)` does and returns (LT-31). When a panel
/// already shows the key, that panel is focused and nothing else changes:
/// a preview stays one, as focus ends none (LT-20, D99). Otherwise the new panel takes `p`'s place.
pub open spec fn replace_context_post(
    m: LayoutModel,
    m2: LayoutModel,
    p: PanelId,
    facts: PanelFacts,
    r: PanelId,
    next: nat,
) -> bool {
    match found(m, facts.context) {
        Some(q) => r == q && m.info.contains_key(q) && m.info[q].facts.context == facts.context
            && jump_focus_post(m, m2, q),
        None => {
            &&& forall|q: PanelId| #[trigger]
                m.info.contains_key(q) ==> m.info[q].facts.context != facts.context
            &&& replaced_post(m, m2, p, r, facts, next)
        },
    }
}

/// Why `replace_context` was refused.
pub open spec fn replace_context_err(
    m: LayoutModel,
    p: PanelId,
    facts: PanelFacts,
    next: nat,
    e: EditError,
) -> bool {
    if !m.info.contains_key(p) {
        e is Stale
    } else if m.info[p].facts.role is Start || facts.role is Start {
        e is StartPanel
    } else {
        found(m, facts.context) is None && e is Exhausted && next == u64::MAX
    }
}

impl Arena {
    /// `replace_context`: send-as (LT-31).
    #[expect(
        clippy::manual_map,
        reason = "Verus has no specification for `Option::map` with a closure"
    )]
    #[expect(
        clippy::many_single_char_names,
        reason = "the names are those of the property's statement in docs/verification.md"
    )]
    pub(crate) fn replace_context_op(
        &mut self,
        p: PanelId,
        facts: PanelFacts,
        next_panel: u64,
    ) -> (r: Result<OpenOut, EditError>)
        requires
            old(self).repr_ok(),
            old(self)@.wf(),
            old(self)@.panels_below(next_panel as nat),
        ensures
            final(self).aged(*old(self)),
            match r {
                Ok(out) => {
                    &&& final(self).repr_ok()
                    &&& final(self)@.wf()
                    &&& old(self)@.info.contains_key(p)
                    &&& replace_context_post(
                        old(self)@,
                        final(self)@,
                        p,
                        facts,
                        out.panel,
                        next_panel as nat,
                    )
                    &&& out.created == (found(old(self)@, facts.context) is None)
                    &&& out.entry == (if out.created {
                        close_entry(old(self)@, p)
                    } else {
                        None
                    })
                    &&& (out.created ==> next_panel < u64::MAX)
                    &&& final(self)@.panels_below(
                        next_panel as nat + if out.created {
                            1nat
                        } else {
                            0nat
                        },
                    )
                },
                Err(e) => replace_context_err(old(self)@, p, facts, next_panel as nat, e),
            },
    {
        let ghost m = self@;
        if !self.has_panel(p) {
            return Err(EditError::Stale);
        }
        let pf = self.panel_facts(p);
        if is_start(pf.role) || is_start(facts.role) {
            return Err(EditError::StartPanel);
        }
        if let Some(q) = self.find_op(facts.context) {
            self.jump_existing(q);
            return Ok(OpenOut { panel: q, created: false, entry: None });
        }
        if next_panel == u64::MAX {
            return Err(EditError::Exhausted);
        }
        let n = PanelId { raw: next_panel };
        let old_focus = self.focus();
        let pm = self.panel_mark(p);
        let ls = self.links();
        proof {
            m.lemma_panel(p);
            let tabs = m.tabs(m.info[p].group);
            let x = choose|x: int| 0 <= x < tabs.len() && tabs[x] == p;
            assert(tabs.index_of(p) == x);
        }
        let (g, i) = self.replace_panel(p, n, facts);
        let ghost m1 = self@;
        proof {
            assert(m.tabs(g).index_of(p) == i as int);
        }
        // Every mark that named `p` names `n`.
        let ids = self.panel_ids();
        let mut j: usize = 0;
        let ghost aged_from = *self;
        while j < ids.len()
            invariant
                self.aged(aged_from),
                j <= ids@.len(),
                self.repr_ok(),
                ids@.no_duplicates(),
                forall|x: PanelId| ids@.contains(x) <==> m1.info.contains_key(x),
                self@ == (LayoutModel { info: self@.info, ..m1 }),
                self@.info.dom() == m1.info.dom(),
                forall|x: PanelId| #[trigger]
                    m1.info.contains_key(x) ==> self@.info[x] == (if ids@.take(j as int).contains(
                        x,
                    ) {
                        PanelInfoModel {
                            opened_by: swap_opener(m1.info[x].opened_by, p, n),
                            ..m1.info[x]
                        }
                    } else {
                        m1.info[x]
                    }),
            decreases ids@.len() - j,
        {
            let x = get(&ids, j);
            proof {
                assert(ids@.contains(ids@[j as int]));
                lemma_push_contains(ids@.take(j as int), x);
                assert(ids@.take(j as int + 1) =~= ids@.take(j as int).push(x));
                if ids@.take(j as int).contains(x) {
                    let y = choose|y: int|
                        0 <= y < ids@.take(j as int).len() && ids@.take(j as int)[y] == x;
                    assert(ids@[y] == ids@[j as int]);
                }
            }
            match self.panel_mark(x) {
                Some((q, kind)) if q.same(p) => {
                    self.table_set_mark(x, Some((n, kind)));
                    proof {
                        assert(self@.info.dom() =~= m1.info.dom());
                    }
                },
                _ => {
                    proof {
                        assert(swap_opener(m1.info[x].opened_by, p, n) == m1.info[x].opened_by);
                    }
                },
            }
            j += 1;
        }
        proof {
            assert(ids@.take(ids@.len() as int) =~= ids@);
        }
        let own = match pm {
            Some((q, kind)) => Some(
                (
                    if q.same(p) {
                        n
                    } else {
                        q
                    },
                    kind,
                ),
            ),
            None => None,
        };
        let ghost li = self@.info;
        self.table_set_mark(n, own);
        // Every link end that named `p` names `n`.
        let mut out: Vec<Link> = Vec::new();
        let mut k: usize = 0;
        while k < ls.len()
            invariant
                k <= ls@.len(),
                out@.len() == k,
                forall|y: int| 0 <= y < k ==> #[trigger] out@[y] == swap_link(ls@[y], p, n),
            decreases ls@.len() - k,
        {
            let l = match get(&ls, k) {
                Link::Target { from, to } => Link::Target {
                    from: if from.same(p) {
                        n
                    } else {
                        from
                    },
                    to,
                },
                Link::Filter { from, to } => Link::Filter {
                    from: if from.same(p) {
                        n
                    } else {
                        from
                    },
                    to: if to.same(p) {
                        n
                    } else {
                        to
                    },
                },
            };
            out.push(l);
            k += 1;
        }
        self.set_links(out);
        let ghost m2 = self@;
        proof {
            let s = swapped(m, p, n, facts);
            assert(own == swap_opener(m.info[p].opened_by, p, n));
            assert(m2.info == li.insert(n, PanelInfoModel { opened_by: own, ..li[n] }));
            assert forall|x: PanelId| m2.info.contains_key(x) <==> s.info.contains_key(x) by {
                assert(m1.info.dom().contains(x) <==> (x == n || (m.info.dom().contains(x) && x
                    != p)));
                assert(li.dom().contains(x) <==> m1.info.dom().contains(x));
            }
            assert forall|x: PanelId| #[trigger] s.info.contains_key(x) implies m2.info[x]
                == s.info[x] by {
                assert(m1.info.contains_key(x));
                if x == n {
                    assert(m1.info[n] == (PanelInfoModel {
                        facts,
                        opened_by: None,
                        group: m.info[p].group,
                    }));
                } else {
                    assert(m1.info[x] == m.info[x]);
                    assert(li[x] == (PanelInfoModel {
                        opened_by: swap_opener(m1.info[x].opened_by, p, n),
                        ..m1.info[x]
                    }));
                }
            }
            assert(m2.info =~= s.info);
            assert forall|l: Link| seq_set(out@).contains(l) <==> s.links.contains(l) by {
                if out@.contains(l) {
                    let y = choose|y: int| 0 <= y < out@.len() && out@[y] == l;
                    assert(ls@.contains(ls@[y]));
                    assert(swap_link(ls@[y], p, n) == l);
                }
                if s.links.contains(l) {
                    let l0 = choose|l0: Link|
                        m.links.contains(l0) && #[trigger] swap_link(l0, p, n) == l;
                    assert(ls@.contains(l0));
                    let y = choose|y: int| 0 <= y < ls@.len() && ls@[y] == l0;
                    assert(out@[y] == l);
                }
            }
            assert(m2.links =~= s.links);
            assert(m2 == s);
            lemma_swapped_core(m, m1, p, n, facts);
            assert forall|x: NodeId| #[trigger] m.is_group(x) implies s.is_group(x)
                && s.nodes[x].region == m.nodes[x].region by {}
            lemma_refocus_identity(m, s);
        }
        self.finish(old_focus, None, None, false);
        proof {
            let m3 = self@;
            assert forall|x: PanelId| #[trigger]
                m2.info.contains_key(x) && m2.mark_ok(x) implies m3.info[x].opened_by
                == m2.info[x].opened_by by {
                reveal(marks_finished);
            }
            assert forall|x: PanelId| #[trigger] m3.info.contains_key(x) implies (
            x.spec_raw() as nat) < next_panel as nat + 1 by {
                assert(m2.info.dom().contains(x));
            }
        }
        Ok(
            OpenOut {
                panel: n,
                created: true,
                entry: Some(ClosedPanel { facts: pf, group: g, index: i }),
            },
        )
    }
}

/// A link names panel `n` as one of its ends.
pub open spec fn names(l: Link, n: PanelId) -> bool {
    match l {
        Link::Target { from, .. } => from == n,
        Link::Filter { from, to } => from == n || to == n,
    }
}

/// Rewriting the ends that are `p` to a panel `n` that no link names keeps
/// each panel's target link unique and adds no filter cycle (WF-11).
proof fn lemma_swapped_links(links: ISet<Link>, p: PanelId, n: PanelId)
    requires
        target_unique(links),
        filter_acyclic(links),
        forall|l: Link| #[trigger] links.contains(l) ==> !names(l, n),
    ensures
        target_unique(swapped_links(links, p, n)),
        filter_acyclic(swapped_links(links, p, n)),
{
    hide(filter_path);
    let new = swapped_links(links, p, n);
    assert(target_unique(new)) by {
        reveal(target_unique);
        assert forall|f: PanelId, t1: NodeId, t2: NodeId|
            #![trigger new.contains(Link::Target { from: f, to: t1 }), new.contains(Link::Target { from: f, to: t2 })]
            new.contains(Link::Target { from: f, to: t1 }) && new.contains(
                Link::Target { from: f, to: t2 },
            ) implies t1 == t2 by {
            let a = choose|l0: Link|
                links.contains(l0) && #[trigger] swap_link(l0, p, n) == (Link::Target {
                    from: f,
                    to: t1,
                });
            let b = choose|l0: Link|
                links.contains(l0) && #[trigger] swap_link(l0, p, n) == (Link::Target {
                    from: f,
                    to: t2,
                });
            assert(!names(a, n) && !names(b, n));
            assert(a matches Link::Target { from, to } && to == t1);
            assert(b matches Link::Target { from, to } && to == t2);
            assert(a->Target_from == b->Target_from);
            assert(links.contains(Link::Target { from: a->Target_from, to: t1 }));
            assert(links.contains(Link::Target { from: a->Target_from, to: t2 }));
        }
    }
    assert(filter_acyclic(new)) by {
        reveal(filter_acyclic);
        assert forall|path: Seq<PanelId>| #[trigger] filter_path(new, path) implies path.first()
            != path.last() by {
            lemma_path_walk(new, path);
            // The same walk in the old links, with `n` read back as `p`.
            let back = Seq::new(path.len(), |i: int| swap_panel(path[i], n, p));
            assert forall|i: int| 0 <= i < back.len() - 1 implies #[trigger] hop(
                links,
                back,
                i,
            ) by {
                assert(hop(new, path, i));
                let l = Link::Filter { from: path[i], to: path[i + 1] };
                let l0 = choose|l0: Link| links.contains(l0) && #[trigger] swap_link(l0, p, n) == l;
                assert(!names(l0, n));
                assert(l0 == Link::Filter { from: back[i], to: back[i + 1] });
            }
            lemma_path_walk(links, back);
            assert(filter_path(links, back));
            if path.first() == path.last() {
                assert(back.first() == back.last());
            }
        }
    }
}

/// LT-31: the arrangement with `p` replaced by `n` keeps the core of
/// well-formedness. `m1` is the arrangement after the tree edit alone.
pub(crate) proof fn lemma_swapped_core(
    m: LayoutModel,
    m1: LayoutModel,
    p: PanelId,
    n: PanelId,
    facts: PanelFacts,
)
    requires
        m.wf(),
        m.info.contains_key(p),
        !m.info.contains_key(n),
        m1.core(),
        m1.nodes == swapped(m, p, n, facts).nodes,
        m1.roots == m.roots,
        m1.dock_size == m.dock_size,
        m1.dock_visibility == m.dock_visibility,
        m1.info == m.info.remove(p).insert(
            n,
            PanelInfoModel { facts, opened_by: None, group: m.info[p].group },
        ),
    ensures
        swapped(m, p, n, facts).core(),
{
    let s = swapped(m, p, n, facts);
    m1.lemma_roots();
    assert(s.info.dom() =~= m1.info.dom());
    assert(s.tree_wf()) by {
        assert forall|x: NodeId| #[trigger] s.nodes.contains_key(x) implies s.node_wf(x) by {
            m1.lemma_node(x);
            if m1.nodes[x].kind is TabGroup {
                assert forall|i: int| 0 <= i < m1.tabs(x).len() implies s.info.contains_key(
                    #[trigger] m1.tabs(x)[i],
                ) && s.info[m1.tabs(x)[i]].group == x by {
                    m1.lemma_tab(x, i);
                }
            }
            lemma_node_kept(m1, s, x);
        }
        reveal(LayoutModel::tree_wf);
    }
    assert(s.panels_core()) by {
        assert forall|x: PanelId| #[trigger] s.info.contains_key(x) implies s.panel_core(x) by {
            m1.lemma_panel(x);
        }
        reveal(LayoutModel::panels_core);
    }
    assert(s.marks_unique()) by {
        reveal(LayoutModel::marks_unique);
        reveal(LayoutModel::marks_wf);
        assert forall|p1: PanelId, p2: PanelId|
            #![trigger s.info[p1], s.info[p2]]
            s.info.contains_key(p1) && s.info.contains_key(p2) && s.info[p1].opened_by is Some
                && s.info[p1].opened_by == s.info[p2].opened_by implies p1 == p2 by {
            // Read each panel back in `m`: the new panel is `p` there.
            let o1 = swap_panel(p1, n, p);
            let o2 = swap_panel(p2, n, p);
            assert(m.info.contains_key(o1) && m.info.contains_key(o2));
            assert(m.mark_ok(o1) && m.mark_ok(o2));
            assert(s.info[p1].opened_by == swap_opener(m.info[o1].opened_by, p, n));
            assert(s.info[p2].opened_by == swap_opener(m.info[o2].opened_by, p, n));
            assert(m.info[o1].opened_by == m.info[o2].opened_by);
        }
    }
    super::repair::lemma_links_ok(m);
    assert forall|l: Link| #[trigger] m.links.contains(l) implies !names(l, n) by {
        assert(m.link_ok(l));
    }
    lemma_swapped_links(m.links, p, n);
}

impl Layout {
    /// Removes every trace of account `a` from the workspace (LT-32).
    /// Exactly the panels whose context names `a` alone are closed, by
    /// `close`'s rules; panels that span all accounts or name none stay.
    /// The entries of the closed list and the jump list that name `a` are
    /// dropped, and the undo and redo stacks are emptied, so nothing brings
    /// a panel of the removed account back.
    ///
    /// # Errors
    ///
    /// `Exhausted` exactly when every panel of the centre names `a` alone,
    /// so that the centre is left empty, and the panel counter is spent, so
    /// that no start panel can be made (`centre_bound_to`). Nothing else
    /// refuses it. The workspace is unchanged (LT-2).
    pub fn close_account(&mut self, a: AcctRef) -> (r: Result<(), EditError>)
        ensures
            match r {
                Ok(()) => {
                    let w = old(self)@;
                    &&& close_account_post(
                        w.now,
                        final(self)@.now,
                        a,
                        w.next_panel,
                        final(self)@.next_panel,
                        w.start,
                    )
                    &&& account_closed_in_steps(
                        w.now,
                        final(self)@.now,
                        a,
                        w.next_panel,
                        final(self)@.next_panel,
                        w.start,
                    )
                    &&& final(self)@ == account_closed(
                        w,
                        final(self)@.now,
                        a,
                        final(self)@.next_panel,
                    )
                },
                Err(e) => final(self)@ == old(self)@ && e is Exhausted && old(self)@.next_panel
                    == u64::MAX && centre_bound_to(old(self)@.now, a),
            },
            // L1-1, in literal terms: while the counter can give a start
            // panel, and while the centre holds a panel that does not name
            // one account alone (a start panel, a view of no account or of
            // every account), the account is closed.
            old(self)@.next_panel < u64::MAX ==> r is Ok,
            forall|q: PanelId|
                #![trigger old(self)@.now.info.contains_key(q)]
                old(self)@.now.info.contains_key(q) && old(self)@.now.panel_region(q) is Centre
                    && !(old(self)@.now.info[q].facts.accounts is One) ==> r is Ok,
    {
        proof {
            use_type_invariant(&*self);
        }
        let ghost w0 = self@;
        let mut arena = self.arena.dup();
        let np = match arena.close_account_op(a, self.next_panel, self.start) {
            Ok(np) => np,
            Err(e) => {
                return Err(e);
            },
        };
        // No undo may bring back a panel of the account.
        let mut undo: Vec<Arena> = Vec::new();
        core::mem::swap(&mut self.undo, &mut undo);
        let mut redo: Vec<Arena> = Vec::new();
        core::mem::swap(&mut self.redo, &mut redo);
        // The closed list forgets the account.
        let old_closed = vec_copy(&self.closed);
        let mut kept: Vec<ClosedPanel> = Vec::new();
        let mut i: usize = 0;
        while i < old_closed.len()
            invariant
                i <= old_closed@.len(),
                old_closed@ == w0.closed,
                kept@ == keep(old_closed@.take(i as int), entry_not_of(a)),
                kept@.len() <= i,
                forall|j: int| 0 <= j < kept@.len() ==> (#[trigger] kept@[j]).facts.role !is Start,
                forall|j: int|
                    0 <= j < old_closed@.len() ==> (#[trigger] old_closed@[j]).facts.role !is Start,
            decreases old_closed@.len() - i,
        {
            let e = get(&old_closed, i);
            proof {
                lemma_keep_step(old_closed@, entry_not_of(a), i as int);
            }
            if !is_bound(e.facts.accounts, a) {
                kept.push(e);
            }
            i += 1;
        }
        proof {
            assert(old_closed@.take(old_closed@.len() as int) =~= old_closed@);
        }
        core::mem::swap(&mut self.closed, &mut kept);
        // So does the jump list; the position stays among its entries.
        let old_jumps = vec_copy(&self.jumps);
        let old_at = self.jump_at;
        let mut jumps: Vec<PanelFacts> = Vec::new();
        let mut at: usize = 0;
        let mut k: usize = 0;
        while k < old_jumps.len()
            invariant
                k <= old_jumps@.len(),
                old_jumps@ == w0.jumps,
                old_at <= old_jumps@.len(),
                jumps@ == keep(old_jumps@.take(k as int), facts_not_of(a)),
                jumps@.len() <= k,
                at <= jumps@.len(),
                at == keep(
                    old_jumps@.take(
                        if k <= old_at {
                            k as int
                        } else {
                            old_at as int
                        },
                    ),
                    facts_not_of(a),
                ).len(),
                forall|j: int| 0 <= j < jumps@.len() ==> (#[trigger] jumps@[j]).role !is Start,
                forall|j: int|
                    0 <= j < old_jumps@.len() ==> (#[trigger] old_jumps@[j]).role !is Start,
            decreases old_jumps@.len() - k,
        {
            let f = get(&old_jumps, k);
            proof {
                lemma_keep_step(old_jumps@, facts_not_of(a), k as int);
            }
            if !is_bound(f.accounts, a) {
                jumps.push(f);
            }
            if k < old_at {
                at = jumps.len();
            }
            k += 1;
        }
        proof {
            assert(old_jumps@.take(old_jumps@.len() as int) =~= old_jumps@);
        }
        self.jump_at = 0;
        core::mem::swap(&mut self.jumps, &mut jumps);
        self.jump_at = at;
        let ghost w1 = self@;
        proof {
            assert(w1.undo =~= Seq::<LayoutModel>::empty());
            assert(w1.redo =~= Seq::<LayoutModel>::empty());
        }
        let closed: Vec<ClosedPanel> = Vec::new();
        self.commit(arena, np, false, false, None, &closed);
        proof {
            assert(retired_after(w1, self@.now) =~= retired_after(w0, self@.now));
        }
        Ok(())
    }

    /// Replaces `panel` by a new panel with `facts`, for send-as (LT-31).
    /// If a panel already shows the context of `facts`, that panel is
    /// focused and nothing else changes, its preview mark included (LT-19,
    /// LT-20). Otherwise the new panel
    /// takes `panel`'s place, in its group and at its tab index; every
    /// link end and every mark that named `panel` names the new panel,
    /// which also takes over `panel`'s own mark; and `panel` goes to the
    /// front of the closed list. A link or a mark that the new panel's
    /// role cannot carry is dropped. Returns the panel that was focused or
    /// made.
    ///
    /// # Errors
    ///
    /// `Stale` when `panel` is not a panel of the workspace (LT-10),
    /// `StartPanel` when it is a start panel or `facts` are a start
    /// panel's, and `Exhausted` when the panel counter is spent. The
    /// workspace is unchanged (LT-2).
    pub fn replace_context(&mut self, panel: PanelId, facts: PanelFacts) -> (r: Result<
        PanelId,
        EditError,
    >)
        ensures
            match r {
                Ok(n) => {
                    let w = old(self)@;
                    &&& w.now.info.contains_key(panel)
                    &&& replace_context_post(w.now, final(self)@.now, panel, facts, n, w.next_panel)
                    &&& final(self)@ == (if found(w.now, facts.context) is None {
                        pushed(w, final(self)@.now, 1, entry_seq(close_entry(w.now, panel)))
                    } else {
                        replaced(w, final(self)@.now)
                    })
                },
                Err(e) => final(self)@ == old(self)@ && replace_context_err(
                    old(self)@.now,
                    panel,
                    facts,
                    old(self)@.next_panel,
                    e,
                ),
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        let mut a = self.arena.dup();
        let np = self.next_panel;
        match a.replace_context_op(panel, facts, np) {
            Err(e) => Err(e),
            Ok(out) => {
                let mut closed: Vec<ClosedPanel> = Vec::new();
                if let Some(e) = out.entry {
                    closed.push(e);
                }
                if out.created {
                    proof {
                        assert(closed@ =~= entry_seq(close_entry(old(self)@.now, panel)));
                    }
                    self.commit(a, np + 1, true, true, None, &closed);
                } else {
                    self.commit(a, np, false, false, None, &closed);
                }
                Ok(out.panel)
            },
        }
    }
}

} // verus!
