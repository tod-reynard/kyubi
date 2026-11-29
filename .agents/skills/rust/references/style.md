# House style: formatting, naming, layout, comments, manifests

The formatter is the style guide. rustfmt is Rust's black: `cargo fmt`
is `black .`, `cargo fmt --check` is `black --check .`, and style
editions play the part of black's yearly stable style. rustfmt's default
output is the Rust Style Guide, and kyubi keeps the defaults: what
rustfmt cannot enforce on stable is written below as house rules, and
review checks those by hand. Never add a second Rust formatter
(genemichaels, prettier-plugin-rust): it would fight rustfmt and
verusfmt. Every config block is **proposed** (no `Cargo.toml` exists
yet) and was checked against rustfmt 1.11.0 as vendored in
rust-lang/rust at tag `1.100.0`, verusfmt 0.7.4, and cargo-verus's
`cli.rs`, `subcommands.rs` and `metadata.rs` at the pinned Verus release
tag, on 2026-11-28. No formatter was run. The evidence behind these
rules is the research record
[rust-formatting-style.md](../../../../docs/research/rust-formatting-style.md).

## Contents

- [rustfmt](#rustfmt)
- [Verified crates: cargo verus fmt](#verified-crates-cargo-verus-fmt)
- [Writing code the formatter leaves alone](#writing-code-the-formatter-leaves-alone)
- [Imports](#imports)
- [Naming](#naming)
- [Module layout](#module-layout)
- [Comments](#comments)
- [Doc comments](#doc-comments)
- [Doc comments that become UI text](#doc-comments-that-become-ui-text)
- [Cargo.toml and other TOML](#cargotoml-and-other-toml)
- [Editor settings](#editor-settings)

## rustfmt

rustfmt ships as a component of the pinned toolchain (D1 lists
`rustfmt`). Never `cargo install rustfmt`: that crate is a stale nursery
package.

`rustfmt.toml` at the repository root, the only one:

```toml
# Stable options only (rustfmt 1.11.0, Rust 1.100.0).
edition = "2024"        # parsing when rustfmt or verusfmt runs it directly
style_edition = "2024"  # formatting rules; bare rustfmt would otherwise use 2015
newline_style = "Unix"  # matches .gitattributes `* text=auto eol=lf`
```

- `edition` controls parsing only, and bare `rustfmt file.rs` defaults
  it to **2015**. `style_edition` controls the formatting rules and is
  inferred from `edition` when unset. `cargo fmt` and rust-analyzer pass
  each crate's edition from `Cargo.toml` (rust-analyzer's
  `handlers/request.rs` at 1.100.0); verusfmt (default 2021) and a
  direct `rustfmt` call (default 2015) do not. Setting both keeps every
  path identical. If the verified crates settle on edition 2021, change
  the `-- --edition` argument in the recipes below, because
  rust-analyzer will already follow the manifest. Zed's own
  `rustfmt.toml` is exactly these two lines.
- `newline_style = "Unix"`: the default `Auto` keeps whatever a file
  has, so a CRLF file from a Windows editor passes `cargo fmt --check`.
  Never `Native`, which writes CRLF on Windows.
- Everything else stays default: `max_width = 100`,
  `use_small_heuristics = "Default"`. The default breaks a method chain
  longer than 60 columns into one call per line, which is how GPUI
  builder chains read in Zed's code.
- 2024 style sorts by version (`u8, u16, u32`), puts uppercase before
  lowercase (`use std::io::{self, Read, Write, stdout};`) and sorts raw
  identifiers by their name.
- Never `version = "Two"`: deprecated and unstable. `style_edition` is
  the stable replacement. The Style Guide's `editions.md` at tag
  `1.100.0` still calls the 2024 style edition nightly-only; that
  sentence is stale (2024 has been stable since 1.85.0).

**Do not add nightly-only options.** `imports_granularity`,
`group_imports`, `wrap_comments`, `format_code_in_doc_comments`,
`normalize_comments`, `comment_width`, `error_on_line_overflow`,
`reorder_impl_items`, `ignore` and `version` are unstable at 1.100. On
stable, rustfmt prints
``Warning: can't set `imports_granularity = Crate`, unstable features are only available in nightly channel.``
and ignores the option. It still exits 0, so `cargo fmt --check` passes
while the file claims a style nothing enforces, and every editor save
prints the warning. Do not run `cargo +nightly fmt` either: it adds a
second, drifting toolchain that D1 rules out, and rust-analyzer and
verusfmt would still format with stable.

**Discovery.** rustfmt walks up from each file's directory, checking
`.rustfmt.toml` then `rustfmt.toml` in each. The first file found wins
outright, with no merging. One root file therefore covers `crates/` and
`tor/`. Never create both spellings: `.rustfmt.toml` silently shadows
the other. `rustfmt --print-config current <file>` shows the effective
config.

**cargo fmt.** From a workspace root, plain `cargo fmt` formats every
member. `--all` *also* formats local path dependencies, so do not add it
by reflex. A root `cargo fmt` does **not** reach `tor/`; that needs
`cargo fmt --manifest-path tor/Cargo.toml`. `cargo fmt --check` exits 1
when anything would change.

## Verified crates: cargo verus fmt

rustfmt does not format the inside of a brace macro such as
`verus! { ... }`. It adds a space after `name!` and re-indents the body,
nothing else. verusfmt formats inside `verus!`.

The pinned Verus release ships `cargo verus fmt`. It reads
`cargo metadata` and sends each package to exactly one tool: a package
with `[package.metadata.verus]` (unless it sets `fmt-as-rust = true`)
gets verusfmt on every `.rs` file under it, and every other package gets
`cargo fmt --manifest-path <its Cargo.toml>`. Its `--all` means all
workspace packages, without `cargo fmt --all`'s path-dependency
behaviour. Arguments after `--` go to verusfmt.

verusfmt 0.7.4 facts that defeat assumptions:

- Outside `verus!` it pipes the file through rustfmt with the nearest
  `rustfmt.toml`, so the two tools cannot undo each other.
- `--edition` **defaults to 2021**. Pass the verified crates' edition
  explicitly. That edition is
  [Q55](../../../../docs/open-questions.md#settled-by-a-test-or-prototype):
  `vstd` is edition 2021 while the rest of the graph is 2024. The
  recipes below assume 2024; change them if the verified crates settle
  on 2021.
- It never sorts `use` declarations. Keep `use` items outside `verus!`,
  where rustfmt sorts them.
- Its output changes between releases. Pin it. Install the release
  binary `verusfmt-x86_64-pc-windows-msvc.zip` (or the Linux tarball in
  CI) from the `v0.7.4` GitHub release and check it against its
  `.sha256`, or run `cargo install verusfmt --version 0.7.4` once MSVC
  is installed (Q3). Never use the README's installer one-liners, which
  fetch `releases/latest`. `--locked` has been a no-op since Cargo
  1.100, which uses the packaged lockfile by default.
- `#[verusfmt::skip]` opts one item out.

Planned recipes, which extend the justfile's existing `fmt` and `check`
(the justfile runs `sh`):

```just
fmt:
    cargo verus fmt --all -- --edition 2024
    cargo verus fmt --all --manifest-path tor/Cargo.toml -- --edition 2024
    uvx tombi@1.11.3 format --offline
    {{ rumdl }} fmt .
    just sync-skills

fmt-check:
    verusfmt --version | grep -q ' 0.7.4' || (echo 'verusfmt 0.7.4 required' >&2; exit 1)
    cargo verus fmt --check --all -- --edition 2024
    cargo verus fmt --check --all --manifest-path tor/Cargo.toml -- --edition 2024
    uvx tombi@1.11.3 format --check --offline

check: fmt-check md-check skills-check   # plus lint, test, deny, verify as each runs
```

Never drop the existing rumdl and `sync-skills` steps from `fmt`, or
`md-check skills-check` from `check`: the next `just check` would fail
on skill drift. Until Verus is installed, run exactly:

```sh
cargo fmt && cargo fmt -m tor/Cargo.toml && git grep --untracked -lz -e 'verus!' -- '*.rs' | xargs -0 -r verusfmt --edition 2024
```

Add the recipes to the justfile only once they run (AGENTS.md).

## Writing code the formatter leaves alone

- rustfmt can leave a statement or chain unformatted
  **without reporting it**, typically because of a long string literal.
  Extract a local or split the string. The option that would report it
  (`error_on_line_overflow`) is nightly-only.
- Parenthesised and bracketed macro calls (`format!`, `vec!`, GPUI's
  `actions!(ns, [A, B])`) are formatted when their arguments parse as
  Rust. Brace-delimited ones are not.
- Put a trailing comma on any list that ends at a line break. Never
  hand-align `=` or comments; the next run strips it.
- `#[rustfmt::skip]` only with a comment saying why, on the smallest
  item. `#[rustfmt::skip::macros(name)]` exists for one macro.
- No `#[inline]` or `#[inline(always)]` without a benchmark in the same
  commit. rustc inlines small functions across crates by itself since
  1.75, and generic functions are always available for inlining.
  `clippy::inline_always` (pedantic, so on) flags the `always` form.

## Imports

rustfmt on stable sorts within a group and never merges or moves imports
between groups. These rules are kept by hand:

1. **One `use` per module path:** `use std::sync::{Arc, Mutex};`, never
   a nested tree such as `use std::{collections::HashMap, sync::Arc};`.
   The Style Guide prefers several imports over one multi-line import.
   Import types, traits and macros by name
   (`use std::collections::HashMap;`). Call free functions through their
   parent module: `use std::{fs, mem};` (one module path, so rule 1
   allows it), then `fs::read_to_string(p)` and `mem::take(x)`. Do not
   write `std::collections::HashMap::new()` inline. A name that collides
   is imported with `as` or qualified (The Rust Book at 1.100.0, 7.4).
2. **Three groups, separated by blank lines:** `std`, `core` and
   `alloc`; external crates; then `crate::`, `super::` and `self::`.
   `pub use` re-exports go in their own group after these.
3. **`crate::` paths inside a crate.** `super::*` only in
   `#[cfg(test)] mod tests`. The only other glob imports are preludes
   (`use vstd::prelude::*;`). No `extern crate`.
4. `use` items come before `mod` declarations, and both before other
   items.
5. Commit a root `rust-analyzer.toml` so every editor's auto-import
   follows the rules. The `imports.*` keys are in rust-analyzer's
   "local" section, which the file accepts (rust-analyzer documents the
   file as work in progress):

```toml
[imports]
granularity.group = "module"   # rust-analyzer's default is "crate"
granularity.enforce = true
prefix = "crate"
group.enable = true
```

For comparison, rust-lang/rust gets the same shape from nightly
`imports_granularity = "Module"` and
`group_imports = "StdExternalCrate"`.

## Naming

RFC 430 and the API Guidelines, plus kyubi's glossary:

- `UpperCamelCase` for types, traits and variants; `snake_case` for
  modules, functions, locals and macros; `SCREAMING_SNAKE_CASE` for
  consts and statics. Short type parameters (`T`) and lifetimes (`'a`).
- Acronyms are one word: `MxcUri`, `HttpClient`, `AcctId`, never
  `MXCUri`.
- Reserved words: `r#type` or `type_`, never `typ` or `krate`. `gen` is
  reserved in edition 2024.
- Constructors `new`, `with_*`, `from_*`. Conversions `as_*` (free,
  borrowed), `to_*` (costly), `into_*` (consumes). Getters have no
  `get_` prefix. Iterators `iter`, `iter_mut`, `into_iter`.
- Do not repeat the module in item names: `settings::Store`, not
  `settings::SettingsStore`. Error types are the exception: they are
  named for the operation that fails (`LoadError`, `SendError`), never
  plain `Error` ([errors-and-api.md](errors-and-api.md)).
- Cargo feature names have no `use-` or `with-` prefix. Crate names
  carry no `-rs`. Crate names are hyphenated (`kyubi-core`), their paths
  underscored (`kyubi_core`), and both lowercase everywhere, prose in
  code font included (AGENTS.md).
- Use the glossary's words in names: `Panel`, never `Pane`; `Scope`,
  never `Level` or `Profile` for a scope; `Account` for a local account,
  never `Session`. GPUI actions are `namespace::Name`.
- Spelling (**proposed**): identifiers use the ecosystem's American
  spelling (`Color`, `serialize`), so kyubi's names agree with GPUI's
  and std's. Comments, doc comments and messages use the repository's
  British spelling (`behaviour`, `licence`), as the design documents do.
  Optional detector: typos-cli 1.52.2 with a root `_typos.toml` holding
  `[default] locale = "en-gb"` and `[type.rust] locale = "en"`. `en`
  accepts either dialect, so it catches typos in Rust files without
  rewriting American identifiers (the per-type split is inferred from
  typos' reference). Add it to `just check` only once it runs clean.

## Module layout

- `foo.rs` plus a `foo/` directory for children, never `mod.rs`. The
  Reference calls this layout "more consistent";
  `clippy::mod_module_files` enforces it ([lints.md](lints.md)).
  Integration tests are one binary per crate, `tests/it/main.rs`, so
  shared helpers are `tests/it/support.rs` rather than
  `tests/common/mod.rs` ([testing.md](testing.md)).
- No `#[path]` attributes.
- A file's order: inner attributes and `//!` docs, `use` groups, `mod`
  declarations, then items, public API first, then
  `#[cfg(test)] mod tests` at the bottom.
- Re-export a crate's API at its root. No `prelude` modules of kyubi's
  own.

## Comments

- `//` line comments, not `/* */`. Full sentences with a capital and a
  period. Comment-only lines go up to 80 columns, not counting
  indentation (Style Guide).
- Say why, not what. A comment that restates the next line is deleted.
- No commented-out code. No `TODO` without a TODO.md item or Q-number it
  links to.
- Every `unsafe` block has a `// SAFETY:` comment; see
  [security.md](security.md#the-unsafe-policy).
- No identifiers, versions or dates in code comments. The lockfile holds
  versions; design documents hold dated claims.

## Doc comments

- `///` on items; `//!` only for crate and module docs. Every crate and
  each non-trivial module opens with a `//!` saying what it owns and
  which design document designs it.
- Doc comments come **before** attributes.
- The first line is one sentence in the third person present ("Returns
  the focused panel."), ending with a period, followed by a blank line.
  Clippy's `too_long_first_doc_paragraph` is nursery at 1.100, so this
  is review's job.
- Section headings are `# Errors`, `# Panics`, `# Safety`, `# Examples`,
  always plural. Every `unsafe fn` has `# Safety` (`missing_safety_doc`,
  style).
- Examples are doctests: they compile, use `?` rather than `unwrap`, and
  use synthetic identifiers (`@alice:example.org`). Side-effecting
  examples are `no_run`, never `ignore`. Edition 2024 merges doctests
  into one binary; one that depends on process-global state needs the
  `standalone_crate` tag.
- Intra-doc links with backticks: ``[`AccountHandle`]``,
  ``[`Self::focus`]``, ``[`crate::layout::Layout`]``. Broken ones fail
  the rustdoc job ([lints.md](lints.md)).
- stable rustfmt neither wraps comments nor formats code in doc
  examples. Write both by hand.

## Doc comments that become UI text

Some doc comments are read by users:

| Where | Becomes | Mechanism |
|---|---|---|
| A field of a `#[derive(Setting)]` struct | The setting's description in the generated JSON Schema, shown in the settings UI and in editors' hovers on JSONC, YAML and TOML files | schemars 1.x: the doc comment becomes `description`, a leading `# Heading` line becomes `title` (D9; [configuration.md](../../../../docs/configuration.md#setting-metadata)) |
| A GPUI action type | The action's documentation in the command palette and keymap schema | GPUI's `Action` derive (the gpui skill) |

Write these for the user: what the setting changes, what the default
does, and any privacy consequence ("sends a read receipt to the room's
homeserver"). The first sentence stands alone, because it is what a
hover shows. No identifiers, crate names or repository links. A schema
snapshot test shows every description change in review.

## Cargo.toml and other TOML

**Tombi** formats and lints TOML. v1.11.3 was released 2026-11-16
(GitHub releases, PyPI and npm). Run it as `uvx tombi@1.11.3`. Do not
`cargo install tombi-cli`: the crates.io package is a 0.0.1 placeholder.
Taplo has had no release since 0.10.0 (2025-05-23), and cargo-sort's own
README warns that its `--format` "may result in improperly formatted
toml".

`tombi.toml` at the root only (nested configs make the CLI and the
language server disagree, per its docs):

```toml
[format.rules]
indent-width = 4
line-width = 100
line-ending = "lf"

[schema.catalog]
paths = ["tombi://www.schemastore.org/api/json/catalog.json"]   # embedded; no network
```

Tombi sorts from the SchemaStore Cargo schema: dependency tables,
`[workspace.dependencies]` and `[lints]` are version-sorted, and
`[package]` keys follow the schema's order (`name`, `version`,
`authors`, `edition`, `rust-version`, `description`, ...), not the Style
Guide's. Accept the tool's order. This was read in the schema's
`x-tombi-table-keys-order` on SchemaStore `master`, not in the catalog
Tombi 1.11.3 embeds, and not run. Keep manifests to TOML 1.0 syntax:
Cargo has parsed TOML 1.1 since 1.94, but other tools that read the
manifests may not.

Manifest conventions (**proposed**):

- The root is a virtual manifest with `resolver = "3"` written
  explicitly: a virtual workspace has no package edition to imply it.
- `[workspace.package]` holds `edition`, `rust-version`,
  `publish = false` and `license = "GPL-3.0-or-later"` (D21); members
  write `edition.workspace = true`, `publish.workspace = true` and so
  on. `publish = false` stops an accidental `cargo publish`, and lets
  `deny.toml`'s `[licenses] private = { ignore = true }` skip kyubi's
  own crates ([dependencies.md](dependencies.md#denytoml)).
- Every external crate is declared once in `[workspace.dependencies]`;
  members write `name = { workspace = true }`, adding features there.
  Since 1.99 an edition-2024 member may also write
  `default-features = false` beside `workspace = true`.
- Hyphenated keys only: `dev-dependencies`, `default-features`. Edition
  2024 rejects the underscore spellings.
- `[profile.*]` only in the root manifest; Cargo ignores it in members.
- Every member has `[lints]` with `workspace = true` (or an empty table,
  with a comment saying why).

Markdown is rumdl's job, configured in `.rumdl.toml` (AGENTS.md).

## Editor settings

- rust-analyzer formats with the project toolchain's rustfmt, so
  format-on-save is safe in verified crates: rustfmt leaves `verus!`
  bodies alone. Range formatting needs nightly.
- Zed formats Rust on save by default (its global default is off, the
  built-in Rust override turns it on). VS Code needs
  `"[rust]": {"editor.defaultFormatter": "rust-lang.rust-analyzer", "editor.formatOnSave": true}`.
- A root `.editorconfig` (**proposed**): `end_of_line = lf`,
  `insert_final_newline = true`, `trim_trailing_whitespace = true`,
  `indent_size = 4`, and 2 for YAML and JSON.
