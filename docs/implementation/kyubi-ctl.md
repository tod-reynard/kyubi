# kyubi-ctl in kyubi

This is the kyubi-specific companion to the generic
[app-automation skill](../../.agents/skills/app-automation/SKILL.md).
The skill says how to drive an application from the shell through its
automation command; this document says what kyubi's command is, what it
can do today, and where its files are. The design is
[testing-and-automation.md, Live automation of the running app](../testing-and-automation.md#live-automation-of-the-running-app)
(D25, D26). Where this document and the skill disagree on a kyubi
matter, this document and that design win.

Status (2026-12-06): every subcommand listed under
[What is built](#what-is-built) is built and tested against a fake
endpoint (`crates/kyubi-ctl/tests/ctl.rs`). Two T1b tests in
`crates/kyubi-e2e/tests/gui.rs` drive them against the live window and
the harness: a dev build launched, `fixture load`, `actions`, a login, a
room opened, a message sent and read back, a peer's message, reaction
and store, `do --panel`, the snapshot's narrowing, every `wait`
condition, `keys`, `screenshot` and `logs`; and on the `empty` fixture,
`do` with and without `--no-settle`, `fixture reset` and a `replay` of
the session. `fixture remove` is tested against a stateful fake endpoint
(2026-12-07) and, since 2026-12-13, against the live window in the gui
test
`with_the_account_manager_a_renamed_device_shows_on_the_server_and_removal_signs_it_out`,
which also renames a device through the account manager's dialog and
reads both through `GET /devices` (passed in CI run 49146223911). Two
T1a tests in `crates/kyubi-e2e/tests/scenarios.rs` (2026-12-13) run
`fixture load --seed` beside a running stack and the peer store across
three `peer` calls and a held lock. What was left then has items of its
own since 2026-12-12. The liveness check reads the single-instance lock
since 2026-12-23 (D790). Of the other two, the parse of a ref closed on
2026-12-12 (the owner's answer to Q155 keeps it in `kyubi-ctl`), and the
release check ran locally on 2026-12-14 (checked 2026-12-18).

## Getting it running

```sh
just e2e-up                      # seed the harness (tuwunel; in WSL2 on Windows)
just automation-build            # kyubi --features automation, and kyubi-ctl
target/debug/kyubi-ctl --instance <yours> launch --fixture default
```

- Agents build nothing here
  ([D93](../architecture.md#decision-records)): they take the binary
  from `just ctl-fetch` (next item), or script the session on CI
  ([Anything else on CI](../testing-and-automation.md#anything-else-on-ci)).
  With a local build, run the binary at `target/debug/kyubi-ctl` (`.exe`
  on Windows), never through `cargo run` or `just`. When it is missing,
  run `just automation-build`. `just ctl <args>` runs the same binary
  for people, and `just dev-run [scenario]` builds, seeds the harness if
  no fixture file names the scenario, launches the instance `dev` and
  logs every `kyubi-*` user in.
- Without a local build, on Windows or Linux: start `on-ci.yml` with
  `setup=automation` on the pushed branch, then
  `just ctl-fetch [<commit>]` installs that build in
  `target/kyubi-ctl/bin/dev/` (the app, its build-ID sidecar,
  `kyubi-ctl` and the seeder), `just e2e-up --fetched` seeds the harness
  with that seeder, and the fetched binary runs as
  `target/kyubi-ctl/bin/dev/kyubi-ctl.exe`
  ([testing-and-automation.md, CI-built binaries for live sessions](../testing-and-automation.md#ci-built-binaries-for-live-sessions)).
  A fetched binary finds the worktree it sits in at run time, and the
  fetched app opens its window off the CI runner: its shaders are
  compiled into the binary, not read from the CI runner's cargo registry
  at run time (D86's override from 2026-12-14, tested end to end against
  CI run 49238794224; since [D137](../architecture.md#decision-records),
  2026-12-21, `gpui_renderer_d3d11` does so in every profile).
- `--fixture <scenario>` names the seeded scenario (`default` today;
  `empty` needs no homeserver), `--instance <name>` keeps your instance
  apart from other agents' in the same worktree. Every other subcommand
  takes the same two options, or `--data-root <dir>` for a root given
  directly (not with `launch`, which creates its roots under the
  per-user fixture parent in the local data directory). With none of the
  three, a call takes `KYUBI_DATA_ROOT`, and then the one live instance
  of this worktree (`AmbiguousInstance` lists the candidates when there
  are several). `--pid` picks one process within the chosen root.
- `launch` refuses a binary without the endpoint (`NotAutomationBuild`),
  a missing fixture file (`NoHarness`) and a root seeded by an earlier
  run (`StaleFixture`: run `fixture reset`).

## What is built

| Subcommand | Notes |
|---|---|
| `launch [--profile dev\|automation-opt] [--window minimized\|background\|shown]` | Starts a shadow copy of the automation build, minimized by default. A relaunch replaces the instance on the same root. Notes the build it started, for `stale_build` |
| `shutdown` | |
| `actions [<name>] [--available] [--filter <text>]` | Every registered action: documentation, argument `schema`, the `binding` that runs it from the focused element, and whether it is `available` there now |
| `do <action> [<json>]`, `--args-file <path>`, `--panel <ref>` | Then waits for a frame and idle; `--no-settle`, `--timeout`. `--panel` dispatches along that panel's path and fails with `NotAvailable` when the path lacks the action. Without it the focused element's path is asked, and `NotAvailable` says that nothing there or in the app handles the action (2026-12-23). Answers `Refused` when this action was refused and `Failed` when it did not succeed (a copy the clipboard refused), with the status line's text in a fixture session and a fixed sentence outside one (2026-12-22); never for an earlier action's text or for one that reports a success (2026-12-15). What an account or a server answers later, such as `timeline::CopyPermalink`'s link, comes after the reply, which then says `dispatched`; the status line is in no snapshot, so only `screenshot` shows its text |
| `keys "<strokes>"` | Through the real keymap; settles as `do` |
| `type <text>`, `--file <path>` | One keystroke per character; settles as `do` |
| `snapshot [--unredacted] [--format json\|aria] [--panel <ref>] [--root <ref>] [--depth <n>] [--only tree\|layout\|focus]` | `aria` puts the tree as text in the `aria` field; `--panel` prints one panel's view model; `--root` and `--depth` cut the semantic tree (JSON in `tree`); `layout` drops the view models; `focus` gives the focused panel and group, hint mode, the open dialogs and `blocking` |
| `find <text> [--role <role>] [--unredacted]` | Refs whose name or text contains the text, ignoring case |
| `wait idle [--quiet 50ms]`, `wait text\|gone <text>`, `wait focus <ref>`, `wait layout <text>`, `wait action <name>`, `wait account <ref> <state>`, `wait revision <n>` | `--timeout`, default 30 s; `text` and `gone` read the unredacted snapshot |
| `screenshot [<file.png>]` | Windows and macOS (`render_to_image`); fixture automation sessions only |
| `logs [--since <seq>] [--show <field>...]` | The D22 outline |
| `fixture login <role>`, `fixture remove <account>`, `fixture load <scenario>`, `fixture reset` | `login` logs the role in and, where the fixture holds its recovery key (`kyubi-a`, `kyubi-b`), recovers the device with it (`account_manager::Recover`) before it answers, and records the account's `acct-id` for the user in the root's `fixture-logins.json`; a later `login` of the same user finds that account again by the snapshot's account `id` (protocol 17), since a relaunch restores it, and only waits until it syncs, answering `"existing": true`; it looks only once the app is idle, as a relaunched app lists its restored accounts after its window opens (2026-12-07); `remove` (2026-12-07, protocol 14) removes `acct:<n>` through the account manager's removal dialog, as a user does, with `--forget` for "Forget locally", goes on past the key-loss warning, and answers once the account's state is `removed`; `load` checks the seeded scenario and lists its users and rooms, and with `--seed` (2026-12-13) seeds `e2e/scenarios/<scenario>.toml` on the fixture's homeserver under a new run ID and writes the fixture file over the old one; `reset` stops the instance, deletes its root and launches it again |
| `peer <role> send\|wait\|react\|pin\|invite\|join\|leave\|link\|thread\|name <room> [<text>]` | Each peer keeps its session and crypto store in `<root>/peers/<role>/` under a lock; `react` takes `--key`; `pin` pins the message with `<text>` (2026-12-06); `join` logs the peer's device out; `leave` leaves the room as another client of the user would, then logs out the same way (2026-12-13); `link` sends `see <text>` with an HTML `matrix.to` link to the fixture room named `<text>`; `thread` takes `--root <root text>` and replies with `<text>` in the thread of the message with the root's text, an `m.thread` relation with the reply fallback (2026-12-14); `name` gives the peer the display name `<text>` in that room alone, by its own membership event, as a per-room nickname is set (2026-12-21) |
| `peer <role> cross-sign` | Gives the peer's user a cross-signing identity that signs the peer's device, unless this device already holds the identity's keys (then it answers `created: false`); it takes no room and lasts for the seed, as `verify`'s identity does. Run it before the other side first fetches the peer's keys, before that side sends into a room the two share, so an in-room request the peer sends later decrypts on arrival (Q247; built 2026-12-14, M6 17A) |
| `peer <role> reset-identity` | Replaces that identity with a new one, as somebody does who lost their devices, so that the app says it in the rooms they share (D870); it takes no room (built 2026-12-25) |
| `peer <role> verify <room> [<other role>]` | The peer's whole side of an emoji verification in `<room>`, in one call to start in the background with a `--timeout` of minutes (Q125): with `<other role>` it asks that user and starts SAS once they accept, without it accepts the first request in the room and the SAS the other side starts; it prints the emoji to stderr as one JSON line before it confirms, and answers `verified`, `identity_verified` and the emoji. It first gives the peer a cross-signing identity and marks the room direct in the peer's `m.direct` for every member, both lasting for the seed, so use a room of two. A request that is the peer's first event in the room can be lost on the other side (Q247), so have the peer send a message there first and wait until the other side shows it (built 2026-12-07; `kyubi_e2e_peer::verify`). Run live by two gui tests, one where the app asks and one where the peer does; both passed on Linux and Windows in CI run 49207666917 (2026-12-14). Every `peer` call runs on a thread with an 8 MiB stack, since `peer verify` and `peer send` overflowed Windows' 1 MiB main thread in the debug build (2026-12-14; which futures are deep is inferred, not traced) |
| `replay <file.jsonl> [--stop-on-diff]` | Recordings are in `target/kyubi-ctl/sessions/` |
| `a11y ...` | The accessibility channel; see the subcommand's help |

Every output that came from the app carries `revision` and `frame`
(protocol 7), so calls can be put in order. Roles and room names are the
scenario's (`kyubi-a`, `peer-a`, `general`); the snapshot names objects
`acct:<n>`, `room:<k>`, `msg:<k>`, `pin:<k>` (an entry of a timeline's
pinned-events list), `panel:<view>#<id>`.

## Where it writes

- `target/kyubi-ctl/bin/<profile>/kyubi` and `kyubi.build-id` (the
  SHA-256 `just automation-build` writes) are what `launch` starts and
  compares against. After `just ctl-fetch`, `bin/dev/` also holds
  `kyubi-ctl.exe`, `kyubi-e2e-seed.exe` and `fetched`, the commit they
  were built from. `target/` is the worktree's own: the one above the
  running `kyubi-ctl` (`kyubi_e2e_peer::workspace_root`).
- `target/kyubi-ctl/run/` holds the shadow copies,
  `target/kyubi-ctl/screenshots/` the PNGs, `target/kyubi-ctl/sessions/`
  the recordings, named `<fixture>-<instance>-<started_at>.jsonl` (or
  after the `--data-root` directory's name).
- The instance root holds `harness.json`, `launched.json`, the app's
  data and `automation/` (the discovery file and `launch-stderr.log`,
  the app's stderr).

## Kyubi's traps

- Every automation session is a fixture one by construction (the start
  gate, D26), but `--unredacted`, `logs --show` and `screenshot` are
  still checked on every request and fail with `NotFixtureSession`
  otherwise.
- Never point `--data-root` at a real profile: the endpoint refuses to
  start there, and `fixture reset` refuses `--data-root` altogether.
- A change visible in the UI is checked once in a live session before it
  reaches master, scripted on CI or here from CI's build, and the commit
  message or the report names the subcommands driven and the scenario
  ([AGENTS.md](../../AGENTS.md#committing)).
