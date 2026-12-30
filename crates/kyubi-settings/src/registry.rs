// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The setting registry: one [`SettingMeta`] per key, collected from every
//! `#[derive(Setting)]` group
//! ([configuration.md, Setting metadata](../../../docs/configuration.md#setting-metadata)).
//!
//! The metadata is data. What a layer may set, how values combine and which
//! layers are trusted are `kyubi-core` decisions (D15); nothing here decides
//! them.

use std::collections::BTreeMap;
use std::fmt;

use schemars::{Schema, SchemaGenerator};
use serde_json::Value;

/// A configuration scope ([glossary](../../../docs/architecture.md#glossary)),
/// in increasing precedence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    /// Compiled in.
    Default,
    /// `<config>/settings.*`.
    Application,
    /// `<config>/profiles/<name>/settings.*`.
    Profile,
    /// `<config>/accounts/<acct-id>/settings.*`, top level.
    Account,
    /// A `spaces` table in an account file.
    Space,
    /// A `rooms` table in an account file.
    Room,
    /// Memory only.
    Session,
    /// The lock files and the derived policy values.
    Policy,
}

impl Scope {
    /// The name used in files, schemas and diagnostics.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Application => "application",
            Self::Profile => "profile",
            Self::Account => "account",
            Self::Space => "space",
            Self::Room => "room",
            Self::Session => "session",
            Self::Policy => "policy",
        }
    }
}

/// How a setting combines across scopes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeKind {
    /// The highest-precedence layer wins.
    Replace,
    /// Maps merge entry by entry.
    DeepMerge,
    /// The union of every layer's set.
    Union,
    /// A narrower layer may only move the value toward the safe end.
    TightenOnly,
}

impl MergeKind {
    /// The name used in schemas.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Replace => "replace",
            Self::DeepMerge => "deep-merge",
            Self::Union => "union",
            Self::TightenOnly => "tighten-only",
        }
    }
}

/// A setting's safety order, as declared. The lattice it describes is the
/// core's to apply.
#[derive(Clone, Copy)]
pub enum SafeOrderDecl {
    /// A bool whose safe value is `safe`.
    Bool {
        /// The safe end.
        safe: bool,
    },
    /// A bounded integer whose lower values are safer.
    Lower,
    /// A bounded integer whose higher values are safer.
    Higher,
    /// An allow-list set: smaller is safer, the empty set is the safe end.
    Subset,
    /// A block-list set: larger is safer.
    Superset,
    /// An enum deriving [`SafeOrder`]: its serialized variants, safest first.
    Variants(fn() -> Result<Vec<Value>, serde_json::Error>),
}

impl fmt::Debug for SafeOrderDecl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool { safe } => write!(f, "Bool {{ safe: {safe} }}"),
            Self::Lower => f.write_str("Lower"),
            Self::Higher => f.write_str("Higher"),
            Self::Subset => f.write_str("Subset"),
            Self::Superset => f.write_str("Superset"),
            Self::Variants(_) => f.write_str("Variants"),
        }
    }
}

/// An enum whose variants are listed from the safest to the least safe
/// (`#[derive(SafeOrder)]`).
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no safety order",
    note = "derive SafeOrder on the enum, listing variants safest first (docs/configuration.md, Safety orders)"
)]
pub trait SafeOrder: Sized + serde::Serialize + 'static {
    /// Every variant, safest first.
    const SAFEST_FIRST: &'static [Self];
}

/// Whether a setting acts on a view or on the account, for the settings
/// editor. Since D37 it changes nothing in resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Acts on what a view shows.
    View,
    /// Acts on the account.
    Account,
}

/// Whether settings sync carries a setting. Settings sync is not built (D39).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncMode {
    /// Never synced.
    Never,
    /// Synced when the user includes it.
    OptIn,
    /// Synced when sync is on.
    Default,
}

/// Where a setting's value lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Storage {
    /// In the scope files.
    Files,
    /// In Matrix account data; no file layers.
    Homeserver,
}

/// A filter and rule tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tag {
    /// Privacy-relevant.
    Privacy,
    /// Security-relevant.
    Security,
    /// About the network.
    Network,
    /// Switches a third-party egress path (D16).
    ThirdParty,
    /// Experimental.
    Experimental,
    /// Accessibility.
    Accessibility,
    /// Stored on or about the homeserver.
    Homeserver,
}

impl Tag {
    /// The name used in schemas and search filters.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Privacy => "privacy",
            Self::Security => "security",
            Self::Network => "network",
            Self::ThirdParty => "third-party",
            Self::Experimental => "experimental",
            Self::Accessibility => "accessibility",
            Self::Homeserver => "homeserver",
        }
    }
}

/// A deprecated setting.
#[derive(Debug, Clone, Copy)]
pub struct Deprecation {
    /// The `#[deprecated(note = ...)]` text.
    pub message: &'static str,
    /// The key that replaces it, if any.
    pub renamed_to: Option<&'static str>,
}

/// A value that does not deserialize into its setting's type.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct ValueError {
    /// The setting's key.
    pub key: Option<&'static str>,
    /// The path inside the value, `.`-separated; empty for the value itself.
    pub path: String,
    /// serde's message. It may quote the value as written in the file.
    pub message: String,
}

/// One setting's metadata, generated by `#[derive(Setting)]`.
#[derive(Clone, Copy)]
pub struct SettingMeta {
    /// `group.field`.
    pub key: &'static str,
    /// The UI label.
    pub title: &'static str,
    /// Markdown, from the doc comment.
    pub description: &'static str,
    /// The narrowest scope that may set it.
    pub max_scope: Scope,
    /// The merge kind.
    pub merge: MergeKind,
    /// `Some` makes the setting security-ordered.
    pub safe_order: Option<SafeOrderDecl>,
    /// View or account.
    pub effect: Effect,
    /// May be set at session scope.
    pub session: bool,
    /// Only from local files and policy.
    pub restricted: bool,
    /// Whether a value can say who the user is, or name a room or a person.
    /// Such a value never goes into a text file outside kyubi (D621). `None`:
    /// not declared, which a registry test allows only for a setting that
    /// takes no free text, or that no account, space or room can set.
    ///
    /// Sealed settings keep such a value beside their text, where it wins.
    /// A setting that stops identifying anyone needs a move of what is kept.
    pub identifies: Option<bool>,
    /// Whether the interface keeps the value by itself, such as a place
    /// something was dragged to, so that the settings editor has no row for
    /// it. A file may still hold it.
    pub unlisted: bool,
    /// The scopes at which a non-empty value counts; `None` is every scope.
    pub nonempty_scopes: Option<&'static [Scope]>,
    /// Settings sync.
    pub sync: SyncMode,
    /// Files or homeserver.
    pub storage: Storage,
    /// Tags.
    pub tags: &'static [Tag],
    /// Position within the group.
    pub order: u32,
    /// Extra search terms.
    pub keywords: &'static [&'static str],
    /// Deprecation, if any.
    pub deprecated: Option<Deprecation>,
    /// The default, serialized from the group's `Default`.
    pub default_value: fn() -> Result<Value, serde_json::Error>,
    /// The value type's schema.
    pub schema: fn(&mut SchemaGenerator) -> Schema,
    /// Deserializes a value into the setting's type, keeping the error path.
    pub check: fn(Value) -> Result<(), ValueError>,
}

impl fmt::Debug for SettingMeta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SettingMeta")
            .field("key", &self.key)
            .field("max_scope", &self.max_scope)
            .field("merge", &self.merge)
            .field("safe_order", &self.safe_order)
            .finish_non_exhaustive()
    }
}

impl SettingMeta {
    /// Whether the setting has a safety order.
    pub fn is_security_ordered(&self) -> bool {
        self.safe_order.is_some()
    }

    /// Whether the setting carries `tag`.
    pub fn has_tag(&self, tag: Tag) -> bool {
        self.tags.contains(&tag)
    }

    /// A value typed as text, after `kyubi --set key=` or into the settings
    /// editor: the text read as JSON when the setting's type accepts that,
    /// otherwise the text itself as a string. So `false` is a boolean for a
    /// boolean setting, while `warn` and `123` stay strings for a string
    /// setting.
    ///
    /// # Errors
    ///
    /// Neither reading fits the setting's type. The error is the string
    /// reading's, and its message may quote the text.
    pub fn value_from_text(&self, text: &str) -> Result<Value, ValueError> {
        if let Ok(json) = serde_json::from_str::<Value>(text)
            && (self.check)(json.clone()).is_ok()
        {
            return Ok(json);
        }
        let string = Value::String(text.to_owned());
        (self.check)(string.clone()).map_err(|e| ValueError {
            key: Some(self.key),
            ..e
        })?;
        Ok(string)
    }
}

/// One `#[derive(Setting)]` struct.
#[derive(Debug)]
pub struct SettingGroup {
    /// The key prefix, such as `privacy.receipts`.
    pub prefix: &'static str,
    /// The UI section title.
    pub title: &'static str,
    /// Markdown, from the struct's doc comment.
    pub description: &'static str,
    /// Position among groups.
    pub order: u32,
    /// The feature module that contributes the group, if any.
    pub feature: Option<&'static str>,
    /// One per field.
    pub metas: &'static [SettingMeta],
}

/// The item `inventory` collects.
#[derive(Debug)]
pub struct GroupRef(pub &'static SettingGroup);

inventory::collect!(GroupRef);

/// A setting group's typed struct (`#[derive(Setting)]`).
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a setting group",
    note = "derive Setting on the struct (docs/configuration.md, The derive and the registry)"
)]
pub trait Setting: Sized + Default {
    /// The all-`Option` content twin.
    type Content;
    /// The group's metadata.
    const GROUP: &'static SettingGroup;

    /// Builds the typed struct from per-key values, the group's default for
    /// each key `get` does not give.
    fn from_values(get: &mut dyn FnMut(&'static str) -> Option<Value>) -> Result<Self, ValueError>;
}

/// Why the registered groups do not form a registry.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RegistryError {
    /// Two settings share a key.
    #[error("two settings share the key {0}")]
    DuplicateKey(&'static str),
    /// One key is a dotted prefix of another, so a flat key would be ambiguous.
    #[error("the key {short} is a prefix of the key {long}")]
    PrefixKey {
        /// The shorter key.
        short: &'static str,
        /// The longer key.
        long: &'static str,
    },
}

/// Settings that had another key before, as (former key, key). A settings
/// file that still says the former one is read as if it said the new one, and
/// an edit of the setting changes or removes the line where it stands; giving
/// both is giving the setting twice. A former key gets a warning, but for
/// those in `STAYS`.
///
/// `appearance.focus_border` became `appearance.focus_mark` (D414), and
/// `features.*` became `labs.*` (D651).
pub const RENAMED: &[(&str, &str)] = &[
    ("appearance.focus_border", "appearance.focus_mark"),
    ("features.bots", "labs.bots"),
];

/// The former keys that a file may go on using without a warning (D414).
pub(crate) const STAYS: [&str; 1] = ["appearance.focus_border"];

/// Every registered setting, sorted by key so schemas and listings do not
/// depend on link order.
#[derive(Debug, Clone)]
pub struct Registry {
    metas: Vec<&'static SettingMeta>,
    groups: Vec<&'static SettingGroup>,
}

impl Registry {
    /// The registry of every group linked into the binary.
    pub fn collect() -> Result<Self, RegistryError> {
        Self::from_groups(inventory::iter::<GroupRef>.into_iter().map(|g| g.0))
    }

    /// A registry of the given groups, for tests and tools.
    pub fn from_groups(
        groups: impl IntoIterator<Item = &'static SettingGroup>,
    ) -> Result<Self, RegistryError> {
        let mut groups: Vec<&'static SettingGroup> = groups.into_iter().collect();
        groups.sort_by_key(|g| g.prefix);
        let mut metas: Vec<&'static SettingMeta> =
            groups.iter().flat_map(|g| g.metas.iter()).collect();
        metas.sort_by_key(|m| m.key);
        for pair in metas.windows(2) {
            if let [a, b] = pair {
                if a.key == b.key {
                    return Err(RegistryError::DuplicateKey(a.key));
                }
                if b.key
                    .strip_prefix(a.key)
                    .is_some_and(|rest| rest.starts_with('.'))
                {
                    return Err(RegistryError::PrefixKey {
                        short: a.key,
                        long: b.key,
                    });
                }
            }
        }
        Ok(Self { metas, groups })
    }

    /// A registry of `metas`, which are in the order of their keys, and of no
    /// group.
    pub(crate) fn of(metas: &'static [SettingMeta]) -> Self {
        Self {
            metas: metas.iter().collect(),
            groups: Vec::new(),
        }
    }

    /// Every setting, by key.
    pub fn settings(&self) -> impl Iterator<Item = &'static SettingMeta> + '_ {
        self.metas.iter().copied()
    }

    /// Every group, by prefix.
    pub fn groups(&self) -> impl Iterator<Item = &'static SettingGroup> + '_ {
        self.groups.iter().copied()
    }

    /// The setting with this key.
    pub fn get(&self, key: &str) -> Option<&'static SettingMeta> {
        self.metas
            .binary_search_by(|m| m.key.cmp(key))
            .ok()
            .and_then(|i| self.metas.get(i).copied())
    }

    /// The setting a file means by `key`: the one with this key, or the one
    /// that had it before.
    pub fn named(&self, key: &str) -> Option<&'static SettingMeta> {
        self.get(key).or_else(|| {
            self.renamed()
                .find(|(former, _)| *former == key)
                .map(|(_, meta)| meta)
        })
    }

    /// The registered settings that had another key before, with that key.
    fn renamed(&self) -> impl Iterator<Item = (&'static str, &'static SettingMeta)> + '_ {
        RENAMED
            .iter()
            .filter_map(|(former, key)| Some((*former, self.get(key)?)))
    }

    /// The settings whose key, or the one they had before, lies in the group
    /// `path`.
    pub fn in_group(&self, path: &str) -> impl Iterator<Item = &'static SettingMeta> + '_ {
        let group = format!("{path}.");
        self.settings()
            .map(|meta| (meta.key, meta))
            .chain(self.renamed())
            .filter(move |(key, _)| key.starts_with(&group))
            .map(|(_, meta)| meta)
    }

    /// Whether `path` (dot-joined segments) is a registered key, one that a
    /// registered setting had before, or a dotted prefix of either. The
    /// flat-key normaliser splits a key only this far.
    pub fn is_key_or_prefix(&self, path: &str) -> bool {
        if self.renamed().any(|(former, _)| {
            former == path
                || former
                    .strip_prefix(path)
                    .is_some_and(|rest| rest.starts_with('.'))
        }) {
            return true;
        }
        let start = self.metas.partition_point(|m| m.key < path);
        self.metas.get(start).is_some_and(|m| {
            m.key == path
                || m.key
                    .strip_prefix(path)
                    .is_some_and(|rest| rest.starts_with('.'))
        })
    }

    /// The defaults of every setting, by key.
    pub fn defaults(&self) -> Result<BTreeMap<&'static str, Value>, serde_json::Error> {
        self.metas
            .iter()
            .map(|m| (m.default_value)().map(|v| (m.key, v)))
            .collect()
    }
}
