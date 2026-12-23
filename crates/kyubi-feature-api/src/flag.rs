// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `features.<id>` flag every module declares
//! ([features-and-mscs.md, Flag tier](../../../docs/features-and-mscs.md#flag-tier)).
//!
//! [`feature_flag!`](crate::feature_flag) registers a one-setting group,
//! prefix `features`, with the metadata `#[derive(Setting)]` would give a
//! `bool` field: max scope `room`, the merge kind given, a safety order
//! with `false` as the safe end when the merge is `tighten-only`. It builds
//! the group through this crate, so a module crate whose only setting is
//! its flag needs no `kyubi-settings` dependency, which the derive's
//! `::kyubi_settings` paths would require.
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
pub const fn flag_meta(
    key: &'static str,
    title: &'static str,
    description: &'static str,
    default: bool,
    merge: FlagMerge,
    restricted: bool,
    tags: &'static [Tag],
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
        max_scope: Scope::Room,
        merge,
        safe_order,
        effect: Effect::Account,
        session: false,
        restricted,
        identifies: None,
        nonempty_scopes: None,
        sync: SyncMode::Never,
        storage: Storage::Files,
        tags,
        order: 0,
        keywords: &["feature", "module"],
        deprecated: None,
        default_value: if default { on } else { off },
        schema,
        check,
    }
}

/// The order of flag groups among setting groups: after the core's.
pub const FLAG_GROUP_ORDER: u32 = 2000;

/// Declares and registers a module's `features.<id>` flag as a static
/// `SettingGroup`, for [`crate::FeatureModule::settings`].
///
/// ```ignore
/// kyubi_feature_api::feature_flag! {
///     pub static POLLS_FLAG: polls {
///         title: "Polls",
///         description: "Create, answer and end polls (MSC3381).",
///         default: true,
///         merge: Replace,
///         restricted: false,
///         tags: [],
///     }
/// }
/// ```
///
/// `merge` is `Replace` or `TightenOnly`; `tags` are
/// `kyubi_settings::Tag` variants, such as `Experimental` or `ThirdParty`.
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
        $vis static $name: $crate::__private::SettingGroup = $crate::__private::SettingGroup {
            prefix: "features",
            title: $title,
            description: $description,
            order: $crate::flag::FLAG_GROUP_ORDER,
            feature: ::core::option::Option::Some(::core::stringify!($id)),
            metas: &[$crate::flag::flag_meta(
                ::core::concat!("features.", ::core::stringify!($id)),
                $title,
                $description,
                $default,
                $crate::flag::FlagMerge::$merge,
                $restricted,
                &[$($crate::__private::Tag::$tag),*],
            )],
        };
        $crate::__private::inventory::submit! { $crate::__private::GroupRef(&$name) }
    };
}
