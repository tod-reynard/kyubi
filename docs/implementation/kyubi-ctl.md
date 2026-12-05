# kyubi-ctl in kyubi

This is the kyubi-specific companion to the generic
[app-automation skill](../../.agents/skills/app-automation/SKILL.md).
The skill says how to drive an application from the shell through its
automation command; this document says what kyubi's command is, what it
can do today, and where its files are. The design is
[testing-and-automation.md, Live automation of the running app](../testing-and-automation.md#live-automation-of-the-running-app)
(D25, D26). Where this document and the skill disagree on a kyubi
matter, this document and that design win.

Status (2026-12-03): every subcommand listed under
[What is built](#what-is-built) is built. Those built before M6 ran
against the live window in M1 to M5. Those M6 added are tested against a
fake endpoint (`crates/kyubi-ctl/tests/ctl.rs`), and on 2026-12-03 `do`,
`keys`, `wait idle` (the new settle), `snapshot --format aria` and
`--panel`, `find`, `screenshot`, `fixture reset` and `replay` ran once
by hand against the live window on the `empty` fixture. `fixture load`,
`peer react` and the peer store have not run against the harness yet.
The rest of the design's list is open in [TODO.md](../../TODO.md) under
"The automation endpoint and `kyubi-ctl`".

## Getting it running

```sh
just e2e-up                      # seed the harness (tuwunel; in WSL2 on Windows)
just automation-build            # kyubi --features automation, and kyubi-ctl
target/debug/kyubi-ctl --instance <yours> launch --fixture default
```

- Run the binary at `target/debug/kyubi-ctl` (`.exe` on Windows), never
  through `cargo run` or `just`. When it is missing, run
  `just automation-build`.
- `--fixture <scenario>` names the seeded scenario (`default` today;
  `empty` needs no homeserver), `--instance <name>` keeps your instance
  apart from other agents' in the same worktree. Every other subcommand
  takes the same two options, or `--data-root <dir>` for a root given
  directly (not with `launch`, which creates its roots under the
  per-user fixture parent in the local data directory).
- `launch` refuses a binary without the endpoint (`NotAutomationBuild`),
  a missing fixture file (`NoHarness`) and a root seeded by an earlier
  run (`StaleFixture`: run `fixture reset`).

## What is built

| Subcommand | Notes |
|---|---|
| `launch [--profile dev\|automation-opt] [--window minimized\|background\|shown]` | Starts a shadow copy of the automation build, minimized by default. A relaunch replaces the instance on the same root. Notes the build it started, for `stale_build` |
| `shutdown` | |
| `actions` | Every registered action and its documentation |
| `do <action> [<json>]`, `--args-file <path>` | Then waits for a frame and idle; `--no-settle`, `--timeout` |
| `keys "<strokes>"` | Through the real keymap; settles as `do` |
| `type <text>`, `--file <path>` | One keystroke per character; settles as `do` |
| `snapshot [--unredacted] [--format json\|aria] [--panel <ref>]` | `aria` puts the tree as text in the `aria` field; `--panel` prints one panel's view model |
| `find <text> [--role <role>] [--unredacted]` | Refs whose name or text contains the text, ignoring case |
| `wait idle [--quiet 50ms]`, `wait text <text>` | `--timeout`, default 30 s |
| `screenshot [<file.png>]` | Windows and macOS (`render_to_image`); fixture automation sessions only |
| `logs [--since <seq>] [--show <field>...]` | The D22 outline |
| `fixture login <role>`, `fixture load <scenario>`, `fixture reset` | `load` checks the seeded scenario and lists its users and rooms; `reset` stops the instance, deletes its root and launches it again |
| `peer <role> send\|wait\|react\|invite\|join\|link <room> [<text>]` | Each peer keeps its session and crypto store in `<root>/peers/<role>/` under a lock; `react` takes `--key`; `join` logs the peer's device out; `link` sends `see <text>` with an HTML `matrix.to` link to the fixture room named `<text>` |
| `replay <file.jsonl> [--stop-on-diff]` | Recordings are in `target/kyubi-ctl/sessions/` |
| `a11y ...` | The accessibility channel; see the subcommand's help |

Roles and room names are the scenario's (`kyubi-a`, `peer-a`,
`general`); the snapshot names objects `acct:<n>`, `room:<k>`,
`msg:<k>`, `pin:<k>` (an entry of a timeline's pinned-events list),
`panel:<view>#<id>`.

## Where it writes

- `target/kyubi-ctl/bin/<profile>/kyubi` and `kyubi.build-id` (the
  SHA-256 `just automation-build` writes) are what `launch` starts and
  compares against.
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
  is committed, and the commit message names the subcommands driven and
  the scenario ([AGENTS.md](../../AGENTS.md#committing)).
