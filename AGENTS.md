# Kyubi

Kyubi is a desktop Matrix client being designed in Rust, with a GPUI
interface of tiling panels driven entirely from the keyboard. Several
accounts are live at once, any account can be routed through Tor, and a
small core is formally verified with Verus. The name is the Japanese
*kyūbi*, "nine tails": one fox, many tails, many accounts.

In prose the name is "Kyubi" where sentence case calls for a capital (a
sentence's first word, a heading, a title) and may be "Kyubi" or "kyubi"
elsewhere. Crate names, binaries, paths, identifiers and anything in
code font are always lowercase: `kyubi`, `kyubi-core`.

**The repository holds the design and an empty workspace.** Milestone M0
(2026-11-29) added both Cargo workspaces, every crate in the crate map
(except the per-feature `kyubi-feature-*` crates) as an empty library
with its planned dependencies, and the checks; no feature is implemented
yet. What exists:

| Path | What it is |
|---|---|
| [docs/](docs/README.md) | The design record. Start with [docs/architecture.md](docs/architecture.md): requirements, crate map, glossary, decision records |
| [docs/open-questions.md](docs/open-questions.md) | Every open question, numbered `Q1`, `Q2`, ..., with who can answer it |
| [docs/research/](docs/research/) | The dated research records the design cites. They are frozen evidence and are not maintained |
| [TODO.md](TODO.md) | Planned work, in den's TODO format |
| [docs/milestones.md](docs/milestones.md) | The order of the work: milestones M0 to M6, each with a `/goal`-ready exit condition |
| [.claude/agents/verus-specifier.md](.claude/agents/verus-specifier.md) | The subagent that writes and reviews Verus specifications, frozen before proof work (Fable 5.2 at `xhigh`) |
| [.claude/agents/verus-prover.md](.claude/agents/verus-prover.md) | The subagent for Verus proof work against a frozen spec (Opus 5.5 at `xhigh`) |
| [.agents/skills/](.agents/skills/) | Skills for agents working here (see *Skills*) |
| `Cargo.toml`, [crates/](crates/) | The root workspace: every crate of the crate map except the two in `tor/`, and the vendored `gpui_tokio` |
| [tor/](tor/) | The second workspace (D5): `kyubi-tor` and `kyubi-socks` |
| `rust-toolchain.toml`, `rustfmt.toml`, `clippy.toml`, `tor/clippy.toml`, `deny.toml`, `.cargo/config.toml` | The pinned toolchain (D1), formatter, lint, supply-chain and Cargo settings ([docs/implementation/rust.md](docs/implementation/rust.md)) |
| `lint-canary/` | A crate outside both workspaces that clippy must reject (Q54) |
| `fuzz/` | The fuzz targets, a third workspace on the nightly toolchain (`just fuzz`) |
| `scripts/sweep.py` | Deletes build output cargo no longer uses (`just sweep`) |
| `scripts/quick-target.sh`, `scripts/quick-seed.py` | Name the worktree's own target directory for `just quick`, and seed a new one from the main checkout's registry-crate units; `scripts/quick-target-test.sh` tests both (`just quick-target-test`) |
| `scripts/ctl-fetch.sh` | Installs CI's Windows automation build of a pushed commit for a live session (`just ctl-fetch`; its download untested as of 2026-12-06) |
| `REUSE.toml`, [LICENSES/](LICENSES/) | REUSE licence metadata and texts |
| `.github/workflows/ci.yml` | CI for Windows and Linux (macOS nightly, in `ci-macos.yml`), run by GitHub Actions on every push to `master` and to a `ci/*` branch; its `gate` job decides whether a commit may reach master (see *Committing*) |
| `justfile` | The recipes below (see *Committing*) |
| [LICENSE](LICENSE) | GPL-3.0; kyubi is GPL-3.0-or-later (D21) |
| `.rumdl.toml` | Markdown formatting and lint settings (see *Markdown*) |

This file says how work is done in the repository. What kyubi *is* lives
in `docs/`. Where the two disagree on a matter of design,
`docs/architecture.md` decides.

## Before changing anything

Read [docs/architecture.md](docs/architecture.md) in full, then the
design document for the area you are touching. It is listed in the
architecture's requirements table. Use the glossary's terms with the
glossary's meanings. They are what the decision records, the skills and,
later, the code's names are built on. Writing "pane" where the glossary
says "panel", or "profile" for what it calls a "scope", makes the next
reader guess.

Before starting implementation work, find its milestone in
[docs/milestones.md](docs/milestones.md) and check that the questions it
needs answered are answered. Before planning work that may already be
recorded, search `TODO.md` and `docs/open-questions.md` for the feature
and related terms. Read the matching entries and the documents they
link. They carry requirements, prior decisions and unanswered questions
that the request may not repeat. The user's current request takes
precedence over a recorded plan. Say so when it overrides one.

## Changing the design

- **Decisions are records.** A decision that code will depend on gets a
  `D`-record in
  [architecture.md](docs/architecture.md#decision-records), with its
  status (*accepted* or *proposed*) and its reason. To change one, mark
  it superseded and add a new record that says what changed and why.
  Never rewrite an accepted record in place. The old reasoning is what a
  later reader needs, in order to know whether the reason still holds.
- **Questions go in one place.** A question the design cannot answer yet
  gets the next free `Q` number in
  [open-questions.md](docs/open-questions.md), under who can answer it:
  the user, a test, or upstream. The documents link to that number
  rather than restating the question. Answering one means recording the
  answer with its date, updating every document that linked to it, and
  turning it into a decision record if code will depend on it.
- **Status words mean one thing.** *Decided* is backed by an accepted
  D-record. *Proposed* is a recommendation not yet depended on. *Open*
  has a Q-number. *Verified* means proved by Verus. A passing test is
  *tested*, never *verified*.
- **A change to a name in the glossary or the crate map** is a change to
  architecture.md first, then to every document and skill that uses the
  name, in the same commit.
- **Research records are not edited.** They are the evidence as it stood
  on their date. New research goes in a new dated file under
  `docs/research/`, and the design documents cite it.

## Evidence

Version numbers, API names, spec text and MSC states change weekly in
this stack. GPUI ships weekly snapshots, matrix-sdk breaks every two to
three months, Verus releases weekly, and arti releases monthly. Treat
recall as stale:

- Check a crate's version, date, licence and MSRV against the crates.io
  API (`https://crates.io/api/v1/crates/<name>`). Check an API against
  its source at the version you depend on, on docs.rs or upstream. Once
  code exists, check it against the locked source under the cargo
  registry.
- Check spec and MSC claims against spec.matrix.org and the
  matrix-spec-proposals repository. An MSC being "merged" does not put
  it in a released spec version.
- Write the date beside every version or status claim in a design
  document, and link its source. Say which claims rest on inference or a
  search snippet rather than a read source.
- GPUI's own documentation is partly stale, and the `gpui` 0.2.2 crate
  on crates.io is not what kyubi builds on
  ([D2](docs/architecture.md#decision-records)). Read the pinned
  snapshot's source.

## Rules that bind from the first line of code

These are design decisions, stated here so they are not lost before the
code that enforces them exists. Each one links to its record.

- **Licence** ([D21](docs/architecture.md#decision-records)). Kyubi is
  GPL-3.0-or-later. GPL-3.0-or-later and permissive code may be reused:
  keep its copyright and licence notices, and record where it came from
  (crate, commit, path) in a comment at the top of what you adapt. AGPL
  code (Rivet) may be reused the same way and keeps its AGPL notice.
  Never use GPL-2.0-only code.

<!-- REUSE-IgnoreStart -->

- **Copyright notices.** The copyright holder is "The Kyubi
  contributors". Every source file kyubi's own contributors write starts
  with the two REUSE/SPDX lines in its comment syntax:
  `SPDX-FileCopyrightText: <year> The Kyubi contributors` and
  `SPDX-License-Identifier: GPL-3.0-or-later`. A file adapted from
  elsewhere keeps its original copyright line and licence identifier,
  adds kyubi's line beneath them if kyubi changed it, and records its
  origin. Never put a person's name in a notice. Every crate's manifest
  says `license = "GPL-3.0-or-later"`, except vendored code, which keeps
  its own licence.

<!-- REUSE-IgnoreEnd -->

- **Logs are read by outline**
  ([D22](docs/architecture.md#decision-records), proposed). Debug from
  `kyubi logs`, which shows event names and field names and types, never
  values. Read a value only by name and only with the user's permission
  for the task. New log events get written-out names that a test pins.
- **No identifiers where they do not belong.** MXIDs, room IDs,
  homeserver names, tokens and message content never appear in file
  names, keyring entry names, log lines, tracing span names and fields,
  panic or error messages, or test fixture names drawn from real
  accounts. Event IDs count too. Accounts are named by their `acct-id`.
- **Nothing on the wire names kyubi**
  ([D23](docs/architecture.md#decision-records)). Kyubi passes for a
  plain matrix-rust-sdk client. The User-Agent is the SDK's own default,
  no device display name is sent, OAuth metadata is minimal, and no
  kyubi-specific event type, account-data type or unstable identifier is
  sent by default. Never put "kyubi" in a header, a device name, OAuth
  metadata or anything else that leaves the machine.
- **Nothing leaves without review**
  ([D16](docs/architecture.md#decision-records)). Before adding anything
  that contacts a host other than the account's own homeserver, or sends
  new content or metadata off the machine, pass the third-party egress
  review in [privacy-and-security.md](docs/privacy-and-security.md) and
  add the path to its egress inventory. Calls, link previews, GIFs, maps
  and anything that opens a socket count. So do attachments and
  generated message text. The real address behind a VPN or Tor (WebRTC
  ICE candidates, IPv6, DNS, UDP) is part of the review.
- **One network constructor**
  ([architecture](docs/architecture.md#shape-of-the-system)). Only
  `kyubi-net` builds a `reqwest::Client`. Only one function in
  `kyubi-matrix` builds a `matrix_sdk::Client` (proposed:
  `kyubi_matrix::account::build_client`), and it always passes the
  `kyubi-net` client through `.http_client(..)`. A third site is a
  design change. GPUI's HTTP client stays `NullHttpClient`: never call
  `Application::with_http_client`. Media reaches `img()` as bytes, never
  as an `mxc://` or `https://` string. The sanctioned sites are in
  [docs/implementation/rust.md](docs/implementation/rust.md#sanctioned-sites).
- **No implicit network configuration**
  ([D20](docs/architecture.md#decision-records)). Every
  `reqwest::Client` gets exactly one `Proxy::all` (the account's SOCKS
  endpoint, or the proxy URL the user entered) or `.no_proxy()`. Never
  take a proxy, resolver or route from the environment or the operating
  system. An environment variable such as `TOR_SOCKS_HOST` may pre-fill
  onboarding, never change a running account.
- **Tor fails closed** ([D6](docs/architecture.md#decision-records)).
  For a `tor` or `tor-external` account an unreachable bridge is an
  error the user sees. Nothing retries over another route, and no error
  path builds a different client.
- **Two workspaces stay apart**
  ([D5](docs/architecture.md#decision-records)). Never add matrix-sdk,
  matrix-sdk-sqlite or anything else that pulls rusqlite 0.41 to `tor/`,
  and never add arti-client or a `tor-*` crate to the root workspace.
- **Logic goes in the verified core**
  ([D15](docs/architecture.md#decision-records)). Before writing a
  function in a shell crate, ask whether it could be written over plain
  data once its inputs were converted. If so, it belongs in
  `kyubi-core`, inside `verus!`, with `ensures` clauses that state its
  property. The shell converts inputs, calls the core and carries out
  the answer. Exceptions are the listed classes in
  [verification.md](docs/verification.md). Convenience is not one of
  them.
- **Shells are sans-IO** ([D18](docs/architecture.md#decision-records)).
  Async code keeps every `.await`, task, timeout and library call. The
  logic between two awaits is a synchronous step function from (input,
  state) to (next state, actions). A decision written inside an
  `async fn` is a defect.
- **Accounts are not linked by timing**
  ([D11](docs/architecture.md#decision-records), proposed). No action
  fans out to several accounts at the same moment. A deliberate
  multi-account action takes per-account jitter from the core's
  schedule.
- **Room keys never move between own accounts**
  ([D46](docs/architecture.md#decision-records)). Another account's keys
  are used only to decrypt locally, through that account's own client,
  within one profile (the key pool, under the core's `KeyPoolPermit`).
  Never export a key to, import one into, or send one to another local
  account, and never send anything between them over Matrix: no
  to-device messages, key requests or `m.forwarded_room_key`. MSC4268
  history sharing on invite is the one exception. Replying to, quoting
  or reacting to a pooled message asks the user first.
- **The workspace is core data**
  ([D8, D17](docs/architecture.md#decision-records)). Regions, layout
  trees, panel membership, dock state and links live in `kyubi-core`. A
  layout change is a core edit, and `kyubi-ui` reconciles GPUI entities
  from it. Never keep them in a GPUI entity or in gpui-component's dock
  types
  ([docs/implementation/gpui.md](docs/implementation/gpui.md#the-workspace-and-its-docks)).
- **Every panel has a context**
  ([D11](docs/architecture.md#decision-records), proposed). Actions,
  settings lookups, receipts and typing take their account from the
  focused panel's context, never from a "current account" global. Focus
  moves only on user action.
- **Views reach accounts only through `AccountHandle`**
  ([architecture](docs/architecture.md#runtimes-and-threads)). No view
  holds a `matrix_sdk::Client`, a tokio handle or an SDK stream.
- **One GPUI** ([D2](docs/architecture.md#decision-records), proposed).
  Every crate uses the workspace's `gpui` alias, and only `kyubi-ui`
  depends on gpui-component and gpui-base
  ([docs/implementation/gpui.md](docs/implementation/gpui.md#pins-and-the-one-gpui)).
- **Every behaviour is a named action**
  ([D25](docs/architecture.md#decision-records)). Every click, drag and
  hover affordance is also a GPUI action with a key binding, listed in
  the palette and reachable through `kyubi-ctl do`. A new control ships
  with its action in the same change.
- **Views are readable without pixels**
  ([D25](docs/architecture.md#decision-records)). Every structural
  control carries a role, a label and an `accessibility_id` from the
  scheme in [ui-and-keyboard.md](docs/ui-and-keyboard.md#accessibility),
  and each panel's view model implements `Snapshot`. Neither carries a
  Matrix identifier.
- **Every verification attempt is recorded**
  ([D18](docs/architecture.md#decision-records)). Kyubi is an experiment
  in how far AI-written Verus proofs reach in a practical application.
  Work that verifies a component or a verified island, or tries to and
  fails, adds its entry to
  [docs/verification-ledger.md](docs/verification-ledger.md) in the same
  commit. Record failures and human help as plainly as successes. The
  entries are the experiment's result.
- **The verified core stays pure and properly verified.** `kyubi-core`
  gets no I/O, no async, and no dependency other than `vstd`. `assume`,
  `admit`, `external_body` and `assume_specification` live only in its
  one `#[verus::trusted]` module, and additions there need the user's
  review. A trivially true `ensures`, a weakened postcondition, or logic
  moved out of `verus!` to escape a proof is a defect. Leave a proof you
  cannot finish as an open, failing item, and say so.

## TODOs

`TODO.md` holds planned work. Write each open item as `- [ ]` under a
topic. Say what the problem is, what the intended outcome is, and what
would show it done. Link the design document or Q-number rather than
copying its text. Distinguish proposals, implemented behaviour, tests
and live checks, and date measurements. When work finishes, verify it
against the code and its checks. Then move the whole item, with its
nested text, to `## Done` at the end of the file, marked `- [x]`, with
what shipped and where its evidence is. Partial work stays open and says
what is left.

Unfinished code is an open `TODO.md` item, never a `todo!()`,
`unimplemented!()` or placeholder `panic!`; the code that is there
returns a real error. A `TODO` comment in code names its TODO.md item or
Q-number.

## Committing

Commit your own finished work without waiting to be asked. CI on GitHub
is the gate ([D72](docs/architecture.md#decision-records)): master only
ever receives a commit whose CI run passed, and this machine runs only
the cheap checks. Building GPUI, matrix-sdk and arti here takes tens of
minutes and fills the disk; GitHub Actions is free for this public
repository and has warm caches.

**Where you work.** When your delegation gives you a git worktree of
your own, work and commit there. Otherwise commit on the branch that is
checked out. Other agents may be working in the same tree at the same
time.

**Before every commit**, run `just fmt`, then:

- **Documentation only**: a commit that touches nothing but Markdown
  (`docs/`, `TODO.md`, this file, the skills), research records, and the
  HTML, CSS, SVG, images and scripts under `docs/`. Run `just md-check`,
  `just skills-check` and `just reuse`. CI still runs every job on it:
  two documents are read by a test (`docs/implementation/rust.md` and
  `docs/privacy-and-security.md`, through kyubi-e2e's inventory test).
- **Everything else** runs `just quick`: those three, the Rust format
  check, clippy on both workspaces with warnings denied, `just verify`
  and `just erasure`. Clippy and Verus build into the worktree's own
  `target/quick`, never one another worktree builds into: a shared one
  answers one worktree's check from another's build. The first run in a
  new worktree seeds it with the main checkout's units of the registry
  crates and builds kyubi's own (Q156). Nothing links GPUI or matrix-sdk
  and no test runs.
- When unsure which applies, run `just quick`. The commit message names
  the checks that ran locally.

**Landing a commit on master.** Name the task with a short lowercase
slug (`a-z`, `0-9`, `-`). Then:

1. Push the commit to the scratch branch `ci/<task>` by refspec, without
   creating a local branch:
   `git push origin <sha>:refs/heads/ci/<task>`. Agents may push `ci/*`
   branches without asking. Several commits may go in one push; CI
   checks the tip.
2. Wait for every workflow run that push started:
   `gh run list --commit <sha> --branch ci/<task>`, then
   `gh run watch <id> --exit-status` for each, in the background. ci.yml
   and codeql.yml always run; release-check.yml, fuzz.yml and
   a11y-linux.yml run when the commit touches their paths. Every run
   must conclude `success`; ci.yml's `gate` job is the check a ruleset
   on master is to require once a test push has confirmed it (not on as
   of 2026-12-07).
3. If a run fails, read `gh run view <id> --log-failed`, fix the cause
   in a new commit, push to the same `ci/<task>` and wait again. A
   failure in a test the change cannot reach may be a flake: rerun the
   failed jobs once (`gh run rerun <id> --failed`) and report it; a
   second failure is a failure.
4. When every run passed, `git fetch origin master`. If `origin/master`
   is an ancestor of your commit, push the same commit to master, a
   fast-forward: `git push origin <sha>:refs/heads/master`. Then delete
   the scratch branch: `git push origin --delete ci/<task>`.
5. If master moved meanwhile, rebase your own commits that have not
   reached master onto `origin/master`, run the local checks again if
   the rebase changed anything, push the result to `ci/<task>`
   (replacing it with `--force` is allowed there, on your own
   `ci/<task>` only) and go back to step 2.

Never push to master a commit whose runs have not all passed, never
force-push master, and never push to another agent's `ci/*` branch. The
details, and how a docs-only commit fares, are in
[testing-and-automation.md, What an agent runs before committing](docs/testing-and-automation.md#what-an-agent-runs-before-committing).

**What still runs locally**, and when:

- `just check` only to reproduce a CI failure whose log does not explain
  it. CI runs its lint, test and verify jobs on Linux and Windows.
- `just e2e` and its tiers when the work is on the harness itself, or on
  what CI does not run: the `tor` tier (CI finds no tor runtime and
  skips it, as of 2026-12-06), so a change that touches Tor runs
  `just e2e --tier tor` here; the `a11y` tier over UIA on Windows; the
  OS-level leak tier; and `--tier tor-live` (only with the user's
  go-ahead for that run, D44). CI's gate runs mock, real and leak, and
  the gui tier under Xvfb (`gui-linux`, since 2026-12-07); the gui tier
  in WSL2 on Windows (`gui-windows`) runs as a trial that does not gate
  yet.
- A live session with `kyubi-ctl` for a change visible in the UI (see
  below), from the binaries CI built for the pushed commit.
- `just leak-test` after a change to `kyubi-net`, `kyubi-matrix`'s
  client construction or anything that opens a connection, and
  `just fuzz <target> 60` for a parser change, where the machine allows;
  CI runs the in-process leak tier and the fuzz smoke runs as well.

What the recipes do:

- `just fmt` formats Rust in both workspaces (verusfmt inside `verus!`,
  rustfmt elsewhere) and every Markdown file, and refreshes the skill
  mirror.
- `just quick` runs `md-check` (rumdl), `skills-check`, `reuse` (REUSE
  compliance), `fmt-check`, then clippy on both workspaces with warnings
  denied, `verify` (`cargo verus verify` with `--no-cheating` and the
  API-safety check on `kyubi-core` and `kyubi-socks`, and on the island
  crates `kyubi-settings` and `kyubi-media`) and `erasure` (plain
  `cargo build` of both verified crates), all in the worktree's own
  `target/quick` (`scripts/quick-target.sh`; `KYUBI_QUICK_TARGET` names
  another), which a new worktree's first run seeds from the main
  checkout's units of the registry crates, never its units of kyubi's
  crates (`scripts/quick-seed.py`), and which it sweeps first once a
  day. A cold run took about the time and space recorded in
  [testing-and-automation.md](docs/testing-and-automation.md#what-an-agent-runs-before-committing).
  `just quick-target-test` shows, in a throwaway repository, that a
  shared directory gives one worktree another's result, and that the
  worktree's own directory, seeded or not, does not; CI's verify jobs
  run it.
- `just check` runs, in order: `sweep` (deletes build output in
  `target/`, `tor/target/` and every worktree's `target/quick/` that no
  command has used for 72 hours, under cargo's own lock), `md-check`,
  `skills-check`, `reuse`, `fmt-check`, `lint` (the lint canary, then
  clippy and rustdoc on both workspaces with warnings denied), `deny`
  (cargo-deny on both), `test` (nextest, with insta snapshots checked
  through `cargo insta test`, and doctests, on both), `verify` and
  `erasure`. Each recipe also runs alone, as `just lint` and so on. A
  cold run builds GPUI, matrix-sdk and arti, which takes several tens of
  minutes and about 10 GB of disk.
- `just e2e` runs the end-to-end tiers outside `just check`: T0 against
  a mock server, T1a against a throwaway tuwunel that it starts on
  loopback, and T1b, which builds the automation binaries (as
  `just automation-build` does) and drives the real window, minimized,
  through `kyubi-ctl`, then the `a11y` tier, which reads the live
  window's accessibility tree through `kyubi-ctl a11y` and needs a
  desktop but no homeserver, then the leak tier (T3), then the `tor`
  tier, where an account logs in through the real `kyubi-tor` helper on
  a private Tor network that chutney runs beside tuwunel. On Windows
  tuwunel, tor and chutney run in the WSL2 distribution `kyubi-harness`;
  `just e2e-setup` installs them there. Each tier prints `RAN`,
  `SKIPPED` or `FAILED`; `just e2e --tier mock` or `--tier real` runs
  one tier alone. `just e2e --tier tor-live` puts the helper on the
  public Tor network; it never runs unless named, and only with the
  user's go-ahead for that run (D44). `just e2e-up` and `just e2e-down`
  start and stop a seeded server for `kyubi-ctl` sessions
  ([docs/testing-and-automation.md](docs/testing-and-automation.md#a-throwaway-local-homeserver)).
- `just ctl-fetch [<commit>]` downloads the Windows automation build CI
  made for a pushed commit (HEAD by default) and installs it in
  `target/kyubi-ctl/bin/dev/`, where `kyubi-ctl launch` takes it, with
  `kyubi-ctl.exe` and the seeder beside it; `just e2e-up --fetched`
  starts the harness with that seeder, so a live session needs no local
  build
  ([docs/implementation/kyubi-ctl.md](docs/implementation/kyubi-ctl.md)).
  Status, 2026-12-06: installing from a local directory
  (`scripts/ctl-fetch.sh --from <dir>`) was tested end to end; the
  download has not run, since no CI run has made the artifact yet.
- `just leak-test` runs the network-leak harness: kyubi's account path
  in a child process under hostile proxy variables, watched by a fake
  SOCKS recorder and listeners that must see nothing. It prints each
  run's verdict and exits 0 only when every clean run passes and the run
  with an injected direct request is caught
  ([docs/testing-and-automation.md](docs/testing-and-automation.md#11-the-network-leak-harness)).
- `just test-ui` runs the tests of `kyubi-ui` and the feature crates,
  where the `#[gpui::test]` view tests live; `SEED` and `ITERATIONS`
  pass through. `just snapshots` lists the insta snapshots a run left
  pending. Read each diff and justify it in the commit before accepting
  it with `cargo insta review`; never accept blindly.
- `just fuzz [<target>|all] [seconds]` runs the fuzz targets in `fuzz/`
  through cargo-fuzz on the nightly toolchain, 60 seconds each by
  default, and is not part of `just check`
  ([docs/testing-and-automation.md](docs/testing-and-automation.md#8-fuzzing)).

Do not document a recipe here before it runs. The extra checks for
network, parser, UI, verification and logging changes, and how to check
UI work against the live app with `kyubi-ctl` (D25), are in
[docs/testing-and-automation.md](docs/testing-and-automation.md#what-an-agent-runs-before-committing).

**Which paths a commit holds.** Do not create, switch or delete local
branches, and do not stash, reset or rewrite history unless the user
asks; the scratch branches `ci/<task>` above, pushed by refspec, and the
rebase of your own commits that have not reached master are the
exceptions. Never run `git checkout -- <file>` or `git restore` on a
file you did not create: it discards other agents' uncommitted work.
Commit only the paths your task changed, named on the commit after `--`,
from a list you kept while editing. Never take that list from
`git diff --name-only`. A new file needs `git add -- <path>` first.
Inspect the diff of shared files before naming them, especially
`docs/architecture.md`, `docs/open-questions.md`, this file and
`TODO.md`. If someone else's change is in a file you need to commit,
stage only your hunks and commit without a pathspec after checking
`git diff --cached`.

One commit per coherent change. A design change and the documents and
skills it touches go together. The subject is imperative and specific.
The body says why, and what was checked. A change to a skill or to this
file names the agent behaviour it is meant to change. Never commit
secrets, personal information, or local paths that contain a username.

End every agent-authored commit message with a `Co-Authored-By:` trailer
naming the model in human-readable form and its provider's `noreply`
address, such as
`Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` or
`Co-Authored-By: Gemini 4 Neon <noreply@google.com>`. When a subagent or
delegated model contributes substantially to the commit (for example
`verus-prover`), add a `Co-Authored-By:` trailer for it too, without
duplicating a model already listed. Preserve the configured Git author
and committer identity; attribute agents only in trailers.

The remote is `origin`, on GitHub (since 2026-12-02). Pushing a `ci/*`
branch, and moving master to a commit whose runs all passed, need no
one's go-ahead. Pushing any other branch, force-pushing anything but
your own `ci/<task>`, and rewriting history that has reached master each
wait on the user's go-ahead.

## Markdown

Every Markdown file is formatted and linted by rumdl. The version is
pinned in the `justfile` and run through `uvx`, so nothing needs
installing beyond uv. Its settings live in `.rumdl.toml`: prose wrapped
to 72 columns, dashes for bullets, asterisks for emphasis. Tables, code
blocks and headings are not wrapped.

Write Markdown however is convenient and let `just fmt` wrap it. Do not
hand-wrap to some other width, and do not turn a rule off in a file to
make `just check` pass. If a rule is wrong for the repository, change
`.rumdl.toml` in its own commit and say why. Formatting a research
record is not editing it, but its wording stays as it was. Check with
`uvx rumdl@<version> rule <id>` what a rule does before relying on
recall. rumdl adds rules and options often.

## Skills

`.agents/skills/` is canonical. `.claude/skills/` is a byte-for-byte
copy, kept so Claude Code discovers the skills natively. Edit only
`.agents/skills/`, then run `just sync-skills`. `just check` fails when
the two differ.

The skills are project-neutral. They carry technical know-how about
Rust, Verus, GPUI and matrix-sdk and are shared with other repositories.
Kyubi's choices for each technology (pins, crate placement, names,
setting keys, the value it picks where a skill offers options, and the
traps only kyubi has) are in a companion document under
[docs/implementation/](docs/implementation/). Whenever you load a skill,
read its companion too. On a kyubi matter the companion and the design
records it links win over the skill. On what a library does, the pinned
source wins. Kyubi facts go in the companion, never back into a skill.

| Skill | Companion | Use it when |
|---|---|---|
| `rust` | [rust.md](docs/implementation/rust.md) | Writing, reviewing or configuring any Rust in kyubi: the house style and its formatter and lint settings, modern idioms, library choices, errors, async, tests, dependencies, security, logging, Windows |
| `verus` | [verus.md](docs/implementation/verus.md) | Writing or changing specs, proofs or exec code in a verified crate (`kyubi-core`, `kyubi-socks`), or debugging a verification failure |
| `gpui` | [gpui.md](docs/implementation/gpui.md) | Writing or changing GPUI views, actions, key bindings, focus, lists, text input, themes, accessibility or UI tests in `kyubi-ui` and feature-module views |
| `app-automation` | [kyubi-ctl.md](docs/implementation/kyubi-ctl.md) | Running, checking or debugging a change in the live app with `kyubi-ctl`: launching an instance on the harness, snapshots, actions, waiting for idle, peers, screenshots and replaying a recorded session |
| `matrix-sdk` | [matrix-sdk.md](docs/implementation/matrix-sdk.md) | Code that drives `matrix_sdk::Client`: sync, timelines, threads, spaces, encryption, key sharing, custom events and MSCs, or Matrix transport and Tor |

The companions describe intended conventions while the code does not yet
exist. Once code exists and disagrees with a companion or a skill, the
code and the design documents are the evidence. Fix whichever is wrong,
in the same commit as the change that exposed it. A skill updated from
outside kyubi is checked against its companion in the same commit: a
changed default in a skill does not change kyubi until the companion
says so. A version bump of a stack a skill covers re-reads every API the
skill and its companion name at the new version, and updates both in the
same commit.

## The toolchain

The workspace pins Rust 1.100.0 in `rust-toolchain.toml`, the toolchain
of the pinned Verus release
([D1](docs/architecture.md#decision-records)). Rust 1.90 cannot build
matrix-sdk 0.20. The development machine has the tools installed
([Q3](docs/open-questions.md#for-the-user), 2026-11-29):

- Rust 1.100.0 through rustup, with rustfmt and clippy;
- the Verus release `0.2026.11.22.1ce6a59` and its Z3, on the user's
  PATH;
- cargo-deny, cargo-nextest, cargo-vet and verusfmt at the versions in
  [docs/dependencies.md](docs/dependencies.md), installed as prebuilt
  binaries with cargo-binstall;
- the Visual Studio 2022 Build Tools with the C++ workload;
- NASM 3.02 through Scoop, for aws-lc-sys
  ([Q29](docs/open-questions.md#for-the-user), 2026-11-29);
- cargo-insta 1.49.0 and cargo-fuzz 0.13.2 through cargo-binstall, and a
  Rust nightly toolchain through rustup for cargo-fuzz alone
  (2026-12-06, the versions in
  [docs/dependencies.md](docs/dependencies.md)). The workspace still
  builds with the pinned 1.100.0; only `cargo +nightly fuzz` uses
  nightly.

Do not install other versions over them. Installing anything not listed
here (kani-verifier, a second nightly) waits on the user's go-ahead. A
dependency change is one commit: the manifest, the lockfile and its row
in [docs/dependencies.md](docs/dependencies.md). `[patch.crates-io]`
entries and git dependencies need a D-record. A version bump goes
through dependencies.md and D1 like any other dependency change.
[docs/dependencies.md](docs/dependencies.md) records every planned
dependency with its version and date.
