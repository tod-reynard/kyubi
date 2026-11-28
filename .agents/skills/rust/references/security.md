# Security in code

The threat model, the Tor design and the at-rest design live in
[privacy-and-security.md](../../../../docs/privacy-and-security.md).
This file turns them into rules for the code an agent writes and
reviews. Where the two disagree, the design document wins. Status words
follow AGENTS.md; code sketches are unchecked.

## Contents

- [Security review procedure](#security-review-procedure)
- [Secrets](#secrets)
- [The network boundary](#the-network-boundary)
- [Untrusted input](#untrusted-input)
- [Build scripts and proc macros](#build-scripts-and-proc-macros)
- [Reviewing unsafe](#reviewing-unsafe)
- [Supply chain](#supply-chain)
- [Identifiers and timing](#identifiers-and-timing)

## Security review procedure

Run on any diff in `kyubi-net`, `kyubi-matrix`, `kyubi-tor`, the account
registry, the keyring code, the log setup, or any `unsafe`:

- [ ] Clippy with warnings denied, so `disallowed-methods` has run.
      Check that the diff adds no
      `#[expect(clippy::disallowed_methods)]` beyond the two sanctioned
      sites.
- [ ] `cargo deny check` in each workspace the diff touches.
- [ ] `cargo tree -i reqwest` and `cargo tree -e features -i reqwest`:
      still one reqwest, no `cookies`, no `hickory-dns`.
- [ ] Every new string that reaches a log, panic, error message, file
      name or keyring entry: no identifier, token or message body (D7).
- [ ] Every new failure path on a Tor account: it fails, and nothing
      retries over another route (D6).
- [ ] Walk the
      [pitfalls checklist](../../../../docs/privacy-and-security.md#pitfalls-checklist)
      for the items the diff touches.

## Secrets

Secrets in kyubi: store keys (D14), the serialized `MatrixSession` with
access and refresh tokens, SOCKS credentials, recovery keys and
passphrases, typed passwords, the per-run key for the redactor's
keyed-hash tags.

**Proposed** handling, from
[privacy-and-security.md, secrets in memory](../../../../docs/privacy-and-security.md#secrets-in-memory):

- Hold them in `secrecy::SecretString` or `secrecy::SecretBox<T>`
  (secrecy 0.10.3), or `zeroize::Zeroizing<T>` (zeroize 1.9.2, a
  matrix-sdk dependency already). Own types holding secrets derive
  `Zeroize` and `ZeroizeOnDrop` (zeroize's `derive` feature).
- Read a secret only through `ExposeSecret::expose_secret`, at the call
  that needs it, and never store the exposed reference.
- secrecy's `Debug` prints `SecretBox<T>([REDACTED])` (0.10.3 source).
  Your own types holding secrets implement `Debug` by hand the same way;
  never `#[derive(Debug)]` on them.
- Secrets live only in the OS keyring or inside an encrypted store.
  Never in a settings file, a log, a command-line argument, an
  environment variable, a test fixture or a panic message. Secrets reach
  `kyubi-tor` only over its stdin.
- Keyring entries are named by `acct-id`, never by MXID. On Windows,
  create Credential Manager entries with `Local` persistence (the crate
  default roams) and keep each secret at or under 2,560 bytes.
- Treat this as hygiene. reqwest `HeaderValue`s, serde buffers,
  matrix-sdk's own copies and GPUI text-input buffers are not zeroized,
  and memory can reach swap. Do not claim more in comments or UI text.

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

## The network boundary

Decided: only `kyubi-net` builds a `reqwest::Client`; GPUI's HTTP client
stays `NullHttpClient`; Tor accounts fail closed (D6).

- The enforcing `disallowed-methods` list is the table in
  [privacy-and-security.md](../../../../docs/privacy-and-security.md#the-one-http-client-constructor).
  Extending it is welcome; shortening it is a design change.
- The lint sees only kyubi's own code. Inside dependencies, the guard is
  review of `cargo tree` output and the `deny.toml` ban on other HTTP
  client crates ([dependencies.md](dependencies.md#denytoml)).
- Recipe rules for the reqwest builder, all from the design:
  `user_agent("kyubi")`; `min_tls_version(TLS_1_2)`; `referer(false)`;
  connect and read timeouts on the builder, because matrix-sdk's
  `HttpSettings` timeouts do not apply to a client passed through
  `http_client(..)`; exactly one `Proxy::all("socks5h://...")` for Tor,
  never `socks5://`, never `localhost` as the proxy host, never
  `Proxy::custom`; `.no_proxy()` for `direct`; never `unix_socket` or
  `windows_named_pipe`, which clear every proxy.
- No raw sockets and no local name resolution on a Tor path:
  `TcpStream::connect`, `lookup_host` and `ToSocketAddrs` are
  disallowed.
- Media reaches GPUI as bytes, never as a URL
  ([async-and-gpui.md](async-and-gpui.md)).
- Never hand Matrix HTML to gpui-component's HTML or Markdown renderer.
  It can emit `img()` calls with remote URLs.
- Never open the system browser for a Tor account: the OAuth and SSO
  browser hop leaves Tor.

## Untrusted input

Everything from a homeserver, a file the user did not write, or a pasted
link is untrusted.

- Parse into typed values at the boundary (ruma types, kyubi-core's
  verified identifier parsers) and carry the typed value inward.
- Bound every parser's resource use. serde-saphyr has `Budget` limits
  ([research/config.md](../../../../docs/research/config.md)); a JSON or
  TOML reader of a user file gets a size cap before parsing.
- JSON Schema validation never resolves remote or file `$ref`s
  (jsonschema with `default-features = false`).
- `formatted_body` HTML goes through kyubi's sanitizer into its own span
  model, which is fuzzed and property-tested
  ([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#testing)).
- Paths built from untrusted data: never. File and directory names come
  from `acct-id`s and fixed names (D7), so there is no path to sanitize.

## Build scripts and proc macros

Both run arbitrary code on the developer's machine at build time.

- kyubi's own `build.rs`, if any: no network access, no reads outside
  the crate directory and `OUT_DIR`, no environment-dependent output
  except through `cargo:rerun-if-env-changed`. Prefer no build script at
  all.
- `kyubi-settings-macros` is a proc macro: deterministic, no I/O, output
  depends only on its input tokens.
- A new dependency with a build script gets its `build.rs` read in the
  locked source before it is added. Native builds already in the plan:
  `aws-lc-sys` (through matrix-sdk's default `rustls-aws-lc-rs`) and
  `libsqlite3-sys`. cargo-deny's `[bans.build]` can allowlist crates
  that may run build scripts; whether to adopt it is decided after the
  first lockfile (see open-questions.md).

## Reviewing unsafe

The policy and the exception list are in
[code-style.md](code-style.md#the-unsafe-policy). For each unsafe block
in a diff:

- [ ] The crate is on the exception list. If not, the diff is a design
      change and says so.
- [ ] The block is inside the crate's `platform` module, as small as one
      operation (`multiple_unsafe_ops_per_block`), with a `// SAFETY:`
      comment naming the invariant and why it holds here
      (`undocumented_unsafe_blocks`).
- [ ] The FFI declaration matches the platform's documented signature,
      from the binding crate's source at the locked version or the
      platform docs.
- [ ] Handles passed to the OS (a window handle for
      `SetWindowDisplayAffinity`) are valid for the call's duration. How
      kyubi obtains the native window handle from GPUI is still open
      (see open-questions.md;
      [research/tor-privacy.md](../../../../docs/research/tor-privacy.md)).
- [ ] No unsafe in `kyubi-core` or `kyubi-socks`, ever.
- [ ] No `std::env::set_var` or `remove_var`; they are `unsafe` in
      edition 2024 and racy in a multi-threaded process.

## Supply chain

- `cargo deny check` in CI for both workspaces (TODO.md). Advisories are
  errors; an ignore needs a reason and an expiry date.
- A `Cargo.lock` diff that adds crates is reviewed crate by crate: what
  pulled it in (`cargo tree -i`), licence, build script.
- `gpui-pre` is republished weekly by one crates.io user without trusted
  publishing (D2). Before a public release, check the snapshot's commit
  against upstream Zed with cargo-vet 0.10.3 or by hand, or move to a
  pinned Zed revision (Q4).
- Never `cargo install` a tool from an unpinned source for CI. Pin the
  version, and prefer the project's signed release binaries.

## Identifiers and timing

- D7 applies to everything this file touches: logs, errors, panics, file
  names, keyring names, fixtures. [logging.md](logging.md) covers the
  log side.
- D11 (proposed): no user action fans out to several accounts at the
  same instant; receipts and typing go only from the focused panel's
  account. Two accounts that act in lockstep can be linked by colluding
  homeservers even over separate Tor circuits.
- Never log a message body, at any level. The sentinel test in
  [testing.md](testing.md#privacy-tests) checks it.
