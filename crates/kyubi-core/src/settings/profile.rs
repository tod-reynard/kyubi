// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The profile chain and the profile pick
//! ([configuration.md](../../../../docs/configuration.md), *Profiles*; SR-16).
//!
//! `kyubi-settings` reads each profile file's `extends` name and passes the
//! names as [`ProfileDecl`]s. [`profile_chain`] computes the chain, with its
//! cut. The binary and `kyubi-ui` say which of the four inputs of the pick
//! are present, and [`pick_profile`] names the one that decides.
use super::seqs::str_eq;
use vstd::prelude::*;

verus! {

/// The model of a [`ProfileDecl`].
pub ghost struct ProfileModel {
    /// The profile's name.
    pub name: Seq<char>,
    /// The name its `extends` key gives.
    pub extends: Option<Seq<char>>,
}

/// The models of a list of declarations.
pub open spec fn profiles_model(profiles: Seq<ProfileDecl>) -> Seq<ProfileModel> {
    Seq::new(profiles.len(), |i: int| profiles[i]@)
}

/// The models of a list of names.
pub open spec fn names_model(names: Seq<String>) -> Seq<Seq<char>> {
    Seq::new(names.len(), |i: int| names[i]@)
}

/// The position of the first declaration of `name`, or the number of
/// declarations when there is none.
pub open spec fn decl_index(profiles: Seq<ProfileModel>, name: Seq<char>) -> int
    decreases profiles.len(),
{
    if profiles.len() == 0 {
        0
    } else if profiles[0].name == name {
        0
    } else {
        1 + decl_index(profiles.drop_first(), name)
    }
}

/// Whether a profile of that name is declared.
pub open spec fn declared(profiles: Seq<ProfileModel>, name: Seq<char>) -> bool {
    decl_index(profiles, name) < profiles.len()
}

/// The base a profile names with `extends`, read from its first declaration.
pub open spec fn base_of(profiles: Seq<ProfileModel>, name: Seq<char>) -> Option<Seq<char>> {
    if declared(profiles, name) {
        profiles[decl_index(profiles, name)].extends
    } else {
        None
    }
}

/// The name of the profile that always exists, [`DEFAULT_PROFILE`], as
/// characters.
pub open spec fn default_name() -> Seq<char> {
    seq!['d', 'e', 'f', 'a', 'u', 'l', 't']
}

/// SR-16. Whether a profile of that name exists: it is declared, or it is
/// `default`, which "always exists; its file is optional" (configuration.md,
/// *Profiles*; audit of the frozen spec, 2026-12-19, finding 3).
pub open spec fn exists_profile(profiles: Seq<ProfileModel>, name: Seq<char>) -> bool {
    declared(profiles, name) || name == default_name()
}

/// SR-16. The climb from a profile to its bases. `up` is the chain so far,
/// from the active profile upward. The climb stops at the profile `default`,
/// which sits on the application scope whatever its file says
/// (configuration.md: "`default` may not have `extends`", S-3), and when
/// the last profile names no base; and it stops just before a base that is
/// already in the chain, that does not exist ([`exists_profile`]: `default`
/// always does), or that would be the ninth profile.
pub open spec fn climb(profiles: Seq<ProfileModel>, up: Seq<Seq<char>>) -> Seq<Seq<char>>
    decreases 8 - up.len(),
{
    if up.len() == 0 || up.len() >= 8 {
        up
    } else if up.last() == default_name() {
        up
    } else {
        match base_of(profiles, up.last()) {
            None => up,
            Some(base) => if up.contains(base) || !exists_profile(profiles, base) {
                up
            } else {
                climb(profiles, up.push(base))
            },
        }
    }
}

/// A sequence in reverse order.
pub open spec fn reversed(s: Seq<Seq<char>>) -> Seq<Seq<char>> {
    Seq::new(s.len(), |i: int| s[s.len() - 1 - i])
}

/// SR-16. The profile chain of the active profile, from its root to the
/// active profile.
pub open spec fn spec_profile_chain(profiles: Seq<ProfileModel>, active: Seq<char>) -> Seq<
    Seq<char>,
> {
    reversed(climb(profiles, seq![active]))
}

/// SR-16. Why the profile chain of `active` stops before the base its root
/// names, or `None` when the root names no base. The root is the chain's
/// first entry; its `extends`, read from its first declaration, was not
/// followed because the root is `default`, because the base is already in
/// the chain, because the base does not exist (is not declared and is not
/// `default`), or because the chain holds 8 profiles already, tried in that
/// order.
pub open spec fn spec_profile_cut(profiles: Seq<ProfileModel>, active: Seq<char>) -> Option<
    ProfileCut,
> {
    let chain = spec_profile_chain(profiles, active);
    let root = chain[0];
    match base_of(profiles, root) {
        None => None,
        Some(base) => if root == default_name() {
            Some(ProfileCut::DefaultExtends)
        } else if chain.contains(base) {
            Some(ProfileCut::Repeated)
        } else if !exists_profile(profiles, base) {
            Some(ProfileCut::Missing)
        } else {
            Some(ProfileCut::TooLong)
        },
    }
}

/// SR-24. Whether a base below the root of the profile chain of `active`
/// could not be read, so that the settings a profile may set count as
/// unreadable there: the root's `extends` itself could not be read, or the
/// base it names does not exist or would be the ninth profile. `unread`
/// holds the names of the profiles whose `extends` could not be read. No
/// base is lost below `default`, whose `extends` is never followed, nor
/// where the base is already in the chain and so was read.
pub open spec fn spec_base_unread(
    profiles: Seq<ProfileModel>,
    active: Seq<char>,
    unread: Seq<Seq<char>>,
) -> bool {
    let root = spec_profile_chain(profiles, active)[0];
    &&& root != default_name()
    &&& unread.contains(root) || match spec_profile_cut(profiles, active) {
        Some(ProfileCut::Missing) | Some(ProfileCut::TooLong) => true,
        Some(ProfileCut::DefaultExtends) | Some(ProfileCut::Repeated) | None => false,
    }
}

/// SR-16. The source of a window's profile: the first present of the
/// command-line name, for the first window only; the name saved with the
/// window; the setting `window.default_profile`; and then `default`.
pub open spec fn spec_pick_profile(
    first_window: bool,
    command_line: bool,
    saved: bool,
    default_setting: bool,
) -> ProfilePick {
    if first_window && command_line {
        ProfilePick::CommandLine
    } else if saved {
        ProfilePick::Saved
    } else if default_setting {
        ProfilePick::DefaultSetting
    } else {
        ProfilePick::BuiltIn
    }
}

/// The name of the profile that always exists.
pub const DEFAULT_PROFILE: &str = "default";

/// One profile, as `kyubi-settings` read it: its name and the base its file
/// names with the reserved key `extends`.
pub struct ProfileDecl {
    /// The profile's name.
    pub name: String,
    /// The value of its `extends` key.
    pub extends: Option<String>,
}

impl View for ProfileDecl {
    type V = ProfileModel;

    open spec fn view(&self) -> ProfileModel {
        ProfileModel {
            name: self.name@,
            extends: match self.extends {
                Some(base) => Some(base@),
                None => None,
            },
        }
    }
}

/// Why a profile chain stops before the base its root names: the
/// `extends-chain` diagnostic's reason (configuration.md, *extends chains*).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProfileCut {
    /// The root is `default`, which may not have `extends`.
    DefaultExtends,
    /// The base is already in the chain: a cycle.
    Repeated,
    /// No profile of the base's name exists: none is declared, and the base
    /// is not `default`, which always exists.
    Missing,
    /// The chain holds 8 profiles; the base would be the ninth.
    TooLong,
}

/// Which of its four inputs gives a window its profile.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProfilePick {
    /// `kyubi --profile <name>`, for the first window.
    CommandLine,
    /// The profile saved with the window's layout.
    Saved,
    /// The application setting `window.default_profile`.
    DefaultSetting,
    /// The profile named [`DEFAULT_PROFILE`].
    BuiltIn,
}

/// What `decl_index` returns: the first declaration of the name.
proof fn lemma_decl_index(profiles: Seq<ProfileModel>, name: Seq<char>)
    ensures
        0 <= decl_index(profiles, name) <= profiles.len(),
        decl_index(profiles, name) < profiles.len() ==> profiles[decl_index(profiles, name)].name
            == name,
        forall|m: int|
            0 <= m < decl_index(profiles, name) ==> (#[trigger] profiles[m]).name != name,
    decreases profiles.len(),
{
    if profiles.len() > 0 && profiles[0].name != name {
        let rest = profiles.drop_first();
        lemma_decl_index(rest, name);
        assert forall|m: int| 0 <= m < decl_index(profiles, name) implies (
        #[trigger] profiles[m]).name != name by {
            if m > 0 {
                assert(rest[m - 1] == profiles[m]);
            }
        }
    }
}

/// `decl_index` is `at` when `at` is the first declaration of the name.
proof fn lemma_decl_index_is(profiles: Seq<ProfileModel>, name: Seq<char>, at: int)
    requires
        0 <= at <= profiles.len(),
        at < profiles.len() ==> profiles[at].name == name,
        forall|m: int| 0 <= m < at ==> (#[trigger] profiles[m]).name != name,
    ensures
        decl_index(profiles, name) == at,
{
    lemma_decl_index(profiles, name);
    let found = decl_index(profiles, name);
    if found < at {
        assert(profiles[found].name == name);
    } else if found > at {
        assert(profiles[at].name == name);
    }
}

/// The first declaration of `name`.
fn find_decl(profiles: &[ProfileDecl], name: &str) -> (at: Option<usize>)
    ensures
        match at {
            Some(j) => j < profiles@.len() && decl_index(profiles_model(profiles@), name@) == j,
            None => decl_index(profiles_model(profiles@), name@) == profiles@.len(),
        },
{
    let ghost model = profiles_model(profiles@);
    let mut i: usize = 0;
    while i < profiles.len()
        invariant
            i <= profiles@.len(),
            model == profiles_model(profiles@),
            forall|m: int| 0 <= m < i ==> (#[trigger] model[m]).name != name@,
        decreases profiles@.len() - i,
    {
        if str_eq(profiles[i].name.as_str(), name) {
            proof {
                assert(model[i as int].name == name@);
                lemma_decl_index_is(model, name@, i as int);
            }
            return Some(i);
        }
        proof {
            assert(model[i as int].name != name@);
        }
        i += 1;
    }
    proof {
        lemma_decl_index_is(model, name@, profiles@.len() as int);
    }
    None
}

/// Whether a list of names holds `name`.
fn names_contain(names: &[String], name: &str) -> (found: bool)
    ensures
        found == names_model(names@).contains(name@),
{
    let mut i: usize = 0;
    while i < names.len()
        invariant
            i <= names@.len(),
            forall|m: int| 0 <= m < i ==> #[trigger] names_model(names@)[m] != name@,
        decreases names@.len() - i,
    {
        if str_eq(names[i].as_str(), name) {
            proof {
                assert(names_model(names@)[i as int] == name@);
            }
            return true;
        }
        proof {
            assert(names_model(names@)[i as int] != name@);
        }
        i += 1;
    }
    false
}

/// Whether `name` is the profile `default` ([`DEFAULT_PROFILE`]).
fn is_default(name: &str) -> (yes: bool)
    ensures
        yes == (name@ == default_name()),
{
    proof {
        reveal_strlit("default");
        assert("default"@ =~= default_name());
    }
    str_eq(name, "default")
}

/// Whether a profile of that name exists: it is declared, or it is
/// `default`.
fn profile_exists(profiles: &[ProfileDecl], name: &str) -> (found: bool)
    ensures
        found == exists_profile(profiles_model(profiles@), name@),
{
    find_decl(profiles, name).is_some() || is_default(name)
}

/// SR-16. Computes the profile chain of the active profile from each
/// profile's `extends` name. The chain runs from its root to the active
/// profile, which is its last entry. It repeats no profile, has at most 8
/// entries, and stops just before the first repeated, missing or ninth
/// profile, so the active profile still applies with the part of its chain
/// that is valid. The profile `default` is always a root: its own `extends`
/// is never followed (S-3), and it exists whether or not it is declared.
/// A profile declared twice is read from its first declaration.
pub fn profile_chain(profiles: &[ProfileDecl], active: &str) -> (chain: Vec<String>)
    ensures
        names_model(chain@) == spec_profile_chain(profiles_model(profiles@), active@),
{
    let ghost model = profiles_model(profiles@);
    let ghost target = climb(model, seq![active@]);
    let mut up: Vec<String> = Vec::new();
    up.push(active.to_owned());
    let mut done = false;
    proof {
        assert(names_model(up@) =~= seq![active@]);
    }
    while !done && up.len() < 8
        invariant
            model == profiles_model(profiles@),
            1 <= up@.len() <= 8,
            target == climb(model, names_model(up@)),
            done ==> climb(model, names_model(up@)) == names_model(up@),
        decreases
                8 - up@.len() + if done {
                    0int
                } else {
                    1int
                },
    {
        let ghost names = names_model(up@);
        let last = up.as_slice()[up.len() - 1].as_str();
        proof {
            assert(names.last() == last@);
        }
        if is_default(last) {
            done = true;
        } else {
            match find_decl(profiles, last) {
                None => {
                    done = true;
                },
                Some(at) => {
                    proof {
                        assert(model[at as int] == profiles@[at as int]@);
                    }
                    match &profiles[at].extends {
                        None => {
                            done = true;
                        },
                        Some(base) => {
                            if names_contain(up.as_slice(), base.as_str()) || !profile_exists(
                                profiles,
                                base.as_str(),
                            ) {
                                done = true;
                            } else {
                                up.push(base.clone());
                                proof {
                                    assert(names_model(up@) =~= names.push(base@));
                                }
                            }
                        },
                    }
                },
            }
        }
    }
    let mut chain: Vec<String> = Vec::new();
    let n = up.len();
    let mut i: usize = 0;
    while i < n
        invariant
            i <= n,
            n == up@.len(),
            chain@.len() == i,
            forall|k: int| 0 <= k < i ==> (#[trigger] chain@[k])@ == up@[n - 1 - k]@,
        decreases n - i,
    {
        chain.push(up.as_slice()[n - 1 - i].clone());
        i += 1;
    }
    proof {
        assert(names_model(chain@) =~= reversed(names_model(up@)));
    }
    chain
}

/// SR-16. Says why the profile chain of the active profile stops before the
/// base its root names, for the `extends-chain` diagnostic on the root's
/// `extends` key: the root is `default`, the base is already in the chain,
/// the base does not exist (it is not declared and is not `default`, which
/// always exists), or the chain holds 8 profiles. `None` when the chain is
/// whole: its root names no base. The caller need not declare `default`.
pub fn profile_chain_cut(profiles: &[ProfileDecl], active: &str) -> (cut: Option<ProfileCut>)
    ensures
        cut == spec_profile_cut(profiles_model(profiles@), active@),
        cut is None <==> base_of(
            profiles_model(profiles@),
            spec_profile_chain(profiles_model(profiles@), active@)[0],
        ) is None,
{
    let chain = profile_chain(profiles, active);
    let ghost model = profiles_model(profiles@);
    proof {
        lemma_sr16_profile_chain(model, active@);
    }
    let root = chain[0].as_str();
    proof {
        assert(names_model(chain@)[0] == root@);
    }
    match find_decl(profiles, root) {
        None => None,
        Some(at) => {
            proof {
                assert(model[at as int] == profiles@[at as int]@);
            }
            match &profiles[at].extends {
                None => None,
                Some(base) => {
                    if is_default(root) {
                        Some(ProfileCut::DefaultExtends)
                    } else if names_contain(chain.as_slice(), base.as_str()) {
                        Some(ProfileCut::Repeated)
                    } else if !profile_exists(profiles, base.as_str()) {
                        Some(ProfileCut::Missing)
                    } else {
                        Some(ProfileCut::TooLong)
                    }
                },
            }
        },
    }
}

/// SR-24. Says whether a base below the root of the active profile's chain
/// could not be read, and so counts as a layer that holds the safest values
/// (D147). `unread` names the profiles whose `extends` could not be read,
/// because it is given twice or is not a string; each is declared without a
/// base, so a chain that reaches one has it as its root.
///
/// When it answers yes, the caller adds one `profile` layer of plain values
/// at chain position 0, source `File`, with
/// [`unread_value`](super::unread_value)'s value for every setting that has
/// one there, and gives each profile of [`profile_chain`] the position after
/// its own, 1 to 8.
///
/// The answer is no for the root `default`, whose `extends` is never
/// followed whatever its file says, and for a base already in the chain.
pub fn base_unread(profiles: &[ProfileDecl], active: &str, unread: &[String]) -> (lost: bool)
    ensures
        lost == spec_base_unread(profiles_model(profiles@), active@, names_model(unread@)),
        // Without the reasons for a cut: the root names a base that is not
        // among the profiles read, or what it names is not known.
        ({
            let model = profiles_model(profiles@);
            let chain = spec_profile_chain(model, active@);
            lost <==> chain[0] != default_name() && (names_model(unread@).contains(chain[0]) || (
            base_of(model, chain[0]) matches Some(base) && !chain.contains(base)))
        }),
{
    let chain = profile_chain(profiles, active);
    proof {
        lemma_sr16_profile_chain(profiles_model(profiles@), active@);
    }
    let root = chain[0].as_str();
    !is_default(root) && (names_contain(unread, root)
        || matches!(
        profile_chain_cut(profiles, active),
        Some(ProfileCut::Missing | ProfileCut::TooLong)
    ))
}

/// SR-16. Picks the source of a window's profile from which of its four
/// inputs are present: the command-line name, which counts for the first
/// window only; the name saved with the window; the setting
/// `window.default_profile`; and otherwise the profile named `default`.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "each flag says whether one input of the pick is present"
)]
pub fn pick_profile(
    first_window: bool,
    command_line: bool,
    saved: bool,
    default_setting: bool,
) -> (pick: ProfilePick)
    ensures
        pick == spec_pick_profile(first_window, command_line, saved, default_setting),
        pick is CommandLine <==> first_window && command_line,
        pick is Saved <==> !(first_window && command_line) && saved,
        pick is DefaultSetting <==> !(first_window && command_line) && !saved && default_setting,
        pick is BuiltIn <==> !(first_window && command_line) && !saved && !default_setting,
{
    if first_window && command_line {
        ProfilePick::CommandLine
    } else if saved {
        ProfilePick::Saved
    } else if default_setting {
        ProfilePick::DefaultSetting
    } else {
        ProfilePick::BuiltIn
    }
}

/// Whether each profile of a climb, but the last, names the next as its
/// base.
spec fn linked(profiles: Seq<ProfileModel>, up: Seq<Seq<char>>) -> bool {
    forall|i: int|
        0 <= i && i + 1 < up.len() ==> base_of(profiles, #[trigger] up[i]) == Some(up[i + 1])
}

/// What the climb gives: `default` only at its top, and a stop at the
/// eighth profile, at `default`, or at a base that is missing, repeated or
/// absent.
proof fn lemma_climb(profiles: Seq<ProfileModel>, up: Seq<Seq<char>>)
    requires
        1 <= up.len() <= 8,
        up.no_duplicates(),
        linked(profiles, up),
        forall|j: int| 0 <= j < up.len() - 1 ==> #[trigger] up[j] != default_name(),
    ensures
        ({
            let r = climb(profiles, up);
            &&& up.len() <= r.len() <= 8
            &&& r[0] == up[0]
            &&& r.no_duplicates()
            &&& linked(profiles, r)
            &&& forall|j: int| 0 <= j < r.len() - 1 ==> #[trigger] r[j] != default_name()
            &&& r.len() == 8 || r.last() == default_name() || match base_of(profiles, r.last()) {
                None => true,
                Some(base) => r.contains(base) || !exists_profile(profiles, base),
            }
        }),
    decreases 8 - up.len(),
{
    if up.len() < 8 && up.last() != default_name() {
        match base_of(profiles, up.last()) {
            None => {},
            Some(base) => {
                if !up.contains(base) && exists_profile(profiles, base) {
                    let next = up.push(base);
                    assert forall|j: int| 0 <= j < next.len() - 1 implies #[trigger] next[j]
                        != default_name() by {
                        assert(next[j] == up[j]);
                    }
                    assert forall|i: int, j: int|
                        0 <= i < next.len() && 0 <= j < next.len() && i != j implies next[i]
                        != next[j] by {
                        if i < up.len() && j < up.len() {
                        } else if i < up.len() {
                            assert(up.contains(up[i]));
                        } else {
                            assert(up.contains(up[j]));
                        }
                    }
                    assert forall|i: int| 0 <= i && i + 1 < next.len() implies base_of(
                        profiles,
                        #[trigger] next[i],
                    ) == Some(next[i + 1]) by {
                        if i + 1 < up.len() {
                            assert(next[i] == up[i]);
                        }
                    }
                    lemma_climb(profiles, next);
                    assert(next[0] == up[0]);
                }
            },
        }
    }
}

/// SR-16. The profile chain ends at the active profile, repeats no profile,
/// has at most 8 entries, each profile after the root is the one that names
/// the profile before it as its base, and the chain stops just before the
/// first repeated, missing or ninth profile: its root names no base, or a
/// base already in the chain, or one that does not exist (`default` always
/// does), or the chain has 8 entries, or the root is `default`. `default`
/// is never above the root: it sits on the application scope (S-3).
pub proof fn lemma_sr16_profile_chain(profiles: Seq<ProfileModel>, active: Seq<char>)
    ensures
        ({
            let chain = spec_profile_chain(profiles, active);
            &&& 1 <= chain.len() <= 8
            &&& chain.last() == active
            &&& chain.no_duplicates()
            &&& forall|i: int|
                0 <= i && i + 1 < chain.len() ==> base_of(profiles, #[trigger] chain[i + 1])
                    == Some(chain[i])
            &&& forall|i: int| 0 < i < chain.len() ==> #[trigger] chain[i] != default_name()
            &&& chain.len() == 8 || chain[0] == default_name() || match base_of(
                profiles,
                chain[0],
            ) {
                None => true,
                Some(base) => chain.contains(base) || !exists_profile(profiles, base),
            }
        }),
{
    let start = seq![active];
    let up = climb(profiles, start);
    let chain = spec_profile_chain(profiles, active);
    lemma_climb(profiles, start);
    let n = up.len() as int;
    assert(chain.last() == up[0]);
    assert(chain[0] == up.last());
    assert forall|i: int, j: int|
        0 <= i < chain.len() && 0 <= j < chain.len() && i != j implies chain[i] != chain[j] by {
        assert(chain[i] == up[n - 1 - i]);
        assert(chain[j] == up[n - 1 - j]);
    }
    assert forall|i: int| 0 <= i && i + 1 < chain.len() implies base_of(
        profiles,
        #[trigger] chain[i + 1],
    ) == Some(chain[i]) by {
        assert(chain[i + 1] == up[n - 2 - i]);
        assert(chain[i] == up[n - 2 - i + 1]);
    }
    assert forall|i: int| 0 < i < chain.len() implies #[trigger] chain[i] != default_name() by {
        assert(chain[i] == up[n - 1 - i]);
    }
    match base_of(profiles, up.last()) {
        None => {},
        Some(base) => {
            if up.contains(base) {
                let k = choose|k: int| 0 <= k < up.len() && up[k] == base;
                assert(chain[n - 1 - k] == base);
            }
        },
    }
}

/// SR-16. The pick takes the first present input: the command line, for the
/// first window only, then the saved profile, then the setting, then
/// `default`. A later window ignores the command line.
pub proof fn lemma_sr16_pick_takes_the_first_present(
    first_window: bool,
    command_line: bool,
    saved: bool,
    default_setting: bool,
)
    ensures
        first_window && command_line ==> spec_pick_profile(
            first_window,
            command_line,
            saved,
            default_setting,
        ) is CommandLine,
        !first_window ==> spec_pick_profile(first_window, command_line, saved, default_setting)
            == spec_pick_profile(first_window, false, saved, default_setting),
        !(first_window && command_line) && saved ==> spec_pick_profile(
            first_window,
            command_line,
            saved,
            default_setting,
        ) is Saved,
        !(first_window && command_line) && !saved && default_setting ==> spec_pick_profile(
            first_window,
            command_line,
            saved,
            default_setting,
        ) is DefaultSetting,
        !(first_window && command_line) && !saved && !default_setting ==> spec_pick_profile(
            first_window,
            command_line,
            saved,
            default_setting,
        ) is BuiltIn,
{
}

/// SR-16, in values: the audit's input for S-3 and the design's rule that
/// `default` may not have `extends`. `default` extends `private`, `private`
/// names no base, and `work` extends `default`: the chain of `default` is
/// `[default]` and that of `work` is `[default, work]`, each cut at
/// `default`. A cycle `a`, `b` and a missing base `z` cut the chains of `a`
/// and `c`. Without a declaration of `default`, which always exists, `work`
/// still sits on it, whole (audit of the frozen spec, 2026-12-19, finding
/// 3).
pub proof fn lemma_sr16_default_has_no_base()
    ensures
        ({
            let default = default_name();
            let private = seq!['p', 'r', 'i', 'v', 'a', 't', 'e'];
            let work = seq!['w', 'o', 'r', 'k'];
            let a = seq!['a'];
            let b = seq!['b'];
            let c = seq!['c'];
            let z = seq!['z'];
            let profiles = seq![
                ProfileModel { name: default, extends: Some(private) },
                ProfileModel { name: private, extends: None },
                ProfileModel { name: work, extends: Some(default) },
                ProfileModel { name: a, extends: Some(b) },
                ProfileModel { name: b, extends: Some(a) },
                ProfileModel { name: c, extends: Some(z) },
            ];
            &&& spec_profile_chain(profiles, default) == seq![default]
            &&& spec_profile_chain(profiles, work) == seq![default, work]
            &&& spec_profile_chain(profiles, private) == seq![private]
            &&& spec_profile_chain(profiles, a) == seq![b, a]
            &&& spec_profile_chain(profiles, c) == seq![c]
            &&& spec_profile_cut(profiles, default) == Some(ProfileCut::DefaultExtends)
            &&& spec_profile_cut(profiles, work) == Some(ProfileCut::DefaultExtends)
            &&& spec_profile_cut(profiles, private) is None
            &&& spec_profile_cut(profiles, a) == Some(ProfileCut::Repeated)
            &&& spec_profile_cut(profiles, c) == Some(ProfileCut::Missing)
            &&& spec_profile_chain(seq![profiles[2]], work) == seq![default, work]
            &&& spec_profile_cut(seq![profiles[2]], work) is None
        }),
{
    let default = default_name();
    let private = seq!['p', 'r', 'i', 'v', 'a', 't', 'e'];
    let work = seq!['w', 'o', 'r', 'k'];
    let a = seq!['a'];
    let b = seq!['b'];
    let c = seq!['c'];
    let z = seq!['z'];
    let profiles = seq![
        ProfileModel { name: default, extends: Some(private) },
        ProfileModel { name: private, extends: None },
        ProfileModel { name: work, extends: Some(default) },
        ProfileModel { name: a, extends: Some(b) },
        ProfileModel { name: b, extends: Some(a) },
        ProfileModel { name: c, extends: Some(z) },
    ];
    // The names start with different letters, so no two are equal.
    assert(default[0] == 'd');
    assert(private[0] == 'p');
    assert(work[0] == 'w');
    assert(a[0] == 'a');
    assert(b[0] == 'b');
    assert(c[0] == 'c');
    assert(z[0] == 'z');
    lemma_decl_in_six(profiles, default, 0);
    lemma_decl_in_six(profiles, private, 1);
    lemma_decl_in_six(profiles, work, 2);
    lemma_decl_in_six(profiles, a, 3);
    lemma_decl_in_six(profiles, b, 4);
    lemma_decl_in_six(profiles, c, 5);
    lemma_decl_in_six(profiles, z, 6);
    // `default`: a root whatever its file says.
    assert(climb(profiles, seq![default]) == seq![default]);
    assert(reversed(seq![default]) =~= seq![default]);
    // `work` sits on `default`, which is not followed.
    let work_up = seq![work].push(default);
    assert(!seq![work].contains(default));
    assert(climb(profiles, work_up) == work_up);
    assert(climb(profiles, seq![work]) == work_up);
    assert(reversed(work_up) =~= seq![default, work]);
    // `private` names no base.
    assert(climb(profiles, seq![private]) == seq![private]);
    assert(reversed(seq![private]) =~= seq![private]);
    // `a` and `b` form a cycle.
    let a_up = seq![a].push(b);
    assert(!seq![a].contains(b));
    assert(a_up[0] == a);
    assert(a_up.contains(a));
    assert(climb(profiles, a_up) == a_up);
    assert(climb(profiles, seq![a]) == a_up);
    assert(reversed(a_up) =~= seq![b, a]);
    assert(seq![b, a][1] == a);
    assert(seq![b, a].contains(a));
    // `c` names a base that does not exist.
    assert(!seq![c].contains(z));
    assert(climb(profiles, seq![c]) == seq![c]);
    assert(reversed(seq![c]) =~= seq![c]);
    // Without a declaration of `default`, `work` still sits on it.
    let alone = seq![profiles[2]];
    lemma_decl_index_is(alone, work, 0);
    lemma_decl_index_is(alone, default, 1);
    assert(climb(alone, work_up) == work_up);
    assert(climb(alone, seq![work]) == work_up);
}

/// `decl_index` in a list of six declarations, at the first declaration of
/// the name or at 6 when there is none.
proof fn lemma_decl_in_six(profiles: Seq<ProfileModel>, name: Seq<char>, at: int)
    requires
        profiles.len() == 6,
        0 <= at <= 6,
        at < 6 ==> profiles[at].name == name,
        at > 0 ==> profiles[0].name != name,
        at > 1 ==> profiles[1].name != name,
        at > 2 ==> profiles[2].name != name,
        at > 3 ==> profiles[3].name != name,
        at > 4 ==> profiles[4].name != name,
        at > 5 ==> profiles[5].name != name,
    ensures
        decl_index(profiles, name) == at,
{
    assert forall|m: int| 0 <= m < at implies (#[trigger] profiles[m]).name != name by {
        if m == 0 {
        } else if m == 1 {
        } else if m == 2 {
        } else if m == 3 {
        } else if m == 4 {
        } else {
        }
    }
    lemma_decl_index_is(profiles, name, at);
}

/// SR-16. What a cut says of the chain: there is none exactly when the root
/// names no base; `DefaultExtends` exactly when the root is `default` and
/// names one; and otherwise the base is in the chain, does not exist, or
/// the chain holds 8 profiles.
pub proof fn lemma_sr16_profile_cut(profiles: Seq<ProfileModel>, active: Seq<char>)
    ensures
        ({
            let chain = spec_profile_chain(profiles, active);
            let cut = spec_profile_cut(profiles, active);
            let base = base_of(profiles, chain[0]);
            &&& cut is None <==> base is None
            &&& cut == Some(ProfileCut::DefaultExtends) <==> chain[0] == default_name()
                && base is Some
            &&& cut == Some(ProfileCut::Repeated) ==> chain.contains(base->0)
            &&& cut == Some(ProfileCut::Missing) ==> !declared(profiles, base->0) && base->0
                != default_name() && !chain.contains(base->0)
            &&& cut == Some(ProfileCut::TooLong) ==> chain.len() == 8 && exists_profile(
                profiles,
                base->0,
            ) && !chain.contains(base->0)
        }),
{
    lemma_sr16_profile_chain(profiles, active);
}

/// `decl_index` in a list of seven declarations, at the first declaration of
/// the name or at 7 when there is none.
proof fn lemma_decl_in_seven(profiles: Seq<ProfileModel>, name: Seq<char>, at: int)
    requires
        profiles.len() == 7,
        0 <= at <= 7,
        at < 7 ==> profiles[at].name == name,
        at > 0 ==> profiles[0].name != name,
        at > 1 ==> profiles[1].name != name,
        at > 2 ==> profiles[2].name != name,
        at > 3 ==> profiles[3].name != name,
        at > 4 ==> profiles[4].name != name,
        at > 5 ==> profiles[5].name != name,
        at > 6 ==> profiles[6].name != name,
    ensures
        decl_index(profiles, name) == at,
{
    assert forall|m: int| 0 <= m < at implies (#[trigger] profiles[m]).name != name by {
        if m == 0 {
        } else if m == 1 {
        } else if m == 2 {
        } else if m == 3 {
        } else if m == 4 {
        } else if m == 5 {
        } else {
        }
    }
    lemma_decl_index_is(profiles, name, at);
}

/// SR-24, in values. `private` names no base, `work` extends `default`,
/// `default`'s file says that it extends `gone`, `a` and `b` form a cycle,
/// `c` extends `gone`, which does not exist, and `d` extends `c`. A base is
/// lost below `c` and `d`, and below no other profile; it is lost below
/// `private` too when its `extends` could not be read, while the same of
/// `default` changes nothing, and a profile outside the chain does not count.
pub proof fn lemma_sr24_lost_bases_in_values()
    ensures
        ({
            let default = default_name();
            let private = seq!['p', 'r', 'i', 'v', 'a', 't', 'e'];
            let work = seq!['w', 'o', 'r', 'k'];
            let gone = seq!['g', 'o', 'n', 'e'];
            let a = seq!['a'];
            let b = seq!['b'];
            let c = seq!['c'];
            let d = seq!['d'];
            let profiles = seq![
                ProfileModel { name: default, extends: Some(gone) },
                ProfileModel { name: private, extends: None },
                ProfileModel { name: work, extends: Some(default) },
                ProfileModel { name: a, extends: Some(b) },
                ProfileModel { name: b, extends: Some(a) },
                ProfileModel { name: c, extends: Some(gone) },
                ProfileModel { name: d, extends: Some(c) },
            ];
            let none = Seq::<Seq<char>>::empty();
            &&& !spec_base_unread(profiles, default, none)
            &&& !spec_base_unread(profiles, private, none)
            &&& !spec_base_unread(profiles, work, none)
            &&& !spec_base_unread(profiles, a, none)
            &&& spec_base_unread(profiles, c, none)
            &&& spec_base_unread(profiles, d, none)
            &&& spec_base_unread(profiles, private, seq![private])
            &&& !spec_base_unread(profiles, private, seq![work])
            &&& !spec_base_unread(profiles, default, seq![default])
            &&& !spec_base_unread(profiles, work, seq![default])
        }),
{
    let default = default_name();
    let private = seq!['p', 'r', 'i', 'v', 'a', 't', 'e'];
    let work = seq!['w', 'o', 'r', 'k'];
    let gone = seq!['g', 'o', 'n', 'e'];
    let a = seq!['a'];
    let b = seq!['b'];
    let c = seq!['c'];
    let d = seq!['d'];
    let profiles = seq![
        ProfileModel { name: default, extends: Some(gone) },
        ProfileModel { name: private, extends: None },
        ProfileModel { name: work, extends: Some(default) },
        ProfileModel { name: a, extends: Some(b) },
        ProfileModel { name: b, extends: Some(a) },
        ProfileModel { name: c, extends: Some(gone) },
        ProfileModel { name: d, extends: Some(c) },
    ];
    // Of the names whose letters the solver has to be told: no two are equal.
    assert(b[0] == 'b');
    assert(c[0] == 'c');
    assert(d[0] == 'd' && d.len() == 1);
    lemma_decl_in_seven(profiles, private, 1);
    lemma_decl_in_seven(profiles, work, 2);
    lemma_decl_in_seven(profiles, a, 3);
    lemma_decl_in_seven(profiles, b, 4);
    lemma_decl_in_seven(profiles, c, 5);
    lemma_decl_in_seven(profiles, d, 6);
    lemma_decl_in_seven(profiles, gone, 7);
    // `work` sits on `default`, whose `extends` is not followed.
    let work_up = seq![work].push(default);
    assert(climb(profiles, work_up) == work_up);
    // `a` and `b` form a cycle: the chain of `a` is `b`, `a`.
    let a_up = seq![a].push(b);
    assert(a_up[0] == a);
    assert(climb(profiles, a_up) == a_up);
    assert(reversed(a_up)[1] == a);
    // `c` names a base that does not exist, and `d` sits on `c`.
    let d_up = seq![d].push(c);
    assert(climb(profiles, d_up) == d_up);
}

} // verus!
