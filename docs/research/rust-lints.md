# Research: Rust lints (2026-11-28)

> Research record made on 2026-11-28 by a research agent, while the
> design docs were being written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Lints and static checks for kyubi, checked against Rust 1.100.0 on 2026-11-28

### How this was checked

Every lint name, group and level below was parsed from Clippy's lint
page for 1.100.0
(<https://clippy.rust-lang.org/rust-1.100.0/index.html>, which is
byte-identical to `/stable/`: 849 lints). The rustc lint listings, the
rustdoc lint page and the Cargo reference came from
doc.rust-lang.org/1.100.0. Clippy's `clippy_config` and `clippy_utils`
sources were read at the rust-lang/rust `1.100.0` tag, and Cargo's
source at tag `0.101.0` (the Cargo shipped with Rust 1.100). I validated
the proposed blocks with a script: every clippy key exists and is
neither deprecated nor a past name, every rustc, rustdoc and cargo key
exists, every clippy.toml key is a documented option, and every group
has `priority = -1`. **No clippy 1.100 was run.** The machine has Rust
1.90 without clippy, and nothing was installed. The blocks are therefore
validated but untested. Draft files: a local scratch path and
`.../lints-proposal/clippy.toml`.

### 1. Mechanics (verified)

- **`[lints]` / `[workspace.lints]`.** Cargo has respected these since
  1.74. There are four tool tables: `rust`, `clippy`, `rustdoc` and, new
  in **1.100**, `cargo`. A short form like `x = "warn"` means
  `{ level = "warn", priority = 0 }`. Lower priority values are emitted
  first and are overridden by higher ones.
- **A member's `[lints] workspace = true` cannot take overrides.** Cargo
  bails with "cannot override `workspace.lints` in `lints`, either
  remove the overrides or `lints.workspace = true` and manually specify
  the lints" (`src/workspace/parser/mod.rs`, cargo 0.101.0). A per-crate
  difference therefore goes in source, as an inner attribute such as
  `#![warn(missing_docs)]` in lib.rs, or the crate does not inherit at
  all.
- **`missing_lints_inheritance`** is a Cargo lint, warn by default since
  1.100. It fires on a member that has no `[lints]` table while
  `[workspace.lints]` exists. To opt a crate out on purpose, give it an
  empty `[lints]` table.
- **Groups need `priority = -1`.** Cargo ignores the order of keys.
  Clippy's `lint_groups_priority` (correctness, deny) catches a group
  and a single lint at equal priority, but its docs say it
  **does not check lints inherited with `workspace = true`**. In kyubi
  every lint is inherited, so the root manifest has to get this right on
  its own. The same applies to rustc groups such as `rust_2018_idioms`.
- **`#[expect(lint, reason = "...")]`** was stabilized in **1.81** (RFC
  2383). It suppresses the lint like `#[allow]`, and it warns through
  `unfulfilled_lint_expectations` when the lint no longer fires. Under
  plain `cargo check` or `cargo test`, rustc skips `clippy::` lint
  attributes, because its levels code returns `MissingTool` and
  continues ("the code was not compiled with the tool"). So
  `#[expect(clippy::x)]` produces no unfulfilled warning outside clippy.
  This is verified in `rustc_lint/src/levels.rs` and `context.rs`.
  - **Pitfall (inferred):** an expectation that is met under only one
    cfg becomes an unfulfilled warning under the others. Examples are a
    Windows-only call site, or a lint that fires only with
    `--all-targets`. Use `#[cfg_attr(windows, expect(...))]` there.
  - In 1.100, `unfulfilled_lint_expectations` stopped firing on
    `#[expect(dead_code)]` inside an item that is already reported as
    dead (RELEASES.md 1.100.0).
- **`allow_attributes`** (restriction) flags only *outer* `#[allow]` and
  suggests `#[expect]`. Inner `#![allow]` passes.
  **`allow_attributes_without_reason`** (restriction) requires
  `reason = "..."`. Enable both: every suppression then carries a
  reason, and stale ones surface.

### 2. CI semantics and running clippy (verified)

- **`build.warnings` was stabilized in Cargo 1.97.** It takes `"warn"`,
  `"allow"` or `"deny"`, and its environment variable is
  `CARGO_BUILD_WARNINGS`. It affects only lint warnings from local
  packages, and it counts Cargo's own manifest lints. Under deny, Cargo
  stops at the first crate that has lint warnings unless `--keep-going`
  is passed. The clippy book for 1.100 calls this "the recommended way"
  and says `cargo clippy -- -Dwarnings` "will invalidate build caches
  and is therefore not recommended".
- **For kyubi:** the CI job and `just check` run
  `CARGO_BUILD_WARNINGS=deny cargo clippy --workspace --all-targets --all-features --locked`,
  and the same command again with `--manifest-path tor/Cargo.toml`. Do
  not commit `warnings = "deny"` to `.cargo/config.toml`, because it
  would fail every local build that has an unused variable mid-edit.
  Lint levels live in `Cargo.toml`, not on the command line, so editors,
  rust-analyzer and agents all see the same levels.
- `--all-targets` is required. Without it, tests, examples and benches
  are never linted, and `ignore_without_reason` cannot fire.
  `--all-features` is safe only while no features are mutually
  exclusive. If GPUI platform features turn out to be exclusive
  (unverified), lint each feature set separately.
- **Rustdoc lints do not run under clippy or check.** A separate
  `CARGO_BUILD_WARNINGS=deny cargo doc --workspace --no-deps` job is
  needed. That `build.warnings` covers rustdoc units is inferred: they
  pass through the same job queue. If it turns out not to, use
  `RUSTDOCFLAGS=-Dwarnings`.
- **Check versus clippy speed.** Clippy runs as
  `RUSTC_WORKSPACE_WRAPPER`, which wraps workspace members only and
  "affects the filename hash so that artifacts produced by the wrapper
  are cached separately" (Cargo config docs). Dependencies are therefore
  shared with `cargo check`, and workspace members are compiled again
  for clippy. Use `cargo check` for the edit loop and clippy before a
  commit.

### 3. Group verdicts

- **Default groups** (`clippy::all`: correctness at deny; suspicious,
  style, complexity and perf at warn) stay on. `await_holding_lock`,
  `await_holding_refcell_ref`, `await_holding_invalid_type` and
  `let_underscore_future` are already **suspicious, warn**.
  `disallowed_methods`, `disallowed_types` and the new
  `disallowed_fields` (added 1.95) are **style, warn**, and they fire
  only when paths are configured.
- **pedantic: enable at warn, priority -1, with a short allow list.**
  This gives the `cast_*` lints for lossy numeric conversions,
  `large_futures`, `needless_pass_by_value`, `ignore_without_reason`,
  `doc_markdown` and `unchecked_time_subtraction`. Use the cast lints
  rather than `as_conversions`, which flags every `as`, including the
  safe ones.
  - Allowed, as noise in an unpublished app: `must_use_candidate`,
    `missing_errors_doc`, `missing_panics_doc`, `similar_names`,
    `too_many_lines`, `struct_excessive_bools` (settings structs) and
    `struct_field_names`.
  - `module_name_repetitions` has **moved to restriction**, so no allow
    is needed.
- **nursery: do not enable as a group.** It is FP-prone by definition.
  `redundant_clone` now lives there. Cherry-pick a nursery lint only
  with a recorded reason.
- **cargo (clippy): do not enable.** `multiple_crate_versions` is
  hopeless with the matrix-sdk and GPUI trees, and cargo-deny covers
  duplicates. `cargo_common_metadata` is irrelevant for unpublished
  crates. Cargo's own `[lints.cargo]` replaces the useful part.
- **restriction: never as a group.** `blanket_clippy_restriction_lints`
  (suspicious) fires if you try. Cherry-pick.

### 4. Restriction lints (each verified to exist in 1.100)

**Enabled at workspace level:** `allow_attributes`,
`allow_attributes_without_reason`, `unwrap_used`, `unwrap_in_result`,
`panic`, `todo`, `unimplemented`, `dbg_macro`, `print_stdout`,
`print_stderr`, `exit`, `string_slice`, `mem_forget`,
`let_underscore_must_use`, `unused_result_ok`, `map_err_ignore`,
`assertions_on_result_states`, `cfg_not_test`,
`undocumented_unsafe_blocks`, `multiple_unsafe_ops_per_block`,
`unnecessary_safety_comment`, `clone_on_ref_ptr`, `mod_module_files`.

The reasons are in the TOML comments. The ones that need explaining:

- **`exit`** flags `std::process::exit` outside `main`, so no
  disallowed-methods entry is needed for it.
- **`string_slice`:** byte-index slicing of untrusted Matrix text panics
  on a char boundary. Use `str::get` instead.
- **`cfg_not_test`** blocks the `#[cfg(not(test))]` trick that hides
  real behaviour from tests.
- **`let_underscore_must_use` together with `unused_result_ok` is
  deliberate.** `unused_result_ok` suggests `let _ =`, and
  `let_underscore_must_use` forbids exactly that. The pair forces real
  handling, for example
  `if tx.send(x).is_err() { /* receiver gone */ }`, or an `#[expect]`
  with a reason.
- **`mod_module_files`** is a house-layout choice: `foo.rs` plus `foo/`,
  no `mod.rs`. Its opposite, `self_named_module_files`, must stay off.
  The style skill should confirm this choice.

**Not enabled, with reasons:**

- **`expect_used`:** `.expect("invariant: ...")` is the documented way
  to state an invariant. With `allow_attributes_without_reason` on,
  every use would need a second, duplicate reason. Crates that parse
  untrusted input (`kyubi-matrix`, `kyubi-net`, `kyubi-settings`) may
  add `#![warn(clippy::expect_used)]` in lib.rs.
- **`indexing_slicing`:** noisy across the GUI code. Opt in per crate in
  the input parsers. Verus proves the bounds in `kyubi-core` and
  `kyubi-socks`. `allow-indexing-slicing-in-tests` is set, so per-crate
  opt-in stays cheap.
- **`tests_outside_test_module`:** source at 1.100 shows that it flags
  any `#[test]` not under a `#[cfg(test)]` module, with no exemption for
  `tests/` files. Integration tests would fail it.
- **`as_conversions`:** replaced by the pedantic cast lints.
- **`std_instead_of_core`:** only for `no_std`. Consider it for
  `kyubi-core` only if that crate goes `no_std`.
- **`missing_assert_message`:** it has no in-tests option, so test code
  would be noisy.
- **`large_futures`:** this is pedantic, not restriction, and it is
  already on through pedantic.
- **Not yet available:** `undocumented_may_panic_call` and
  `must_use_without_reason` are on Clippy's master page but
  **not in 1.100**.

### 5. rustc lints

**Enabled:**

- `unsafe_code = "deny"`, not `forbid`. The Windows
  `SetWindowDisplayAffinity` call (privacy-and-security.md) needs
  unsafe, and `forbid` cannot be lowered by `#[expect]` or `#[allow]`.
  Confine that call to one module with
  `#[expect(unsafe_code, reason = "...")]`. Pure crates add
  `#![forbid(unsafe_code)]` in lib.rs, `kyubi-core` included, since
  verification.md requires no unsafe there.
  - `inventory::submit!` expands to `unsafe` blocks. `UNSAFE_CODE` is
    declared without `report_in_external_macro`, so rustc should
    suppress it for that external macro's expansion. This is inferred
    from source and untested.
  - Since 1.97, `unsafe_code` fires on all unsafe attributes.
- `unsafe_op_in_unsafe_fn = "deny"`. It already
  **warns by default in edition 2024** (edition guide). Raise it to
  deny.
- `rust_2018_idioms` at priority -1. It brings
  `elided_lifetimes_in_paths`, `explicit_outlives_requirements` and
  `unused_extern_crates`.
- `unreachable_pub`, `unnameable_types`, `let_underscore_drop` (catches
  `let _ = join_handle_or_guard;`), `unused_qualifications`,
  `unused_lifetimes`, `redundant_lifetimes`, `unused_macro_rules`,
  `trivial_numeric_casts`, `non_ascii_idents = "deny"`,
  `closure_returning_async_block`, and `dead_code_pub_in_binary`. The
  last is allow by default, new in 1.97, and applies to bins only.
- `unexpected_cfgs` with `check-cfg = ["cfg(verus_only)"]`, as
  verification.md already plans.

**Not enabled:**

- **`rust_2024_compatibility`:** these are migration lints from 2021 to
  2024. They have nothing to do on a workspace that starts on 2024.
- **`unused_crate_dependencies`:** it fires per target, so tests and
  bins produce false alarms. It is superseded by
  **`cargo::unused_dependencies`** (Cargo 1.100, warn by default), which
  reasons across targets but skips dev-dependencies. Both read rustc's
  unused-externs data. A feature crate linked only for its `inventory`
  registration (D10) will be reported as unused. Reference it with
  `use kyubi_feature_threads as _;` in `kyubi`'s main. That this is also
  what keeps the crate linked is inferred.
- **`missing_debug_implementations`:** in a privacy-first client, a
  derived `Debug` is how tokens and MXIDs reach logs. Write redacting
  `Debug` impls by hand instead.
- **`missing_docs`:** goes in source, `#![warn(missing_docs)]`, in
  `kyubi-core` and `kyubi-feature-api` only. Since 1.82 it also fires
  under `--test`, for example on publicly reachable `#[cfg(test)]`
  items.
- **`unqualified_local_imports`:** still feature-gated.
- **`unused_results`, `single_use_lifetimes`, `meta_variable_misuse`:**
  too noisy or prone to false positives.

### 6. Rustdoc

Set `broken_intra_doc_links` and `private_intra_doc_links` (both warn by
default) to deny. Add `bare_urls` and `unescaped_backticks` at warn.
1.100 added the warn-by-default `invalid_markdown_table`. Clippy's
`doc_markdown` (pedantic) runs under clippy. Its `doc-valid-idents` list
takes `".."` to extend the default list. `OAuth` is already in the
defaults.

### 7. clippy.toml semantics (verified in `clippy_config` and `clippy_utils` at 1.100.0)

- **Lookup.** Clippy searches `CLIPPY_CONF_DIR`, then
  `CARGO_MANIFEST_DIR`, then walks up the tree and uses **the first**
  `clippy.toml` or `.clippy.toml` it finds. **It never merges.**
  - Without its own file, `tor/` inherits the root file, and a per-crate
    file would replace the root list entirely.
  - Give `tor/` its own clippy.toml. kyubi-tor legitimately opens
    sockets and writes its protocol to stdout.
  - Exceptions inside the main workspace are
    `#[expect(clippy::disallowed_methods, reason = ...)]` at the
    sanctioned call sites, as privacy-and-security.md already plans. For
    the types, `kyubi-net` puts
    `#![expect(clippy::disallowed_types, reason = ...)]` in its lib.rs.
- **`msrv`.** If unset, clippy reads `CARGO_PKG_RUST_VERSION`. If both
  are set and differ, it warns and uses clippy.toml's value. Set
  `rust-version = "1.100"` in `[workspace.package]` and leave `msrv`
  out.
- **Entry fields.** `disallowed-methods` and `-types` entries take
  `path`, `reason`, `replacement` and `allow-invalid`.
- **Path resolution.** Paths start with the **real crate name**
  (`tcx.crate_name`), not a Cargo rename. gpui-pre's
  `[lib] name = "gpui"`, so `gpui::...` paths work. If the crate is not
  loaded in the crate being linted, the entry is silently ignored. That
  is why one root list can name reqwest and matrix_sdk paths for every
  crate. But if the crate is loaded and the path does not resolve,
  clippy prints a warning, which becomes a CI failure under deny.
  - In reqwest 0.13.5, `ClientBuilder::unix_socket` is `#[cfg(unix)]`,
    `windows_named_pipe` is `#[cfg(target_os = "windows")]`, and
    `reqwest::blocking` is behind the `blocking` feature.
  - **The table in privacy-and-security.md therefore breaks CI on the
    other OS unless those entries carry `allow-invalid = true`.** Use
    `allow-invalid` only for gated entries, because it also hides typos.
    The `#[expect]` at a sanctioned call site is the canary for the
    ungated ones.
- **The `Default` bypass.** reqwest 0.13.5 has `impl Default for Client`
  and `impl Default for ClientBuilder`, for both async and blocking. A
  disallowed-methods entry cannot name a trait impl. Add
  `reqwest::Client` and `reqwest::ClientBuilder` to `disallowed-types`
  so that `Default::default()` and `#[derive(Default)]` are caught
  wherever the type is named. kyubi-matrix never needs to name the type,
  because it receives a kyubi-net newtype.
- **UDP is a gap in the design.** No rule covers `UdpSocket`. Add
  `std::net::UdpSocket`, `tokio::net::UdpSocket` and
  `tokio::net::TcpSocket` to `disallowed-types`.
- **Test exemptions.** `allow-unwrap-in-tests`, `allow-expect-in-tests`,
  `allow-panic-in-tests`, `allow-indexing-slicing-in-tests`,
  `allow-dbg-in-tests` and `allow-print-in-tests` all exist. They use
  `is_in_test`: a `#[test]` function, an ancestor carrying
  `#[cfg(test)]`, or, as of 1.100, any file under `tests/`. `todo` and
  `unimplemented` have no test exemption. `allow-unwrap-types` is new.
  Setting it to `["std::sync::LockResult"]` allows `lock().unwrap()`.
- **`std::sync::Mutex` stays allowed.** tokio's guidance favours a std
  mutex for short critical sections that do not span an `.await`, and
  `await_holding_lock` (warn by default) catches the case that does.
  `await-holding-invalid-types` gets `tracing::span::Entered` and
  `EnteredSpan`.
- **`avoid-breaking-exported-api`** defaults to `true`. Set it to
  `false`: nothing is published, so the lints it guards, such as
  `unnecessary_wraps` and `trivially_copy_pass_by_ref`, can apply to pub
  APIs.
- **`too-many-arguments-threshold`** defaults to 7. It is stated
  explicitly so that nobody raises it quietly.
- **`future-size-threshold`** defaults to 16384.

### 8. The vendored `gpui_tokio`

An empty `[lints]` table removes only the workspace levels. Default
clippy and rustc lints, the root clippy.toml, and
`build.warnings = deny` still apply to it, because it is a local
package. Give it an empty `[lints]` table and, in its lib.rs,
`#![allow(clippy::all, clippy::pedantic, reason = "vendored Apache-2.0 upstream; kept byte-close to Zed")]`.
Inner allows pass `allow_attributes`.

### 9. Proposed blocks

```toml
[workspace.package]
edition = "2024"
rust-version = "1.100"

[workspace.lints.rust]
rust_2018_idioms = { level = "warn", priority = -1 }
unsafe_code = "deny"
unsafe_op_in_unsafe_fn = "deny"
unreachable_pub = "warn"
unnameable_types = "warn"
let_underscore_drop = "warn"
unused_qualifications = "warn"
unused_lifetimes = "warn"
redundant_lifetimes = "warn"
unused_macro_rules = "warn"
trivial_numeric_casts = "warn"
non_ascii_idents = "deny"
closure_returning_async_block = "warn"
dead_code_pub_in_binary = "warn"
unexpected_cfgs = { level = "warn", check-cfg = ["cfg(verus_only)"] }

[workspace.lints.rustdoc]
broken_intra_doc_links = "deny"
private_intra_doc_links = "deny"
bare_urls = "warn"
unescaped_backticks = "warn"

[workspace.lints.cargo]
unused_dependencies = "warn"   # the default since 1.100; stated for visibility

[workspace.lints.clippy]
pedantic = { level = "warn", priority = -1 }
must_use_candidate = "allow"
missing_errors_doc = "allow"
missing_panics_doc = "allow"
similar_names = "allow"
too_many_lines = "allow"
struct_excessive_bools = "allow"
struct_field_names = "allow"
return_self_not_must_use = "allow"
allow_attributes = "warn"
allow_attributes_without_reason = "warn"
unwrap_used = "warn"
unwrap_in_result = "warn"
panic = "warn"
todo = "warn"
unimplemented = "warn"
dbg_macro = "warn"
print_stdout = "warn"
print_stderr = "warn"
exit = "warn"
string_slice = "warn"
mem_forget = "warn"
let_underscore_must_use = "warn"
unused_result_ok = "warn"
map_err_ignore = "warn"
assertions_on_result_states = "warn"
cfg_not_test = "warn"
undocumented_unsafe_blocks = "warn"
multiple_unsafe_ops_per_block = "warn"
unnecessary_safety_comment = "warn"
clone_on_ref_ptr = "warn"
mod_module_files = "warn"
```

Every member uses `[lints]` with `workspace = true`, except
`gpui_tokio`, which gets an empty `[lints]` table. `tor/Cargo.toml`
repeats the block, minus `dead_code_pub_in_binary` if it is unwanted
there.

The clippy.toml, with a reason on every entry, is in the scratchpad file
named above. Its keys:

- `avoid-breaking-exported-api = false`,
  `too-many-arguments-threshold = 7`, `future-size-threshold = 16384`.
- `allow-{unwrap,panic,print,indexing-slicing}-in-tests = true`,
  `allow-dbg-in-tests = false`,
  `allow-unwrap-types = ["std::sync::LockResult"]`.
- `doc-valid-idents = ["MXID","MXIDs","JSONC","GPUI","Megolm","Verus","SOCKS5",".."]`.
- **`disallowed-methods`:**
  - reqwest constructors: `Client::new`, `Client::builder`,
    `ClientBuilder::new` and `get`. The `unix_socket`,
    `windows_named_pipe` and `blocking::*` entries carry
    `allow-invalid = true`.
  - matrix_sdk: `Client::new`, `Client::builder`,
    `ClientBuilder::proxy`, `ClientBuilder::user_agent`, and
    `encryption::Encryption::{export,import}_room_keys`.
  - Sockets and name resolution: `std::net::TcpStream::connect`,
    `tokio::net::TcpStream::connect`, `tokio::net::lookup_host` and
    `std::net::ToSocketAddrs::to_socket_addrs`.
  - GPUI: `gpui::Application::with_http_client` and
    `gpui::App::set_http_client`. Both methods were verified in gpui-pre
    0.3.14's `src/app.rs`.
  - Blocking: `std::thread::sleep`, `futures::executor::block_on` and
    `tokio::runtime::Handle::block_on`.
  - Environment: `std::env::{set_var,remove_var}`. Both are already
    unsafe in edition 2024, so `unsafe_code` also catches them.
  - OS time zone (only kyubi-ui's display formatter may read it):
    `jiff::tz::TimeZone::{system,try_system}` and
    `jiff::ZonedDateTime::now`.
- **`disallowed-types`:** `reqwest::Client`, `reqwest::ClientBuilder`,
  `std::net::UdpSocket`, `tokio::net::UdpSocket`,
  `tokio::net::TcpSocket`.
- **`await-holding-invalid-types`:**
  `tracing::span::{Entered,EnteredSpan}`.

### 10. Unverified (label these inferred in the skill)

- How clippy behaves on code inside `verus!`, and whether pedantic
  produces false positives there. Run it on `kyubi-core` early.
- `unsafe_code` on `inventory::submit!` expansions (inferred quiet).
- `build.warnings` covering rustdoc.
- Paths I did not read in source: matrix_sdk (taken from the design's
  research), tokio, futures and tracing. The first real `cargo clippy`
  will warn on any that do not resolve.
- `impl TryFrom<SystemTime> for jiff::ZonedDateTime` reads the system
  time zone, and a trait impl cannot be disallowed.
- The `cfg_attr(..., expect)` pattern for expectations met under only
  some cfgs.

## Key facts

- Clippy's lint list for 1.100.0 is served at
  clippy.rust-lang.org/rust-1.100.0/index.html
  (rust-lang.github.io/rust-clippy redirects there) and is identical to
  /stable/; lints.json is no longer served (404). (read-source-or-docs)
  <https://clippy.rust-lang.org/rust-1.100.0/index.html>
- #[expect] for lints (RFC 2383) was stabilized in Rust 1.81.0.
  (read-source-or-docs)
  <https://raw.githubusercontent.com/rust-lang/rust/1.100.0/RELEASES.md>
- Cargo build.warnings (CARGO_BUILD_WARNINGS=allow|warn|deny) was
  stabilized in Cargo 1.97 and is recommended by the clippy book over -D
  warnings, which it says invalidates build caches.
  (read-source-or-docs)
  <RELEASES.md 1.97.0; <https://doc.rust-lang.org/1.100.0/cargo/reference/config.html#buildwarnings>;
  clippy book/src/usage.md at 1.100.0>
- Rust 1.100 introduced Cargo's own lints in a [lints.cargo] table,
  including cargo::unused_dependencies (warn),
  unused_workspace_dependencies, unused_workspace_package_fields and
  missing_lints_inheritance (all warn by default, no feature gate).
  (read-source-or-docs)
  <RELEASES.md 1.100.0; <https://doc.rust-lang.org/1.100.0/cargo/reference/lints.html>;
  cargo 0.101.0 src/diagnostics/rules/unused_dependencies.rs
  (feature_gate: None)>
- A member's [lints] with workspace = true cannot include overrides;
  Cargo errors with 'cannot override `workspace.lints` in `lints`'.
  (read-source-or-docs) (source: cargo 0.101.0
  src/workspace/parser/mod.rs lints_inherit_with)
- clippy::lint_groups_priority does not check lints inherited via
  lints.workspace = true. (read-source-or-docs) (source: Clippy 1.100
  lint docs for lint_groups_priority)
- Clippy uses the first clippy.toml/.clippy.toml found (CLIPPY_CONF_DIR,
  then CARGO_MANIFEST_DIR, walking up) and does not merge files.
  (read-source-or-docs) (source: clippy_config/src/conf.rs
  load_conf_file at rust 1.100.0)
- If clippy.toml msrv and Cargo rust-version differ, clippy warns and
  uses clippy.toml; with no msrv it reads CARGO_PKG_RUST_VERSION.
  (read-source-or-docs) (source: clippy_config/src/conf.rs at 1.100.0)
- disallowed-methods/types entries accept path, reason, replacement,
  allow-invalid; paths of unloaded crates are silently ignored, but an
  unresolvable path in a loaded crate emits a warning suggesting
  allow-invalid = true. (read-source-or-docs) (source:
  clippy_config/src/types.rs create_disallowed_map at 1.100.0; book
  lint_configuration.md)
- Disallowed paths resolve by real crate name (tcx.crate_name), not
  Cargo rename; gpui-pre 0.3.14's lib name is gpui.
  (read-source-or-docs) (source: clippy_utils/src/paths.rs find_crates
  at 1.100.0; gpui-pre-0.3.14 Cargo.toml [lib] name = "gpui")
- reqwest 0.13.5: ClientBuilder::unix_socket is cfg(unix),
  windows_named_pipe is cfg(target_os = "windows"), reqwest::blocking is
  behind feature blocking; Client and ClientBuilder implement Default.
  (read-source-or-docs) (source: reqwest-0.13.5 src/async_impl/client.rs
  and src/lib.rs (crates.io tarball))
- rustc skips clippy:: lint attributes (including expect) when clippy
  isn't running (CheckLintNameResult::MissingTool => continue),
  so #[expect(clippy::x)] does not warn as unfulfilled under plain cargo
  check. (read-source-or-docs) (source:
  compiler/rustc_lint/src/levels.rs and context.rs at 1.100.0)
- Clippy's is_in_test (used by allow-unwrap/panic/indexing-in-tests)
  covers #[test] fns, #[cfg(test)] ancestors and files under tests/;
  tests_outside_test_module has no tests/ exemption.
  (read-source-or-docs) (source: clippy_utils/src/lib.rs and
  clippy_lints/src/tests_outside_test_module.rs at 1.100.0)
- await_holding_lock, await_holding_refcell_ref,
  await_holding_invalid_type are in clippy::suspicious (warn by
  default); disallowed_methods/types/fields are style (warn).
  (read-source-or-docs) (source: Clippy 1.100 lint list)
- unsafe_op_in_unsafe_fn warns by default in edition 2024;
  std::env::set_var/remove_var are unsafe in edition 2024.
  (read-source-or-docs)
  <https://doc.rust-lang.org/edition-guide/rust-2024/unsafe-op-in-unsafe-fn.html>;
  .../newly-unsafe-functions.html>
- New config allow-unwrap-types (e.g. ["std::sync::LockResult"]) affects
  unwrap_used and expect_used. (read-source-or-docs) (source: clippy
  book lint_configuration.md at 1.100.0)
- module_name_repetitions is now in restriction (not pedantic);
  redundant_clone is nursery; unchecked_duration_subtraction renamed to
  unchecked_time_subtraction; string_to_string deprecated (1.91).
  (read-source-or-docs) (source: Clippy 1.100 lint list (parsed))
- dead_code_pub_in_binary is a new allow-by-default rustc lint (1.97);
  unqualified_local_imports is still feature-gated.
  (read-source-or-docs) (source: RELEASES.md 1.97.0; rustc lint listing
  allowed-by-default at 1.100.0)
- Clippy runs as RUSTC_WORKSPACE_WRAPPER; its artifacts for workspace
  members are cached separately from cargo check while dependencies are
  shared. (read-source-or-docs)
  <https://doc.rust-lang.org/1.100.0/cargo/reference/config.html#buildrustc-workspace-wrapper>
- jiff is at 1.0.3 and its zoned type is ZonedDateTime;
  TimeZone::system/try_system and ZonedDateTime::now read the OS time
  zone. (read-source-or-docs) (source: crates.io API; jiff-1.0.3
  src/lib.rs, src/zoned.rs, src/tz/timezone.rs)
- UNSAFE_CODE is declared without report_in_external_macro, so it should
  not fire inside inventory::submit! expansions. (inferred) (source:
  compiler/rustc_lint_defs/src/builtin.rs at 1.100.0; inventory 0.3.25
  src/lib.rs)

## Stale beliefs

- **Belief:** Use `cargo clippy -- -D warnings` (or
  RUSTFLAGS=-Dwarnings) in CI. **Correction:** Since Cargo 1.97 use
  `CARGO_BUILD_WARNINGS=deny` (build.warnings); the clippy book calls it
  recommended and says -D warnings invalidates caches. Do not commit it
  to .cargo/config.toml for local dev. (source: RELEASES.md 1.97.0;
  clippy book usage.md at 1.100.0)
- **Belief:** Enable rustc's unused_crate_dependencies or install
  cargo-udeps/cargo-machete to find unused deps. **Correction:** Cargo
  1.100 ships cargo::unused_dependencies (warn by default) in
  [lints.cargo], which handles multiple targets; dev-dependencies are
  unchecked. (source: RELEASES.md 1.100.0; Cargo reference lints.html)
- **Belief:** [lints] has only rust, clippy and rustdoc tables.
  **Correction:** There is also [lints.cargo] (1.100) with Cargo's own
  lints such as missing_lints_inheritance and
  unused_workspace_dependencies.
  <https://doc.rust-lang.org/1.100.0/cargo/reference/lints.html>
- **Belief:** A member can write `[lints] workspace = true` and add a
  few overrides beside it. **Correction:** Cargo rejects overrides
  alongside workspace = true; per-crate differences go in source as
  inner attributes (#![warn(...)]) or the crate stops inheriting.
  (source: cargo 0.101.0 src/workspace/parser/mod.rs)
- **Belief:** clippy::lint_groups_priority will catch a group missing
  priority = -1. **Correction:** It does not check inherited workspace
  lints, so the root [workspace.lints] must set priority = -1 on every
  group itself. (source: Clippy 1.100 lint_groups_priority docs)
- **Belief:** Fetch rust-lang.github.io/rust-clippy/master/lints.json
  for the lint list. **Correction:** The site moved to
  clippy.rust-lang.org and lints.json returns 404; versioned HTML pages
  like /rust-1.100.0/index.html exist. (source: curl of
  clippy.rust-lang.org on 2026-11-28)
- **Belief:** Disallowed-methods entries with cfg- or feature-gated
  paths are harmless on other platforms. **Correction:** In a crate that
  loads the dependency, an unresolvable path emits a warning (a CI
  failure under deny); gated entries such as reqwest's unix_socket,
  windows_named_pipe and blocking::* need allow-invalid = true. (source:
  clippy_config/src/types.rs at 1.100.0; reqwest 0.13.5 source)
- **Belief:** Listing reqwest::Client::new and ::builder in
  disallowed-methods confines client construction. **Correction:**
  Client and ClientBuilder implement Default, which a method entry
  cannot name; add both types to disallowed-types. (source:
  reqwest-0.13.5 src/async_impl/client.rs)
- **Belief:** A crate-local clippy.toml adds to the workspace one.
  **Correction:** Clippy loads only the first clippy.toml found walking
  up and never merges; tor/ needs a full file of its own. (source:
  clippy_config/src/conf.rs load_conf_file)
- **Belief:** clippy::module_name_repetitions is pedantic and needs
  allowing when pedantic is on. **Correction:** It is now in
  restriction; no allow is needed. (source: Clippy 1.100 lint list)
- **Belief:** redundant_clone is a perf lint that is on by default.
  **Correction:** It is nursery (allow). (source: Clippy 1.100 lint
  list)
- **Belief:** Use clippy::unchecked_duration_subtraction.
  **Correction:** Renamed to unchecked_time_subtraction (pedantic).
  (source: Clippy 1.100 lint list (Past names))
- **Belief:** allow-unwrap-in-tests does not cover integration tests or
  helpers in tests/. **Correction:** In 1.100, is_in_test also matches
  any file under tests/. (source: clippy_utils/src/lib.rs
  is_in_integration_test_file at 1.100.0)
- **Belief:** #[expect(clippy::x)] will warn as unfulfilled under plain
  cargo check. **Correction:** rustc skips tool lints when the tool
  isn't running (MissingTool => continue). (source:
  rustc_lint/src/levels.rs at 1.100.0)
- **Belief:** Enable rust_2024_compatibility to be modern.
  **Correction:** These are 2021-to-2024 migration lints; on an
  edition-2024 workspace they are pointless. Use rust_2018_idioms plus
  individual lints. (source: rustc lint groups page at 1.100.0; edition
  guide)
- **Belief:** unsafe_code = "forbid" workspace-wide is the secure
  default. **Correction:** forbid cannot be lowered
  by #[expect]/#[allow]; kyubi needs Windows FFI
  (SetWindowDisplayAffinity), so deny it at workspace level and
  use #![forbid(unsafe_code)] in each pure crate. (source: rustc lint
  level semantics; kyubi docs/privacy-and-security.md)
- **Belief:** jiff's zoned type is jiff::Zoned. **Correction:** jiff
  1.0.3 calls it jiff::ZonedDateTime. (source: jiff-1.0.3 src/lib.rs and
  src/zoned.rs)
- **Belief:** undocumented_may_panic_call and must_use_without_reason
  are available in stable clippy. **Correction:** They are on master
  only, not in 1.100. (source: Clippy master vs rust-1.100.0 lint pages)
