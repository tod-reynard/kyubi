// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The data root and the automation gate: which configuration, data and cache
//! directories kyubi uses, and whether a development build may start the
//! automation endpoint (D26).
//!
//! Component 19 of [verification.md](../../../docs/verification.md),
//! properties DR-1 to DR-4 and AG-1 to AG-8. The shell says whether
//! `--data-root` and `KYUBI_DATA_ROOT` were given and keeps the paths; it
//! joins [`CONFIG_DIR`], [`DATA_DIR`] and [`CACHE_DIR`] onto the root
//! [`choose_root`] names. The endpoint's start function takes the
//! [`AutomationPermit`] that only [`automation_may_start`] issues.
//!
//! Once the endpoint runs, every request that would show something in clear
//! (a snapshot's text, a named log field, the window's pixels, the operating
//! system's accessibility tree, the status line's text) asks [`may_reveal`] with the accounts the
//! session holds at that moment. Only a fixture session is answered with a
//! [`RevealPermit`], which the endpoint's converters take (AG-5 to AG-8).
use crate::network::{UrlModel, UrlParts, is_on_harness};
#[cfg(verus_only)]
use crate::network::{
    dotless, harness_model, http, https, lemma_np1_comparison_is_ascii_case_insensitive,
    lemma_np1_same_server_compares_scheme_host_and_port, lemma_np1_trailing_dots_are_ignored,
    lemma_np1_words_are_their_ascii_bytes, lemma_on_harness, on_harness, same_folded, same_server,
    spec_homeserver_accepted, spec_port,
};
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

/// AG-1. Whether an account's homeserver is on the harness allowlist: NP-1's
/// comparison of a homeserver with the harness homeservers, by scheme, host
/// and port, and never a homeserver whose URL could not be split.
pub closed spec fn listed(allowlist: Seq<UrlModel>, homeserver: Option<UrlModel>) -> bool {
    homeserver matches Some(url) && on_harness(url, allowlist)
}

/// The accounts' homeservers as the gate sees them: each split as a URL, or
/// `None` where its text is no URL with a host.
pub open spec fn servers_of(list: Seq<Option<UrlParts>>) -> Seq<Option<UrlModel>> {
    list.map_values(
        |server: Option<UrlParts>|
            match server {
                Some(url) => Some(url@),
                None => None,
            },
    )
}

/// The harness file's homeserver allowlist as the gate sees it: `None` when
/// the root holds no harness file.
pub open spec fn allowlist_of(harness: Option<&[UrlParts]>) -> Option<Seq<UrlModel>> {
    match harness {
        Some(list) => Some(harness_model(list@)),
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
    allowlist: Option<Seq<UrlModel>>,
    stored: Seq<Option<UrlModel>>,
) -> bool {
    &&& build is Development
    &&& flag
    &&& !(root is PlatformDefaults)
    &&& allowlist is Some
    &&& allowlist->0.len() > 0
    &&& forall|i: int| 0 <= i < stored.len() ==> listed(allowlist->0, #[trigger] stored[i])
}

/// AG-3. The first of AG-1's conditions that fails, taken in the order of
/// [`GateRefusal`]'s variants, or `None` when none fails.
pub closed spec fn first_refusal(
    build: BuildKind,
    flag: bool,
    root: RootSource,
    allowlist: Option<Seq<UrlModel>>,
    stored: Seq<Option<UrlModel>>,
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
    } else if exists|i: int| 0 <= i < stored.len() && !listed(allowlist->0, #[trigger] stored[i]) {
        Some(GateRefusal::ForeignAccount)
    } else {
        None
    }
}

/// AG-5. Whether an automation session is a fixture session: the build is a
/// development build, the data root is an override, the root holds a harness
/// file with a non-empty allowlist, and the homeserver of every account the
/// session holds is on it. It is the start gate of AG-1 with its flag given,
/// asked of the accounts held now.
pub closed spec fn spec_fixture_session(
    build: BuildKind,
    root: RootSource,
    allowlist: Option<Seq<UrlModel>>,
    held: Seq<Option<UrlModel>>,
) -> bool {
    gate_open(build, true, root, allowlist, held)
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
    pub allowlist: Option<Seq<UrlModel>>,
    /// The homeservers of the accounts stored in the root.
    pub stored: Seq<Option<UrlModel>>,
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

/// What a request to the automation endpoint asks to see in clear.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reveal {
    /// The text of a snapshot, or of the app's own dump of its accessibility
    /// tree (`--unredacted`).
    SnapshotText,
    /// The stored value of a named log field (`logs --show`).
    LogField,
    /// The window's pixels (`screenshot`).
    Pixels,
    /// The operating system's accessibility tree, which no redaction of
    /// kyubi's reaches (the `a11y` subcommands that read it).
    OsTree,
    /// The status line's text, which the reply to a `do` carries when the
    /// action was refused or failed.
    StatusText,
}

/// The permission to show one thing in clear to the automation client. Only
/// [`may_reveal`] issues one, it cannot be copied, and the endpoint's
/// converters take it.
pub struct RevealPermit {
    /// What may be shown.
    what: Reveal,
    /// What the decision was asked when it issued the permit. It is ghost
    /// state, erased from the built code; the underscore tells rustc the
    /// field is unread there on purpose.
    _asked: Ghost<RevealQuestion>,
}

/// The inputs of one reveal decision, kept in ghost state by the permit it
/// issued.
pub ghost struct RevealQuestion {
    /// The build kind.
    pub build: BuildKind,
    /// Where the data root came from.
    pub root: RootSource,
    /// The harness allowlist, if the root held a harness file.
    pub allowlist: Option<Seq<UrlModel>>,
    /// The homeservers of the accounts the session held.
    pub held: Seq<Option<UrlModel>>,
    /// What was asked for.
    pub what: Reveal,
}

impl RevealPermit {
    /// The reveal decision this permit was issued for.
    pub closed spec fn question(self) -> RevealQuestion {
        self._asked@
    }

    /// AG-5, AG-6, AG-8. A permit exists only for a question asked in a
    /// fixture session, and it is for what that question asked.
    #[verifier::type_invariant]
    spec fn issued_in_a_fixture_session(self) -> bool {
        &&& spec_fixture_session(
            self._asked@.build,
            self._asked@.root,
            self._asked@.allowlist,
            self._asked@.held,
        )
        &&& self.what == self._asked@.what
    }

    /// Whether this permit is for showing `what`. A converter asks it of the
    /// permit it is handed, so that a permit for one thing shows no other.
    ///
    /// AG-8: the answer is `true` exactly for what the permit's question
    /// asked. The function has no precondition and never panics.
    pub fn reveals(&self, what: Reveal) -> (r: bool)
        ensures
            r == (self.question().what == what),
    {
        proof {
            use_type_invariant(self);
        }
        matches!(
            (self.what, what),
            (Reveal::SnapshotText, Reveal::SnapshotText)
                | (Reveal::LogField, Reveal::LogField)
                | (Reveal::Pixels, Reveal::Pixels)
                | (Reveal::OsTree, Reveal::OsTree)
                | (Reveal::StatusText, Reveal::StatusText)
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

/// Decides whether the automation endpoint may start. `flag` says whether
/// `--automation` was given, `root` is the source [`choose_root`] chose,
/// `harness` is the harness file's homeserver allowlist when the root holds
/// one, and `stored` the homeservers of the accounts already stored in the
/// root, each split as a URL, or `None` where its text is no URL with a host.
///
/// AG-1: the answer is `Ok` exactly when the build is a development build,
/// `flag` holds, `root` is an override, `harness` is present and non-empty,
/// and every entry of `stored` names a harness homeserver by its scheme, host
/// and port, as NP-1 compares them. AG-2: so `Ok` is never returned with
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
    harness: Option<&[UrlParts]>,
    stored: &[Option<UrlParts>],
) -> (r: Result<AutomationPermit, GateRefusal>)
    ensures
        r is Ok <==> gate_open(build, flag, root, allowlist_of(harness), servers_of(stored@)),  // AG-1. Exactness.
        // AG-2. Never beside real accounts, written over the arguments.
        r is Ok ==> harness is Some && harness->0@.len() > 0 && forall|i: int|
            0 <= i < stored@.len() ==> (#[trigger] stored@[i] matches Some(url) && exists|j: int|
                0 <= j < harness->0@.len() && same_server(#[trigger] harness->0@[j]@, url@)),
        // AG-3. Reasons.
        r matches Err(reason) ==> first_refusal(
            build,
            flag,
            root,
            allowlist_of(harness),
            servers_of(stored@),
        ) == Some(reason),
        // The permit records the question it answers.
        r matches Ok(permit) ==> permit.question() == (GateQuestion {
            build,
            flag,
            root,
            allowlist: allowlist_of(harness),
            stored: servers_of(stored@),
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
            forall|k: int|
                0 <= k < i ==> listed(harness_model(allowlist@), #[trigger] servers_of(stored@)[k]),
        decreases stored@.len() - i,
    {
        // Its model, which each refusal below is about.
        let ghost server = servers_of(stored@)[i as int];
        let Some(url) = &stored[i] else {
            assert(!listed(harness_model(allowlist@), server));
            return Err(GateRefusal::ForeignAccount);
        };
        if !is_on_harness(url, allowlist) {
            assert(!listed(harness_model(allowlist@), server));
            return Err(GateRefusal::ForeignAccount);
        }
        i += 1;
    }
    proof {
        // AG-2 over the arguments: the entry that names each homeserver.
        assert forall|k: int| 0 <= k < stored@.len() implies (#[trigger] stored@[k] matches Some(
            url,
        ) && exists|j: int|
            0 <= j < allowlist@.len() && same_server(#[trigger] allowlist@[j]@, url@)) by {
            let models = harness_model(allowlist@);
            assert(listed(models, servers_of(stored@)[k]));
            let url = stored@[k]->0;
            lemma_on_harness(url@, models);
            let j = choose|j: int| 0 <= j < models.len() && same_server(#[trigger] models[j], url@);
            assert(same_server(allowlist@[j]@, url@));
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
                    stored: servers_of(stored@),
                },
            ),
        },
    )
}

/// Decides whether the automation endpoint may show `what` in clear. The
/// endpoint asks on every request that would, the reply to a `do` that was
/// refused or failed among them, with the homeservers of the accounts the
/// session holds at that moment as `held`, split as `stored` is for
/// [`automation_may_start`]; `root` and `harness` are what the start gate was
/// given.
///
/// AG-5: the answer is `Ok` exactly in a fixture session: a development
/// build, an override root, a harness file with a non-empty allowlist, and
/// every entry of `held` on it. AG-6: so nothing is shown in a session that
/// holds an account outside the allowlist, also when the endpoint was
/// allowed to start. AG-8: the permit is for `what` and for nothing else,
/// and the conditions are the same whatever is asked. AG-4: the function has
/// no precondition and never panics.
///
/// # Errors
///
/// AG-7: the first failing condition, in the order of [`GateRefusal`]'s
/// variants; it is never `NoFlag`, since a running endpoint was given its
/// flag.
pub fn may_reveal(
    build: BuildKind,
    root: RootSource,
    harness: Option<&[UrlParts]>,
    held: &[Option<UrlParts>],
    what: Reveal,
) -> (r: Result<RevealPermit, GateRefusal>)
    ensures
        r is Ok <==> spec_fixture_session(build, root, allowlist_of(harness), servers_of(held@)),  // AG-5. Exactness.
        // AG-6. Never beside real accounts, written over the arguments.
        r is Ok ==> build is Development && !(root is PlatformDefaults) && harness is Some
            && harness->0@.len() > 0 && forall|i: int|
            0 <= i < held@.len() ==> (#[trigger] held@[i] matches Some(url) && exists|j: int|
                0 <= j < harness->0@.len() && same_server(#[trigger] harness->0@[j]@, url@)),
        // AG-7. Reasons.
        r matches Err(reason) ==> !(reason is NoFlag) && first_refusal(
            build,
            true,
            root,
            allowlist_of(harness),
            servers_of(held@),
        ) == Some(reason),
        // AG-8. The permit records the question it answers.
        r matches Ok(permit) ==> permit.question() == (RevealQuestion {
            build,
            root,
            allowlist: allowlist_of(harness),
            held: servers_of(held@),
            what,
        }),
{
    match automation_may_start(build, true, root, harness, held) {
        Ok(_started) => Ok(
            RevealPermit {
                what,
                _asked: Ghost(
                    RevealQuestion {
                        build,
                        root,
                        allowlist: allowlist_of(harness),
                        held: servers_of(held@),
                        what,
                    },
                ),
            },
        ),
        Err(reason) => Err(reason),
    }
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
    allowlist: Option<Seq<UrlModel>>,
    stored: Seq<Option<UrlModel>>,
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
    allowlist: Option<Seq<UrlModel>>,
    stored: Seq<Option<UrlModel>>,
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
            0 <= i < stored.len() && allowlist is Some && !listed(
                allowlist->0,
                #[trigger] stored[i],
            ) ==> !gate_open(build, flag, root, allowlist, stored),
{
}

/// AG-1, NP-1. One allowlist, read one way: an account may be added in a
/// harness root exactly when the gate stays open beside it. So no account that
/// NP-1 admits there closes the gate at the next start, however its
/// homeserver was spelt, and none the gate would refuse is admitted.
pub proof fn lemma_ag1_the_gate_admits_what_np1_admits(
    flag: bool,
    root: RootSource,
    allowlist: Seq<UrlModel>,
    stored: Seq<Option<UrlModel>>,
    homeserver: UrlModel,
)
    requires
        gate_open(BuildKind::Development, flag, root, Some(allowlist), stored),
    ensures
        gate_open(
            BuildKind::Development,
            flag,
            root,
            Some(allowlist),
            stored.push(Some(homeserver)),
        ) <==> spec_homeserver_accepted(homeserver, allowlist),
        !gate_open(BuildKind::Development, flag, root, Some(allowlist), stored.push(None)),
{
    lemma_on_harness(homeserver, allowlist);
    let more = stored.push(Some(homeserver));
    assert(more[stored.len() as int] == Some(homeserver));
    assert forall|i: int| 0 <= i < stored.len() implies listed(allowlist, #[trigger] more[i]) by {
        assert(more[i] == stored[i]);
    }
    assert(stored.push(None)[stored.len() as int] is None);
}

/// AG-1 in values, for the allowlist `http://127.0.0.1:20123` and
/// `https://hs.test`. The gate is open for an account on either; for
/// `HTTPS://HS.TEST.:443`, which is the second in other letters, with a
/// trailing dot and its port written out; and with no account. It is closed
/// for another port, another scheme, another host, and a homeserver whose text
/// is no URL, also beside an account that is listed.
pub proof fn lemma_ag1_spellings_of_a_homeserver()
    ensures
        ({
            let bytes = |text: Seq<char>| vstd::utf8::encode_utf8(text);
            let url = |scheme: Seq<char>, host: Seq<char>, port: Option<u16>|
                UrlModel { scheme: bytes(scheme), host: bytes(host), port };
            let local = url("http"@, "127.0.0.1"@, Some(20123u16));
            let named = url("https"@, "hs.test"@, None);
            let open = |stored: Seq<Option<UrlModel>>|
                gate_open(
                    BuildKind::Development,
                    true,
                    RootSource::Flag,
                    Some(seq![local, named]),
                    stored,
                );
            &&& open(Seq::empty())
            &&& open(seq![Some(local)])
            &&& open(seq![Some(local), Some(named)])
            &&& open(seq![Some(url("HTTPS"@, "HS.TEST."@, Some(443u16)))])
            &&& !open(seq![Some(url("http"@, "127.0.0.1"@, Some(20124u16)))])
            &&& !open(seq![Some(url("http"@, "127.0.0.1"@, None))])
            &&& !open(seq![Some(url("http"@, "hs.test"@, None))])
            &&& !open(seq![Some(url("https"@, "real.test"@, None))])
            &&& !open(seq![None])
            &&& !open(seq![Some(local), None])
            &&& !open(seq![Some(local), Some(url("https"@, "real.test"@, None))])
        }),
{
    let bytes = |text: Seq<char>| vstd::utf8::encode_utf8(text);
    let url = |scheme: Seq<char>, host: Seq<char>, port: Option<u16>|
        UrlModel { scheme: bytes(scheme), host: bytes(host), port };
    let local = url("http"@, "127.0.0.1"@, Some(20123u16));
    let named = url("https"@, "hs.test"@, None);
    reveal_strlit("http");
    reveal_strlit("https");
    reveal_strlit("HTTPS");
    reveal_strlit("127.0.0.1");
    reveal_strlit("hs.test");
    reveal_strlit("HS.TEST.");
    reveal_strlit("real.test");
    vstd::utf8::is_ascii_chars_encode_utf8("http"@);
    vstd::utf8::is_ascii_chars_encode_utf8("https"@);
    vstd::utf8::is_ascii_chars_encode_utf8("HTTPS"@);
    vstd::utf8::is_ascii_chars_encode_utf8("127.0.0.1"@);
    vstd::utf8::is_ascii_chars_encode_utf8("hs.test"@);
    vstd::utf8::is_ascii_chars_encode_utf8("HS.TEST."@);
    vstd::utf8::is_ascii_chars_encode_utf8("real.test"@);
    lemma_np1_words_are_their_ascii_bytes();
    assert(bytes("http"@) =~= http());
    assert(bytes("https"@) =~= https());
    // `HS.TEST.` is read without its dot.
    let shorter = bytes("HS.TEST."@).drop_last();
    assert(shorter.push(0x2eu8) =~= bytes("HS.TEST."@));
    lemma_np1_trailing_dots_are_ignored(shorter);
    lemma_np1_trailing_dots_are_ignored(bytes("hs.test"@));
    lemma_np1_trailing_dots_are_ignored(bytes("real.test"@));
    // Texts that differ here differ in length, but for letter case.
    lemma_np1_comparison_is_ascii_case_insensitive(bytes("https"@), bytes("HTTPS"@));
    lemma_np1_comparison_is_ascii_case_insensitive(bytes("hs.test"@), shorter);
    lemma_np1_comparison_is_ascii_case_insensitive(bytes("http"@), bytes("https"@));
    lemma_np1_comparison_is_ascii_case_insensitive(http(), http());
    lemma_np1_comparison_is_ascii_case_insensitive(https(), https());
    lemma_np1_comparison_is_ascii_case_insensitive(bytes("127.0.0.1"@), bytes("hs.test"@));
    lemma_np1_comparison_is_ascii_case_insensitive(bytes("hs.test"@), bytes("real.test"@));
    lemma_listed_on_two(local, named, local);
    lemma_listed_on_two(local, named, named);
    lemma_listed_on_two(local, named, url("HTTPS"@, "HS.TEST."@, Some(443u16)));
    lemma_listed_on_two(local, named, url("http"@, "127.0.0.1"@, Some(20124u16)));
    lemma_listed_on_two(local, named, url("http"@, "127.0.0.1"@, None));
    lemma_listed_on_two(local, named, url("http"@, "hs.test"@, None));
    lemma_listed_on_two(local, named, url("https"@, "real.test"@, None));
    // The account that closes the gate in each closed case.
    let other_port = Some(url("http"@, "127.0.0.1"@, Some(20124u16)));
    let no_port = Some(url("http"@, "127.0.0.1"@, None));
    let other_scheme = Some(url("http"@, "hs.test"@, None));
    let other_host = Some(url("https"@, "real.test"@, None));
    assert(seq![other_port][0] == other_port);
    assert(seq![no_port][0] == no_port);
    assert(seq![other_scheme][0] == other_scheme);
    assert(seq![other_host][0] == other_host);
    assert(seq![None::<UrlModel>][0] is None);
}

/// Whether a homeserver is on a list of two web homeservers: it is the same
/// server as one of them (AG-1).
proof fn lemma_listed_on_two(first: UrlModel, second: UrlModel, homeserver: UrlModel)
    requires
        same_folded(first.scheme, http()) || same_folded(first.scheme, https()),
        same_folded(second.scheme, http()) || same_folded(second.scheme, https()),
    ensures
        listed(seq![first, second], Some(homeserver)) <==> same_server(first, homeserver)
            || same_server(second, homeserver),
        same_server(homeserver, homeserver),
        same_server(first, homeserver) <==> same_folded(first.scheme, homeserver.scheme)
            && same_folded(dotless(first.host), dotless(homeserver.host)) && spec_port(first)
            == spec_port(homeserver),
        same_server(second, homeserver) <==> same_folded(second.scheme, homeserver.scheme)
            && same_folded(dotless(second.host), dotless(homeserver.host)) && spec_port(second)
            == spec_port(homeserver),
        homeserver.port is Some ==> spec_port(homeserver) == homeserver.port,
        homeserver.port is None && same_folded(homeserver.scheme, https()) ==> spec_port(homeserver)
            == Some(443u16),
        homeserver.port is None && same_folded(homeserver.scheme, http()) && !same_folded(
            homeserver.scheme,
            https(),
        ) ==> spec_port(homeserver) == Some(80u16),
{
    let entries = seq![first, second];
    lemma_on_harness(homeserver, entries);
    lemma_np1_same_server_compares_scheme_host_and_port(first, homeserver);
    lemma_np1_same_server_compares_scheme_host_and_port(second, homeserver);
    lemma_np1_same_server_compares_scheme_host_and_port(homeserver, homeserver);
}

/// AG-3. Reasons: each reason is given exactly when every earlier condition
/// holds and its own fails, in the order of [`GateRefusal`]'s variants.
pub proof fn lemma_ag3_reason_is_first_failing_condition(
    build: BuildKind,
    flag: bool,
    root: RootSource,
    allowlist: Option<Seq<UrlModel>>,
    stored: Seq<Option<UrlModel>>,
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
                0 <= i < stored.len() && !listed(allowlist->0, #[trigger] stored[i])
        }),
{
}

/// AG-5. A fixture session is the start gate asked again: a session whose
/// accounts let the endpoint start is a fixture session, and a fixture
/// session is one the gate would open for, were its flag given.
pub proof fn lemma_ag5_a_fixture_session_is_the_start_gate_asked_again(
    build: BuildKind,
    flag: bool,
    root: RootSource,
    allowlist: Option<Seq<UrlModel>>,
    held: Seq<Option<UrlModel>>,
)
    ensures
        gate_open(build, flag, root, allowlist, held) ==> spec_fixture_session(
            build,
            root,
            allowlist,
            held,
        ),
        spec_fixture_session(build, root, allowlist, held) <==> gate_open(
            build,
            true,
            root,
            allowlist,
            held,
        ),
        spec_fixture_session(build, root, allowlist, held) <==> {
            &&& build is Development
            &&& !(root is PlatformDefaults)
            &&& allowlist is Some
            &&& allowlist->0.len() > 0
            &&& forall|i: int| 0 <= i < held.len() ==> listed(allowlist->0, #[trigger] held[i])
        },
{
}

/// AG-6. Never beside real accounts: a session is not a fixture session in
/// a release build, on the platform's own directories, without an
/// allowlist, with an empty one, or once it holds an account whose
/// homeserver is outside the allowlist. What the session held when the
/// endpoint started plays no part.
pub proof fn lemma_ag6_nothing_is_shown_beside_real_accounts(
    build: BuildKind,
    root: RootSource,
    allowlist: Option<Seq<UrlModel>>,
    held: Seq<Option<UrlModel>>,
)
    ensures
        build is Release ==> !spec_fixture_session(build, root, allowlist, held),
        root is PlatformDefaults ==> !spec_fixture_session(build, root, allowlist, held),
        allowlist is None ==> !spec_fixture_session(build, root, allowlist, held),
        allowlist is Some && allowlist->0.len() == 0 ==> !spec_fixture_session(
            build,
            root,
            allowlist,
            held,
        ),
        forall|i: int|
            0 <= i < held.len() && allowlist is Some && !listed(allowlist->0, #[trigger] held[i])
                ==> !spec_fixture_session(build, root, allowlist, held),
{
}

/// AG-7. Reasons: a session is a fixture session exactly when no condition
/// fails, and the first failing condition is never the missing flag.
pub proof fn lemma_ag7_a_refusal_never_names_the_flag(
    build: BuildKind,
    root: RootSource,
    allowlist: Option<Seq<UrlModel>>,
    held: Seq<Option<UrlModel>>,
)
    ensures
        spec_fixture_session(build, root, allowlist, held) <==> first_refusal(
            build,
            true,
            root,
            allowlist,
            held,
        ) is None,
        first_refusal(build, true, root, allowlist, held) != Some(GateRefusal::NoFlag),
{
}

} // verus!
