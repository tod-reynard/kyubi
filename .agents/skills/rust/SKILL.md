---
name: rust
description: >-
  Write, review and configure Rust in kyubi, the Rust + GPUI + Verus Matrix
  client. Use when writing or editing any .rs file, Cargo.toml,
  rust-toolchain.toml, clippy.toml, rustfmt.toml or deny.toml; reviewing a
  Rust diff; adding or upgrading a crate; handling errors, async code, the
  tokio runtime or the gpui_tokio bridge; writing unit, property, snapshot,
  GPUI view, mock-homeserver or fuzz tests; adding tracing logs or panic
  messages; handling secrets or unsafe code; looking up a crate's API or
  version; or building on Windows (MSVC, link.exe, CRLF). Holds the default
  stack for late 2026 and the gotchas that break kyubi's privacy and
  verification rules. Not for Verus proofs, GPUI view design or matrix-sdk
  behaviour in depth: the verus, gpui and matrix-sdk skills cover those.
---

# Rust in kyubi

This skill is a router. You know Rust. What it prevents is code that is
correct Rust and wrong for kyubi: a second HTTP client, an identifier in
a log line, a tokio future awaited on GPUI's executor, a tool version
recalled from training data. The depth is in `references/`; load only
what the task needs.

## First move: read the project's conventions

Read, in this order, whatever exists:

1. [AGENTS.md](../../../AGENTS.md) and
   [docs/architecture.md](../../../docs/architecture.md) (requirements
   R1-R7, crate map, glossary, decision records). Use the glossary's
   terms.
2. The root `Cargo.toml` (`[workspace.lints]`,
   `[workspace.dependencies]`), `rust-toolchain.toml`, `clippy.toml`,
   `rustfmt.toml`, `deny.toml`, and `tor/Cargo.toml`, the second
   workspace's manifest (D5).
   [docs/dependencies.md](../../../docs/dependencies.md) records every
   planned crate, version and feature.
3. The design document for the area you touch, named in the requirements
   table, and the matching entries in
   [open-questions.md](../../../docs/open-questions.md) and `TODO.md`.

**On 2026-11-28 the repository is design-only.** None of the files in
step 2 exist, and no `cargo` or `just` command in this skill runs yet.
Where this skill gives a lint level, a config file or a command, it is
the convention to establish with the first code (TODO.md, *Workspace*),
marked *proposed* unless a D-record decides it. Once the files exist
they win over this skill; where they disagree, fix whichever is wrong in
the same commit, as AGENTS.md says. A rule backed by a D-record or by
architecture.md's boundaries (D1, D3, D7, D14, D15, the one network
constructor, the pure verified core) is not a convention: code that
breaks it is a defect wherever it appears.

## The default stack

Versions from the crates.io API on 2026-11-28. Never pin from this
table; pin from what `cargo` resolves and record it in
[docs/dependencies.md](../../../docs/dependencies.md).

| Job | Tool | Status | Instead of |
|---|---|---|---|
| Toolchain | Rust 1.100.0 in `rust-toolchain.toml`, components rustfmt and clippy | decided (D1) | the machine's default 1.90 |
| Editor support | rust-analyzer component of the same toolchain | proposed | a separately installed server on another toolchain |
| Formatting | rustfmt; `cargo verus fmt` (verusfmt 0.7.4) in verified crates | proposed | |
| Linting | clippy with `[workspace.lints]` and `clippy.toml` | proposed | per-crate `#![deny]` piles |
| Lint suppression | `#[expect(lint, reason = "...")]` | proposed | bare `#[allow]` |
| Test runner | cargo-nextest 0.9.152, plus `cargo test --doc`; plain `cargo test` stays sufficient and nothing may depend on nextest | proposed | |
| Property tests | proptest 1.12.0 | proposed | hand-rolled random loops |
| Snapshot tests | insta 1.49.0 with cargo-insta | proposed | golden files compared by hand |
| Mock homeserver | matrix-sdk's `testing` feature: `MatrixMockServer` on wiremock 0.6.5 | proposed | a hand-rolled wiremock setup |
| Fuzzing | cargo-fuzz 0.13.2 with libfuzzer-sys 0.4.13 (nightly) | proposed | |
| Supply chain | cargo-deny 0.22.2 (licences, bans, sources, advisories); cargo-vet 0.10.3 before a public release (D2, Q4) | proposed | cargo-audit 0.23.0, which reads the same RustSec database |
| Errors | thiserror 2.0.21 in library crates; anyhow 1.0.105 only in the `kyubi` and `kyubi-tor` binaries' startup code | proposed | `Box<dyn Error>`, `String` errors |
| Logging | tracing 0.1.44, tracing-subscriber 0.3.23, through `kyubi-core`'s redactor | proposed (redactor: proposed, to be proved) | `log`, `println!` |
| Async | tokio 1.54.1, one runtime owned by `kyubi`; vendored `gpui_tokio`; `eyeball-im` 0.9.1 `VectorDiff` streams | decided (architecture, runtimes) | `gpui_tokio::init`'s own runtime |
| Serialization, schema | serde 1.0.229; schemars 1.2.3 | decided for settings (D9) | |
| Secrets | zeroize 1.9.2, secrecy 0.10.3 | proposed | plain `String` |
| Lazy statics | `std::sync::LazyLock`, `OnceLock` (std since 1.80 and 1.70) | proposed | lazy_static, once_cell |

## Route by task

| Read | When the task is |
|---|---|
| [references/code-style.md](references/code-style.md) | Formatting, lint levels, `[workspace.lints]`, `clippy.toml`, `#[expect]`, the unsafe policy, naming |
| [references/error-handling.md](references/error-handling.md) | Defining error types, `?` and conversions, panics, `unwrap`/`expect`, error text that reaches logs or the UI |
| [references/async-and-gpui.md](references/async-and-gpui.md) | Anything `async`, the tokio runtime, `gpui_tokio`, `cx.spawn`, account actors, channels, `VectorDiff` streams, blocking calls, cancellation |
| [references/testing.md](references/testing.md) | Writing tests of any kind: unit, proptest, insta, `#[gpui::test]`, `#[tokio::test]` against a mock homeserver, cargo-fuzz targets |
| [references/dependencies.md](references/dependencies.md) | Adding, upgrading or removing a crate; features; pins; `cargo tree`; `deny.toml`; vendoring |
| [references/security.md](references/security.md) | Secrets, `disallowed-methods`, build scripts, unsafe review, supply-chain checks, anything on a Tor or network path |
| [references/logging.md](references/logging.md) | Adding or reviewing `tracing` spans and events, log levels, subscriber setup, panic messages |
| [references/documentation.md](references/documentation.md) | Doc comments (including setting descriptions via schemars), looking up an API or version, verifying an API exists |
| [references/code-review.md](references/code-review.md) | Reviewing a diff or auditing code; reporting findings |
| [references/windows.md](references/windows.md) | Building or running anything on Windows; shell quirks; paths; line endings |

Cross-cutting tasks load several:

- Reviewing: `code-review.md` first, then `security.md`, then the topic
  file for what the diff touches.
- A new crate in the workspace: `dependencies.md`, `code-style.md`,
  `testing.md`, `logging.md`, in that order.
- Anything in `kyubi-matrix` or `kyubi-net`: `async-and-gpui.md` and
  `security.md` together.

## Gotchas that apply on every task

1. **The toolchain is 1.100.0, and nothing else builds kyubi** (D1). The
   machine's default rustc was 1.90.0 on 2026-11-28, and matrix-sdk 0.20
   declares `rust-version = 1.96`. `cargo +x`, `RUSTUP_TOOLCHAIN` and a
   directory override all beat `rust-toolchain.toml`
   ([rustup overrides](https://rust-lang.github.io/rustup/overrides.html)),
   so run `rustup show` in the repository when a build behaves oddly. A
   `cargo install` run outside the repository uses the default
   toolchain, and cargo-deny 0.22.2 needs 1.95: install tools from
   inside it, as `cargo install --locked <tool>@<version>`. Installing
   toolchains waits on the user (Q3).
2. **There are two workspaces**: the root and `tor/` (D5). Each needs
   its own `cargo` invocation, `Cargo.lock` and `[workspace.lints]`; one
   `rust-toolchain.toml` and one `deny.toml` at the root serve both.
   Clippy reads the *nearest* `clippy.toml` and does not merge, so a
   `tor/clippy.toml` would replace the root one entirely.
3. **Only `kyubi-net` builds a `reqwest::Client`, and only
   `kyubi_matrix::account::build_client` builds a `matrix_sdk::Client`**
   (architecture boundary 3). Clippy `disallowed-methods` enforces it;
   exactly those two functions carry
   `#[expect(clippy::disallowed_methods, reason)]`. Never add a third.
   `matrix_sdk::Client::builder()` without `.http_client(..)` silently
   builds its own unproxied client.
4. **`ClientBuilder::http_client(..)` makes matrix-sdk ignore its own
   `proxy`, `user_agent` and certificate settings, and its
   `HttpSettings` timeouts.** Set all of them on the reqwest builder.
   Whether per-request `RequestConfig` timeouts still apply is untested.
   A `direct` client calls `.no_proxy()`, or `HTTP_PROXY`/`ALL_PROXY`
   from the environment routes it.
5. **Never `.await` a tokio-only future inside a GPUI `cx.spawn`.**
   GPUI's executor is not tokio. Futures that use tokio's I/O or timers
   (reqwest, tokio I/O, matrix-sdk internals) panic with
   `there is no reactor running, must be called from the context of a Tokio 1.x runtime`.
   Wrap every such future, and every matrix-sdk call, in
   `gpui_tokio::Tokio::spawn(cx, fut)`. A dropped GPUI `Task` cancels
   its work, and `Tokio::spawn` aborts the tokio task with it.
6. **Never pass a URL string to GPUI's `img()`.** It fetches through
   `App`'s HTTP client, which stays `NullHttpClient`. Never call
   `Application::with_http_client` or `App::set_http_client`. Images
   reach GPUI as `ImageSource::Image` or `ImageSource::Render` built
   from bytes the account's own client fetched.
7. **No identifiers where they do not belong** (D7). MXIDs, room IDs,
   aliases, event IDs, homeserver names, tokens and message bodies never
   appear in log lines, panic messages, file or directory names, keyring
   entry names or test fixture names. Accounts are named by `acct-id`.
   `#[tracing::instrument]` records every argument with `Debug` unless
   told otherwise: always write `skip_all` and add fields by hand.
   matrix-sdk's own spans carry `room_id` fields, so the redactor must
   see every event, not only kyubi's.
8. **Code that decides goes in `kyubi-core`, inside `verus!`** (D15):
   focus targets, layout edits, resolved settings, gates, key-share
   permissions, which account may send a receipt, startup delays from a
   supplied seed. Shell crates keep only I/O, async, library calls,
   rendering, parsing and type conversion. A convenient helper in a
   shell crate that decides is a defect. The core depends on `vstd`
   only: no I/O, async, serde, tokio, GPUI or matrix-sdk, and no
   `Debug`, `Display` or serde derives inside `verus!` until Q13 is
   answered. Its tests live in the consuming shell crates
   ([verification.md](../../../docs/verification.md)). The orphan rule
   stops a shell crate from implementing `Display` for a core type; map
   core results into the shell's own types instead. Proofs and specs:
   the `verus` skill.
9. **`forbid` cannot be relaxed, and workspace lints cannot be
   overridden per crate.** `[lints] workspace = true` mixed with
   crate-level lint keys is a hard error
   ([cargo#13157](https://github.com/rust-lang/cargo/issues/13157), open
   on 2026-11-28), and `forbid(unsafe_code)` rejects any inner `allow`
   or `expect`. Hence the proposed split in `references/code-style.md`:
   the workspace denies `unsafe_code`, and each crate off the exception
   list forbids it at its root. In edition 2024 `std::env::set_var` and
   `remove_var` are `unsafe`: pass configuration explicitly instead of
   mutating the environment.
10. **Cargo features unify across the workspace.** One crate enabling
    reqwest's `system-proxy`, `cookies` or `hickory-dns`, or
    jsonschema's default `resolve-http` and `resolve-file`, turns it on
    for every crate in the graph. Check with
    `cargo tree -e features -i <crate>` before adding a feature, and
    keep `default-features = false` where research says so.
11. **No GPL or AGPL code** (D3). Zed's `workspace`, `ui`, `theme`,
    `settings`, `keymap_file`, `editor` and `markdown`, and the Matrix
    clients theGrid, Huddle and Rivet, are read for design only.
    Apache-2.0 Zed crates such as `gpui` and `gpui_tokio` may be
    vendored with their notices.
12. **Windows shells lie about tools and bytes.** In Git Bash,
    `/usr/bin/link` (coreutils) shadows MSVC's `link.exe`; on 2026-11-28
    a build without the MSVC Build Tools reached it and failed at the
    link step. The tree pins LF (`* text=auto eol=lf`); PowerShell's
    `Set-Content` writes CRLF on Windows. Write repository files with a
    file tool or as bytes. matrix-sdk's default `rustls-aws-lc-rs` needs
    NASM on x86_64-msvc, or `AWS_LC_SYS_PREBUILT_NASM=1`. Details:
    `references/windows.md`.
13. **Two test tools are not what they look like.** cargo-fuzz needs
    nightly (`cargo +nightly fuzz ...`), which the pinned toolchain is
    not; nextest does not run doctests, so `cargo test --doc` runs
    beside it. matrix-sdk's `MockClientBuilder` calls
    `Client::builder()` without `.http_client(..)`, so a test through it
    does not exercise `kyubi-net`; keep the `testing` feature in
    `[dev-dependencies]` only.
14. **The environment is the referee, never recall.** Versions,
    features, API names and signatures come from the locked source under
    `$CARGO_HOME/registry/src/`, docs.rs at the locked version,
    `cargo tree`, and `https://crates.io/api/v1/crates/<name>`. GPUI
    ships weekly, matrix-sdk breaks every two to three months, and
    GPUI's own docs describe a `#[gpui::action]` attribute that does not
    exist. This is the gotcha that generates the others;
    `references/documentation.md` has the lookups.

## Writing versus reviewing

Writing: route by the table, load the topic files, match the workspace
configuration, and leave the toolchain green before calling the work
done. Once the workspace exists that means, for each workspace touched,
`cargo fmt --all --check` (`cargo verus fmt --check` in verified
crates), `cargo clippy --workspace --all-targets` with warnings denied,
`cargo nextest run --workspace` plus `cargo test --doc --workspace`, and
`cargo deny check`, through `just check` once its recipes exist. Code
with a network call, a cache, a fallback or a subprocess gets a
diagnostic channel (`references/logging.md`); say why if it does not.

Reviewing: run the machines first, then spend attention on correctness,
silent failures, identifier leaks and the network boundary. Report each
finding as severity, symptom, cause, consequence and fix.
`references/code-review.md` leads with the defects agent-written Rust
shows in this codebase.
