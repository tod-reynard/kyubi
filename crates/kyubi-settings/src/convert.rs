// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Conversion at the boundary to `kyubi-core::settings`: registry metadata
//! to the core's `SettingMeta`, parsed values to its `Value` and back, a
//! block's condition names to its `CondSet`, and the core's `permits` answer
//! for a file section
//! ([configuration.md, The resolver in kyubi-core](../../../docs/configuration.md#the-resolver-in-kyubi-core)).
//!
//! Conversion decides nothing (D15). The shape of a converted value matters
//! all the same: a value of the wrong shape for its safety order counts as
//! the least safe, so a security-ordered setting's values must convert to
//! the shape its order expects. The registry tests check that every default
//! does.

use kyubi_core::settings as core;
use serde_json::{Map, Number, Value};

use crate::schema::{Refusal, Slot, SlotPermit};
use crate::{MergeKind, SafeOrderDecl, Scope, SettingMeta, Storage};

/// Why a value or a setting's metadata could not be converted.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConvertError {
    /// A setting's default or safety order does not serialize.
    #[error("the default or safety order of a setting does not serialize")]
    Serialize,
    /// `null`, a fraction, or an integer outside `i64`: no setting value.
    #[error("the value has no setting form (null, a fraction or a too large integer)")]
    Unrepresentable,
    /// An enumeration value that is not one of its type's variants.
    #[error("the value is not one of the setting's variants")]
    UnknownVariant,
}

/// The core's scope for a registry scope.
pub fn scope(scope: Scope) -> core::Scope {
    match scope {
        Scope::Default => core::Scope::Default,
        Scope::Application => core::Scope::Application,
        Scope::Profile => core::Scope::Profile,
        Scope::Account => core::Scope::Account,
        Scope::Space => core::Scope::Space,
        Scope::Room => core::Scope::Room,
        Scope::Session => core::Scope::Session,
        Scope::Policy => core::Scope::Policy,
    }
}

fn merge(kind: MergeKind) -> core::MergeKind {
    match kind {
        MergeKind::Replace => core::MergeKind::Replace,
        MergeKind::DeepMerge => core::MergeKind::DeepMerge,
        MergeKind::Union => core::MergeKind::Union,
        MergeKind::TightenOnly => core::MergeKind::TightenOnly,
    }
}

fn order(decl: SafeOrderDecl) -> core::SafeOrder {
    match decl {
        SafeOrderDecl::Bool { safe } => core::SafeOrder::Bool(safe),
        SafeOrderDecl::Variants(_) => core::SafeOrder::Enum,
        SafeOrderDecl::Lower => core::SafeOrder::Lower,
        SafeOrderDecl::Higher => core::SafeOrder::Higher,
        SafeOrderDecl::Subset => core::SafeOrder::Subset,
        SafeOrderDecl::Superset => core::SafeOrder::Superset,
    }
}

fn scope_set(scopes: Option<&[Scope]>) -> core::ScopeSet {
    let has = |s: Scope| scopes.is_none_or(|list| list.contains(&s));
    core::ScopeSet {
        default: has(Scope::Default),
        application: has(Scope::Application),
        profile: has(Scope::Profile),
        account: has(Scope::Account),
        space: has(Scope::Space),
        room: has(Scope::Room),
        session: has(Scope::Session),
        policy: has(Scope::Policy),
    }
}

/// The serialized variants of an ordered enumeration, safest first.
fn variants(meta: &SettingMeta) -> Result<Option<Vec<Value>>, ConvertError> {
    match meta.safe_order {
        Some(SafeOrderDecl::Variants(list)) => {
            list().map(Some).map_err(|_error| ConvertError::Serialize)
        }
        _ => Ok(None),
    }
}

fn plain(value: &Value) -> Result<core::Value, ConvertError> {
    Ok(match value {
        Value::Null => return Err(ConvertError::Unrepresentable),
        Value::Bool(b) => core::Value::Bool(*b),
        Value::Number(n) => core::Value::Int(n.as_i64().ok_or(ConvertError::Unrepresentable)?),
        Value::String(s) => core::Value::Str(s.clone()),
        Value::Array(items) => {
            core::Value::List(items.iter().map(plain).collect::<Result<_, _>>()?)
        }
        Value::Object(map) => core::Value::Map(
            map.iter()
                .map(|(k, v)| Ok((k.clone(), plain(v)?)))
                .collect::<Result<_, ConvertError>>()?,
        ),
    })
}

/// A parsed value of `meta`'s setting as the core's value. A value of an
/// enumeration with a safety order becomes the variant's position, safest
/// first; every other value keeps its shape, text as text.
pub fn to_core(meta: &SettingMeta, value: &Value) -> Result<core::Value, ConvertError> {
    if let Some(list) = variants(meta)? {
        let at = list
            .iter()
            .position(|v| v == value)
            .ok_or(ConvertError::UnknownVariant)?;
        return u16::try_from(at)
            .map(core::Value::Enum)
            .map_err(|_error| ConvertError::UnknownVariant);
    }
    plain(value)
}

fn plain_back(value: &core::Value) -> Value {
    match value {
        core::Value::Bool(b) => Value::Bool(*b),
        core::Value::Int(i) => Value::Number(Number::from(*i)),
        // An enumeration's position outside an ordered setting is never
        // built by `to_core`; it reads back as the number.
        core::Value::Enum(i) => Value::Number(Number::from(*i)),
        core::Value::Str(s) => Value::String(s.clone()),
        core::Value::List(items) => Value::Array(items.iter().map(plain_back).collect()),
        core::Value::Map(entries) => Value::Object(
            entries
                .iter()
                .map(|(k, v)| (k.clone(), plain_back(v)))
                .collect::<Map<String, Value>>(),
        ),
    }
}

/// The core's value of `meta`'s setting as a parsed value: the inverse of
/// [`to_core`].
pub fn from_core(meta: &SettingMeta, value: &core::Value) -> Result<Value, ConvertError> {
    if let (Some(list), core::Value::Enum(at)) = (variants(meta)?, value) {
        return list
            .get(usize::from(*at))
            .cloned()
            .ok_or(ConvertError::UnknownVariant);
    }
    Ok(plain_back(value))
}

/// The core's metadata of a registered setting.
pub fn meta(meta: &SettingMeta) -> Result<core::SettingMeta, ConvertError> {
    let default = (meta.default_value)().map_err(|_error| ConvertError::Serialize)?;
    Ok(core::SettingMeta {
        max_scope: scope(meta.max_scope),
        merge: merge(meta.merge),
        order: meta.safe_order.map(order),
        session: meta.session,
        restricted: meta.restricted,
        on_homeserver: meta.storage == Storage::Homeserver,
        nonempty_scopes: scope_set(meta.nonempty_scopes),
        default: to_core(meta, &default)?,
    })
}

/// The system that `name` stands for after `os=`, in a condition block of a
/// settings file and in the `when` of a key binding alike (D530, D531).
pub fn system(name: &str) -> Option<core::System> {
    match name {
        "linux" => Some(core::System::Linux),
        "macos" => Some(core::System::MacOs),
        "windows" => Some(core::System::Windows),
        _ => None,
    }
}

/// The system kyubi was built for. FreeBSD counts as Linux (D530).
pub const fn host_system() -> core::System {
    if cfg!(target_os = "windows") {
        core::System::Windows
    } else if cfg!(target_os = "macos") {
        core::System::MacOs
    } else {
        core::System::Linux
    }
}

/// The core's condition set of a block's sorted condition names, or `None`
/// if a name is not one of the conditions the core knows.
pub fn conditions(names: &[String]) -> Option<core::CondSet> {
    let mut set = no_conditions();
    for name in names {
        let flag = match name.as_str() {
            _ if name.starts_with(SYSTEM_CONDITION) => {
                match system(name.strip_prefix(SYSTEM_CONDITION)?)? {
                    core::System::Linux => &mut set.linux,
                    core::System::MacOs => &mut set.macos,
                    core::System::Windows => &mut set.windows,
                }
            }
            "dm" => &mut set.dm,
            "encrypted" => &mut set.encrypted,
            "favourite" => &mut set.favourite,
            "invite" => &mut set.invite,
            "low_priority" => &mut set.low_priority,
            "public" => &mut set.public,
            "thread" => &mut set.thread,
            _ => return None,
        };
        *flag = true;
    }
    Some(set)
}

/// What a condition on the operating system starts with.
pub(crate) const SYSTEM_CONDITION: &str = "os=";

/// The condition set that holds no condition.
pub fn no_conditions() -> core::CondSet {
    core::CondSet {
        dm: false,
        encrypted: false,
        favourite: false,
        invite: false,
        low_priority: false,
        linux: false,
        macos: false,
        windows: false,
        public: false,
        thread: false,
    }
}

/// The condition names of a core condition set, sorted.
pub fn condition_names(set: core::CondSet) -> Vec<&'static str> {
    [
        (set.dm, "dm"),
        (set.encrypted, "encrypted"),
        (set.favourite, "favourite"),
        (set.invite, "invite"),
        (set.low_priority, "low_priority"),
        (set.linux, "os=linux"),
        (set.macos, "os=macos"),
        (set.windows, "os=windows"),
        (set.public, "public"),
        (set.thread, "thread"),
    ]
    .into_iter()
    .filter_map(|(on, name)| on.then_some(name))
    .collect()
}

pub(crate) fn refusal(reason: core::Ignored) -> Refusal {
    match reason {
        core::Ignored::MaxScope => Refusal::MaxScope,
        core::Ignored::BlockContent => Refusal::BlockContent,
        core::Ignored::OnHomeserver => Refusal::OnHomeserver,
        core::Ignored::SessionFlag => Refusal::SessionFlag,
        core::Ignored::Restricted => Refusal::Restricted,
        // `permits` gives this reason only through `EmptyOnly`.
        core::Ignored::NonEmptyScope => Refusal::NonEmptyScope,
    }
}

/// The core's `permits` answer for a layer key.
pub fn permit(meta: &core::SettingMeta, key: &core::LayerKey) -> SlotPermit {
    match core::permits(meta, key) {
        core::Permit::Any => SlotPermit::Any,
        core::Permit::EmptyOnly => SlotPermit::EmptyOnly,
        core::Permit::Never(reason) => SlotPermit::Never(refusal(reason)),
    }
}

/// The core's `permits` answer for a file section: the function the reading
/// pipeline and the schema generator take. A file's values come from the
/// source `File`.
///
/// A setting whose metadata does not convert is refused as if it were out
/// of scope; the registry tests make sure none exists.
pub fn file_permits(meta: &SettingMeta, slot: Slot) -> SlotPermit {
    let Ok(core_meta) = self::meta(meta) else {
        return SlotPermit::Never(Refusal::MaxScope);
    };
    let key = core::LayerKey {
        scope: scope(slot.scope),
        depth: 0,
        condition: slot.condition,
        source: core::Source::File,
    };
    permit(&core_meta, &key)
}

/// Kani's bounded model checks (docs/testing-and-automation.md, 9. Bounded
/// model checking with Kani) of the conversions that carry numbers: what
/// passes is model-checked up to the bound, not verified. The condition
/// names are checked by an exhaustive test (`tests/convert.rs`) instead:
/// their heap strings cost Kani more than 1024 cases cost a test.
///
/// Every value here is held in `ManuallyDrop`. A value's drop glue recurses
/// through lists and maps, and Kani unrolls that recursion to the unwind
/// bound whatever the variant: a 2026-12-18 trial spent 40 minutes there.
/// A number holds no heap memory, so nothing is leaked.
#[cfg(kani)]
mod model_check {
    use std::mem::ManuallyDrop;

    use kyubi_core::settings as core;
    use serde_json::{Number, Value};

    use super::{ConvertError, plain, plain_back};

    /// Every `i64` converts to the core's integer, and the core's integer
    /// back to the number it was. Each direction starts from a value whose
    /// variant is fixed: through `plain`'s answer, Kani also unrolls
    /// `plain_back`'s arms for lists and maps, which did not finish.
    #[kani::proof]
    #[kani::unwind(4)]
    fn every_i64_converts_and_back() {
        let n: i64 = kani::any();
        let value = ManuallyDrop::new(Value::Number(Number::from(n)));
        let converted = ManuallyDrop::new(plain(&value));
        assert!(matches!(*converted, Ok(core::Value::Int(m)) if m == n));
        let back = ManuallyDrop::new(plain_back(&core::Value::Int(n)));
        assert!(*back == *value);
    }

    /// An integer above `i64::MAX` has no setting form.
    #[kani::proof]
    #[kani::unwind(4)]
    fn a_larger_integer_is_refused() {
        let n: u64 = kani::any_where(|&n| i64::try_from(n).is_err());
        let value = ManuallyDrop::new(Value::Number(Number::from(n)));
        let converted = ManuallyDrop::new(plain(&value));
        assert!(matches!(*converted, Err(ConvertError::Unrepresentable)));
    }

    /// A finite fraction has no setting form.
    #[kani::proof]
    #[kani::unwind(4)]
    fn a_fraction_is_refused() {
        let x: f64 = kani::any_where(|x: &f64| x.is_finite());
        if let Some(number) = Number::from_f64(x) {
            let value = ManuallyDrop::new(Value::Number(number));
            let converted = ManuallyDrop::new(plain(&value));
            assert!(matches!(*converted, Err(ConvertError::Unrepresentable)));
        }
    }
}
