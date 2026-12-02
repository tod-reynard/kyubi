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

## Design language

- [ ] Choose a design language among the competing proposals in
      [design-language.md](docs/design-language.md) (Foxfire and Kitsune
      & Iron, 2026-11-30), or a mix of them:
      [Q117](docs/open-questions.md#for-the-user), with the typeface
      [Q116](docs/open-questions.md#for-the-user). Done when Q117 has a
      recorded answer and a D-record, and any tokens the choice adds are
      in the token table of
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#theme-files-and-tokens).

- [ ] Draw the workspace with the chosen theme values.
      `crates/kyubi-ui/src/theme.rs` still holds M1's placeholder
      blue-accented colours under its own eleven names. Done when its
      tokens are the theme token names of
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#theme-files-and-tokens)
      with the chosen values; the group splits use `divider` and the
      focused group's frame uses `accent`; and a test runs the core's
      contrast check over the built-in themes. Waits on Q117.

- [ ] Ship the chosen marks with the app: the window and taskbar icon
      (rasterised per platform: `.ico` on Windows, `.icns` on macOS, PNG
      sizes for Linux desktop files), and the mascot on the start panel.
      Waits on Q117. What each proposal needs first: Foxfire's mascot
      has about 10,800 paths and Gaussian-blur filters, and resvg
      (through resvg-py 0.5.0) draws it correctly but takes about 9 s at
      800 px, so rasterise it once per size and scale and keep the
      bitmap, or ship a pre-rendered PNG; Kitsune & Iron's icon, mascots
      and logotypes are raster images with no vector source, so they
      need redrawing as vectors for the larger icon sizes and for
      editing. Done when a release build shows the icon in the title bar
      and taskbar on Windows and the start panel draws the mascot as a
      bundled resource, never fetched
      ([D23](docs/architecture.md#decision-records)).

## Verified core

- [ ] Every other verified component, in
  [verification.md](docs/verification.md#order-of-work)'s order:
  - identifier parsers: every kind but `matrix:` URIs is verified
    (2026-11-30); ID-9 and ID-11 are left;
  - the key-share policy;
  - device names;
  - the smaller decisions.

  `kyubi-socks` (component 7) was verified on 2026-12-01: SX-1 to SX-11,
  with the per-destination pin as SX-9. The helper's `add_client`
  carries the slot's kind since 2026-12-01
  ([privacy-and-security.md](docs/privacy-and-security.md#the-kyubi-tor-helper)).
  Network decisions (component 13) were verified in full on 2026-12-01:
  EG-1 to EG-20, LA-1 to LA-7, NP-1 to NP-8 and RS-1 to RS-9
  (`HelperEvent::Bootstrap` now carries its timestamp; RS-7 to RS-9 on
  2026-12-02). The timing schedule (component 11) is partly verified
  (2026-12-02): TM-1, TM-5, TM-9, TM-10 and TM-4 for one delay; TM-2,
  TM-3, TM-6 to TM-8 and TM-4 for schedules are left. Each one gets its
  ledger entry. The log redactor was verified on 2026-11-30 (LR-1 to
  LR-8, under D36), and the settings resolver on 2026-12-01 (SR-0 to
  SR-22). The screen-capture fallback (component 23, SC-1 to SC-4) was
  verified on 2026-12-01.

- [ ] Network decisions: what is left after the fail-open readings were
  closed on 2026-11-30 (trailing dots, harness schemes, revocation
  fetches under `proxy`, UDP under `direct`, the preselection; ledger
  entry "Network decisions (fail-open readings closed)",
  [verification.md](docs/verification.md#account-policy-and-accepted-urls)):
  - `network.tor.detect_environment` is not an input of `policy_check`;
  - the redirect hops that EG-16 to EG-20 leave followed
    ([Q119](docs/open-questions.md#for-the-user)); a non-web scheme is
    refused by reqwest itself;
  - onboarding asks for the policy before the server name, but
    `policy_check` needs both;
  - `http://name.onion.` is now accepted with an empty harness list.
    Check that the name reaching Tor is classified as an onion address,
    by connecting to the dotless host or by reading how arti classifies
    `x.onion.`;
  - (done 2026-12-01, M4) the shell asks `route` about
    `OsFetch::Revocation` when it builds a client, and keeps the
    platform verifier only with that permit
    (`kyubi_matrix::account::admit`, `crates/kyubi-net/tests/route.rs`);
  - a development build with a harness file but an empty allowlist keeps
    secrets in the fixture store (ST-3) while NP-1 accepts real
    homeservers. Decide whether ST-3 should also require a non-empty
    allowlist.

  Done when each is decided and, where it changes the core, re-proved
  with a ledger entry.

- [ ] Rewrite verification.md §14 for the navigator
      ([D38](docs/architecture.md#decision-records), 2026-12-01): the
      room tree's contents per space, the all-accounts view (one entry
      per account and room, each marked), counts per account, and
      opening through the entry's own account. RL-2, RL-4, RL-5 and RL-9
      describe the superseded merged list. Done when the section states
      the navigator's properties and a verus-prover task has proved
      them, with a ledger entry. The minimal navigator built in M3
      (2026-12-01,
      [ui-and-keyboard.md](docs/ui-and-keyboard.md#navigator)) takes
      each tab's rooms from an SDK room-list filter set by the account's
      actor: a space tab lists the space's level-0 `SpaceFilter`
      descendants, and the pinned tab lists the joined rooms that are no
      space's descendant at any level and are not spaces. The spec to
      prove, over plain data per account (the joined rooms with their
      is-space flag, and each joined space's descendant lists): the
      pinned tab's entries are exactly the joined, non-space rooms in no
      list; a space tab's entries are exactly its direct children that
      are joined; every entry belongs to the browsed account; and the
      tab order is the pinned tab first, then the top-level spaces in
      the order given. Until it is proved, the shell's list is the
      SDK's.

- [ ] Profiles hold accounts
      ([D37](docs/architecture.md#decision-records)): a core property
      that the layout's `transfer` and `open` never carry an account's
      panel into a window of another profile, and the registry field
      naming each account's profile. Done when the property is in
      verification.md §1 and proved, and moving an account between
      profiles closes its panels in the old profile's windows. The
      registry field exists since M3 (2026-12-01): each entry has a
      `profile`, `default` for every account so far.

- [ ] Removing an account, and the marker colour after it
      ([accounts-and-crypto.md](docs/accounts-and-crypto.md#account-markers)).
      No account can be removed yet, so each account's registry `order`
      (ST-7: one more than the greatest in use) is also its position,
      and `kyubi-ui` passes the `order` value to `marker_colour` (MK-1).
      Once removal leaves a gap, the two differ: orders 0 and 8 would
      give neighbours one colour. Done when removal exists and the
      position comes from a core function over the registry's orders,
      with its property, or the design says `order` is renumbered on
      removal.

- [ ] Write property sections for the decisions listed in
      [verification.md](docs/verification.md#decisions-without-a-section-yet),
      roughly 30 of them. Each needs its owning design document read
      first, then numbered properties written in its component's
      section. Done when the list is empty.

- [ ] Verified islands in the shell crates (D18): timeline merging and
      local-echo reconciliation, the SOCKS handshake, format-to-core
      conversions, and whatever else the ledger suggests. Each attempt,
      successful or not, gets its ledger entry and lists its trusted
      assumptions.

## Testing and automation

- [ ] Keep the build directory from growing without bound. On 2026-12-02
      `target/debug` held 43 GB, with 2 GB free on C:. Deleting kyubi's
      own stale build directories and incremental caches by hand freed
      10.9 GB. The rest is duplication: 13 linked copies of matrix-sdk
      and of tokio, and 26 to 28 metadata-only copies of each. Cargo
      keeps one copy per feature set that a `-p` selection gives, a
      second dependency tree under the `automation-dev` profile, and one
      test executable per integration-test file. The owner agreed on
      2026-12-02 to three changes, after M4. First, a `just sweep`
      recipe, possibly run at the start of `just check`. It deletes
      stale build directories of workspace crates and incremental caches
      older than some hours, and third-party ones untouched for days.
      Second, one integration-test binary per crate instead of one per
      file, with `e2e.sh` selecting by nextest filter. Third, automation
      binaries built under `dev` and copied out at once, replacing the
      `automation-dev` profile. This revises
      [testing-and-automation.md](docs/testing-and-automation.md#gating-dev-builds-only),
      which accepted a second dependency build as the cost. Feature
      unification is not part of this: `resolver.feature-unification` is
      unstable on cargo 1.100 (RFC 3692), and a `cargo-hakari`
      workspace-hack would need the tool installed. Done when a full
      `just check` plus `just e2e` leaves `target/` measurably smaller,
      with the sizes before and after recorded here.
      *First change built, 2026-12-02:* `just sweep`
      (`scripts/sweep.py`), run first by `just check`. It groups each
      profile's unit directories by unit and by linked or metadata-only
      output, keeps the most recently used of each group and anything
      used within 72 hours, and deletes the rest and stale incremental
      caches. "Used" counts access times, because cargo leaves a unit it
      still uses unwritten for days but reads its fingerprint on every
      run (NTFS records them here, with last-access updates "system
      managed"). It holds cargo's locks while it works: tested both
      ways, cargo printed "Blocking waiting for file lock", and a
      running build made the sweep skip the profile. Its dry run then
      found nothing to delete at 72 hours and 1.8 GB at 24: almost every
      copy had been used within the day, so the duplication is real use,
      which the other two changes address.
      *Second change built, 2026-12-02:* one test binary per crate,
      `tests/it/main.rs`, as
      [testing-and-automation.md](docs/testing-and-automation.md#3-unit-and-integration-tests)
      already prescribed. The root workspace went from 46 test binaries
      to 24 and `tor/` from 4 to 3, with the same 179 and 20 tests; the
      old binaries go with the sweep once unused for 72 hours.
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
      and in Linux CI. Progress (M2, 2026-11-30): `just e2e-setup`,
      `just e2e`, `just e2e-up` and `just e2e-down` run on Windows
      against tuwunel v2.1.0 in the `kyubi-harness` distribution, and
      `just e2e` gave `RAN tier=mock tests=3` and `RAN tier=real
      tests=3`. The `kyubi-e2e-peer` peers register through the token
      stage (Q91, answered for tuwunel), log in, create rooms, invite,
      join, send and wait for a message, and `kyubi-e2e-seed` writes the
      fixture. The CI job `e2e` is written but has not run, as there is
      no remote. Left: Linux CI; continuwuity (Q7, Q91); the E2EE
      scenarios, the other scenario rooms (DMs, encrypted rooms, the
      500-message room, a pending invite) and `e2e/scenarios/*.toml`;
      JUnit output, the T2 tier and the parts of T3 that are left; T1b
      in Linux CI (Q100);
      peer state between `kyubi-ctl peer` calls (each call logs in as a
      new device). Since M2 (2026-11-30) kyubi's own account actor runs
      in T1a (`kyubi_actor_logs_in_sends_and_a_peer_reads_it`,
      `a_peer_message_reaches_kyubis_timeline_rows`), the mock tier runs
      the D23 wire tests, and each `RAN` line names the tests that
      passed: `just e2e` gave `RAN tier=mock tests=6` and
      `RAN tier=real tests=6`. Since M3 (2026-12-01) the default
      scenario has a second kyubi account (`kyubi-b`) and a space,
      `team`, with a child room, `planning`; `just e2e` runs T1b by
      default (`crates/kyubi-e2e/tests/gui.rs`, through `kyubi-ctl`
      against the real window), and the run of 2026-12-01 gave
      `RAN tier=gui tests=1 passed=two_accounts_send_and_read_in_their_own_panels`.
- [ ] The network-leak harness beyond its in-process tier
      ([testing-and-automation.md](docs/testing-and-automation.md#11-the-network-leak-harness)):
      the OS-level tier (`just leak-test --os`: a network namespace with
      tcpdump and strace on Linux, Filtering Platform auditing and a
      block rule on Windows; Q90); the `proxy` policy once its route is
      wired; the refused `https` to `http` redirect under the hostile
      environment (every client asks the core's hop rule since
      2026-12-02; the run needs a TLS listener that redirects to the
      plain one); and the two whole-process runs (a dev build idling on
      a seeded data root, and an automation build driven through every
      inventoried path). Done when each runs from `just leak-test` and
      `just e2e`.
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
      Since M2 (2026-11-30) the Windows `automation` directory has the
      owner-only ACL from `kyubi-platform` (D35), and `launch` starts the
      app with an explicit inherited-handle list (Done, below). M2 also
      added (2026-11-30): `launch --fixture default` from `just e2e-up`'s
      fixture file (with `NoHarness` and `StaleFixture`), `fixture login
      <role>` (dispatching `account_manager::AddPassword`), `peer <role>
      send|wait <room> <text>`, `type` (also `--file`, `-` for stdin),
      `wait idle` (busy counter at zero, both revisions steady) and
      `wait text`, `logs` with `--since` and `--show`, and the
      snapshot's view models (room-list entries, timeline rows, draft
      length, accounts) with text redacted to a length marker unless
      `--unredacted` in a fixture automation session. The live run of
      2026-11-30 launched, logged in kyubi-a, opened `general`, typed
      and sent with `enter`, had peer-a read the message and peer-b
      reply, and `snapshot --unredacted` showed both. M3 added
      (2026-12-01) `--fixture-file` on every subcommand that reads the
      fixture, the navigator's model in the snapshot (rail, tabs,
      entries) and each timeline's account label (protocol version 3);
      the GUI tier drives two accounts through them. Left: the idle
      engine's frame-settled part and `do`'s settle (still a fixed
      150 ms), `find`, `a11y`, `fixture load|remove|reset`, peer
      `react|invite|join|verify` and peer state, `replay`, session
      recording, the stale-build sidecar, `--panel` and
      `--format aria`, Unix peer-credential checks, the release-artifact
      check and the skill. The fixture-session check behind
      `--unredacted` and `logs --show` asks
      `kyubi_core::dirs::automation_may_start` again with the session's
      accounts; a dedicated reveal decision in the core is still to be
      specified and proved.

## Spikes that settle open questions

- [ ] The account actor against Synapse and continuwuity (Q7). M2 ran it
      against tuwunel only (Done, below).

- [ ] The account actor's next steps. Each needs a `kyubi-core` decision
  written and proved first (D15); M2's report gives their specs:
  - the account state after `SessionChange::UnknownToken`
    (`after_unknown_token`); the actor reports `TokenRejected` with the
    server's `soft_logout` unread;
  - the send-as check and its `SendPermit`, which the composer's send
    must take (SA-4 to SA-7);
  - the timeline's `VectorDiff`-to-`ListState` mapping, selection and
    back-pagination trigger; the timeline panel draws its last 50 rows
    in a plain column and paginates once, 30 events, on open;
  - the navigator's lists (superseding the merged room-list order, D38;
    the §14 item above) and its selection moves: since M3 (2026-12-01)
    the room tree's selection, the account rail and the space tabs move
    with a clamp in `kyubi-ui`, and each tab lists its rooms in the
    SDK's order;
  - the reveal decision for `snapshot --unredacted` and `logs --show`.

  Also left: receipts (none are sent; tracking is off), the composer as
  a `TextareaState` with no completions, the start delay (D11), and the
  media fetcher (Q73). `build_client` departs from the
  [companion's table](docs/implementation/matrix-sdk.md#building-a-client)
  in three ways, each to be closed:
  - no `with_encryption_settings`, so cross-signing and backups stay at
    the SDK's defaults (off). With `IdentityBasedStrategy`, a room-key
    share then fails with `CrossSigningNotSetup` (matrix-sdk-crypto
    0.20.0, `share_strategy.rs`, read 2026-11-30), so sending in an
    encrypted room fails until cross-signing is bootstrapped; M2's room
    is unencrypted (M5);
  - `homeserver_url`, not `server_name_or_homeserver_url`, so a typed
    server name is not discovered through `.well-known` yet;
  - no `connect_timeout` or `read_timeout` on the reqwest builder, as on
    the SDK's own direct client; Tor needs both (M4, Q41).

- [ ] Kyubi's state at rest wired into the app (D14, D32). Built (M2,
      2026-11-30): `kyubi_matrix::storage` with the `SecretStore` trait,
      the OS keyring and the fixture store, the per-account store key,
      the state key, the sealed `accounts.enc` and the session in the
      keyring or `session.enc`, all tested
      (`crates/kyubi-matrix/tests/storage.rs`). Since M2's app wiring
      (2026-11-30): `kyubi` picks the store with
      `kyubi_core::storage::choose_secret_store`, `build_client` opens
      the stores under the account's key, and the session is written
      after login and on every `TokensRefreshed`. Since M3 (2026-12-01):
      `kyubi_matrix::storage::AccountBook` opens the state key with
      `state_key_action` and writes each new account's registry entry
      with `next_account_label`, `next_order` and its profile (D37), and
      the registry's homeservers are the automation gate's stored list
      (`crates/kyubi-matrix/tests/storage.rs`). Left: restoring accounts
      at startup (Q71), which waits on D11's timing schedule, so a
      relaunched root lists its accounts in the registry but starts
      none, and a second `fixture login` of the same user adds a second
      entry; an account whose actor then fails to start keeps its
      registry entry (it is written once the session is stored, before
      the actor starts), and nothing removes it yet;
      `session/windows.enc`; the passphrase fallback with `keys.enc`;
      and the size of an `OAuthSession` (Q37). Done when an account
      added through the app restores after a restart with its stores
      opened under its key.

- [ ] The `kyubi-tor` helper and its supervisor, what is left after M4
      (Done, below;
      [privacy-and-security.md](docs/privacy-and-security.md#the-kyubi-tor-helper)):
      passing `privacy.timing.startup_delay_max_secs` as the gate delay
      bound (the supervisor draws each account's delay from the core,
      TM-10, but its only callers are tests, which pass 0; delays are
      whole seconds; [Q120](docs/open-questions.md#for-the-user));
      `dormant`, which needs the paused-account state and
      `network.tor.dormant_when_idle`; rebuilding a running account's
      client when the helper's port changes
      ([Restart](docs/privacy-and-security.md#restart), step 5);
      starting the supervisor from the app when the first `tor` account
      appears and stopping it with the last, as `helper_needed` (RS-9)
      answers, with `network.tor.bridges` and `network.tor.transports`
      as its `configure`; onboarding that offers `tor` (the account
      manager adds `direct` accounts only); the status-bar segment,
      "waiting for Tor" and the "Restart Tor" action (D25);
      `.well-known` discovery over an onion server name (Q14's
      remainder); packaging `kyubi-tor` beside the `kyubi` executable,
      where `HelperCommand::beside_executable` looks and which nothing
      tests yet; `build_client`, which waits for a `tor` account's gate
      with no bound of its own, so only the caller's timeout ends a wait
      on a helper that never becomes ready; the `tor` tier in Linux CI;
      and the SOCKS handshake island in verification.md, which stays
      tested code. Done when a `tor` account added through the app
      survives a helper restart on a new port, with each gate opening
      after its own delay.

- [ ] A fuzz target on `kyubi_socks::handshake::Handshake::feed`
      ([verification.md](docs/verification.md#property-tests-in-the-shell)).
      It needs cargo-fuzz and a nightly toolchain, which wait on the
      user's go-ahead (AGENTS.md, The toolchain). The property tests in
      `tor/kyubi-tor/tests/socks_properties.rs` cover random, truncated
      and mutated inputs meanwhile. Done when `fuzz/` holds the target
      and a run of it is recorded.

- [ ] IPv4-only `direct` clients, what is left
      ([D43](docs/architecture.md#decision-records)): a change to
      `network.direct.ipv4_only` applies only to accounts added after
      the next start, because the binary reads it once for the account
      manager; and the leak harness has no `direct` run with it on. Done
      when a settings write rebuilds the `direct` accounts' clients and
      `just leak-test` covers the IPv4 binding.

- [ ] The screen-capture exclusion beyond its first form
      ([D42](docs/architecture.md#decision-records)). Built (M4,
      2026-12-01): the setting, `SetWindowDisplayAffinity` on Windows
      and a status-line notice
      ([privacy-and-security.md](docs/privacy-and-security.md#screen-capture)).
      Left: keeping "notice shown" across runs, which waits on D32's
      window state file, so the notice now returns on every start; the
      built-in `private` profile; `NSWindow.sharingType` on macOS and
      the "no effect" label on Linux.

- [ ] The settings editor beyond its first form (M3, 2026-12-01). Built:
      `kyubi_ui::settings_editor`, opened by `workspace::OpenSettings`
      for the focused panel's context, editing the application, profile
      and account files through `Settings::write`
      ([ui-and-keyboard.md](docs/ui-and-keyboard.md#settingseditor)).
      Left, from
      [configuration.md](docs/configuration.md#the-settings-ui): search
      and its `@` filters; a widget per type (toggle, dropdown with
      per-variant descriptions, bounded number, list and map editors) in
      place of the JSON text field; the row menu (copy ID, copy as
      JSONC, YAML or TOML, open in file); space, room and
      condition-block targets and the user's lock file; fan-out to all
      accounts in a room; the confirmation before moving a
      security-ordered setting toward its unsafe end; hiding deprecated
      settings; mouse affordances with their actions (D25); the settings
      text view and the Problems panel; and writes off the UI thread. A
      file edited outside kyubi is seen only at the next start until the
      watcher exists (the settings store item below). Done when each is
      built or dropped from configuration.md.

- [ ] The settings store over the core's layer model (M3). Shipped
      (2026-12-01): `kyubi_settings::store::Settings` reads every scope
      file with the core's `permits` (diagnostics take their code from
      its reason), builds a context's layers (application, the core's
      profile chain, the account file with the room's and the core's
      space chain's tables, session, command line, both policy files,
      derived policy values) for `LayerStack::new`, and answers `get`,
      `inspect` and typed groups; `Settings::write` is the write
      procedure, confirmed against `expected_after` (SR-20), with an
      atomic rename. Evidence: `crates/kyubi-settings/tests/resolve.rs`
      (configuration.md's worked examples 1 to 6 from files on disk),
      `tests/write.rs` and `tests/convert.rs`
      ([configuration.md](docs/configuration.md#as-built-in-kyubi-settings)).
      Left: the watcher (the store records its own writes' hashes for
      it); the `extends-chain` diagnostic and the rule that `default`
      has no `extends`, which wait on a core answer for whether the
      profile chain was cut; built-in profiles and conditional defaults;
      and the actors' use of the store (the GUI's began 2026-12-01: the
      settings editor and account markers). Done when a file edited
      outside kyubi re-resolves its contexts.

- [ ] `kyubi config`: the parts left after the first subcommands (M3,
      2026-12-01). Built: `check`, `path`, `defaults`, `schema` and
      `get <key> [--explain] [--profile <name>]`
      ([configuration.md](docs/configuration.md#where-diagnostics-appear)).
      Left: miette rendering of `check`; `defaults --format`
      `jsonc|yaml|toml`; `get` for an account, room or space context,
      which needs the account registry without opening the keyring;
      `config convert`; and the machine policy directory, whose
      locations are only proposed, so `kyubi` passes none to the store
      yet. Done when each is built or dropped from configuration.md.

- [ ] Settings registry and schemas: the parts left after the first
      registry (M3, 2026-12-01). Shipped: `#[derive(Setting)]` and
      `#[derive(SafeOrder)]` in `kyubi-settings-macros`, the inventory
      registry and the first sixteen keys in
      `crates/kyubi-settings/src/groups.rs`, and
      `kyubi_settings::schema::scope_schema`, which renders a `permits`
      answer it is given (`crates/kyubi-settings/tests/`), now the
      core's (`kyubi_settings::convert::file_permits`, 2026-12-01).
      `kyubi config schema` writes the four scope schemas, only those
      whose text changed (`kyubi_settings::schema::write_schemas`,
      2026-12-01). Left: the write at startup, the keymap and theme
      schemas, conditional defaults, runtime enums
      (`replace_subschema`), and the registry test that inline code
      spans in descriptions name registered keys. Done when
      `kyubi config schema` writes the four scope schemas from the
      core's answer and an editor completes keys from them.

- [ ] Key sharing between two local accounts by file export and import,
      testing trust labelling, strict-mode decryption and backup upload.
      Settles Q9 and Q10.

## Done

- [x] The `kyubi-tor` helper with per-account SOCKS credentials, and a
      matrix-sdk client logging in through it, including an onion
      homeserver (Q14) (M4, 2026-12-01). Shipped: the helper
      (`tor/kyubi-tor`: protocol v1 with `add_client`'s slot kind, one
      `isolated_client()` per slot behind the verified `kyubi-socks`
      handshake, bootstrap events, `remove_client` closing a slot's
      streams); the supervisor and connect gate in `kyubi_net::tor` and
      `kyubi_net::ConnectGate`, driven by `restart_step`; `kyubi-matrix`
      taking a `tor` account's slots, port and gate from a
      `kyubi_net::tor::TorLease`, the throwaway slot for the login and
      its own slot after; `kyubi-socks`'s property tests with handshakes
      recorded from reqwest; the leak harness's `tor` run through the
      real supervisor with the fake helper; and the end-to-end `tor`
      tier on a private chutney network (D44, D45). Evidence:
      `cargo nextest run -p kyubi-tor` in `tor/`,
      `a_closed_gate_opens_no_connection` in
      `crates/kyubi-net/src/gate.rs`, the supervisor's restart and
      give-up tests with the fake helper in
      `crates/kyubi-e2e/tests/supervisor.rs`, `just leak-test`, and
      `just e2e`, whose run of 2026-12-02 printed
      `RAN tier=tor tests=2`; the one `tor-live` run of 2026-12-02
      printed `RAN tier=tor-live tests=1` (Q14). What is left is the
      open item "The `kyubi-tor` helper and its supervisor, what is left
      after M4".
- [x] IPv4-only `direct` clients
      ([D43](docs/architecture.md#decision-records), M4, 2026-12-01).
      `network.direct.ipv4_only` is registered (application scope,
      default `false`); `kyubi` resolves it at startup and refuses to
      start if it does not resolve; `Manager::with_ipv4_only` and
      `ClientSpec::ipv4_only` pass it to the core's `route` (EG-15); and
      `make_http_client` binds an `Ipv4` permit's client to `0.0.0.0`.
      Evidence: `crates/kyubi-net/tests/family.rs` (the bound client
      refuses `[::1]` and reaches `localhost` over IPv4 only; the
      unbound control reaches `[::1]`) and
      `the_ipv4_only_setting_resolves` in `crates/kyubi/src/main.rs`.
      What is left is the open item above.
- [x] The network-leak harness for D16 and D20, in-process tier (M4,
      2026-12-01). `just leak-test` (`e2e/harness/leak.sh`, and the
      `leak` tier of `just e2e`) runs `crates/kyubi-e2e/tests/leak.rs`:
      `kyubi-leak-probe` logs in, syncs and uploads through kyubi's own
      constructors in a child process with hostile proxy variables set
      by `Command::env`, watched by a recording fake SOCKS5 server, a
      plain listener, an environment-proxy listener and a tripwire
      resolver on Tor clients. Runs: `direct`, two `tor-external`
      accounts, `tor` with the fake helper `kyubi-fake-tor`, every URL
      shape, SOCKS down, and one run with an injected direct request.
      The run of 2026-12-01 printed `verdict=FAIL` for the injected run
      ("plain-listener saw 1 direct connection(s)"), 5 of 5 clean runs
      `PASS`, and `RAN tier=leak tests=6`. What is left is the open item
      "The network-leak harness beyond its in-process tier".
- [x] A `--set <key>=<value>` launch flag that overrides any setting for
      one run (M3, 2026-12-01;
      [D34](docs/architecture.md#decision-records)). `kyubi --set`
      repeats and fills the store's command-line layer (SR-22),
      `--log-filter` is its shorthand, nothing writes it back, and the
      settings editor shows such a value's origin as `command-line`,
      with "overridden by command-line" on the scope it beats. Evidence:
      `crates/kyubi/src/main.rs`'s unit tests, `tests/resolve.rs` in
      kyubi-settings, and `rows_show_values_origins_and_indicators` in
      `crates/kyubi-ui/src/settings_editor.rs`.
- [x] The settings editor's first form (M3, 2026-12-01): a panel per
      context (D11), opened by `workspace::OpenSettings` (`secondary-,`,
      `space o s`), listing every registered setting with its value,
      origin and indicators from `inspect`, editing and resetting in the
      application, profile or account file through `Settings::write`,
      showing `WriteError`s and D40's YAML notice, with roles, labels
      and accessibility IDs on every control and a `settings` model in
      the semantic snapshot. Evidence: the view's unit tests in
      `crates/kyubi-ui/src/settings_editor.rs`, and the GUI tier, which
      edits through the editor with `kyubi-ctl`, checks that the
      application file changed by exactly one value and that the account
      file holds the tag, sees a four-character tag come back from
      `Settings::write` as its `WriteError` with the file unchanged, and
      reads the resolved values, their origins, the refusal of
      `log.filter` in an account file and the tag on the rail from the
      snapshot. What is left is the open item above.
- [x] The `auto` account marker colour as a core decision (M3,
      2026-12-01). `kyubi_core::markers::marker_colour` is proved (MK-1,
      ledger entry "Account markers and selection moves"), and
      `kyubi-ui` draws each marker's swatch from the theme's eight
      account tokens at the position it gives, or at the palette name
      `accounts.marker_color` pins, beside `accounts.marker_tag` or the
      label, both read through the settings store. The navigator's three
      selection moves call `kyubi_core::navigator::move_selection` (NV-1
      to NV-5). Evidence: `Marker::new`'s and `move_in`'s unit tests in
      `kyubi-ui`, and the GUI tier, whose rail shows colours 0 and 1 for
      the two fixture accounts. The theme values are provisional until
      Q117 chooses a design language. The shell passes the registry's
      `order` value, which is the account's position while no account
      can be removed; the open item on removing accounts covers the
      rest.
- [x] `kyubi config check` in the binary (M3, 2026-12-01).
      `kyubi [--data-root <dir>] config check [--format json]
      [--scope <scope>]` loads the store from the configuration
      directory `kyubi_core::dirs::choose_root` picks, without the GUI,
      accounts or network, prints `file:line:column: severity[code]:
      message` lines or JSON, and exits 1 on an error and 2 on a usage
      error. Evidence: `crates/kyubi/tests/config.rs` runs the built
      binary on a file with an error. The rest of `kyubi config` is its
      own open item above.
- [x] YAML edits from the UI under D40 (M3, 2026-12-01). kyubi's own
      editor, `kyubi_settings::yaml::edit`, writes each value's text,
      bounds values with yaml-edit's lexer, deletes exactly a removed
      entry's lines, writes `{}` where a kept container would read as
      null, and refuses edits through anchors, aliases and merge keys
      and files with further documents. Evidence:
      `yaml_edits_keep_meaning_and_comments` (256 cases, `just test`;
      run 8 times in a row without a failure, and it caught a mutation
      that dropped the `{}` and one that ignored the file's indentation
      unit) and the fixed cases in
      `crates/kyubi-settings/tests/it/yaml_d40.rs`
      ([configuration.md](docs/configuration.md#property-tests-and-the-yaml-fallback)).
- [x] Lossless edit adapters for JSONC, TOML and YAML with the property
      test from [configuration.md](docs/configuration.md) (M3,
      2026-12-01). JSONC and TOML: readers into a spanned tree,
      normalisation, the scope answer, schema validation and per-key
      checks with diagnostics (`kyubi_settings::read`), and lossless
      editors (`kyubi_settings::{jsonc, toml}`), tested by
      `jsonc_edits_are_lossless` and `toml_edits_are_lossless` (256
      cases each, `just test`). YAML: Q8 answered no; yaml-edit 0.3.6
      re-indents replaced block sequences, so YAML is read-only, with
      the serde-saphyr reader in `kyubi_settings::yaml` and the failing
      outputs pinned by the `yaml_edit_*` tests
      ([research/yaml-lossless-editing.md](docs/research/yaml-lossless-editing.md)).
      Q118 asks what follows for yaml-edit and
      `settings.new_file_format`.
- [x] An account actor against a local homeserver (M2, 2026-11-30):
      password login, simplified sliding sync, a room list and a
      timeline streamed into GPUI, built through kyubi's own
      constructors (`kyubi_net::make_http_client`,
      `kyubi_matrix::account::build_client`) and reached only through
      `AccountHandle`. Evidence: the T1a tests
      `kyubi_actor_logs_in_sends_and_a_peer_reads_it` and
      `a_peer_message_reaches_kyubis_timeline_rows` against tuwunel
      v2.1.0 (`just e2e`), the T0 tests in
      `crates/kyubi-matrix/tests/account.rs`, and the live `kyubi-ctl`
      run in which the window showed the room list, the timeline and the
      messages. Synapse and continuwuity are an open item above.
- [x] `kyubi logs`, the log outline (D22), M2, 2026-11-30. `kyubi`'s own
      layer redacts every string through `kyubi_core::redact` (tags: a
      keyed BLAKE3 hash under a startup key, D33), drops a dependency
      event's file-and-line name, and stores records in the ring buffer
      (`kyubi_ui::logs`); the filter comes from
      `kyubi_core::logs::choose_filter` (`--log-filter`, `RUST_LOG` in
      development builds, or `log.filter`'s default
      `warn,kyubi=info`). `kyubi logs <file> [--show FIELD]` prints the
      outline of a JSON Lines file, and `kyubi-ctl logs [--since]
      [--show]` that of the running app's ring. Evidence: the unit tests
      in `crates/kyubi/src/logs.rs` (values redacted before storage, no
      value in the outline, `--show` shows one field), the pinned list
      and source walk in `crates/kyubi-matrix/tests/log_events.rs`, and
      `kyubi-ctl logs` in the live run. Left with the settings work:
      writing log files (`privacy.logs.to_file`), and checking emitted
      fields against their declarations for every event.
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
