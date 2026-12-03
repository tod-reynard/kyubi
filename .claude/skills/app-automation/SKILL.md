---
name: app-automation
description: >-
  Drive a running desktop application from the shell through its
  development-only automation command, the way Playwright drives a web
  page: launch an isolated instance, read its semantic snapshot, act
  through named actions and keystrokes, wait for idle, assert on text and
  layout, take a screenshot, read the log outline, run scripted peers,
  and replay a recorded session as a test. Use when asked to run, check,
  debug or demonstrate a UI change in the live app, to reproduce a bug
  in the running program, or to turn an interactive session into a
  regression test, and the project ships such a command (Neovim
  `--remote`, kitty `kitten @` and WezTerm `wezterm cli` are the same
  shape). Not for in-process view tests, which need no running app, and
  not for driving other applications or the whole desktop.
---

# Driving an app from the shell

A development build serves a local socket; a command-line client
connects, does one thing, prints one JSON object and exits. You run the
client like any other command. Nothing stays up between calls except the
app itself. The project's companion document names the binary, its
subcommands, its scenarios and its recipes; read it before the first
call.

## The loop

1. **Start the harness**, if the app talks to a server: the project's
   recipe seeds a throwaway server with synthetic users and rooms.
2. **Build** the automation binary with the project's recipe. A plain
   build lacks the endpoint; the client refuses it as not an automation
   build.
3. **Launch** an isolated instance with an instance name of your own
   whenever other agents may share the worktree. Launch again after
   every rebuild: there is no hot reload, and a relaunch replaces the
   instance on the same root.
4. **Look**: the snapshot first (JSON, or ARIA-style text), then the
   list of actions available now.
5. **Act** by named action with JSON arguments, by keystrokes through
   the real keymap, or by typing text. Each call waits for the app to
   settle before it answers.
6. **Assert** from the snapshot, `find`, one panel's view model, a wait
   for text, and the log outline. Read JSON with `jq`, Nushell or
   `ConvertFrom-Json`.
7. **Screenshot** only when the change is visual, then open the PNG at
   the absolute path printed. Pixels are never the only evidence.
8. **Promote** what you learned into a permanent test. The session
   recording replays from the shell and is the starting point.
9. **Shut down** when finished.

## The shell contract

- **Exactly one JSON object on stdout.** Diagnostics go to stderr.
  Errors are `{"error": {"kind": ..., "message": ...}}`.
- **Exit codes say what to do next.** 0 success; 1 the app refused or
  failed (read `kind`: `NotFound`, `NotAvailable`, `Timeout`,
  `SettleTimeout`, `Busy`, `NotFixtureSession` ...); 2 a usage error
  (fix the command); 3 no usable instance or build (launch, relaunch or
  rebuild). Any other code is a crash of the client itself.
- **`SettleTimeout` with `dispatched: true` means the input happened.**
  Never retry a send after it; wait for idle or read the snapshot.
- **`stale_build: true` in any output** means you rebuilt and did not
  relaunch.
- **Output is ASCII.** Non-ASCII text arrives as `\uXXXX` escapes, which
  every JSON parser decodes; do not grep raw stdout for non-ASCII.

## Refs, not coordinates

The snapshot names everything by stable, semantic refs
(`panel:<view>#<n>`, `room:<name>`, `msg:<n>`, `acct:<n>`), never by
pixel position and never by a real identifier. Act on refs: focus moves
through actions, so no behaviour needs the mouse. `find <text>` returns
refs; `--panel <ref>` prints one panel's model. Refs from a scenario's
own names are the same in every seed, so a recording replays against a
fresh seed.

## Redaction

Display text is a length marker (`(redacted, 42 chars)`) unless you ask
for it in clear, which the app allows only when every account in the
session is a synthetic one on the harness. Screenshots follow the same
rule. The log outline shows event and field names and types, never
values, unless you name a field. Treat what the client prints as data
that leaves the machine through you: ask only for the text a check
needs.

## Arguments that survive the shell

- Put JSON, text with quotes or spaces, a leading `/`, or non-ASCII text
  in a file and pass `--args-file <path>` or `--file <path>` (`-` reads
  stdin). Write non-ASCII in JSON as `\u` escapes.
- Run the built binary at its fixed path, not through a task runner that
  re-splits arguments through `sh`.
- Git Bash rewrites an argument starting with `/` into a path: set
  `MSYS_NO_PATHCONV=1` for it. Windows PowerShell 5.1 strips inner
  quotes from JSON on argv; use pwsh 7 or a file.

## Waiting

- Mutating calls already wait for the next frame and then for idle
  (`--no-settle` turns that off); you never need a sleep.
- `wait idle` returns when nothing the UI waits on is in flight and the
  state has been still for a short quiet period, observed after a frame.
- `wait text <text>` polls the snapshot; give every wait a `--timeout`
  with a unit (`500ms`, `30s`, `2m`) below your harness's own limit.

## Scripted peers

Another synthetic user, driven by the client, makes things happen on the
server side: send, react, invite, join. A peer keeps its device and keys
between calls inside the instance's root, and one peer runs one call at
a time (`Busy` otherwise). A multi-step flow on the peer's side, such as
verification, runs as one long call: start it in the background, drive
the app's side, then read the peer's result.

## Background calls and rebuilds

On Windows a running executable cannot be overwritten: wait for your
background client calls to exit before a rebuild that touches the
client. The app itself runs from a shadow copy, so rebuilding the app
while it runs is safe; relaunch afterwards.

## Recordings and replay

Every call appends its arguments, exit code and output to a recording
named after the instance. `replay <file>` runs the calls again against
the instance its own options choose and reports, per step, whether the
exit code and the output matched, ignoring times, counters, process IDs
and paths. A mismatch exits 1 with each step's difference.
