# TODO

Planned work, by topic. Format and rules are in
[AGENTS.md](AGENTS.md#todos). Design detail lives in
[docs/](docs/README.md); entries link to it rather than repeating it.
The order in which this work is done, grouped into milestones M0 to M6
with exit conditions, is in [docs/milestones.md](docs/milestones.md).

## Decisions waiting on the user

- [ ] Answer the user-owned questions in
      [open-questions.md](docs/open-questions.md#for-the-user). The ones
      that most shape early code are Q1 (what "sharing session keys"
      means), Q3 (installing Rust 1.100.0, the Verus release, the MSVC
      build tools and the development tools), Q69 (blend in with
      matrix-rust-sdk's User-Agent and no device name, or name
      ourselves), Q81 (the local homeserver runtime on Windows), Q82
      (the automation endpoint's process split) and Q83 (the data-root
      override). Done when each has a recorded answer and the documents
      that link to it are updated.

## Workspace

- [ ] Create the Cargo workspace from the crate map in
  [architecture.md](docs/architecture.md#crate-map). It needs:
  - `rust-toolchain.toml` pinning 1.100.0 (D1);
  - the crates as empty libraries, and `tor/` as a second workspace
    (D5);
  - `rustfmt.toml` and the workspace lints from the rust skill's house
    style, with kyubi's values from
    [docs/implementation/rust.md](docs/implementation/rust.md#lints);
  - a `clippy.toml` with `disallowed-methods` for every
    `reqwest::Client` constructor outside `kyubi-net`;
  - a `deny.toml` for licences (D21), advisories, sources and bans;
  - REUSE compliance: `LICENSES/`, a root `REUSE.toml`, SPDX headers
    naming "The Kyubi contributors", and `uvx reuse lint` in
    `just check` (see
    [docs/implementation/rust.md](docs/implementation/rust.md#copyright-and-licence-notices));
  - the vendored `gpui_tokio`, with its Apache-2.0 notice.

  Depends on Q3. Done when `cargo fmt --check`, `cargo build`,
  `cargo clippy` and `cargo deny check` pass for both workspaces on
  Windows, and `just check` runs them.

- [ ] Add the Verus toolchain to the workspace: the pinned release, an
      exact `vstd` pin, `kyubi-core` with `verify = true`, and
      `just verify` running `cargo verus verify` with `--no-cheating`,
      plus a plain `cargo build` of `kyubi-core` to show that erasure
      works (Q13). See [verification.md](docs/verification.md). Done
      when an empty verified module verifies and builds both ways.

- [ ] Continuous integration with the jobs and operating systems in
      [testing-and-automation.md](docs/testing-and-automation.md#commands-ci-and-the-pre-commit-gate)
      and [verification.md](docs/verification.md). Build, clippy, tests
      and `cargo deny check` run on Windows, Linux and macOS;
      verification jobs run where verification.md says. Done when a run
      passes everywhere it is meant to.

## Verified core

- [ ] The workspace layout (regions, layout trees and links, D17) in
      `kyubi-core::layout`, with the properties in
      [verification.md](docs/verification.md). It is the first verified
      component and the first entry in
      [verification-ledger.md](docs/verification-ledger.md) (R8, D18).
      Done when every operation verifies under `--no-cheating`, a
      property test in `kyubi-ui` drives it with random edit sequences,
      and its ledger entry is written.

- [ ] Every other verified component, in
  [verification.md](docs/verification.md#order-of-work)'s order:
  - network decisions;
  - the settings resolver;
  - identifier parsers;
  - the key-share policy;
  - device names;
  - the log redactor;
  - `kyubi-socks`;
  - the smaller decisions.

  Each one gets its ledger entry.

- [ ] Write property sections for the decisions listed in
  [verification.md](docs/verification.md#decisions-without-a-section-yet),
  roughly 30 of them. Each needs its owning design document read first,
  then numbered properties written in its component's section. Two
  smaller gaps belong with them:
  - RS-3's 120 s window needs a timestamp on `HelperEvent::Bootstrap`;
  - `kyubi-socks` needs a property for the per-destination pin
    (privacy-and-security.md's `per_destination` flag).

  Done when the list is empty.

- [ ] Verified islands in the shell crates (D18): timeline merging and
      local-echo reconciliation, the SOCKS handshake, format-to-core
      conversions, and whatever else the ledger suggests. Each attempt,
      successful or not, gets its ledger entry and lists its trusted
      assumptions.

## Testing and automation

- [ ] The test layers in
      [testing-and-automation.md](docs/testing-and-automation.md) as
      `just` recipes, added as the crates they test appear: unit and
      property tests, GPUI view tests, snapshot tests, fuzzing of every
      parser of untrusted input, and the test that pins log event names
      (D22). Done when each layer runs from one command and AGENTS.md
      lists the pre-commit gate.
- [ ] The end-to-end harness: a throwaway local homeserver seeded with
      fixture accounts and rooms, scripted peers, and the E2EE scenarios
      ([testing-and-automation.md](docs/testing-and-automation.md#end-to-end-matrix-tests)).
      Depends on Q74, Q81 and Q91. Done when `just e2e` runs on Windows
      and in Linux CI.
- [ ] The network-leak harness for D16 and D20: all outbound traffic
      blocked except the SOCKS port, a recording fake SOCKS server, and
      assertions that nothing goes direct and no DNS leaves. Done when
      `just leak-test` fails on a deliberately introduced direct request
      and passes otherwise.
- [ ] The automation endpoint and `kyubi-ctl` (D25, D26): action listing
      and dispatch, keystrokes, layout and focus readout, the semantic
      snapshot, wait-for-idle, screenshots, the log outline, fixture
      launch and scripted peers, all as shell subcommands printing JSON,
      plus the `--data-root` override and a skill telling agents how to
      use them. Done when an agent can launch a dev build against the
      harness, open a room, send a message and read it back with
      `kyubi-ctl` alone, and the release-artifact check proves the
      endpoint is absent from release builds.
- [ ] `kyubi logs`, the log outline (D22): event names, field names and
      types, no values; `--show FIELD` only with permission. Done when
      it works on a log file and on the running app's ring buffer, and a
      test pins the event names it reports.

## Spikes that settle open questions

- [ ] A GPUI shell: one window, the workspace regions reconciled into
      panels, the command palette, appearance following the system on
      Windows. Settles the GPUI part of Q3 in practice and gives Q4 a
      working baseline.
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

## Done

- [x] Choose which GPL and AGPL GPUI code to adopt (D21, Q110). The
      owner chose option A on 2026-11-29, recorded as D24: stay on
      gpui-component and adapt which-key, picker, keymap schema
      generation and fuzzy ranking from Zed, with Huddle as a rich-text
      reference. Evidence:
      [research/gpl-zed-crates.md](docs/research/gpl-zed-crates.md).
- [x] Install the development toolchain (Q3), 2026-11-29: Rust 1.100.0,
      Verus 0.2026.11.22.1ce6a59 (zip hash checked, a minimal proof
      verified), cargo-deny, cargo-nextest, cargo-vet, verusfmt and the
      VS 2022 Build Tools (a Rust program builds and links). A scratch
      `vstd` crate builds with plain cargo and verifies with
      `cargo verus verify` (Q13, Q51).
