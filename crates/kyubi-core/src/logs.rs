// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The log filter's source: whether a run takes its log filter from the
//! `--log-filter` flag, from `RUST_LOG` or from the `advanced.logs.filter` setting
//! (D34).
//!
//! Properties LF-1 to LF-4, *Log filter source*, of
//! [verification.md](../../../docs/verification.md). The shell says whether
//! `--log-filter` was given and whether `RUST_LOG` is set, keeps the
//! directives, and builds the filter from the source [`choose_filter`] names.
//! The build kind is [`BuildKind`], the one the data root is chosen with.
use crate::dirs::BuildKind;
use vstd::prelude::*;

verus! {

/// LF-1 to LF-3. Where the log filter comes from: the flag first, in every
/// build; without it the environment, in a development build only; otherwise
/// the setting.
pub closed spec fn spec_choose_filter(build: BuildKind, flag: bool, env: bool) -> FilterSource {
    if flag {
        FilterSource::Flag
    } else if env && build is Development {
        FilterSource::Environment
    } else {
        FilterSource::Setting
    }
}

/// Where a run's log filter comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FilterSource {
    /// The directives given with `--log-filter`.
    Flag,
    /// The directives in `RUST_LOG`.
    Environment,
    /// The `advanced.logs.filter` setting.
    Setting,
}

/// Decides where the log filter comes from. `flag` says whether
/// `--log-filter` was given and `env` whether `RUST_LOG` is set.
///
/// LF-1: with `flag` the source is `Flag` in every build. LF-2: without it the
/// source is `Environment` exactly when `env` holds in a development build,
/// and a release build never answers `Environment`. LF-3: otherwise it is
/// `Setting`. LF-4: the function has no precondition and never panics.
pub fn choose_filter(build: BuildKind, flag: bool, env: bool) -> (r: FilterSource)
    ensures
        r == spec_choose_filter(build, flag, env),
        // LF-1. Flag first.
        flag ==> r is Flag,
        // LF-2. Environment only in development builds.
        !flag ==> (r is Environment <==> env && build is Development),
        build is Release ==> !(r is Environment),
        // LF-3. Setting.
        !flag && !(env && build is Development) ==> r is Setting,
{
    if flag {
        FilterSource::Flag
    } else if env {
        match build {
            BuildKind::Development => FilterSource::Environment,
            BuildKind::Release => FilterSource::Setting,
        }
    } else {
        FilterSource::Setting
    }
}

/// LF-1. Flag first: with the flag, the source is `Flag` in every build,
/// whatever the environment holds.
pub proof fn lemma_lf1_flag_first(build: BuildKind, env: bool)
    ensures
        spec_choose_filter(build, true, env) is Flag,
{
}

/// LF-2. Environment only in development builds: without the flag, the source
/// is `Environment` exactly when the variable is set and the build is a
/// development build.
pub proof fn lemma_lf2_environment_only_in_development(build: BuildKind, env: bool)
    ensures
        spec_choose_filter(build, false, env) is Environment <==> env && build is Development,
{
}

/// LF-2. A release build never answers `Environment`, and the environment
/// never changes its result.
pub proof fn lemma_lf2_release_ignores_environment(flag: bool, env_a: bool, env_b: bool)
    ensures
        !(spec_choose_filter(BuildKind::Release, flag, env_a) is Environment),
        spec_choose_filter(BuildKind::Release, flag, env_a) == spec_choose_filter(
            BuildKind::Release,
            flag,
            env_b,
        ),
{
}

/// LF-3. Setting: with neither the flag nor an environment value a
/// development build reads, the source is `Setting`.
pub proof fn lemma_lf3_setting_otherwise(build: BuildKind, env: bool)
    requires
        !(env && build is Development),
    ensures
        spec_choose_filter(build, false, env) is Setting,
{
}

} // verus!
