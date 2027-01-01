# Kyubi

Kyubi is a desktop Matrix client in Rust, with a GPUI interface designed
for mouse and keyboard alike, multiple live accounts at once, optional
per-account Tor routing, and a Verus-verified core. The name is Japanese
*kyūbi*, "nine tails": one fox, many tails, many accounts.

In prose the name is "Kyubi" where sentence case requires a capital and
"Kyubi" or "kyubi" elsewhere. Crate names, binaries, paths, identifiers
and anything in code font are always lowercase (`kyubi`, `kyubi-core`).

This file states how work is done in the repository; what kyubi *is*
lives in `docs/`. Where the two disagree on design,
[docs/architecture.md](docs/architecture.md) decides. Operational
reference — the full repository map, `just` recipe catalogue, local-only
test tiers, skill-companion table and installed toolchain inventory —
lives in [docs/development.md](docs/development.md).

**Keep this file at or under 22,000 bytes.** Antigravity cuts rule files
at 24,000 bytes. `just md-check` fails if it exceeds 22,000 bytes. Keep
only binding rules, workflow gates and pointers here; reference detail
goes in [docs/development.md](docs/development.md) or the relevant
design document.

Key entry points:

| Path | What it is |
|---|---|
| [docs/architecture.md](docs/architecture.md) | Requirements, crate map, glossary, decision records (`D1`…) |
| [docs/open-questions.md](docs/open-questions.md) | Open questions (`Q1`…), grouped by who can answer them |
| [docs/milestones.md](docs/milestones.md), [TODO.md](TODO.md) | Milestones M0–M7 and planned work |
| [docs/development.md](docs/development.md) | Repository map, `just` recipes, local checks, skills table, toolchain |
| [.agents/agents/](.agents/agents/) | `verus-specifier`, `verus-prover`, `verus-auditor` (D89), `shell-reviewer` (D90, D195); synced to `.claude/agents/` and `.codex/agents/` |
| `Cargo.toml`, [crates/](crates/), [tor/](tor/) | Root workspace and separate `tor/` workspace (`kyubi-tor`, `kyubi-socks`, D5) |

## Before changing anything

Read [docs/architecture.md](docs/architecture.md) in full, then the
design document for your area (listed in its requirements table). Use
the glossary's terms with the glossary's meanings ("panel", not "pane";
"scope", not "profile").

Before implementing, check the milestone in
[docs/milestones.md](docs/milestones.md) and confirm its prerequisite
questions are answered. Before planning work, search [TODO.md](TODO.md)
and [docs/open-questions.md](docs/open-questions.md) and read linked
docs. The user's request wins over a recorded plan; say so when it does.

## Changing the design

- **Decisions are records.** Any decision code will depend on gets a
  `D`-record in
  [docs/architecture.md](docs/architecture.md#decision-records) with
  status (*accepted* or *proposed*) and reason. Never rewrite an
  accepted record in place; mark it superseded and add a new record.
- **Questions go in one place.** Unanswered design questions get the
  next free `Q` number in
  [docs/open-questions.md](docs/open-questions.md) (under user, test or
  upstream); documents link the number rather than restating it.
  Answering one records the dated answer, updates linking docs, and adds
  a D-record if code will depend on it.
- **Status words mean one thing.** *Decided* = accepted D-record.
  *Proposed* = recommendation not yet depended on. *Open* = has a
  Q-number. *Verified* = proved by Verus (passing tests are *tested*,
  never *verified*).
- **A new or moved setting** follows
  [these steps](docs/configuration.md#where-a-setting-goes).
- **Glossary or crate-map renames** update `docs/architecture.md` first,
  then every doc and skill using the name, in the same commit.
- **Research records are frozen.** Never edit files in
  [docs/research/](docs/research/); add a new dated file there instead.

## Evidence

This stack moves fast (GPUI weekly, matrix-sdk every 2–3 months, Verus
weekly, arti monthly). Treat recall as stale:

- Check crate versions, dates, licences and MSRV via
  `https://crates.io/api/v1/crates/<name>`, and check APIs against the
  locked source in the cargo registry (or docs.rs/upstream before
  locking).
- Check spec/MSC claims against spec.matrix.org and
  `matrix-spec-proposals`; a merged MSC is not in a released spec.
- Date every version/status claim in design docs; link its source. Mark
  claims from inference or search snippets.
- Kyubi uses crates.io `gpui` 0.3 (D137); read the pinned release's
  source, not older docs.rs pages.

## Rules that bind from the first line of code

- **Licence** ([D21](docs/architecture.md#decision-records)). Kyubi is
  GPL-3.0-or-later. Reuse GPL-3.0-or-later, permissive, or AGPL (Rivet)
  code only with original copyright/licence notices kept and origin
  (crate, commit, path) recorded at the top. Never use GPL-2.0-only.

<!-- REUSE-IgnoreStart -->

- **Copyright notices.** Holder is "The Kyubi contributors". Every
  contributor-written source file starts with
  `SPDX-FileCopyrightText: <year> The Kyubi contributors` and
  `SPDX-License-Identifier: GPL-3.0-or-later` in its comment syntax.
  Adapted files keep original notices, add kyubi's line beneath if
  modified, and record origin. Never put a person's name in a notice.
  Manifests set `license = "GPL-3.0-or-later"` except vendored crates.

<!-- REUSE-IgnoreEnd -->

- **Logs are read by outline**
  ([D22](docs/architecture.md#decision-records), proposed). Debug from
  `kyubi logs` (event names and field names/types, never values). Read
  values only by name with the user's permission. Logs of a fixture
  automation session (`kyubi-ctl logs --show FIELD`) and of the test
  harness hold synthetic data: read their values without asking. Pin new
  log event names in tests.
- **No identifiers where they do not belong.** MXIDs, room IDs, event
  IDs, homeserver names, tokens and message content never appear in file
  names, keyring entries, log lines, tracing spans/fields, panic/error
  messages, or fixture names drawn from real accounts. Name accounts by
  `acct-id`.
- **Nothing on the wire names kyubi**
  ([D23](docs/architecture.md#decision-records)). Present as a plain
  matrix-rust-sdk client: SDK default User-Agent, no device display
  name, minimal OAuth metadata, and no kyubi-specific event types,
  account data or unstable identifiers by default.
- **Nothing leaves without review**
  ([D16](docs/architecture.md#decision-records)). Any code contacting a
  host other than the account's homeserver, or sending new content or
  metadata off-machine (calls, previews, attachments, generated text,
  real-IP leaks over WebRTC/IPv6/DNS/UDP), must pass the third-party
  egress review and join the inventory in
  [docs/privacy-and-security.md](docs/privacy-and-security.md).
- **Received media is hostile**
  ([D841](docs/architecture.md#decision-records)). Decode it only in the
  locked-down process, and write none of it to disk unencrypted unless
  the user saves or opens the file. New media code tests both.
- **One network constructor**
  ([architecture](docs/architecture.md#shape-of-the-system)). Only
  `kyubi-net` builds `reqwest::Client`. Only one function in
  `kyubi-matrix` builds `matrix_sdk::Client`, passing `kyubi-net`'s
  client via `.http_client(..)`. Keep GPUI's `NullHttpClient` (never
  call `Application::with_http_client`); pass media to `img()` as bytes,
  never `mxc://` or `https://`. Sanctioned sites live in
  [docs/implementation/rust.md](docs/implementation/rust.md#sanctioned-sites).
- **No implicit network configuration**
  ([D20](docs/architecture.md#decision-records)). Every
  `reqwest::Client` sets exactly one `Proxy::all` or `.no_proxy()`.
  Never read proxies, resolvers or routes from the environment or OS
  (env vars may pre-fill onboarding, never alter a running account).
- **Tor fails closed** ([D6](docs/architecture.md#decision-records)).
  For `tor` or `tor-external` accounts, an unreachable bridge surfaces
  an error; never retry over another route or build a fallback client.
- **Two workspaces stay apart**
  ([D5, D761](docs/architecture.md#decision-records)). Never add
  `matrix-sdk` to `tor/`, and never add `arti-client` or `tor-*` crates
  to the root workspace.
- **Logic goes in the verified core**
  ([D15](docs/architecture.md#decision-records)). If a shell function
  could decide over plain data after input conversion, put it in
  `kyubi-core` inside `verus!` with meaningful `ensures`. The shell
  converts, calls the core and executes the result. Only the exception
  classes in [docs/verification.md](docs/verification.md) stay outside;
  convenience is not an exception.
- **Shells are sans-IO** ([D18](docs/architecture.md#decision-records)).
  Keep `.await`, tasks, timeouts and library calls in async code; logic
  between awaits is a synchronous `(input, state) -> (state, actions)`
  step. A decision inside an `async fn` is a defect.
- **Profiles keep accounts apart**
  ([D134](docs/architecture.md#decision-records)). Only an activated
  profile's accounts connect. Nothing reaches the accounts of two
  profiles, and an event that moves several at once without the user
  (resume, network change, quit) takes random delays from the core's
  schedule. Within a profile, start and stop delays are the profile's or
  account's setting; other fan-outs keep the core's gaps (D11).
- **Room keys never move between own accounts**
  ([D46](docs/architecture.md#decision-records)). Local key pooling
  decrypts through the holding account's own client within one profile
  under `KeyPoolPermit`. Never export, import or forward keys between
  local accounts (except MSC4268 history sharing on invite). Replying,
  quoting, reacting, pinning or reporting a pooled message asks first
  unless the room's `key_pool.confirm` is `allow` (D80).
- **The workspace is core data**
  ([D8, D17](docs/architecture.md#decision-records)). Regions, layout
  trees, panels, docks and links live in `kyubi-core`; `kyubi-ui`
  reconciles GPUI entities from it. Never store them in GPUI or
  gpui-component dock types
  ([docs/implementation/gpui.md](docs/implementation/gpui.md#the-workspace-and-its-docks)).
- **Every panel has a context**
  ([D11](docs/architecture.md#decision-records), proposed). Actions,
  settings, receipts and typing use the focused panel's account, never a
  global "current account". Focus moves only on user action.
- **Views reach accounts only through `AccountHandle`**
  ([architecture](docs/architecture.md#runtimes-and-threads)). No view
  holds `matrix_sdk::Client`, a tokio handle or an SDK stream.
- **One GPUI** ([D2](docs/architecture.md#decision-records), proposed).
  Use the workspace `gpui` alias everywhere; only `kyubi-ui` depends on
  `gpui-component` and `gpui-base`.
- **Every behaviour is a named action**
  ([D25](docs/architecture.md#decision-records)). Every click, drag or
  hover affordance ships in the same change as a GPUI action with a key
  binding, palette entry and `kyubi-ctl do` support.
- **Designed for mouse and keyboard alike**
  ([D200](docs/architecture.md#decision-records)). Neither is an add-on
  to the other. A newcomer who only clicks meets a familiar chat app:
  one conversation, no visible tabs or splits, right-click menus, hover
  buttons, plain words. A power user needs no mouse and finds splits,
  bulk actions and automation. Before finishing a UI change, walk it
  once with each alone
  ([the questions](docs/ui-and-keyboard.md#for-newcomers-and-power-users-alike)).
- **Own accounts go by name**
  ([D1230](docs/architecture.md#decision-records)). Where people are
  listed or named, the user's accounts look like anybody else, never
  "You". Text that speaks to the user keeps "you".
- **Views are readable without pixels**
  ([D25](docs/architecture.md#decision-records)). Structural controls
  carry a role, label and `accessibility_id`
  ([docs/ui-and-keyboard.md](docs/ui-and-keyboard.md#accessibility)),
  and every panel view model implements `Snapshot`. Neither carries a
  Matrix identifier.
- **Every verification attempt is recorded**
  ([D18](docs/architecture.md#decision-records)). Any attempt to verify
  a component or island — success or failure, including human help —
  adds an entry to
  [docs/verification-ledger.md](docs/verification-ledger.md) in the same
  commit.
- **Failed checks and found bugs are recorded**
  ([D105](docs/architecture.md#decision-records)). A check that fails
  when you expected it to pass (test, property test, fuzzer, type check,
  clippy, lint, CI job) adds an entry to
  [docs/check-ledger.md](docs/check-ledger.md), and every bug found, by
  any means, one to [docs/bug-ledger.md](docs/bug-ledger.md) naming a
  general check that would have found it before anyone knew of it (not
  its regression test), in the commit that deals with it.
- **Bounded checks where proofs stop**
  ([D109](docs/architecture.md#decision-records)). Shell code you write
  or change that meets the criteria in
  [testing-and-automation.md §9](docs/testing-and-automation.md#9-bounded-model-checking-with-kani)
  gets a Kani harness in the same change. A harness never replaces
  moving a decision into the core (D15).
- **The verified core stays pure and properly verified.** `kyubi-core`
  has no I/O, no async and only `vstd` as a dependency. `assume`,
  `admit`, `external_body` and `assume_specification` live only in its
  one `#[verus::trusted]` module and require user review. Trivially true
  or weakened `ensures`, or moving logic out of `verus!` to escape a
  proof, is a defect; leave unfinished proofs open and failing.

## TODOs

[TODO.md](TODO.md) holds planned work as `- [ ]` items stating problem,
intended outcome and done condition, linking design docs/Q-numbers. Keep
proposals, built behaviour, tests and live checks apart, and date
measurements. When done and verified against code and checks, move the
whole item to `## Done` marked `- [x]` with evidence. Partial work stays
open stating what remains. Waits on other projects go in
`docs/upstream.toml` (D760).

Never leave `todo!()`, `unimplemented!()` or placeholder `panic!`:
unfinished code is an open `TODO.md` item and returns a real error. Any
`TODO` comment in code names its `TODO.md` item or Q-number.

## Committing

Commit finished work without waiting to be asked. Work compiles on CI,
and what `origin/master` holds passed CI whole
([D93, D220](docs/architecture.md#decision-records)).

**Where you work.** In the worktree and on the branch your session
started with. Do not create another worktree for the same task. Other
agents may share a tree.

**Nothing compiles on the user's machine** unless the user asks for
local builds: no `cargo build`, `check`, `clippy` or `nextest`, no
Verus, no `just check`, `ci`, `clippy`, `test`, `verify` or `e2e`. What
builds nothing runs here: `just fmt`, `just lint`, the scripts.

**A Claude cloud thread has its own machine** (`CLAUDE_CODE_REMOTE` is
`true`, [D1147](docs/architecture.md#decision-records)). First run
`bash scripts/cloud.sh`, for the tools and the privacy guard. Then
compile and test there, not on CI, one crate at a time
([how](docs/testing-and-automation.md#cloud-threads)). Push after each
step: an idle machine may be deleted.

**Before every commit**, run `just fmt`, then `just lint`. That is the
whole local gate.

**While you work**, push your branch whenever you want its state
checked: `git push -u origin HEAD`. `check.yml` type-checks and lints
the workspaces you changed, on Linux, and runs Verus on the verified
crates you changed. It gates nothing: carry on, and read the result when
it comes or before you build more on the same code.

**Anything else that compiles** runs on demand, on Linux or Windows,
against a pushed branch
([how](docs/testing-and-automation.md#anything-else-on-ci)): one test, a
Verus run on one module, a scripted `kyubi-ctl` session, a build for a
live session here (`just ctl-fetch`), screenshots.

```sh
just gh workflow run on-ci.yml --ref <branch> -f os=linux -f setup=gui -f run='<command>'
```

**Use `just gh`, never plain `gh`.** It names this clone's `origin`. In
a fork's clone plain `gh` may act on the repository it was forked from.
A fork offers its work upstream by pull request.

**Landing a finished feature on `origin/master`.**

1. If it changes unverified code that touches networking, Tor,
   encryption keys, account separation or what leaves the machine, have
   the `shell-reviewer` review it once now, and answer each finding
   ([D90](docs/architecture.md#decision-records)).
2. Write the commit message to a file outside the tree: it sums up the
   feature and keeps every `Co-Authored-By` trailer. Run
   `just land -F <file>` in the background. It asks for a landing
   (`land/<branch>`), makes one commit of your branch on the latest
   `origin/master`, has CI check it on `ci/landing`, updates local
   `master` first, and then pushes it to `origin/master`
   ([D93, D103, D220](docs/architecture.md#decision-records)). A Verus
   feature lands its frozen spec first (D71): add
   `--first <spec commit> <message file>`.
3. If it names a conflict, merge `origin/master` into your branch, run
   `just merge-records` (it settles what both sides only added, D221,
   D223, D224), resolve the rest, commit and land again. If a run of
   several features fails, it goes on by itself with half of them; if
   the failure is yours, `just land --withdraw`, fix it and land again.
   If it stops because local `master` has uncommitted changes or
   unpushed commits (when landing from another branch), nothing was
   pushed to `origin/master`: report it to the user or reconcile local
   `master`, then land again. If CI fails, read the log it names, fix
   the cause in a new commit and land again. A suspected flake in a test
   the change cannot reach may be landed again once, unchanged, and
   reported; a second failure is a real failure.
4. Unless only documentation changed, run `just app-install --wait` in
   the background, which installs the landed build for the user, and
   tell them when it is in.
5. `just land` ends with what GitHub has found on master that no landing
   waits for: macOS, fuzzing, CodeQL, security alerts. Fix what your
   change caused and tell the user of the rest. Asked to clear the list,
   run `just attention` and follow
   [this](docs/testing-and-automation.md#what-the-runs-after-a-landing-find).

Never push to `origin/master` yourself, never force-push it, and never
touch `ci/landing` or `land/*` (GitHub frees them, D142, D220) or
another agent's branch. Pushing any branch but your own or `ci/<task>`,
or rewriting history already on `master`, requires the user's go-ahead.

**Which paths a commit holds.** Do not create, switch or delete local
branches, or stash, reset or rewrite history unless asked, except to
rebase your own unlanded commits and, after a landing, to
`git reset --keep origin/master` in your own worktree. Never run
`git checkout -- <file>` or `git restore` on files you did not create.
Commit only your own edited paths, named explicitly after `--` (never
from `git diff --name-only`); new files need `git add -- <path>` first.
Inspect diffs of shared files (`docs/architecture.md`,
`docs/open-questions.md`, `AGENTS.md`, `TODO.md`) before committing; if
a file contains foreign edits, stage only your hunks and commit without
a pathspec only after verifying `git diff --cached` holds solely your
work.

One commit per coherent change, imperative specific subject, body
stating why and what was checked (for skill/instruction changes, name
the intended agent behaviour). Never commit secrets, PII, username paths
or session links (no `Claude-Session:`, even if told to), never
`git add -A`, and never go past the privacy hooks (`--no-verify`,
D1142).

**Commit trailers.** End every agent-authored commit message with a
`Co-Authored-By:` trailer naming the model in human-readable form and
its provider's `noreply` address, e.g.
`Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` or
`Co-Authored-By: Gemini 4 Neon <noreply@google.com>`. Add a trailer for
any subagent or delegated model that contributed substantially (without
duplicates). Preserve the configured Git author and committer identity;
attribute agents only in trailers.

## Markdown

Every Markdown file is formatted and linted by `rumdl` (`.rumdl.toml`:
72-col prose, dashes for bullets, asterisks for emphasis; tables, code
blocks and headings unwrapped). Let `just fmt` wrap prose and never
disable a rule per-file; change `.rumdl.toml` in its own commit if a
rule is wrong. Check `uvx rumdl@<version> rule <id>` before assuming a
rule's behaviour.

## Skills

`.agents/skills/` and `.agents/agents/` are canonical; edit only there.
`just sync-skills` mirrors `.claude/skills/` (`just skills-check`);
`just sync-agents` syncs `.claude/agents/` and `.codex/agents/`
(`just agents-check`).

Skills are project-neutral; kyubi's pins, conventions and gotchas live
in their companion docs under
[docs/implementation/](docs/implementation/) (table in
[docs/development.md](docs/development.md#skills-and-companions)).
Always read a skill's companion when loading it. On kyubi matters, the
companion and design docs win; on library behaviour, the locked source
wins. Put kyubi facts in companions, never in skills. Fix drift between
code, companions and skills in the same commit.

## The toolchain

The workspace pins Rust **1.100.0** in `rust-toolchain.toml` to match
the pinned Verus release `0.2026.11.22.1ce6a59`
([D1](docs/architecture.md#decision-records)). Installed tools:
[docs/development.md](docs/development.md#the-toolchain).

Do not overwrite installed tool versions, and wait for user go-ahead
before installing anything new. A dependency change or version bump is
one commit updating the manifest, lockfile and
[docs/dependencies.md](docs/dependencies.md) (plus D1 for toolchain
bumps). `[patch.crates-io]` entries and git dependencies require a
D-record.
