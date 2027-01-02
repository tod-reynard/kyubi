// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The settings store: every scope file read through the pipeline, and the
//! layer stack of a context built from them for `kyubi-core` to resolve
//! ([configuration.md, Overview](../../../docs/configuration.md#overview)).
//!
//! The store finds, reads and converts; the core decides (D15). For a
//! context it collects the layers of configuration.md's layer order (the
//! application file, the profile chain the core computes, the account file
//! with the tables of the room and of the space chain the core selects, the
//! session and command-line layers, the two policy files and the derived
//! policy values), hands them to [`LayerStack::new`](core::LayerStack::new),
//! which orders them and derives their trust, and asks
//! [`resolve`](core::resolve) and [`inspect`](core::inspect) for each key.
//!
//! What the core cannot state, the store keeps: an account resolves with
//! the profile it belongs to (D37), which the store holds as data, and a
//! command-line value lasts for the run, since the store never writes it.
//!
//! Where a file, or a part of one, could not be read, the store puts what the
//! core's [`unread_value`](core::unread_value) names in its place, so that a
//! lost value is never less safe than it was (D147), and marks it for
//! [`ContextStack::inspect`].

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::EnvFindings;
use kyubi_core::settings as core;
use serde_json::Value;

use crate::accounts::{AccountVault, LeftPlain, Lost};
use crate::convert::{self, ConvertError};
use crate::read::{
    Diagnostic, FileKind, ReadContext, ReadFile, Section, Severity, Table, Unread, read,
};
use crate::schema::{FileFormat, Refusal, SchemaFile, SlotPermit, scope_schema};
use crate::theme::Given;
use crate::tree::{LineCol, line_col};
use crate::{Registry, RegistryError, Setting, SettingMeta, ValueError};

/// One scope file kyubi reads.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FileId {
    /// `<config>/settings.*`.
    Application,
    /// `<config>/profiles/<name>/settings.*`.
    Profile(String),
    /// An account's own settings, which an
    /// [`AccountVault`] keeps sealed (D620).
    /// Before that they were `<config>/accounts/<acct-id>/settings.*`.
    Account(String),
    /// An account's own room and space settings, which its actor keeps in a
    /// sealed file under `<data>` (D146). The store holds what the actor
    /// gave it and never reads or writes the file.
    Rooms(String),
    /// `<config>/policy.*`, the user's lock file.
    UserPolicy,
    /// `policy.*` in the machine policy directory. It is never written.
    MachinePolicy,
}

impl FileId {
    /// The pipeline's kind of file.
    pub fn kind(&self) -> FileKind {
        match self {
            Self::Application => FileKind::Application,
            Self::Profile(_) => FileKind::Profile,
            Self::Account(_) | Self::Rooms(_) => FileKind::Account,
            Self::UserPolicy | Self::MachinePolicy => FileKind::Policy,
        }
    }

    /// The schema the file is checked against.
    pub fn schema(&self) -> SchemaFile {
        match self {
            Self::Application => SchemaFile::Application,
            Self::Profile(_) => SchemaFile::Profile,
            Self::Account(_) | Self::Rooms(_) => SchemaFile::Account,
            Self::UserPolicy | Self::MachinePolicy => SchemaFile::Policy,
        }
    }

    /// The file's name without its extension.
    pub(crate) fn stem(&self) -> &'static str {
        match self {
            Self::UserPolicy | Self::MachinePolicy => "policy",
            _ => "settings",
        }
    }
}

/// The setting the derived policy values read already resolved.
const DETECT_ENVIRONMENT: &str = "network.tor.detect_environment";

/// The extensions of the three formats.
const EXTENSIONS: [(&str, FileFormat); 4] = [
    ("jsonc", FileFormat::Jsonc),
    ("yaml", FileFormat::Yaml),
    ("yml", FileFormat::Yaml),
    ("toml", FileFormat::Toml),
];

/// A scope file as the store holds it.
#[derive(Clone)]
pub struct ScopeFile {
    /// Which file.
    pub id: FileId,
    /// Where it is; `None` when the scope has no file, or two.
    pub path: Option<PathBuf>,
    /// Its format.
    pub format: Option<FileFormat>,
    /// Its text as last read.
    pub text: String,
    /// What the pipeline read. Empty when the file is missing. When it does
    /// not parse, its last good read in this run, or else no value and
    /// `unread.file`.
    pub read: ReadFile,
    /// The file's problems: the pipeline's, and those of the file as a
    /// whole (`syntax`, `two-files`, `not-a-file`, `extends-chain`).
    pub diagnostics: Vec<Diagnostic>,
    /// Whether this is a profile's file at which some profile's chain lost a
    /// base (SR-24).
    pub base_lost: bool,
}

impl ScopeFile {
    /// A scope without a file.
    pub(crate) fn empty(id: FileId) -> Self {
        Self {
            id,
            path: None,
            format: None,
            text: String::new(),
            read: ReadFile::default(),
            diagnostics: Vec::new(),
            base_lost: false,
        }
    }
}

/// What stands where a scope's file may be.
#[derive(Debug, Default)]
pub(crate) struct Located {
    /// The files, with their formats: one, or those that compete.
    pub(crate) files: Vec<(PathBuf, FileFormat)>,
    /// Whether a name that would be the file's, or its directory's, is taken
    /// by something that cannot be read as one, such as a link to nothing.
    pub(crate) blocked: bool,
}

/// Why the store could not do what it was asked. Messages name the step,
/// never an identifier.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    /// The registered groups do not form a registry.
    #[error("the setting registry is inconsistent")]
    Registry(#[from] RegistryError),
    /// A scope schema could not be generated or compiled.
    #[error("a settings schema could not be built")]
    Schema,
    /// A file or directory could not be read or written.
    #[error("settings {step} failed")]
    Io {
        /// What was being done.
        step: &'static str,
        /// The error.
        #[source]
        source: std::io::Error,
    },
    /// No setting has the key.
    #[error("no setting has this key")]
    UnknownKey,
    /// The account was not given to the store with [`Settings::set_account`].
    #[error("the account is not known to the settings store")]
    UnknownAccount,
    /// A value or a setting's metadata did not convert to the core's form.
    #[error("a value could not be converted for the resolver")]
    Convert(#[from] ConvertError),
    /// The core refused the context's layers.
    #[error("the resolver refused the layers of this context: {0}")]
    Stack(StackRefusal),
    /// A resolved value does not deserialize into its setting's type.
    #[error("a resolved value has the wrong type")]
    Value(#[from] ValueError),
    /// The value does not fit the setting's schema, such as a string longer
    /// than its type allows.
    #[error("the value does not fit the setting's schema")]
    Invalid,
    /// The layer may not hold this setting, or not this value.
    #[error("this setting cannot be set here")]
    NotPermitted(Refusal),
}

/// Why [`LayerStack::new`](core::LayerStack::new) refused a context's layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StackRefusal {
    /// Two layers share scope, chain position, condition and source.
    #[error("two layers share a place")]
    DuplicateLayer,
    /// A layer defines a key twice.
    #[error("a layer defines a key twice")]
    RepeatedKey,
    /// A policy layer holds a condition block.
    #[error("a policy layer holds a condition block")]
    PolicyBlock,
    /// A room or space layer is not the context's.
    #[error("a room or space table is not the context's")]
    ChainMismatch,
    /// A pin the chain followed is not in the layers.
    #[error("a pin the space chain followed is missing")]
    PinMismatch,
    /// A layer that is no space's says how deep in the chain it is.
    #[error("a layer that is no space's has a place in the space chain")]
    StrayDepth,
    /// A policy layer claims a place policy never has.
    #[error("a policy layer is not one Kyubi derives")]
    StrayPolicy,
}

impl From<core::StackError> for StackRefusal {
    fn from(e: core::StackError) -> Self {
        match e {
            core::StackError::DuplicateLayer => Self::DuplicateLayer,
            core::StackError::RepeatedKey => Self::RepeatedKey,
            core::StackError::PolicyBlock => Self::PolicyBlock,
            core::StackError::ChainMismatch => Self::ChainMismatch,
            core::StackError::PinMismatch => Self::PinMismatch,
            core::StackError::StrayDepth => Self::StrayDepth,
            core::StackError::StrayPolicy => Self::StrayPolicy,
        }
    }
}

/// What the store knows of a local account, from the account registry.
#[derive(Debug, Clone)]
pub struct AccountInfo {
    /// The profile the account belongs to (D37).
    pub profile: String,
    /// Its network policy, for the derived policy values.
    pub network: NetworkPolicy,
}

/// Where the store reads from.
#[derive(Debug, Clone)]
pub struct Options {
    /// `<config>`.
    pub config: PathBuf,
    /// The machine policy directory, if the platform has one.
    pub machine_policy: Option<PathBuf>,
    /// The Tails and Whonix markers the shell found at startup.
    pub env: EnvFindings,
    /// The format of files kyubi creates, until `advanced.files.new_file_format`
    /// is registered.
    pub new_file_format: FileFormat,
}

/// A context's room or space, as the account sees it.
#[derive(Clone, Copy)]
pub enum Place<'a> {
    /// An account-wide lookup.
    Account,
    /// A room.
    Room {
        /// The room ID.
        id: &'a str,
        /// Its condition facts. The store puts its own system in the place
        /// of theirs.
        facts: core::Facts,
        /// The account's space facts, from which the core selects the chain.
        graph: &'a core::SpaceGraph,
    },
    /// A space, as an (account, space) context.
    Space {
        /// The space's room ID.
        id: &'a str,
        /// Its condition facts.
        facts: core::Facts,
        /// The account's space facts.
        graph: &'a core::SpaceGraph,
    },
}

/// What a lookup is for (glossary: context).
#[derive(Debug, Clone, Copy)]
pub enum Context<'a> {
    /// A window's view that belongs to no account: its profile's layers only.
    Window {
        /// The window's profile.
        profile: &'a str,
    },
    /// An account, and optionally a room or space it sees. The profile is
    /// the account's own (D37).
    Account {
        /// The account's `acct-id`.
        account: &'a str,
        /// The room or space.
        place: Place<'a>,
    },
}

/// The facts of a lookup with no room: no condition holds.
pub fn no_room_facts() -> core::Facts {
    core::Facts {
        direct: false,
        encrypted: false,
        join_rule: core::JoinRule::Invite,
        membership: core::Membership::Join,
        low_priority: false,
        favourite: false,
        thread: false,
        os: convert::host_system(),
    }
}

/// Where a layer came from, for the settings editor's "set in" and
/// "overridden by".
#[derive(Clone, PartialEq, Eq)]
pub enum Origin {
    /// The application file.
    Application,
    /// A profile's file.
    Profile(String),
    /// The account's file, top level.
    Account(String),
    /// A space's table in the account's file.
    Space(String),
    /// The room's table in the account's file.
    Room(String),
    /// A session toggle.
    Session,
    /// `kyubi --set` or `--log-filter`.
    CommandLine,
    /// The user's lock file.
    UserPolicy,
    /// The machine policy file.
    MachinePolicy,
    /// The derived policy values (SR-15).
    Derived,
    /// The base an `extends` chain names and does not reach (SR-24).
    LostBase,
}

impl Origin {
    /// The origin's name for the settings editor, its snapshot and
    /// `kyubi config get --explain`: `application`, `profile:<name>`,
    /// `account`, `space`, `room`, `session`, `command-line`, `policy`,
    /// `machine-policy`, `derived-policy` or `base-profile`. A profile name is the user's
    /// own word; an `acct-id` or a room or space ID is never shown, since
    /// the context already names them.
    pub fn name(&self) -> String {
        match self {
            Self::Application => "application".to_owned(),
            Self::Profile(name) => format!("profile:{name}"),
            Self::Account(_) => "account".to_owned(),
            Self::Space(_) => "space".to_owned(),
            Self::Room(_) => "room".to_owned(),
            Self::Session => "session".to_owned(),
            Self::CommandLine => "command-line".to_owned(),
            Self::UserPolicy => "policy".to_owned(),
            Self::MachinePolicy => "machine-policy".to_owned(),
            Self::Derived => "derived-policy".to_owned(),
            Self::LostBase => "base-profile".to_owned(),
        }
    }
}

impl Role {
    /// The role's name: `winner`, `limited`, `met`, `merged`, `overridden`,
    /// `ignored:<code>` or `inactive`. `limited` is a met layer whose meet
    /// changed the value or whose own value was clamped (configuration.md's
    /// "Limited by"). A layer whose meet gave its own value is the winner
    /// and is named `winner`, not `limited`, until Q368 is answered.
    pub fn name(self) -> String {
        match self {
            Self::Winner => "winner".to_owned(),
            Self::Met {
                tightened: true, ..
            }
            | Self::Met { clamped: true, .. } => "limited".to_owned(),
            Self::Met { .. } => "met".to_owned(),
            Self::Merged => "merged".to_owned(),
            Self::Overridden => "overridden".to_owned(),
            Self::Ignored(reason) => format!("ignored:{}", reason.code()),
            Self::Inactive => "inactive".to_owned(),
        }
    }
}

/// One layer the store built, beside the core's copy.
#[derive(Clone)]
struct Built {
    key: core::LayerKey,
    origin: Origin,
    values: BTreeMap<String, Value>,
    /// The keys whose value stands in for one that could not be read.
    unread: BTreeSet<String>,
    /// The keys that could not be read and that nothing stands in for.
    lost: BTreeSet<String>,
}

/// A resolved setting.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    /// The effective value.
    pub value: Value,
    /// A policy layer set it: the setting is managed.
    pub locked: bool,
}

/// The part a layer played, from the core's report (SR-8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The value came from this layer: it set the value, or its meet gave
    /// its own value. The core's flag for a winner by a meet is not carried
    /// until Q368 is answered, so such a winner is shown as the winner.
    Winner,
    /// The layer's value was met with the result, and the layer is not the
    /// winner.
    Met {
        /// Its meet changed the value ("Limited by").
        tightened: bool,
        /// It would have loosened the result and was not applied in full.
        clamped: bool,
    },
    /// The layer's value was merged in.
    Merged,
    /// A later layer replaced it ("Overridden by").
    Overridden,
    /// The layer may not set the setting.
    Ignored(Refusal),
    /// The layer is a condition block that does not hold here.
    Inactive,
}

/// What one layer did for a key.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerReport {
    /// Where the layer came from.
    pub origin: Origin,
    /// Its condition block's names, empty for plain values.
    pub conditions: Vec<&'static str>,
    /// Whether the core trusts it.
    pub trusted: bool,
    /// What it did.
    pub role: Role,
    /// Its value for the key.
    pub value: Option<Value>,
    /// The layer, or its value for the key, could not be read, and `value`
    /// is the safest one, standing in for it (D147).
    pub unread: bool,
}

/// All that a value which a room does not set itself can depend on: rooms
/// alike in it have the same one.
struct Kin<'a> {
    facts: core::Facts,
    /// The room, for what it says of the spaces above it.
    own: &'a core::RoomFacts,
    /// The account's spaces that hold it, by their place in the graph.
    above: Vec<usize>,
}

impl Kin<'_> {
    fn is(&self, other: &Self) -> bool {
        let said = |of: &Self| {
            let parents = of.own.parents.iter();
            parents
                .map(|p| (p.parent.clone(), p.canonical, p.sender_level))
                .collect::<Vec<_>>()
        };
        self.facts == other.facts
            && self.above == other.above
            && self.own.child_level == other.own.child_level
            && self.own.parents.len() == other.own.parents.len()
            && said(self) == said(other)
    }
}

/// The settings by which the accounts delete what they hold. Where a file that
/// may set one could not be read, the value of the other layers is no answer
/// ([`ContextStack::is_lost`]): what it had deleted would not come back with the
/// file (D894).
const DELETES: [&str; 3] = [
    "messages.search.history",
    "messages.search.delete_after",
    "messages.search.max_disk",
];

/// What a setting is in a room ([`Settings::in_rooms`]).
#[derive(Debug, Clone, PartialEq)]
pub struct InRoom {
    /// The effective value.
    pub value: Value,
    /// The room itself sets it.
    pub own: bool,
    /// A policy layer set it.
    pub locked: bool,
    /// It is the value whatever the room's facts and spaces are: no condition
    /// sets it anywhere, and no space unless the room or a policy does.
    pub certain: bool,
}

/// Where a value came from: `inspect`'s answer (configuration.md,
/// *Inspecting a setting*).
#[derive(Debug, Clone, PartialEq)]
pub struct Inspection {
    /// The effective value, equal to [`ContextStack::get`]'s.
    pub value: Value,
    /// A policy layer set it.
    pub locked: bool,
    /// The default the fold started from.
    pub default: Value,
    /// Every layer that defines the key, in application order.
    pub layers: Vec<LayerReport>,
}

impl Inspection {
    /// Whether the value only stands in for one that could not be read: the
    /// layer it came from is such a layer (D147).
    pub fn stands_in(&self) -> bool {
        self.layers
            .iter()
            .any(|layer| layer.unread && layer.role == Role::Winner)
    }
}

/// The settings of every scope, read from `<config>`.
pub struct Settings {
    registry: Registry,
    options: Options,
    pub(crate) files: BTreeMap<FileId, ScopeFile>,
    pub(crate) accounts: BTreeMap<String, AccountInfo>,
    /// Where the accounts' own settings are, once it is open.
    pub(crate) vault: Option<Arc<dyn AccountVault>>,
    /// The accounts nothing certain is known of, and why.
    pub(crate) lost: BTreeMap<String, Lost>,
    /// What was found in plain text and left there.
    pub(crate) left_plain: LeftPlain,
    /// Each account's sealed room settings, as its actor last gave them. No
    /// entry: they were not given yet.
    pub(crate) rooms: BTreeMap<String, ScopeFile>,
    session: BTreeMap<&'static str, Value>,
    command_line: BTreeMap<&'static str, Value>,
    /// What each profile's theme gives in the place of a default (D886).
    themed: BTreeMap<String, BTreeMap<&'static str, Value>>,
    validators: BTreeMap<SchemaKey, jsonschema::Validator>,
    /// The operating system every lookup is for (D530).
    system: core::System,
}

impl Settings {
    /// `<config>`.
    pub fn config_dir(&self) -> &Path {
        &self.options.config
    }

    /// The machine policy directory, if there is one.
    pub fn machine_dir(&self) -> Option<&Path> {
        self.options.machine_policy.as_deref()
    }

    /// The operating system whose `[os=…]` blocks hold.
    pub fn system(&self) -> core::System {
        self.system
    }

    /// Answers every later lookup, and places every later edit, as kyubi on
    /// `system` would, in the place of the system it was built for.
    pub fn set_system(&mut self, system: core::System) {
        self.system = system;
    }

    /// The format of files kyubi creates.
    pub fn new_file_format(&self) -> FileFormat {
        self.options.new_file_format
    }

    /// The compiled schema of a scope file.
    pub(crate) fn validator(&self, file: SchemaFile) -> Option<&jsonschema::Validator> {
        self.validators.get(&schema_key(file))
    }

    /// Re-reads one file after the store wrote it.
    pub(crate) fn record_write(&mut self, id: &FileId) -> Result<(), SettingsError> {
        let file = self.read_file(id)?;
        self.files.insert(id.clone(), file);
        self.check_chains();
        Ok(())
    }
}

/// A schema file as a map key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum SchemaKey {
    Application,
    Profile,
    Account,
    Policy,
}

fn schema_key(file: SchemaFile) -> SchemaKey {
    match file {
        SchemaFile::Application => SchemaKey::Application,
        SchemaFile::Profile => SchemaKey::Profile,
        SchemaFile::Account => SchemaKey::Account,
        SchemaFile::Policy => SchemaKey::Policy,
    }
}

/// A file-level diagnostic at `range`.
pub(crate) fn file_diagnostic(
    text: &str,
    range: std::ops::Range<usize>,
    code: &'static str,
    message: &str,
) -> Diagnostic {
    Diagnostic {
        start: if text.is_empty() {
            LineCol { line: 1, column: 1 }
        } else {
            line_col(text, range.start)
        },
        range,
        severity: Severity::Error,
        code,
        key: None,
        message: message.to_owned(),
    }
}

/// Parses a file's text in its format.
pub fn parse(
    text: &str,
    format: FileFormat,
) -> Result<(crate::tree::Node, Option<crate::jsonc::SyntaxError>), crate::jsonc::SyntaxError> {
    match format {
        FileFormat::Jsonc => crate::jsonc::parse(text).map(|n| (n, None)),
        FileFormat::Toml => crate::toml::parse(text).map(|n| (n, None)),
        FileFormat::Yaml => crate::yaml::parse(text).map(|p| (p.root, p.further_documents)),
    }
}

/// A profile name as configuration.md allows it: `[a-z0-9][a-z0-9_-]{0,31}`.
pub(crate) fn valid_profile_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name.len() <= 32
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// The space that `table` is pinned to: the last of `files` to say so.
fn pinned<'a>(files: &[&'a ScopeFile], table: &Table) -> Option<&'a String> {
    files
        .iter()
        .rev()
        .find_map(|file| file.read.settings_parents.get(table))
}

/// Keeps, for each setting of `now` whose value could not be read, the value
/// it had `before`. Where its setting has a safety order, the core puts the
/// safest value over it (SR-23).
fn keep_values(before: &ReadFile, now: &mut ReadFile) {
    for (section, key) in &now.unread.keys {
        let Some(value) = before.sections.get(section).and_then(|s| s.get(key)) else {
            continue;
        };
        let values = now.sections.entry(section.clone()).or_default();
        values.entry(*key).or_insert_with(|| value.clone());
    }
    for block in &now.unread.blocks {
        if let Some(values) = before.sections.get(block) {
            now.sections
                .entry(block.clone())
                .or_insert_with(|| values.clone());
        }
    }
}

pub(crate) fn io(step: &'static str) -> impl FnOnce(std::io::Error) -> SettingsError {
    move |source| SettingsError::Io { step, source }
}

/// Whether `path` is a symlink whose target does not exist.
fn dangling(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
        && std::fs::metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

/// The files of `dir` whose name is `stem` with the extension of a format, or
/// what stands in their place.
pub(crate) fn locate(dir: &Path, stem: &str) -> Result<Located, SettingsError> {
    let mut found = Located {
        files: Vec::new(),
        blocked: dangling(dir),
    };
    for (ext, format) in EXTENSIONS {
        let path = dir.join(format!("{stem}.{ext}"));
        match std::fs::metadata(&path) {
            Ok(m) if m.is_file() => found.files.push((path, format)),
            Ok(_) => found.blocked = true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                found.blocked |= dangling(&path);
            }
            Err(e) => return Err(io("file lookup")(e)),
        }
    }
    Ok(found)
}

/// The names of the subdirectories of `dir`, sorted; none if it is missing.
/// A symlink to a directory counts, as dotfile managers make them, and so
/// does one whose target is gone, since a settings file may have been there.
fn subdirectories(dir: &Path) -> Result<Vec<String>, SettingsError> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        // With its target gone, nobody can say which files there were.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !dangling(dir) => {
            return Ok(Vec::new());
        }
        Err(e) => return Err(io("directory listing")(e)),
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(io("directory listing"))?;
        let path = entry.path();
        let directory = match std::fs::metadata(&path) {
            Ok(m) => m.is_dir(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => dangling(&path),
            // The read of the file in it says so, if the name is one that
            // counts.
            Err(_) => true,
        };
        if directory && let Some(name) = entry.file_name().to_str() {
            names.push(name.to_owned());
        }
    }
    names.sort();
    Ok(names)
}

impl Settings {
    /// Reads every scope file under `options.config` and the machine policy
    /// directory. A file that does not parse gives no value, with a `syntax`
    /// diagnostic, and counts as holding the safest values (D147).
    ///
    /// # Errors
    ///
    /// The registry or a schema is inconsistent, or a directory cannot be
    /// listed.
    pub fn load(options: Options) -> Result<Self, SettingsError> {
        let registry = Registry::collect()?;
        Self::load_with(registry, options)
    }

    /// [`Settings::load`] with a given registry, for tests and tools.
    ///
    /// # Errors
    ///
    /// As [`Settings::load`].
    pub fn load_with(registry: Registry, options: Options) -> Result<Self, SettingsError> {
        let mut validators = BTreeMap::new();
        for file in [
            SchemaFile::Application,
            SchemaFile::Profile,
            SchemaFile::Account,
            SchemaFile::Policy,
        ] {
            let schema = scope_schema(&registry, file, &convert::file_permits)
                .map_err(|_error| SettingsError::Schema)?;
            let validator =
                jsonschema::validator_for(&schema).map_err(|_error| SettingsError::Schema)?;
            validators.insert(schema_key(file), validator);
        }
        let mut settings = Self {
            registry,
            options,
            files: BTreeMap::new(),
            accounts: BTreeMap::new(),
            vault: None,
            lost: BTreeMap::new(),
            left_plain: LeftPlain::default(),
            rooms: BTreeMap::new(),
            session: BTreeMap::new(),
            command_line: BTreeMap::new(),
            themed: BTreeMap::new(),
            validators,
            system: convert::host_system(),
        };
        settings.reload()?;
        Ok(settings)
    }

    /// Reads every scope file again. A file that no longer parses keeps the
    /// values of its last good read, with a `syntax` diagnostic.
    ///
    /// # Errors
    ///
    /// A directory cannot be listed.
    pub fn reload(&mut self) -> Result<(), SettingsError> {
        let mut files = BTreeMap::new();
        for id in self.shared_scopes()? {
            let file = self.read_file(&id)?;
            files.insert(id, file);
        }
        self.files = files;
        self.check_chains();
        self.read_accounts()
    }

    /// The accounts whose old plain settings folder is still there.
    pub(crate) fn plain_accounts(&self) -> Result<Vec<String>, SettingsError> {
        subdirectories(&self.options.config.join("accounts"))
    }

    /// The scopes there are now, the accounts' apart.
    pub(crate) fn shared_scopes(&self) -> Result<Vec<FileId>, SettingsError> {
        let mut ids = vec![FileId::Application, FileId::UserPolicy];
        if self.options.machine_policy.is_some() {
            ids.push(FileId::MachinePolicy);
        }
        ids.extend(
            subdirectories(&self.options.config.join("profiles"))?
                .into_iter()
                .filter(|n| valid_profile_name(n))
                .map(FileId::Profile),
        );
        Ok(ids)
    }

    /// Holds `files` in the place of every scope file but the accounts'.
    pub(crate) fn replace_shared(&mut self, files: BTreeMap<FileId, ScopeFile>) {
        self.files.retain(|id, _| matches!(id, FileId::Account(_)));
        self.files.extend(files);
        self.check_chains();
    }

    /// Puts an `extends-chain` diagnostic on each profile's `extends` at
    /// which the chain of some profile is cut (configuration.md, *extends
    /// chains*), and marks the files whose base is lost that way.
    pub(crate) fn check_chains(&mut self) {
        for file in self.files.values_mut() {
            file.base_lost = false;
            file.diagnostics.retain(|d| d.code != "extends-chain");
        }
        let decls = self.profile_decls();
        for active in &decls {
            let Some(cut) = core::profile_chain_cut(&decls, &active.name) else {
                continue;
            };
            let Some(root) = core::profile_chain(&decls, &active.name).into_iter().next() else {
                continue;
            };
            let Some(file) = self.files.get_mut(&FileId::Profile(root)) else {
                continue;
            };
            let (message, lost) = match cut {
                core::ProfileCut::DefaultExtends => {
                    ("the profile `default` may not have a base", false)
                }
                core::ProfileCut::Repeated => ("the profile's bases form a circle", false),
                core::ProfileCut::Missing => ("the base profile does not exist", true),
                core::ProfileCut::TooLong => ("a profile chain holds at most 8 profiles", true),
            };
            file.base_lost |= lost;
            let range = file.read.extends_span.clone().unwrap_or(0..0);
            let found = file_diagnostic(&file.text, range, "extends-chain", message);
            if !file.diagnostics.contains(&found) {
                file.diagnostics.push(found);
                file.diagnostics
                    .sort_by_key(|d| (d.range.start, d.range.end));
            }
        }
    }

    /// The directory a file of `id` lives in; for an account, the one its old
    /// plain file was in.
    pub fn directory(&self, id: &FileId) -> Option<PathBuf> {
        let config = &self.options.config;
        match id {
            FileId::Application | FileId::UserPolicy => Some(config.clone()),
            FileId::Profile(name) => Some(config.join("profiles").join(name)),
            FileId::Account(acct) => Some(config.join("accounts").join(acct)),
            FileId::MachinePolicy => self.options.machine_policy.clone(),
            FileId::Rooms(_) => None,
        }
    }

    /// The scope file's path and format, or what competes for its place.
    pub(crate) fn located(&self, id: &FileId) -> Result<Located, SettingsError> {
        match self.directory(id) {
            Some(dir) => locate(&dir, id.stem()),
            None => Ok(Located::default()),
        }
    }

    pub(crate) fn read_file(&self, id: &FileId) -> Result<ScopeFile, SettingsError> {
        // The last good read in this run, if there was one. A scope that had
        // no file was read as well: it set nothing.
        let previous = self
            .files
            .get(id)
            .filter(|f| !f.read.unread.file)
            .map(|f| f.read.clone());
        let before = previous.clone();
        // A half-saved file does not reset the scope.
        let not_parsed = || {
            previous.unwrap_or_else(|| ReadFile {
                unread: Unread {
                    file: true,
                    ..Unread::default()
                },
                ..ReadFile::default()
            })
        };
        let mut file = ScopeFile::empty(id.clone());
        let found = self.located(id)?;
        if found.blocked {
            file.diagnostics.push(file_diagnostic(
                "",
                0..0,
                "not-a-file",
                "a settings file's name, or its directory's, leads to no file",
            ));
            file.read = not_parsed();
            return Ok(file);
        }
        let (path, format) = match found.files.as_slice() {
            [] => return Ok(file),
            [one] => one.clone(),
            [..] => {
                file.diagnostics.push(file_diagnostic(
                    "",
                    0..0,
                    "two-files",
                    "this scope has more than one settings file; neither is used",
                ));
                file.read = not_parsed();
                return Ok(file);
            }
        };
        file.path = Some(path.clone());
        let bytes = std::fs::read(&path).map_err(io("file read"))?;
        let Ok(text) = String::from_utf8(bytes) else {
            file.diagnostics.push(file_diagnostic(
                "",
                0..0,
                "syntax",
                "the file is not UTF-8 text",
            ));
            file.format = Some(format);
            file.read = not_parsed();
            return Ok(file);
        };
        self.read_into(&mut file, text, format, not_parsed)?;
        if let Some(before) = before {
            keep_values(&before, &mut file.read);
        }
        Ok(file)
    }

    /// Reads `text` into `file` through the whole pipeline; `not_parsed` says
    /// what stands in for a text that does not parse.
    pub(crate) fn read_into(
        &self,
        file: &mut ScopeFile,
        text: String,
        format: FileFormat,
        not_parsed: impl FnOnce() -> ReadFile,
    ) -> Result<(), SettingsError> {
        let id = file.id.clone();
        file.format = Some(format);
        file.text = text;
        let (root, further) = match parse(&file.text, format) {
            Ok(parsed) => parsed,
            Err(e) => {
                file.diagnostics.push(file_diagnostic(
                    &file.text,
                    e.range.clone(),
                    "syntax",
                    &e.message,
                ));
                file.read = not_parsed();
                return Ok(());
            }
        };
        let validator = self
            .validators
            .get(&schema_key(id.schema()))
            .ok_or(SettingsError::Schema)?;
        let cx = ReadContext {
            registry: &self.registry,
            permits: &convert::file_permits,
            validator,
        };
        file.read = read(&root, &file.text, id.kind(), &cx);
        file.diagnostics.clone_from(&file.read.diagnostics);
        if further.is_some() || file.read.unread.file {
            // What the other documents hold is not read, and a text whose
            // top level is no table holds nothing.
            let kept = not_parsed();
            if kept.unread.file {
                file.read.unread.file = true;
            } else {
                file.read = kept;
            }
        }
        if let Some(e) = further {
            file.diagnostics
                .push(file_diagnostic(&file.text, e.range, "syntax", &e.message));
        }
        // A condition block whose names the core does not know, or that asks
        // for two systems, never applies; the file says so.
        for (section, paths) in &file.read.block_paths {
            let Some(names) = &section.condition else {
                continue;
            };
            let why = match convert::conditions(names) {
                None => Some(("unknown-key", "names a condition Kyubi does not know")),
                Some(set) => core::block_never_holds(set).then_some((
                    "never-holds",
                    "asks for two systems at once, so it never holds; write one block for each",
                )),
            };
            if let Some((code, why)) = why {
                let range = file
                    .read
                    .occurrences
                    .iter()
                    .find(|((s, _), _)| s == section)
                    .and_then(|(_, o)| o.first())
                    .map_or(0..0, |o| o.key_span.clone());
                let written = paths
                    .first()
                    .and_then(|p| p.last())
                    .cloned()
                    .unwrap_or_default();
                file.diagnostics.push(Diagnostic {
                    start: line_col(&file.text, range.start),
                    range,
                    severity: Severity::Warning,
                    code,
                    key: None,
                    message: format!("`{written}` {why}"),
                });
            }
        }
        file.diagnostics
            .sort_by_key(|d| (d.range.start, d.range.end));
        Ok(())
    }

    /// The registry.
    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// Every scope file the store read.
    pub fn files(&self) -> impl Iterator<Item = &ScopeFile> {
        self.files.values()
    }

    /// The scope files that could not be read, or not whole, and the profile
    /// files whose base is lost: those for which the safest values stand in
    /// somewhere (D147).
    pub fn unread_files(&self) -> impl Iterator<Item = &FileId> {
        self.files
            .values()
            .chain(self.rooms.values())
            .filter(|f| f.base_lost || !f.read.unread.is_empty())
            .map(|f| &f.id)
    }

    /// One scope file.
    pub fn file(&self, id: &FileId) -> Option<&ScopeFile> {
        self.files.get(id)
    }

    /// Records an account from the account registry: the profile it belongs
    /// to and its network policy; and reads its own settings, which count as
    /// unread until [`Settings::open_accounts`].
    pub fn set_account(&mut self, account: &str, info: AccountInfo) {
        self.accounts.insert(account.to_owned(), info);
        if self.read_account(account).is_err() {
            let mut file = ScopeFile::empty(FileId::Account(account.to_owned()));
            file.read.unread.file = true;
            self.files.insert(file.id.clone(), file);
        }
    }

    /// Forgets an account the registry no longer holds, the inverse of
    /// [`Settings::set_account`]: its profile and network policy and what was
    /// read of its settings. Its context then resolves nothing
    /// ([`SettingsError::UnknownAccount`]).
    pub fn forget_account(&mut self, account: &str) {
        self.accounts.remove(account);
        self.rooms.remove(account);
        self.lost.remove(account);
        self.files.remove(&FileId::Account(account.to_owned()));
    }

    /// The accounts recorded from the account registry, by their `acct-id`,
    /// in its order.
    pub fn accounts(&self) -> impl Iterator<Item = (&str, &AccountInfo)> {
        self.accounts
            .iter()
            .map(|(acct, info)| (acct.as_str(), info))
    }

    /// The names of the profiles there are (D241): `default`, every profile
    /// an account belongs to, and every profile with a settings directory;
    /// `default` first, the others by name.
    pub fn profiles(&self) -> Vec<String> {
        let mut names: BTreeSet<&str> = self
            .accounts
            .values()
            .map(|info| info.profile.as_str())
            .collect();
        names.extend(self.files.keys().filter_map(|id| match id {
            FileId::Profile(name) => Some(name.as_str()),
            _ => None,
        }));
        names.remove(core::DEFAULT_PROFILE);
        std::iter::once(core::DEFAULT_PROFILE)
            .chain(names)
            .map(str::to_owned)
            .collect()
    }

    /// The name of everything in the profiles' settings directory, whatever
    /// it is and whether or not a profile may have it: a new profile takes
    /// none of them. Nothing when the directory cannot be listed, as where
    /// there is none.
    pub fn profile_entries(&self) -> Vec<String> {
        std::fs::read_dir(self.options.config.join("profiles"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect()
    }

    /// What profile `name`'s own file calls it (`general.profile.label`, D241), if it
    /// says. What another profile's file or the application's says is not its
    /// name, so nothing is inherited.
    pub fn profile_label(&self, name: &str) -> Option<&str> {
        let read = &self.files.get(&FileId::Profile(name.to_owned()))?.read;
        read.sections
            .get(&self.edit_section(&[read], &Table::Top, "general.profile.label"))?
            .get("general.profile.label")?
            .as_str()
            .map(str::trim)
            .filter(|label| !label.is_empty())
    }

    /// The section of `table` that an edit of `key` goes to, given what was
    /// read of the files that hold the table (D530; SR-27): the block for this
    /// system if one of them sets the key there, readable or not, and else the
    /// plain values.
    pub(crate) fn edit_section(&self, read: &[&ReadFile], table: &Table, key: &str) -> Section {
        let blocks: Vec<core::CondSet> = read
            .iter()
            .flat_map(|read| {
                // An account's values beside its text have no occurrence.
                let beside = read
                    .sections
                    .iter()
                    .filter(|(_, set)| set.contains_key(key));
                let written = read.occurrences.keys().chain(&read.unread.keys);
                written
                    .filter(|(_, set)| *set == key)
                    .map(|(section, _)| section)
                    .chain(beside.map(|(section, _)| section))
            })
            .filter(|section| section.table == *table)
            .filter_map(|section| convert::conditions(section.condition.as_deref()?))
            .collect();
        Section {
            table: table.clone(),
            condition: core::edit_block(&blocks, self.system).map(|set| {
                convert::condition_names(set)
                    .into_iter()
                    .map(str::to_owned)
                    .collect()
            }),
        }
    }

    /// The section at the top level of the file `id` that an edit of `key`
    /// goes to: where the file sets the key for this system, if it does.
    pub fn own_section(&self, id: &FileId, key: &str) -> Section {
        self.files.get(id).map_or_else(Section::top, |file| {
            self.edit_section(&[&file.read], &Table::Top, key)
        })
    }

    /// Whether the values of a section with `conditions` are its table's own
    /// on this system: the plain ones, or those of the block for the system.
    pub(crate) fn is_own<T: AsRef<str>>(&self, conditions: &[T]) -> bool {
        match conditions {
            [] => true,
            [one] => one
                .as_ref()
                .strip_prefix(convert::SYSTEM_CONDITION)
                .is_some_and(|name| convert::system(name) == Some(self.system)),
            _ => false,
        }
    }

    /// Every file section that sets `key`: the "also set in" line.
    pub fn occurrences(&self, key: &str) -> Vec<(FileId, Section)> {
        let mut out = Vec::new();
        for file in self.files.values().chain(self.rooms.values()) {
            for (section, values) in &file.read.sections {
                if values.contains_key(key) {
                    out.push((file.id.clone(), section.clone()));
                }
            }
        }
        out
    }

    fn meta_of(&self, key: &str) -> Result<&'static SettingMeta, SettingsError> {
        self.registry.get(key).ok_or(SettingsError::UnknownKey)
    }

    /// Checks a value against the setting's schema as the application file
    /// would hold it: the bounds a type's `serde` form does not check, such
    /// as a string's length.
    pub(crate) fn fits_schema(
        &self,
        meta: &SettingMeta,
        value: &Value,
    ) -> Result<(), SettingsError> {
        let validator = self
            .validator(SchemaFile::Application)
            .ok_or(SettingsError::Schema)?;
        let mut instance = serde_json::Map::new();
        instance.insert(meta.key.to_owned(), value.clone());
        if validator.is_valid(&Value::Object(instance)) {
            Ok(())
        } else {
            Err(SettingsError::Invalid)
        }
    }

    /// Sets a session toggle, which lasts until kyubi exits.
    ///
    /// # Errors
    ///
    /// The key is unknown, the value has the wrong type, or the setting may
    /// not be set from the session (no `session` flag, or `restricted`).
    pub fn set_session(&mut self, key: &str, value: Value) -> Result<(), SettingsError> {
        let meta = self.meta_of(key)?;
        admit(meta, &value, &session_key(core::Source::Session))?;
        self.fits_schema(meta, &value)?;
        self.session.insert(meta.key, value);
        Ok(())
    }

    /// Ends a session toggle.
    pub fn clear_session(&mut self, key: &str) {
        self.session.retain(|k, _| *k != key);
    }

    /// The session toggle set for `key`, if one is.
    #[must_use]
    pub fn session_toggle(&self, key: &str) -> Option<&Value> {
        self.session.get(key)
    }

    /// Sets a value from the command line (`kyubi --set key=value`) for this
    /// run (SR-22). It is never written to a file.
    ///
    /// # Errors
    ///
    /// The key is unknown, the value has the wrong type, or the setting is
    /// `restricted`.
    pub fn set_command_line(&mut self, key: &str, value: Value) -> Result<(), SettingsError> {
        let meta = self.meta_of(key)?;
        admit(meta, &value, &session_key(core::Source::CommandLine))?;
        self.fits_schema(meta, &value)?;
        self.command_line.insert(meta.key, value);
        Ok(())
    }

    /// Takes what the theme of `profile` gives: each value stands in the
    /// place of its setting's default there, so whatever a file, the session
    /// or a policy says wins over it. Only what [`Given`] lists counts, and
    /// only where the setting takes the value (D886).
    pub fn set_theme_values(&mut self, profile: &str, mut values: BTreeMap<&'static str, Value>) {
        values.retain(|key, value| {
            Given::ALL.iter().any(|given| given.key == *key)
                && self
                    .registry
                    .get(key)
                    .is_some_and(|meta| (meta.check)(value.clone()).is_ok())
        });
        self.themed.insert(profile.to_owned(), values);
    }

    /// Whether `values` is what the theme of `profile` gives already.
    #[must_use]
    pub fn has_theme_values(&self, profile: &str, values: &BTreeMap<&'static str, Value>) -> bool {
        self.themed
            .get(profile)
            .map_or(values.is_empty(), |now| now == values)
    }

    /// The files that may hold `table` of `id`, in the order they apply. A
    /// room's or space's table may stand in the account's settings file, as
    /// before D146, and in its sealed room settings.
    fn holders(&self, id: &FileId, table: &Table) -> Vec<&ScopeFile> {
        let sealed = match (id, table) {
            (FileId::Account(account), Table::Room(_) | Table::Space(_)) => self.rooms.get(account),
            _ => None,
        };
        self.files.get(id).into_iter().chain(sealed).collect()
    }

    /// The layers of one file table, as the core's layers beside the
    /// store's record of them. Of two files that hold the table, the later
    /// one's values are set over the earlier one's, as an edit of it would
    /// be. Where one of the two lost the whole table, the other says nothing
    /// certain: a condition block nobody knows of might have applied after
    /// its values. So every section then holds the safest values (D147).
    fn table_layers(
        &self,
        id: &FileId,
        table: &Table,
        place: core::LayerKey,
        origin: &Origin,
        out: &mut Vec<(core::Layer, Built)>,
    ) -> Result<(), SettingsError> {
        let files = self.holders(id, table);
        let table_id = match table {
            Table::Top => None,
            Table::Room(id) | Table::Space(id) => Some(id.as_bytes().to_vec()),
        };
        let pin = pinned(&files, table);
        let mut plain_seen = false;
        let nothing = BTreeMap::new();
        let mut sections = BTreeSet::new();
        for file in &files {
            sections.extend(file.read.unread.sections_of(table));
            sections.extend(
                file.read
                    .sections
                    .keys()
                    .filter(|s| s.table == *table)
                    .cloned(),
            );
        }
        let plain = Section {
            table: table.clone(),
            condition: None,
        };
        let one_lost = files.len() > 1 && files.iter().any(|f| f.read.unread.whole(&plain));
        for section in &sections {
            let condition = match &section.condition {
                None => None,
                Some(names) => match convert::conditions(names) {
                    Some(set) => Some(set),
                    None => continue,
                },
            };
            let key = core::LayerKey { condition, ..place };
            let mut layer = Values::default();
            for file in &files {
                let values = file.read.sections.get(section).unwrap_or(&nothing);
                for (name, value) in values {
                    layer.read(self.meta_of(name)?, value)?;
                }
                if file.read.unread.whole(section) {
                    for meta in self.registry.settings() {
                        layer.lose(meta, &key)?;
                    }
                }
                for name in file.read.unread.keys_of(section) {
                    layer.lose(self.meta_of(name)?, &key)?;
                }
            }
            if one_lost {
                for meta in self.registry.settings() {
                    layer.lose(meta, &key)?;
                }
            }
            plain_seen |= condition.is_none();
            out.push((
                core::Layer {
                    key,
                    table: table_id.clone(),
                    settings_parent: if condition.is_none() {
                        pin.map(|p| p.as_bytes().to_vec())
                    } else {
                        None
                    },
                    entries: layer.entries.into_iter().collect(),
                },
                Built {
                    key,
                    origin: origin.clone(),
                    values: layer.values,
                    unread: layer.unread,
                    lost: layer.lost,
                },
            ));
        }
        // A table that only pins its parent still brings its pin.
        if !plain_seen && let Some(pin) = pin {
            let key = core::LayerKey {
                condition: None,
                ..place
            };
            out.push((
                core::Layer {
                    key,
                    table: table_id,
                    settings_parent: Some(pin.as_bytes().to_vec()),
                    entries: Vec::new(),
                },
                Built {
                    key,
                    origin: origin.clone(),
                    values: BTreeMap::new(),
                    unread: BTreeSet::new(),
                    lost: BTreeSet::new(),
                },
            ));
        }
        Ok(())
    }

    /// A layer of values held in memory.
    fn memory_layer(
        &self,
        values: &BTreeMap<&'static str, Value>,
        key: core::LayerKey,
        origin: Origin,
        out: &mut Vec<(core::Layer, Built)>,
    ) -> Result<(), SettingsError> {
        if values.is_empty() {
            return Ok(());
        }
        let mut entries = Vec::new();
        for (k, v) in values {
            entries.push(((*k).to_owned(), convert::to_core(self.meta_of(k)?, v)?));
        }
        out.push((
            core::Layer {
                key,
                table: None,
                settings_parent: None,
                entries,
            },
            Built {
                key,
                origin,
                values: values
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), v.clone()))
                    .collect(),
                unread: BTreeSet::new(),
                lost: BTreeSet::new(),
            },
        ));
        Ok(())
    }

    /// The layer of a base profile that an `extends` chain lost, below the
    /// chain's root (SR-24).
    fn lost_base(&self, out: &mut Vec<(core::Layer, Built)>) -> Result<(), SettingsError> {
        let key = layer_at(core::Scope::Profile, 0, core::Source::File);
        let mut layer = Values::default();
        for meta in self.registry.settings() {
            layer.lose(meta, &key)?;
        }
        out.push((
            core::Layer {
                key,
                table: None,
                settings_parent: None,
                entries: layer.entries.into_iter().collect(),
            },
            Built {
                key,
                origin: Origin::LostBase,
                values: layer.values,
                unread: layer.unread,
                lost: layer.lost,
            },
        ));
        Ok(())
    }

    /// The account's space facts with the pins of its file filled in, each
    /// from the table whose layers the context uses: the context's own room
    /// from its `rooms` table (its own space, for a space context, from
    /// `spaces`), and every space above it from its `spaces` table.
    fn pinned_graph(
        &self,
        account: &str,
        graph: &core::SpaceGraph,
        start: &str,
        kind: core::StartKind,
    ) -> core::SpaceGraph {
        let file = FileId::Account(account.to_owned());
        let pin = |id: &[u8]| -> Option<Vec<u8>> {
            let id = std::str::from_utf8(id).ok()?.to_owned();
            let table = if id == start && kind == core::StartKind::Room {
                Table::Room(id)
            } else {
                Table::Space(id)
            };
            pinned(&self.holders(&file, &table), &table).map(|p| p.as_bytes().to_vec())
        };
        core::SpaceGraph {
            rooms: graph
                .rooms
                .iter()
                .map(|r| pinned_facts(r, pin(&r.id)))
                .collect(),
        }
    }

    /// Each profile's name and base, as its file gives them. One whose
    /// `extends` could not be read has no base here ([`Self::base_lost`]).
    fn profile_decls(&self) -> Vec<core::ProfileDecl> {
        let mut decls: Vec<core::ProfileDecl> = self
            .files
            .values()
            .filter_map(|f| match &f.id {
                FileId::Profile(name) => Some(core::ProfileDecl {
                    name: name.clone(),
                    extends: f.read.extends.clone(),
                }),
                _ => None,
            })
            .collect();
        if !decls.iter().any(|d| d.name == core::DEFAULT_PROFILE) {
            decls.push(core::ProfileDecl {
                name: core::DEFAULT_PROFILE.to_owned(),
                extends: None,
            });
        }
        decls
    }

    /// The profile chain of `active`, root first (SR-16): the core computes
    /// it from each profile file's `extends`.
    pub fn profile_chain(&self, active: &str) -> Vec<String> {
        core::profile_chain(&self.profile_decls(), active)
    }

    /// Whether the profile chain of `active` lost a base: its root's
    /// `extends` could not be read, or names a profile the chain does not
    /// reach (SR-24).
    fn base_lost(&self, active: &str) -> bool {
        let unread: Vec<String> = self
            .files
            .values()
            .filter(|f| f.read.unread.extends)
            .filter_map(|f| match &f.id {
                FileId::Profile(name) => Some(name.clone()),
                _ => None,
            })
            .collect();
        core::base_unread(&self.profile_decls(), active, &unread)
    }

    /// The layer stack of a context, ready to resolve any key.
    ///
    /// # Errors
    ///
    /// The account is unknown, a value does not convert, or the core
    /// refuses the layers.
    pub fn stack(&self, cx: &Context<'_>) -> Result<ContextStack<'_>, SettingsError> {
        let mut layers: Vec<(core::Layer, Built)> = Vec::new();
        let file = core::Source::File;
        self.table_layers(
            &FileId::Application,
            &Table::Top,
            layer_at(core::Scope::Application, 0, file),
            &Origin::Application,
            &mut layers,
        )?;
        let (profile, account) = match cx {
            Context::Window { profile } => ((*profile).to_owned(), None),
            Context::Account { account, place } => {
                let info = self
                    .accounts
                    .get(*account)
                    .ok_or(SettingsError::UnknownAccount)?;
                (info.profile.clone(), Some((*account, info, *place)))
            }
        };
        // A lost base takes the chain's first place, and moves the rest up.
        let first = usize::from(self.base_lost(&profile));
        if first > 0 {
            self.lost_base(&mut layers)?;
        }
        for (depth, name) in (first..).zip(self.profile_chain(&profile)) {
            let depth = u8::try_from(depth).map_err(|_error| ConvertError::Unrepresentable)?;
            let origin = Origin::Profile(name.clone());
            self.table_layers(
                &FileId::Profile(name),
                &Table::Top,
                layer_at(core::Scope::Profile, depth, file),
                &origin,
                &mut layers,
            )?;
        }
        let mut facts = core::Facts {
            os: self.system,
            ..no_room_facts()
        };
        let mut chain = core::SpaceChain::none();
        let mut network = None;
        if let Some((account, info, place)) = account {
            network = Some(info.network);
            let id = FileId::Account(account.to_owned());
            self.table_layers(
                &id,
                &Table::Top,
                layer_at(core::Scope::Account, 0, file),
                &Origin::Account(account.to_owned()),
                &mut layers,
            )?;
            let (start, kind, room_facts, graph) = match place {
                Place::Account => (None, core::StartKind::Room, None, None),
                Place::Room { id, facts, graph } => {
                    (Some(id), core::StartKind::Room, Some(facts), Some(graph))
                }
                Place::Space { id, facts, graph } => {
                    (Some(id), core::StartKind::Space, Some(facts), Some(graph))
                }
            };
            if let (Some(start), Some(graph)) = (start, graph) {
                chain = core::space_chain(
                    &self.pinned_graph(account, graph, start, kind),
                    start.as_bytes(),
                    kind,
                );
                for depth in 0..chain.len() {
                    let Some(space) = chain.space(depth).and_then(|s| std::str::from_utf8(s).ok())
                    else {
                        continue;
                    };
                    let depth =
                        u8::try_from(depth).map_err(|_error| ConvertError::Unrepresentable)?;
                    self.table_layers(
                        &id,
                        &Table::Space(space.to_owned()),
                        layer_at(core::Scope::Space, depth, file),
                        &Origin::Space(space.to_owned()),
                        &mut layers,
                    )?;
                }
                if kind == core::StartKind::Room {
                    self.table_layers(
                        &id,
                        &Table::Room(start.to_owned()),
                        layer_at(core::Scope::Room, 0, file),
                        &Origin::Room(start.to_owned()),
                        &mut layers,
                    )?;
                }
            }
            // The system is the store's to say, whoever gathered the facts of
            // the room.
            if let Some(f) = room_facts {
                facts = core::Facts {
                    os: self.system,
                    ..f
                };
            }
        }
        self.memory_layer(
            &self.command_line,
            session_key(core::Source::CommandLine),
            Origin::CommandLine,
            &mut layers,
        )?;
        self.memory_layer(
            &self.session,
            session_key(core::Source::Session),
            Origin::Session,
            &mut layers,
        )?;
        self.table_layers(
            &FileId::UserPolicy,
            &Table::Top,
            layer_at(core::Scope::Policy, 0, file),
            &Origin::UserPolicy,
            &mut layers,
        )?;
        self.table_layers(
            &FileId::MachinePolicy,
            &Table::Top,
            layer_at(core::Scope::Policy, 0, core::Source::MachinePolicy),
            &Origin::MachinePolicy,
            &mut layers,
        )?;
        // The derived policy values read `network.tor.detect_environment`
        // resolved without them, which no rule sets (configuration.md).
        let detect = {
            let without = self.build(&layers, &chain, facts)?;
            match without.get(DETECT_ENVIRONMENT) {
                Ok(r) => r.value.as_bool().unwrap_or(true),
                Err(SettingsError::UnknownKey) => true,
                Err(e) => return Err(e),
            }
        };
        let derived = core::derived_policy(self.options.env, detect, network);
        let mut values = BTreeMap::new();
        for (k, v) in &derived.entries {
            if let Some(meta) = self.registry.get(k) {
                values.insert(k.clone(), convert::from_core(meta, v)?);
            }
        }
        let key = derived.key;
        layers.push((
            derived,
            Built {
                key,
                origin: Origin::Derived,
                values,
                unread: BTreeSet::new(),
                lost: BTreeSet::new(),
            },
        ));
        let mut stack = self.build(&layers, &chain, facts)?;
        stack.themed = self.themed.get(&profile);
        Ok(stack)
    }

    fn build(
        &self,
        layers: &[(core::Layer, Built)],
        chain: &core::SpaceChain,
        facts: core::Facts,
    ) -> Result<ContextStack<'_>, SettingsError> {
        let core_layers: Vec<core::Layer> = layers.iter().map(|(l, _)| l.duplicate()).collect();
        let stack = core::LayerStack::new(core_layers, chain)
            .map_err(|e| SettingsError::Stack(e.into()))?;
        Ok(ContextStack {
            settings: self,
            stack,
            facts,
            built: layers.iter().map(|(_, b)| b.clone()).collect(),
            themed: None,
        })
    }
}

/// The values of one layer while the store builds it: each key once, as the
/// core takes it and as the store shows it.
#[derive(Default)]
struct Values {
    entries: BTreeMap<String, core::Value>,
    values: BTreeMap<String, Value>,
    unread: BTreeSet<String>,
    lost: BTreeSet<String>,
}

impl Values {
    /// Adds a value that was read, in the place of one an earlier file holds
    /// or lost.
    fn read(&mut self, meta: &SettingMeta, value: &Value) -> Result<(), ConvertError> {
        self.entries
            .insert(meta.key.to_owned(), convert::to_core(meta, value)?);
        self.values.insert(meta.key.to_owned(), value.clone());
        self.unread.remove(meta.key);
        self.lost.remove(meta.key);
        Ok(())
    }

    /// Puts what the core names in the place of a value the layer at `key`
    /// lost, instead of any value read beside it (SR-23). A setting for
    /// which it names none keeps what was read.
    fn lose(&mut self, meta: &SettingMeta, key: &core::LayerKey) -> Result<(), ConvertError> {
        let Some(value) = core::unread_value(&convert::meta(meta)?, key) else {
            // A layer that may not set it had nothing to lose.
            if !matches!(
                convert::permit(&convert::meta(meta)?, key),
                SlotPermit::Never(_)
            ) {
                self.lost.insert(meta.key.to_owned());
            }
            return Ok(());
        };
        self.values
            .insert(meta.key.to_owned(), convert::from_core(meta, &value)?);
        self.entries.insert(meta.key.to_owned(), value);
        self.unread.insert(meta.key.to_owned());
        Ok(())
    }
}

/// Checks a value against its setting's type and the core's `permits`
/// for a layer.
fn admit(meta: &SettingMeta, value: &Value, key: &core::LayerKey) -> Result<(), SettingsError> {
    (meta.check)(value.clone())?;
    let core_meta = convert::meta(meta)?;
    match convert::permit(&core_meta, key) {
        SlotPermit::Any => Ok(()),
        SlotPermit::EmptyOnly if convert::to_core(meta, value)?.is_empty_set() => Ok(()),
        SlotPermit::EmptyOnly => Err(SettingsError::NotPermitted(Refusal::NonEmptyScope)),
        SlotPermit::Never(reason) => Err(SettingsError::NotPermitted(reason)),
    }
}

// `Debug` by hand: file text, room IDs and setting values stay out of
// panics and logs (AGENTS.md, no identifiers where they do not belong).

impl std::fmt::Debug for ScopeFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScopeFile")
            .field("id", &self.id)
            .field("format", &self.format)
            .field("bytes", &self.text.len())
            .field("diagnostics", &self.diagnostics.len())
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Place<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Account => "Account",
            Self::Room { .. } => "Room(..)",
            Self::Space { .. } => "Space(..)",
        })
    }
}

impl std::fmt::Debug for Origin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Application => f.write_str("Application"),
            Self::Profile(name) => write!(f, "Profile({name:?})"),
            Self::Account(acct) => write!(f, "Account({acct:?})"),
            Self::Space(_) => f.write_str("Space(..)"),
            Self::Room(_) => f.write_str("Room(..)"),
            Self::Session => f.write_str("Session"),
            Self::CommandLine => f.write_str("CommandLine"),
            Self::UserPolicy => f.write_str("UserPolicy"),
            Self::MachinePolicy => f.write_str("MachinePolicy"),
            Self::Derived => f.write_str("Derived"),
            Self::LostBase => f.write_str("LostBase"),
        }
    }
}

impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settings")
            .field("files", &self.files.len())
            .field("accounts", &self.accounts.len())
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for ContextStack<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContextStack")
            .field("layers", &self.built.len())
            .finish_non_exhaustive()
    }
}

/// The key of a file table's plain layer.
fn layer_at(scope: core::Scope, depth: u8, source: core::Source) -> core::LayerKey {
    core::LayerKey {
        scope,
        depth,
        condition: None,
        source,
    }
}

/// A room's facts with the space its table pins.
fn pinned_facts(room: &core::RoomFacts, pin: Option<Vec<u8>>) -> core::RoomFacts {
    core::RoomFacts {
        id: room.id.clone(),
        joined_space: room.joined_space,
        children: room.children.clone(),
        child_level: room.child_level,
        parents: room
            .parents
            .iter()
            .map(|p| core::ParentEvent {
                parent: p.parent.clone(),
                canonical: p.canonical,
                sender_level: p.sender_level,
            })
            .collect(),
        settings_parent: pin,
    }
}

/// The key of a session-scope layer from `source`.
fn session_key(source: core::Source) -> core::LayerKey {
    core::LayerKey {
        scope: core::Scope::Session,
        depth: 0,
        condition: None,
        source,
    }
}

/// The layers of one context, ordered and with their trust derived by the
/// core.
pub struct ContextStack<'s> {
    settings: &'s Settings,
    stack: core::LayerStack,
    facts: core::Facts,
    built: Vec<Built>,
    /// What the profile's theme gives in the place of a default.
    themed: Option<&'s BTreeMap<&'static str, Value>>,
}

impl Settings {
    /// The effective values of `keys` for one room of `account`, in `keys`
    /// order: the lookup the account actor asks for a room it holds
    /// (D54). `None` for a key that does not resolve: an unknown account
    /// or key, a value that does not convert, or an account whose sealed room
    /// settings were not given yet ([`Settings::set_rooms`]). The caller
    /// decides what an unresolved value means; a module flag counts as off.
    #[must_use]
    pub fn room_values(
        &self,
        account: &str,
        room: &str,
        facts: core::Facts,
        graph: &core::SpaceGraph,
        keys: &[String],
    ) -> Vec<Option<Value>> {
        if !self.rooms.contains_key(account) {
            return vec![None; keys.len()];
        }
        let place = Place::Room {
            id: room,
            facts,
            graph,
        };
        self.values_at(account, place, keys)
    }

    /// What `key` is in each of `spaces`, spaces of `account` with their
    /// facts, in their order: the space's own value, whether sealed or in a
    /// plain table of the account's file, and the value that applies there.
    /// A value taken from a space above it is not its own. Neither for a
    /// space without an own value, which costs no resolution, and none where
    /// [`Settings::room_values`] resolves nothing.
    #[must_use]
    pub fn in_spaces(
        &self,
        account: &str,
        spaces: &[(&str, core::Facts)],
        graph: &core::SpaceGraph,
        key: &str,
    ) -> Vec<(Option<Value>, Option<Value>)> {
        let set = if self.rooms.contains_key(account) {
            self.occurrences(key)
        } else {
            Vec::new()
        };
        let own_in = |space: &str| {
            set.iter().any(|(file, section)| {
                matches!(file, FileId::Account(a) | FileId::Rooms(a) if a == account)
                    && self.is_own(section.condition.as_deref().unwrap_or_default())
                    && matches!(&section.table, Table::Space(id) if id == space)
            })
        };
        spaces
            .iter()
            .map(|(space, facts)| {
                if own_in(space) {
                    self.in_space(account, space, *facts, graph, key)
                } else {
                    (None, None)
                }
            })
            .collect()
    }

    /// What the table of `space`, a space of `account`, holds for `key`
    /// beside a plain value, sealed or in the account's file: each value
    /// under a condition, whether or not it holds, and `None` for each part
    /// where one may have stood that could not be read. For a reader who may
    /// not miss a value ([`Self::in_spaces`] tells of plain ones that apply).
    #[must_use]
    pub fn beside_in_space(&self, account: &str, space: &str, key: &str) -> Vec<Option<Value>> {
        let table = Table::Space(space.to_owned());
        let plain = self.files.get(&FileId::Account(account.to_owned()));
        let mut found = Vec::new();
        for file in [self.rooms.get(account), plain].into_iter().flatten() {
            let of_space = |section: &&Section| section.table == table;
            let sections = file.read.sections.iter();
            found.extend(
                sections
                    .filter(|(section, _)| of_space(section) && section.condition.is_some())
                    .filter_map(|(_, values)| Some(Some(values.get(key)?.clone()))),
            );
            let unread = &file.read.unread;
            let lost = unread.file
                || unread.spaces
                || unread.tables.contains(&table)
                || unread.blocks.iter().any(|block| of_space(&block))
                || unread.keys.iter().any(|(s, k)| of_space(&s) && *k == key);
            found.extend(lost.then_some(None));
        }
        found
    }

    /// One space of [`Self::in_spaces`].
    fn in_space(
        &self,
        account: &str,
        space: &str,
        facts: core::Facts,
        graph: &core::SpaceGraph,
        key: &str,
    ) -> (Option<Value>, Option<Value>) {
        let place = Place::Space {
            id: space,
            facts,
            graph,
        };
        let Ok(found) = self
            .stack(&Context::Account { account, place })
            .and_then(|stack| stack.inspect(key))
        else {
            return (None, None);
        };
        // The narrowest is applied last.
        let own = found
            .layers
            .into_iter()
            .rev()
            .filter(|l| !l.unread && self.is_own(&l.conditions))
            .find(|l| matches!(&l.origin, Origin::Space(id) if id == space))
            .and_then(|l| l.value);
        (own, Some(found.value))
    }

    /// What `key` is in each of `rooms`, rooms of `account` with their facts,
    /// in their order, and whether the room sets it itself. `graph` holds
    /// the rooms and the account's spaces. `None` for a room where
    /// [`Settings::room_values`] resolves nothing, or not for sure
    /// ([`Self::account_values`]).
    ///
    /// Most rooms set nothing. Where no space and no condition sets anything
    /// either they all have the account's value, and else those of the same
    /// spaces and facts have one value (`Kin`), so each is resolved once.
    #[must_use]
    pub fn in_rooms(
        &self,
        account: &str,
        rooms: &[(&str, core::Facts)],
        graph: &core::SpaceGraph,
        key: &str,
    ) -> Vec<Option<InRoom>> {
        let Some(sealed) = self.rooms.get(account) else {
            return vec![None; rooms.len()];
        };
        let whole = |file: Option<&ScopeFile>| file.is_none_or(|f| f.read.unread.is_empty());
        let plain = self.files.get(&FileId::Account(account.to_owned()));
        let of_account = |file: &FileId| match file {
            FileId::Account(a) | FileId::Rooms(a) => a == account,
            _ => true,
        };
        let set: Vec<Section> = self
            .occurrences(key)
            .into_iter()
            .filter(|(file, _)| of_account(file))
            .map(|(_, section)| section)
            .collect();
        // A condition may hold in one room and not in the next, a space's
        // value reaches the rooms in it, and what was lost may be either.
        let alike = whole(Some(sealed))
            && whole(plain)
            && set
                .iter()
                .all(|s| s.condition.is_none() && !matches!(s.table, Table::Space(_)));
        let shared = alike
            .then(|| self.resolved_in(account, Place::Account, key))
            .flatten()
            .map(|shared| InRoom {
                certain: true,
                ..shared
            });
        let unconditional = whole(Some(sealed))
            && whole(plain)
            && set.iter().all(|section| section.condition.is_none());
        let spaces: Vec<&core::RoomFacts> = graph
            .rooms
            .iter()
            .filter(|room| room.joined_space)
            .collect();
        let mut of_kin: Vec<(Kin<'_>, Option<InRoom>)> = Vec::new();
        let named = |id: &str| {
            let sets = |s: &Section| matches!(&s.table, Table::Room(room) if room == id);
            // One whose place among the spaces, or whose value, may be its own.
            let table = Table::Room(id.to_owned());
            let pinned = [Some(sealed), plain]
                .into_iter()
                .flatten()
                .any(|file| file.read.settings_parents.contains_key(&table));
            pinned || !whole(Some(sealed)) || !whole(plain) || set.iter().any(sets)
        };
        rooms
            .iter()
            .map(|(id, facts)| {
                let own_name = named(id);
                if let Some(shared) = &shared
                    && !own_name
                {
                    return Some(shared.clone());
                }
                let own = graph
                    .rooms
                    .iter()
                    .find(|room| !room.joined_space && room.id == id.as_bytes());
                let kin = own.filter(|_| !own_name).map(|own| Kin {
                    facts: *facts,
                    own,
                    above: spaces
                        .iter()
                        .enumerate()
                        .filter(|(_, space)| space.children.contains(&own.id))
                        .map(|(at, _)| at)
                        .collect(),
                });
                let known = kin
                    .as_ref()
                    .and_then(|kin| of_kin.iter().find(|(other, _)| other.is(kin)));
                if let Some((_, value)) = known {
                    return value.clone();
                }
                // The chain is found among the room and the spaces.
                let graph = core::SpaceGraph {
                    rooms: own
                        .into_iter()
                        .chain(spaces.iter().copied())
                        .map(|r| pinned_facts(r, None))
                        .collect(),
                };
                let place = Place::Room {
                    id,
                    facts: *facts,
                    graph: &graph,
                };
                let value = self.resolved_in(account, place, key).map(|found| InRoom {
                    certain: alike || (unconditional && (found.own || found.locked)),
                    ..found
                });
                of_kin.extend(kin.map(|kin| (kin, value.clone())));
                value
            })
            .collect()
    }

    /// What `key` is at one place, and whether the room there sets it.
    fn resolved_in(&self, account: &str, place: Place<'_>, key: &str) -> Option<InRoom> {
        let stack = self.stack(&Context::Account { account, place }).ok()?;
        if stack.is_guessed(key) {
            return None;
        }
        let found = stack.inspect(key).ok()?;
        let own = found
            .layers
            .iter()
            .any(|layer| layer.role == Role::Winner && matches!(layer.origin, Origin::Room(_)));
        Some(InRoom {
            value: found.value,
            own,
            locked: found.locked,
            certain: false,
        })
    }

    /// The effective values of `keys` for one space of `account`, in `keys`
    /// order, as [`Self::room_values`] gives a room's. The space's own
    /// `spaces` table applies; its `rooms` table, which holds what it takes
    /// as a room, does not. Both may be sealed, so nothing resolves before
    /// the sealed settings are given.
    #[must_use]
    pub fn space_values(
        &self,
        account: &str,
        space: &str,
        facts: core::Facts,
        graph: &core::SpaceGraph,
        keys: &[String],
    ) -> Vec<Option<Value>> {
        if !self.rooms.contains_key(account) {
            return vec![None; keys.len()];
        }
        let place = Place::Space {
            id: space,
            facts,
            graph,
        };
        self.values_at(account, place, keys)
    }

    /// The effective values of `keys` for `account` outside any room, in
    /// `keys` order, as [`Self::room_values`] gives a room's. `None` for a
    /// setting that has something deleted and that a file may have set which
    /// could not be read.
    #[must_use]
    pub fn account_values(&self, account: &str, keys: &[String]) -> Vec<Option<Value>> {
        self.values_at(account, Place::Account, keys)
    }

    fn values_at(&self, account: &str, place: Place<'_>, keys: &[String]) -> Vec<Option<Value>> {
        let stack = self.stack(&Context::Account { account, place });
        keys.iter()
            .map(|key| {
                stack
                    .as_ref()
                    .ok()
                    .filter(|s| !s.is_guessed(key))
                    .and_then(|s| s.get(key).ok())
                    .map(|r| r.value)
            })
            .collect()
    }
}

impl ContextStack<'_> {
    /// A setting as the core folds it, from the theme's value where the
    /// theme gives one and else from its default (D886).
    fn folded(&self, meta: &SettingMeta) -> Result<core::SettingMeta, SettingsError> {
        let mut core_meta = convert::meta(meta)?;
        if let Some(value) = self.themed.and_then(|t| t.get(meta.key)) {
            core_meta.default = convert::to_core(meta, value)?;
        }
        Ok(core_meta)
    }

    /// Whether the theme gives the default of `key` here (D886).
    pub fn is_themed(&self, key: &str) -> bool {
        self.themed.is_some_and(|t| t.contains_key(key))
    }

    /// The effective value of a setting in this context (SR-1 to SR-22).
    ///
    /// # Errors
    ///
    /// No setting has the key, or its metadata does not convert.
    pub fn get(&self, key: &str) -> Result<Resolved, SettingsError> {
        let meta = self.settings.meta_of(key)?;
        let core_meta = self.folded(meta)?;
        let r = core::resolve(&self.stack, meta.key, &core_meta, self.facts);
        Ok(Resolved {
            value: convert::from_core(meta, &r.value)?,
            locked: r.locked,
        })
    }

    /// Where a setting's value came from: every layer that defines it and
    /// what it did (SR-8).
    ///
    /// # Errors
    ///
    /// As [`ContextStack::get`].
    pub fn inspect(&self, key: &str) -> Result<Inspection, SettingsError> {
        let meta = self.settings.meta_of(key)?;
        let core_meta = self.folded(meta)?;
        let i = core::inspect(&self.stack, meta.key, &core_meta, self.facts);
        let mut layers = Vec::new();
        for report in &i.layers {
            let built = self.built.iter().find(|b| b.key == report.key);
            layers.push(LayerReport {
                origin: built.map_or(Origin::Derived, |b| b.origin.clone()),
                conditions: report
                    .key
                    .condition
                    .map_or_else(Vec::new, convert::condition_names),
                trusted: report.trust == core::Trust::Trusted,
                role: role(report.role),
                value: built.and_then(|b| b.values.get(meta.key).cloned()),
                unread: built.is_some_and(|b| b.unread.contains(meta.key)),
            });
        }
        Ok(Inspection {
            value: convert::from_core(meta, &i.value)?,
            locked: i.locked,
            default: convert::from_core(meta, &core_meta.default)?,
            layers,
        })
    }

    /// Whether a file that can set `key` here could not be read, or not
    /// what it says of `key`, and no safest value stands in for it, since
    /// the setting has none (SR-23). The effective value is then the one of
    /// the layers that were read, and a reader for which that is the less
    /// safe one has to ask here.
    pub fn is_lost(&self, key: &str) -> bool {
        self.built.iter().any(|layer| layer.lost.contains(key))
    }

    /// Whether `key` has something deleted and a value of it is lost here.
    fn is_guessed(&self, key: &str) -> bool {
        DELETES.contains(&key) && self.is_lost(key)
    }

    /// A whole setting group, typed.
    ///
    /// # Errors
    ///
    /// A key does not resolve, or a resolved value does not deserialize
    /// into the group's field type. A failure is never replaced by the
    /// field's default, which may be the less safe value.
    pub fn group<T: Setting>(&self) -> Result<T, SettingsError> {
        let mut failure = None;
        let group = T::from_values(&mut |key| match self.get(key) {
            Ok(r) => Some(r.value),
            Err(e) => {
                failure.get_or_insert(e);
                None
            }
        });
        if let Some(e) = failure {
            return Err(e);
        }
        Ok(group?)
    }
}

fn role(role: core::Role) -> Role {
    match role {
        core::Role::Winner { .. } => Role::Winner,
        core::Role::Met { tightened, clamped } => Role::Met { tightened, clamped },
        core::Role::Merged => Role::Merged,
        core::Role::Overridden => Role::Overridden,
        core::Role::Ignored(reason) => Role::Ignored(convert::refusal(reason)),
        core::Role::Inactive => Role::Inactive,
    }
}
