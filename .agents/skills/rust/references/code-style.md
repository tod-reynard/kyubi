# Code style: rustfmt, clippy, lint levels, unsafe

Everything here is **proposed**: the conventions to put in the first
`rustfmt.toml`, `clippy.toml` and `[workspace.lints]` (TODO.md,
*Workspace*). Once those files exist they are the authority, and this
file describes why they say what they say. Every config block is an
unchecked sketch: no part of it has been run, because no workspace
exists yet.

## Contents

- [Formatting](#formatting)
- [Lint levels](#lint-levels)
- [clippy.toml](#clippytoml)
- [Suppressing a lint](#suppressing-a-lint)
- [The unsafe policy](#the-unsafe-policy)
- [Idioms](#idioms)
- [Naming](#naming)

## Formatting

rustfmt ships with the pinned toolchain (D1). Proposed `rustfmt.toml` at
the repository root, which `tor/` also picks up because rustfmt searches
parent directories:

```toml
# Unchecked sketch.
edition = "2024"
style_edition = "2024"
newline_style = "Unix"
use_field_init_shorthand = true
use_try_shorthand = true
```

Why each line:

- `edition` and `style_edition`: `cargo fmt` passes the crate's edition,
  but an editor or agent that runs `rustfmt file.rs` directly gets
  rustfmt's default, 2015. `style_edition = "2024"` is a stable value
  ([Configurations.md](https://github.com/rust-lang/rustfmt/blob/main/Configurations.md),
  read on `main` on 2026-11-28).
- `newline_style = "Unix"`: the default, `Auto`, keeps whatever a file
  already has, so a file that arrived with CRLF stays CRLF. The tree
  pins LF in `.gitattributes`.
- Leave out `imports_granularity`, `group_imports`, `wrap_comments` and
  `format_code_in_doc_comments`. They are unstable on 2026-11-28, and a
  stable rustfmt ignores them with a warning, so the file would claim a
  style the tool does not enforce.

Which edition each crate uses is **open**. matrix-sdk 0.20, gpui-pre
0.3.14, gpui-component 0.11 and arti-client 0.48 are edition 2024;
`vstd` is edition 2021 (crates.io API, 2026-11-28). Whether a
`verify = true` crate may be edition 2024 has not been tested (see
open-questions.md). Until it has, `kyubi-core` and `kyubi-socks` follow
the `verus` skill.

In verified crates the formatter is `cargo verus fmt`, which runs
verusfmt inside `verus!{}` and rustfmt outside it
([research/verus.md](../../../../docs/research/verus.md)). Plain
`cargo fmt` leaves the inside of a `verus!{}` block alone.

## Lint levels

Root `Cargo.toml`, inherited by every member with
`[lints] workspace = true`. `tor/Cargo.toml` carries its own copy,
because workspace lints do not cross workspaces.

```toml
# Unchecked sketch.
[workspace.lints.rust]
unsafe_code = "deny"            # see "The unsafe policy"; never "forbid" here
unsafe_op_in_unsafe_fn = "deny" # warn-by-default in edition 2024
unreachable_pub = "warn"
# Required by the verified crates, which inherit this table (verus skill,
# references/project-layout.md).
unexpected_cfgs = { level = "warn", check-cfg = ['cfg(verus_only)'] }

[workspace.lints.clippy]
# Group baselines first, at a lower priority, so single lints can override.
all = { level = "warn", priority = -1 }
pedantic = { level = "warn", priority = -1 }
# Restriction lints kyubi wants. Each one exists in the stable lint list
# (checked 2026-11-28).
allow_attributes_without_reason = "deny"
allow_attributes = "warn"
undocumented_unsafe_blocks = "deny"
multiple_unsafe_ops_per_block = "deny"
unwrap_used = "warn"
dbg_macro = "deny"
print_stdout = "deny"
print_stderr = "deny"
todo = "warn"
unimplemented = "warn"
mem_forget = "deny"
# Async hazards, already warn-by-default in clippy; deny them.
await_holding_lock = "deny"
await_holding_refcell_ref = "deny"
let_underscore_future = "deny"
large_futures = "warn"
# Pedantic lints that cost more than they return here. (module_name_repetitions
# is in the restriction group as of 2026-11-28, so it needs no entry.)
missing_errors_doc = "allow"
must_use_candidate = "allow"
```

The verified crates (`kyubi-core`, `kyubi-socks`) inherit this table
too, because a member cannot mix `workspace = true` with its own lint
keys. Two consequences: the table carries no lint that would demand what
Verus code may not have (`missing_debug_implementations` is left out
because `Debug` derives are banned inside `verus!` until Q13), and
nobody has yet run clippy over a `verify = true` crate with it (see
open-questions.md). Check both workspaces' clippy output on the first
verified module before tightening anything.

`expect_used` is left at clippy's default (allowed) on purpose:
`expect("invariant: ...")` is the sanctioned form for a true invariant
([error-handling.md](error-handling.md#panics-unwrap-and-expect)), and
`unwrap_used` catches the unexplained form.

The `priority` field is documented in the Cargo manifest reference
([lints section](https://doc.rust-lang.org/cargo/reference/manifest.html#the-lints-section)):
lower numbers are applied first and overridden by higher ones. Without
`priority = -1` on the groups, the order of keys in the TOML decides,
which nobody reads.

CI runs clippy with warnings denied (`-D warnings`), so `warn` here
means "fails CI, but does not stop a local build while you work".

`print_stdout` and `print_stderr` are denied because kyubi's diagnostics
go through `tracing` and its redactor. The one sanctioned writer to
stdout is `kyubi-tor`'s bootstrap reporter, which the GUI parses
([privacy-and-security.md](../../../../docs/privacy-and-security.md#the-kyubi-tor-helper));
it carries an `#[expect(clippy::print_stdout, reason = "...")]` on that
one function.

## clippy.toml

One file at the repository root. Clippy looks for `clippy.toml` starting
in `CLIPPY_CONF_DIR`, else the crate's manifest directory, and walks up
to the first one it finds
([Clippy configuration](https://doc.rust-lang.org/stable/clippy/configuration.html)).
It does not merge files, so a nearer `clippy.toml` replaces the root one
entirely. `tor/` therefore has none unless it copies the root file
whole.

The `disallowed-methods` list is designed in
[privacy-and-security.md](../../../../docs/privacy-and-security.md#the-one-http-client-constructor):
every reqwest and matrix-sdk client constructor, the reqwest builder
methods that clear proxies, raw sockets and local name resolution, and
GPUI's `with_http_client`/`set_http_client`. Copy that table; do not
write a shorter one from memory. Each entry takes `path`, `reason`, and
optionally `replacement` and `allow-invalid`
([lint configuration](https://doc.rust-lang.org/stable/clippy/lint_configuration.html#disallowed-methods)).

```toml
# Unchecked sketch: two of the entries.
disallowed-methods = [
  { path = "reqwest::Client::builder", reason = "only kyubi-net builds HTTP clients", replacement = "kyubi_net::make_http_client" },
  { path = "matrix_sdk::Client::builder", reason = "builds its own unproxied reqwest client; use kyubi_matrix::account::build_client" },
]
allow-unwrap-in-tests = true
allow-expect-in-tests = true
allow-dbg-in-tests = false
```

`allow-invalid` defaults to `false`, so an entry whose path does not
resolve is an error. How clippy treats a path into a crate that the
crate being linted does not depend on (most members do not depend on
reqwest) has not been tested (see open-questions.md). Settle it with the
first workspace, and add a canary: a test fixture outside `kyubi-net`
that calls `reqwest::Client::new()` and a CI step that asserts clippy
rejects it. A lint that silently matches nothing looks exactly like a
lint that passes.

## Suppressing a lint

- `#[expect(lint, reason = "...")]`, never `#[allow]`. `#[expect]` is
  stable since Rust 1.81 and warns when the lint stops firing, so stale
  suppressions surface on their own. `allow_attributes_without_reason`
  makes the reason mandatory.
- Suppress on the smallest item that needs it, never at crate level,
  except `#![forbid(unsafe_code)]` itself.
- A reason states the fact that makes the lint wrong here, not "needed"
  or "false positive".

## The unsafe policy

**Proposed.** Unsafe code is forbidden by default, with a short,
reasoned exception list.

The mechanism has to work around two rules:

1. `forbid` cannot be lowered by an inner `allow` or `expect`.
2. A member that writes `[lints] workspace = true` cannot add or
   override a lint in its own manifest; mixing the two is a hard error
   ([cargo#13157](https://github.com/rust-lang/cargo/issues/13157), open
   on 2026-11-28).

So the workspace sets `unsafe_code = "deny"`, and every crate root not
on the exception list adds:

```rust
#![forbid(unsafe_code)]
```

A crate on the list keeps `deny`, and each unsafe item or block carries
`#[expect(unsafe_code, reason = "...")]`, a `// SAFETY:` comment stating
the invariant the caller upholds, and lives in one module named for what
it wraps (`platform::windows`, `platform::linux`).

| Crate | Unsafe allowed for | Source of the need |
|---|---|---|
| `kyubi` | `WerAddExcludedApplication` on Windows; `prctl(PR_SET_DUMPABLE, 0)` on Linux; setting and checking the owner-only ACL on its directories on Windows | [privacy-and-security.md, crash dumps](../../../../docs/privacy-and-security.md#crash-dumps); [file permissions](../../../../docs/privacy-and-security.md#file-permissions) |
| `kyubi-tor` | `prctl(PR_SET_DUMPABLE, 0)` on Linux | crash dumps, as above |
| `kyubi-ui` | `SetWindowDisplayAffinity` on Windows, if the screen-capture setting ships; the platform clipboard calls that mark secret copies (Windows registered formats, macOS pasteboard types, the Linux MIME hint), which bypass GPUI's clipboard | [screen capture](../../../../docs/privacy-and-security.md#screen-capture); [clipboard](../../../../docs/privacy-and-security.md#clipboard) |
| everything else, including `kyubi-core`, `kyubi-socks`, `kyubi-net`, `kyubi-matrix`, `kyubi-settings`, every feature module | nothing | `kyubi-core` has no unsafe code by design ([verification.md](../../../../docs/verification.md)) |

Unix permissions (`0700` directories, `0600` files) need no unsafe:
`std::os::unix::fs::PermissionsExt` and `DirBuilderExt` are safe APIs.
Which crate creates the directories, and so carries the Windows ACL
code, is not fixed by the crate map; the table assumes the `kyubi`
binary. Which binding crate wraps the Win32 calls (`windows` or
`windows-sys`) is not chosen (see open-questions.md).

The vendored `gpui_tokio` contained no `unsafe` at Zed `main` on
2026-11-28; it can forbid it too.

Adding a row to this table is a design change: it goes in the commit
with the reason, and the reviewer checks it against
`references/security.md`.

Two open edges:

- `inventory::submit!` (D10 and `kyubi-settings-macros` use `inventory`)
  expands an `unsafe` block, an `unsafe extern "C" fn` and
  `link_section` statics into the calling crate (inventory 0.3.25
  source, read 2026-11-28). Rust 1.98 made `unsafe_code` fire
  consistently for unsafe attributes. Whether a crate that calls
  `submit!` compiles under `#![forbid(unsafe_code)]` on 1.100.0 is
  untested (see open-questions.md). Test it with the first feature
  module before relying on the forbid.
- In edition 2024, `std::env::set_var` and `std::env::remove_var` are
  `unsafe`
  ([edition guide](https://doc.rust-lang.org/edition-guide/rust-2024/newly-unsafe-functions.html)).
  Do not set environment variables at runtime. Pass configuration as
  values, and set a child process's environment through `Command::env`.

## Idioms

Defaults for new code, current on Rust 1.100.0:

- `std::sync::LazyLock` and `OnceLock` (stable since 1.80 and 1.70)
  instead of `lazy_static` or `once_cell`.
- `let ... else` for early returns, instead of a `match` with one arm.
- `impl Trait` in argument position for one-off generics; named generics
  when the caller needs to name the type.
- Newtypes for every identifier that must not be confused with another:
  `AcctId`, not `String`. The glossary's `acct-id` is a type, not a
  format convention.
- Construct privileged values only through one function. The `kyubi-net`
  client newtype that only `kyubi-net` can build, and the key-share
  capability token from the verified policy, are the pattern
  ([research/verus.md](../../../../docs/research/verus.md#10-candidate-components-ranked-by-value-per-effort)).
- No `pub` in a binary crate or a module that is not part of a crate's
  API; `unreachable_pub` reports it.

## Naming

- Crate names are hyphenated (`kyubi-core`); the Rust path is
  underscored (`kyubi_core`). Both are lowercase everywhere, including
  prose in code font (AGENTS.md).
- Types and functions use the glossary's words: `Panel`, not `Pane`;
  `Scope`, not `Level`; `Account`, not `Session`, for a local account.
- GPUI actions are `namespace::Name` (glossary, *action*).
