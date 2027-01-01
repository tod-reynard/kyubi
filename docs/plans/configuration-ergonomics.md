# Plan: configuration ergonomics — XDG, CLI overrides, TOML default, schemas and editor lint

Status: **proposed** (researched 2026-12-09). Complements the existing
settings architecture in [configuration.md](../configuration.md) (built
in M3). No code depends on these changes yet. Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans).

## What is already built vs what is missing

Inspected `crates/kyubi/src/main.rs`, `crates/kyubi/src/config.rs`,
`crates/kyubi-core/src/dirs.rs`, `crates/kyubi-settings/src/`, and
[configuration.md](../configuration.md) on **2026-12-09**:

| Requirement | Current built state (M3–M6) | Gap to close |
|---|---|---|
| **XDG Base Directory standard** | Uses `directories` 6.0.0 (`ProjectDirs::from("", "", "kyubi")` at `crates/kyubi/src/main.rs:200`). Follows XDG on Linux (`$XDG_CONFIG_HOME/kyubi`, etc.), **ignores** `XDG_*` on macOS (`~/Library/Application Support`) and Windows (`%APPDATA%`). | Support XDG across platforms: honor explicit `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME` (and `XDG_STATE_HOME` if used) on *all* OSes, and decide whether macOS defaults to XDG (`~/.config/kyubi`, like `etcetera`'s `choose_base_strategy`) vs native. |
| **CLI path override flags** | Only `--data-root <dir>` exists (`main.rs:133`), placing `config/`, `data/` and `cache/` under one root (plus dev-only `KYUBI_DATA_ROOT`, D26/DR-2). | Add granular CLI overrides: `--config-dir <dir>`, `--data-dir <dir>`, `--cache-dir <dir>`, and `--config <file>` (override application settings file directly). |
| **TOML as default format** | `toml_edit` 0.25.21 reader + lossless editor are built and pass 256 lossless property tests, **but** `advanced.files.new_file_format` defaults to **`jsonc`** (`main.rs:240`, `configuration.md:1122`), and `kyubi config defaults` outputs JSON only. | Switch default `advanced.files.new_file_format` to **`toml`** (keeping JSONC and YAML equal citizens per D9/D40), and add `--format toml\|json\|yaml` (defaulting to `toml`) on `kyubi config defaults`. |
| **JSON Schema for every format** | `kyubi config schema` (`schemars` 1.2.3, draft 2020-12) writes `application`, `profile`, `account` and `policy` schemas to `<config>/schemas/`; `new_file` writes `#:schema` (TOML), `"$schema"` (JSONC) and `# yaml-language-server` (YAML) relative headers. | Auto-write/refresh schemas on startup when the registry hash changes; generate missing `keymap.schema.json`, `theme.schema.json` and `layout.schema.json`; add `kyubi config schema --print <kind>` and `--out <dir>`. |
| **CLI validation for editors (`:make`)** | `kyubi config check [--format text\|json] [--scope <scope>]` runs parse + normalize + `kyubi-core` scope checks + `jsonschema` 0.63.2 + per-key deserialize and prints `file:line:column: severity[code]: message` (exit 0/1/2). | Currently validates **only the installed store** under `<config>` with paths relative to `<config>`. Add standalone file paths (`kyubi config check path/to/file.toml`), `--stdin`, `--kind`, `--strict`, cwd/caller-relative paths, `--format compact\|pretty\|json`, and documented Vim `:make` / `errorformat` integration. |

## 1. XDG Base Directory resolution and CLI path overrides

Checked `directories` 6.0.0 and `etcetera` 0.11.0 (crates.io
**2026-12-09**: `MIT OR Apache-2.0`, MSRV 1.87.0, 54M recent downloads):

- **`directories` 6.0.0** deliberately rejects XDG on macOS and Windows
  (`dirs-dev/directories-rs#47`).
- **`etcetera` 0.11.0** explicitly supports `Xdg`, `Apple` and `Windows`
  strategies (`choose_base_strategy()` uses XDG on Linux and macOS, and
  Windows Known Folders on Windows; `Xdg` works on every OS).
- **Proposed cross-platform directory rule (verified in
  `kyubi-core::dirs`):** For each directory (`config`, `data`, `cache`),
  resolve in strict precedence order:
  1. Specific CLI flag: `--config-dir <dir>` / `--data-dir <dir>` /
     `--cache-dir <dir>` (and `--config <file>` overrides only the
     application scope file path).
  2. All-in-one CLI flag: `--data-root <dir>` (maps to `<dir>/config`,
     `<dir>/data`, `<dir>/cache`, keeping existing automation/test
     isolation).
  3. Dev-only `KYUBI_DATA_ROOT` (kept development-build only per D26 /
     `DR-2`).
  4. Explicit XDG environment variable (`XDG_CONFIG_HOME`,
     `XDG_DATA_HOME`, `XDG_CACHE_HOME`),
     **honoured on Linux, macOS and Windows** whenever set to a
     non-empty absolute path (matching XDG Base Directory spec
     §"Environment variables": relative paths in `XDG_*` are ignored!).
  5. Platform default:
     - **Linux / BSD:** `~/.config/kyubi`, `~/.local/share/kyubi`,
       `~/.cache/kyubi`.
     - **macOS:** `~/.config/kyubi` for config (user-edited dotfiles,
       matching `etcetera`'s recommendation for text-configured apps),
       and either XDG `~/.local/share/kyubi` + `~/.cache/kyubi` or
       native `~/Library/Application Support/kyubi` +
       `~/Library/Caches/kyubi` (Time Machine excludes `Library/Caches`
       by default, not `~/.cache` — Candidate Question 1).
     - **Windows:** native `%APPDATA%\kyubi\config`,
       `%APPDATA%\kyubi\data`, `%LOCALAPPDATA%\kyubi\cache` unless
       `XDG_*` is set (or opt-in XDG everywhere; note Windows ACL
       hardening in `kyubi-platform` still applies identically).
- **No env vars for network routing (D20):** XDG env vars locate local
  files only; they never touch proxies, Tor settings or homeservers.
- **`kyubi config path`** prints the resolved directories, every active
  override source (`--config-dir`, `XDG_CONFIG_HOME`, `default`), and
  each scope file's path.

## 2. TOML as the preferred / default format

- Change `advanced.files.new_file_format` default from `jsonc` to
  **`toml`** in `docs/configuration.md`, `kyubi-settings` and
  `crates/kyubi/src/main.rs:240`.
- Why TOML works best as Kyubi's default:
  - Native `#` comments, no quoting boilerplate, no trailing-comma
    syntax traps, and zero `null` ambiguity (matches
    `configuration.md`'s "no `null`" rule directly).
  - `toml_edit` 0.25.21 already passes Kyubi's 256-case byte-level
    lossless edit property test (`toml_edits_are_lossless`).
  - Clean ergonomics for tables (`[privacy]`), per-room tables
    (`[rooms."!id:host"]`), condition blocks (`["[dm]"]`), themes and
    keybinding rule arrays (`[[keymap.bindings]]`).
  - First-class editor completion and diagnostics via **Taplo** reading
    the `#:schema ./schemas/application.schema.json` first-line
    directive.
- **JSONC and YAML remain equal citizens (D9, D40):** existing
  `settings.jsonc` or `settings.yaml` files keep loading and editing
  unchanged; only newly created files default to `.toml` unless
  `advanced.files.new_file_format` says otherwise.
- Update `kyubi config defaults` to accept `--format toml|json|yaml`
  (default `toml`), and finish
  `kyubi config convert <scope> --to toml|jsonc|yaml`.

## 3. JSON Schemas for every format and editor setup

All three formats (TOML, JSONC, YAML) parse into the same canonical tree
and validate against the **same** JSON Schema draft 2020-12 files
generated from Rust types (`schemars` 1.2.3, validated in-process by
`jsonschema` with `default-features = false` — currently `0.63.2`
locked, `0.65.0` latest on crates.io 2026-12-09).

Close the remaining schema gaps from
[configuration.md](../configuration.md#json-schemas):

1. **Complete schema set in `<config>/schemas/`:**
   - `application.schema.json`, `profile.schema.json`,
     `account.schema.json`, `policy.schema.json` (already built).
   - Add `keymap.schema.json` (generated from registered GPUI actions +
     argument schemas + context names), `theme.schema.json` (from
     [runtime-theming.md](runtime-theming.md)), and
     `layout.schema.json`.
2. **Startup refresh by hash:** write or update
   `<config>/schemas/*.json` on startup only when the registry's BLAKE3
   digest changed, keeping the file watcher silent on normal starts.
3. **Portable schema export:**
   - `kyubi config schema` (writes to `<config>/schemas/`)
   - `kyubi config schema --out <dir>` (write into a dotfiles repo or CI
     directory)
   - `kyubi config schema --print <application|profile|account|policy|keymap|theme|layout>`
     (emit one schema on stdout for editor pipes or scripts)
4. **Relative schema directives stay default** (zero usernames in
   paths):
   - TOML (Taplo / Even Better TOML / Neovim `taplo` / Helix / Zed):
     `#:schema ./schemas/application.schema.json`
   - JSONC (VS Code / `vscode-json-language-server`):
     `"$schema": "./schemas/application.schema.json"`
   - YAML (`yaml-language-server`):
     `# yaml-language-server: $schema=./schemas/application.schema.json`

## 4. Direct CLI file validation and Vim `:make` integration

Extend `kyubi config check` (`crates/kyubi/src/config.rs`) so any text
editor, pre-commit hook or dotfile CI job can lint arbitrary files
directly against the full Kyubi pipeline (syntax + normaliser +
`kyubi-core` scope rules + JSON Schema + per-key deserialisation):

### Proposed CLI interface

```text
kyubi config check [OPTIONS] [FILE...]
```

- **No `FILE` arguments:** validates the active `<config>` store (as
  built today, honoring `--config-dir`, `--config`, `--data-root`, and
  `XDG_CONFIG_HOME`).
- **One or more `FILE` arguments:** validates *only* those files in
  isolation, without touching the user's live config directory or
  requiring accounts/GUI/network.
  - Infers `--kind` (`application`, `profile`, `account`, `policy`,
    `keymap`, `theme`, `layout`) from filename/parent path when obvious
    (e.g. `keymap.toml` -> `keymap`, `policy.toml` -> `policy`,
    `themes/*.toml` -> `theme`, `profiles/*/settings.*` -> `profile`,
    `accounts/*/settings.*` -> `account`, `settings.*` ->
    `application`), or lets the caller pass `--kind <kind>` explicitly.
  - Infers format from extension (`.toml`, `.jsonc`, `.yaml`, `.yml`),
    overridable with `--lang toml|jsonc|yaml`.
- **`--stdin` (with `--kind` and `--lang`, plus optional `--path-hint`
  for display):** validates an unsaved editor buffer over stdin for
  Neovim `nvim-lint`, Emacs `flymake`, or ALE.
- **`--strict`:** exits non-zero on warnings too (such as unknown keys
  or deprecated keys), useful in dotfile CI.
- **Exit codes:** `0` valid (or warnings only without `--strict`), `1`
  validation errors (or warnings under `--strict`), `2` CLI usage / I/O
  error.

### Output formats (`--format`)

| Format | Example line / output | Intended consumer |
|---|---|---|
| `compact` (default when stdout is not a TTY; alias `vim` / `gnu`) | `settings.toml:14:9: error[settings::type]: expected boolean, found string` | Vim `:make`, Neovim quickfix, Emacs `compilation-mode`, Helix, VS Code problem matchers, grep-style pipelines. Prints paths **as passed on the CLI** (or relative to cwd) so `:make` jumps straight to the file regardless of working directory! |
| `pretty` (default on interactive TTY, once `miette` 7.6.0 is wired) | Coloured source snippet with underlined span, error code, and suggested fix | Human terminal inspection |
| `json` | Structured JSON array with `file`, `line`, `column`, `end_line`, `end_column`, `byte_range`, `severity`, `code`, `message`, optional `fix` | Scripts, custom LSP/linter wrappers, agents |
| `sarif` (optional later) | SARIF 2.1.0 | GitHub Code Scanning / IDE diagnostic panels |

### Ready-to-use Vim / Neovim `:make` integration

Checked against Vim's `runtime/doc/quickfix.txt` (`%f`, `%l`, `%c`,
`%t`, `%m`) on **2026-12-09**:

```vim
" Validate the current Kyubi config file with :make
setlocal makeprg=kyubi\ config\ check\ --format\ compact\ %:S
setlocal errorformat=%f:%l:%c:\ %t%*[^:]:\ %m
```

- `%t` reads the leading letter of `error[...]`, `warning[...]`, or
  `info[...]` (`e`, `w`, `i`), so Vim populates the quickfix list with
  exact file, 1-based line, 1-based character column, severity type, and
  code + message.
- Adding a small `:KyubiCheck` / `compiler/kyubi.vim` snippet in
  `docs/configuration.md` makes setup one line.

## Phased delivery

1. **Phase 1 — Switch default to TOML + standalone
   `kyubi config check <file>`:** flip `new_file_format` default to
   `FileFormat::Toml` (`main.rs:240` and `configuration.md`), add
   `--format toml|json|yaml` to `config defaults`, extend
   `kyubi config check` with positional `[FILE...]`, `--kind`, `--lang`,
   `--stdin`, `--strict`, caller-path output and
   `--format compact|json`, and add unit tests pinning exact Vim
   `errorformat` parsing.
2. **Phase 2 — Cross-platform XDG + granular CLI path flags:** extend
   `kyubi-core::dirs` (`DR-1`..`DR-6`) for `--config-dir`, `--data-dir`,
   `--cache-dir`, `--config <file>`, and explicit `XDG_*` env vars on
   all OSes (evaluating `etcetera` 0.11.0 vs direct `XDG_*` checks over
   existing `directories` 6.0.0), and update `kyubi config path`.
3. **Phase 3 — Complete schemas + startup refresh + `miette` pretty
   mode:** wire startup hash-gated schema writes, add
   `keymap.schema.json`, `theme.schema.json`, `layout.schema.json`,
   `--print`/`--out` flags, and `miette` 7.6.0 (`Apache-2.0`, MSRV
   1.70.0) for `--format pretty`.

## Candidate open questions

Not yet assigned `Q`-numbers in
[open-questions.md](../open-questions.md):

1. On **macOS**, when `XDG_*` env vars are *unset*, should Kyubi default
   to `~/.config/kyubi` (XDG, convenient for dotfiles) while keeping
   caches in `~/Library/Caches/kyubi` (Time Machine excluded), or pure
   XDG for all three, or native Apple dirs unless `XDG_*` is set?
2. On **Windows**, when `XDG_CONFIG_HOME` is unset, keep
   `%APPDATA%\kyubi` while honouring explicit `XDG_*` env vars if the
   user sets them?
3. Confirm switching `advanced.files.new_file_format` default from
   `jsonc` to `toml` (updates `configuration.md` and
   `crates/kyubi/src/main.rs`).
4. Should `kyubi config check` default to `compact` everywhere (so piped
   and interactive output stay identical unless `--format pretty` is
   passed), or auto-switch to `pretty` on a TTY?

## Sources checked (2026-12-09)

- Codebase: `crates/kyubi/src/main.rs:133-242`,
  `crates/kyubi/src/config.rs`, `crates/kyubi-core/src/dirs.rs`,
  `crates/kyubi-settings/src/store.rs`,
  [docs/configuration.md](../configuration.md),
  [docs/architecture.md](../architecture.md#on-disk-layout).
- Crates.io API (2026-12-09): `etcetera` 0.11.0 (`MIT OR Apache-2.0`,
  MSRV 1.87.0), `directories` 6.0.0 (`MIT OR Apache-2.0`), `miette`
  7.6.0 (`Apache-2.0`, MSRV 1.70.0), `schemars` 1.2.3 (`MIT`, MSRV
  1.74), `jsonschema` 0.65.0 (`MIT`, MSRV 1.85.0; `0.63.2` locked).
- Docs: `etcetera` docs (<https://docs.rs/etcetera/latest/etcetera/>),
  `directories` docs
  (<https://docs.rs/directories/latest/directories/struct.BaseDirs.html>),
  Vim quickfix `errorformat`
  (<https://github.com/vim/vim/blob/b8b7df29/runtime/doc/quickfix.txt>).
