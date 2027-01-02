# Plan: the log viewer

Status: **accepted** (researched 2026-12-18; the owner answered Q358 to
Q361 the same day as recommended, recorded as
[D108](../architecture.md#decision-records)), and built. On 2026-12-21
[D155](../architecture.md#decision-records) replaced its rows, its
revealed values and its copies: the viewer is now a sortable table of
unredacted records, described in
[ui-and-keyboard.md](../ui-and-keyboard.md#logviewer). What follows is
the plan as accepted on 2026-12-18. Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans) and in
the TODO item "A log viewer" under the same heading. Its open questions
are Q358 to Q361 in [open-questions.md](../open-questions.md).

Terminology follows the [glossary](../architecture.md#glossary):
**panel**, **view**, **dock**, **region**, **action**.

## Problem

`workspace::OpenLog` (`space o l`) opens a `Log` panel that shows only
"No log records" (read in `crates/kyubi-ui/src/workspace.rs` on
2026-12-18). The records it should show already exist:

- Every `tracing` event passes kyubi's `RingLayer`
  (`crates/kyubi/src/logs.rs`), which drops the SDK's device-ID and
  identity-key fields (D78, Q115), passes every string value of span
  fields and event fields through `kyubi-core`'s redactor (D33, D36),
  and stores a `Record` in the in-memory `LogRing`
  (`crates/kyubi-ui/src/logs.rs`, 4096 records, oldest dropped first).
- A `Record` holds `seq`, `time_ms` (UTC milliseconds), `level`,
  `target` (module path), `name` (the event's written-out name, or a
  fixed placeholder for a dependency's unnamed event), its span fields
  (the account span `account` carries `acct`) and its own fields. String
  values are redacted; numbers and booleans are not.
- In a development build `kyubi-ctl logs` reads the ring through the
  automation endpoint and prints D22's outline: time, level, target,
  name, and the names and JSON types of the fields, with values only for
  the fields named by `--show`. `kyubi logs <file>` prints the same
  outline from a log file (`outline` and `outline_file` in
  `crates/kyubi/src/logs.rs`).

What is missing is the view a user, or an agent driving the window,
reads the ring through. The owner asked on 2026-12-18 for one listing
the in-memory records, filtered by level, event name, account and time,
with "copy selected as JSONL", in the centre or the bottom dock. What it
shows and copies must follow [D22](../architecture.md#decision-records)
(outline first; values by name) and
[D74](../architecture.md#decision-records) (in-memory logs are hardened
like the rest of kyubi; files on disk are encrypted).

## The constraints that bind it

- **D22: outline first.** Names and types are safe to show; values are
  read by name. The rule's permission clause is about agents reading the
  owner's values; this view is the owner's own window. Even so, a log
  view on screen is shown in screenshots, shared screens and recordings
  (D42 hides kyubi's window from capture on Windows by default, which a
  user may turn off), so the view shows values only when asked.
- **D33, D36: redacted values only.** Nothing the view can show is a
  value before redaction: an identifier appears as `<kind::tag>`. Free
  strings a dependency logs (error texts, paths) are not identifiers and
  pass the redactor unchanged, which is why values stay hidden until
  asked for.
- **D74: hardened memory.** The ring's records are zeroized on eviction
  and on lock. The view must not keep its own copy of record values: it
  reads the ring for the rows it draws, keeps `seq` numbers, and formats
  values only for the rows on screen.
- **D25: actions and snapshots.** Every affordance is a named action
  with a key, a palette entry and `kyubi-ctl do` support, and the view's
  `Snapshot` carries no value and no Matrix identifier.
- **D15: logic in the core.** Parsing the filter and deciding whether a
  record matches it decide over plain data, so they belong in
  `kyubi-core`, not in the view.
- **Clipboard.** Copied text can reach Windows clipboard history and
  cloud clipboard sync. The
  [clipboard rules](../privacy-and-security.md#clipboard) mark secrets
  so that they stay out of both; a copy of log values should be marked
  the same way.
- **Q113.** How `kyubi logs` reaches a running release build's ring is
  open, because a listening socket outside the automation feature is
  forbidden. The viewer is in-process and opens no socket, so it works
  in a release build and gives the user a way to hand an outline to
  someone without answering Q113.

## Prior art

Read 2026-12-18. *Secondary* marks a third party's page, *inference* a
reading of docs or code.

| Tool | Where | Filters | Copy and export | Values |
|---|---|---|---|---|
| VS Code Output panel ([1.97 notes](https://code.visualstudio.com/updates/v1_97), [1.73](https://code.visualstudio.com/updates/v1_73)) | the Panel region at the bottom (inference), or an editor; compound logs merge channels | per-channel level ("Developer: Set Log Level", since 1.73); since 1.97 level, category and text filters; `escape` clears the text | "Export Logs" | shown |
| Zed ([all actions](https://zed.dev/docs/all-actions), [PR 15893](https://github.com/zed-industries/zed/pull/15893)) | `zed: open log` shows the last 1000 lines (a tab, inference); language-server logs in their own view with a level filter | level, for language-server logs | the file itself ("reveal log in file manager") | shown |
| Chrome DevTools Console ([reference](https://developer.chrome.com/docs/devtools/console/reference)) | a panel or the bottom drawer (`escape`) | four levels, `url:` and `-url:`, regular expressions, the selected context | "Copy console", "Save as…" a `.log` | shown |
| Android Studio Logcat ([docs](https://developer.android.com/studio/debug/logcat), updated 2026-12-14) | a tool window, with tabs and splits each holding a query | a query language: `level:` (that level and above), `tag:`, `package:`, `message:`, `age:5m`, `is:crash`; `-key:` negates, `key~:` takes a regex; `&`, `\|` and parentheses; repeated keys OR, others AND | copy lines | shown |
| lnav ([usage](https://docs.lnav.org/en/latest/usage.html), [commands](https://docs.lnav.org/en/stable/commands.html)) | terminal | `:filter-in`, `:filter-out`, `:filter-expr` (SQL), a minimum level; SQL over every record | | **`:hide-fields NAME` shows the field with its value elided** |
| journalctl ([man](https://www.freedesktop.org/software/systemd/man/latest/journalctl.html)) | terminal | units, priorities, times | `-o json` (one object per line), `-o json-seq` (RFC 7464) | `-N` lists every field name in use: an outline of names without values |
| Apple unified logging ([OSLogPrivacy](https://developer.apple.com/documentation/os/oslogprivacy/private), [WWDC20 10168](https://developer.apple.com/videos/play/wwdc2020/10168/)) | Console.app | subsystems, categories, levels | | dynamic strings are `<private>` by default; `.private(mask: .hash)` shows an equality-preserving hash, as kyubi's redactor tags do |
| Element "Submit debug logs" ([privacy policy](https://element.io/en/legal/privacy)) | sent to a rageshake server | none for the user | the whole log, uploaded | room IDs, event IDs and other users' Matrix IDs go with it, which kyubi's redactor exists to prevent |

What follows for kyubi: Logcat's query syntax is the keyboard-first
precedent for filters; lnav's elided fields and journalctl's field list
are the precedent for an outline that names fields without values; and
Apple's hashed private values are the same idea as D36's `<kind::tag>`.
No surveyed viewer hides every value by default, which kyubi's outline
would do.

For the copied lines, [JSON Lines](https://jsonlines.org/) asks for
UTF-8, one JSON value per line and `\n` endings, which the outline
objects already are.

## Options

### Where it opens

| Option | For | Against |
|---|---|---|
| **A. The bottom dock by default, movable anywhere** | Beside the work it explains, as VS Code's Output panel and browser consoles are; a dock keeps its size while the centre's groups change (D17) | A short dock shows few rows; a wide JSON record wraps |
| **B. The centre by default** | Full height for long sessions, as Zed's log tab | Takes a tab group's place from rooms; most log reading is a glance beside a room |
| **C. A dialog or overlay** | No layout change | Not a view, so not placeable or linkable (D17); hides the panel it explains |

Every view may go in any region (D17), so this is only where
`workspace::OpenLog` puts it the first time. The open rules already let
a later open find the panel wherever the user moved it.

### What a row shows

| Option | Row content | Values |
|---|---|---|
| **1. Outline only** | time, level, account tag, target, name, field names | never in the view; `kyubi-ctl logs --show` and `kyubi logs --show` stay the only way |
| **2. Outline, values revealed by field name** | as 1, plus the redacted value of each field the user revealed (for example `error` or `status`), for every row, until hidden again | by name, as `--show` does, for this panel only, never saved |
| **3. Everything redacted** | every field with its redacted value | always |

### What "copy selected as JSONL" copies

| Option | Lines copied |
|---|---|
| **i. The outline** | One JSON object per selected record in the shape `kyubi logs` prints: `seq`, `time_ms`, `level`, `target`, `name`, `spans` and `fields` as name and type, with `value` only for revealed fields |
| **ii. The stored record** | The full redacted record, every value included, in the log file's line shape |

## Recommendation

Option **A** for placement, **2** for rows and **i** for copying, with
the filter decided in the core.

### The view

- **A `uniform_list` of records**, newest at the bottom, following the
  tail until the user selects a row above it (the timeline's rule,
  [Late media and remeasuring](../ui-and-keyboard.md#late-media-and-remeasuring)).
  Each row is one line: local time to the millisecond, level as a
  coloured word (not colour alone), the account as its `acct-id`'s short
  tag where the record is in an account span, `target`, `name`, then
  each field as `name: type`, or `name = value` for a revealed one. A
  gap in `seq` draws one row "N older records were dropped" at the top,
  since the ring evicts.
- **A detail line** under the selected row lists its span fields and
  fields one per line, still by type unless revealed.
- **Live, throttled.** The ring gains a counter the view watches; the
  view re-reads `since(last_seq)` at most every 250 ms and only while it
  is drawn. Drawing a record must not itself log at a level the filter
  keeps, or the view would feed itself.
- **Values shown are the ring's.** Revealing a field shows the stored,
  redacted value. Nothing is ever un-redacted: the redactor's tag key
  lives only for the run and nothing maps a tag back.

### Filters, decided in `kyubi-core::log_filter`

A filter line at the top takes a small query, close to Android Studio's
Logcat syntax (see Prior art) because it is keyboard-first and
composable:

```text
level:warn name:net. acct:3f2a target:matrix_sdk -name:sync.tick age:5m has:error
```

- `level:<l>` keeps records at that level or more severe.
- `name:`, `target:` match a prefix; `-` before a term negates it.
- `acct:<tag>` keeps records in that account's span; `acct:none` keeps
  records in no account span.
- `age:<n>s|m|h` keeps records newer than that; `since:<seq>` keeps
  records after a sequence number, so a copied line can be found again.
- `has:<field>` keeps records with that field name.
- Bare words match the event name or target, never a value.

The core function takes the query's bytes and a record's shape (level,
`time_ms`, target, name, span-field names, field names, the account tag)
and answers whether it matches. It reads no value, so a filter cannot be
used to probe hidden values one guess at a time. The parser and the
matcher are a new verified component; properties to state include: a
negated term never widens the result, `level:` keeps exactly the records
at or above it, an empty query keeps every record, and the parse of a
query is total (a malformed term is reported and ignored, not a panic).
Quick toggles (`1` … `5` for the level, `a` for the focused panel's
account) edit the query text, so the line always says what is filtered.

### Copy

`y` copies the selected records (`v` starts a range, as in the
timeline's shift-select) as JSON Lines: one outline object per line,
exactly what `kyubi logs --show F` would print for the same records with
`F` the revealed fields. One format then serves the user, a bug report
and an agent, and an agent handed pasted lines reads them under D22's
rules. The status line says how many records were copied and, when any
value went with them, which fields. A copy that carries any value is
marked like a secret on the clipboard (Windows history and cloud sync
formats; the macOS and Linux markers), whatever
`privacy.clipboard.mark_messages` says; an outline-only copy is not
marked. Saving to a file is not offered: a plain file would undo D74's
encryption at rest, and `advanced.logs.to_file` already writes encrypted
files.

### Actions and keys (D25)

| Action | Key in `LogViewer` | Notes |
|---|---|---|
| `workspace::OpenLog` | `space o l` (exists) | opens or focuses the view, in the bottom dock the first time |
| `log::FocusFilter` | `/` (`secondary-f` in the standard preset) | edits the query; `escape` clears it and `enter` keeps it, each returning to the list |
| `log::ClearFilter` | `escape` in the list | |
| `log::SetLevel { level }` | `1` … `5` (error … trace) | rewrites the `level:` term |
| `log::FilterFocusedAccount` | `a` | the account of the panel focused before the log |
| `log::SelectNext`, `SelectPrev`, `SelectFirst` | `j`/`down`, `k`/`up`, `g g`/`home` | selecting the newest follows it |
| `log::Select { seq }` | none (absolute select, palette or `kyubi-ctl do`) | |
| `log::ToggleFollow` | `shift-g`, `end` | follows the newest record again |
| `log::SelectRange` | `v` | then `j`/`k`; a range held open stops following |
| `log::ToggleDetail` | `enter` | the selected record's fields |
| `log::NextField`, `PrevField` | `l`/`right`, `h`/`left` | the detail's cursor |
| `log::RevealField { name }` | `r` on the detail's field, or palette | per panel, not saved; `f` stays hint mode's |
| `log::HideValues` | `shift-r` | hides every revealed field |
| `log::CopySelected` | `y` (`secondary-c` in the standard preset) | JSONL as above |
| `log::CopyShown` | `shift-y` | every record the filter keeps |
| `log::EditSessionFilter` | `shift-l` | opens a field holding `advanced.logs.filter` as it resolves |
| `log::ApplySessionFilter { directives }` | `enter` in that field | session scope, then the running filter is reloaded (Q361) |
| `log::CancelSessionFilter` | `escape` in that field | |
| `log::ResetSessionFilter` | `shift-x` | clears the session's `advanced.logs.filter` and reloads what the run started with |

Each has a palette entry and works through `kyubi-ctl do`. The view's
snapshot lists the shown records' `seq`, level, name and field names,
the query, the revealed field names (names only) and whether it follows
the tail. Structural controls carry roles and `accessibility_id`s under
`kyubi.panel.log.<p>`.

## What it does not do

- Change the saved log level. The ring holds what `advanced.logs.filter`
  (D34) lets through; the query filters within that. The view may set
  `advanced.logs.filter` for the running session (Q361, D108): a
  session-scope write that reloads the subscriber's filter and is gone
  on restart, never a write to a settings file.
- Read log files. `kyubi logs` reads encrypted files after the key
  storage's gate (D74); a viewer of files would need that gate inside
  the window. Not planned until asked.
- Leave the machine. The view sends nothing; copying is the user's act.

## Open questions

All four were answered by the owner on 2026-12-18, each as recommended
above ([D108](../architecture.md#decision-records)).

- **Q358.** Does the viewer show values at all (option 2), or only the
  outline (option 1)?
- **Q359.** Bottom dock or centre by default?
- **Q360.** Does a copy carry the revealed values, and is a copy with
  values always marked sensitive on the clipboard?
- **Q361.** Should the viewer change `advanced.logs.filter` for the
  running session (a `session`-scope write and a reloaded filter), so a
  user can catch `debug` records without a restart?

## Work

1. `kyubi-core::log_filter`: the query parser and matcher, specified,
   audited and proved (D71, D89), with a ledger entry.
2. The ring's change counter, and a read of a range of records for the
   rows on screen.
3. The `LogViewer` view: list, detail line, filter line, follow, and the
   dropped-records row; snapshot and accessibility IDs.
4. Actions, keys and palette entries above, with keymap tests.
5. Copy as outline JSONL with revealed values, through the shared
   outline function (moved from `kyubi` to where both the binary and the
   view reach it), and the clipboard marking.
6. A view test that filters a session's records and copies two as JSONL
   lines holding no Matrix identifier (the TODO item's done condition),
   and a `kyubi-ctl` e2e test that drives it by actions.

## Sources

All read 2026-12-18.

- Local: `crates/kyubi/src/logs.rs` (`RingLayer`, `outline`,
  `outline_file`), `crates/kyubi-ui/src/logs.rs` (`LogRing`,
  `RING_CAPACITY`), `crates/kyubi-ui/src/workspace.rs` (`OpenLog`),
  `crates/kyubi-matrix/src/account/actor.rs` (the account span's `acct`
  field);
  [privacy-and-security.md](../privacy-and-security.md#logs-and-the-verified-redactor);
  [Clipboard](../privacy-and-security.md#clipboard).
- VS Code: <https://code.visualstudio.com/updates/v1_73>,
  <https://code.visualstudio.com/updates/v1_76>,
  <https://code.visualstudio.com/updates/v1_97>; source
  `src/vs/workbench/contrib/output/browser/output.contribution.ts`.
- Zed: <https://zed.dev/docs/all-actions>,
  <https://zed.dev/docs/troubleshooting>,
  <https://github.com/zed-industries/zed/pull/15893>.
- Chrome DevTools:
  <https://developer.chrome.com/docs/devtools/console/reference>.
- Android Studio Logcat:
  <https://developer.android.com/studio/debug/logcat>.
- lnav: <https://docs.lnav.org/en/latest/usage.html>,
  <https://docs.lnav.org/en/stable/commands.html>,
  <https://docs.lnav.org/en/latest/formats.html>.
- Grafana Loki LogQL, for comparison of query shapes:
  <https://grafana.com/docs/loki/latest/query/log_queries/>.
- journalctl:
  <https://www.freedesktop.org/software/systemd/man/latest/journalctl.html>;
  RFC 7464: <https://www.rfc-editor.org/rfc/rfc7464.html>.
- JSON Lines: <https://jsonlines.org/>; NDJSON:
  <https://github.com/ndjson/ndjson-spec>.
- Apple:
  <https://developer.apple.com/documentation/os/oslogprivacy/private>,
  <https://developer.apple.com/videos/play/wwdc2020/10168/>.
- Element: <https://element.io/en/legal/privacy>,
  <https://docs.element.io/latest/element-server-suite-pro/administration/customize-rageshake-server/>.
