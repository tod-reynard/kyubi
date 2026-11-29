# Security in code

The threat model, the Tor design and the at-rest design live in
[privacy-and-security.md](../../../../docs/privacy-and-security.md).
This file turns them into rules for code an agent writes and reviews.
Where the two disagree, the design document wins. Status words follow
AGENTS.md; code sketches are unchecked.

## Contents

- [Security review procedure](#security-review-procedure)
- [The unsafe policy](#the-unsafe-policy)
- [Secrets](#secrets)
- [The network boundary](#the-network-boundary)
- [Untrusted input](#untrusted-input)
- [Build scripts and proc macros](#build-scripts-and-proc-macros)
- [Supply chain](#supply-chain)
- [Identifiers and timing](#identifiers-and-timing)

## Security review procedure

Run on any diff in `kyubi-net`, `kyubi-matrix`, `kyubi-tor`, the account
registry, keyring code, the log setup, a build script, or any `unsafe`:

- [ ] Clippy with `CARGO_BUILD_WARNINGS=deny`, so `disallowed-methods`
      and `disallowed-types` ran. The diff adds no
      `#[expect(clippy::disallowed_methods)]` beyond the sanctioned
      sites ([lints.md](lints.md#clippytoml)).
- [ ] `cargo deny check` in each workspace touched.
- [ ] `cargo tree -i reqwest` and `cargo tree -e features -i reqwest`:
      one reqwest, no `system-proxy`, `native-tls`, `cookies` or
      `hickory-dns`.
- [ ] Every new string that reaches a log, panic, error, file name or
      keyring entry carries no identifier, token or message body
      (AGENTS.md; D23 for local names).
- [ ] Every new failure path on a Tor account fails, and nothing retries
      over another route (D6).
- [ ] Every new decision (a permission, a gate, a choice of account) is
      the core's answer, not a check in shell code (D15).
- [ ] Every new host, socket, or piece of outgoing content or metadata
      passed the third-party egress review and has its row in the egress
      inventory, and its route is `kyubi-core`'s egress decision,
      carried out by `kyubi-net` (D16,
      [privacy-and-security.md](../../../../docs/privacy-and-security.md#third-party-egress-review)).
- [ ] Walk the
      [pitfalls checklist](../../../../docs/privacy-and-security.md#pitfalls-checklist)
      for the items the diff touches.

## The unsafe policy

**Proposed.** Unsafe code is denied everywhere, forbidden where nothing
can need it, and allowed only in a short list of platform calls.

The mechanism works around two rules: `forbid` cannot be lowered by an
inner `#[allow]` or `#[expect]`, and a member that inherits workspace
lints cannot override them in its manifest ([lints.md](lints.md)). So:

1. `[workspace.lints.rust] unsafe_code = "deny"`.
2. `#![forbid(unsafe_code)]` at the root of `kyubi-core` and
   `kyubi-socks` (never any unsafe, verification.md) and of every crate
   with no platform call and no `inventory` registration. The vendored
   `gpui_tokio` has no `unsafe` (Zed `main`, 2026-11-28) but an empty
   `[lints]` table, so it needs its own `#![forbid(unsafe_code)]`,
   listed as a local change in its README.
3. A crate on the exception list below keeps `deny`. Each unsafe block
   or item carries `#[expect(unsafe_code, reason = "...")]` and a
   `// SAFETY:` comment naming the invariant and why it holds here,
   performs one unsafe operation (`multiple_unsafe_ops_per_block`), and
   lives in one module named for what it wraps (`platform::windows`).
   Every `unsafe fn` has a `# Safety` doc section.

| Crate | Unsafe allowed for | Design |
|---|---|---|
| `kyubi` | `WerAddExcludedApplication` on Windows; `prctl(PR_SET_DUMPABLE, 0)` on Linux; setting and checking the owner-only ACL on its directories on Windows, including, in development builds, the isolated root's `automation` directory, whose ACL the automation discovery file inherits | [crash dumps](../../../../docs/privacy-and-security.md#crash-dumps), [file permissions](../../../../docs/privacy-and-security.md#file-permissions) |
| `kyubi-tor` | `prctl(PR_SET_DUMPABLE, 0)` on Linux | crash dumps |
| `kyubi-ui` | `SetWindowDisplayAffinity` on Windows, if the screen-capture setting ships; platform clipboard calls that mark secret copies | [screen capture](../../../../docs/privacy-and-security.md#screen-capture), [clipboard](../../../../docs/privacy-and-security.md#clipboard) |

Adding a row is a design change: it goes in the commit with its reason.
Unix permissions need no unsafe (`PermissionsExt`, `DirBuilderExt`).
Which binding crate wraps the Win32 calls (`windows` or `windows-sys`)
is not chosen ([Q28](../../../../docs/open-questions.md#for-the-user)).
Either choice adds no crate: gpui-pre 0.3.14 already depends on
`windows` ^0.62 and tokio 1.54.1 on `windows-sys` ^0.61 (crates.io API).
Match those majors, and remember that a feature added to `windows`
unifies with GPUI's.

**Macro-generated registration.** `inventory::submit!` (D10, and every
`#[derive(Setting)]` through `kyubi-settings-macros`) expands an
`unsafe extern "C" fn`, an `unsafe` block and `link_section` statics
into the calling crate (inventory 0.3.25 `src/lib.rs`, read 2026-11-28).
Whether such a crate compiles under `#![forbid(unsafe_code)]` on 1.100.0
is **untested**
([Q53](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
The expectation is that it does: the `UNSAFE_CODE` lint is declared
without `report_in_external_macro`, rustc's `lint_level` drops a lint
whose span lies in an external macro's expansion, and the expansion
carries no `#[allow(unsafe_code)]` that `forbid` would reject (inferred
from the rustc 1.100.0 source and inventory's). So a registering crate
starts at `deny`. Check it with the first such crate: add
`#![forbid(unsafe_code)]` at its root and `cargo check`. If it builds,
keep the forbid. If not, remove it and write at the crate root why the
crate stays at `deny`; its own code is still denied unsafe. Either way,
record the answer in Q53.

In edition 2024, `std::env::set_var` and `remove_var` are `unsafe` and
disallowed: pass configuration explicitly, and set a child's environment
with `Command::env`.

Reviewing an unsafe block:

- [ ] The crate is on the list; otherwise the diff is a design change
      and says so.
- [ ] The FFI declaration matches the platform's documented signature,
      from the binding crate's locked source or the platform docs.
- [ ] Handles passed to the OS are valid for the call's duration.
- [ ] Miri covers it where Miri can (no FFI): [testing.md](testing.md).

## Secrets

Secrets in kyubi: store keys (D14), the serialized session with access
and refresh tokens, SOCKS credentials, recovery keys and passphrases,
typed passwords, and the per-run key of the redactor's keyed-hash tags.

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
  variable, a fixture or a panic message. They reach `kyubi-tor` only
  over its stdin.
- Keyring entries are named by `acct-id`, never by MXID. On Windows,
  Credential Manager entries use `Local` persistence and stay at or
  under 2,560 bytes.
- Zeroizing is hygiene, not a guarantee: reqwest header values, serde
  buffers, matrix-sdk's copies and GPUI text buffers are not zeroized,
  and memory can reach swap. Claim no more in comments or UI text.

## The network boundary

**Decided:** only `kyubi-net` builds a `reqwest::Client`; GPUI's HTTP
client stays `NullHttpClient`; Tor accounts fail closed (D6).

- Enforcement is `disallowed-methods` and `disallowed-types` in
  `clippy.toml` ([lints.md](lints.md#clippytoml)): every reqwest and
  matrix-sdk client constructor, reqwest's `Default` impls through the
  type entries, the builder methods that clear proxies, raw TCP and UDP
  sockets, local name resolution, GPUI's `with_http_client` and
  `set_http_client`, and GPUI's `open_url` and `open_with_system`.
  Extending the list is welcome; shortening it is a design change.
- The reqwest builder recipe is in
  [privacy-and-security.md](../../../../docs/privacy-and-security.md#the-one-http-client-constructor):
  `user_agent(SDK_DEFAULT_USER_AGENT)`, a `kyubi-net` constant equal to
  `matrix-rust-sdk`, matrix-sdk 0.20.0's own default, which a test
  compares with the literal in the pinned SDK source (D23; never a kyubi
  name or version), TLS 1.2 minimum with no rustls, cipher or
  post-quantum changes of kyubi's own (D23, Q105), `referer(false)`,
  timeouts on the builder (matrix-sdk's own timeouts do not apply to a
  client passed through `http_client(..)`), exactly one `socks5h://`
  proxy for Tor (never `socks5://`, never `localhost` as the proxy
  host), and `.no_proxy()` for `direct`.
- **No implicit network configuration** (D20, decided). Every client
  gets exactly one explicit route: one `Proxy::all` to the account's
  SOCKS endpoint or to the URL the user entered, or `.no_proxy()`.
  Nothing reads a proxy, resolver or route from environment variables or
  the OS, because reqwest's default matcher would otherwise read
  `HTTP_PROXY`, `HTTPS_PROXY` and `ALL_PROXY`. reqwest's `system-proxy`
  feature is banned in `deny.toml`. An environment variable such as
  `TOR_SOCKS_HOST` may pre-fill the onboarding form, never change a
  running account.
- `matrix_sdk::ClientBuilder::http_client(..)` makes matrix-sdk ignore
  its own proxy, user-agent and certificate settings, so all of them
  live on the reqwest builder.
- Media reaches GPUI as bytes, never as a URL (`img("https://...")`
  fetches through GPUI's client). Never hand Matrix HTML to a renderer
  that can emit remote image fetches.
- Never open the system browser for a Tor account: the browser hop
  leaves Tor. Only the link opener calls `open_url`, after asking the
  core whether the account's policy allows it
  ([lints.md](lints.md#where-an-entry-is-allowed)).
- **Egress is decided by the core** (D16, decided). Whether a request
  may leave, and by which route, is `kyubi-core::egress` over the
  account's network policy, the destination class, the transport, the
  settings in force and the stage (onboarding before an account exists,
  or a running account). Its answer is an `EgressPermit`, which
  `kyubi-net` requires to build or use a client. A path to the account's
  own homeserver needs only its row in the egress inventory. A feature
  that contacts any other host, or sends new content or metadata (EXIF,
  file names, UI-language text, local times), passes the third-party
  egress review before merge: off by default, through `kyubi-net` under
  the account's policy, its own isolation token per destination over
  Tor, a statement of what the third party learns, and its inventory row
  ([privacy-and-security.md](../../../../docs/privacy-and-security.md#third-party-egress-review)).

## Untrusted input

Everything from a homeserver, a file the user did not write, or a pasted
link is untrusted.

- Parse into typed values at the boundary (ruma types, the core's
  verified identifier parsers) and carry the typed value inward.
- No byte-index slicing of untrusted text (`string_slice`); use
  `str::get`, `split_once`, `floor_char_boundary`.
- `checked_*` arithmetic on server-supplied numbers, returning an error.
- Bound every parser's resources: serde-saphyr's `Budget`, a size cap
  before reading a JSON or TOML file.
- JSON Schema validation never resolves remote or file `$ref`s.
- `formatted_body` HTML goes through kyubi's sanitizer into its own span
  model, which is fuzzed and property-tested.
- No paths built from untrusted data: file and directory names come from
  `acct-id`s and fixed names (D23).

## Build scripts and proc macros

Both run arbitrary code on the developer's machine at build time.

- **No network access in a build script,** kyubi's or a dependency's
  that kyubi controls through features. No reads outside the crate
  directory and `OUT_DIR`, and no environment-dependent output except
  through `cargo:rerun-if-env-changed`. Prefer no build script at all.
- `kyubi-settings-macros` is deterministic, does no I/O, and its output
  depends only on its input tokens. It reports errors with
  `syn::Error::into_compile_error`, never a panic.
- A new dependency with a build script gets its `build.rs` read in the
  source before it is added. Native builds already planned: `aws-lc-sys`
  and `libsqlite3-sys`. cargo-deny's `bans.build` can list the crates
  allowed to run build scripts; whether to adopt it once the first
  lockfile exists is
  [Q57](../../../../docs/open-questions.md#settled-by-a-test-or-prototype).

## Supply chain

- `cargo deny check` in CI for both workspaces. An advisory ignore needs
  a reason and an expiry ([dependencies.md](dependencies.md#denytoml)).
- A `Cargo.lock` diff that adds crates is reviewed crate by crate: what
  pulled it in (`cargo tree -i`), licence, build script, advisories.
- The publish-age cooldown (`registry.global-min-publish-age`,
  [tooling.md](tooling.md#cargo-changes-agents-miss)) keeps hours-old
  releases out of the lockfile. It exempts only what is already locked,
  so the first resolve and each weekly `gpui-pre` or `vstd` bump waive
  it on that one command.
- `gpui-pre` is republished weekly by one crates.io account without
  trusted publishing (D2). Before a public release, check the snapshot
  against Zed with cargo-vet 0.10.3 or by hand, or move to a pinned Zed
  revision (Q4).
- Tools in CI are installed at exact versions, preferably as signed
  release binaries.

## Identifiers and timing

- The identifier rule in AGENTS.md applies to everything here: logs,
  errors, panics, file names, keyring names, and fixtures drawn from
  real accounts. [logging.md](logging.md) covers logs.
- D11 (proposed): no user action fans out to several accounts at the
  same instant; receipts and typing go only from the focused panel's
  account. Two accounts acting in lockstep can be linked by colluding
  homeservers even over separate Tor circuits.
- The OS time zone is identifying: only `kyubi-ui`'s display formatter
  reads it (the jiff entries in `clippy.toml`).
