# Security in code

Rules for security-relevant code an agent writes and reviews. A
project's threat model and security design win where they exist; read
them first, and treat this file as the mechanics. Code sketches are
unchecked; facts were checked on 2026-11-28 unless labelled otherwise.

## Contents

- [Security review procedure](#security-review-procedure)
- [The unsafe policy](#the-unsafe-policy)
- [Secrets](#secrets)
- [A network boundary](#a-network-boundary)
- [Untrusted input](#untrusted-input)
- [Build scripts and proc macros](#build-scripts-and-proc-macros)
- [Supply chain](#supply-chain)
- [Identifiers and timing](#identifiers-and-timing)

## Security review procedure

Run on any diff in network, credential, keyring, logging, subprocess or
build-script code, or any `unsafe`:

- [ ] Clippy with `CARGO_BUILD_WARNINGS=deny`, so `disallowed-methods`
      and `disallowed-types` ran. The diff adds no
      `#[expect(clippy::disallowed_methods)]` beyond the sanctioned
      sites ([lints.md](lints.md#clippytoml)).
- [ ] `cargo deny check` in each workspace touched.
- [ ] `cargo tree -i reqwest` and `cargo tree -e features -i reqwest`:
      one reqwest, and no `system-proxy`, `native-tls`, `cookies` or
      `hickory-dns` the project did not choose.
- [ ] Every new string that reaches a log, panic, error, file name or
      keyring entry carries no sensitive identifier, token or message
      body.
- [ ] Every new failure path on a connection that must be proxied fails,
      and nothing retries over another route.
- [ ] Every new decision (a permission, a gate, a choice of identity) is
      the core's answer, not a check in shell code, if the project has a
      core.
- [ ] Every new host, socket, or piece of outgoing content or metadata
      went through the project's egress review, if it has one.
- [ ] The project's own security checklist, for the items the diff
      touches.

## The unsafe policy

Unsafe code is denied everywhere, forbidden where nothing can need it,
and allowed only in a short list of platform calls the project owns.

The mechanism works around two rules: `forbid` cannot be lowered by an
inner `#[allow]` or `#[expect]`, and a member that inherits workspace
lints cannot override them in its manifest ([lints.md](lints.md)). So:

1. `[workspace.lints.rust] unsafe_code = "deny"`.
2. `#![forbid(unsafe_code)]` at the root of every crate with no platform
   call and no `inventory` registration, and of any verified core. A
   vendored crate with no `unsafe` but an empty `[lints]` table needs
   its own `#![forbid(unsafe_code)]`, listed as a local change in its
   README.
3. A crate on the exception list keeps `deny`. Each unsafe block or item
   carries `#[expect(unsafe_code, reason = "...")]` and a `// SAFETY:`
   comment naming the invariant and why it holds here, performs one
   unsafe operation (`multiple_unsafe_ops_per_block`), and lives in one
   module named for what it wraps (`platform::windows`). Every
   `unsafe fn` has a `# Safety` doc section.

Keep the exception list (crate, the calls it may make, the reason) in
the project's security design; adding a row is a design change that goes
in the commit with its reason. Typical rows for a desktop application:
`WerAddExcludedApplication` and owner-only ACLs on Windows,
`prctl(PR_SET_DUMPABLE, 0)` on Linux, `SetWindowDisplayAffinity` and
clipboard-format calls in the UI crate
([windows.md](windows.md#platform-calls)). Unix permissions need no
unsafe (`PermissionsExt`, `DirBuilderExt`). Before choosing a Win32
binding crate (`windows` or `windows-sys`), check which the graph
already has: on 2026-11-28 gpui-pre 0.3.14 depended on `windows` ^0.62
and tokio 1.54.1 on `windows-sys` ^0.61 (crates.io API). Match those
majors, and remember that a feature added to `windows` unifies with
every other user's.

**Macro-generated registration.** `inventory::submit!` expands an
`unsafe extern "C" fn`, an `unsafe` block and `link_section` statics
into the calling crate (inventory 0.3.25 `src/lib.rs`, read 2026-11-28),
and so does any derive macro that registers through it. Whether such a
crate compiles under `#![forbid(unsafe_code)]` on 1.100.0 was
**untested**. The expectation is that it does: the `UNSAFE_CODE` lint is
declared without `report_in_external_macro`, rustc's `lint_level` drops
a lint whose span lies in an external macro's expansion, and the
expansion carries no `#[allow(unsafe_code)]` that `forbid` would reject
(inferred from the rustc 1.100.0 source and inventory's). So a
registering crate starts at `deny`. Check it with the first such crate:
add `#![forbid(unsafe_code)]` at its root and `cargo check`. If it
builds, keep the forbid. If not, remove it and write at the crate root
why the crate stays at `deny`; its own code is still denied unsafe.
Record the answer where the project tracks open questions.

In edition 2024, `std::env::set_var` and `remove_var` are `unsafe`:
disallow them, pass configuration explicitly, and set a child's
environment with `Command::env`.

Reviewing an unsafe block:

- [ ] The crate is on the list; otherwise the diff is a design change
      and says so.
- [ ] The FFI declaration matches the platform's documented signature,
      from the binding crate's locked source or the platform docs.
- [ ] Handles passed to the OS are valid for the call's duration.
- [ ] Miri covers it where Miri can (no FFI): [testing.md](testing.md).

## Secrets

Secrets include store and encryption keys, serialized sessions with
access and refresh tokens, proxy credentials, recovery keys and
passphrases, typed passwords, and any per-run key a redactor uses.

- Hold them in `secrecy::SecretString` or `SecretBox<T>` (0.10.3), or
  `zeroize::Zeroizing<T>` (1.9.2). Own types holding secrets derive
  `Zeroize` and `ZeroizeOnDrop`.
- Read a secret only through `ExposeSecret::expose_secret`, at the call
  that needs it, and never store the exposed reference.
- Never `#[derive(Debug)]` on a type holding a secret. secrecy prints
  `SecretBox<T>([REDACTED])`; write your own `Debug` the same way:

```rust
// Unchecked sketch.
#[derive(zeroize::Zeroize, zeroize::ZeroizeOnDrop)]
pub struct SocksCredentials {
    user: String,
    pass: String,
}

impl std::fmt::Debug for SocksCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SocksCredentials([REDACTED])")
    }
}
```

- Secrets live only in the OS keyring or an encrypted store: never in a
  settings file, a log, a command-line argument, an environment
  variable, a fixture or a panic message. A helper process receives them
  over its stdin.
- Keyring entries are named by an internal ID, never by a user
  identifier. On Windows, Credential Manager entries use `Local`
  persistence and stay at or under 2,560 bytes.
- Zeroizing is hygiene, not a guarantee: reqwest header values, serde
  buffers, a library's own copies and UI text buffers are not zeroized,
  and memory can reach swap. Claim no more in comments or UI text.

## A network boundary

A project that routes traffic through a proxy or Tor, or that must not
fingerprint itself, needs one place that builds HTTP clients and nothing
else that does.

- Enforce it with `disallowed-methods` and `disallowed-types` in
  `clippy.toml` ([lints.md](lints.md#clippytoml)): every reqwest and
  matrix-sdk client constructor, reqwest's `Default` impls through the
  type entries, the builder methods that clear proxies, raw TCP and UDP
  sockets, local name resolution, and for GPUI `with_http_client`,
  `set_http_client`, `open_url` and `open_with_system`. Extending the
  list is welcome; shortening it is a design change.
- **Every client gets exactly one explicit route**: one `Proxy::all` to
  the SOCKS endpoint or to a URL the user entered, or `.no_proxy()`.
  reqwest's default matcher otherwise reads `HTTP_PROXY`, `HTTPS_PROXY`
  and `ALL_PROXY`, and its `system-proxy` feature reads the OS settings;
  ban that feature in `deny.toml`. An environment variable may pre-fill
  a form, never silently change a running connection's route.
- For Tor, the proxy URL is `socks5h://` (the proxy resolves names),
  never `socks5://` (local DNS leaks the destination), and the proxy
  host is an IP address, not `localhost`.
- Set timeouts on the reqwest builder. Set `referer(false)`. Leave TLS
  settings (versions, ciphers, post-quantum groups) at the library's
  defaults unless the project decides otherwise: every change makes the
  ClientHello differ from other users of the same library.
- `matrix_sdk::ClientBuilder::http_client(..)` makes matrix-sdk ignore
  its own proxy, user-agent, certificate and timeout settings, so all of
  them live on the reqwest builder. To blend in with other matrix-sdk
  clients, set the user agent to matrix-sdk's own default
  (`matrix-rust-sdk` in 0.20.0, `http_client/native.rs`) and pin it with
  a test against the literal in the locked source.
- Media reaches GPUI as bytes, never as a URL (an `img("https://...")`
  fetches through GPUI's client). Never hand untrusted HTML to a
  renderer that can emit remote image fetches.
- Opening the system browser leaves the app's proxy. Only a link opener
  that asks the project's policy may call `open_url`
  ([lints.md](lints.md#where-an-entry-is-allowed)).

## Untrusted input

Everything from a server, a file the user did not write, or a pasted
link is untrusted.

- Parse into typed values at the boundary (a protocol library's types,
  the project's own parsers) and carry the typed value inward.
- No byte-index slicing of untrusted text (`string_slice`); use
  `str::get`, `split_once`, `floor_char_boundary`.
- `checked_*` arithmetic on server-supplied numbers, returning an error.
- Bound every parser's resources: serde-saphyr's `Budget`, a size cap
  before reading a JSON or TOML file.
- JSON Schema validation never resolves remote or file `$ref`s.
- Untrusted HTML goes through a sanitizer into the project's own model,
  which is fuzzed and property-tested.
- No paths built from untrusted data: file and directory names come from
  internal IDs and fixed names.

## Build scripts and proc macros

Both run arbitrary code on the developer's machine at build time.

- **No network access in a build script,** the project's own or a
  dependency's that it controls through features. No reads outside the
  crate directory and `OUT_DIR`, and no environment-dependent output
  except through `cargo:rerun-if-env-changed`. Prefer no build script at
  all.
- The project's own proc macros are deterministic, do no I/O, depend
  only on their input tokens, and report errors with
  `syn::Error::into_compile_error`, never a panic.
- A new dependency with a build script gets its `build.rs` read in the
  source before it is added. Common native builds: `aws-lc-sys`,
  `libsqlite3-sys`. cargo-deny's `bans.build` can list the crates
  allowed to run build scripts.

## Supply chain

- `cargo deny check` in CI for every workspace. An advisory ignore needs
  a reason and an expiry ([dependencies.md](dependencies.md#denytoml)).
- A `Cargo.lock` diff that adds crates is reviewed crate by crate: what
  pulled it in (`cargo tree -i`), licence, build script, advisories.
- The publish-age cooldown (`registry.global-min-publish-age`,
  [tooling.md](tooling.md#cargo-changes-agents-miss)) keeps hours-old
  releases out of the lockfile. It exempts only what is already locked,
  so a first resolve and each bump of a weekly-published crate waive it
  on that one command.
- A crate republished often by one crates.io account without trusted
  publishing (in 2026-11, `gpui-pre`) is checked before a public
  release, with cargo-vet 0.10.3 or by hand against its upstream, or
  replaced by a pinned upstream revision.
- Tools in CI are installed at exact versions, preferably as signed
  release binaries.

## Identifiers and timing

- Keep sensitive identifiers out of logs, errors, panics, file names,
  keyring names, and fixtures drawn from real accounts.
  [logging.md](logging.md) covers logs.
- In an application with several identities on one machine, actions that
  fire for all of them in the same instant can be linked by colluding
  servers, even over separate Tor circuits
  ([async.md](async.md#timing-and-fan-out)).
- The OS time zone is identifying: only a display formatter should read
  it (the jiff entries in [lints.md](lints.md#clippytoml)).
