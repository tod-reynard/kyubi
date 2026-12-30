// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `labs.<id>` flag of a module that is still an experiment
//! ([features-and-mscs.md, Flag tier](../../../docs/features-and-mscs.md#flag-tier)).
//!
//! [`feature_flag!`](crate::feature_flag) registers a one-setting group,
//! prefix `labs`, with the metadata `#[derive(Setting)]` would give a
//! `bool` field: max scope `room` unless a wider one is given, the merge
//! kind given, a safety order with `false` as the safe end when the merge
//! is `tighten-only`. It builds
//! the group through this crate, so a module crate whose only setting is
//! its flag needs no `kyubi-settings` dependency, which the derive's
//! `::kyubi_settings` paths would require.
//!
//! Only a module that is `Experimental` has a flag, and it is off by
//! default. The flag goes when the proposal the module implements is
//! accepted, and the module then runs wherever its gate lets it (D651). A
//! flag goes no narrower than its *off* is kept: one that governs anything
//! account-wide gives `max_scope: Account`. Its description says what off
//! means, in a sentence that starts with "When off".
//!
//! The macro takes the default and the merge kind as written. Whether they
//! agree with the module's gate (maturity, transport, third-party egress:
//! off and `tighten-only` for a module that reaches a third party, D16) is
//! the core's `check_declaration` (RG-9, RG-10), which startup asks for
//! every module through [`crate::registry::Modules::check_declarations`].

use kyubi_settings::{
    Effect, MergeKind, SafeOrderDecl, Scope, SettingMeta, Storage, SyncMode, Tag, ValueError,
};
use schemars::{Schema, SchemaGenerator};
use serde_json::Value;

/// How a flag combines across scopes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlagMerge {
    /// The narrowest layer that sets it wins.
    Replace,
    /// A narrower or untrusted layer may only turn it off.
    TightenOnly,
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the signature of `SettingMeta::default_value`"
)]
fn on() -> Result<Value, serde_json::Error> {
    Ok(Value::Bool(true))
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the signature of `SettingMeta::default_value`"
)]
fn off() -> Result<Value, serde_json::Error> {
    Ok(Value::Bool(false))
}

fn schema(generator: &mut SchemaGenerator) -> Schema {
    generator.subschema_for::<bool>()
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the signature of `SettingMeta::check`"
)]
fn check(value: Value) -> Result<(), ValueError> {
    match value {
        Value::Bool(_) => Ok(()),
        _ => Err(ValueError {
            key: None,
            path: String::new(),
            message: "expected a boolean".to_owned(),
        }),
    }
}

/// The flag's metadata. What [`feature_flag!`](crate::feature_flag)
/// expands to; call the macro instead.
#[doc(hidden)]
#[expect(
    clippy::too_many_arguments,
    reason = "one for each field of the macro, its only caller"
)]
pub const fn flag_meta(
    key: &'static str,
    title: &'static str,
    description: &'static str,
    default: bool,
    merge: FlagMerge,
    restricted: bool,
    tags: &'static [Tag],
    max_scope: Scope,
) -> SettingMeta {
    let (merge, safe_order) = match merge {
        FlagMerge::Replace => (MergeKind::Replace, None),
        FlagMerge::TightenOnly => (
            MergeKind::TightenOnly,
            Some(SafeOrderDecl::Bool { safe: false }),
        ),
    };
    SettingMeta {
        key,
        title,
        description,
        max_scope,
        merge,
        safe_order,
        effect: Effect::Account,
        session: false,
        restricted,
        identifies: None,
        unlisted: false,
        nonempty_scopes: None,
        sync: SyncMode::Never,
        storage: Storage::Files,
        tags,
        order: 0,
        keywords: &["feature", "module", "experimental"],
        deprecated: None,
        default_value: if default { on } else { off },
        schema,
        check,
    }
}

/// The order of flag groups among setting groups: after the core's.
pub const FLAG_GROUP_ORDER: u32 = 2000;

/// Declares and registers a module's `labs.<id>` flag as a static
/// `SettingGroup`, for [`crate::FeatureModule::settings`].
///
/// ```ignore
/// kyubi_feature_api::feature_flag! {
///     pub static BOTS_FLAG: bots {
///         title: "Commands of bots",
///         description: "List the commands of a room's bots. When off, only Kyubi's own are listed.",
///         default: false,
///         merge: Replace,
///         restricted: false,
///         tags: [Experimental],
///     }
/// }
/// ```
///
/// `merge` is `Replace` or `TightenOnly`; `tags` are
/// `kyubi_settings::Tag` variants, such as `Experimental` or `ThirdParty`.
/// After `tags`, `max_scope` may name a `kyubi_settings::Scope` wider than
/// `Room`, such as `Account`, for a flag whose *off* cannot be kept in one
/// room alone (D651).
#[macro_export]
macro_rules! feature_flag {
    (
        $vis:vis static $name:ident : $id:ident {
            title: $title:expr,
            description: $description:expr,
            default: $default:expr,
            merge: $merge:ident,
            restricted: $restricted:expr,
            tags: [$($tag:ident),* $(,)?] $(,)?
        }
    ) => {
        $crate::feature_flag! {
            $vis static $name: $id {
                title: $title,
                description: $description,
                default: $default,
                merge: $merge,
                restricted: $restricted,
                tags: [$($tag),*],
                max_scope: Room,
            }
        }
    };
    (
        $vis:vis static $name:ident : $id:ident {
            title: $title:expr,
            description: $description:expr,
            default: $default:expr,
            merge: $merge:ident,
            restricted: $restricted:expr,
            tags: [$($tag:ident),* $(,)?],
            max_scope: $max_scope:ident $(,)?
        }
    ) => {
        $vis static $name: $crate::__private::SettingGroup = $crate::__private::SettingGroup {
            prefix: "labs",
            title: $title,
            description: $description,
            order: $crate::flag::FLAG_GROUP_ORDER,
            feature: ::core::option::Option::Some(::core::stringify!($id)),
            metas: &[$crate::flag::flag_meta(
                ::core::concat!("labs.", ::core::stringify!($id)),
                $title,
                $description,
                $default,
                $crate::flag::FlagMerge::$merge,
                $restricted,
                &[$($crate::__private::Tag::$tag),*],
                $crate::__private::Scope::$max_scope,
            )],
        };
        $crate::__private::inventory::submit! { $crate::__private::GroupRef(&$name) }
    };
}
