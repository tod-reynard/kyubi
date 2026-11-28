# Research: config (2026-11-28)

> Research record made on 2026-11-28 by a research agent, before the
> design docs were written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Kyubi configuration system: research findings and proposed design

Research date 2026-11-28. "Verified" means I read the upstream source,
docs or the crates.io API. "Inferred" means my own reasoning or memory
that I did not check. Exact versions, dates and paths are listed in
`key_facts`.

### 0. Toolchain conflict (verified)

Rust 1.90 is too old for this project:

- Current stable is **1.100.1** (static.rust-lang.org channel file,
  2026-11-25).
- **matrix-sdk 0.20.0** declares `rust-version = 1.96`.
- **notify 9.0.0** and **notify-debouncer-full 0.8.0** declare 1.91.
- **schematic 0.21.3** declares 1.90.
- **Verus** pins toolchain **1.100.0** in its `rust-toolchain.toml`.

Plan on a `rust-toolchain.toml` pinned near 1.100. Verus also needs its
own pinned toolchain for the verified crate. If you stay on 1.90 for
now, the fallbacks are notify 8.2.1 (MSRV 1.85) or 8.2.2 (MSRV 1.88),
and notify-debouncer-full 0.7.0 (1.85). There is no fallback for
matrix-sdk 0.20.

---

### 1. VS Code settings model (verified against microsoft/vscode main, commit 979fd99, 2026-11-27)

**Targets.** `ConfigurationTarget` in
`platform/configuration/common/configuration.ts` has these values:

- `APPLICATION`, `USER`, `USER_LOCAL`, `USER_REMOTE`
- `WORKSPACE`, `WORKSPACE_FOLDER`
- `DEFAULT`, `MEMORY`

`IConfigurationValue<T>` exposes one value per layer (`defaultValue`,
`applicationValue`, `userValue`, `userLocalValue`, `userRemoteValue`,
`workspaceValue`, `workspaceFolderValue`, `memoryValue`, `policyValue`,
`value`) plus `overrideIdentifiers`. This "inspect" shape is what drives
the Settings editor's "modified in…" indicators, so we should copy it.

**Layering order** comes from `Configuration` in
`configurationModels.ts`:

1. `getWorkspaceConsolidatedConfiguration()` computes
   `default.merge(application, user, workspace, memory)`. `user` is
   itself `localUser.merge(remoteUser)`.
2. The workspace folder merges on top, then per-resource memory.
3. `.override(overrideIdentifier)` is applied to the
   already-consolidated model.
4. Policy values are written over everything
   (`getPolicyAppliedConfigurationModel` calls `setValue` for each
   policy key).

**Merge semantics** (`ConfigurationModel.mergeContents`):

- Objects deep-merge.
- Primitives and arrays replace.
- The docs confirm this: "Values with primitive types and Array types
  are overridden… Object types are merged."

**Language overrides** (`"[python]": {...}`, matched by
`OVERRIDE_PROPERTY_REGEX = ^(\[([^\]]+)\])+$`) are stored per layer as
`overrides[]` and merged per identifier list across layers. They are
only applied at the end, so a *user* `[python]` value beats a
*workspace* plain value. The docs' precedence list confirms this: all
"language-specific …" entries come after all plain scopes, with Policy
last.

Multi-language keys `[typescript][javascript]` merge by the full
identifier string, and a single-language block beats a multi-language
block (`getContentsForOverrideIdentifer`). The docs warn explicitly that
"a `[typescript][javascript]` workspace setting will not override a
`[javascript]` user setting". That warning exists because the behavior
surprises people.

**Scopes.** `ConfigurationScope` has these values:

| Value | Name |
|---|---|
| 1 | `APPLICATION` |
| 2 | `MACHINE` |
| 3 | `APPLICATION_MACHINE` |
| 4 | `WINDOW` |
| 5 | `RESOURCE` |
| 6 | `LANGUAGE_OVERRIDABLE` |
| 7 | `MACHINE_OVERRIDABLE` |

Each file type is parsed with an allow-list of scopes, in
`workbench/services/configuration/common/configuration.ts`:

- `APPLICATION_SCOPES=[APPLICATION, APPLICATION_MACHINE]`
- `PROFILE_SCOPES=[MACHINE, WINDOW, RESOURCE, LANGUAGE_OVERRIDABLE, MACHINE_OVERRIDABLE]`
- `WORKSPACE_SCOPES=[WINDOW, RESOURCE, LANGUAGE_OVERRIDABLE, MACHINE_OVERRIDABLE]`
- `FOLDER_SCOPES=[RESOURCE, LANGUAGE_OVERRIDABLE, MACHINE_OVERRIDABLE]`
- `REMOTE_MACHINE_SCOPES`

When a file is parsed, `ConfigurationModelParser.filter` →
`shouldInclude` silently drops keys whose scope is not allowed for that
file. An unscoped setting defaults to `WINDOW`. `restricted: true`
settings are skipped from untrusted workspaces (`skipRestricted`). The
Settings editor shows them as `isUntrusted`.

**Profiles.**

- Application-scoped settings live only in the default profile's
  `settings.json`. `isSettingAppliedForAllProfiles()` returns true for
  `APPLICATION_SCOPES` or for keys listed in
  `workbench.settings.applyToAllProfiles` (itself `APPLICATION` scope).
- `IUserDataProfile.useDefaultFlags` lets a profile reuse the default
  profile's settings, keybindings, tasks, snippets, MCP or extensions
  file wholesale.
- There is no per-key inheritance. The profiles docs say it is "not
  possible to inherit settings from another profile" (tracked in
  issue #188612). Copying at creation time does not keep a link.
- Profiles are associated with folders or workspaces.

**Schema contribution fields.**
`IConfigurationPropertySchema extends IJSONSchema` adds these fields:

- `scope`, `restricted`, `included`, `tags`, `ignoreSync`,
  `disallowSyncIgnore`, `disallowConfigurationDefault`
- `enumItemLabels`, `keywords`, `editPresentation`, `order`
- `policy`, `policyReference`, `experiment`
- newer agent-specific fields

The contribution-points doc adds `markdownDescription`,
`enumDescriptions`/`markdownEnumDescriptions`,
`deprecationMessage`/`markdownDeprecationMessage`,
`patternErrorMessage`, and `` `#setting.id#` `` cross-links. `$ref` is
not supported inside contributions. Other documented rules:

- Deprecated settings are hidden unless configured.
- `machine` and `machine-overridable` settings are never synced.
- `ignoreSync` excludes a setting from sync but the user can re-include
  it.
- `IPolicy` has `name`, `category`, `minimumVersion` and `localization`.
- `validateProperty` enforces that a policy name is owned by exactly one
  setting.

**Settings editor** (`settingsEditor2.ts`, `settingsTree.ts`,
`settingsTreeModels.ts`; I only skimmed the tree model):

- Each `SettingsTreeSettingElement` carries `isConfigured`,
  `isUntrusted`, `hasPolicyValue`, `defaultValueSource`, `tags`, and
  `overriddenScopeList` (for example `workspace:`, `user:python`). The
  UI renders "Also modified in…" from that list.
- Search filters include `@modified`, `@id:`, `@tag:`, `@lang:`,
  `@feature:`, `@ext:`, `@haspolicy`.
- The per-setting gear menu offers Reset Setting, Copy ID, Copy as JSON
  and Copy URL.
- Editing with a `@lang:` filter writes into the `[lang]` block.
- If `settings.json` has syntax errors, writes are refused ("Unable to
  write settings").
- JSON writes go through `configurationEditing.ts` →
  `base/common/jsonEdit.ts` (`setProperty`), which preserves comments.

**Settings Sync** (`userDataSync/common/settingsMerge.ts`, read only at
the signature level): a three-way JSONC text
`merge(local, remote, base, ignoredSettings, …)` with key-level
conflicts, plus `updateIgnoredSettings` so locally ignored keys survive.

### 2. Zed as the GPUI reference (GPL-3.0-or-later: learn the design, do not copy code)

Verified against zed main, commit 42033be (2026-11-23).

**Two-type pattern.**

- `settings_content` holds an all-`Option` `SettingsContent` tree that
  derives `Serialize, Deserialize, JsonSchema, MergeFrom`.
- Each concrete setting type implements
  `trait Settings { fn from_settings(&SettingsContent) -> Self; register; get(Option<SettingsLocation>); get_global }`.

**`MergeFrom`** (`merge_from.rs`):

- `None` is ignored and `Some` merges recursively.
- Structs and maps deep-merge; scalars and `Vec` overwrite.
- Opt-in exceptions are `ExtendingVec` and `SaturatingBool`.
  `SaturatingBool` is an OR-merge: any layer that sets `disable_ai`
  makes it true. That is the "tighten-only" semantics we want for
  security settings.

**`SettingsStore::recompute_values` order:**

1. default
2. extension
3. global
4. user (skipped if the active profile has `base: Default`)
5. release-channel overrides
6. OS overrides
7. active profile
8. server
9. project directories, stacked by path depth

`SettingsFile` implements `Ord` "in order of precedence".
`SettingsProfile { base: ProfileBase::{User, Default}, settings }` lives
in `UserSettingsContent.profiles: IndexMap`. Profiles are named overlays
inside the user file, not separate files.

**Language overrides** (`AllLanguageSettingsContent::merge_from`):

- At each layer, that layer's `defaults` is merged into *every* existing
  language entry first, then that layer's `languages.X`.
- The result is layer-major: a project-level plain value beats a
  user-level `languages.Rust` value. This is the opposite of VS Code.

**Scope restriction is done by type.** `project_json_schema` generates
from `ProjectSettingsContent` only, so project files cannot express
user-only keys. The UI side uses a `FileMask`
(`USER | PROJECT | SERVER`) on every `SettingItem`.

**Parsing, errors and schema.**

- Parsing uses `serde_json_lenient` + `serde_path_to_error`.
- `fallible_options` collects per-field errors so that one bad value
  does not discard the whole file (`ParseStatus::Failed` still returns
  content).
- The schema comes from schemars 1.0
  `SchemaSettings::draft2019_09().with_transform(DefaultDenyUnknownFields).with_transform(AllowTrailingCommas)`.
- `replace_subschema::<ThemeName>` injects runtime enums: fonts, themes,
  action names.

**Editing.** `edits_for_update` deserializes the old file, applies a
closure to a clone, serializes both to `serde_json::Value`, and diffs
them via `settings_json::update_value_in_json_text`. That function uses
tree-sitter-json to produce minimal text edits, so comments survive.

**Settings UI.** It is *not* generated from the schema.
`settings_ui/src/page_data.rs` (about 545 KB) is hand-authored:
`SettingItem { title, description, field: SettingField { pick: fn(&SettingsContent)->Option<&T>, write: fn(&mut SettingsContent, Option<T>, &App) }, files: FileMask }`.
Writing `None` is how a setting is reset.

**Keymaps.**
`KeymapFile(Vec(source: KeymapSection { context, use_key_equivalents, bindings, unbind }))`.
The schema is generated from registered actions
(`generate_json_schema_for_registered_actions`,
`generate_json_schema_from_inventory`).

**File watching.** `settings_file.rs` has `watch_config_file` and
`watch_config_dir`, and tests cover symlinked parent directories and
rescans. `crates/fs` declares `notify = "9.0.0-rc.4"`, but the workspace
`[patch]`es notify to a zed-industries fork. Zed has needed watcher
fixes upstream does not have.

**Lessons to take from Zed:**

- Use an all-`Option` content type with a derived merge.
- Restrict scope by type and by per-scope schema.
- Keep per-key fault tolerance.
- Do edits as diffs against a lossless tree.

The one thing to avoid is Zed's hand-maintained UI table. Kyubi should
generate the UI from metadata.

### 3. Crates (versions from the crates.io API)

**Schema: schemars 1.2.3** (2026-10-12, MIT, MSRV 1.74). Verified from
source:

- Doc comments become `description`, and a leading `# Heading` line
  becomes `title`.
- `#[deprecated]` becomes `"deprecated": true`.
- `#[schemars(extend("x-kyubi-scope" = "application"))]` adds arbitrary
  keywords, and `#[schemars(transform = fn)]` exists.
- `SchemaSettings::{draft07, draft2020_12, openapi3}` (default 2020-12)
  with fields `transforms`, `inline_subschemas`,
  `contract: Contract::{Deserialize, Serialize}`.
- Transforms include `RecursiveTransform`, `ReplaceBoolSchemas`,
  `RemoveRefSiblings`, and others.

**Validation: jsonschema 0.63.2** (2026-11-26, MIT, MSRV 1.85).
Verified:

- API: `validator_for(&Value)`, `options()`,
  `Validator::{validate, iter_errors, is_valid, evaluate}`.
- `ValidationError::{kind(), instance_path(), schema_path(), evaluation_path()}`.
  `Location` is a JSON-Pointer string (`as_str()`, `Display`).
- New in this line: `options_for::(source: F: Json)()` and a `json-text`
  feature that validates raw JSON bytes without building a `Value`.
- **Default features include `resolve-http` (with aws-lc-rs TLS) and
  `resolve-file`.** Use `default-features = false` so a settings file's
  `$ref` can never trigger network or filesystem fetches. That matters
  for the Tor and privacy posture.
- Alternative: boon 0.6.1, last release 2025-01.

**JSONC: jsonc-parser 0.34.0** (dprint, 2026-09-27, MIT). Verified:

- The `cst` feature gives `CstRootNode::parse(text, &ParseOptions)` and
  `object_value_or_set()`.
- `CstObject::{get, append, insert, properties, object_value_or_set}`,
  `CstObjectProp::{set_value, remove, replace_with}`, `to_string()`. The
  module doc states it "keeps every comment and every piece of
  whitespace".
- The AST nodes carry `range()` for error spans.
- `ParseOptions` covers comments, trailing commas, single quotes, hex
  and others, so one parser handles JSONC and most of JSON5.

Other JSON-family options:

- **json5 1.3.8** (2026-11-21): a serde format. I found no
  comment-preserving API (README only).
- **serde_jsonc 1.0.108:** last release 2023-10; avoid.
- **json-strip-comments 3.1.3:** lossy.

**YAML:**

| Crate | Version / date | Notes |
|---|---|---|
| serde_yaml | 0.9.34+deprecated | Archived. |
| serde_yml | 0.0.13 (2026-05-27) | RUSTSEC-2025-0068 "unsound and unmaintained". Its libyml dependency has RUSTSEC-2025-0067. Repo archived. The final release is a compatibility shim. **Do not use.** |
| serde_norway | 0.9.42 (last release 2024-12-21) | serde_yaml fork on `unsafe-libyaml-norway`. RustSec calls it "maintained", but there has been no release in about 23 months. |
| serde_yaml_ng | 0.10.0 (last release 2024-05-26) | serde_yaml fork. |
| **serde-saphyr** | 2.2.0 stable, 3.0.0-rc.1 (both 2026-11-18), MSRV 1.89 | `unsafe` forbidden. Built on `granit-parser`, a saphyr-parser fork. Deserializes straight into types, has `Budget` DoS limits, `Spanned`, `Commented<T>`, and optional miette/garde/validator integration. **Best for reading YAML.** It does not round-trip edits. |
| saphyr | 0.4.1 (2026-11-25) | YAML 1.2. `MarkedYaml { span: Span }` gives spans. No comment preservation found. |
| yaml-rust2 | 0.13.2 | Tree loader. No comment API found (README grep only). |
| **yaml-edit** | 0.3.6 (2026-10-31, Apache-2.0, rowan 0.16) | Lossless CST that "preserves all whitespace, comments, and original formatting", with `Document::from_str`, `as_mapping`, `set`. I read only the README. It has about 400k downloads and one maintainer. **It is the only candidate found for comment-preserving YAML edits, so prototype it first.** |

**TOML: toml 1.2.3 and toml_edit 0.25.21** (both 2026-11-25, spec
1.1.0). Verified:

- `DocumentMut` preserves comments, whitespace and order.
- `Document<S>::parse` keeps spans (`Item::span()`, `Key::span()`).
- Converting into `DocumentMut` calls `despan()`, so spans are lost.
  Parse twice: once immutably for diagnostics, once mutably for edits.
- serde_spanned 1.1.3 provides `Spanned<T>` for serde reads.

**Layered config crates:**

- **figment** 0.10.19: no release since 2024-05. Its
  `merge/join/adjoin/admerge` and `find_metadata` provenance are well
  designed. A re-maintained fork is figment2 0.11.5.
- **config** 0.15.27: MSRV 1.88. Default formats are toml, json, yaml,
  ini, ron and json5.
- **confique** 0.5.0.
- **schematic** 0.21.3 (moonrepo, MIT): partial configs, `extends`,
  validation, JSON Schema/TypeScript renderers, YAML via serde_norway,
  miette.

None of these models scope allow-lists, Matrix-derived scopes,
conditional overrides, inspect-per-layer, or lossless write-back.
**Recommendation: write a custom merge** (small, and worth verifying).
Borrow figment's provenance idea and schematic's partial-struct idea.

**Diagnostics:** miette 7.6.0 (2025-04, `Diagnostic`, `SourceSpan`,
`LabeledSpan`, `NamedSource`, `GraphicalReportHandler`), ariadne 0.6.0
(2.0.0 is a yanked 2023 upload), codespan-reporting 0.13.1
(`SimpleFiles`, `Label`, `Diagnostic`). They all render to terminals.
Kyubi's real need is
**JSON pointer → byte range → (line, col) per format**, rendered in
GPUI: a problems panel plus squiggles in a settings text editor. Use
miette only for a `kyubi config check` CLI and logs. serde-saphyr
already emits miette diagnostics.

**Watching:** notify 9.0.0 plus notify-debouncer-full 0.8.0 (2026-11-21,
MSRV 1.91). Watch the config *directory*, not the files. Editors save by
rename, and Zed's tests show the symlink and rescan cases matter.

### 4. Proposed design for kyubi

#### 4.1 Scopes (resolution context = (local account, room))

Precedence runs from low (1) to high (8):

1. **Default.** Generated from Rust `Default` impls.
2. **Application.** `settings.{jsonc|yaml|toml}` in the config root. It
   holds settings shared by all profiles: Tor/proxy, crypto store
   location, telemetry (off), update channel, device-name policy,
   `applyToAllProfiles` list.
3. **Profile.** `profiles/<name>/settings.*`, with an optional
   `extends: "<profile>"` chain. That is per-key inheritance, which VS
   Code lacks. Add Zed-style `base: user|default`.
4. **Account.** `accounts/<local-id>/settings.*`. Name the directory by
   a random local id, not the MXID, so file paths and logs do not carry
   identifiers.
5. **Space chain.** Ancestor spaces of the room from that account's view
   (see 4.3), outermost first.
6. **Room.** The `rooms."<room-id>"` table in the account file.
7. **Session/memory.** Ephemeral toggles; never persisted.
8. **Policy/lock.** A machine-wide read-only file, plus a user "lock"
   file. Always wins and is shown as "managed".

The same room joined by two local accounts resolves twice, with
different space chains and room tables. The UI must always show which
account context it is editing. Offer "apply to all my accounts in this
room" as a fan-out write.

**Per-setting metadata.** Emitted by our derive macro, mirroring VS
Code:

- `max_scope ∈ {Application, Profile, Account, Space, Room}`: the
  narrowest scope where the setting may be set.
- `merge: Replace | DeepMerge | TightenOnly(lattice) | Union`.
- `sync: Never | OptIn | Default`.
- `tags`, `order`, `keywords`, `deprecated` (+ message),
  `enum_descriptions`, `restricted`, `markdown`.

How the scope rules apply:

- Keys found in a file narrower than `max_scope` are
  **ignored with a warning diagnostic**. VS Code drops them silently; we
  should not.
- Security settings get `max_scope = Application` or `Account`.
  Examples: Tor routing, proxy, key-sharing between own accounts, device
  display-name template, URL-preview fetching, read receipts or typing
  *sending*.
- Privacy toggles that narrower scopes may only *tighten* use
  `TightenOnly`. A room can turn media previews off but never turn on
  what the account disabled. This is the generalised form of Zed's
  `SaturatingBool`.

#### 4.2 Conditional overrides (the analogue of `[python]`)

Allow `"[dm]"`, `"[encrypted]"`, `"[public]"`, `"[thread]"`,
`"[low_priority]"` blocks inside any scope. They are computed from room
state and tags.

**Decision: use scope-major ordering (Zed's semantics), not VS Code's.**
Within each scope, apply plain values, then conditional blocks in a
defined order. Single-identifier blocks beat combined blocks, as in VS
Code. Then move to the next scope. The rule "the most specific *place*
you edited wins" is easier to explain, and it keeps a room-level value
from being beaten by a profile-level `[dm]` block. Document it in the UI
tooltip ("Overridden by: Room, [dm] in Account").

Conditional facts come from room state that other users control. For
example, a room admin can flip join rules to public. Security-relevant
settings must therefore not be `[cond]`-overridable in a *loosening*
direction.

#### 4.3 Room in multiple spaces

**Facts from the spec (verified):**

- `m.space.child` lives in the space and needs power level there.
  **A space admin can attach any room without the room's consent.**
- `m.space.parent` lives in the room and is valid only if a matching
  child event exists or the sender can send `m.space.child` in that
  parent.
- When several parents are `canonical: true`, use the lowest by
  lexicographic room ID.
- Loops are "explicitly disallowed" but must be tolerated.

**Primary-parent rule:**

1. A user-pinned parent (`rooms.<id>.settingsParent`, a local setting).
2. Otherwise, valid canonical parents, lowest room ID.
3. Otherwise, non-canonical valid parents and child edges from spaces
   *this account has joined*, ordered by the user's space-sidebar order.
   That order could come from MSC3230 ordering (inferred; not checked).
4. Otherwise, lowest room ID.

Walk upward with the same rule, a visited set and a depth cap (for
example 8) to get a single chain. Do **not** union multiple parents,
because conflicts would have no meaningful order. Show "inherited from
space X (primary of 3)" and offer "use this space for settings".

**Trust consequence.** Space scope is for presentation and notification
settings only, and the default `max_scope` for new settings is `Room`. A
privacy-sensitive setting may be space-scoped only with `TightenOnly`.
Optionally, apply space settings only after the user confirms the
room↔space binding locally. This keeps a hostile space admin from
loosening a user's protections in a room they attached.

#### 4.4 Files, formats and lossless editing

- Exactly one file per scope, in any of `.jsonc`, `.yaml`/`.yml` or
  `.toml`. If two exist, report an error and use neither.
- Normalise into an internal tree keyed by `Vec<Segment>`. Accept both
  flat dotted keys (VS Code style) and nested objects, and diagnose
  duplicates such as `a.b` vs `a: {b}`. TOML dotted keys are already
  nested tables.

**The editing pipeline:**

1. The UI emits `SettingEdit { scope, path, op: Set(Value) | Remove }`.
   **Reset = Remove**, in every format. TOML has no null, so no setting
   may give `null` a meaning. Use explicit enum variants (`"auto"`,
   `"none"`).
2. A format adapter (trait
   `LosslessDoc { fn set(path, v); fn remove(path); fn span_of(pointer) -> Option<Range<usize>>; fn to_string() }`):
   - JSONC: jsonc-parser `cst`.
   - TOML: `toml_edit::DocumentMut` for edits, `Document` for spans.
   - YAML: yaml-edit, with serde-saphyr for typed reads.
3. New keys follow the style of the nearest existing ancestor. Defaults:
   flat dotted in JSONC, tables in TOML, nested maps in YAML.
4. Refuse to write if the file has syntax errors, as VS Code and Zed
   both do. Offer "open file".
5. Write atomically (temp file in the same directory, flush, rename).
   Record a content hash so the watcher ignores our own write, then
   reparse.
6. Property-test each adapter: parse, apply a random edit, reparse.
   Check that semantics equal the expected value and that all comment
   tokens outside the edited range survive byte-for-byte.

#### 4.5 Rust types as the single source of truth

A `#[derive(Setting)]` proc macro (`kyubi_settings_macros`) on the
concrete struct generates:

- the all-`Option` `…Content` twin with `MergeFrom`;
- a `JsonSchema` impl via schemars, with doc comments as `description`
  and
  `extend("x-kyubi-scope"=…, "x-kyubi-merge"=…, "x-kyubi-sync"=…, "x-kyubi-tags"=…)`;
- a static `SettingMeta` registered through `inventory` (Zed uses
  inventory).

Each MSC or feature module contributes its own settings group, as VS
Code extensions do, so adding an MSC means adding a struct.

From that one definition, generate the following:

- **Per-scope JSON Schemas** in which properties above `max_scope` are
  absent, so external editors flag them. VS Code and Zed both do this.
  Ship them in the config directory and reference them:
  - JSONC: `"$schema"`.
  - YAML: `# yaml-language-server: $schema=` (an inferred convention).
  - TOML: taplo's `#:schema` directive (inferred).
- **The Settings UI.** Groups, `order`, the widget per type/enum, a
  modified indicator, "Also modified in" from an `inspect()` result
  shaped like `IConfigurationValue`, Reset, Copy ID / Copy as
  JSONC/YAML/TOML, `@modified @tag: @scope:room @id:` filters, and a
  "JSON view" that opens the scope's file.

**Validation path:**

1. Parse into `serde_json::Value` plus a pointer→span side table.
2. Run `jsonschema` (`default-features=false`) `iter_errors`.
3. Map `instance_path()` → span → line/col.
4. Deserialize each Content group with serde_path_to_error.

Invalid keys are dropped individually and fall back to the lower layer,
as with Zed's `fallible_options`. The file stays partly effective and
the errors are shown in the UI.

#### 4.6 Matrix account data and privacy

The spec says account data "will be synced between different devices"
and that the user alone may view it. It is **not end-to-end encrypted**:
the homeserver stores plaintext, and Synapse has an admin API that reads
users' account data. Room account data has no inheritance and also
reveals *which rooms* you customise.

Recommendations:

- **Sync is off by default.** Per-setting `sync` metadata.
  Application-scope settings are never synced: syncing Tor or proxy
  configuration would itself be a fingerprint.
- **Opt-in sync uses one encrypted blob.** Put an AEAD-encrypted blob in
  a single global type (e.g. `dev.kyubi.settings.v1`), never in per-room
  events. Store the key as an SSSS secret via
  `matrix_sdk::encryption::secret_storage::SecretStore::{put_secret, get_secret}`.
  There is no standard encrypted-account-data MSC; MSC4441 (an open PR)
  only gestures at an "account secret scoped for account data". Blob
  size and update timing still leak.
- **Separate keys and nonces per account** so blobs on different
  homeservers cannot be matched by ciphertext.
- **Merge on sync** with a VS Code-style three-way merge (local, remote,
  stored base) and ignored keys kept local.
- **Interop settings must be plaintext spec events.** Label them in the
  UI as "stored on your homeserver":
  - `m.push_rules` (server-managed)
  - `m.ignored_user_list`
  - `m.invite_permission_config` (v1.18)
  - `m.recent_emoji` (v1.18)
  - `m.media_preview_config` (marked added-in v1.20 in spec main; latest
    release is v1.19). Its global → room per-property resolution matches
    our Account → Room layers. Map our setting onto it and treat the
    room event as a Room-scope layer.

#### 4.7 Where Verus fits

Put the resolver in a small `kyubi_settings_core` crate with no I/O. It
works over `Seq<Layer>`, `Map(source: Path, Value)` ghost models and
`SettingMeta`, and its exec code uses `Vec`/`BTreeMap`; vstd has `map`,
`seq`, `hash_map` and `std_specs/btree`. Build it with Verus on its
pinned 1.100.0 toolchain and the rest with stable cargo. That this split
works smoothly is inferred, not tested. Properties worth proving:

1. **Precedence:** the result equals the value from the highest
   permitted layer defining the key, or the default.
2. **Scope non-interference:** for `max_scope = s`, the result does not
   depend on any layer narrower than `s`. In particular, room and space
   state, which other users control, cannot affect Application or
   Account-only settings. This is the key security property.
3. **Tighten-only:** for `TightenOnly` settings, the result is ⊑ every
   applied layer's value in the lattice.
4. **Policy dominance.**
5. **Edit/reset correctness:** after `Set(s, k, v)` with no higher layer
   defining `k`, resolve returns `v`; after `Remove`, it returns the
   next-lower layer's value.
6. **Parent-chain selection:** terminates (visited set plus depth cap),
   is deterministic (canonical, lowest room ID), and returns no
   duplicates.
7. **Conditional-block ordering:** matches the stated scope-major rule.

Do not try to verify parsers, CST editors or GPUI code. Fuzz and
property-test those instead.

### 5. Pitfalls

- If you take nothing else from Zed, take its fault tolerance: one bad
  key must not reset the whole file.
- VS Code's late application of language overrides is a well-known
  surprise. Pick one rule and show it in the UI.
- toml_edit loses spans on `into_mut()`.
- jsonschema's default features fetch remote `$ref`s.
- serde_yml must be avoided.
- The YAML round-trip story rests on one young crate.
- Space edges are attacker-influenced input.
- Never put MXIDs or room names in file names, schema IDs or log lines.

## Key facts

- VS Code ConfigurationScope enum: APPLICATION=1, MACHINE,
  APPLICATION_MACHINE, WINDOW, RESOURCE, LANGUAGE_OVERRIDABLE,
  MACHINE_OVERRIDABLE; IConfigurationPropertySchema adds scope,
  restricted, included, tags, ignoreSync, disallowSyncIgnore,
  enumItemLabels, keywords, editPresentation, order, policy,
  policyReference, experiment (read-source-or-docs)
  <https://github.com/microsoft/vscode/blob/979fd997b1919eb9f6b644c4370232d8b5b943b9/src/vs/platform/configuration/common/configurationRegistry.ts>
- VS Code consolidation: default.merge(application, user, workspace,
  memory), then folder, then .override(overrideIdentifier) on the
  consolidated model, then policy values set on top; objects deep-merge,
  primitives/arrays replace (read-source-or-docs)
  <https://github.com/microsoft/vscode/blob/main/src/vs/platform/configuration/common/configurationModels.ts>
- VS Code per-file scope allow-lists: APPLICATION_SCOPES,
  PROFILE_SCOPES,
  WORKSPACE_SCOPES=[WINDOW,RESOURCE,LANGUAGE_OVERRIDABLE,MACHINE_OVERRIDABLE],
  FOLDER_SCOPES=[RESOURCE,LANGUAGE_OVERRIDABLE,MACHINE_OVERRIDABLE];
  disallowed keys are filtered out at parse time
  (ConfigurationModelParser.shouldInclude); unscoped default is WINDOW
  (read-source-or-docs)
  <https://github.com/microsoft/vscode/blob/main/src/vs/workbench/services/configuration/common/configuration.ts>
- VS Code docs precedence: Default < User < Remote < Workspace <
  Workspace Folder < language-specific (default, user, remote,
  workspace, folder) < Policy; `[typescript][javascript]` workspace does
  not override '[javascript]' user (read-source-or-docs)
  <https://github.com/microsoft/vscode-docs/blob/main/docs/configure/settings.md>
- VS Code profiles cannot inherit settings from another profile
  (issue #188612); application-scope settings and keys in
  workbench.settings.applyToAllProfiles apply to all profiles;
  useDefaultFlags reuses default profile resources wholesale
  (read-source-or-docs)
  <https://github.com/microsoft/vscode-docs/blob/main/docs/configure/profiles.md>
- VS Code Settings Sync merges JSONC three-way:
  merge(originalLocalContent, originalRemoteContent, baseContent,
  ignoredSettings, resolvedConflicts, formattingOptions)
  (read-source-or-docs)
  <https://github.com/microsoft/vscode/blob/main/src/vs/platform/userDataSync/common/settingsMerge.ts>
- Zed SettingsStore::recompute_values order: default, extension, global,
  user (+release channel, OS) unless profile base=Default, active
  profile, server, then project dirs stacked by depth; Settings trait
  has from_settings(&SettingsContent) (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/42033befe68c1a73378a3fc15b8680715232090b/crates/settings/src/settings_store.rs>
- Zed MergeFrom: None ignored, Some merged recursively, structs/maps
  deep merge, scalars and Vec overwrite; exceptions ExtendingVec,
  SaturatingBool (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/settings_content/src/merge_from.rs>
- Zed language overrides are layer-major: each layer's defaults are
  merged into every existing language entry before that layer's
  language-specific settings (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/settings_content/src/language.rs>
- Zed settings UI is hand-authored (page_data.rs) with
  SettingField{pick, write} and FileMask USER|PROJECT|SERVER; settings
  crate license GPL-3.0-or-later (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/settings_ui/src/settings_ui.rs>
- Zed JSON edits use tree-sitter-json
  (settings_json::update_value_in_json_text) diffing old vs new
  serde_json::Value; parsing uses serde_json_lenient +
  serde_path_to_error; schema via schemars SchemaSettings::draft2019_09
  with DefaultDenyUnknownFields/AllowTrailingCommas
  (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/settings_json/src/settings_json.rs>
- Zed workspace patches notify to a zed-industries git fork (rev
  d842f16); crates/fs declares notify 9.0.0-rc.4 (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/Cargo.toml>
- schemars 1.2.3 (2026-10-12, MSRV 1.74): doc comments to
  title/description, #[schemars(extend("k"=v))], #[schemars(transform=...)],
  SchemaSettings::{draft07,draft2020_12,openapi3},
  Contract::{Deserialize,Serialize} (read-source-or-docs)
  <https://docs.rs/schemars/1.2.3/schemars/>
- jsonschema 0.63.2 (2026-11-26, MSRV 1.85): validator_for,
  Validator::iter_errors, ValidationError::instance_path() returns
  Location (JSON Pointer); default features include resolve-http,
  resolve-file, tls-aws-lc-rs (read-source-or-docs)
  <https://docs.rs/jsonschema/0.63.2/jsonschema/>
- jsonc-parser 0.34.0 (2026-09-27) cst feature: CstRootNode::parse,
  object_value_or_set, CstObject::append/insert/get,
  set_value/remove/replace_with, preserves all comments and whitespace
  (read-source-or-docs)
  <https://docs.rs/jsonc-parser/0.34.0/jsonc_parser/cst/index.html>
- serde_yml flagged RUSTSEC-2025-0068 (unsound, unmaintained, repo
  archived); libyml RUSTSEC-2025-0067; serde_yml 0.0.13 (2026-05-27) is
  a final deprecation shim (read-source-or-docs)
  <https://github.com/rustsec/advisory-db/blob/main/crates/serde_yml/RUSTSEC-2025-0068.md>
- serde_norway last release 0.9.42 on 2024-12-21; serde_yaml_ng last
  release 0.10.0 on 2024-05-26; serde_yaml 0.9.34+deprecated archived
  (read-source-or-docs) <https://crates.io/api/v1/crates/serde_norway>
- serde-saphyr 2.2.0 / 3.0.0-rc.1 (2026-11-18, MSRV 1.89): unsafe
  forbidden, built on granit-parser, Budget limits, Commented<T>,
  Spanned, optional miette/garde/validator (read-source-or-docs)
  <https://github.com/bourumir-wyngs/serde-saphyr>
- saphyr 0.4.1 (2026-11-25) provides MarkedYaml with pub span: Span
  (read-source-or-docs) <https://docs.rs/saphyr/0.4.1/saphyr/>
- yaml-edit 0.3.6 (2026-10-31, Apache-2.0, rowan-based) claims lossless
  parse/edit preserving comments and formatting (README only read)
  (read-source-or-docs) <https://github.com/jelmer/yaml-edit>
- toml 1.2.3 and toml_edit 0.25.21 (2026-11-25, spec 1.1.0): DocumentMut
  preserves comments; `Document<S>::parse` keeps spans; conversion to
  DocumentMut calls despan() (read-source-or-docs)
  <https://docs.rs/toml_edit/0.25.21/toml_edit/>
- figment 0.10.19 last release 2024-05-17 (merge/join/adjoin/admerge,
  find_metadata); figment2 0.11.5 fork; config 0.15.27 MSRV 1.88;
  schematic 0.21.3 MSRV 1.90 uses serde_norway (read-source-or-docs)
  <https://crates.io/api/v1/crates/figment>
- miette 7.6.0 (2025-04-27), ariadne 0.6.0 (2025-10-28; 2.0.0 yanked),
  codespan-reporting 0.13.1 (2025-10-22) (read-source-or-docs)
  <https://crates.io/api/v1/crates/miette>
- notify 9.0.0 and notify-debouncer-full 0.8.0 released 2026-11-21 with
  MSRV 1.91; notify 8.2.1 MSRV 1.85; debouncer-full 0.7.0 MSRV 1.85
  (read-source-or-docs)
  <https://crates.io/api/v1/crates/notify/versions>
- matrix-sdk 0.20.0 (2026-11-25) requires Rust 1.96; current Rust stable
  is 1.100.1 (2026-11-25); Verus pins toolchain 1.100.0
  (read-source-or-docs)
  <https://static.rust-lang.org/dist/channel-rust-stable.toml>
- Matrix account data: synced across devices, global or per-room, no
  inheritance from global to room; servers reject setting m.fully_read
  and m.push_rules (read-source-or-docs)
  <https://github.com/matrix-org/matrix-spec/blob/main/content/client-server-api/modules/account_data.md>
- m.media_preview_config (added-in v1.20 in spec main; latest release
  v1.19 2026-07-08) resolves room account data per property over global,
  default 'on'; m.invite_permission_config and m.recent_emoji added in
  v1.18 (read-source-or-docs)
  <https://github.com/matrix-org/matrix-spec/blob/main/content/client-server-api/modules/media_preview_config.md>
- m.space.parent valid only if matching m.space.child exists or sender
  has PL to send m.space.child in parent; multiple canonical parents
  resolved by lowest room ID; loops must be tolerated
  (read-source-or-docs)
  <https://github.com/matrix-org/matrix-spec/blob/main/content/client-server-api/modules/spaces.md>
- matrix-sdk 0.20.0 exposes Account::{account_data, set_account_data,
  set_account_data_raw}, Room::{account_data, set_account_data},
  SecretStore::{get_secret, put_secret} (read-source-or-docs)
  <https://docs.rs/matrix-sdk/0.20.0/matrix_sdk/>
- No standardized encrypted account data mechanism; MSC4441 (open)
  mentions an account secret scoped for account data
  (search-snippet-only)
  <https://github.com/matrix-org/matrix-spec-proposals/pull/4441>
- vstd provides map, seq, set, hash_map and std_specs (btree, hash, vec)
  for verified resolver code (read-source-or-docs)
  <https://github.com/verus-lang/verus/tree/main/source/vstd>
- YAML language-server '# yaml-language-server: $schema=' and taplo
  '#:schema' directives for editor schema association (inferred)
  <https://taplo.tamasfe.dev/>

## Open questions

- Does yaml-edit 0.3.6 reliably round-trip comments under set/remove on
  nested mappings, flow style and anchors? A prototype and property test
  is needed before committing to YAML write support.
- Toolchain: pin the project to Rust ~1.100 (needed by matrix-sdk 0.20
  and Verus), or stay on 1.90 with older crates? matrix-sdk 0.20 cannot
  build on 1.90.
- How should the user's space ordering (MSC3230 or equivalent) be read
  for the primary-parent tie-break, and should space-scoped settings
  require explicit local confirmation of the room-to-space binding?
- Should profiles be global per window, or may an account select a
  default profile when several accounts are visible in one tiled window?
- Does the Verus-verified resolver crate build alongside the
  stable-cargo workspace without friction (separate toolchain, vstd
  version pinning, CI)? Untested.
- Exact Synapse/other homeserver admin APIs that expose account data
  were seen only in a search snippet (synapse#11538); confirm before
  citing in user-facing privacy text.
- Is m.media_preview_config v1.20 released by implementation time, or
  should the unstable MSC4278 prefix be supported too?
- Whether to accept flat dotted keys and nested objects in all formats
  or standardize on one, given the duplicate/conflict diagnostics this
  requires.
