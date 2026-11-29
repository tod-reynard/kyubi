# Research: Rust formatting-style (2026-11-28)

> Research record made on 2026-11-28 by a research agent, while the
> design docs were being written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Formatting and house style for kyubi (Rust 1.100, edition 2024)

Everything below was checked on 2026-11-28 against primary sources: the
rust-lang/rust tree at tag `1.100.0`, which vendors rustfmt
(`src/tools/rustfmt`, package `rustfmt-nightly` 1.11.0) and the Style
Guide (`src/doc/style-guide`); verusfmt at tag `v0.7.4`; cargo-verus at
the pinned Verus tag `release/0.2026.11.22.1ce6a59`; the crates.io,
PyPI, npm and GitHub release APIs; and the Clippy lint index at
`clippy.rust-lang.org/rust-1.100.0/`. Each claim is labelled
**[verified]** (I read the source or docs) or **[inferred]**. Nothing
was installed. rustfmt is not installed on the dev machine's current
stable 1.90 toolchain (`cargo fmt` reports the component missing), so no
formatter behaviour here was tested by running it.

---

### 1. "Is there a black for Rust?" Yes: rustfmt

rustfmt is the official formatter. It ships as a rustup component, and
its default output is the Rust Style Guide. The guide says the benefits
come "by using a community-consistent formatting, typically by using a
formatting tool's default settings" [verified, style-guide README]. The
equivalents of black's commands:

| black | Rust |
|---|---|
| `black .` | `cargo fmt` |
| `black --check .` | `cargo fmt --check` (exit code 1 if changes are needed) [verified, rustfmt README] |
| `pyproject.toml [tool.black]` | `rustfmt.toml` or `.rustfmt.toml` |
| black's yearly stable style | **style editions** (RFC 3338), tied to Rust editions |

**Installation [verified].** kyubi's `rust-toolchain.toml` (D1) lists
`components = ["rustfmt", "clippy"]`, so rustup installs rustfmt along
with the pinned 1.100.0 toolchain. The manual form is
`rustup component add rustfmt`. Agents should not
`cargo install rustfmt`: that crate is the stale `rust-lang-nursery`
package.

**What `cargo fmt` formats [verified, cargo-fmt `main.rs` at 1.100.0]:**

- With no flags, run from the workspace root, it formats every workspace
  member. Run from a member directory, it formats only that member.
- `--all` means "format all packages,
  *and also their local path-based dependencies*". It can therefore
  reformat a vendored or path-patched crate outside the workspace. Do
  not use `--all` by reflex.
- It passes `--edition` to rustfmt for each target, taking it from
  `Cargo.toml`.
- kyubi has a second workspace in `tor/` (D5). A root `cargo fmt` does
  **not** format it. It needs
  `cargo fmt --manifest-path tor/Cargo.toml`.

**Config discovery [verified, `config/mod.rs`].** rustfmt starts in the
file's directory and walks up through the parents. In each directory it
checks `.rustfmt.toml` first, then `rustfmt.toml`. The first file found
wins outright: files are not merged. Only if no project file exists does
it fall back to the home directory, then `<config_dir>/rustfmt/`. One
root `rustfmt.toml` therefore covers both `crates/` and `tor/`. Never
create both spellings, because `.rustfmt.toml` silently shadows the
other. `rustfmt --print-config current <path>` prints the effective
config [verified, `bin/main.rs`].

### 2. Style editions versus the language edition

- `edition` controls **parsing only**. When `rustfmt` is run directly,
  it defaults to **2015** [verified, Configurations.md].
- `style_edition` controls **formatting rules**. It is stable and
  inferred from `edition` when unset. Bare `rustfmt` defaults to style
  2015, while `cargo fmt` infers it from `Cargo.toml`. Configurations.md
  recommends setting it explicitly to keep the two consistent
  [verified]. An explicit `style_edition` in the toml takes precedence
  over inference from a CLI `--edition` [verified,
  `default_for_possible_style_edition`].
- Stable values are `"2015"`, `"2018"`, `"2021"` and `"2024"`. `"2027"`
  is an unstable value [verified].
- The 2024 style edition changes sorting to version-sort
  (`NonZeroU8, NonZeroU16, NonZeroU32, NonZeroU64`), puts uppercase
  before lowercase (`use std::io::{self, Read, Write, stdout};`), and
  sorts raw identifiers by their name rather than by `r#` [verified,
  edition guide pages rustfmt-style-edition, rustfmt-version-sorting,
  rustfmt-raw-identifier-sorting].
- **Trap:** `editions.md` in the Style Guide at tag 1.100.0 still says
  the 2024 style edition "is currently nightly-only and may change
  before the release of Rust 2024". That text is stale. Rust 2024 became
  stable in 1.85.0 (2025-02-20) [verified, RELEASES.md], and
  `style_edition` is marked "Stable: Yes".
- `version = "One"/"Two"` is deprecated and unstable. `"Two"`
  corresponds to `style_edition = "2024"` [verified].

### 3. Stable versus nightly-only options at rustfmt 1.11.0 (Rust 1.100.0)

From Configurations.md at tag 1.100.0 [verified]:

**Stable:** `max_width` (100), `use_small_heuristics`
(`Default`/`Off`/`Max`), the individual width knobs (`fn_call_width`,
`attr_fn_like_width`, `struct_lit_width`, `struct_variant_width`,
`array_width`, `chain_width`, `single_line_if_else_max_width`,
`single_line_let_else_max_width`), `newline_style`
(`Auto`/`Native`/`Unix`/`Windows`), `edition`, `style_edition`,
`reorder_imports` (default `true`), `reorder_modules`, `hard_tabs`,
`tab_spaces`, `merge_derives`, `use_field_init_shorthand`,
`use_try_shorthand`, `remove_nested_parens`, `match_arm_leading_pipes`,
`match_block_trailing_comma`, `force_explicit_abi`, `hex_literal_case`,
`fn_params_layout` (`fn_args_layout` is its deprecated alias),
`short_array_element_width_threshold`, `disable_all_formatting`.

**Nightly-only:** `imports_granularity` (#4991), `group_imports`
(#5083), `imports_layout`, `imports_indent`, `merge_imports`,
`format_code_in_doc_comments` (#3348), `doc_comment_code_block_width`,
`wrap_comments` (#3347), `comment_width`, `normalize_comments` (#3350),
`normalize_doc_attributes`, `format_strings`, `format_macro_matchers`,
`format_macro_bodies`, `skip_macro_invocations`,
`error_on_line_overflow`, `error_on_unformatted`, `reorder_impl_items`,
`brace_style`, `control_brace_style`, `trailing_comma`,
`trailing_semicolon`, `where_single_line`,
`struct_field_align_threshold`, `enum_discrim_align_threshold`,
`blank_lines_*`, `ignore`, `required_version`, `unstable_features`,
`version`, `float_literal_trailing_zero`, `indent_style`, and others.

**What happens if you set an unstable option on stable [verified,
`config_type.rs`].** rustfmt prints
`Warning: can't set `imports_granularity =
Crate`, unstable features are only available in nightly channel.` and
ignores the option. A stable option given an unstable value (for example
`style_edition = "2027"`) produces "unstable variants are only available
in nightly channel" and is also ignored. These are warnings, not errors.
As a result, `cargo fmt --check` passes while the config silently does
nothing, and every run from rust-analyzer and verusfmt adds stderr noise
[inferred from source]. On nightly, all options are allowed [verified].

### 4. Recommended `rustfmt.toml` for kyubi (stable-only)

```toml
# Stable options only (Rust 1.100). Nightly-only options are ignored with a warning.
edition = "2024"        # parsing when rustfmt is run directly or by verusfmt
style_edition = "2024"  # formatting rules; otherwise bare rustfmt uses 2015
newline_style = "Unix"  # matches .gitattributes `* text=auto eol=lf`
```

Reasons:

- `edition` and `style_edition` make `rustfmt file.rs`, rust-analyzer
  and verusfmt agree with `cargo fmt`. These are rustfmt's own two tips
  [verified, README]. Zed's repository uses exactly these two lines
  [verified, zed `rustfmt.toml`].
- `newline_style = "Unix"`: `.gitattributes` is `* text=auto eol=lf`
  [verified, repo file], so checkouts on Windows are LF. `Auto`, the
  default, keeps whatever a file already has, so a CRLF file created by
  a Windows editor would pass `cargo fmt --check`. `Unix` forces LF.
  **Never use `Native`**: on Windows it writes CRLF and fights the
  `eol=lf` attribute [inferred from the option docs].
- Leave everything else at the defaults: `max_width = 100` and
  `use_small_heuristics = "Default"`. `Max` (which rust-lang/rust uses)
  packs GPUI builder chains onto single 100-column lines. The default
  breaks a chain longer than 60 columns into one call per line, which
  gives better diffs and matches Zed, the code agents will copy GPUI
  patterns from [inferred]. `use_field_init_shorthand = true` is stable
  but redundant: Clippy's `redundant_field_names` is a warn-by-default
  style lint [verified group].

### 5. Nightly `cargo +nightly fmt` for import options: recommend against

- D1 promises one toolchain. A nightly formatter adds a second toolchain
  that must be pinned as `nightly-YYYY-MM-DD`, or the output drifts with
  each nightly [inferred].
- The normal formatting paths keep calling stable rustfmt: rust-analyzer
  format-on-save, verusfmt (which runs `rustfmt` from PATH), and
  `cargo verus fmt` [verified, verusfmt `rustfmt.rs`]. With the options
  in `rustfmt.toml`, each of those prints the warning and applies
  nothing. The editor's output and CI's output would then differ
  [inferred].
- Both options have been unstable for years (tracking issues #4991
  and #5083).
- Most of the benefit is available without them. rust-analyzer's
  auto-import already groups std, external crates and `crate::`
  [verified, `ImportGroup` enum], and its granularity can be set in a
  committed `rust-analyzer.toml` (section 9). rustfmt on stable sorts
  within groups and never merges groups [verified, style guide].
- For comparison, rust-lang/rust itself uses
  `imports_granularity = "Module"` and
  `group_imports = "StdExternalCrate"` [verified, root `rustfmt.toml`].
  kyubi adopts those two conventions **by hand**, without the formatter
  enforcing them.

### 6. Macros: what rustfmt leaves alone, and combining it with verusfmt

**rustfmt [verified, `macros.rs`].** For a brace-delimited macro call
(`verus! { ... }`), rustfmt puts a space between `name!` and `{`, then
skips "modifying anything in between the braces". It may re-indent the
body to keep its layout relative to the new indent
(`trim_left_preserve_layout`). Parenthesised and bracketed macros
(`format!`, `vec!`, gpui's `actions!(ns, [A, B])`) are formatted when
their arguments parse as Rust. Most GPUI view code is builder methods,
which rustfmt formats normally. The macros gpui-pre 0.3.14 exports are
`actions`, `register_action`, `text` and the `*_style_methods` family
[verified, docs.rs list]. rustfmt can also leave a statement or chain
unformatted *without reporting it*, typically because of a long string
literal. The fix is to extract a local or split the string [verified:
the `error_on_line_overflow` docs describe this, and that option is
nightly-only].

**verusfmt 0.7.4** (crates.io max version, released
2026-09-26) [verified]:

- It formats inside `verus!{}` and, unless `--verus-only` is given, runs
  `rustfmt` on the rest of the file. It does this by replacing each
  macro with `verus!{}`, piping the file through
  `rustfmt --emit=stdout --edition=<E> --config-path <tmp>`, and
  splicing the bodies back in [verified, `src/rustfmt.rs`].
- It finds the nearest `.rustfmt.toml` or `rustfmt.toml` above the file
  and passes its contents along [verified, `main.rs`].
- **`--edition` defaults to `"2021"`** [verified]. Always pass
  `--edition 2024`. Otherwise rustfmt parses as 2021, although
  formatting still follows the toml's `style_edition = "2024"`.
- `--check` prints a unified diff and fails. With no files given it
  reads stdin and writes stdout (since 0.7.3). It takes files, not
  directories. `#[verusfmt::skip]` opts an item out. It never sorts
  `use` declarations ("non-future work"), so keep `use` items
  **outside** `verus!` where rustfmt sorts them.
- Its output has changed between releases (0.7.0 changed `return ;` to
  `return;`). Pin the exact version:
  `cargo install verusfmt --version 0.7.4`. On 1.100, `cargo install`
  uses the packaged lockfile by default and `--locked` is a no-op
  [verified, RELEASES 1.100.0 Cargo]. Verus's own CI installs the
  *latest* verusfmt [verified, verus `ci.yml`].

**`cargo verus fmt` exists in the pinned Verus release** [verified,
cargo-verus `cli.rs` and `subcommands.rs` at
`release/0.2026.11.22.1ce6a59`]. It is the cleanest way to keep the two
formatters from fighting:

- It runs `cargo metadata` and splits the packages. A package with a
  `[package.metadata.verus]` table (unless it sets `fmt-as-rust = true`)
  gets `verusfmt` on every `.rs` file under the package root. Every
  other package gets
  `cargo fmt --manifest-path (source: its Cargo.toml)`.
- Flags: `--check`, `-p`, `--all` ("all workspace packages", with none
  of `cargo fmt --all`'s path-dependency behaviour), `--manifest-path`,
  and `-- (source: verusfmt args)`. The `VERUSFMT` environment variable
  overrides the binary.
- No file goes through both tools, and verusfmt's rustfmt pass uses the
  same `rustfmt.toml` and, run from the repo root, the same pinned
  1.100.0 rustfmt via the rustup proxy [inferred].

Proposed recipes (the existing justfile already uses `sh`):

```just
# Format Rust (rustfmt; verusfmt inside verus! in verified crates) and TOML.
fmt:
    cargo verus fmt --all -- --edition 2024
    cargo verus fmt --all --manifest-path tor/Cargo.toml -- --edition 2024
    tombi format --offline

# Fail on any unformatted file. Part of `just check`.
fmt-check:
    verusfmt --version | grep -q ' 0.7.4' || (echo 'verusfmt 0.7.4 required' >&2; exit 1)
    cargo verus fmt --check --all -- --edition 2024
    cargo verus fmt --check --all --manifest-path tor/Cargo.toml -- --edition 2024
    tombi format --check --offline

check: fmt-check skills-check   # plus lint/test/verify as they land
```

If Verus is not installed yet, this fallback is equivalent:

```sh
cargo fmt && cargo fmt --manifest-path tor/Cargo.toml
git grep --untracked -lz -e 'verus!' -- '*.rs' | xargs -0 -r verusfmt --edition 2024
```

The two passes cannot undo each other. rustfmt does not touch the inside
of `verus!` (it only re-indents), and verusfmt's outside pass *is*
rustfmt with the same config [inferred from both sources]. If a check
ever flips back and forth, compare `rustfmt --print-config current`
against the toml verusfmt used.

Open risk [inferred]: verusfmt 0.7.4 predates the Verus release by two
months and may not parse newer Verus syntax. If it fails, update both
together, as D1 does for the toolchain.

### 7. Cargo.toml and other TOML files: Tombi

| Tool | Status (2026-11-28) |
|---|---|
| **Tombi** | v1.11.3, released 2026-11-16; active, about 1.2k stars. Formatter, linter and LSP; "originally designed as a uniform formatter inspired by Black" [verified]. |
| Taplo | Last release 0.10.0 on 2025-05-23; last commit 2026-07-28 [verified]. Effectively unreleased for 18 months. |
| cargo-sort | 2.1.5, released 2026-11-19; active, but it only sorts dependencies and tables, and its README warns `--format` "may result in improperly formatted toml" [verified]. |

**Recommendation: Tombi.**

- Install it with `uvx tombi` (PyPI 1.11.3), npm `tombi` 1.11.3, or the
  GitHub release binary [verified]. The crates.io `tombi-cli` is a 0.0.1
  placeholder from March 2025 [verified]. Do not `cargo install` it.
- Commands: `tombi format`, `tombi format --check`, and `tombi lint`
  [verified].
- It auto-sorts using the SchemaStore Cargo schema. Dependency tables,
  `[workspace.dependencies]` and `[lints]` are version-sorted, which
  matches the Style Guide. `[package]` keys follow schema order:
  `name, version, authors, edition, rust-version, description, …`
  [verified from the schema's `x-tombi-table-keys-order`]. That differs
  slightly from the Style Guide, which puts `description` last. Accept
  the tool's order.
- Tombi fetches schemas over the network by default. It also embeds a
  schema subset (`tombi://www.schemastore.org/cargo.json`), and
  `--offline` exists [verified]. For a privacy-first project, pin the
  embedded catalog:

```toml
# tombi.toml (repo root only; the docs warn that nested configs make the CLI and LSP disagree)
[format.rules]
indent-width = 4      # Style Guide: same indentation as Rust
line-width = 100      # Style Guide: same width as Rust; Tombi's default is unlimited
line-ending = "lf"

[schema.catalog]
paths = ["tombi://www.schemastore.org/api/json/catalog.json"]
```

The Cargo schema declares TOML v1.1.0. Cargo has parsed TOML 1.1 since
1.94 [verified]. Other tools that read the manifests may not, so keep
manifests to TOML 1.0 syntax [inferred].

**Markdown:** do not adopt a formatter yet. The docs are hand-wrapped
prose with Mermaid and wide tables, and a rewrapping formatter would
churn every file. If one is wanted later, use dprint's Markdown plugin
(dprint 0.65.0), whose default `textWrap: "maintain"` keeps line breaks
[verified, dprint docs]. Add a root `.editorconfig` instead:
`end_of_line = lf`, `insert_final_newline = true`,
`trim_trailing_whitespace = true`, `indent_size = 4`, and 2 for
yml/json.

### 8. Editor integration

- rust-analyzer formats with the project toolchain's rustfmt.
  `rust-analyzer.rustfmt.extraArgs` and
  `rust-analyzer.rustfmt.overrideCommand` (stdin to stdout, "the
  equivalent of `rustfmt`, not `cargo fmt`") are available.
  `rangeFormatting` needs nightly [verified, RA config docs].
- Format-on-save with plain rustfmt is safe in verified crates, because
  rustfmt leaves `verus!` bodies alone [inferred]. Optionally,
  `overrideCommand = ["verusfmt", "--edition", "2024"]` would format
  everything on save, since verusfmt's stdin mode handles plain Rust
  [inferred, untested].
- **Zed:** the global default is `"format_on_save": "off"`, and the
  built-in `Rust` language override sets it to `"on"` [verified, Zed
  `default.json`]. VS Code needs
  `"[rust]": {"editor.defaultFormatter": "rust-lang.rust-analyzer", "editor.formatOnSave": true}`
  [inferred].

### 9. Import conventions rustfmt cannot enforce on stable

1. **One `use` per module path (Module granularity):** write
   `use std::sync::{Arc, Mutex};` and avoid
   `use std::{sync::{Arc, Mutex}, collections::HashMap};`. The Style
   Guide says "Prefer to use multiple imports rather than a multi-line
   import", and rustfmt must not merge or split imports by default
   [verified].
2. **Three groups separated by blank lines:** std/core/alloc; external
   crates; then `crate::`/`super::`/`self::`. rustfmt version-sorts
   within each group and never moves anything between groups [verified].
   Put `pub use` re-exports in their own group after these.
3. Use `crate::` paths inside a crate. Use `super::*` only in
   `#[cfg(test)] mod tests`. The only glob imports allowed are preludes
   (`use vstd::prelude::*;`) and that test case. Clippy's
   `enum_glob_use` and `wildcard_imports` are pedantic [verified
   groups].
4. `use` items come before `mod` declarations, and both come before
   other items [verified, items.md]. No `extern crate` (edition 2018 and
   later).
5. Commit a root `rust-analyzer.toml` so every editor's auto-import
   follows these rules. The `imports.*` keys live in rust-analyzer's
   "local" config section, which `rust-analyzer.toml` accepts [verified
   in RA master `config.rs`; the docs call the file a work in progress]:

```toml
[imports]
granularity.group = "module"   # RA default is "crate"
granularity.enforce = true
prefix = "crate"               # RA default (ByCrate)
group.enable = true
```

### 10. Naming (RFC 430 / API Guidelines)

[verified, api-guidelines `naming.md` and style-guide `advice.md`]

- `UpperCamelCase` for types, traits and enum variants. `snake_case` for
  modules, functions, methods, locals and macros. `SCREAMING_SNAKE_CASE`
  for consts and statics. Type parameters are short, like `T`. Lifetimes
  are short and lowercase, like `'a` or `'de`.
- Acronyms count as one word: `MxcUri`, `HttpClient`, `RoomId`, never
  `MXCUri`. In snake_case they are lowercased, and a single-letter
  "word" is allowed only at the end (`btree_map`, `PI_2`).
- For reserved words, use `r#type` or `type_`, never misspellings like
  `krate` or `typ` (style-guide rule).
- Constructors: `new`, `with_*`, `from_*`. Conversions: `as_` (free,
  borrowed to borrowed), `to_` (expensive), `into_` (consumes self).
  Getters have no `get_` prefix (C-GETTER). Iterators:
  `iter`/`iter_mut`/`into_iter` (C-ITER). Feature names have no `use-`
  or `with-` placeholders (C-FEATURE). Crate names never carry `-rs`.
- Avoid repeating the module name (`config::Error`, not
  `config::ConfigError`). Clippy's `module_name_repetitions` is now in
  **restriction**, not pedantic [verified at 1.100].

### 11. Module layout: `foo.rs` + `foo/`, never `mod.rs`

The Reference permits both layouts but notes the newer one "is
encouraged … as it is more consistent, and avoids having many files
named `mod.rs`" [verified, `items/modules.md`]. Enforce it with
`[workspace.lints.clippy] mod_module_files = "warn"`, a restriction lint
that "bans mod.rs files" [verified]. The opposite lint is
`self_named_module_files`. The Style Guide says "Avoid `#[path]`
annotations" [verified]. The known exception is shared helpers for
integration tests (`tests/common/mod.rs`): either allow it there with
`#[expect(clippy::mod_module_files, reason = "...")]` or move the
helpers into a test-support crate [inferred].

### 12. Doc comments

- Use `///` for items. `//!` is only for crate and module docs. Put
  **doc comments before attributes** [verified, style guide; RFC 1574].
- The first line is a single sentence in third-person present ("Returns
  …", not "Return …"), ending with a period, followed by a blank line
  [verified, RFC 1574 and RFC 505; rustdoc book]. Section headings use
  `#`: `# Errors`, `# Panics`, `# Safety`, `# Examples` (always plural)
  [verified]. Examples use `?`, not `unwrap` (C-QUESTION-MARK).
- Every `unsafe fn` gets `# Safety`, and every `unsafe {}` block gets a
  `// SAFETY:` comment. Clippy: `missing_safety_doc` is style (on by
  default); `missing_errors_doc`, `missing_panics_doc` and
  `doc_markdown` are pedantic; `undocumented_unsafe_blocks` is
  restriction; `too_long_first_doc_paragraph` is nursery [verified
  groups at 1.100]. Enable the pedantic and restriction ones explicitly.
- Write intra-doc links as [`Type`], [`Self::method`] or
  [`crate::path`], with backticks, which rustdoc strips [verified]. Gate
  with `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` [inferred]. Rust
  1.100 adds the rustdoc lint `invalid_markdown_table` [verified].
- rustfmt on stable does not format code inside doc examples and does
  not wrap comments (`format_code_in_doc_comments` and `wrap_comments`
  are nightly-only), so write both by hand.

### 13. Comments, and Style Guide rules agents often ignore

[verified, style-guide README, advice.md, items.md, cargo.md]

- Prefer `//` over `/* */`. Write complete sentences with a capital
  letter and a period. Comment-only lines go **up to 80 columns**, not
  counting indentation, or to `max_width`, whichever comes first.
  Explain *why*; never leave commented-out code [the last point is house
  style].
- Use at most one blank line between items and statements. No trailing
  whitespace. Use block indent, not visual indent. Put a trailing comma
  on any comma list that ends at a line break.
- Write expression-oriented code: `let x = if c { 1 } else { 0 };`, not
  a deferred `let x;`.
- Put each attribute on its own line and prefer outer attributes. Use
  `#[rustfmt::skip]` sparingly and only with a reason;
  `#[rustfmt::skip::macros(name)]` and
  `#[rustfmt::skip::attributes(name)]` also exist [verified, README].
- For `Cargo.toml`: bare keys; `name` then `version` at the top of
  `[package]`; version-sorted keys elsewhere; a single-line inline table
  only if it fits, otherwise a `[dependencies.x]` section.
- The repo's prose uses British spellings such as "modelled" [observed].
  Choose one variety for identifiers and docs and record the choice; std
  uses American English [verified, RFC 1574].

## Key facts

- Rust 1.100.0 was released 2026-11-12 and 1.100.1 on 2026-11-27;
  1.100.0 ships rustfmt as package rustfmt-nightly version 1.11.0
  (read-source-or-docs)
  <https://raw.githubusercontent.com/rust-lang/rust/stable/RELEASES.md>;
  <https://raw.githubusercontent.com/rust-lang/rust/1.100.0/src/tools/rustfmt/Cargo.toml>>
- Stable rustfmt options at 1.100 include max_width,
  use_small_heuristics, newline_style, edition, style_edition,
  reorder_imports, reorder_modules, use_field_init_shorthand,
  merge_derives and hard_tabs; imports_granularity, group_imports,
  format_code_in_doc_comments, wrap_comments, normalize_comments,
  comment_width, error_on_line_overflow, ignore and version are
  nightly-only (read-source-or-docs)
  <https://raw.githubusercontent.com/rust-lang/rust/1.100.0/src/tools/rustfmt/Configurations.md>
- On stable, an unstable option prints 'Warning: can't set `X = Y`,
  unstable features are only available in nightly channel.' and is
  ignored (a warning, not an error); a stable option given an unstable
  value (for example style_edition = "2027") is likewise ignored with a
  warning; on nightly every option is allowed (read-source-or-docs)
  (source: rust-lang/rust@1.100.0
  src/tools/rustfmt/src/config/config_type.rs
  is_stable_option_and_value)
- rustfmt walks up from the file's directory checking .rustfmt.toml then
  rustfmt.toml; the first file found wins with no merging; only then
  does it check the home directory and <config_dir>/rustfmt
  (read-source-or-docs) (source: rust-lang/rust@1.100.0
  src/tools/rustfmt/src/config/mod.rs from_resolved_toml_path and
  get_toml_path)
- edition defaults to 2015 when rustfmt is run directly and only
  controls parsing; style_edition is stable, is inferred from edition
  when unset, and an explicit style_edition in the toml takes precedence
  (read-source-or-docs) (source: Configurations.md@1.100.0;
  config/mod.rs default_for_possible_style_edition)
- cargo fmt --all also formats local path-based dependencies; with no
  flags, run from a workspace root, cargo fmt formats every workspace
  member (read-source-or-docs) (source: rust-lang/rust@1.100.0
  src/tools/rustfmt/src/cargo-fmt/main.rs)
- rustfmt leaves the inside of brace-delimited macro calls such as
  verus! { } unchanged apart from a space after `name!` and preserving
  relative indentation (read-source-or-docs) (source:
  rust-lang/rust@1.100.0 src/tools/rustfmt/src/macros.rs
  (Delimiter::Brace arm))
- verusfmt 0.7.4 (2026-09-26) runs rustfmt (--emit=stdout --edition=<E>
  --config-path (source: tmp copy of the nearest rustfmt.toml)) on code
  outside verus! unless --verus-only is given; its --edition defaults to
  2021; it supports --check and stdin; it never sorts use declarations
  (read-source-or-docs)
  <https://github.com/verus-lang/verusfmt/tree/v0.7.4> src/main.rs,
  src/rustfmt.rs, README.md, CHANGELOG.md; crates.io API>
- The pinned Verus release has
  `cargo verus fmt [--check] [-p] [--all] [--manifest-path] [-- verusfmt args]`:
  packages with [package.metadata.verus] (unless fmt-as-rust = true) get
  verusfmt on every .rs file under the package; all other packages get
  cargo fmt --manifest-path (read-source-or-docs) (source:
  verus-lang/verus@release/0.2026.11.22.1ce6a59
  source/cargo-verus/src/cli.rs, subcommands.rs, metadata.rs)
- Verus's CI runs with toolchain 1.100.0, installs the latest verusfmt,
  and checks formatting with `cargo verus fmt --check`
  (read-source-or-docs)
  <https://raw.githubusercontent.com/verus-lang/verus/main/.github/workflows/ci.yml>
- Tombi v1.11.3 was released 2026-11-16 (PyPI and npm also 1.11.3); the
  crates.io tombi-cli is a 0.0.1 placeholder; Tombi embeds the
  SchemaStore cargo schema (tombi://) and supports --offline and format
  --check (read-source-or-docs) (source: GitHub releases API
  tombi-toml/tombi; pypi.org/pypi/tombi/json; tombi docs
  (offline-mode.mdx, json-schema.mdx, configuration.mdx); tombi-cli
  format.rs)
- Taplo's last release is 0.10.0 (2025-05-23), with its last commit on
  2026-07-28; cargo-sort 2.1.5 was released 2026-11-19
  (read-source-or-docs) (source: GitHub API tamasfe/taplo and
  DevinR528/cargo-sort; crates.io API)
- The SchemaStore Cargo schema tells Tombi to version-sort dependency
  tables and to order [package] keys by schema order (name, version,
  authors, edition, rust-version, description, ...)
  (read-source-or-docs) <https://www.schemastore.org/cargo.json>
  x-tombi-table-keys-order>
- Cargo has parsed TOML v1.1 manifests since Rust 1.94.0
  (read-source-or-docs) (source: RELEASES.md (1.94.0 Cargo section))
- Clippy groups at 1.100: mod_module_files restriction,
  self_named_module_files restriction, module_name_repetitions
  restriction, missing_errors_doc pedantic, missing_panics_doc pedantic,
  missing_safety_doc style, undocumented_unsafe_blocks restriction,
  doc_markdown pedantic, too_long_first_doc_paragraph nursery,
  wildcard_imports pedantic, enum_glob_use pedantic,
  redundant_field_names style (read-source-or-docs)
  <https://clippy.rust-lang.org/rust-1.100.0/index.html>
- The Rust Reference encourages the non-mod.rs layout (foo.rs + foo/) as
  more consistent (read-source-or-docs)
  <https://github.com/rust-lang/reference/blob/master/src/items/modules.md>
- The Style Guide says: put doc comments before attributes; comment-only
  lines go up to 80 columns; prefer multiple imports over one multi-line
  import; tools must not merge imports by default; put imports before
  mod declarations; avoid #[path]; use r#crate or crate_ rather than
  krate (read-source-or-docs) (source: rust-lang/rust@1.100.0
  src/doc/style-guide/src/{README,items,advice,cargo}.md)
- rust-analyzer defaults to imports.granularity.group = crate,
  imports.prefix = crate and imports.group.enable = true, and groups
  inserted imports Std, ExternCrate, ThisCrate, ThisModule, SuperModule;
  the imports.* settings are in the local config section, which
  rust-analyzer.toml accepts (read-source-or-docs) (source:
  rust-lang/rust-analyzer master crates/rust-analyzer/src/config.rs;
  crates/ide-db/src/imports/insert_use.rs)
- Zed's default settings have format_on_save "off" globally and "on" for
  Rust; Zed's own rustfmt.toml is just edition = "2024" and
  style_edition = "2024" (read-source-or-docs) (source:
  zed-industries/zed main assets/settings/default.json and rustfmt.toml)
- rust-lang/rust's own rustfmt.toml uses style_edition 2024,
  use_small_heuristics Max, imports_granularity Module, group_imports
  StdExternalCrate and use_field_init_shorthand (read-source-or-docs)
  <https://raw.githubusercontent.com/rust-lang/rust/1.100.0/rustfmt.toml>
- In Rust 1.100.0, cargo install uses the lockfile packaged in the crate
  by default, making --locked a no-op; rustdoc gained the
  invalid_markdown_table lint (read-source-or-docs) (source: RELEASES.md
  1.100.0)
- Running cargo fmt then verusfmt (or cargo verus fmt) will not produce
  two formatters undoing each other's changes, because rustfmt skips
  verus! bodies and verusfmt's outside pass is rustfmt with the same
  config (inferred) (source: inferred from macros.rs and verusfmt
  rustfmt.rs)

## Stale beliefs

- **Belief:** Use version = "Two" in rustfmt.toml to get the newer
  formatting **Correction:** version is deprecated and unstable; use
  style_edition = "2024", which is stable (source: Configurations.md at
  1.100.0 (version and style_edition sections))
- **Belief:** The 2024 style edition is nightly-only (the Style Guide's
  editions.md still says so at tag 1.100.0) **Correction:** Rust 2024
  has been stable since 1.85.0 (2025-02-20) and style_edition is marked
  Stable: Yes; the sentence in editions.md is stale (source: RELEASES.md
  1.85.0; Configurations.md@1.100.0;
  style-guide/src/editions.md@1.100.0)
- **Belief:** Putting imports_granularity or group_imports in
  rustfmt.toml makes stable cargo fmt merge and group imports
  **Correction:** Both are nightly-only; stable rustfmt prints a
  warning, ignores them and still exits 0, so --check passes while
  nothing is enforced (source: Configurations.md@1.100.0;
  config_type.rs)
- **Belief:** cargo fmt --all means 'all workspace members'
  **Correction:** It formats workspace members and also their local path
  dependencies; from a virtual workspace root, plain cargo fmt already
  formats every member (source: cargo-fmt/main.rs@1.100.0)
- **Belief:** cargo fmt at the repo root also formats a nested second
  workspace such as tor/ **Correction:** It does not; it needs cargo fmt
  --manifest-path tor/Cargo.toml (cargo verus fmt takes --manifest-path
  too) (source: cargo-fmt/main.rs@1.100.0 get_targets_root_only)
- **Belief:** rustfmt formats code inside verus! { } and other brace
  macros **Correction:** rustfmt leaves brace-delimited macro bodies
  unchanged apart from re-indenting; verusfmt formats inside verus!
  (source: rustfmt macros.rs@1.100.0; verusfmt README v0.7.4)
- **Belief:** verusfmt and rustfmt need hand-written glue, and verusfmt
  picks up the crate's edition **Correction:** verusfmt already runs
  rustfmt outside verus! by default, and its --edition defaults to 2021,
  so pass --edition 2024; the pinned Verus release ships
  `cargo verus fmt`, which sends each package to exactly one of the two
  tools (source: verusfmt v0.7.4 main.rs and rustfmt.rs; cargo-verus
  subcommands.rs@release/0.2026.11.22.1ce6a59)
- **Belief:** Running rustfmt file.rs directly uses the crate's edition
  **Correction:** Direct rustfmt parses as 2015 and formats with style
  edition 2015 unless edition and style_edition are set in rustfmt.toml
  (source: Configurations.md@1.100.0 (edition, style_edition))
- **Belief:** Taplo (taplo-cli) is the maintained standard TOML
  formatter **Correction:** Taplo has had no release since 0.10.0
  (2025-05-23); Tombi (1.11.3, 2026-11-16) is the actively released
  black-style TOML formatter with schema-driven Cargo.toml sorting
  (source: GitHub releases API for tamasfe/taplo and tombi-toml/tombi)
- **Belief:** Install Tombi with cargo install tombi-cli **Correction:**
  crates.io tombi-cli is a 0.0.1 placeholder from March 2025; use uvx
  tombi (PyPI 1.11.3), npm tombi, or the GitHub release binaries
  (source: crates.io API tombi-cli; pypi.org/pypi/tombi/json; tombi
  installation docs)
- **Belief:** clippy::module_name_repetitions is a pedantic lint, so
  clippy::pedantic turns it on **Correction:** At 1.100 it is in the
  restriction group
  <https://clippy.rust-lang.org/rust-1.100.0/index.html>
- **Belief:** too_long_first_doc_paragraph is a warn-by-default style
  lint **Correction:** At 1.100 it is in nursery
  <https://clippy.rust-lang.org/rust-1.100.0/index.html>
- **Belief:** mod.rs is the conventional way to lay out a module with
  children **Correction:** The Reference encourages foo.rs + foo/;
  enforce it with clippy::mod_module_files (restriction) (source:
  rust-lang/reference src/items/modules.md; clippy lint index 1.100)
- **Belief:** Zed formats on save for every language by default
  **Correction:** Zed's global default is format_on_save "off"; the
  built-in Rust language override turns it "on" (source:
  zed-industries/zed assets/settings/default.json)
- **Belief:** cargo install needs --locked for reproducible tool
  installs **Correction:** Since 1.100.0, cargo install uses the
  packaged lockfile by default and --locked is a no-op; pin the version
  with --version instead (source: RELEASES.md 1.100.0 Cargo section)
- **Belief:** newline_style = "Native" is the right choice for a Windows
  developer **Correction:** Native writes CRLF on Windows and fights
  .gitattributes eol=lf; use "Unix" (source: Configurations.md@1.100.0
  newline_style; kyubi .gitattributes)
- **Belief:** rust-analyzer import style can only be configured per
  editor **Correction:** A committed rust-analyzer.toml accepts the
  imports.* settings (the file is documented as a work in progress)
  (source: rust-analyzer config.rs (imports_* in the local config
  section) and the configuration docs)
