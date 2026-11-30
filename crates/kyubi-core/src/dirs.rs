// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The data root and the automation gate: which configuration, data and cache
//! directories kyubi uses, and whether a development build may start the
//! automation endpoint (D26).
//!
//! Component 19 of [verification.md](../../../docs/verification.md),
//! properties DR-1 to DR-4 and AG-1 to AG-4. The shell says whether
//! `--data-root` and `KYUBI_DATA_ROOT` were given and keeps the paths; it
//! joins [`CONFIG_DIR`], [`DATA_DIR`] and [`CACHE_DIR`] onto the root
//! [`choose_root`] names. The endpoint's start function takes the
//! [`AutomationPermit`] that only [`automation_may_start`] issues.
use vstd::prelude::*;

verus! {

/// DR-1 to DR-3. Where the directories come from: the flag first, in every
/// build; without it the environment, in a development build only; otherwise
/// the platform's defaults.
pub closed spec fn spec_source(build: BuildKind, flag: bool, env: bool) -> RootSource {
    if flag {
        RootSource::Flag
    } else if env && build is Development {
        RootSource::Environment
    } else {
        RootSource::PlatformDefaults
    }
}

/// DR-1 to DR-4. The choice of root: the source of [`spec_source`], with the
/// portable indicator exactly when that source is an override (DR-4).
pub closed spec fn spec_choose_root(build: BuildKind, flag: bool, env: bool) -> RootChoice {
    let source = spec_source(build, flag, env);
    RootChoice { source, portable_indicator: !(source is PlatformDefaults) }
}

/// A list of homeserver names as plain sequences of characters, the form the
/// gate compares them in.
pub closed spec fn names(list: Seq<String>) -> Seq<Seq<char>> {
    list.map_values(|name: String| name@)
}

/// Whether `homeserver` is one of the names on `allowlist`, compared as
/// strings.
pub closed spec fn listed(allowlist: Seq<String>, homeserver: String) -> bool {
    exists|j: int| 0 <= j < allowlist.len() && (#[trigger] allowlist[j])@ == homeserver@
}

/// The harness file's homeserver allowlist as the gate sees it: `None` when
/// the root holds no harness file.
pub closed spec fn allowlist_of(harness: Option<&[String]>) -> Option<Seq<Seq<char>>> {
    match harness {
        Some(list) => Some(names(list@)),
        None => None,
    }
}

/// AG-1. The conditions under which the automation endpoint may start: a
/// development build, the `--automation` flag, a data-root override, a harness
/// file, a non-empty allowlist in it, and every stored account's homeserver on
/// that allowlist.
pub closed spec fn gate_open(
    build: BuildKind,
    flag: bool,
    root: RootSource,
    allowlist: Option<Seq<Seq<char>>>,
    stored: Seq<Seq<char>>,
) -> bool {
    &&& build is Development
    &&& flag
    &&& !(root is PlatformDefaults)
    &&& allowlist is Some
    &&& allowlist->0.len() > 0
    &&& forall|i: int| 0 <= i < stored.len() ==> allowlist->0.contains(#[trigger] stored[i])
}

/// AG-3. The first of AG-1's conditions that fails, taken in the order of
/// [`GateRefusal`]'s variants, or `None` when none fails.
pub closed spec fn first_refusal(
    build: BuildKind,
    flag: bool,
    root: RootSource,
    allowlist: Option<Seq<Seq<char>>>,
    stored: Seq<Seq<char>>,
) -> Option<GateRefusal> {
    if !(build is Development) {
        Some(GateRefusal::ReleaseBuild)
    } else if !flag {
        Some(GateRefusal::NoFlag)
    } else if root is PlatformDefaults {
        Some(GateRefusal::NoOverride)
    } else if allowlist is None {
        Some(GateRefusal::NoHarness)
    } else if allowlist->0.len() == 0 {
        Some(GateRefusal::EmptyAllowlist)
    } else if exists|i: int| 0 <= i < stored.len() && !allowlist->0.contains(#[trigger] stored[i]) {
        Some(GateRefusal::ForeignAccount)
    } else {
        None
    }
}

/// The name of the configuration directory under a data root.
pub const CONFIG_DIR: &str = "config";

/// The name of the data directory under a data root.
pub const DATA_DIR: &str = "data";

/// The name of the cache directory under a data root.
pub const CACHE_DIR: &str = "cache";

/// The kind of build that is running.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BuildKind {
    /// A development build, with debug assertions.
    Development,
    /// A release build.
    Release,
}

/// Where the configuration, data and cache directories come from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RootSource {
    /// The platform's default directories.
    PlatformDefaults,
    /// The directory given with `--data-root`.
    Flag,
    /// The directory given in `KYUBI_DATA_ROOT`.
    Environment,
}

/// The decision of [`choose_root`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RootChoice {
    /// Where the directories come from.
    pub source: RootSource,
    /// Whether the "portable data root" indicator is shown.
    pub portable_indicator: bool,
}

/// Why the automation endpoint may not start. The variants are in the order
/// the conditions are checked (AG-3).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GateRefusal {
    /// The build is a release build.
    ReleaseBuild,
    /// `--automation` was not given.
    NoFlag,
    /// No data-root override is in effect.
    NoOverride,
    /// The root holds no harness file.
    NoHarness,
    /// The harness file's allowlist is empty.
    EmptyAllowlist,
    /// An account stored in the root has a homeserver outside the allowlist.
    ForeignAccount,
}

/// The permission to start the automation endpoint. Only
/// [`automation_may_start`] issues one, it cannot be copied, and the
/// endpoint's start function takes it by value.
pub struct AutomationPermit {
    /// What the gate was asked when it issued the permit. It is ghost state,
    /// erased from the built code; the underscore tells rustc the field is
    /// unread there on purpose.
    _asked: Ghost<GateQuestion>,
}

/// The inputs of one gate decision, kept in ghost state by the permit it
/// issued.
pub ghost struct GateQuestion {
    /// The build kind.
    pub build: BuildKind,
    /// Whether `--automation` was given.
    pub flag: bool,
    /// Where the data root came from.
    pub root: RootSource,
    /// The harness allowlist, if the root held a harness file.
    pub allowlist: Option<Seq<Seq<char>>>,
    /// The homeservers of the accounts stored in the root.
    pub stored: Seq<Seq<char>>,
}

impl AutomationPermit {
    /// The gate decision this permit was issued for.
    pub closed spec fn question(self) -> GateQuestion {
        self._asked@
    }

    /// AG-1, AG-2. A permit exists only for a question whose gate was open.
    #[verifier::type_invariant]
    spec fn issued_for_an_open_gate(self) -> bool {
        gate_open(
            self._asked@.build,
            self._asked@.flag,
            self._asked@.root,
            self._asked@.allowlist,
            self._asked@.stored,
        )
    }
}

/// Decides where the configuration, data and cache directories come from.
/// `flag` says whether `--data-root` was given and `env` whether
/// `KYUBI_DATA_ROOT` was.
///
/// DR-1: with `flag` the source is `Flag` in every build. DR-2: without it the
/// source is `Environment` exactly when `env` holds in a development build.
/// DR-3: otherwise it is `PlatformDefaults`. DR-4: the portable indicator is
/// set exactly when the source is an override. AG-4: the function has no
/// precondition and never panics.
pub fn choose_root(build: BuildKind, flag: bool, env: bool) -> (r: RootChoice)
    ensures
        r == spec_choose_root(build, flag, env),
        // DR-1. Flag first.
        flag ==> r.source is Flag,
        // DR-2. Environment only in development builds.
        !flag ==> (r.source is Environment <==> env && build is Development),
        // DR-3. Defaults.
        !flag && !(env && build is Development) ==> r.source is PlatformDefaults,
        // DR-4. Indicator.
        r.portable_indicator <==> !(r.source is PlatformDefaults),
{
    if flag {
        RootChoice { source: RootSource::Flag, portable_indicator: true }
    } else if env {
        match build {
            BuildKind::Development => RootChoice {
                source: RootSource::Environment,
                portable_indicator: true,
            },
            BuildKind::Release => RootChoice {
                source: RootSource::PlatformDefaults,
                portable_indicator: false,
            },
        }
    } else {
        RootChoice { source: RootSource::PlatformDefaults, portable_indicator: false }
    }
}

/// Whether two homeserver names are the same string. It compares their UTF-8
/// bytes: under `-V check-api-safety` the pinned Verus panics on a call to
/// `String`'s `==` (verification-ledger.md, 2026-11-29, component 19).
fn same_name(left: &str, right: &str) -> (same: bool)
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

/// Whether the homeserver `stored[at]` is on `allowlist`.
fn on_allowlist(allowlist: &[String], stored: &[String], at: usize) -> (found: bool)
    requires
        at < stored@.len(),
    ensures
        found == names(allowlist@).contains(names(stored@)[at as int]),
{
    let mut j: usize = 0;
    while j < allowlist.len()
        invariant
            at < stored@.len(),
            j <= allowlist@.len(),
            forall|k: int| 0 <= k < j ==> names(allowlist@)[k] != names(stored@)[at as int],
        decreases allowlist@.len() - j,
    {
        if same_name(allowlist[j].as_str(), stored[at].as_str()) {
            assert(names(allowlist@)[j as int] == names(stored@)[at as int]);
            return true;
        }
        j += 1;
    }
    false
}

/// Decides whether the automation endpoint may start. `flag` says whether
/// `--automation` was given, `root` is the source [`choose_root`] chose,
/// `harness` is the harness file's homeserver allowlist when the root holds
/// one, and `stored` the homeservers of the accounts already stored in the
/// root.
///
/// AG-1: the answer is `Ok` exactly when the build is a development build,
/// `flag` holds, `root` is an override, `harness` is present and non-empty,
/// and every entry of `stored` is in it. AG-2: so `Ok` is never returned with
/// an absent or empty allowlist, or with a stored homeserver outside it.
/// AG-4: the function has no precondition and never panics.
///
/// # Errors
///
/// AG-3: the first failing condition, in the order of [`GateRefusal`]'s
/// variants.
pub fn automation_may_start(
    build: BuildKind,
    flag: bool,
    root: RootSource,
    harness: Option<&[String]>,
    stored: &[String],
) -> (r: Result<AutomationPermit, GateRefusal>)
    ensures
        r is Ok <==> gate_open(build, flag, root, allowlist_of(harness), names(stored@)),  // AG-1. Exactness.
        // AG-2. Never beside real accounts, written over the arguments.
        r is Ok ==> harness is Some && harness->0@.len() > 0 && forall|i: int|
            0 <= i < stored@.len() ==> listed(harness->0@, #[trigger] stored@[i]),
        // AG-3. Reasons.
        r matches Err(reason) ==> first_refusal(
            build,
            flag,
            root,
            allowlist_of(harness),
            names(stored@),
        ) == Some(reason),
        // The permit records the question it answers.
        r matches Ok(permit) ==> permit.question() == (GateQuestion {
            build,
            flag,
            root,
            allowlist: allowlist_of(harness),
            stored: names(stored@),
        }),
{
    match build {
        BuildKind::Release => {
            return Err(GateRefusal::ReleaseBuild);
        },
        BuildKind::Development => {},
    }
    if !flag {
        return Err(GateRefusal::NoFlag);
    }
    match root {
        RootSource::PlatformDefaults => {
            return Err(GateRefusal::NoOverride);
        },
        RootSource::Flag | RootSource::Environment => {},
    }
    let Some(allowlist) = harness else {
        return Err(GateRefusal::NoHarness);
    };
    let allowed = allowlist.len();
    if allowed == 0 {
        return Err(GateRefusal::EmptyAllowlist);
    }
    let mut i: usize = 0;
    while i < stored.len()
        invariant
            build is Development,
            flag,
            !(root is PlatformDefaults),
            harness == Some(allowlist),
            allowlist@.len() > 0,
            i <= stored@.len(),
            forall|k: int| 0 <= k < i ==> names(allowlist@).contains(#[trigger] names(stored@)[k]),
        decreases stored@.len() - i,
    {
        if !on_allowlist(allowlist, stored, i) {
            return Err(GateRefusal::ForeignAccount);
        }
        i += 1;
    }
    proof {
        assert forall|i: int| 0 <= i < stored@.len() implies listed(
            allowlist@,
            #[trigger] stored@[i],
        ) by {
            assert(names(allowlist@).contains(names(stored@)[i]));
        }
    }
    Ok(
        AutomationPermit {
            _asked: Ghost(
                GateQuestion {
                    build,
                    flag,
                    root,
                    allowlist: allowlist_of(harness),
                    stored: names(stored@),
                },
            ),
        },
    )
}

/// DR-1. Flag first: with the flag, the source is `Flag` in every build.
pub proof fn lemma_dr1_flag_first(build: BuildKind, env: bool)
    ensures
        spec_choose_root(build, true, env).source is Flag,
{
}

/// DR-2. Environment only in development builds: without the flag, the source
/// is `Environment` exactly when the variable is set and the build is a
/// development build.
pub proof fn lemma_dr2_environment_only_in_development(build: BuildKind, env: bool)
    ensures
        spec_choose_root(build, false, env).source is Environment <==> env && build is Development,
{
}

/// DR-2. In a release build the environment never changes the result.
pub proof fn lemma_dr2_release_ignores_environment(flag: bool, env_a: bool, env_b: bool)
    ensures
        spec_choose_root(BuildKind::Release, flag, env_a) == spec_choose_root(
            BuildKind::Release,
            flag,
            env_b,
        ),
{
}

/// DR-3. Defaults: with neither the flag nor an environment value a
/// development build reads, the source is `PlatformDefaults`.
pub proof fn lemma_dr3_defaults_otherwise(build: BuildKind, env: bool)
    requires
        !(env && build is Development),
    ensures
        spec_choose_root(build, false, env).source is PlatformDefaults,
{
}

/// DR-4. Indicator: the portable indicator is set exactly when the source is
/// not `PlatformDefaults`, so every result that uses an override sets it.
pub proof fn lemma_dr4_indicator_iff_override(build: BuildKind, flag: bool, env: bool)
    ensures
        spec_choose_root(build, flag, env).portable_indicator <==> !(spec_choose_root(
            build,
            flag,
            env,
        ).source is PlatformDefaults),
        flag || (env && build is Development) ==> spec_choose_root(
            build,
            flag,
            env,
        ).portable_indicator,
{
}

/// AG-1. Exactness: the gate is open exactly when no condition fails.
pub proof fn lemma_ag1_open_iff_no_refusal(
    build: BuildKind,
    flag: bool,
    root: RootSource,
    allowlist: Option<Seq<Seq<char>>>,
    stored: Seq<Seq<char>>,
)
    ensures
        gate_open(build, flag, root, allowlist, stored) <==> first_refusal(
            build,
            flag,
            root,
            allowlist,
            stored,
        ) is None,
{
}

/// AG-2. Never beside real accounts: the gate is closed when the allowlist is
/// absent, when it is empty, and when a stored homeserver is outside it.
pub proof fn lemma_ag2_never_beside_real_accounts(
    build: BuildKind,
    flag: bool,
    root: RootSource,
    allowlist: Option<Seq<Seq<char>>>,
    stored: Seq<Seq<char>>,
)
    ensures
        allowlist is None ==> !gate_open(build, flag, root, allowlist, stored),
        allowlist is Some && allowlist->0.len() == 0 ==> !gate_open(
            build,
            flag,
            root,
            allowlist,
            stored,
        ),
        forall|i: int|
            0 <= i < stored.len() && allowlist is Some && !allowlist->0.contains(
                #[trigger] stored[i],
            ) ==> !gate_open(build, flag, root, allowlist, stored),
{
}

/// AG-3. Reasons: each reason is given exactly when every earlier condition
/// holds and its own fails, in the order of [`GateRefusal`]'s variants.
pub proof fn lemma_ag3_reason_is_first_failing_condition(
    build: BuildKind,
    flag: bool,
    root: RootSource,
    allowlist: Option<Seq<Seq<char>>>,
    stored: Seq<Seq<char>>,
)
    ensures
        ({
            let reason = first_refusal(build, flag, root, allowlist, stored);
            let override_root = build is Development && flag && !(root is PlatformDefaults);
            &&& reason == Some(GateRefusal::ReleaseBuild) <==> build is Release
            &&& reason == Some(GateRefusal::NoFlag) <==> build is Development && !flag
            &&& reason == Some(GateRefusal::NoOverride) <==> build is Development && flag
                && root is PlatformDefaults
            &&& reason == Some(GateRefusal::NoHarness) <==> override_root && allowlist is None
            &&& reason == Some(GateRefusal::EmptyAllowlist) <==> override_root && allowlist is Some
                && allowlist->0.len() == 0
            &&& reason == Some(GateRefusal::ForeignAccount) <==> override_root && allowlist is Some
                && allowlist->0.len() > 0 && exists|i: int|
                0 <= i < stored.len() && !allowlist->0.contains(#[trigger] stored[i])
        }),
{
}

} // verus!
