// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Per-scope JSON Schemas generated from the registry
//! ([configuration.md, JSON Schemas](../../../docs/configuration.md#json-schemas)).
//!
//! Whether a file section may set a key is the core's `permits` decision
//! (D15). The generator takes that answer as an argument, [`PermitFn`], and
//! only renders it: a key the answer forbids is left out of that section, and
//! a key it limits to the empty set gets `maxItems: 0`.

use std::collections::BTreeMap;

use kyubi_core::settings as core;
use schemars::SchemaGenerator;
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value, json};

use crate::convert::{condition_names, no_conditions};
use crate::{Registry, Scope, SettingMeta};

/// The scope files that have a schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaFile {
    /// `settings.*` at the top of `<config>`.
    Application,
    /// `profiles/<name>/settings.*`.
    Profile,
    /// `accounts/<acct-id>/settings.*`, with its `spaces` and `rooms` tables.
    Account,
    /// The user's lock file `policy.*`.
    Policy,
}

/// The directory of the schemas in the configuration directory.
pub(crate) const SCHEMAS_DIR: &str = "schemas";

/// The file name of a theme's schema under `<config>/schemas/` (D880).
pub const THEME_SCHEMA: &str = "theme.schema.json";

impl SchemaFile {
    /// The schema's file name under `<config>/schemas/`.
    pub fn file_name(self) -> &'static str {
        match self {
            Self::Application => "application.schema.json",
            Self::Profile => "profile.schema.json",
            Self::Account => "account.schema.json",
            Self::Policy => "policy.schema.json",
        }
    }
}

/// Its file name, as [`SchemaFile::file_name`].
impl AsRef<str> for SchemaFile {
    fn as_ref(&self) -> &str {
        self.file_name()
    }
}

/// Whose settings a text edited outside kyubi holds (D622): a scope whose
/// settings are sealed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextOf {
    /// An account.
    Account,
    /// A room.
    Room,
    /// A space, whose settings its rooms take too.
    Space,
}

impl TextOf {
    /// Its scope.
    pub fn scope(self) -> Scope {
        match self {
            Self::Account => Scope::Account,
            Self::Room => Scope::Room,
            Self::Space => Scope::Space,
        }
    }

    /// The name of the schema file beside the text.
    pub fn schema_name(self) -> &'static str {
        match self {
            Self::Account => "account.schema.json",
            Self::Room => "room.schema.json",
            Self::Space => "space.schema.json",
        }
    }
}

/// The format of a scope file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileFormat {
    /// `.jsonc`.
    Jsonc,
    /// `.toml`.
    Toml,
    /// `.yaml` or `.yml`. Edits keep meaning and comments, not always style
    /// (D40).
    Yaml,
}

impl FileFormat {
    /// The extension of the files kyubi creates.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Jsonc => "jsonc",
            Self::Toml => "toml",
            Self::Yaml => "yaml",
        }
    }
}

impl FileFormat {
    /// Its name, which is also its file extension.
    pub fn name(self) -> &'static str {
        match self {
            Self::Jsonc => "jsonc",
            Self::Toml => "toml",
            Self::Yaml => "yaml",
        }
    }

    /// The format of a [`Self::name`].
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "jsonc" => Some(Self::Jsonc),
            "toml" => Some(Self::Toml),
            "yaml" => Some(Self::Yaml),
            _ => None,
        }
    }
}

impl SchemaFile {
    /// The path of the schema relative to the scope file that uses it, so no
    /// file carries an absolute path that could reveal a username. VS Code's
    /// JSON language server resolves it from the file's own directory (Q46).
    pub fn reference(self) -> &'static str {
        match self {
            Self::Application => "./schemas/application.schema.json",
            Self::Policy => "./schemas/policy.schema.json",
            Self::Profile => "../../schemas/profile.schema.json",
            Self::Account => "../../schemas/account.schema.json",
        }
    }
}

/// The text of a scope file kyubi creates: empty but for the reference to
/// its schema, in the form each format's editors read
/// ([configuration.md, How each format references its schema](../../../docs/configuration.md#how-each-format-references-its-schema)).
pub fn new_file(file: SchemaFile, format: FileFormat) -> String {
    let path = file.reference();
    match format {
        FileFormat::Jsonc => format!("{{\n  \"$schema\": \"{path}\"\n}}\n"),
        // Tombi reads the reference only in a comment of its own, before a
        // blank line.
        FileFormat::Toml => format!("#:schema {path}\n\n"),
        FileFormat::Yaml => format!("# yaml-language-server: $schema={path}\n"),
    }
}

/// Writes `text` as the schema `name` in `<config>/schemas/`, unless the file
/// holds it already. Returns whether it wrote. For a schema that is not a
/// scope's, such as the keymap file's.
///
/// # Errors
///
/// The directory or the file cannot be read or written.
pub fn write_text(
    config: &std::path::Path,
    name: &str,
    text: &str,
) -> Result<bool, WriteSchemasError> {
    let io = |step: &'static str| move |source| WriteSchemasError::Io { step, source };
    let dir = config.join("schemas");
    std::fs::create_dir_all(&dir).map_err(io("directory creation"))?;
    let path = dir.join(name);
    match std::fs::read(&path) {
        Ok(old) if old == text.as_bytes() => return Ok(false),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(io("file read")(e)),
    }
    std::fs::write(&path, text).map_err(io("file write"))?;
    Ok(true)
}

/// One kind of file section: the scope its values feed and the conditions of
/// a condition block. It is what the core's `permits` reads from a layer key
/// when the layer comes from a file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    /// The scope.
    pub scope: Scope,
    /// The conditions of a condition block such as `"[dm]"`, or `None` for
    /// plain values. A block with a condition the core does not know has the
    /// empty set, which the core permits no more than a block of a room.
    pub condition: Option<core::CondSet>,
}

impl std::fmt::Debug for Slot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Slot")
            .field("scope", &self.scope)
            .field("condition", &self.condition.map(condition_names))
            .finish()
    }
}

/// The core's `permits` answer for one setting in one slot
/// ([configuration.md, Interface](../../../docs/configuration.md#interface)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotPermit {
    /// Any valid value.
    Any,
    /// Only the empty set (`nonempty_scopes`).
    EmptyOnly,
    /// Not at all, for the core's reason.
    Never(Refusal),
}

/// Why the core's `permits` refuses a layer a setting: its `Ignored`
/// reasons, which pick the diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The scope is narrower than the setting's max scope (`max-scope`).
    MaxScope,
    /// A condition block may hold only room settings
    /// (`condition-content`).
    BlockContent,
    /// The setting lives on the homeserver (`stored-on-homeserver`).
    OnHomeserver,
    /// A session value needs the setting's `session` flag.
    SessionFlag,
    /// A `restricted` setting comes only from local files and policy.
    Restricted,
    /// A non-empty set outside the setting's `nonempty_scopes`
    /// (`nonempty-scope`).
    NonEmptyScope,
}

impl Refusal {
    /// The diagnostic code configuration.md gives the reason.
    pub fn code(self) -> &'static str {
        match self {
            Self::MaxScope => "max-scope",
            Self::BlockContent => "condition-content",
            Self::OnHomeserver => "stored-on-homeserver",
            Self::SessionFlag => "session-flag",
            Self::Restricted => "restricted",
            Self::NonEmptyScope => "nonempty-scope",
        }
    }
}

/// The `permits` answer the generator renders.
pub type PermitFn<'a> = &'a dyn Fn(&SettingMeta, Slot) -> SlotPermit;

/// The pattern of the key of a condition block that asks for the operating
/// system alone (D530).
pub const SYSTEM_BLOCK_PATTERN: &str = r"^(\[os=(linux|macos|windows)\])+$";

/// The pattern of every other condition block's key: one that asks something
/// of the room or the panel. No key matches both, since JSON Schema would
/// then check a block against both sub-schemas.
pub const CONDITION_BLOCK_PATTERN: &str =
    r"^(\[os=(linux|macos|windows)\])*\[[a-z_]+\](\[([a-z_]+|os=(linux|macos|windows))\])*$";

/// Why a schema could not be generated.
#[derive(Debug, thiserror::Error)]
pub enum SchemaError {
    /// A setting's default or safety order did not serialize.
    #[error("the default or safety order of {key} does not serialize")]
    Serialize {
        /// The setting.
        key: &'static str,
        /// serde's error.
        #[source]
        source: serde_json::Error,
    },
}

/// Markdown reduced to plain text for `description`: code spans, emphasis
/// markers and link targets removed.
pub fn plain_text(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut rest = markdown;
    while let Some(c) = rest.chars().next() {
        if c == '['
            && let Some(close) = rest.find("](")
            && let Some(end) = rest.get(close..).and_then(|t| t.find(')'))
        {
            out.push_str(rest.get(1..close).unwrap_or_default());
            rest = rest.get(close + end + 1..).unwrap_or_default();
            continue;
        }
        if c != '`' && c != '*' {
            out.push(c);
        }
        rest = rest.get(c.len_utf8()..).unwrap_or_default();
    }
    out
}

/// Turns round the values of an enum that lists them from the safest, for
/// its `SafeOrder`: "never" and "paused" are then offered last, as everywhere
/// else (D414). The safety order is the enum's own and stays.
pub(crate) fn off_last(schema: &mut schemars::Schema) {
    if let Some(Value::Array(items)) = schema.get_mut("oneOf") {
        items.reverse();
    }
}

/// Rewrites a `oneOf` of described constants, which schemars emits for an
/// enum with documented variants, into `enum` with VS Code's
/// `enumDescriptions` and `markdownEnumDescriptions`.
pub(crate) fn enum_descriptions(schema: &mut Value) {
    let Some(obj) = schema.as_object_mut() else {
        return;
    };
    let Some(Value::Array(items)) = obj.get("oneOf") else {
        return;
    };
    let mut values = Vec::new();
    let mut markdown = Vec::new();
    for item in items {
        let Some(item) = item.as_object() else {
            return;
        };
        let Some(value) = item.get("const") else {
            return;
        };
        if item
            .keys()
            .any(|k| !matches!(k.as_str(), "const" | "type" | "description"))
        {
            return;
        }
        values.push(value.clone());
        markdown.push(
            item.get("description")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        );
    }
    obj.remove("oneOf");
    if values.iter().all(Value::is_string) {
        obj.insert("type".to_owned(), json!("string"));
    }
    obj.insert("enum".to_owned(), Value::Array(values));
    obj.insert(
        "enumDescriptions".to_owned(),
        markdown
            .iter()
            .map(|m| Value::String(plain_text(m)))
            .collect(),
    );
    obj.insert(
        "markdownEnumDescriptions".to_owned(),
        markdown.into_iter().map(Value::String).collect(),
    );
}

/// One setting's property schema, with its descriptions, default and kyubi's
/// metadata as `x-kyubi-*` keywords.
fn property_schema(
    meta: &SettingMeta,
    generator: &mut SchemaGenerator,
    permit: SlotPermit,
) -> Result<Value, SchemaError> {
    let serialize = |source| SchemaError::Serialize {
        key: meta.key,
        source,
    };
    let mut schema = (meta.schema)(generator).to_value();
    enum_descriptions(&mut schema);
    let Value::Object(obj) = &mut schema else {
        return Ok(schema);
    };
    obj.insert("title".to_owned(), json!(meta.title));
    obj.insert(
        "description".to_owned(),
        json!(plain_text(meta.description)),
    );
    obj.insert("markdownDescription".to_owned(), json!(meta.description));
    obj.insert(
        "default".to_owned(),
        (meta.default_value)().map_err(serialize)?,
    );
    if let Some(dep) = meta.deprecated {
        obj.insert("deprecationMessage".to_owned(), json!(dep.message));
    }
    if permit == SlotPermit::EmptyOnly {
        obj.insert("maxItems".to_owned(), json!(0));
    }
    obj.insert(
        "x-kyubi-max-scope".to_owned(),
        json!(meta.max_scope.as_str()),
    );
    obj.insert("x-kyubi-merge".to_owned(), json!(meta.merge.as_str()));
    let sync = match meta.sync {
        crate::SyncMode::Never => "never",
        crate::SyncMode::OptIn => "opt-in",
        crate::SyncMode::Default => "default",
    };
    obj.insert("x-kyubi-sync".to_owned(), json!(sync));
    if !meta.tags.is_empty() {
        let tags: Vec<&str> = meta.tags.iter().map(|t| t.as_str()).collect();
        obj.insert("x-kyubi-tags".to_owned(), json!(tags));
    }
    if meta.restricted {
        obj.insert("x-kyubi-restricted".to_owned(), json!(true));
    }
    if meta.session {
        obj.insert("x-kyubi-session".to_owned(), json!(true));
    }
    if let Some(order) = meta.safe_order {
        let decl = match order {
            crate::SafeOrderDecl::Bool { safe } => json!({ "safe": safe }),
            crate::SafeOrderDecl::Lower => json!("lower"),
            crate::SafeOrderDecl::Higher => json!("higher"),
            crate::SafeOrderDecl::Subset => json!("subset"),
            crate::SafeOrderDecl::Superset => json!("superset"),
            crate::SafeOrderDecl::Variants(f) => json!({ "safest-first": f().map_err(serialize)? }),
        };
        obj.insert("x-kyubi-safe-order".to_owned(), decl);
    }
    Ok(schema)
}

/// A tree of nested objects, so each setting can be written both flat and
/// nested.
#[derive(Default)]
struct Nested {
    leaf: Option<Value>,
    children: BTreeMap<String, Nested>,
}

impl Nested {
    fn insert(&mut self, segments: &[&str], schema: Value) {
        match segments.split_first() {
            None => self.leaf = Some(schema),
            Some((first, rest)) => self
                .children
                .entry((*first).to_owned())
                .or_default()
                .insert(rest, schema),
        }
    }

    /// Every flat suffix below this node, by dotted path.
    fn flat(&self, prefix: &str, out: &mut Map<String, Value>) {
        for (name, child) in &self.children {
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}.{name}")
            };
            if let Some(leaf) = &child.leaf {
                out.insert(path.clone(), leaf.clone());
            }
            child.flat(&path, out);
        }
    }

    /// The object schema at this node: each child nested, and every deeper
    /// setting also as a flat dotted property.
    fn object(&self) -> Map<String, Value> {
        let mut properties = Map::new();
        self.flat("", &mut properties);
        for (name, child) in &self.children {
            if child.leaf.is_none() {
                let mut obj = Map::new();
                obj.insert("type".to_owned(), json!("object"));
                obj.insert("properties".to_owned(), Value::Object(child.object()));
                obj.insert("additionalProperties".to_owned(), json!(false));
                properties.insert(name.clone(), Value::Object(obj));
            }
        }
        properties
    }
}

fn section(
    registry: &Registry,
    slot: Slot,
    permits: PermitFn<'_>,
    generator: &mut SchemaGenerator,
) -> Result<Map<String, Value>, SchemaError> {
    let mut nested = Nested::default();
    for meta in registry.settings() {
        let permit = permits(meta, slot);
        if matches!(permit, SlotPermit::Never(_)) {
            continue;
        }
        let schema = property_schema(meta, generator, permit)?;
        let segments: Vec<&str> = meta.key.split('.').collect();
        nested.insert(&segments, schema);
    }
    Ok(nested.object())
}

fn object(properties: Map<String, Value>, blocks: Map<String, Value>) -> Value {
    let mut obj = Map::new();
    obj.insert("type".to_owned(), json!("object"));
    obj.insert("properties".to_owned(), Value::Object(properties));
    if !blocks.is_empty() {
        obj.insert("patternProperties".to_owned(), Value::Object(blocks));
    }
    obj.insert("additionalProperties".to_owned(), json!(false));
    Value::Object(obj)
}

/// The section schema for `scope`'s plain values, with condition blocks unless
/// `blocks` is false. `extra` adds reserved keys.
fn scope_section(
    registry: &Registry,
    scope: Scope,
    blocks: bool,
    extra: &[(&str, Value)],
    permits: PermitFn<'_>,
    generator: &mut SchemaGenerator,
) -> Result<Value, SchemaError> {
    let plain = Slot {
        scope,
        condition: None,
    };
    let mut properties = section(registry, plain, permits, generator)?;
    for (name, schema) in extra {
        properties.insert((*name).to_owned(), schema.clone());
    }
    let mut found = Map::new();
    if blocks {
        // `permits` answers alike for every block of systems alone, and for
        // every other block, so one of each kind stands for the rest.
        let system = core::CondSet {
            linux: true,
            ..no_conditions()
        };
        let room = core::CondSet {
            dm: true,
            ..no_conditions()
        };
        for (pattern, condition) in [
            (SYSTEM_BLOCK_PATTERN, system),
            (CONDITION_BLOCK_PATTERN, room),
        ] {
            let slot = Slot {
                scope,
                condition: Some(condition),
            };
            let properties = section(registry, slot, permits, generator)?;
            found.insert(pattern.to_owned(), object(properties, Map::new()));
        }
    }
    Ok(object(properties, found))
}

/// The schema of one scope file. The result is draft 2020-12 with only local
/// `$ref`s and no `$id`.
pub fn scope_schema(
    registry: &Registry,
    file: SchemaFile,
    permits: PermitFn<'_>,
) -> Result<Value, SchemaError> {
    let mut generator = SchemaSettings::draft2020_12()
        .with(|s| s.inline_subschemas = true)
        .into_generator();
    let schema_ref = json!({
        "type": "string",
        "description": "The JSON Schema this file is checked against. Kyubi ignores it."
    });
    let profile_name = json!({ "type": "string", "pattern": "^[a-z0-9][a-z0-9_-]{0,31}$" });
    let settings_parent = json!({
        "type": "string",
        "pattern": "^!",
        "description": "The room ID of the space whose settings this table inherits."
    });
    let gen_ = &mut generator;
    let (title, mut root, defs) = match file {
        SchemaFile::Application => (
            "Kyubi application settings",
            scope_section(
                registry,
                Scope::Application,
                true,
                &[("$schema", schema_ref)],
                permits,
                gen_,
            )?,
            None,
        ),
        SchemaFile::Profile => (
            "Kyubi profile settings",
            scope_section(
                registry,
                Scope::Profile,
                true,
                &[("$schema", schema_ref), ("extends", profile_name)],
                permits,
                gen_,
            )?,
            None,
        ),
        SchemaFile::Policy => (
            "Kyubi policy",
            scope_section(
                registry,
                Scope::Policy,
                false,
                &[("$schema", schema_ref)],
                permits,
                gen_,
            )?,
            None,
        ),
        SchemaFile::Account => {
            let table = |r: &str| {
                json!({
                    "type": "object",
                    "propertyNames": { "pattern": "^!" },
                    "additionalProperties": { "$ref": format!("#/$defs/{r}") }
                })
            };
            let room = scope_section(
                registry,
                Scope::Room,
                true,
                &[("settings_parent", settings_parent.clone())],
                permits,
                gen_,
            )?;
            let space = scope_section(
                registry,
                Scope::Space,
                true,
                &[("settings_parent", settings_parent)],
                permits,
                gen_,
            )?;
            let root = scope_section(
                registry,
                Scope::Account,
                true,
                &[
                    ("$schema", schema_ref),
                    ("rooms", table("room")),
                    ("spaces", table("space")),
                ],
                permits,
                gen_,
            )?;
            (
                "Kyubi account settings",
                root,
                Some(json!({ "room": room, "space": space })),
            )
        }
    };
    if let Value::Object(obj) = &mut root {
        let mut head = Map::new();
        head.insert(
            "$schema".to_owned(),
            json!("https://json-schema.org/draft/2020-12/schema"),
        );
        head.insert("title".to_owned(), json!(title));
        head.append(obj);
        if let Some(defs) = defs {
            head.insert("$defs".to_owned(), defs);
        }
        *obj = head;
    }
    Ok(root)
}

/// The schema of a text edited outside kyubi: what its scope may set, but
/// for the settings no such text holds
/// ([`SettingMeta::identifies`]).
///
/// # Errors
///
/// As [`scope_schema`].
pub fn text_schema(
    registry: &Registry,
    of: TextOf,
    permits: PermitFn<'_>,
) -> Result<Value, SchemaError> {
    let mut generator = SchemaSettings::draft2020_12()
        .with(|s| s.inline_subschemas = true)
        .into_generator();
    let permits = |meta: &SettingMeta, slot: Slot| {
        if meta.identifies == Some(true) {
            SlotPermit::Never(Refusal::Restricted)
        } else {
            permits(meta, slot)
        }
    };
    let reference = json!({ "type": "string" });
    let mut root = scope_section(
        registry,
        of.scope(),
        true,
        &[("$schema", reference)],
        &permits,
        &mut generator,
    )?;
    if let Value::Object(obj) = &mut root {
        obj.insert(
            "$schema".to_owned(),
            json!("https://json-schema.org/draft/2020-12/schema"),
        );
    }
    Ok(root)
}

/// Why the schema files could not be written.
#[derive(Debug, thiserror::Error)]
pub enum WriteSchemasError {
    /// A schema could not be generated.
    #[error("a settings schema could not be generated")]
    Generate(#[from] SchemaError),
    /// A schema file could not be read or written.
    #[error("settings schema {step} failed")]
    Io {
        /// What was being done.
        step: &'static str,
        /// The error.
        #[source]
        source: std::io::Error,
    },
}

/// Writes the four scope schemas, from the core's `permits` answer, and the
/// theme schema into `<config>/schemas/`, rewriting only a file whose text
/// changed so a watcher stays quiet (`kyubi config schema`). Returns each
/// schema's file name with whether its file was written.
///
/// # Errors
///
/// A schema does not generate, or the directory or a file cannot be read
/// or written.
pub fn write_schemas(
    registry: &Registry,
    config: &std::path::Path,
) -> Result<Vec<(&'static str, bool)>, WriteSchemasError> {
    let dir = config.join(SCHEMAS_DIR);
    std::fs::create_dir_all(&dir).map_err(|source| WriteSchemasError::Io {
        step: "directory creation",
        source,
    })?;
    let mut schemas = Vec::new();
    for file in [
        SchemaFile::Application,
        SchemaFile::Profile,
        SchemaFile::Account,
        SchemaFile::Policy,
    ] {
        let schema = scope_schema(registry, file, &crate::convert::file_permits)?;
        schemas.push((file.file_name(), schema));
    }
    schemas.push((THEME_SCHEMA, crate::theme::theme_schema()));
    schemas
        .into_iter()
        .map(|(name, schema)| Ok((name, write_schema(&dir.join(name), &schema)?)))
        .collect()
}

/// Writes the theme schema alone, for the folder of the user's themes.
///
/// # Errors
///
/// As [`write_schemas`].
pub fn write_theme_schema(config: &std::path::Path) -> Result<bool, WriteSchemasError> {
    let dir = config.join(SCHEMAS_DIR);
    std::fs::create_dir_all(&dir).map_err(|source| WriteSchemasError::Io {
        step: "directory creation",
        source,
    })?;
    write_schema(&dir.join(THEME_SCHEMA), &crate::theme::theme_schema())
}

/// Writes one schema where its file does not hold it yet, and says whether
/// it did.
fn write_schema(path: &std::path::Path, schema: &Value) -> Result<bool, WriteSchemasError> {
    let io = |step: &'static str| move |source| WriteSchemasError::Io { step, source };
    let mut text =
        serde_json::to_string_pretty(schema).map_err(|source| SchemaError::Serialize {
            key: "$schema",
            source,
        })?;
    text.push('\n');
    let old = match std::fs::read_to_string(path) {
        Ok(old) => Some(old),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(io("file read")(e)),
    };
    let changed = old.as_deref() != Some(text.as_str());
    if changed {
        std::fs::write(path, text).map_err(io("file write"))?;
    }
    Ok(changed)
}
