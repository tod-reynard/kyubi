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

- [ ] Continuous integration with the jobs and operating systems in
      [testing-and-automation.md](docs/testing-and-automation.md#commands-ci-and-the-pre-commit-gate)
      and [verification.md](docs/verification.md). Build, clippy, tests
      and `cargo deny check` run on Windows, Linux and macOS;
      verification jobs run where verification.md says. Done when a run
      passes everywhere it is meant to. M0 wrote
      `.github/workflows/ci.yml` (fmt, lint, test and deny, verify and
      erasure, with pinned actions and the Verus zip's SHA-256); it has
      never run, because the repository has no remote. Still to check:
      the Linux system packages in `.github/scripts/linux-deps.sh`
      against gpui-component's CI, and NASM from Chocolatey on the
      Windows runner.

- [ ] A `deny.toml` skip list for duplicate crate versions, one entry
      per duplicate with its reason. The first lockfiles have about 110
      ([dependencies.md](docs/dependencies.md#the-first-lockfiles));
      `just deny` shows errors only until then, and `just deny-dups`
      lists them. Done when `cargo deny check bans` prints no
      `duplicate` warning that the skip list does not explain.

- [ ] Attachment decoding names its format. `gpui-pre` and
      `gpui-pre-windows` turn on `image`'s `exr`, `tiff`, `dds`, `hdr`,
      `bmp`, `ico`, `pnm`, `qoi`, `tga`, `ff` and `rayon` features, so
      `kyubi-media`'s `default-features = false` does not limit which
      decoders exist (Q52, 2026-11-29). Done when the pipeline in
      [privacy-and-security.md](docs/privacy-and-security.md#metadata-in-content)
      decodes only the formats it accepts, with the format chosen by
      kyubi rather than guessed by `image`, and a test feeds it a TIFF
      or EXR file and sees a refusal.

- [ ] The feature-unification audits as a recipe and a CI job
      ([dependencies.md](docs/dependencies.md#feature-unification-audits)).
      M0 ran them by hand on 2026-11-29 (Q52). Done when `just audit`
      fails on an unexpected answer for each check in that table.

## Verified core

- [ ] Every other verified component, in
  [verification.md](docs/verification.md#order-of-work)'s order:
  - network decisions: the egress route and account policy are verified
    (2026-11-30); link actions (LA-1 to LA-7) and the Tor helper restart
    rule (RS-1 to RS-6) are left;
  - the settings resolver;
  - identifier parsers: every kind but `matrix:` URIs is verified
    (2026-11-30); ID-9 and ID-11 are left;
  - the key-share policy;
  - device names;
  - `kyubi-socks`;
  - the smaller decisions.

  Each one gets its ledger entry. The log redactor was verified on
  2026-11-30 (LR-1 to LR-8, under D36).

- [ ] Network decisions: what is left after the fail-open readings were
  closed on 2026-11-30 (trailing dots, harness schemes, revocation
  fetches under `proxy`, UDP under `direct`, the preselection; ledger
  entry "Network decisions (fail-open readings closed)",
  [verification.md](docs/verification.md#account-policy-and-accepted-urls)):
  - `network.tor.detect_environment` is not an input of `policy_check`;
  - onboarding asks for the policy before the server name, but
    `policy_check` needs both;
  - `http://name.onion.` is now accepted with an empty harness list.
    Check that the name reaching Tor is classified as an onion address,
    by connecting to the dotless host or by reading how arti classifies
    `x.onion.`;
  - the shell must ask `route` about `OsFetch::Revocation` when it
    configures TLS revocation checks, never `Browser`;
  - a development build with a harness file but an empty allowlist keeps
    secrets in the fixture store (ST-3) while NP-1 accepts real
    homeservers. Decide whether ST-3 should also require a non-empty
    allowlist.

  Done when each is decided and, where it changes the core, re-proved
  with a ledger entry.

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
- [ ] The end-to-end harness: a throwaway local homeserver seeded with
      fixture accounts and rooms, scripted peers, and the E2EE scenarios
      ([testing-and-automation.md](docs/testing-and-automation.md#end-to-end-matrix-tests)).
      Depends on Q74, Q81 and Q91. Done when `just e2e` runs on Windows
      and in Linux CI. Progress (M2, 2026-11-30): `just e2e-setup`,
      `just e2e`, `just e2e-up` and `just e2e-down` run on Windows
      against tuwunel v2.1.0 in the `kyubi-harness` distribution, and
      `just e2e` gave `RAN tier=mock tests=3` and `RAN tier=real
      tests=3`. The `kyubi-e2e-peer` peers register through the token
      stage (Q91, answered for tuwunel), log in, create rooms, invite,
      join, send and wait for a message, and `kyubi-e2e-seed` writes the
      fixture. The CI job `e2e` is written but has not run, as there is
      no remote. Left: Linux CI; continuwuity (Q7, Q91); the E2EE
      scenarios, the other scenario rooms (DMs, encrypted rooms, a
      space, the 500-message room, a pending invite) and
      `e2e/scenarios/*.toml`; kyubi's own account actor in T1a; JUnit
      output and the T1b, T2 and T3 tiers; peer state between
      `kyubi-ctl peer` calls.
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
      endpoint is absent from release builds. Progress (M1, 2026-11-30):
      `kyubi-automation` serves `hello`, `actions`, `do`, `keys`,
      `snapshot`, `screenshot` and `shutdown` on an owner-only named
      pipe behind the core's gate (AG-1 to AG-4), and `kyubi-ctl` has
      those subcommands plus `launch` for the `empty` fixture. `do` and
      `screenshot` draw a frame first, because GPUI routes actions and
      rasterizes from the last frame drawn, which a background window
      may not have refreshed (found 2026-11-30, when an action after a
      split missed the new group and a screenshot lagged by an edit).
      Left: `wait` and the idle engine (`do` and `keys` settle on a
      fixed 150 ms), `type`, `find`, `logs`, `a11y`, `fixture`, `peer`,
      `replay`, session recording, the stale-build sidecar, `--panel`
      and the snapshot's `--format aria`, Unix peer-credential checks,
      the release-artifact check and the skill. Since M2 (2026-11-30)
      the Windows `automation` directory has the owner-only ACL from
      `kyubi-platform` (D35), and `launch` starts the app with an
      explicit inherited-handle list (Done, below).
- [ ] `kyubi logs`, the log outline (D22): event names, field names and
      types, no values; `--show FIELD` only with permission. Done when
      it works on a log file and on the running app's ring buffer, and a
      test pins the event names it reports.

## Spikes that settle open questions

- [ ] An account actor against a local homeserver: login, simplified
      sliding sync, a room list and a timeline streamed into GPUI
      through `gpui_tokio`. Run against Synapse and against continuwuity
      or tuwunel (Q7).
- [ ] Kyubi's state at rest wired into the app (D14, D32). Built (M2,
      2026-11-30): `kyubi_matrix::storage` with the `SecretStore` trait,
      the OS keyring and the fixture store, the per-account store key,
      the state key, the sealed `accounts.enc` and the session in the
      keyring or `session.enc`, all tested
      (`crates/kyubi-matrix/tests/storage.rs`). Left: the core decisions
      on which store a run uses, the next "Account N" label and order,
      and whether a missing key is created or the account is locked;
      passing the store key to `SqliteStoreConfig::key` in
      `build_client`; persisting the session on every `TokensRefreshed`;
      `session/windows.enc`; the passphrase fallback with `keys.enc`;
      and the size of an `OAuthSession` (Q37). Done when an account
      added through the app restores after a restart with its stores
      opened under its key.
- [ ] The `kyubi-tor` helper with per-account SOCKS credentials, and a
      matrix-sdk client logging in through it, including an onion
      homeserver (Q14).
- [ ] A `--set <key>=<value>` launch flag that overrides any setting for
      one run, which the owner asked for with Q27
      ([D34](docs/architecture.md#decision-records)); `--log-filter`
      becomes its shorthand. Belongs with the settings work (M3). Done
      when a flag-set value wins over every file scope for that run, is
      never written back, and the settings editor shows where it came
      from.
- [ ] Lossless edit adapters for JSONC, TOML and YAML with the property
      test from [configuration.md](docs/configuration.md). Settles Q8.
- [ ] Key sharing between two local accounts by file export and import,
      testing trust labelling, strict-mode decryption and backup upload.
      Settles Q9 and Q10.

## Done

- [x] `kyubi-ctl launch` hangs a capturing pipe on Windows (M2,
      2026-11-30). `$(kyubi-ctl launch)` returned only when kyubi
      exited, because the app inherited every inheritable handle of
      `kyubi-ctl`, the caller's stdout pipe included: reproduced on the
      old tree, where the capture returned after 275 s, when the app was
      shut down. `kyubi_platform::spawn_detached` now starts the app
      with `CreateProcessW` and a `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` of
      exactly its three stdio handles (D35). Evidence: from Git Bash,
      `$(kyubi-ctl launch)` returned in 7.7 s including the app's start,
      and through a pipe end-of-file came 0.3 s after the JSON line;
      from pwsh, `$out = & kyubi-ctl launch` and `$(& kyubi-ctl launch)`
      returned in 4.6 s and 3.6 s; each time the app kept running.
      `crates/kyubi-platform/tests/spawn.rs` checks the mechanism in
      `just test`, with a control case that shows
      `std::process::Command` holding the pipe for the grandchild's
      life.
- [x] The workspace layout (regions, layout trees and links, D17) in
      `kyubi-core::layout`, with the properties in
      [verification.md](docs/verification.md) §1 (M1, 2026-11-30). Every
      operation §1 names verifies under `--no-cheating` and
      `-V check-api-safety`, LT-0 to LT-42, as stated or under the
      readings recorded after LT-42: `just verify` reports 985 verified,
      0 errors for `kyubi-core`, with no trusted assumption added. The
      `kyubi-ui` property test (`tests/layout_props.rs`) drives it with
      random edit sequences. Five ledger entries record the attempt, the
      last headed "2026-11-30, Workspace and layout tree (rects and
      transfer), verified". The shell drives the edits through actions,
      including the `workspace::Open*` actions through `open`, checked
      live with `kyubi-ctl` (split, move into the left dock, tab merge,
      opens).
- [x] A GPUI shell (M1, 2026-11-30): one window with the workspace's
      regions reconciled from the core's layout into docks, splits, tab
      groups and panels, the command palette ranked by
      `kyubi_core::keys::rank`, the which-key overlay from
      `kyubi_core::keys::which_key`, the vim-like default keymap (D28)
      and the theme following the OS through
      `kyubi_core::appearance::resolve`. Evidence: `kyubi-ctl`
      screenshots of the live window on Windows 11 (the classic layout,
      a split, a move into the left dock and a tab merge, the palette
      filtering "spl", the which-key overlay after `ctrl-w`), the
      snapshot reporting `"appearance":"dark"` from the OS, and
      `just check`.
- [x] Create the Cargo workspace from the crate map (milestone M0,
      2026-11-29). Shipped: the root workspace under `crates/` with
      every crate as an empty library declaring its planned
      dependencies, `tor/` as the second workspace (D5),
      `rust-toolchain.toml` (1.100.0), `rustfmt.toml`, the workspace
      lint block in both manifests, `clippy.toml` and its full copy in
      `tor/`, `.cargo/config.toml` with the publish-age cooldown,
      `deny.toml` (D21, D27, Q57), REUSE compliance (`REUSE.toml`,
      `LICENSES/`, SPDX headers, `just reuse`), the vendored
      `gpui_tokio` with its Apache-2.0 notice and origin, and the lint
      canary. Evidence: `just check` exits 0 on Windows and runs the
      format check, clippy and rustdoc with warnings denied, cargo-deny
      and nextest on both workspaces; the answers to Q52 to Q57 in
      [open-questions.md](docs/open-questions.md).
- [x] Add the Verus toolchain to the workspace (M0, 2026-11-29).
      Shipped: `kyubi-core` and `kyubi-socks` with `verify = true`,
      `trusted_crates = ["vstd"]`, the exact `vstd` pin and an empty
      `src/trusted.rs`; `just verify` runs `cargo verus verify` with
      `--no-cheating`, `-V check-api-safety` and
      `--fwd-verus-args-to roots` on both; `just erasure` builds both
      with plain cargo. Evidence: both verify (0 obligations, no
      component yet) and build; the answers to Q13, Q50, Q51, Q55 and
      Q56.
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
