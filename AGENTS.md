# Kyubi

Kyubi is a desktop Matrix client in Rust, with a keyboard-driven GPUI
tiling interface, multiple live accounts at once, optional per-account
Tor routing, and a Verus-verified core. The name is Japanese *kyūbi*,
"nine tails": one fox, many tails, many accounts.

In prose the name is "Kyubi" where sentence case requires a capital and
"Kyubi" or "kyubi" elsewhere. Crate names, binaries, paths, identifiers
and anything in code font are always lowercase (`kyubi`, `kyubi-core`).

This file states how work is done in the repository; what kyubi *is*
lives in `docs/`. Where the two disagree on design,
[docs/architecture.md](docs/architecture.md) decides. Operational
reference — the full repository map, `just` recipe catalogue, local-only
test tiers, skill-companion table and installed toolchain inventory —
lives in [docs/development.md](docs/development.md).

**Keep this file at or under 22,000 bytes.** Antigravity truncates rule
files at 24,000 bytes on line boundaries (cutting off later sections
such as commit trailers). `just md-check` fails if `AGENTS.md` exceeds
22,000 bytes. Keep only binding rules, workflow gates and short pointers
here; put tables, recipe catalogues, historical notes and reference
lists in [docs/development.md](docs/development.md) or the relevant
design document.

Key entry points:

| Path | What it is |
|---|---|
| [docs/architecture.md](docs/architecture.md) | Requirements, crate map, glossary, decision records (`D1`…) |
| [docs/open-questions.md](docs/open-questions.md) | Open questions (`Q1`…), grouped by who can answer them |
| [docs/milestones.md](docs/milestones.md), [TODO.md](TODO.md) | Milestones M0–M6 and planned work |
| [docs/development.md](docs/development.md) | Repository map, `just` recipes, local checks, skills table, toolchain |
| [.claude/agents/](.claude/agents/) | `verus-specifier.md` and `verus-prover.md` (Opus 5.5 `high`), `verus-auditor.md` (Fable 5.2 `high`), which audits each frozen spec before its proof (D89); `shell-reviewer.md` (Fable 5.2 `high`), which reviews risky unverified changes before they land (D90) |
| `Cargo.toml`, [crates/](crates/), [tor/](tor/) | Root workspace and separate `tor/` workspace (`kyubi-tor`, `kyubi-socks`, D5) |

## Before changing anything

Read [docs/architecture.md](docs/architecture.md) in full, then the
design document for your area (listed in its requirements table). Use
the glossary's terms with the glossary's meanings ("panel", not "pane";
"scope", not "profile").

Before implementing, check the milestone in
[docs/milestones.md](docs/milestones.md) and confirm its prerequisite
questions are answered. Before planning work that may already exist,
search [TODO.md](TODO.md) and
[docs/open-questions.md](docs/open-questions.md) and read linked docs.
The user's current request takes precedence over a recorded plan; say so
when it overrides one.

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
- Date every version/status claim in design docs and link its source.
  Mark claims resting on inference or search snippets.
- `gpui` 0.2.2 on crates.io is not what kyubi uses (D2); read the pinned
  `gpui-pre` snapshot's source.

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
  ([D5](docs/architecture.md#decision-records)). Never add `matrix-sdk`
  or `rusqlite` 0.41 dependents to `tor/`, and never add `arti-client`
  or `tor-*` crates to the root workspace.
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
- **Accounts are not linked by timing**
  ([D11](docs/architecture.md#decision-records), proposed). Never fan
  out to multiple accounts simultaneously; deliberate multi-account
  actions take per-account jitter from the core's schedule.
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
- **The verified core stays pure and properly verified.** `kyubi-core`
  has no I/O, no async and only `vstd` as a dependency. `assume`,
  `admit`, `external_body` and `assume_specification` live only in its
  one `#[verus::trusted]` module and require user review. Trivially true
  or weakened `ensures`, or moving logic out of `verus!` to escape a
  proof, is a defect; leave unfinished proofs open and failing.

## TODOs

[TODO.md](TODO.md) holds planned work as `- [ ]` items stating problem,
intended outcome and done condition, linking design docs/Q-numbers.
Distinguish proposals, implemented behaviour, tests and live checks, and
date measurements. When done and verified against code and checks, move
the whole item to `## Done` marked `- [x]` with evidence. Partial work
stays open stating what remains.

Never leave `todo!()`, `unimplemented!()` or placeholder `panic!`:
unfinished code is an open `TODO.md` item and returns a real error. Any
`TODO` comment in code names its `TODO.md` item or Q-number.

## Committing

Commit finished work without waiting to be asked
([D76, D83](docs/architecture.md#decision-records)): the change-aware
`just quick` gates every commit, and GitHub CI gates only pushes to
`origin/master`. A commit waits for no CI run.

**Where you work.** Commit in your assigned git worktree when delegated
one, otherwise on the checked-out branch. Other agents may be working in
the same tree concurrently.

**While iterating**, run `just fast` as often as you like: Markdown,
skills mirror, REUSE, the format check of changed Rust files and the
Verus API scan, with no cargo build.

**Before every commit**, run `just fmt`, then `just quick`: `just fast`,
then only the cargo stages that the changes since the merge base with
`origin/master` can affect (committed, staged, unstaged and untracked
alike): clippy per workspace with warnings denied, Verus per verified
crate and its dependents, erasure. It builds in the worktree's own
`target/quick`, prints which stages run and why, and runs no cargo for
documentation alone. `just quick-all` runs every stage. Name the stages
run in the commit message. The CI run before `origin/master` still runs
every job (e2e tests read `docs/implementation/rust.md` and
`docs/privacy-and-security.md`).

See [docs/development.md](docs/development.md#just-recipes) for the full
recipe catalogue and when to run local tiers (`just check`, `just e2e`,
`just leak-test`, `just fuzz`, `kyubi-ctl` live sessions), and
[docs/testing-and-automation.md](docs/testing-and-automation.md#what-an-agent-runs-before-committing)
for per-area rules.

**A full CI run is your call during the work.** Push to a scratch branch
when you want one, for instance after adding tests that Verus and
`just quick` do not run, or to see a full pass:
`git push origin <sha>:refs/heads/ci/<task>` (a short lowercase slug;
agents may push `ci/*` without asking). Watch its runs with
`gh run list --commit <sha> --branch ci/<task>` and
`gh run watch <id> --exit-status` in the background, or carry on and
read them later.

**Landing a finished feature on `origin/master`.** Work in your worktree
as incremental commits, each after `just quick`. When the feature is
done, CI checks it once, and only then is it squash-merged:

1. Rebase your unmerged commits onto a fresh `origin/master`
   (`git fetch origin master`), and run `just quick` again if the rebase
   changed anything. If the feature changes unverified code that touches
   networking, Tor, encryption keys, account separation or what leaves
   the machine, have the `shell-reviewer` review it once now, and answer
   each finding ([D90](docs/architecture.md#decision-records)).
2. Push the tip to `ci/<task>` and wait until every run concludes
   `success`. On a failure, read `gh run view <id> --log-failed`, fix it
   in a new commit, and push again. A suspected flake in a test the
   change cannot reach may be rerun once (`gh run rerun <id> --failed`)
   and reported; a second failure is a real failure.
3. Squash the tested tip into one commit with the same tree, without
   touching a working tree:
   `git commit-tree <tip>^{tree} -p origin/master -F <message>`, the
   message summing up the feature and keeping every `Co-Authored-By`
   trailer. A Verus feature lands as two commits, its frozen spec and
   then its proof (D71), built the same way.
4. If `origin/master` has not moved since step 1, push the squashed
   commit: `git push origin <squash>:refs/heads/master`, then
   `git push origin --delete ci/<task>`. If it moved, go back to step 1.
   Do not wait for the run the push to `master` starts; fix a failure
   there forward.

Never push to `origin/master` a tree whose CI runs have not all passed,
never force-push `master`, and never push to another agent's `ci/*`
branch. Pushing any other branch, force-pushing anything but your own
`ci/<task>`, or rewriting history already on `master` requires the
user's go-ahead.

**Which paths a commit holds.** Do not create, switch or delete local
branches, or stash, reset or rewrite history unless asked (except `ci/*`
pushes, rebasing your own unmerged commits and the squash above). Never
run `git checkout -- <file>` or `git restore` on files you did not
create. Commit only your own edited paths, named explicitly after `--`
(never from `git diff --name-only`); new files need `git add -- <path>`
first. Inspect diffs of shared files (`docs/architecture.md`,
`docs/open-questions.md`, `AGENTS.md`, `TODO.md`) before committing; if
a file contains foreign edits, stage only your hunks and commit without
a pathspec only after verifying `git diff --cached` holds solely your
work.

One commit per coherent change, imperative specific subject, body
stating why and what was checked (for skill/instruction changes, name
the intended agent behaviour). Never commit secrets, PII or username
paths.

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
rule's behaviour. Keep `AGENTS.md` at or under 22,000 bytes
(`just md-check` enforces this).

## Skills

`.agents/skills/` is canonical; `.claude/skills/` is a byte-for-byte
mirror (`just sync-skills`, checked by `just skills-check`). Edit only
`.agents/skills/`.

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
([D1](docs/architecture.md#decision-records)). The installed tools list
is in [docs/development.md](docs/development.md#the-toolchain) and
[docs/dependencies.md](docs/dependencies.md).

Do not overwrite installed tool versions, and wait for user go-ahead
before installing anything new. A dependency change or version bump is
one commit updating the manifest, lockfile and
[docs/dependencies.md](docs/dependencies.md) (plus D1 for toolchain
bumps). `[patch.crates-io]` entries and git dependencies require a
D-record.
