// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The check of a feature module's own declaration at startup: its egress
//! needs against its transport, and its flag against its gate.
//!
//! Component 29 of [verification.md](../../../../docs/verification.md),
//! properties RG-9 and RG-10. Beside the duplicate check, the startup
//! registry check reads what each module declares about itself
//! ([features-and-mscs.md, Egress needs](../../../../docs/features-and-mscs.md#egress-needs);
//! [Flag tier](../../../../docs/features-and-mscs.md#flag-tier)) and asks
//! [`check_declaration`] (D15):
//!
//! - every `ThirdParty` entry names the setting that switches it, and no
//!   other entry names one;
//! - a module with a `Udp` entry declares a transport other than
//!   `HttpOnly`, so the gate keeps it inactive on Tor accounts (GT-3);
//! - a module whose transport is `Webview` declares both a
//!   (`ThirdParty`, `Tcp`) and a (`ThirdParty`, `Udp`) entry, switched by
//!   its own flag;
//! - a module that reaches a third party, or whose transport is not
//!   `HttpOnly`, has its flag off by default and tighten-only;
//! - an `Experimental` module has its flag off by default.
//!
//! The declaration holds classes, kinds and flags: no setting key, host or
//! identifier reaches the core.
use crate::egress::Transport;
use crate::gate::TransportNeeds;
use vstd::prelude::*;

verus! {

/// Whether an entry is one a query asks about.
pub closed spec fn spec_entry_is(entry: DeclaredEgress, query: EntryQuery) -> bool {
    match query {
        EntryQuery::ThirdParty => entry.class is ThirdParty,
        EntryQuery::Udp => entry.transport is Udp,
        EntryQuery::SwitchMissing => entry.class is ThirdParty && entry.switch is None,
        EntryQuery::SwitchMisplaced => !(entry.class is ThirdParty) && !(entry.switch is None),
        EntryQuery::FlaggedThirdPartyTcp => entry.class is ThirdParty && entry.transport is Tcp
            && entry.switch is ModuleFlag,
        EntryQuery::FlaggedThirdPartyUdp => entry.class is ThirdParty && entry.transport is Udp
            && entry.switch is ModuleFlag,
    }
}

/// Whether a declaration holds an entry a query asks about.
pub closed spec fn spec_any_entry(entries: Seq<DeclaredEgress>, query: EntryQuery) -> bool {
    exists|i: int| 0 <= i < entries.len() && spec_entry_is(#[trigger] entries[i], query)
}

/// RG-10. Whether a module is one whose flag must start off and only
/// tighten: it reaches a third party, or its transport is not `HttpOnly`.
pub closed spec fn spec_sensitive(declaration: ModuleDeclaration) -> bool {
    spec_any_entry(declaration.egress@, EntryQuery::ThirdParty) || !(
    declaration.transport is HttpOnly)
}

/// RG-9, RG-10. The faults of a module's declaration.
pub closed spec fn spec_faults(declaration: ModuleDeclaration) -> DeclarationFaults {
    let entries = declaration.egress@;
    DeclarationFaults {
        switch_missing: spec_any_entry(entries, EntryQuery::SwitchMissing),
        switch_misplaced: spec_any_entry(entries, EntryQuery::SwitchMisplaced),
        udp_over_http_only: spec_any_entry(entries, EntryQuery::Udp)
            && declaration.transport is HttpOnly,
        webview_undeclared: declaration.transport is Webview && !(spec_any_entry(
            entries,
            EntryQuery::FlaggedThirdPartyTcp,
        ) && spec_any_entry(entries, EntryQuery::FlaggedThirdPartyUdp)),
        sensitive_flag_on: spec_sensitive(declaration) && declaration.flag_default_on,
        sensitive_flag_loose: spec_sensitive(declaration) && !(
        declaration.flag_merge is TightenOnly),
        experimental_flag_on: declaration.maturity is Experimental && declaration.flag_default_on,
    }
}

/// RG-9, RG-10. Whether a declaration has no fault.
pub closed spec fn spec_sound(faults: DeclarationFaults) -> bool {
    !faults.switch_missing && !faults.switch_misplaced && !faults.udp_over_http_only
        && !faults.webview_undeclared && !faults.sensitive_flag_on && !faults.sensitive_flag_loose
        && !faults.experimental_flag_on
}

/// Where a module's requests go, as its `Gate::egress` declares it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeclaredClass {
    /// The account's own homeserver.
    Homeserver,
    /// Another homeserver, reached through the account's own.
    OtherHomeserver,
    /// Any other host.
    ThirdParty,
    /// The operating system, fetching on kyubi's behalf.
    OperatingSystem,
}

/// The setting an egress entry names as its switch.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeclaredSwitch {
    /// It names none.
    None,
    /// The module's own `features.<id>` flag.
    ModuleFlag,
    /// Another setting.
    OtherSetting,
}

/// One entry of a module's `Gate::egress`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DeclaredEgress {
    /// Where the requests go.
    pub class: DeclaredClass,
    /// Over TCP or UDP.
    pub transport: Transport,
    /// The setting that switches the path.
    pub switch: DeclaredSwitch,
}

/// A module's maturity, which gives its flag's default.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Maturity {
    /// In a released spec version.
    Spec,
    /// FCP passed or merged, not yet in a released spec version.
    Accepted,
    /// In review, or kyubi-specific (D23).
    Experimental,
}

/// The merge kind a module's flag is declared with.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FlagMerge {
    /// A higher layer replaces the value.
    Replace,
    /// A higher layer may only turn the flag off.
    TightenOnly,
}

/// What a module declares about itself, as the startup check reads it.
pub struct ModuleDeclaration {
    /// The module's maturity.
    pub maturity: Maturity,
    /// What its traffic needs beyond HTTP.
    pub transport: TransportNeeds,
    /// Its `Gate::egress` entries.
    pub egress: Vec<DeclaredEgress>,
    /// Whether its flag is on by default.
    pub flag_default_on: bool,
    /// The merge kind of its flag.
    pub flag_merge: FlagMerge,
}

/// The faults of a module's declaration (RG-9, RG-10). Each is a rule the
/// declaration breaks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DeclarationFaults {
    /// A `ThirdParty` entry names no switch.
    pub switch_missing: bool,
    /// An entry that is not `ThirdParty` names a switch.
    pub switch_misplaced: bool,
    /// A `Udp` entry, with the transport `HttpOnly`.
    pub udp_over_http_only: bool,
    /// The transport is `Webview`, without both a (`ThirdParty`, `Tcp`) and
    /// a (`ThirdParty`, `Udp`) entry switched by the module's flag.
    pub webview_undeclared: bool,
    /// The flag is on by default, though the module reaches a third party
    /// or needs a transport beyond HTTP.
    pub sensitive_flag_on: bool,
    /// The flag is not tighten-only, though the module reaches a third
    /// party or needs a transport beyond HTTP.
    pub sensitive_flag_loose: bool,
    /// The flag is on by default, though the module is experimental.
    pub experimental_flag_on: bool,
}

/// What [`check_declaration`] asks of a declaration's entries: one query
/// for each kind of entry it looks for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EntryQuery {
    /// An entry that reaches a third party.
    ThirdParty,
    /// An entry over UDP.
    Udp,
    /// A `ThirdParty` entry that names no switch.
    SwitchMissing,
    /// An entry that is not `ThirdParty` and names a switch.
    SwitchMisplaced,
    /// A (`ThirdParty`, `Tcp`) entry switched by the module's flag.
    FlaggedThirdPartyTcp,
    /// A (`ThirdParty`, `Udp`) entry switched by the module's flag.
    FlaggedThirdPartyUdp,
}

/// Whether an entry is one a query asks about.
fn entry_is(entry: DeclaredEgress, query: EntryQuery) -> (r: bool)
    ensures
        r == spec_entry_is(entry, query),
{
    let third_party = matches!(entry.class, DeclaredClass::ThirdParty);
    let udp = matches!(entry.transport, Transport::Udp);
    let unswitched = matches!(entry.switch, DeclaredSwitch::None);
    let flagged = matches!(entry.switch, DeclaredSwitch::ModuleFlag);
    match query {
        EntryQuery::ThirdParty => third_party,
        EntryQuery::Udp => udp,
        EntryQuery::SwitchMissing => third_party && unswitched,
        EntryQuery::SwitchMisplaced => !third_party && !unswitched,
        EntryQuery::FlaggedThirdPartyTcp => third_party && !udp && flagged,
        EntryQuery::FlaggedThirdPartyUdp => third_party && udp && flagged,
    }
}

/// Whether a declaration holds an entry a query asks about.
fn any_entry(entries: &[DeclaredEgress], query: EntryQuery) -> (r: bool)
    ensures
        r == spec_any_entry(entries@, query),
{
    let mut i: usize = 0;
    while i < entries.len()
        invariant
            i <= entries@.len(),
            forall|j: int| 0 <= j < i ==> !spec_entry_is(#[trigger] entries@[j], query),
        decreases entries@.len() - i,
    {
        if entry_is(entries[i], query) {
            return true;
        }
        i += 1;
    }
    false
}

/// Whether a declaration's faults are none: the module may be registered.
///
/// RG-9, RG-10: exactly when no rule is broken. No precondition and no
/// panic.
pub fn sound(faults: DeclarationFaults) -> (r: bool)
    ensures
        r == spec_sound(faults),
        r <==> !faults.switch_missing && !faults.switch_misplaced && !faults.udp_over_http_only
            && !faults.webview_undeclared && !faults.sensitive_flag_on
            && !faults.sensitive_flag_loose && !faults.experimental_flag_on,
{
    !faults.switch_missing && !faults.switch_misplaced && !faults.udp_over_http_only
        && !faults.webview_undeclared && !faults.sensitive_flag_on && !faults.sensitive_flag_loose
        && !faults.experimental_flag_on
}

/// Checks what a module declares about itself, at startup, beside the
/// duplicate check.
///
/// - RG-9, the egress declaration: a `ThirdParty` entry without a switch,
///   and a switch on any other entry, are faults; so is a `Udp` entry of a
///   module whose transport is `HttpOnly`, which the gate would not keep
///   off Tor accounts (GT-3); and so is a `Webview` module that does not
///   declare both a (`ThirdParty`, `Tcp`) and a (`ThirdParty`, `Udp`)
///   entry under its own flag.
/// - RG-10, the flag: a module that reaches a third party, or whose
///   transport is not `HttpOnly`, must have its flag off by default and
///   tighten-only, and an `Experimental` module must have it off by
///   default.
/// - The function has no precondition and never panics, and its answer
///   depends only on the declaration.
pub fn check_declaration(declaration: &ModuleDeclaration) -> (faults: DeclarationFaults)
    ensures
        faults == spec_faults(*declaration),
        // RG-9. Switches belong to third-party entries, and to all of them.
        faults.switch_missing <==> exists|i: int|
            0 <= i < declaration.egress@.len() && (
            #[trigger] declaration.egress@[i]).class is ThirdParty
                && declaration.egress@[i].switch is None,
        faults.switch_misplaced <==> exists|i: int|
            0 <= i < declaration.egress@.len() && !((
            #[trigger] declaration.egress@[i]).class is ThirdParty) && !(
            declaration.egress@[i].switch is None),
        // RG-9. UDP needs a transport the gate keeps off Tor accounts.
        faults.udp_over_http_only <==> declaration.transport is HttpOnly && exists|i: int|
            0 <= i < declaration.egress@.len() && (
            #[trigger] declaration.egress@[i]).transport is Udp,
        // RG-10. The flag of a sensitive or experimental module.
        faults.sensitive_flag_on <==> spec_sensitive(*declaration) && declaration.flag_default_on,
        faults.sensitive_flag_loose <==> spec_sensitive(*declaration) && !(
        declaration.flag_merge is TightenOnly),
        faults.experimental_flag_on <==> declaration.maturity is Experimental
            && declaration.flag_default_on,
{
    let entries = declaration.egress.as_slice();
    let http_only = matches!(declaration.transport, TransportNeeds::HttpOnly);
    let webview = matches!(declaration.transport, TransportNeeds::Webview);
    let third_party = any_entry(entries, EntryQuery::ThirdParty);
    let udp = any_entry(entries, EntryQuery::Udp);
    let sensitive = third_party || !http_only;
    let tighten_only = matches!(declaration.flag_merge, FlagMerge::TightenOnly);
    let experimental = matches!(declaration.maturity, Maturity::Experimental);
    let flagged_tcp = any_entry(entries, EntryQuery::FlaggedThirdPartyTcp);
    let flagged_udp = any_entry(entries, EntryQuery::FlaggedThirdPartyUdp);
    let faults = DeclarationFaults {
        switch_missing: any_entry(entries, EntryQuery::SwitchMissing),
        switch_misplaced: any_entry(entries, EntryQuery::SwitchMisplaced),
        udp_over_http_only: udp && http_only,
        webview_undeclared: webview && !(flagged_tcp && flagged_udp),
        sensitive_flag_on: sensitive && declaration.flag_default_on,
        sensitive_flag_loose: sensitive && !tighten_only,
        experimental_flag_on: experimental && declaration.flag_default_on,
    };
    proof {
        lemma_any_entry(declaration.egress@, EntryQuery::SwitchMissing);
        lemma_any_entry(declaration.egress@, EntryQuery::SwitchMisplaced);
        lemma_any_entry(declaration.egress@, EntryQuery::Udp);
    }
    faults
}

/// What each query finds: an entry of its kind, at some position.
proof fn lemma_any_entry(entries: Seq<DeclaredEgress>, query: EntryQuery)
    ensures
        spec_any_entry(entries, query) <==> exists|i: int|
            0 <= i < entries.len() && spec_entry_is(#[trigger] entries[i], query),
        query is SwitchMissing ==> (spec_any_entry(entries, query) <==> exists|i: int|
            0 <= i < entries.len() && (#[trigger] entries[i]).class is ThirdParty
                && entries[i].switch is None),
        query is SwitchMisplaced ==> (spec_any_entry(entries, query) <==> exists|i: int|
            0 <= i < entries.len() && !((#[trigger] entries[i]).class is ThirdParty) && !(
            entries[i].switch is None)),
        query is Udp ==> (spec_any_entry(entries, query) <==> exists|i: int|
            0 <= i < entries.len() && (#[trigger] entries[i]).transport is Udp),
        query is ThirdParty ==> (spec_any_entry(entries, query) <==> exists|i: int|
            0 <= i < entries.len() && (#[trigger] entries[i]).class is ThirdParty),
{
    if spec_any_entry(entries, query) {
        let i = choose|i: int|
            0 <= i < entries.len() && spec_entry_is(#[trigger] entries[i], query);
        assert(spec_entry_is(entries[i], query));
    }
    assert forall|i: int| 0 <= i < entries.len() implies (spec_entry_is(
        #[trigger] entries[i],
        EntryQuery::SwitchMissing,
    ) <==> entries[i].class is ThirdParty && entries[i].switch is None) && (spec_entry_is(
        entries[i],
        EntryQuery::SwitchMisplaced,
    ) <==> !(entries[i].class is ThirdParty) && !(entries[i].switch is None)) && (spec_entry_is(
        entries[i],
        EntryQuery::Udp,
    ) <==> entries[i].transport is Udp) && (spec_entry_is(entries[i], EntryQuery::ThirdParty)
        <==> entries[i].class is ThirdParty) by {}
}

/// RG-9. The egress declaration: a sound declaration switches every
/// third-party entry and no other, declares UDP only with a transport
/// beyond HTTP, and for a webview declares that it reaches third parties
/// over TCP and UDP under its own flag.
pub proof fn lemma_rg9_a_sound_declaration_switches_what_reaches_third_parties(
    declaration: ModuleDeclaration,
    i: int,
)
    requires
        spec_sound(spec_faults(declaration)),
        0 <= i < declaration.egress@.len(),
    ensures
        declaration.egress@[i].class is ThirdParty <==> !(declaration.egress@[i].switch is None),
        declaration.egress@[i].transport is Udp ==> !(declaration.transport is HttpOnly),
        declaration.transport is Webview ==> spec_any_entry(
            declaration.egress@,
            EntryQuery::FlaggedThirdPartyTcp,
        ) && spec_any_entry(declaration.egress@, EntryQuery::FlaggedThirdPartyUdp),
{
    let entry = declaration.egress@[i];
    assert(spec_entry_is(entry, EntryQuery::SwitchMissing) <==> entry.class is ThirdParty
        && entry.switch is None);
    assert(spec_entry_is(entry, EntryQuery::SwitchMisplaced) <==> !(entry.class is ThirdParty) && !(
    entry.switch is None));
    assert(spec_entry_is(entry, EntryQuery::Udp) <==> entry.transport is Udp);
}

/// RG-10. The flag: in a sound declaration, a module that reaches a third
/// party, or whose transport is not `HttpOnly`, has its flag off by default
/// and tighten-only, and an experimental module has its flag off by
/// default. So a flag that is on by default belongs to a module that is
/// not experimental, reaches no third party and needs HTTP alone.
pub proof fn lemma_rg10_a_sensitive_modules_flag_starts_off_and_only_tightens(
    declaration: ModuleDeclaration,
    i: int,
)
    requires
        spec_sound(spec_faults(declaration)),
    ensures
        spec_sensitive(declaration) <==> spec_any_entry(declaration.egress@, EntryQuery::ThirdParty)
            || !(declaration.transport is HttpOnly),
        spec_sensitive(declaration) ==> !declaration.flag_default_on
            && declaration.flag_merge is TightenOnly,
        declaration.maturity is Experimental ==> !declaration.flag_default_on,
        declaration.flag_default_on ==> !(declaration.maturity is Experimental)
            && declaration.transport is HttpOnly && (0 <= i < declaration.egress@.len() ==> !(
        declaration.egress@[i].class is ThirdParty)),
{
    if 0 <= i < declaration.egress@.len() {
        let entry = declaration.egress@[i];
        assert(spec_entry_is(entry, EntryQuery::ThirdParty) <==> entry.class is ThirdParty);
    }
}

} // verus!
