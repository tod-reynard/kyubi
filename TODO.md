# TODO

Planned work, by topic. Format and rules are in
[AGENTS.md](AGENTS.md#todos). Design detail lives in
[docs/](docs/README.md); entries link to it rather than repeating it.

## Decisions waiting on the user

- [ ] Answer the user-owned questions in
      [open-questions.md](docs/open-questions.md#for-the-user): Q1 (what
      "sharing session keys" means), Q2 (kyubi's licence), Q3
      (installing Rust 1.100.0, the Verus release and the MSVC build
      tools on the development machine), Q5 (profiles per window or per
      account). Done when each has a recorded answer and the documents
      that link to it are updated.

## Workspace

- [ ] Create the Cargo workspace from the crate map in
      [architecture.md](docs/architecture.md#crate-map):
      `rust-toolchain.toml` pinning 1.100.0 (D1), the crates as empty
      libraries, `tor/` as a second workspace (D5), workspace lints, a
      `clippy.toml` with `disallowed-methods` for every
      `reqwest::Client` constructor outside `kyubi-net`, a `deny.toml`
      (licences, advisories, sources), and the vendored `gpui_tokio`
      with its Apache-2.0 notice. Depends on Q3. Done when
      `cargo build`, `cargo clippy` and `cargo deny check` pass for both
      workspaces on Windows, and `just check` runs them.
- [ ] Add the Verus toolchain to the workspace: the pinned release, an
      exact `vstd` pin, `kyubi-core` with `verify = true`, and
      `just verify` running `cargo verus verify` with `--no-cheating`,
      plus a plain `cargo build` of `kyubi-core` to show erasure works
      (Q13). See [verification.md](docs/verification.md). Done when an
      empty verified module verifies and builds both ways.
- [ ] Continuous integration for Windows, Linux and macOS: build,
      clippy, tests, `cargo verus verify`, `cargo verus fmt --check`,
      `cargo deny check`. Done when a run passes on all three.

## Verified core

- [ ] The layout tree in `kyubi-core::layout`, with the properties
      listed in [verification.md](docs/verification.md). It is the first
      verified component. Done when every edit operation verifies under
      `--no-cheating`, and a property test in `kyubi-ui` drives it with
      random edit sequences.
- [ ] The settings resolver, the key-share policy, the identifier
      parsers, the device-name generator and the log redactor, in the
      order [verification.md](docs/verification.md) gives.

## Spikes that settle open questions

- [ ] A GPUI shell: one window, the layout tree reconciled into panels,
      the command palette, appearance following the system on Windows.
      Settles the GPUI part of Q3 in practice and gives Q4 a working
      baseline.
- [ ] An account actor against a local homeserver: login, simplified
      sliding sync, a room list and a timeline streamed into GPUI
      through `gpui_tokio`. Run against Synapse and against continuwuity
      or tuwunel (Q7).
- [ ] The `kyubi-tor` helper with per-account SOCKS credentials, and a
      matrix-sdk client logging in through it, including an onion
      homeserver (Q14).
- [ ] Lossless edit adapters for JSONC, TOML and YAML with the property
      test from [configuration.md](docs/configuration.md). Settles Q8.
- [ ] Key sharing between two local accounts by file export and import,
      testing trust labelling, strict-mode decryption and backup upload.
      Settles Q9 and Q10.
