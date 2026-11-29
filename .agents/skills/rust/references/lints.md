# Lints: `[workspace.lints]`, `clippy.toml`, `#[expect]`

A proposed lint configuration for a workspace that has none, and the
mechanics that defeat assumptions in any workspace. A project's existing
configuration wins; propose changes to it rather than diverging. Every
lint name, group, level and `clippy.toml` key here was checked on
2026-11-28 against the Clippy lint index for 1.100.0
(<https://clippy.rust-lang.org/rust-1.100.0/index.html>), the rustc and
rustdoc lint pages at <https://doc.rust-lang.org/1.100.0/>, the Cargo
lints reference
(<https://doc.rust-lang.org/1.100.0/cargo/reference/lints.html>) and the
Cargo 0.101.0 source. None of it had been run. On a different toolchain,
re-check names against that release's index; the first `cargo clippy` is
the real check, and an entry it rejects is fixed in the same commit.

## Contents

- [Mechanics that defeat assumptions](#mechanics-that-defeat-assumptions)
- [The workspace lint block](#the-workspace-lint-block)
- [Per-crate differences go in source](#per-crate-differences-go-in-source)
- [Lints deliberately left off](#lints-deliberately-left-off)
- [clippy.toml](#clippytoml)
- [Suppressing a lint](#suppressing-a-lint)
- [Running the lints](#running-the-lints)
- [Unchecked or untested](#unchecked-or-untested)

## Mechanics that defeat assumptions

- **Four tool tables.** `[workspace.lints.rust]`, `.clippy`, `.rustdoc`
  and, new in Rust 1.100, `.cargo` (Cargo's own lints). A short entry
  `x = "warn"` means `{ level = "warn", priority = 0 }`.
- **Groups need `priority = -1`.** Cargo ignores key order. Lower
  priority applies first and higher overrides it. Clippy's
  `lint_groups_priority` is expected not to check lints inherited with
  `workspace = true` (unchecked: its source was not read), so make the
  root manifest right by itself. The same applies to rustc groups such
  as `rust_2018_idioms`.
- **A member cannot override inherited lints.** `[lints]` with
  `workspace = true` plus any other key is a hard error in Cargo 0.101.0
  ("cannot override `workspace.lints` in `lints`"). Per-crate
  differences go in the crate root as inner attributes (next section).
- **Every member inherits.** `cargo::missing_lints_inheritance` (warn by
  default since 1.100) fires on a member without a `[lints]` table while
  `[workspace.lints]` exists. Opt a crate out on purpose with an empty
  `[lints]` table.
- **Workspace lints do not cross workspaces.** A nested workspace
  repeats the block in its own root manifest and gets its own
  `clippy.toml` ([below](#clippytoml)).
- **`warn` can fail CI without failing the edit loop.** Run CI and the
  pre-commit check with `CARGO_BUILD_WARNINGS=deny` (Cargo
  `build.warnings`, stable since 1.97), so `warn` means "fails the gate,
  does not stop a local build mid-edit". Never commit
  `warnings = "deny"` to `.cargo/config.toml`, and never use
  `-D warnings` or `RUSTFLAGS=-Dwarnings`: the Clippy book for 1.100
  says the flag "will invalidate build caches and is therefore not
  recommended".

## The workspace lint block

Root `Cargo.toml`. Each member has `[lints]` with `workspace = true`,
except vendored crates ([below](#vendored-crates)).

```toml
[workspace.package]
edition = "2024"
rust-version = "1.100"   # the one MSRV source; clippy reads it, so clippy.toml has no `msrv`

[workspace.lints.rust]
rust_2018_idioms = { level = "warn", priority = -1 }  # elided_lifetimes_in_paths and friends
unsafe_code = "deny"                 # not forbid: see "Per-crate differences" and security.md
unsafe_op_in_unsafe_fn = "deny"      # warn by default in edition 2024; raised
unreachable_pub = "warn"             # pub(crate) unless it is the crate's API
unnameable_types = "warn"            # a pub type reachable only through a private path
let_underscore_drop = "warn"         # `let _ = guard;` drops at once
unused_qualifications = "warn"
unused_lifetimes = "warn"
redundant_lifetimes = "warn"
unused_macro_rules = "warn"
trivial_numeric_casts = "warn"
non_ascii_idents = "deny"            # homoglyph identifiers in security code
closure_returning_async_block = "warn"  # write `async || {}`, an async closure
# unexpected_cfgs = { level = "warn", check-cfg = ["cfg(verus_only)"] }  # Verus crates only

[workspace.lints.rustdoc]
broken_intra_doc_links = "deny"
private_intra_doc_links = "deny"
bare_urls = "warn"
unescaped_backticks = "warn"

[workspace.lints.cargo]
unused_dependencies = "warn"         # the 1.100 default, stated so it is visible; see "Unchecked or untested"

[workspace.lints.clippy]
# Default groups (correctness deny; suspicious, style, complexity, perf warn) stay on.
pedantic = { level = "warn", priority = -1 }
# Pedantic lints that cost more than they catch in an unpublished application:
must_use_candidate = "allow"         # #[must_use] is placed by judgement (errors-and-api.md)
missing_errors_doc = "allow"         # re-enabled in source for API crates
missing_panics_doc = "allow"
similar_names = "allow"
too_many_lines = "allow"
struct_excessive_bools = "allow"     # settings structs are bool-heavy by design
struct_field_names = "allow"
# Restriction lints, cherry-picked (never the whole group):
allow_attributes = "warn"            # outer #[allow] becomes #[expect]
allow_attributes_without_reason = "warn"
unwrap_used = "warn"
unwrap_in_result = "warn"
panic = "warn"
todo = "warn"
unimplemented = "warn"
dbg_macro = "warn"
print_stdout = "warn"                # diagnostics go through tracing
print_stderr = "warn"
exit = "warn"                        # std::process::exit outside main
string_slice = "warn"                # &s[..n] on untrusted text panics inside a char
mem_forget = "warn"
let_underscore_must_use = "warn"     # with unused_result_ok: no silent discards
unused_result_ok = "warn"
map_err_ignore = "warn"              # map_err(|_| ..) loses the cause
assertions_on_result_states = "warn"
cfg_not_test = "warn"                # no #[cfg(not(test))] hiding behaviour from tests
undocumented_unsafe_blocks = "warn"
multiple_unsafe_ops_per_block = "warn"
unnecessary_safety_comment = "warn"
clone_on_ref_ptr = "warn"            # Arc::clone(&x), so a refcount bump reads as one
mod_module_files = "warn"            # house layout: foo.rs plus foo/, never mod.rs
error_impl_error = "warn"            # error types are named for their operation, not `Error`
str_to_string = "warn"               # "x".to_owned(), not "x".to_string()
```

A published library also wants `missing_docs` and keeps
`avoid-breaking-exported-api` at its default; the `allow` entries above
assume an application.

`dead_code_pub_in_binary` (1.97, allow by default) is **not** in the
block. On Cargo 1.100, `cargo check --all-targets` falsely fires it on
`pub` items in library unit tests; the fix ships in Cargo 1.101 (Cargo
CHANGELOG, cargo#17608). Under an `--all-targets` gate every library
crate would fail. Until the toolchain reaches 1.101, set it only in bin
crates' roots (next section).

Three facts the block relies on, each checked in the 1.100 index:
`module_name_repetitions` moved to **restriction**, so pedantic no
longer turns it on and it needs no allow; `redundant_clone` is
**nursery**, so nothing above enables it; `await_holding_lock`,
`await_holding_refcell_ref` and `let_underscore_future` are already
**suspicious** at warn, so they need no entry.

### Vendored crates

A crate copied from upstream and kept byte-close to it gets an empty
`[lints]` table, and in its `lib.rs`:

```rust
#![allow(
    clippy::all,
    clippy::pedantic,
    reason = "vendored upstream; kept byte-close to the origin"
)]
```

An empty table removes only the workspace levels. Default rustc and
Clippy lints, the root `clippy.toml` and `CARGO_BUILD_WARNINGS=deny`
still apply, because it is a local package. Inner `#![allow]` passes
`allow_attributes`, which flags outer attributes only.

## Per-crate differences go in source

Because a member cannot override inherited levels, a crate that needs
stricter lints says so at its root:

| Crate kind | Root attributes | Why |
|---|---|---|
| A pure or verified core | `#![forbid(unsafe_code)]`, `#![warn(missing_docs, clippy::missing_errors_doc)]` | No unsafe ever; its API is read by every shell crate |
| A plugin or API crate other crates implement | `#![warn(missing_docs, clippy::missing_errors_doc)]` | It is the contract |
| Crates that parse server, network or file input | `#![warn(clippy::expect_used, clippy::indexing_slicing)]` | A panic there is a remote crash |
| Crates with no FFI and no `inventory` registration | `#![forbid(unsafe_code)]` | Nothing may lower the level later |
| Crates that register through `inventory` | none until tested | Whether `inventory::submit!` passes `forbid` is untested ([security.md](security.md#the-unsafe-policy)) |
| Bin crates | `#![warn(dead_code_pub_in_binary)]` | A `pub` item in a bin is dead API; workspace-wide it false-fires on Cargo 1.100 (above) |
| Crates that generate schemas, registries or other ordered output | `#![warn(clippy::iter_over_hash_type)]` | Their order must not vary per run ([testing.md](testing.md#keeping-tests-honest)) |

`missing_docs` also fires under `--test` since 1.83, on publicly
reachable `#[cfg(test)]` items.

## Lints deliberately left off

| Lint | Why not |
|---|---|
| `clippy::restriction` as a group | `blanket_clippy_restriction_lints` (suspicious) fires; the group contains contradictory lints |
| `clippy::nursery` as a group | False-positive prone by definition. Cherry-pick one only with a recorded reason |
| `clippy::cargo` group | `multiple_crate_versions` cannot pass with large frameworks in the graph; cargo-deny handles duplicates; `cargo_common_metadata` is for published crates |
| `expect_used` workspace-wide | `.expect("... should ...")` is how code states an invariant ([errors-and-api.md](errors-and-api.md)). With `allow_attributes_without_reason` on, every use would need a second reason. Input-parsing crates opt in at their root |
| `indexing_slicing` workspace-wide | Noisy in GUI code; a verified core proves bounds. Opt in per crate |
| `as_conversions` | Flags every `as`, safe ones included. The pedantic `cast_*` lints catch the lossy ones |
| `tests_outside_test_module` | Its 1.100 description names no `tests/` exemption, so every integration test would likely fail it (inferred from the index text) |
| `missing_assert_message` | No in-tests option |
| `wildcard_enum_match_arm` | Exhaustive matching is a review rule; the lint's behaviour on foreign `#[non_exhaustive]` enums was not checked |
| `rustc::missing_debug_implementations` | A derived `Debug` is how tokens and identifiers reach logs; types holding them write `Debug` by hand ([security.md](security.md#secrets)) |
| `rustc::rust_2024_compatibility` | Migration lints from 2021 to 2024; a new workspace starts on 2024 |
| `rustc::unused_crate_dependencies` | Fires per target, so tests and bins give false alarms. `cargo::unused_dependencies` reasons across targets |
| `rustc::unused_results`, `single_use_lifetimes`, `meta_variable_misuse` | Too noisy or false-positive prone |
| `rustc::unqualified_local_imports` | Still feature-gated on 1.100 |
| `undocumented_may_panic_call`, `must_use_without_reason` | On Clippy master, **not** in 1.100; naming them is an unknown-lint warning, which fails a deny-warnings gate |

`cargo::unused_dependencies` never checks `[dev-dependencies]` (its
exact scope is in [tooling.md](tooling.md#cargo-changes-agents-miss)),
and reports a crate that is linked only for its `inventory` registration
as unused. Reference it from the binary's `main.rs` with
`use some_plugin_crate as _;`. That this also keeps the crate linked is
inferred, not tested.

## clippy.toml

Clippy searches `CLIPPY_CONF_DIR`, then the crate's manifest directory,
then walks up, and uses the **first** `clippy.toml` or `.clippy.toml` it
finds. It never merges files (`clippy_config/src/conf.rs` at 1.100.0).
So: one file at the root for each workspace, complete in itself. A
per-crate file would replace the root list entirely.

Path semantics, read in `clippy_config` and `clippy_utils` at 1.100.0
and not run:

- Paths start with the **real crate name**, not a Cargo rename.
  `gpui-pre` has `[lib] name = "gpui"`, so `gpui::...` works.
- An entry naming a crate the linted crate does not load is, on that
  reading, silently ignored. That is why one list can name reqwest and
  matrix-sdk for every crate. A canary test settles it
  ([below](#where-an-entry-is-allowed)).
- An entry whose crate is loaded but whose path does not resolve prints
  a warning, which fails a deny-warnings gate. reqwest 0.13.5's
  `unix_socket` is `cfg(unix)`, `windows_named_pipe` is
  `cfg(target_os = "windows")`, and `reqwest::blocking` needs the
  `blocking` feature, so those entries carry `allow-invalid = true`. Use
  `allow-invalid` only on gated entries: it also hides typos.
- A method entry cannot name a trait impl. reqwest's `Client` and
  `ClientBuilder` implement `Default`, so `Default::default()` and
  `#[derive(Default)]` bypass the method list. The types therefore go in
  `disallowed-types`.

A base file, then optional blocks for projects that have the matching
boundary. `net::make_http_client` stands for the project's one
sanctioned constructor.

```toml
# clippy.toml at the workspace root. No `msrv`: clippy reads rust-version.
avoid-breaking-exported-api = false   # unpublished application: let pub APIs be fixed
too-many-arguments-threshold = 7      # the default, stated so nobody raises it quietly
future-size-threshold = 16384         # the default; Box::pin larger futures
large-error-threshold = 128           # the default; box large error variants

allow-unwrap-in-tests = true
allow-expect-in-tests = true
allow-panic-in-tests = true
allow-print-in-tests = true
allow-indexing-slicing-in-tests = true
allow-dbg-in-tests = false
allow-unwrap-types = ["std::sync::LockResult"]   # lock().unwrap() propagates a panic

doc-valid-idents = ["GPUI", "JSONC", "SOCKS5", ".."]   # ".." keeps clippy's defaults

disallowed-methods = [
  # Blocking an executor thread.
  { path = "std::thread::sleep", reason = "blocks a UI thread or a tokio worker; use a timer" },
  { path = "futures::executor::block_on", reason = "stalls or deadlocks an executor; .await or spawn" },
  { path = "futures_executor::block_on", reason = "stalls or deadlocks an executor; .await or spawn" },
  { path = "tokio::runtime::Handle::block_on", reason = "panics inside a runtime and freezes a UI thread" },
  { path = "tokio::task::block_in_place", reason = "panics on a current-thread runtime and blocks a worker; restructure as async or spawn_blocking" },
  # Process environment: unsafe in edition 2024 and racy once threads run.
  { path = "std::env::set_var", reason = "pass configuration explicitly; Command::env for children" },
  { path = "std::env::remove_var", reason = "pass configuration explicitly; Command::env for children" },

  # --- If all HTTP goes through one constructor ---
  { path = "reqwest::Client::new", reason = "only the network module builds HTTP clients", replacement = "net::make_http_client" },
  { path = "reqwest::Client::builder", reason = "only the network module builds HTTP clients", replacement = "net::make_http_client" },
  { path = "reqwest::ClientBuilder::new", reason = "only the network module builds HTTP clients" },
  { path = "reqwest::get", reason = "builds a throwaway client outside the network module" },
  { path = "reqwest::ClientBuilder::unix_socket", reason = "clears every proxy (reqwest 0.13.5 connect.rs)", allow-invalid = true },
  { path = "reqwest::ClientBuilder::windows_named_pipe", reason = "clears every proxy (reqwest 0.13.5 connect.rs)", allow-invalid = true },
  { path = "reqwest::blocking::Client::new", reason = "blocking client outside the network module", allow-invalid = true },
  { path = "reqwest::blocking::Client::builder", reason = "blocking client outside the network module", allow-invalid = true },
  { path = "reqwest::blocking::get", reason = "blocking client outside the network module", allow-invalid = true },
  # No sockets or local name resolution outside the network module (a proxied or Tor design).
  { path = "std::net::TcpStream::connect", reason = "no sockets outside the network module" },
  { path = "tokio::net::TcpStream::connect", reason = "no sockets outside the network module" },
  { path = "tokio::net::lookup_host", reason = "local DNS leaks the destination; resolve at the proxy (socks5h)" },
  { path = "std::net::ToSocketAddrs::to_socket_addrs", reason = "local DNS leaks the destination" },

  # --- matrix-sdk: it would build its own unproxied reqwest client ---
  { path = "matrix_sdk::Client::new", reason = "use the project's client constructor, which always calls .http_client(..)" },
  { path = "matrix_sdk::Client::builder", reason = "use the project's client constructor, which always calls .http_client(..)" },
  { path = "matrix_sdk::ClientBuilder::proxy", reason = "ignored once http_client is set; proxying lives on the reqwest builder" },
  { path = "matrix_sdk::ClientBuilder::user_agent", reason = "ignored once http_client is set; the UA is set on the reqwest builder" },
  # Optional, where room-key export or import is gated by policy:
  # { path = "matrix_sdk::encryption::Encryption::export_room_keys", reason = "only the key-sharing module" },
  # { path = "matrix_sdk::encryption::Encryption::import_room_keys", reason = "only the key-sharing module" },

  # --- GPUI: no fetching, no unchecked hand-off to the system browser ---
  { path = "gpui::Application::with_http_client", reason = "GPUI's HTTP client stays NullHttpClient" },
  { path = "gpui::App::set_http_client", reason = "GPUI's HTTP client stays NullHttpClient" },
  { path = "gpui::App::open_url", reason = "the browser hop leaves the app's proxy; only the link opener" },
  { path = "gpui::App::open_with_system", reason = "same as open_url" },

  # --- Privacy: the OS time zone identifies the user ---
  { path = "jiff::tz::TimeZone::system", reason = "identifying; only the display formatter" },
  { path = "jiff::tz::TimeZone::try_system", reason = "identifying; only the display formatter" },
  { path = "jiff::ZonedDateTime::now", reason = "reads the OS time zone; use jiff::Timestamp::now" },
]

disallowed-types = [
  # --- If all HTTP goes through one constructor ---
  { path = "reqwest::Client", reason = "only the network module names it; Default::default() bypasses the method list" },
  { path = "reqwest::ClientBuilder", reason = "only the network module names it; it implements Default" },
  { path = "std::net::UdpSocket", reason = "UDP bypasses a SOCKS proxy" },
  { path = "tokio::net::UdpSocket", reason = "UDP bypasses a SOCKS proxy" },
  { path = "tokio::net::TcpSocket", reason = "no sockets outside the network module" },
]

await-holding-invalid-types = [
  { path = "tracing::span::Entered", reason = "an entered span across .await misattributes events; use Instrument" },
  { path = "tracing::span::EnteredSpan", reason = "an entered span across .await misattributes events; use Instrument" },
]
```

Do not list tokio's runtime constructors or `Runtime::block_on`:
`#[tokio::test]` and `#[tokio::main]` expand to them, and
`disallowed_methods` also checks macro expansions (inferred from the
1.100.0 source, untested).

### Where an entry is allowed

Each group of entries has its sanctioned sites, each carrying
`#[expect(clippy::disallowed_methods, reason = "...")]` on the
sanctioned function:

- **Network constructors:** the project's one HTTP constructor and, for
  matrix-sdk, its one SDK client constructor. The network module puts
  `#![expect(clippy::disallowed_types, reason = "...")]` at its root. A
  third site is a design change.
- **Gated library calls** (room-key export and import, for example):
  only the module the project names.
- **The OS time zone:** only the display formatter.
  `impl TryFrom<SystemTime> for jiff::ZonedDateTime` reads the OS time
  zone and is a trait impl, so the list cannot catch it. Review catches
  it.
- **`open_url`, `open_with_system`:** only the link opener, which asks
  the project's policy whether leaving through the browser is allowed.

A nested workspace's `clippy.toml` is a full copy, so the blocking,
socket and environment entries keep applying there. Entries for crates
it does not load are ignored. Differences are commented in the copy.

The list sees only the project's own code. Inside dependencies the guard
is a cargo-deny ban on other HTTP clients and the `cargo tree` audits
([dependencies.md](dependencies.md)). Add a canary: a fixture outside
the network module that calls `reqwest::Client::new()` and a CI step
asserting that clippy rejects it. A lint that matches nothing looks
exactly like a lint that passes.

## Suppressing a lint

- Write `#[expect(lint, reason = "...")]` (stable since 1.81). It
  suppresses like `#[allow]` and warns through
  `unfulfilled_lint_expectations` when the lint stops firing, so stale
  suppressions surface. `allow_attributes` and
  `allow_attributes_without_reason` enforce both halves.
- Put it on the smallest item that needs it. Crate-level suppression is
  only for inner attributes the table above lists.
- The reason states the fact that makes the lint wrong here: "the helper
  speaks its protocol on stdout", not "needed" or "false positive".
- `#[expect(clippy::x)]` is checked only under clippy, so `cargo check`
  never reports it as unfulfilled. The mechanism (rustc skips tool lints
  when the tool is not running, in `rustc_lint/src/levels.rs`) is
  unchecked at 1.100.0.
- An expectation met under only one `cfg` becomes an unfulfilled warning
  under the others: a Windows-only call site, or a lint that fires only
  with `--all-targets`. Write
  `#[cfg_attr(windows, expect(..., reason = "..."))]` there (inferred,
  untested).
- An unfulfilled expectation means the suppression is dead. Delete it;
  never "fix" it with `#[allow]`.

## Running the lints

```sh
CARGO_BUILD_WARNINGS=deny cargo clippy --workspace --all-targets --all-features --locked
CARGO_BUILD_WARNINGS=deny cargo clippy --workspace --all-targets --all-features --locked -m nested/Cargo.toml
CARGO_BUILD_WARNINGS=deny cargo doc --workspace --no-deps --locked   # rustdoc lints run only here
```

- `--all-targets` is required. Without it tests, examples and benches
  are never linted.
- Rustdoc lints do not run under `cargo clippy` or `cargo check`. If
  `build.warnings` turns out not to cover rustdoc units, use
  `RUSTDOCFLAGS=-Dwarnings` for that one job.
- Clippy runs as `RUSTC_WORKSPACE_WRAPPER`: dependencies are shared with
  `cargo check`, and workspace members compile again, cached separately.
  Use `cargo check` in the edit loop and clippy before a commit.
- During review, also run
  `cargo clippy --workspace --all-targets -- -W clippy::redundant_clone -W clippy::needless_collect`
  once and read what fires. Both are nursery and not in the block; clone
  spam is the defect they find.
- The `CARGO_BUILD_WARNINGS=deny` prefix is POSIX shell syntax. In
  PowerShell, set `$env:CARGO_BUILD_WARNINGS = 'deny'` first
  ([windows.md](windows.md)).

## Unchecked or untested

Label these as such wherever they are relied on (state on 2026-11-28):

- How clippy and pedantic behave on code inside `verus!`. Run clippy on
  a verified crate's first module before tightening anything.
- How a path for an unloaded crate is treated (the canary settles it).
- Whether `build.warnings` covers rustdoc units.
- Whether `--all-features` is safe: it is only while no two features are
  mutually exclusive. If a framework's platform features are exclusive,
  lint each feature set separately.
- Whether `cargo::unused_dependencies` gives false positives with
  `testing`-style features and `--all-features`. Zed sets it to `allow`
  for that reason ("Production-only dependencies appear unused in
  test-support builds") and uses cargo-shear instead. If the first
  clippy run shows such cases, set it to `allow` in the same commit with
  that reason, and move cargo-shear from occasional to CI.
- Of the paths above, the two `Encryption` methods were read at the
  matrix-sdk-0.20.0 tag and the `gpui::App` methods on docs.rs for
  gpui-pre 0.3.14. The tokio, futures, tracing, jiff and other
  matrix-sdk paths were not all read in source. The first clippy run
  warns on any that do not resolve.
- The `cfg_attr(..., expect(...))` pattern.
