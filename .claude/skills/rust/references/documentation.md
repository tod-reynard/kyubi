# Documentation: writing it and looking things up

Two jobs: writing doc comments that other parts of kyubi turn into
user-facing text, and finding out what a dependency actually does at the
version kyubi locks. The second matters more. In this stack GPUI ships
weekly, matrix-sdk breaks every two to three months and Verus releases
weekly (AGENTS.md, *Evidence*), so recall is stale by default. Status:
**proposed** conventions.

## Contents

- [Lookup order](#lookup-order)
- [Verifying an API exists](#verifying-an-api-exists)
- [Versions and dates](#versions-and-dates)
- [Doc comments that become UI text](#doc-comments-that-become-ui-text)
- [Writing doc comments](#writing-doc-comments)
- [Status words](#status-words)

## Lookup order

Use the first source that answers; each later one is weaker.

1. **The locked source.** `cargo metadata --format-version 1` gives each
   package's `manifest_path`; read the code next to it. This is the
   version kyubi builds, with the code that actually runs.
2. **Local docs for the locked graph.** `cargo doc -p <crate> --no-deps`
   renders the locked version with kyubi's own feature set. docs.rs
   renders the crate's default or docs.rs-specific features, so an item
   behind a feature kyubi does not enable can appear there and not exist
   in the build.
3. **docs.rs at the locked version:**
   `https://docs.rs/<crate>/<version>/`, never `/latest/` for a claim
   about kyubi's code.
4. **Upstream at the release tag:** for example
   `https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/...`.
   Use `main` only when the question is what is coming.
5. **The research records** in
   [docs/research/](../../../../docs/research/), for facts checked on
   2026-11-28. They are frozen; check the source again when the locked
   version has moved.
6. **Documentation MCP servers and web search**, for discovery only. A
   snippet is a lead to read in source, not evidence.

Before the workspace exists, steps 1 and 2 are unavailable: use 3 and 4
at the version named in
[docs/dependencies.md](../../../../docs/dependencies.md).

## Verifying an API exists

Before calling an unfamiliar function, type or method, confirm in the
locked source:

- [ ] It is `pub` and reachable. matrix-sdk's `OlmMachine` is
      `pub(crate)` on `Client`, so no amount of searching docs makes it
      callable
      ([research/matrix-sdk.md](../../../../docs/research/matrix-sdk.md),
      Q15).
- [ ] Its `#[cfg(...)]` gates are satisfied. `matrix_sdk::test_utils`
      exists only under `cfg(any(test, feature = "testing"))`.
- [ ] The signature matches what you are about to write, including the
      context type: GPUI's `FocusHandle::focus` takes `(window, cx)` in
      current snapshots, and `cx.spawn` takes an `AsyncFnOnce` closure
      ([research/gpui.md](../../../../docs/research/gpui.md#15-pitfalls)).
- [ ] The documentation does not disagree with the source. When it does,
      the source wins and the disagreement goes in the commit body.
      Known cases: GPUI's `key_dispatch.md` shows a `#[gpui::action]`
      attribute that does not exist; Verus's `CARGO-VERUS.md` writes
      metadata keys with underscores that the parser does not accept
      ([research/verus.md](../../../../docs/research/verus.md#2-cargo-integration)).
- [ ] For a GPUI API: it exists in the pinned `gpui-pre` snapshot, not
      only on Zed `main`. The crates.io `gpui` 0.2.2 is not what kyubi
      builds on (D2).

An API name that "should exist" and is not in the locked source is a
hallucination until proven otherwise. Say so instead of writing a shim.

## Versions and dates

- Current version, date, licence, MSRV:
  `https://crates.io/api/v1/crates/<name>` (`max_stable_version`,
  `versions[].rust_version`, `versions[].license`), with a generic
  User-Agent header.
- Dependencies of a version:
  `https://crates.io/api/v1/crates/<name>/<version>/dependencies`.
- Rust release notes: `RELEASES.md` in rust-lang/rust, or the channel
  manifest at
  `https://static.rust-lang.org/dist/channel-rust-<version>.toml` for
  which components exist.
- Every version or status claim in a design document carries its date
  and source link (AGENTS.md). Code comments do not carry versions at
  all; the lockfile does.

## Doc comments that become UI text

Several doc comments in kyubi are read by users, not only by developers.

| Where | Becomes | Mechanism |
|---|---|---|
| A field of a `#[derive(Setting)]` struct | The setting's `description` in the generated JSON Schema, shown in the settings UI and in editors' hovers on the JSONC, YAML and TOML files | schemars 1.2.3: doc comments become `description`, a leading `# Heading` line becomes `title`, `#[deprecated]` becomes `"deprecated": true` ([research/config.md](../../../../docs/research/config.md); D9) |
| A GPUI action type | The action's `documentation()`, shown in the command palette and in the keymap schema | GPUI's `Action` derive ([research/gpui.md](../../../../docs/research/gpui.md#3-actions-keybindings-dispatch-tree-keymaps-v)) |

The description is Markdown, shown in the UI and emitted as both
`markdownDescription` and plain `description`; enum variants' doc
comments become per-variant descriptions; an inline code span naming a
registered key, such as `` `privacy.receipts.public` ``, becomes a link,
and a test fails on spans that look like keys but are not registered
([configuration.md, setting metadata](../../../../docs/configuration.md#setting-metadata)).
Proposed writing rules on top:

- Write for the user of the setting: what it changes, what the default
  does, and any privacy consequence ("sends a read receipt to the room's
  homeserver"). Not how it is implemented.
- First sentence stands alone; it is what a hover shows.
- No identifiers, no internal crate names, no links into the repository.
- A setting that publishes data says so in its description; its merge
  kind is `tighten-only`
  ([features-and-mscs.md](../../../../docs/features-and-mscs.md), step
  8).
- A schema snapshot test
  ([testing.md](testing.md#snapshot-tests-with-insta)) shows every
  description change in review.

## Writing doc comments

- Every public item in a library crate gets a `///` comment; every crate
  and every non-trivial module gets a `//!` header saying what it owns
  and which design document designs it.
- Say what the item does and the contract the caller relies on. Leave
  out what the code says plainly.
- `# Errors` when the variants a caller should handle are not obvious
  from the error type; `# Panics` for every documented panic. Clippy's
  `missing_errors_doc` is off (code-style.md), so this is judgement.
- Intra-doc links (`` [`AccountHandle`] ``) instead of plain names, so a
  rename breaks the doc build rather than leaving a stale name.
- Examples in doc comments are doctests: they compile and run under
  `cargo test --doc`, and use synthetic identifiers
  (`@alice:example.org`).
- Specs in verified crates: doc comments on `spec fn`s state the
  requirement in prose (the `verus` skill).

## Status words

Comments and docs use AGENTS.md's words exactly. *Verified* means proved
by Verus against a written specification. Code covered by tests is
*tested*. A comment that calls the redactor "verified" before its proof
exists is a defect.
