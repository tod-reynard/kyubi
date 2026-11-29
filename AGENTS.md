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

**The repository is design-only.** There is no Cargo workspace, no code
and no build. What exists:

| Path | What it is |
|---|---|
| [docs/](docs/README.md) | The design record. Start with [docs/architecture.md](docs/architecture.md): requirements, crate map, glossary, decision records |
| [docs/open-questions.md](docs/open-questions.md) | Every open question, numbered `Q1`, `Q2`, ..., with who can answer it |
| [docs/research/](docs/research/) | The dated research records the design cites. They are frozen evidence and are not maintained |
| [TODO.md](TODO.md) | Planned work, in den's TODO format |
| [.agents/skills/](.agents/skills/) | Skills for agents working here (see *Skills*) |
| `justfile` | `just fmt`, `just check` and the skill-mirror recipes |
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

Before planning work that may already be recorded, search `TODO.md` and
`docs/open-questions.md` for the feature and related terms. Read the
matching entries and the documents they link. They carry requirements,
prior decisions and unanswered questions that the request may not
repeat. The user's current request takes precedence over a recorded
plan. Say so when it overrides one.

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
- **Logs are read by outline**
  ([D22](docs/architecture.md#decision-records), proposed). Debug from
  `kyubi logs`, which shows event names and field names and types, never
  values. Read a value only by name and only with the user's permission
  for the task. New log events get written-out names that a test pins.
- **No identifiers where they do not belong.** MXIDs, room IDs,
  homeserver names, tokens and message content never appear in file
  names, keyring entry names, log lines, panic messages or test fixture
  names drawn from real accounts. Accounts are named by their `acct-id`.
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
  `kyubi-net` builds a `reqwest::Client`. GPUI's HTTP client stays
  `NullHttpClient`.
- **Logic goes in the verified core**
  ([D15](docs/architecture.md#decision-records)). Before writing a
  function in a shell crate, ask whether it could be written over plain
  data once its inputs were converted. If so, it belongs in
  `kyubi-core`, inside `verus!`, with `ensures` clauses that state its
  property. The shell converts inputs, calls the core and carries out
  the answer. Exceptions are the listed classes in
  [verification.md](docs/verification.md). Convenience is not one of
  them.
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

## Committing

Commit your own finished work without waiting to be asked. Before every
commit, run `just fmt`, then `just check`, and commit only when the
check passes.

- `just fmt` formats every Markdown file with rumdl and refreshes the
  skill mirror.
- `just check` fails on Markdown that is unformatted or breaks a lint
  rule, and on a skill mirror that differs from its source.

Recipes for building, testing and verifying are added with the first
code. Do not document a recipe here before it runs. Once code exists,
the testing layers an agent runs before committing, and how to check UI
work against the live app with `kyubi-ctl` (D25), are in
[docs/testing-and-automation.md](docs/testing-and-automation.md#what-an-agent-runs-before-committing).

Commit on the branch that is checked out. Do not create, switch or
delete branches, and do not stash, rebase, reset or rewrite history
unless the user asks. Other agents may be working in this tree at the
same time. Commit only the paths your task changed, named on the commit
after `--`, from a list you kept while editing. Never take that list
from `git diff --name-only`. A new file needs `git add -- <path>` first.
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

There is no remote. Do not push.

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

| Skill | Use it when |
|---|---|
| `rust` | Writing, reviewing or configuring any Rust in kyubi: the house style and its formatter and lint settings, modern idioms, library choices, errors, async, tests, dependencies, security, logging, Windows |
| `verus` | Writing or changing specs, proofs or exec code in a verified crate (`kyubi-core`, `kyubi-socks`), or debugging a verification failure |
| `gpui` | Writing or changing GPUI views, actions, key bindings, focus, lists, text input, themes, accessibility or UI tests |
| `matrix-sdk` | Code that drives `matrix_sdk::Client`: sync, timelines, threads, spaces, encryption, key sharing, custom events and MSCs, or Matrix transport and Tor |

A skill describes intended conventions while the code does not yet
exist. Once code exists and disagrees with a skill, the code and the
design documents are the evidence. Fix whichever is wrong, in the same
commit as the change that exposed it.

## The toolchain

The workspace will pin Rust 1.100.0, the toolchain of the pinned Verus
release ([D1](docs/architecture.md#decision-records)). Rust 1.90 cannot
build matrix-sdk 0.20. The development machine has the tools installed
([Q3](docs/open-questions.md#for-the-user), 2026-11-29):

- Rust 1.100.0 through rustup, with rustfmt and clippy;
- the Verus release `0.2026.11.22.1ce6a59` and its Z3, on the user's
  PATH;
- cargo-deny, cargo-nextest, cargo-vet and verusfmt at the versions in
  [docs/dependencies.md](docs/dependencies.md), installed as prebuilt
  binaries with cargo-binstall;
- the Visual Studio 2022 Build Tools with the C++ workload.

Do not install other versions over them. A version bump goes through
dependencies.md and D1 like any other dependency change.
[docs/dependencies.md](docs/dependencies.md) records every planned
dependency with its version and date.
