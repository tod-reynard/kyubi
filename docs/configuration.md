# Configuration

This document designs requirement R7: kyubi is highly configurable, with
profiles, scopes (per room or space), defaults and descriptions.
Settings are editable in the UI and in JSONC, YAML and TOML files, with
schema validation. The model follows VS Code's settings system. Matrix
supplies two of its scopes (space and room), and other people control
part of the state those scopes depend on. That changes the trust rules.

Status: **built in part**, checked 2026-12-18. The setting registry, the
readers and lossless editors of JSONC, TOML and YAML, the verified
settings resolver, the settings editor's first form, `--set` and the
first `kyubi config` subcommands exist since milestone M3 (2026-12-01,
[milestones.md](milestones.md#m3-several-accounts-and-settings)); what
is left is in [TODO.md](../TODO.md). Terms (scope, condition block, max
scope, merge kind, context, profile, window) are used exactly as defined
in the [glossary](architecture.md#glossary). Status words follow the
[README](README.md): **decided** means backed by an accepted decision
record, **proposed** means the current recommendation, **open** means it
has a Q-number in [open-questions.md](open-questions.md). The evidence
behind this design is [research/config.md](research/config.md). Facts
not taken from it were checked on 2026-11-28 against the sources linked
where they are used.

What [D9](architecture.md#decision-records) already decides:

- Each setting group is a Rust struct with `#[derive(Setting)]`. The
  derive produces the schema, with doc comments as descriptions, and the
  metadata.
- The resolver that combines scopes lives in `kyubi-core` and is
  verified.
- JSONC, YAML and TOML are equal citizens, and all three are edited from
  the UI. JSONC and TOML edits preserve comments and formatting. YAML
  edits preserve the file's meaning and every byte outside the edited
  entry, comments included, but a replaced value may not keep the file's
  indentation or flow style ([D40](architecture.md#decision-records),
  2026-12-01; Q8).

Everything else in this document is **proposed** unless marked
otherwise.

Decided and built on 2026-12-21: settings are settable as narrowly as
they can take effect, with the application scope shown as "All profiles"
([D145](architecture.md#decision-records)). Decided the same day and
built on 2026-12-22: the values of one room or space are in a
[sealed file](#sealed-room-settings) of the account, with presets to
follow ([D146](architecture.md#decision-records)).
[plans/settings-scopes.md](plans/settings-scopes.md) lists each
setting's new max scope and the work.

## Contents

- [How R7 is covered](#how-r7-is-covered)
- [Overview](#overview)
- [Scopes](#scopes)
- [Profiles](#profiles)
- [Condition blocks](#condition-blocks)
- [The space chain](#the-space-chain)
- [Merge kinds, safety orders and layer trust](#merge-kinds-safety-orders-and-layer-trust)
- [Where a setting goes](#where-a-setting-goes)
- [Setting metadata](#setting-metadata)
- [The derive and the registry](#the-derive-and-the-registry)
- [Initial registry outline](#initial-registry-outline)
- [JSON Schemas](#json-schemas)
- [Files and formats](#files-and-formats)
- [Lossless editing](#lossless-editing)
- [Watching files](#watching-files)
- [Validation and diagnostics](#validation-and-diagnostics)
- [Inspecting a setting](#inspecting-a-setting)
- [The settings UI](#the-settings-ui)
- [Keymap files](#keymap-files)
- [Settings in Matrix account data](#settings-in-matrix-account-data)
- [The resolver in kyubi-core](#the-resolver-in-kyubi-core)
- [Crates used](#crates-used)
- [Open points](#open-points)

## How R7 is covered

| Part of R7 | Where |
|---|---|
| Profiles | [Profiles](#profiles) |
| Scopes, per room or space | [Scopes](#scopes), [Condition blocks](#condition-blocks), [The space chain](#the-space-chain) |
| Defaults | [Scopes: default](#default), [The derive and the registry](#the-derive-and-the-registry) |
| Descriptions | [Setting metadata](#setting-metadata), [JSON Schemas](#json-schemas), [The settings UI](#the-settings-ui) |
| Editable in the UI | [The settings UI](#the-settings-ui), [Lossless editing](#lossless-editing) |
| Editable in JSONC, YAML and TOML files | [Files and formats](#files-and-formats), [Lossless editing](#lossless-editing), [Watching files](#watching-files) |
| Schema validation | [JSON Schemas](#json-schemas), [Validation and diagnostics](#validation-and-diagnostics) |

## Overview

A **setting** is one key, such as `privacy.activity.read_receipts`, with
a type, a default and metadata. A **setting group** is the Rust struct
that declares a family of keys under one prefix. Every lookup is made
for a [context](architecture.md#glossary) (an account and a room, an
account and a space, or an account alone) as seen from one window. The
window supplies the profile.

`kyubi-settings` collects the values that apply to that context into a
**layer stack**. A **layer** is the set of values one file section
contributes: a scope's plain values, or one of its condition blocks.
`kyubi-core` resolves the stack into one value per key and can explain
the result layer by layer. It also computes the one layer no file holds,
the [derived policy values](#derived-policy-values), from facts about
the environment and the account registry.

```mermaid
flowchart LR
    subgraph files["kyubi-settings: files, schema, edits, watch"]
        d["default<br/>(compiled in)"]
        a["application<br/>settings.*"]
        p["profile chain<br/>profiles/name/settings.*"]
        ac["account<br/>accounts/acct-id/settings.*"]
        s["space chain<br/>spaces table in the account file"]
        r["room<br/>rooms table in the account file"]
        se["session<br/>(memory)"]
        po["policy<br/>lock file, machine file"]
    end
    facts["room facts from the account actor<br/>(direct, encrypted, join rule, tags, ...)"]
    sgraph["space graph from the account actor"]
    env["environment and registry facts<br/>(Tails or Whonix found, account network policy)"]
    core["kyubi-core::settings (Verus)<br/>resolve, inspect, space_chain,<br/>derived policy values"]
    d --> core
    a --> core
    p --> core
    ac --> core
    s --> core
    r --> core
    se --> core
    po --> core
    facts --> core
    sgraph --> core
    env --> core
    core --> ui["subscribers: views, account actors,<br/>feature modules, settings UI"]
```

Reading is fault tolerant per key: one bad value drops that key from
that layer, and the value from the layers below shows through. Writing
is all or nothing per edit: an edit either produces a file that reparses
to exactly the intended change, or the file is left untouched.

## Scopes

There are eight scopes, listed here in increasing precedence, the order
of the [glossary](architecture.md#glossary) (decided). The table
summarises them; the subsections give the detail.

| Scope | For | Stored in | Trust |
|---|---|---|---|
| `default` | The value when nothing else sets one | Compiled into the binary | trusted |
| `application` | User-wide values; with policy, the only place application-only settings may be set | `<config>/settings.{jsonc,yaml,toml}` | trusted |
| `profile` | A named set of overrides that a window activates | `<config>/profiles/<name>/settings.*` | trusted |
| `account` | Behaviour of one local account | the account's [sealed settings](#sealed-account-settings) | trusted |
| `space` | Presentation and notification values shared by a space's rooms, as one account sees them | `spaces."<space-id>"` tables in the account's [sealed room settings](#sealed-room-settings) | untrusted unless pinned |
| `room` | Values for one room, as one account sees it | `rooms."<room-id>"` tables in the same file | trusted |
| `session` | Temporary toggles that end when kyubi exits | Memory only | trusted |
| `policy` | Values the user or the machine administrator locks, and values kyubi forces from the environment and the account registry | `<config>/policy.*`, a machine-wide file, and derived policy values computed in memory | trusted |

The paths are those of the
[on-disk layout](architecture.md#on-disk-layout). "Trust" is the
layer-trust rule of
[Merge kinds, safety orders and layer trust](#merge-kinds-safety-orders-and-layer-trust).
Condition blocks inside any scope file except policy files add layers of
their own. A block is untrusted when another member of the room can make
its condition hold ([the initial set](#the-initial-set)).

### default

- **For.** The baseline. Every setting has a default, and lookups never
  fail.
- **Stored.** In the binary. Values come from each group's `Default`
  implementation. A group may also declare **conditional defaults**:
  condition blocks at the default scope.
- **Example.** `messages.timeline.show_membership_events` defaults to
  `true`. No setting has a conditional default yet; an example would be
  `"[public]": { "messages.timeline.show_membership_events": false }`,
  which keeps joins and leaves out of large public rooms.
- `kyubi config defaults` prints the defaults as a settings file for all
  profiles, in TOML unless `--format jsonc|yaml` asks for another
  format. `--format json` prints one JSON object with flat dotted keys.
  The settings UI shows them in each setting's "Default" row.

### application

- **For.** Values the user wants everywhere, and the settings whose max
  scope is `application` (Tor kill switch, bridges, default profile,
  file format for new files). An application-only setting written in any
  other file is ignored with a diagnostic.

- **Stored.** `<config>/settings.jsonc`, `settings.yaml` (or `.yml`) or
  `settings.toml`: exactly one of them.

- **Example (TOML).**

  ```toml
  #:schema ./schemas/application.schema.json
  [appearance.colours]
  mode = "system"

  [network.tor]
  required = false

  [general.start]
  profile = "last"
  ```

### profile

- **For.** A named overlay a window activates, such as `work`, `private`
  or `presenting`. See [Profiles](#profiles).

- **Stored.** `<config>/profiles/<name>/settings.*`. Profile names match
  `[a-z0-9][a-z0-9_-]{0,31}` and are chosen by the user, never derived
  from an account.

- **Example (YAML)**, a `private` profile:

  ```yaml
  # yaml-language-server: $schema=../../schemas/profile.schema.json
  extends: default
  privacy:
    screen_capture:
      exclude: true
    activity:
      public_receipts: false
  messages.timeline:
    show_membership_events: false
  ```

### account

- **For.** Behaviour of one local account: presence, the account's
  marker tag (`accounts.names.tag`; its colour is its identity colour,
  D140), notification defaults for its rooms.

- **Stored.** Sealed, in the account's data directory
  ([Sealed account settings](#sealed-account-settings)). The directory
  carries the random `acct-id`, never the MXID.

- **Not settings.** `<data>/accounts.enc`, the account registry, holds
  only each account's identity (its `label`), its homeserver, its
  [network policy](architecture.md#glossary) and that policy's fields,
  its `order`, and whether it is `enabled`. These must be known before
  the account starts and before any settings file is trusted, so no
  scope file can set them. Whether an account starts at launch is its
  `enabled` flag; there is no setting for it. The marker tag is
  presentation, needed only once the account is shown, so it is a
  setting (proposed). The registry's fields are listed in
  [accounts-and-crypto.md](accounts-and-crypto.md#the-account-registry-and-acct-ids).

- **Example (JSONC).**

  ```jsonc
  {
    "privacy.presence.publish": false,
    "accounts.names.tag": "W"
  }
  ```

### space

- **For.** Presentation and notification values for every room that has
  a given space in its [space chain](#the-space-chain), for example a
  quieter notification sound for every room of a large community.

- **Stored.** `spaces."<space-room-id>"` tables in the account's
  [sealed room settings](#sealed-room-settings). The key is the space's
  room ID. Aliases are rejected with a diagnostic, because whoever
  controls an alias's server can point it at another room.

- **Trust.** A space layer applies because of `m.space.child` and
  `m.space.parent` edges that other users control. It is untrusted
  unless the user pinned the binding (see
  [the space chain](#trust-consequence-for-space-scoped-settings)).

- **Example (TOML).**

  ```toml
  [spaces."!c0mmun1ty..."]
  "notifications.messages.sound" = "soft"
  "messages.timeline.show_membership_events" = false
  ```

### room

- **For.** Values for one room as one account sees it. The same room
  joined by two local accounts has two independent room tables, one for
  each account.

- **Stored.** `rooms."<room-id>"` tables in the account's
  [sealed room settings](#sealed-room-settings). Keys are room IDs,
  never aliases. A table for a room the account has not joined is kept
  and shown as "not joined"; it is never deleted automatically.

- **Example (YAML).**

  ```yaml
  rooms:
    "!Vb3q...":
      writing.composer:
        send_key: ctrl-enter
      "[thread]":
        messages.timeline.show_membership_events: false
  ```

### Sealed account settings

Built 2026-12-23 ([D620, D621](architecture.md#decision-records)). Which
accounts kyubi has must not be readable from the disk, and an account's
own settings can say it, so no file under `<config>` holds one.

- **The file** is `<data>/accounts/<acct-id>/settings.enc`, sealed under
  the installation's state key, bound to the `acct-id` and padded to a
  multiple of 4 KiB
  ([privacy-and-security.md](privacy-and-security.md#kyubis-state-files)).
  It goes when the account is removed.
- **Its content** is a JSON document: a version (`v`), the `format` of
  the text (`jsonc`, `toml` or `yaml`), the `text` as it was typed, and
  `kept`, the values that identify someone (`identifies` in
  [the metadata](#setting-metadata)) by condition block. The text is
  read by the same [pipeline](#pipeline) as a file, and so are the kept
  values.
- **Who holds what.** The settings store asks an
  `accounts::AccountVault` for the document; the binary gives it one
  over the account registry once that is open
  (`Settings::open_accounts`). Before that, and after
  `Settings::close_accounts`, every account's settings count as
  [unreadable](#what-cannot-be-read) and changes are refused.
- **A change** takes the lock of `settings.lock` beside the file, starts
  from what the file holds at that moment, edits the text losslessly and
  replaces the file, so that two programs do not lose each other's
  changes.
- **If it cannot be read**, the window says so and the safest values
  apply. "Discard unread account settings"
  (`workspace::DiscardUnreadAccountSettings`), also a button on the
  account's tab, tries once more, then renames the file to
  `settings.enc.rejected-N`, of which three are kept, and the profile's
  settings apply again. A lock that another program holds for more than
  two seconds counts as not read, too.
- **An old plain file**, `<config>/accounts/<acct-id>/settings.*`, is
  moved into the sealed one when kyubi next starts, with its comments,
  and deleted once the sealed copy is on the disk and is read as the old
  one was. One that does not parse, or that says something else than the
  sealed one, stays, and the account's settings count as unread. The
  first is the user's to repair or delete; of the second,
  `workspace::DiscardUnreadAccountSettings` deletes the old file and
  keeps the sealed settings.
- **What is left alone** (`Settings::left_plain`): the folder of an
  account that is not in this kyubi's registry, such as another
  computer's that shares `<config>`, and the file that a linked settings
  file led to. The window says so at every start that finds one. What
  the disk still holds of a deleted file, and older backups of it, are
  outside kyubi's reach.

### Editing sealed settings as text

Built 2026-12-23 ([D622](architecture.md#decision-records)). "Edit as
text" in the settings editor of an account, a room or a space (`o`,
`settings_editor::OpenFile`) opens what is set there in the user's text
editor, with every comment and space as it was typed.

- **The file** lies in `<cache>/edit/`, in a directory that only the
  user can read, under a random name. A comment at its top says what
  kind of settings it holds, never whose, and lists the settings it
  leaves out because their values may name a person, a room or a server;
  those are changed in kyubi. The schema for completion lies beside it.
- **Each save applies at once.** The settings editor says so in a bar,
  with the settings that wait for the account's next start. A save with
  a mistake changes nothing, and the bar names the line.
- **A change made in kyubi**, or by
  [`kyubi config edit`](#editing-from-a-terminal), is written to the
  file, unless that has a save of its own. That save is a whole text and
  wins, and the bar says that it replaced the change.
- **"Done"** (`shift-o`) takes the last save and deletes the file. So do
  closing the settings editor or the window, locking and quitting. With
  a mistake in the last save "Done" keeps the file; "Discard last save"
  (`shift-d`) and the other ends drop that save.
- **The account of a room** does not pause by itself while the room's
  settings are open as text, since only the account can take them.
  Paused by hand it takes no save, and the bar says so; it takes the
  next one once it is connected again.
- **After a crash** the file goes at the next start. A file that a
  program keeps open on Windows is tried again until it can be deleted.
- **What stays**: an editor's own copies, such as backups and the list
  of recent files. They hold settings, not whose they are.

As built: the core decides what becomes of a save
(`kyubi_core::sealed_settings`), `kyubi_settings::edit_dir` keeps the
directory and its lock, `kyubi_ui::text_edit` runs the session, and
`Settings::draft`, `check_text`, `accept_account_text` and
`accept_room_text` give the text and take it back.

### Editing from a terminal

Built 2026-12-23 ([D623](architecture.md#decision-records)).
`kyubi config edit` edits an account's own settings,
`kyubi config edit --room` those of a room and
`kyubi config edit --space` those of a space, in the editor that
`VISUAL` or `EDITOR` names, or else in the one the system opens text
files with.

- **It asks for what `kyubi logs` asks for**
  ([D635](architecture.md#decision-records)). The keys come from the key
  storage in use: a locked keyring asks as it does at the app's start,
  and a passphrase is typed on the terminal, which does not show it.
  `--passphrase-fd <n>` reads it from an open file instead, but not from
  standard input, where the command's own questions are answered.
  `--key-file <path>` names a key file, once for each.
- **It asks which one is meant**: the account by a number, then the room
  by a number from the list of those that have settings, or by its ID.
  Rooms are listed by ID, since their names are in the account's
  database, which the command does not open.
- **The text is taken when the editor closes.** With a mistake in it the
  command names the lines and offers to edit again or to discard the
  text. An editor that comes back within a second has probably handed
  the file to a window, so the command waits for Enter then; for VS Code
  and others that can wait, name them with their option for it, as in
  `code --wait`.
- **The app may run meanwhile.** Both take the same lock and start from
  what is on the disk. If the app changed the settings while the editor
  was open, the command asks whether to replace them. The app takes over
  what the command saved, and says which of it waits for the account's
  next start.
- **The text is deleted however the command ends**, by Ctrl-C, by a
  signal and by closing the terminal too.
- **On Windows** a release build opens a console window of its own,
  since shells there do not wait for a program with windows.
- The text stands in `<cache>/edit/` as for the
  [app](#editing-sealed-settings-as-text), and the command deletes what
  a crash left there before it does anything else.

### Sealed room settings

Built 2026-12-22 ([D146](architecture.md#decision-records)). An
account's `rooms` and `spaces` tables name rooms, and pre-v12 room IDs
contain server names, so they are state that kyubi seals
([D32](architecture.md#decision-records)) and no configuration file it
writes holds one.

- **The file** is `<data>/accounts/<acct-id>/rooms.enc`, sealed under
  the account's store key and padded to a multiple of 4 KiB
  ([privacy-and-security.md](privacy-and-security.md#kyubis-state-files)).
  Its content is JSONC in the form the tables have in an account's
  settings file, read by the same [pipeline](#pipeline) and schema. It
  goes when the account is removed.
- **Who holds what.** Only the account's actor has the key. When it
  starts, it gives the store the text before it asks for any room's
  settings; until then no room of the account resolves, and what asked
  takes its own safe answer. For a change, the actor turns the `RoomKey`
  into the ID, the store checks the change and answers the new text
  (`Settings::edit_rooms`, with every step of the
  [write procedure](#write-procedure) but the file's), and the actor
  seals and writes it. Only then does the store take it.
- **Resetting** a room or space (`room::ResetSettings`) takes its whole
  entry out of the sealed text (`Settings::clear_room`). An entry for it
  in an old plain table stays and applies again.
- **If it cannot be read**, its tables count as
  [unreadable](#what-cannot-be-read), the window says so, and changes
  are refused, since they would lose what it holds. The file stays where
  it is, so the next start finds the same. The command "Discard unread
  room settings" (`workspace::DiscardUnreadRoomSettings`), also a button
  in the settings editor of the account and of its rooms, first tries a
  file that did not open once more, since what stopped it may have
  passed. If it still does not open, or its text could not be read in
  full, the command renames it to `rooms.enc.rejected-N`, of which three
  are kept, and starts again without room settings.
- **Old tables.** `rooms` and `spaces` tables that an account's settings
  file held before 2026-12-22 were sealed with it (D620). When the
  account starts, or `kyubi config edit` opens it, they move into
  `rooms.enc` under what is there, key by key. A comment in them, or a
  key kyubi does not know, does not move along. Where one of the two
  files is lost, the other no longer counts for that room or space: the
  lost one may have had a stricter condition block.

One room's or space's values can be edited as text by
[D622](#editing-sealed-settings-as-text).

### session

- **For.** Toggles made from the command palette or a menu that must not
  outlive the process: "do not disturb for an hour", "reveal media in
  this room until I quit", presentation mode.
- **Stored.** In memory, for the whole process (not per window). Nothing
  is written to disk.
- **Rule.** Only settings whose metadata sets `session = true` may be
  written at this scope, and never a `restricted` one. A tighten-only
  setting can only be tightened here, like any layer after the first
  (see [the fold](#the-resolution-fold)).
- **Example.** `session: { "notifications.messages.enabled": false }`
  until 15:00, set by the action
  `notifications::DoNotDisturb { minutes: 60 }`.

### policy

- **For.** Values that nothing below may change. The user's own lock
  file, a machine administrator's file and kyubi's
  [derived policy values](#derived-policy-values) live here. The
  settings UI shows a locked setting as "managed" and disables its
  controls.
- **Stored.** The user lock file is `<config>/policy.{jsonc,yaml,toml}`.
  The machine file is read-only to the user. Proposed locations:
  `/etc/kyubi/policy.*` on Linux,
  `/Library/Application Support/kyubi/policy.*` on macOS,
  `%ProgramData%\kyubi\policy.*` on Windows. The machine file sits above
  the user lock file, and the derived policy values sit above both. The
  derived policy values have no file.
- **Rule.** A policy value pins the result, whatever the merge kind,
  provided the policy layer may set that value: a non-empty value
  outside a key's [`nonempty_scopes`](#setting-metadata) is ignored here
  as anywhere. Policy files hold plain values only: condition blocks,
  `rooms` and `spaces` in a policy file are errors and are ignored. A
  lock that depended on room state would be as attacker-influenced as an
  untrusted condition block, and a lock should not be. The derived
  policy values follow the same rule: they are computed from the
  environment and the account registry, never from room state or account
  data.
- **Example.** A shared kiosk machine sets
  `{ "security.key_pool.enabled": false, "privacy.url_previews.server": false }`.

#### Derived policy values

Some values must hold whatever any file says, and they follow from facts
kyubi finds at runtime rather than from anything a person wrote. They
form the third policy source (proposed). Its rules are compiled in, and
`kyubi-core` computes its values in memory from two kinds of fact:

- **Environment facts**: whether Tails or Whonix was found at startup.
  The shell checks the marker files and environment variables that
  [privacy-and-security.md](privacy-and-security.md#tails-and-whonix)
  lists and passes what it found as plain data. Which findings count as
  Tails or Whonix is decided in `kyubi-core` (D15).
- **Registry facts**: the network policy of the context's account, read
  from `<data>/accounts.enc`.

| Rule | Fact | Value | Applies to |
|---|---|---|---|
| Tor is required on Tails and Whonix | Tails or Whonix found, and `network.tor.detect_environment` resolves to `true` | `network.tor.required = true` | every context |
| No calls over Tor or a proxy | the account's network policy is `tor` or `tor-external`, and, by [D48](architecture.md#decision-records), `proxy` (the core's `derived_policy`, SR-15, since 2026-12-05) | `privacy.third_parties.calls = false` | every context of that account |

- Each value is the safe end of its setting's
  [safety order](#safety-orders), so pinning it can never make a result
  less safe than the layers below would. `network.tor.required` is
  `tighten-only`, ordered `true` ⊑ `false`.
  `privacy.third_parties.calls` is `tighten-only` with `safe = false`,
  as [features-and-mscs.md](features-and-mscs.md) requires of modules
  that publish data about the user. A registry test checks that every
  rule names a security-ordered key and its safe end.
- The calls rule is not the only barrier. The
  [D16](architecture.md#decision-records) egress decision refuses UDP
  for `tor` and `tor-external` accounts, and the gate's *server* check
  closes the calls module for them. The derived policy value also closes
  the gate's *flag* check, and it makes the settings UI show the toggle
  as managed instead of offering a switch that could never take effect.
- No rule sets `network.tor.detect_environment`, so that setting
  resolves without this source, and no rule depends on its own output.
- The shell asks `kyubi-core` for the values again when a fact changes:
  when an account's network policy is edited, and at startup, when the
  environment is checked.
- No `SettingEdit` targets this source and it has no schema. The
  settings UI shows its values as managed by kyubi and names the fact
  ("Tails detected", "this account uses Tor").

Two related behaviours are not locks. On Tails and Whonix, onboarding
preselects `tor-external` for a new account instead of the value of
`network.connections.default_policy`. That is an onboarding choice, made
in `kyubi-core` from the same environment facts, and the setting itself
is unchanged. Calls are never offered to `proxy` accounts
([D48](architecture.md#decision-records), from
[Q19](open-questions.md#for-the-user)); the derived policy value that
pins `privacy.third_parties.calls` for Tor accounts pins it for them too
(SR-15, since 2026-12-05).

### Max scope

A setting's **max scope** is the narrowest scope at which it may be set
([glossary](architecture.md#glossary)). From broad to narrow the
settable scopes are `application`, `profile`, `account`, `space`,
`room`. A setting with max scope `account` may be set at application,
profile or account scope, and at policy scope. Session writes depend on
the `session` flag instead.

A value found at a scope narrower than the setting's max scope is
**ignored with a warning diagnostic**. VS Code drops such keys silently
([research/config.md](research/config.md) §1); kyubi shows them. The
per-scope schemas leave such keys out, so external editors flag them as
well.

Security-relevant settings get a broad max scope. Tor and proxy
settings, the key-pool switch and settings sync are `application`,
`profile` or `account`, so no room or space state can reach them.

### Layer order

The stack for a context is built **scope-major**. Every layer of one
scope comes before every layer of the next scope. Within a scope, plain
values come first, then the condition blocks that hold, in the order of
[Condition blocks](#ordering). For a context (account A, room R) in a
window with profile P:

1. default: plain, then conditional defaults
2. application: plain, then its condition blocks
3. profile: for each profile in P's `extends` chain, from the root to P,
   plain then condition blocks
4. account A: plain, then condition blocks
5. space chain of R as A sees it, outermost space first: for each space,
   its table plain, then its condition blocks (the
   [sealed](#sealed-room-settings) values set over an old table's)
6. room R's table: plain, then condition blocks
7. session
8. policy: user lock file, then machine file, then the derived policy
   values (plain values only)

`kyubi-core` builds this order itself from each layer's key (see
[Interface](#interface)), so `kyubi-settings` only supplies the layers.

A context without a room (account-wide lookups such as presence) stops
after step 4 and skips to session and policy. For an (account, space)
context the space itself is the innermost entry of its own chain and
there is no room layer.

## Profiles

A **profile** is a named overlay. Every window has exactly one active
profile ([glossary](architecture.md#glossary)). The profile named
`default` always exists; its file is optional.

### extends chains

A profile file may name one base with the reserved top-level key
`extends: "<name>"`. The profile layer is the base's layer with the
profile's own values over it, applied recursively. This is per-key
inheritance, which VS Code profiles do not offer
([research/config.md](research/config.md) §1, VS Code issue 188612).

- The chain is read from the root to the active profile, and each
  profile contributes its plain values, then its condition blocks.
- `kyubi-core` computes the chain from each profile's `extends` name,
  including the cut described below. `kyubi-settings` only reads the
  names from the files.
- A profile without `extends` sits directly on the application scope.
  `default` may not have `extends`.
- A cycle, a missing base, or a chain longer than 8 is an error
  diagnostic on the `extends` key. The chain is cut just before the
  repeated, missing or ninth profile, so the profile still applies with
  the part of the chain that is valid. A missing or ninth profile then
  counts as a layer that [cannot be read](#what-cannot-be-read).
- [Inspecting a setting](#inspecting-a-setting) names the profile in the
  chain that supplied a value.

**Built-in profiles** (proposed). kyubi ships two: `default`, which is
empty, and `private`, which sets `privacy.screen_capture.exclude = true`
and other values
[privacy-and-security.md](privacy-and-security.md#defaults) assigns to
it. A built-in profile is compiled in like the defaults. A user file
with the same name is layered over it, as if it extended it. The UI
shows built-in values as coming from "profile *private* (built in)".

Zed's `base: user | default` switch, which lets a profile skip the user
file, is not adopted. Application-only settings can never be set in a
profile, so skipping the application file would only drop the user's own
general values.

### What is per profile and what is application-wide

- **Application-wide**: every setting whose max scope is `application`,
  plus the account registry (each account's identity, homeserver,
  network policy, order and `enabled` flag), the keymap file and the
  generated schemas. Switching profiles never changes them. In
  particular a profile cannot turn Tor on or off for an account.
- **Per profile**: every setting whose max scope is `profile` or
  narrower.
- **Accounts belong to profiles**
  ([D37](architecture.md#decision-records), 2026-12-01). Each account
  belongs to one profile, named in the registry, and a window shows only
  its profile's accounts. An account's settings therefore always resolve
  with its own profile's layers, so settings that act on an account
  rather than on a view (presence, desktop notification delivery,
  publishing the timezone) have one value without any special case. The
  earlier rule that such settings skip the profile layer is dropped, and
  so is Q23, which it raised.

#### How a window picks its profile

A window shows one active profile's workspace
([D240](architecture.md#decision-records)), and a profile's accounts
connect only while it is active
([D134](architecture.md#decision-records)). At launch (**proposed**,
D241):

1. `kyubi --choose-profile` shows the list of profiles with nothing
   connected, for this start alone
   ([D1340](architecture.md#decision-records)). The menu of the
   taskbar's icon starts Kyubi so. Where Kyubi runs already, that one
   shows its list. It is refused beside `--profile`.
2. Otherwise `kyubi --profile <name>` on the command line. A name that
   is no profile is refused before anything starts.
3. Otherwise `general.start.profile`: `last` (the default), `ask`, or a
   profile's name.
4. `last` is the profile last shown, kept sealed with the windows'
   layouts. With no record of one, `default`.

`ask`, a name that is no profile and a last profile that is gone show
the list of profiles, with nothing connected. `kyubi-core` decides from
these inputs; a profile is never activated in the place of another.

`profile::Switch { name }` shows another profile in the window,
activating it first if it is not active, and leaves the one it switches
from running. `profile::Unload { name }` disconnects an active profile.
An account names no default profile of its own (Q5): the profile it
belongs to is its profile.

## Condition blocks

A **condition block** is a key like `"[dm]"` inside a scope's file. It
holds overrides that apply where the condition holds
([glossary](architecture.md#glossary)), the analogue of VS Code's
`"[python]"`.

### The initial set

| Condition | Holds when | Computed from | Can another member make it hold? | Trust |
|---|---|---|---|---|
| `[os=linux]`, `[os=macos]`, `[os=windows]` | kyubi runs on that system; FreeBSD counts as Linux ([D530](architecture.md#decision-records)) | the build | no | trusted |
| `[dm]` | The room is a direct chat for this account | `m.direct` account data, which the SDK updates from the `is_direct` flag on the inviter's `m.room.member` event | yes: the inviter sets `is_direct` | untrusted |
| `[encrypted]` | The room has `m.room.encryption` state | room state | yes: any member with the power to send it | untrusted |
| `[public]` | The room is not private: its `m.room.join_rules` `join_rule` is not `invite`, `knock`, `restricted` or `knock_restricted`, or it is unknown | room state | yes: room admins | untrusted |
| `[invite]` | This account's membership is `invite` | the invite's `m.room.member` event | yes: the inviter | untrusted |
| `[low_priority]` | The room has the `m.lowpriority` tag | room tags in this account's own account data | no: only the user sets them | trusted |
| `[favourite]` | The room has the `m.favourite` tag | room tags in this account's own account data | no: only the user sets them | trusted |
| `[thread]` | The lookup is for a thread panel. Since 2026-12-22 these honour it: read receipts, typing notices, `writing.composer.confirm_send`, `writing.composer.markdown`, `writing.composer.read_only`, `writing.composer.paste_check`, `composer.long_messages.*` (since 2026-12-23), `privacy.attachments.unstrippable` for a file sent in a thread (since 2026-12-23) and how an unsupported event is shown. What is asked once for a whole room (module switches, media and previews, avatars, notifications) does not | the panel's own kind | no | trusted |

`[public]` uses the same definition of "private" as
`m.media_preview_config`'s `private` value, including treating an
unknown join rule as public
([spec main, media preview configuration](https://github.com/matrix-org/matrix-spec/blob/main/content/client-server-api/modules/media_preview_config.md)).

The trust rule is the [glossary](architecture.md#glossary)'s: a
condition block is an untrusted layer when its facts come from room
state other members control. `[dm]` counts as such although `m.direct`
is account data, because the SDK fills it from the inviter's `is_direct`
flag, so an inviter can make a room a direct chat. Room tags are written
only by the user's own clients, so `[low_priority]` and `[favourite]`
are trusted. The homeserver serves those tags and could change them, as
it could any account data. The design accepts that: the
[threat model](privacy-and-security.md#adversaries) already lets the
homeserver serve false data. A forged tag can apply the values in the
user's own `[favourite]` or `[low_priority]` blocks to another room,
including a loosened security setting, and nothing more. Trust is a
property of the condition, decided in `kyubi-core` from the block's
condition set, so no shell code assigns it.

The set is fixed in `kyubi-core`'s condition model, which decides from a
context's facts whether each condition holds, `[public]`'s join-rule
test included. `kyubi-settings` only parses the identifiers in a file.
Feature modules may not add conditions in the first release. Adding one
is a change to this document and to that model.

### Syntax and content

- A block's key is one or more identifiers: `"[dm]"`,
  `"[dm][encrypted]"`, `"[os=macos]"`. A combined block means **all** of
  its conditions hold.

- The identifiers are normalised to alphabetical order.
  `"[encrypted][dm]"` is the same block as `"[dm][encrypted]"`. Two
  blocks with the same normalised set in one file section are a
  duplicate error, and neither applies.

- Blocks may appear at the top level of any scope file except policy
  files, and inside `rooms` and `spaces` tables. They may not nest, and
  may not contain `rooms`, `spaces` or `extends`.

- **A block with a condition of a room or a panel may contain only
  settings whose max scope is `room`.** Every condition but `[os=…]`
  describes one. Allowing a broader setting in such a block would let
  room state decide an account-wide or application-wide value, which
  breaks the scope non-interference property. Other keys are ignored
  with a diagnostic.

- **A block that asks for the operating system alone may contain what
  its section's plain values may**
  ([D530](architecture.md#decision-records)), since the system is the
  same for every room:

  ```toml
  [appearance.size]
  zoom = 100

  ["[os=windows]".appearance.size]
  zoom = 125

  ["[os=macos]".notifications.taskbar]
  badge = "dot"
  ```

  A block with two systems, such as `"[os=linux][os=macos]"`, never
  holds, and a diagnostic says so. Write one block for each.

- **An edit goes where the value is.** Where the block for this system
  sets a setting in the section being edited, the settings editor, and
  every other action that writes a setting, changes or resets it there.
  The block for this system is the one that asks for it and for nothing
  else. `kyubi-core` decides it (SR-27).

- **A condition another member can make hold may never loosen a security
  setting.** Values from untrusted blocks are clamped toward the safe
  end (see [layer trust](#layer-trust)).

### Ordering

Ordering is **scope-major** (Zed's semantics, not VS Code's). Within one
scope section the layers are:

1. the section's plain values;
2. the blocks that hold, sorted by the number of identifiers, fewest
   first;
3. among blocks with the same number of identifiers, by their normalised
   (alphabetically sorted) identifier lists, compared in turn: `[dm]`
   applies before `[encrypted]`, which applies before `[thread]`, so
   `[thread]` wins a tie with `[dm]`.

This ordering is part of `kyubi-core`'s resolver (see the
[crate map](architecture.md#crate-map)), not of the file readers. Then
the next scope begins. As a result, a room-scope plain value beats a
profile-scope `[dm]` block. The most specific *place* the user edited
wins, and the tooltip says so: "Overridden by: room, `[dm]` in account".

This departs from two things the research recorded. VS Code applies
language blocks after all plain scopes, so a user `[python]` value beats
a workspace plain value. VS Code also ranks a single-language block
above a multi-language one, and its docs warn that a
`[typescript][javascript]` workspace block does not override a
`[javascript]` user block. That ranking is right for VS Code, because
`[typescript][javascript]` means "either language" and is the less
specific block. kyubi's combined block means "both conditions hold",
which is the more specific case, so it ranks higher.

## The space chain

A room's space layers come from **one chain** of spaces, found by
walking from the room to a primary parent, then to that space's primary
parent, and so on. Several parents are never unioned, because their
values would conflict with no meaningful order between them.

### Facts from the spec

These are from the spaces module
([spec v1.19, spaces](https://spec.matrix.org/v1.19/client-server-api/#spaces);
[research/config.md](research/config.md) §4.3 read the source on spec
main):

- `m.space.child` lives in the space and needs power in the space. A
  space admin can attach any room without the room's consent.
- `m.space.parent` lives in the room. It is valid only if a matching
  child event exists or its sender may send `m.space.child` in the
  parent.
- With several `canonical: true` parents, the lowest room ID is used.
- Loops are disallowed but clients must tolerate them.

### The primary-parent rule

The **candidates** for a room R, as account A sees it, are the spaces A
has joined that either list R in an `m.space.child` event or are named
in a valid `m.space.parent` event in R. Spaces A has not joined are not
candidates, because A cannot check their state.

1. If R's table has the reserved key `settings_parent` naming a
   candidate, that candidate is the primary parent.
2. Otherwise, among candidates named by a valid `canonical: true` parent
   event, the lowest room ID.
3. Otherwise R has no primary parent, and no space layer applies to it:
   it takes its account's settings and its own. The room's settings view
   says how many spaces list it and offers "use this space for
   settings", which writes `settings_parent`
   ([Q31](open-questions.md#for-the-user), answered 2026-12-01).

One setting goes further: `writing.several_rooms.keep_out` of a space
holds for every room the space lists
([D237](architecture.md#decision-records)), since it can only keep more
out.

The walk repeats the rule from each space upward. It keeps a visited
set, stops at a space already visited, and stops after 8 spaces. The
chain is ordered outermost first for layering, so a nearer space
overrides a farther one. The UI shows "inherited from space X (primary
of 3)" and offers "use this space for settings", which writes
`settings_parent`.

Space-chain selection is a `kyubi-core` decision (the
[crate map](architecture.md#crate-map) places it there), and so is
everything it rests on: which spaces are candidates and whether each
`m.space.parent` event is valid. `kyubi-matrix` supplies only plain
facts: the child and parent edges, the account's memberships, the
`canonical` flags, each parent event's sender power level and the level
the space requires for `m.space.child`, and the pins.

The rule needs no space order. Where a room is listed is a separate
matter: the navigator's room tree lists it under every space it is in
([D38](architecture.md#decision-records)).

### Trust consequence for space-scoped settings

A space layer applies to a room because of edges other people control. A
hostile admin of space S can attach any room the user is in, and the
user's values for S then reach that room. Therefore:

- A space layer is **untrusted** unless the binding that brings it in is
  pinned. A pin is a `settings_parent` key in the room's table, or in a
  space's own table for the next hop up. Spaces above the first unpinned
  hop stay untrusted.
- An untrusted layer may only **tighten** a security-ordered setting
  ([layer trust](#layer-trust)). Presentation settings, which have no
  safety order, apply from space layers normally.
- Most settings have max scope `room`, which includes space. A
  security-ordered setting that must never come from a space at all gets
  max scope `account`.

Example: the user sets `privacy.activity.read_receipts = "public"` in
community space S. An admin of S attaches the user's private room X. X's
chain now contains S, but S's layer is untrusted for X, so `public`
cannot loosen X's `private` default. In rooms the user pinned to S,
`public` applies. The UI offers "pin all current rooms of S", which pins
the rooms that exist now; rooms attached later are not pinned
automatically.

## Merge kinds, safety orders and layer trust

### The four merge kinds

The four merge kinds are those of the
[glossary](architecture.md#glossary) (decided as terms).

| Merge kind | Combines | Typical types | Example |
|---|---|---|---|
| `replace` | The highest-precedence layer that defines the key wins | scalars, enums, lists that are one value | `writing.composer.send_key` |
| `deep-merge` | Maps merge entry by entry, recursively. Leaves replace | maps keyed by event type, alias name, ... | `messages.timeline.event_visibility` |
| `union` | The result is the union of every defining layer's set, including the default | additive sets | `writing.spelling.languages` |
| `tighten-only` | A narrower layer may only move the value toward the safe end of its order | security-ordered scalars and sets | `privacy.url_previews.client_fetch` |

`null` has no meaning in any format (see [Files and formats](#null)). An
entry inherited through `deep-merge` is switched off with an explicit
value such as `false` or `"hidden"`, never by `null`. `union` cannot
remove an entry a broader scope added. A set that narrower scopes must
be able to shrink is declared `replace` or `tighten-only` instead.

### Safety orders

A **safety order** says which values are safer. Enums and sets declare
it on their type with `#[derive(SafeOrder)]`; bools and integers declare
it on the field with `safe = ...`. The derive rejects it on `union` and
`deep-merge` settings. Each order is a lattice with a **meet**: the
safer of two values, or their greatest lower bound.

| Type | Declared as | Meet |
|---|---|---|
| bool | `safe = false` or `safe = true` | the safe value if either is safe |
| enum | variants listed from safest to least safe | the earlier variant |
| bounded integer | `safe = "lower"` or `safe = "higher"` | `min` or `max` |
| allow-list set | `safe = "subset"` | intersection |
| block-list set | `safe = "superset"` | union |

The order in which a setting's choices are offered is another matter:
from the most to the least, with "off" or "never" last
([D414](architecture.md#decision-records)). An enum whose safety order
begins with "never" or "paused" is turned round for the settings editor
and the schemas by `#[schemars(transform = crate::schema::off_last)]`.

A setting with a safety order is **security-ordered**. Every
security-ordered setting must carry the tag `privacy` or `security`; a
registry test checks this.

### Layer trust

Each layer is **trusted** or **untrusted**. Untrusted layers are
(proposed):

- every space layer whose binding is not pinned;
- every condition block with at least one untrusted condition (`[dm]`,
  `[encrypted]`, `[public]`, `[invite]`), in whichever scope it appears.
  A combined block such as `"[favourite][public]"` is untrusted, because
  another member can make it hold by changing the untrusted half.

`kyubi-core` derives each layer's trust from its scope, its pin flag and
its condition set (see [Interface](#interface)); the shell does not
supply it.

For a security-ordered setting, an untrusted layer's value is always
combined with the result so far by meet. It can make the result safer
and can never make it less safe. This holds whatever the setting's merge
kind. Settings without a safety order take values from untrusted layers
normally.

This is how a `replace` setting that needs a per-room opt-in, such as
`privacy.activity.read_receipts`, stays safe against space admins: the
user can loosen it in a room's own table, and no space binding or
condition can. The same holds for every starred `replace` setting in
[privacy-and-security.md](privacy-and-security.md#defaults).

### The resolution fold

For one setting `k` and the [layer order](#layer-order). The plain
default is the starting value. Conditional defaults are ordinary layers
of step 1 and pass through the loop like any other block, so an
untrusted conditional default can only tighten a security-ordered
setting. Whether a layer may set `k` is one `kyubi-core` predicate; the
diagnostics and the schemas use the same one, so a key the fold skips is
always a key the user is told about.

```text
acc      := plain default of k
anchored := false
for each layer L in order, skipping layers that do not define k and layers that
        may not set k (max scope, condition-block content rule, session flag,
        restricted, a non-empty value outside nonempty_scopes):
    v := L[k]
    if k is security-ordered and L is untrusted:
        acc := meet(acc, v); anchored := true
    elif L is a policy layer:
        acc := v;            anchored := true
    elif merge(k) = tighten-only:
        if anchored: acc := meet(acc, v)
        else:        acc := v; anchored := true
    elif merge(k) = replace:    acc := v
    elif merge(k) = deep-merge: acc := deep_merge(acc, v)
    elif merge(k) = union:      acc := acc ∪ v
return acc
```

- **Does the default participate?** Not in a trusted anchor. The first
  trusted layer that defines a tighten-only setting sets it, even to a
  less safe value than the default, so the user can loosen a setting at
  the broadest scope they choose. An untrusted first layer is met with
  the default, so it can never loosen past the default.
- **Session** is trusted. It replaces `replace` settings and only
  tightens `tighten-only` ones.
- **Policy** pins. Policy layers are plain values and always trusted, so
  the untrusted branch never applies to them. The derived policy values
  come after both policy files, so they win over a machine file that
  says otherwise. Each one is the safe end of its order, so winning can
  only make the result safer.
- **Non-empty values outside `nonempty_scopes`** are skipped like any
  other value a layer may not set, and that includes policy layers. A
  policy file can therefore pin such a set to `[]`, which forbids every
  grant, but cannot grant one. Session layers never hold such a setting,
  because the derive rejects `nonempty_scopes` together with
  `session = true`.

Worked examples:

1. `privacy.url_previews.client_fetch` is `tighten-only`, ordered
   `false` ⊑ `true`, max scope `account`. The application file says
   `true`, which anchors. The `private` profile says `false`: meet gives
   `false`. Account A then says `true`: meet keeps `false`. A narrower
   scope cannot loosen what a broader one set, as the glossary's
   definition requires.
2. `privacy.activity.read_receipts` is `replace`, ordered `none` ⊑
   `private` ⊑ `public`, default `private`. Space S says `public` and is
   unpinned for room X: meet gives `private`. Room Y is pinned to S, so
   S is trusted for Y and `public` replaces. Room Y's own table then
   says `none`, which replaces again.
3. `privacy.media.autoload` is `replace`, ordered `never` ⊑ `joined` ⊑
   `all`, default `joined`. The account's `[dm]` block says `all`:
   `[dm]` is untrusted, so meet keeps `joined`. Its `[public]` block
   says `never`: meet gives `never` in public rooms. To load everything
   in one direct chat, the user sets `all` in that room's table, which
   is trusted.
4. The machine policy says `security.key_pool.enabled = false`. Every
   other layer is irrelevant and the result is `false`.
5. Account A uses `tor`. The user's application file sets
   `privacy.third_parties.calls = true`. The derived policy values hold
   `privacy.third_parties.calls = false` for A's contexts, so calls stay
   off in every room seen through A. For account B, which uses `direct`,
   the application value applies.
6. A set of `acct-id`s has `nonempty_scopes = [space, room]`. (The first
   such key, `key_share.share_with`, was withdrawn by D46;
   `kyubi-settings`' tests exercise the rule with `grants.share_with`, a
   key with the same metadata that only their test binary registers.)
   Account A's top level says `["acct-…B"]`: the value is non-empty at
   account scope, so the fold skips it and the diagnostic
   `nonempty-scope` names it. Room R's table says `["acct-…B"]`, which
   counts, and the result for R is `["acct-…B"]`. An unpinned space S
   says `["acct-…B", "acct-…C"]` for room X: S is untrusted, so its list
   is met with the default `[]` and X gets `[]`.

## Where a setting goes

Every setting has one place, and its key says which:
`area.section.name`, as in `notifications.quiet.hours`
([D1190](architecture.md#decision-records)). The area is a heading in
the sidebar of the settings editor, the section an entry under it, and
the name a row. A settings file has the same three levels, so whoever
knows one knows the other.
[`areas.rs`](../crates/kyubi-settings/src/areas.rs) in `kyubi-settings`
is the one list of areas and sections, with their titles and their
order.

| Area | What its settings change |
|---|---|
| `general` | the profile, how Kyubi starts, and links |
| `accounts` | what an account is called, and when it connects |
| `appearance` | colours, sizes, fonts, icons and shapes, wherever they are drawn |
| `interface` | one part of the window: the navigator, tabs, panels, the status bar, the map |
| `controls` | keys and the mouse |
| `messages` | reading: timelines, media, reactions, threads, search |
| `writing` | the composer, and everything on its way out |
| `notifications` | what notifies, what a notification shows, and when it is quiet |
| `privacy` | what others can learn about the user: other people, servers, or someone who looks at the screen |
| `security` | keys: locking them away, and whom encrypted messages go to or come from |
| `network` | the way to the homeserver, for Tor and for every other connection |
| `advanced` | what few people need, such as logs |
| `labs` | the switches of [experiments](features-and-mscs.md#settings-contributions), the only area without sections: `labs.bots` |

### Adding a setting

1. **Ask whether it should be a setting.** The answer to "should it do A
   or B?" is usually "the user chooses, and the private one is the
   default". Matters of taste get a setting with a default too. Only
   what protects the user without costing them anything stays fixed, and
   what marks them out from other users of matrix-rust-sdk
   ([D23](architecture.md#decision-records)).
2. **Find the section by what the setting changes,** in the words of
   someone who looks for it. Neither the reason for it nor the crate
   that reads it decides. The pictures in a message are in
   `messages.media`. Whether they load without a click is in
   `privacy.media`, since loading tells a server something. How long
   Kyubi keeps logs is in `advanced.logs`, though logs are private.
3. **Does it fit two sections?** Put it where someone would look who
   doesn't know the other reason, and give it the other one as a tag or
   a keyword. Search and `@tag:privacy` find it from there. A setting
   never stands in two places.
4. **Open a new section** for two or more settings that one short title
   covers, or for one that fits no section there is. Add its line to
   `areas.rs`, near its neighbours. Don't name a section "Other",
   "Miscellaneous" or after a crate, a module or an MSC. A new area is a
   decision: it gets a D-record.
5. **Name it after what it says when it is on,** in `snake_case`:
   `pinned_names`, not `hide_pinned_names`. Leave out what the area and
   the section say already: `notifications.quiet.from`, not
   `quiet_from`. A unit goes at the end (`auto_lock_minutes`). The
   values of a choice are in kebab-case, the safest first.
6. **Write its title and its description.** The first line of the doc
   comment is `# Title`, in words that read on their own, since search
   shows a row without its section. The text under it says what happens,
   what others can see, and what the other choice costs.
7. **Say what is safe.** A setting of privacy or security has a
   [safety order](#safety-orders). Its safe end is what counts when
   [the value or the file can't be read](#what-cannot-be-read), and as
   far as a value that is not the user's own may go. Its default is the
   private choice; where that would break something people expect, the
   description says what the default gives away.
8. **Choose its [max scope](#max-scope)**, the narrowest place where a
   different value makes sense, and its `keywords`: the words that other
   programs use for it.
9. **Read it in the change that adds it.** A row in the settings editor
   that changes nothing is a bug to whoever tries it. `readers.rs`, a
   test of `kyubi-settings`, fails for a setting that no source reads.
   One that has to wait for its effect is `unlisted` until then, and its
   description says "Not applied yet", which the same test holds
   together.
10. **Add its row** to the [outline](#initial-registry-outline) below,
   and regenerate the pinned schemas
   ([testing-and-automation.md](testing-and-automation.md)).

A feature module's settings follow the same rules. Its struct says
`feature = "<id>"`, which is how the editor knows the module; the key
doesn't have to. Threads, for instance, have `messages.threads.*`.

Tests fail on a key whose section is not in `areas.rs`, and on a key
that lies inside another. To move or rename a setting, see
[A renamed key](#a-renamed-key).

## Setting metadata

The derive emits one `SettingMeta` per key. The fields mirror VS Code's
configuration contribution fields where they mean the same thing
([research/config.md](research/config.md) §1).

| Field | Values | Default | Meaning |
|---|---|---|---|
| `key` | `area.section.name`, or `labs.name` | derived | Stable ID ([where a setting goes](#where-a-setting-goes)) |
| `title` | text | field name, humanised | Label in the UI; a leading `# Heading` in the doc comment overrides it |
| `description` | Markdown | the doc comment | Shown in the UI and emitted as `markdownDescription` and plain `description` |
| `max_scope` | `application`, `profile`, `account`, `space`, `room` | `room` | Narrowest scope that may set it ([max scope](#max-scope)) |
| `merge` | `replace`, `deep-merge`, `union`, `tighten-only` | `replace` | [Merge kind](#the-four-merge-kinds) |
| safety order | on the value type or the field | none | Makes the setting security-ordered |
| `effect` | `view`, `account` | `view` | `account` marks a setting that acts on the account, for the settings editor; since [D37](architecture.md#decision-records) it changes nothing in resolution |
| `session` | bool | `false` | May be set at session scope |
| `restricted` | bool | `false` | Accepted only from local files and policy, never from settings sync or session; the UI asks before loosening it |
| `nonempty_scopes` | list of scopes | every scope | For a set whose safe end is the empty set: the scopes at which a non-empty value counts. At any other scope, policy included, only the empty value is accepted, and a non-empty one is ignored with a diagnostic. The resolver enforces it through `permits` (proposed) |
| `sync` | `never`, `opt-in`, `default` | `never` | Whether [settings sync](#optional-settings-sync-one-encrypted-blob) carries it. `application` max scope forces `never` |
| `storage` | `files`, `homeserver(...)` | `files` | Where the value lives ([account data](#settings-in-matrix-account-data)) |
| `tags` | list | none | Filters and rules: `privacy`, `security`, `network`, `third-party`, `experimental`, `accessibility`, `homeserver` |
| `order` | integer | declaration order | Position within the group in the UI |
| `keywords` | list | none | Extra search terms |
| `deprecated` | message, optional `renamed_to` | none | From `#[deprecated(note = ...)]`; hidden in the UI unless set |
| enum descriptions | Markdown per variant | the variants' doc comments | Shown in dropdowns, emitted to the schema |
| `identifies` | bool | none | Whether the value can say who the user is, or name a room or a person. It is then kept out of any text shown outside kyubi ([D621](architecture.md#decision-records)). A setting that takes free text and may be set on an account, a space or a room must say `true` or `false`; a registry test checks it |
| `feature` | module ID | none | Set for groups a feature module contributes |
| `unlisted` | bool | `false` | Whether the settings editor leaves it out, because only the interface writes it, such as a space's place on the rail (D940), or because nothing reads it yet. A file may still set it, and the schema has it |

Rules on the metadata, checked by the derive at compile time or by a
registry test:

- `tighten-only` requires a safety order. `union` requires a set type
  and `deep-merge` a map or struct type. Neither may have a safety
  order.
- `max_scope = "application"` implies `sync = never`.
- `nonempty_scopes` requires a set type with the safety order `subset`,
  so the empty set is its safe end, a default of the empty set, and
  `session = false`. Every listed scope must be settable under the key's
  max scope.
- A setting that switches a third-party path of the
  [D16](architecture.md#decision-records) egress inventory carries the
  tag `third-party`. Such a setting must be security-ordered,
  `tighten-only` and `restricted`, and its default must be its safe end
  (off), as the third-party egress review requires. This is the setting
  that D16's egress decision reads when it asks whether a third-party
  destination is on for a context.
- A `homeserver(...)` setting has no file layers (see
  [account data](#settings-in-matrix-account-data)).
- Keys are unique across the registry, and no group is named after a
  reserved top-level key (`extends`, `rooms`, `spaces`,
  `settings_parent`, `$schema`).
- An inline code span in a description that names a registered key, such
  as `` `privacy.activity.read_receipts` ``, becomes a link in the UI. A
  test fails on spans that look like keys but are not registered.
- A key that was [renamed](#a-renamed-key) still counts, with a warning.
- *Not built:* a deprecated key with `renamed_to` is still read and
  mapped to the new key, with a warning whose quick fix renames the key
  in the file through the lossless editor.

### A renamed key

A setting that moves keeps the values that files hold under its former
key. To rename one, change its group or its field and add a row, former
key first, to `RENAMED` in
[`renamed.rs`](../crates/kyubi-settings/src/renamed.rs). Then run
`just setting-keys`, which writes the new key wherever code, tests and
documents have the former one
([D1191](architecture.md#decision-records)). `just lint` fails while a
former key is left. A branch that merges a master with such a rename
runs the command too.

The reader takes the former key for the setting's own wherever it stands
and however it is written, flat or nested, and gives the file a
`renamed` warning that names the new key. A change of the setting
changes that line, and a reset removes it, so the former key never
brings an old value back. A section that holds both keys gives the
setting twice, and none of them is used, as for any other
[duplicate](#what-cannot-be-read). A former key never becomes the key of
another setting, and a key never lies inside a former one.

Until the first release nobody but the developers has files with former
keys, so the rows go before it ([TODO.md](../TODO.md), "Drop the former
setting keys").

## The derive and the registry

`#[derive(Setting)]` lives in `kyubi-settings-macros` (decided by D9 and
the [crate map](architecture.md#crate-map)). For one group struct it
generates:

1. the **content twin**: a struct of the same shape with every field
   `Option`, deriving `serde::Deserialize` and `schemars::JsonSchema`.
   One instance per layer holds what that layer sets;
2. a `JsonSchema` with doc comments as descriptions and kyubi's metadata
   as extension keywords, through schemars'
   `#[schemars(extend("x-kyubi-..." = ...))]`
   ([schemars 1.2.3](https://docs.rs/schemars/1.2.3/schemars/));
3. a static
   `SettingGroup { prefix, metas: &[SettingMeta], schema_fn, ... }`
   registered with `inventory::submit!`;
4. `impl Setting for T`, whose `from_resolved` builds the typed struct
   from the resolver's values, so code reads
   `UrlPreviews::get(cx, &context).server`.

The registry is `inventory::iter::<SettingGroup>` at startup, frozen
into a `Registry` that gives each key a dense `SettingId` for
`kyubi-core`. Feature modules contribute groups the same way, with
`feature = "<id>"`, so adding an MSC with settings means adding a struct
([features-and-mscs.md](features-and-mscs.md)).

The example below is **illustrative**: the attribute names are proposed,
and the macro does not exist yet.

```rust
use kyubi_settings::{SafeOrder, Setting};

/// # Link previews
/// Whether previews of links in messages are fetched, and by whom.
#[derive(Setting)]
#[setting(group = "privacy.url_previews", order = 30)]
pub struct UrlPreviews {
    /// Ask your homeserver to fetch a preview of each link.
    ///
    /// The homeserver then visits the linked site. Previews are never
    /// requested in encrypted rooms, whatever this says.
    #[setting(max_scope = "room", merge = "replace", safe = false,
              sync = "default", tags = ["privacy", "network"],
              keywords = ["url", "link"], order = 10)]
    pub server: bool,

    /// Let kyubi fetch link previews itself, over the account's network policy.
    #[setting(max_scope = "account", merge = "tighten-only", safe = false,
              tags = ["privacy", "network"], restricted, order = 20)]
    pub client_fetch: bool,

    /// Show previews that the sender attached to the message.
    ///
    /// No third party is contacted. Their images follow
    /// `privacy.media.autoload`.
    #[setting(max_scope = "room", tags = ["privacy"], order = 30)]
    pub render_bundled: bool,
}

impl Default for UrlPreviews {
    fn default() -> Self {
        Self { server: false, client_fetch: false, render_bundled: true }
    }
}

/// When media and avatars load without a click.
/// Variants are listed from the safest to the least safe.
#[derive(SafeOrder, Default, Clone, Copy, PartialEq, Eq,
         serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum MediaAutoload {
    /// Never load media until you click it.
    Never,
    /// Load media in rooms you have joined. Invites, room previews and the
    /// room directory wait until you join or click.
    #[default]
    Joined,
    /// Load media everywhere, including invites and previews.
    All,
}
```

Runtime enums, whose variants are only known at startup (theme names,
action names, module IDs), are injected into the generated schema by
replacing the subschema, as Zed does with `replace_subschema`
([research/config.md](research/config.md) §2).

**As built** (M3, 2026-12-01). The derive in `kyubi-settings-macros`
takes the attribute names of the example above. An enum field's safety
order is declared on the field as `safe = "variants"`, which requires
the enum to derive `SafeOrder`, so a missing order is a compile error. A
setting that [gets a new key](#a-renamed-key) is listed in
`kyubi_settings::RENAMED`. Each `SettingMeta` carries function pointers
for its default (serialized from the group's `Default`), its value
schema and a typed check through `serde_path_to_error`. The `x-kyubi-*`
keywords, `markdownDescription`, `enumDescriptions` and `default` are
added by the schema generator (`kyubi_settings::schema`) rather than
through schemars' `extend`, so the derive emits no schema keywords of
its own. The generator takes the `permits` answer as an argument,
because that answer is `kyubi-core`'s (D15). The rules the attributes
alone decide (tighten-only needs an order, union and deep-merge have
none, application implies `sync = never`, the `nonempty_scopes` and
`third-party` rules, the privacy or security tag on a security-ordered
key) fail the build; the rules that need the type or the default are
registry tests.

## Initial registry outline

[Where a setting goes](#where-a-setting-goes) says how the keys below
are chosen. They are the first release's, plus those of a few paths
marked "not in the first release" that the egress review needs named
now. The table has every key that
[privacy-and-security.md](privacy-and-security.md#defaults),
[ui-and-keyboard.md](ui-and-keyboard.md) and
[accounts-and-crypto.md](accounts-and-crypto.md#settings-introduced-here)
define. Some are only named here:

- `privacy.third_parties.gifs`, `privacy.third_parties.widgets`,
  `privacy.third_parties.integration_manager` and
  `privacy.third_parties.map_tiles`, reserved for
  [third-party egress](#third-party-egress-keys) paths that are not in
  the first release.

`accounts.marker_color`, which was here with its `auto` default, was
removed on 2026-12-21 ([D140](architecture.md#decision-records)): an
account's colour is its identity colour or neutral. A file that still
sets it gets the reader's `unknown-key` warning.

`labs.*` follows the module IDs of
[features-and-mscs.md](features-and-mscs.md). "Ordered" means
security-ordered, with the safe end first.

| Key | Values (default in bold) | Max scope | Merge | Notes |
|---|---|---|---|---|
| `appearance.colours.mode` | **`system`**, `light`, `dark` | profile | replace | R3. Read since 2026-12-16, for the window's profile since 2026-12-21 ([D145](architecture.md#decision-records)). gpui-component's theme is one global, so two windows of different modes wait for [Q424](open-questions.md#settled-by-a-test-or-prototype) ([ui-and-keyboard.md](ui-and-keyboard.md#themes-and-appearance)) |
| `appearance.colours.contrast` | **`system`**, `normal`, `high` | profile | replace | whether the light and dark themes are the high-contrast ones, by default as the operating system asks ([D400, D401](architecture.md#decision-records), [ui-and-keyboard.md](ui-and-keyboard.md#high-contrast)). `appearance::SetContrast` writes it to the window's profile; of two windows whose profiles differ, the last to apply its own wins for gpui-component's widgets, as with `appearance.colours.mode` ([Q424](open-questions.md#settled-by-a-test-or-prototype)). Read since 2026-12-22 |
| `appearance.size.zoom` | whole number from 50 to 300, default **100** | profile | replace | how large everything in the window is drawn, in percent of its usual size ([D170](architecture.md#decision-records), [ui-and-keyboard.md](ui-and-keyboard.md#interface-zoom)). `secondary-+`, `secondary--` and `secondary-0` change it where it is set: in the profile that has its own, and else in the application's file (D1311); of two windows whose profiles differ, the last to apply its own wins, as with `appearance.colours.mode` ([Q424](open-questions.md#settled-by-a-test-or-prototype)). Read since 2026-12-21 |
| `appearance.colours.theme` | ID of a bundled theme or of a folder in `<config>/themes`, default **`kyubi`** | profile | replace | the theme everything is drawn in ([D880, D881](architecture.md#decision-records), [ui-and-keyboard.md](ui-and-keyboard.md#theme-files-and-tokens)). `appearance::SelectTheme` writes it to the window's profile. An ID that is not found draws Kyubi's own and says so. Of two windows whose profiles differ, the last to apply its own wins for gpui-component's widgets, as with `appearance.colours.mode`. Read since 2026-12-25, in place of `light_theme` and `dark_theme`, which were never built |
| `appearance.from.<part>` | theme ID, default empty: the chosen theme | profile | replace | the theme one part comes from: `light_colours`, `dark_colours`, each with its high-contrast version, and since 2026-12-26 `shape`, `fonts`, `icons` and `window` ([D881, D886](architecture.md#decision-records)). A theme can say the same in its file, and this wins over it; saving in the theme editor moves it there ([D1210](architecture.md#decision-records)). Read since 2026-12-25 |
| `appearance.colours.system` | **`theme`**, `accent`, `off` | profile | replace | which of the system's colours are used: those the theme asks for, those and the accent colour in every theme, for its accent, links and the focus ring, or none. All are made readable ([D1221](architecture.md#decision-records)). In place of `appearance.window.system_accent`. Read since 2027-01-01 |
| `appearance.shape.<name>` | `corners` 0 to 32, default **5**; `panel_corners` 0 to 32 or **`auto`**; `round_people` **`true`**, `false`; `spacing` 50 to 200, default **100** (percent); `gaps` 0 to 40, default **0**; `message_cards` **`false`**, `true`; `message_gaps` 0 to 24, default **6**; `lines` 0 to 6, default **1**; `focus_line` 0 to 6 or **`auto`**, as `lines` and at least 1; `shadows` 0 to 64, default **15**; `panel_shadows` 0 to 64, default **0**; `raised` **`false`**, `true` | profile | replace | how the interface is shaped, in pixels at the usual zoom. The chosen theme can put its own values in the place of these defaults ([D886, D1008, D1133](architecture.md#decision-records), [ui-and-keyboard.md](ui-and-keyboard.md#theme-files-and-tokens)). Read since 2026-12-26 |
| `appearance.shape.panel_borders`, `.card_borders` | **`hairline`**, `none`, `solid` | profile | replace | the line round a panel where there are gaps between panels, and round a message's card. The frame that marks the focus stays, and in high contrast a theme can't take the line away ([D1223](architecture.md#decision-records)). Read since 2027-01-01, as are the rest of `appearance.shape` below |
| `appearance.shape.card_padding` | whole number from 4 to 24, default **10** | profile | replace | the room inside a message's card |
| `appearance.shape.navigator_style` | **`panel`**, `embedded`, `floating` | profile | replace | whether the navigator, alone in a dock beside the centre, is a panel as others are, lies on the window itself, or floats on a card of its own |
| `appearance.shape.selection_style` | **`fill`**, `bar`, `pill`, `outline` | profile | replace | what marks the chosen row in the navigator, the lists of rooms in a space, the settings' sections and the command palette, beside the colour behind it |
| `appearance.shape.focus_line_double` | **`false`**, `true` | profile | replace | whether the field with the keys has a second outline, dark in a dark look and light in a light one |
| `appearance.shape.window_bar_line` | **`true`**, `false` | profile | replace | whether a line divides the window bar from what is under it |
| `appearance.shape.tab_style` | **`kyubi`**, `fluent`, `macos`, `adwaita`, `breeze` | profile | replace | the look of tabs |
| `appearance.shape.tab_close_side` | **`auto`**, `left`, `right` | profile | replace | the side of a tab's button to close it; `auto` is the left for tabs as in macOS, and the right for others |
| `appearance.shape.dim_style`, `.dim_strength` | **`fade`**, `shade`; 0 to 80, default **35** (percent) | profile | replace | whether what `interface.panels.focus_mark` dims fades into its ground or lies in a shade of black, and how much |
| `appearance.shape.dialog_shade` | whole number from 0 to 80, default **0** | profile | replace | how much black lies over the window behind the command palette and the other dialogs over it, in percent |
| `appearance.fonts.interface`, `.code` | name of a font that a theme brings or of a font family, or `system`, defaults **`Source Sans 3`** and **`Source Code Pro`** | profile | replace | the font of the interface, and of code in messages, text files, Matrix IDs, addresses, keys and times ([D888, D1009](architecture.md#decision-records)). A name that is not found draws Kyubi's own and says so. `system` is the font the desktop uses itself, and Kyubi's own where that is not found ([D1220](architecture.md#decision-records)). A theme can put its own in the place of the defaults. Read since 2026-12-26 |
| `appearance.fonts.messages` | as `appearance.fonts.interface`, or **`interface`** | profile | replace | the font of messages and of the field they are written in. `interface` is the font of the interface, whichever that is ([D1212](architecture.md#decision-records)). Names, lists, menus and the one-line quote of a replied message keep the interface's. Read since 2027-01-02 |
| `appearance.fonts.files` | `true` or `false` by the digest of a font's files, default empty | application | deep-merge | whether the font files a theme brings may be used, for exactly those files ([D1006](architecture.md#decision-records)). A theme can't set it. `appearance::UseThemeFonts` and `appearance::KeepOwnFonts` write it; a font without an answer is asked about. Read since 2026-12-26 |
| `appearance.window.effect` | **`solid`**, `mica`, `mica-alt`, `acrylic`, `vibrancy`, `liquid-glass`, `blur`, `clear` | profile | replace | what shows through the window, drawn as the nearest thing the system has, which the editor names where it is another ([D1222](architecture.md#decision-records)). The user's own choice is drawn whatever the system's setting for transparency says, and a theme's gives way to it ([D884, D1000, D1008](architecture.md#decision-records), [ui-and-keyboard.md](ui-and-keyboard.md#theme-files-and-tokens)). Read since 2026-12-26, as are the rest of these; a theme can give all of them |
| `appearance.window.opacity` | whole number from 0 to 100, default **80** | profile | replace | how much of the theme's colour covers what shows through the window bar, the status bar and every part that says `auto`, in percent |
| `appearance.window.navigator_opacity`, `.messages_opacity`, `.cards_opacity` | whole number from 0 to 100, or **`auto`** | profile | replace | the same for the navigator in a dock, for every other panel, and for what lies on a panel in a colour of its own: fields, cards, code and marked rows. `auto` is the opacity above for the navigator and over a picture for messages, and otherwise solid ([D1008](architecture.md#decision-records)) |
| `appearance.window.overlays_opacity` | whole number from 0 to 100, or **`auto`** | profile | replace | the same for menus, dialogs, tooltips and a dock over the centre, also in a solid window; `auto` is solid ([D1133](architecture.md#decision-records)). Read since 2026-12-27 |
| `appearance.window.keep_readable` | **`true`**, `false` | profile | replace | whether more is covered, and less grain drawn, where text could be lost |
| `appearance.window.in_high_contrast` | **`false`**, `true` | profile | replace | whether the effect, the picture, the grain and the system's own colours are there in high contrast too, where text is then kept at 7:1 ([D1008](architecture.md#decision-records)) |
| `appearance.window.grain` | whole number from 0 to 100, default **0** | profile | replace | how strong the grain on the panels is, in percent ([D1002, D1008](architecture.md#decision-records)) |
| `appearance.window.picture` | path of a file, or in a theme the name of one in its `images` folder; default empty: the theme's; `none` for no picture | profile | replace | a picture behind everything in the window, on Windows only from a drive of this computer ([D1004, D1007](architecture.md#decision-records), [ui-and-keyboard.md](ui-and-keyboard.md#theme-files-and-tokens)) |
| `appearance.window.picture_fit` | **`fill`**, `tile` | profile | replace | whether the picture fills the window or is repeated |
| `appearance.window.controls_style` | **`theme`**, `system`, `fluent`, `macos`, `adwaita`, `breeze` | profile | replace | the look of the window's own buttons: in the theme's colours, as the system has them, or as another one does ([D1223](architecture.md#decision-records)). Read since 2027-01-01, as are the rest of `appearance.window` below |
| `appearance.window.controls_placement` | **`system`**, `left`, `right`, `none` | profile | replace | where they are. `system` is the right on Windows, the left on macOS, and what the desktop's settings say on Linux |
| `appearance.window.header_merge` | **`separate`**, `unified` | profile | replace | whether the header of a room that is alone in the centre stands in the window bar, where that has room |
| `appearance.window.show_app_name` | **`true`**, `false` | profile | replace | whether the window bar says Kyubi's name |
| `appearance.window.frame` | **`integrated`**, `system` | profile | replace | whether Kyubi draws the top of the window, or the system puts a title bar over it. A change is drawn at once on Linux and in windows that open later on Windows and macOS. A theme can't set it |
| `appearance.custom.<scheme>.<token>` | a colour, default unset | profile | deep-merge | the user's own colours over any theme's, for `light`, `dark`, `light_high_contrast` and `dark_high_contrast`, with the tokens of a theme file. Read since 2026-12-25 |
| `interface.panels.focus_mark` | **`room`**, `accent`, `neutral`, `dim`, `tab-only`, `off` | profile | replace | how the focused panel is marked. By a border while the centre is split: the colour of the room its active tab shows (the accent where it shows none), the theme's accent, or a neutral grey ([D117](architecture.md#decision-records)), drawn one solid pixel wide and mixed 40% into the theme's `border` ([D141](architecture.md#decision-records)). By no border (`off`), or by dimming every other panel of the centre instead (`dim`, in a high-contrast theme too, and all of them while a dock has the focus), both since 2026-12-23 ([D493, D414](architecture.md#decision-records)). By the bar over each of the others being paler alone (`tab-only`, drawn as `accent` in a high-contrast theme), since 2027-01-01 ([D1223](architecture.md#decision-records)). Read since 2026-12-20. |
| `interface.panels.page_width` | whole number from 320 to 4000, or **`auto`** | profile | replace | how wide a page runs in its panel, in design pixels: "Manage room", the page for several rooms, room info, a person, the privacy dashboard, the theme editor, Labs and a new tab. `auto` fills the panel ([D1260](architecture.md#decision-records)). Messages and lists always fill it, and a document that is read and a form in the middle of a panel keep their own width. Read since 2027-01-01 |
| `appearance.accessibility.reduce_motion` | **`system`**, `on`, `off` | profile | replace | whether what moves by itself holds still: gliding, the network map, and animated pictures until they are pressed ([D1220](architecture.md#decision-records), [ui-and-keyboard.md](ui-and-keyboard.md#what-the-system-asks-for)). Read since 2027-01-01, as are the rest of these. Of two windows whose profiles differ the last to apply its own wins |
| `appearance.accessibility.reduce_transparency` | **`system`**, `on`, `off` | profile | replace | whether the window and menus are solid and no picture lies behind them. `on` counts against an effect and an opacity of the user's own too, `off` draws a theme's although the system says no |
| `appearance.accessibility.follow_text_scale` | **`true`**, `false` | profile | replace | whether the system's text size multiplies `appearance.size.zoom`, together from 50 to 300 percent |
| `appearance.accessibility.scrollbars` | **`system`**, `overlay`, `always` | profile | replace | whether scroll bars show as the system's own do, only when they are needed, or always |
| `appearance.accessibility.differentiate_without_colour` | **`system`**, `on`, `off` | profile | replace | whether a count of unread messages with a mention among them has an `@` in front |
| `appearance.accessibility.contrast_theme_colours` | **`true`**, `false` | profile | replace | whether a theme that asks for the system's colours has those of the Windows contrast theme, as they are, while kyubi is in high contrast ([D1221](architecture.md#decision-records)). Read since 2027-01-01 |
| `appearance.identity_colours.expand_palette` | **`true`**, `false` | profile | replace | whether the theme's identity palette grows from its anchors to as many colours as the theme allows (the built-in themes: about 80, at least 0.04 apart in OKLab), so that fewer people, rooms and spaces share one; off, the anchors are the palette ([D117, D120](architecture.md#decision-records)). Read since 2026-12-20 |
| `controls.mouse.smooth_scrolling` | **`true`**, `false` | profile | replace | whether the mouse wheel and jumps to a message glide instead of being there at once ([D1040](architecture.md#decision-records), [ui-and-keyboard.md](ui-and-keyboard.md#smooth-scrolling)); while less motion is asked for nothing glides. Read since 2026-12-26 |
| `appearance.colours.unread_counts` | **`dot`**, `mention` | profile | replace | the colour of a count of unread messages while none of them is a mention: the unread dot's, or the one of counts with a mention ([D1146](architecture.md#decision-records)). Read since 2026-12-31 |
| `appearance.colours.direct_counts` | **`mention`**, `same` | profile | replace | the colour of a direct chat's count of unread messages, and of every number that it is part of: the one of counts with a mention, or as other rooms' ([D1245](architecture.md#decision-records)). It changes nothing about what notifies. Read since 2027-01-01 |
| `interface.navigator.open_account_dot` | **`false`**, `true` | profile | replace | whether the account rail has a small square mark on each account with a tab open ([D1246](architecture.md#decision-records)). Read since 2027-01-01 |
| `appearance.icons.emoji` | **`system`**, `twemoji`, `openmoji`, `noto`, `blobmoji` | profile | replace | the face emoji are drawn in: the platform's own (with Twemoji's flags where it has none), or the bundled Twemoji, OpenMoji, Noto or Blobmoji ([D133, D212](architecture.md#decision-records)). On macOS and Linux the bundled faces draw as `system` until they are shown to draw in colour there (`TODO.md`). Read since 2026-12-21; `noto` and `blobmoji` since 2026-12-22 |
| `appearance.icons.stroke` | whole number from 50 to 200, default **100** | profile | replace | how thick the lines of the icons are, in percent of what Lucide draws them with, a stroke of 2 on its grid of 24 ([D600, D601](architecture.md#decision-records)); applied at once. As for the emoji face, of two windows whose profiles differ the last to apply its own wins. Read since 2026-12-23 |
| `appearance.identity_colours.avatars` | **`true`**, `false` | profile | replace | whether an avatar without a picture has its identity colour, for people, rooms, spaces and accounts wherever they are drawn ([D499](architecture.md#decision-records)). Read since 2026-12-23. It replaces the `…_avatar` and `…_avatars` switches that the row of `appearance.identity_colours.<element>` below still names: they are unknown keys now |
| `interface.status_bar.shown` | **`true`**, `false` | profile | replace | whether the status bar is drawn ([D420](architecture.md#decision-records), [ui-and-keyboard.md](ui-and-keyboard.md#the-status-bar)); hidden, it is still drawn while it has a message. Read since 2026-12-22, as are the next three |
| `interface.status_bar.keys` | **`true`**, `false` | profile | replace | whether it names keys that lead on from where the keyboard is |
| `interface.status_bar.log` | **`true`**, `false` | profile | replace | whether it has the button that shows the log and hides it again ([D436](architecture.md#decision-records)). Read since 2026-12-23 |
| `interface.status_bar.tasks` | **`true`**, `false` | profile | replace | whether it has the button that shows the tasks and hides them again ([D680](architecture.md#decision-records)). Read since 2026-12-23 |
| `interface.status_bar.accounts` | **`true`**, `false` | profile | replace | whether it shows the accounts |
| `interface.status_bar.keep_messages` | **`false`**, `true` | profile | replace | whether a message stays until it is dismissed or replaced, instead of leaving after 6 to 20 seconds |
| `appearance.identity_colours.change_names` | **`at-hand`**, `always`, `never` | profile | replace | when the names of people, rooms and spaces in the lines of a room's changes have their identity colours: while the pointer is on the line or the selection rests on it, at all times, or at no time ([D1407](architecture.md#decision-records)). Read since 2027-01-02 |
| `interface.network_map.max_lines` | whole number from 0 to 200,000, **20,000** | profile | replace | the most lines between people and rooms the network map draws at once: each person's busiest first, then others with messages ([D1281](architecture.md#decision-records), [plans/network-map.md](plans/network-map.md)). More lines need more memory and a faster graphics card |
| `appearance.identity_colours.<element>` | booleans, **`true`** but `composer_user_id` and `composer_room_alias` (**`false`**) | profile | replace | one switch per element that names an account, room or space ([D116](architecture.md#decision-records), [ui-and-keyboard.md](ui-and-keyboard.md#hashed-colours)): `account_rail_{avatar,open_panel,indicator}`, `space_rail_{avatar,indicator,unread}`, `room_list_{space_name,space_avatar,subspace_name,subspace_avatar,name,avatar,indicator,unread}`, `tab_{name,avatar,account_avatar,indicator,account_indicator}`, `title_bar_{name,avatar,accent}`, `composer_{accent,avatar,user_id,room_alias}`, `timeline_{names,avatars,mentions}`, `on_screen_avatar`, `account_manager_avatar`, `verification_avatar`, `status_bar_avatar`, `account_marker`. An account's element off, or before its user ID is known, is neutral, never in a colour from its place (D140). Read since 2026-12-20; the rails' `ring` switches removed and the switch of the dot on an account with a panel open added 2026-12-21 (D127), called `account_rail_presence` until 2026-12-23, `tab_account_indicator` added that day (D496), `space_rail_unread` added the same day (D128), `room_list_unread` added 2026-12-22 (D451), and the five account avatars and `account_marker` the same day (D140) |
| `controls.keyboard.preset` | **`kyubi`**, `standard`, `vim` | application | replace | the default keymap ([D101, D566](architecture.md#decision-records), [ui-and-keyboard.md](ui-and-keyboard.md#default-keymap)); a change counts at once (D565). `keymap.modal` and `keymap.modal_scope` were settings beside it until 2026-12-26; the next start turns them into `vim` or drops them |
| `controls.keyboard.which_key_delay` | whole number from 0 to 900, default **300** | profile | replace | how many milliseconds the first keys of a sequence wait before the keys that can follow are listed ([ui-and-keyboard.md](ui-and-keyboard.md#which-key-overlay)); at 0 they are listed at once. It ends below the second after which GPUI gives up a sequence whose first keys are bound themselves, since the list holds that timeout only once it shows. Read since 2027-01-02 |
| `controls.keyboard.hint_alphabet` | string of hint characters, default `asdfghjklqwertyuiop` (D122) | profile | replace | |
| `controls.keyboard.key_badges` | boolean, default `true` | profile | replace | show the keys of what is on screen while a modifier is held (D861). Read since 2026-12-23, as is the next |
| `controls.keyboard.key_badges_delay_ms` | milliseconds, 0 to 5000, default 500 | profile | replace | how long the modifier is held first; 0 shows them at once |
| `controls.mouse.fast_scroll` | whole number from 1 to 20, default **5** | profile | replace | how many times as far a scroll goes while `alt` is held; 1 scrolls as without it ([D862](architecture.md#decision-records)). Read since 2026-12-23, as is `controls.mouse.wheel_zoom` |
| `controls.mouse.wheel_speed` | whole number from 10 to 1000, default **100** | profile | replace | how far the wheel scrolls, in percent; at 100 a line is 100/3 pixels at a zoom of 100 %, as in a browser ([D1310](architecture.md#decision-records)). Not for a touchpad, and not where the system scrolls by the screen. Read since 2027-01-01 |
| `controls.mouse.wheel_zoom` | **`true`**, `false` | profile | replace | whether scrolling with `ctrl` held, `cmd` on macOS, zooms the interface (D862) |
| `keyboard.focus_enters_docks` | **`true`**, `false` | profile | replace | whether a directional focus move that finds no tab group in its own region crosses into the adjacent one (the centre to the dock on that side, a dock to the centre); `false` keeps focus at the region's edge, and docks are then reached by their own keys ([ui-and-keyboard.md](ui-and-keyboard.md#directional-focus), [D17](architecture.md#decision-records)). `kyubi-core`'s `focus_move` takes the resolved value as its `enters_docks` input ([verification.md](verification.md)) |
| `ui.focus_composer_on_open` | **`true`**, `false` | profile | replace | |
| `network.tor.required` | **`false`**, `true` | profile | tighten-only | ordered `true` ⊑ `false`; the "Tor for all" switch. A [derived policy value](#derived-policy-values) pins `true` on Tails and Whonix. A profile can require Tor for its own accounts and never take back the application's requirement ([D145](architecture.md#decision-records)). Read for each account in its own context, when kyubi starts; turned on later it ends every connection without Tor at once, and turned off it waits until the profile is activated again ([privacy-and-security.md](privacy-and-security.md#network-policies)) |
| `network.connections.default_policy` | **`direct`**, `tor`, `tor-external`, `proxy` | profile | replace | preselected in the form for a new account (read since 2026-12-22), except on Tails and Whonix, where onboarding preselects `tor-external` |
| `network.tor.bridges` | list of bridge lines, default empty | application | replace | restricted; read when kyubi starts (since 2026-12-22) |
| `network.tor.keep_running_minutes` | whole number from 0 to 1440, default **`1`** | application | replace | how long the Tor helper stays after the last account that uses it has stopped ([D1207](architecture.md#decision-records)); read when kyubi starts. Registered 2027-01-02 |
| `network.tor.transports` | map: transport name to executable path, default empty | application | replace | not built; restricted; kyubi bundles none ([D41](architecture.md#decision-records)) |
| `network.tor.detect_environment` | **`true`**, `false` | application | replace | Tails and Whonix detection: accounts use the system's Tor there (`tor-external`), never a second one of kyubi's |
| `network.tor.dormant_when_idle` | **`true`**, `false` | application | replace | |
| `network.tor.circuit` | `hidden`, **`countries`**, `addresses` | account | replace | [D1350](architecture.md#decision-records): what the account's page draws of the relays in its Tor circuit without a press: only which relay is which, the country of each as well, or also its IP address and network. Ordered from `hidden`, the safest. A press shows the addresses until the window loses the focus or the page is left, and another hides them until the page is left. Read each time the page is drawn |
| `accounts.names.device` | device display name the user types, default none | account | replace | [D23](architecture.md#decision-records): with no value, kyubi sends no `initial_device_display_name` at password or SSO login, gives dehydrated devices no name, and clears a name an OAuth authorization server derived where the server allows it ([Q12](open-questions.md#settled-by-a-test-or-prototype)). A typed name is set only after the spec's warning that device names are public; the verified generator offers a neutral name for users who want one. No default names kyubi. Registered 2026-12-12 as a string, empty (the default) for none, with no bound on its length ([Q261](open-questions.md#for-the-user)); nothing reads it yet, and so the settings editor leaves it out (2027-01-02; [TODO.md](../TODO.md), the device rename) |
| `network.connections.expect_vpn` | **`false`**, `true` | account | replace | [D982](architecture.md#decision-records): the account is only to be seen through a VPN on this computer or a proxy. When its homeserver last saw it from a network that is not known to sell a VPN or hosting, the privacy dashboard has a High finding. It means nothing over Tor, and changes nothing about how the account connects. It says what is expected and protects nothing, so it has no safety order |
| `privacy.timing.startup_delay_max_secs` | seconds, bounded, default 30 | application | replace | D11. Also bounds each Tor account's gate delay after a helper restart (TM-10, proposed; [Q120](open-questions.md#for-the-user)). Registered 2026-12-07 as a `u32`, whose range is its only bound so far; read when a profile is activated or disconnected |
| `privacy.timing.within_profile` | **`false`**, `true` | account | replace | [D134](architecture.md#decision-records): the account starts and stops after its own random delay, instead of together with its profile. Read when the profile is activated or disconnected |
| `privacy.timing.apart` | list of groups of profiles, each by the name of its folder, default **empty** | application | replace | [D596](architecture.md#decision-records): two profiles of a group never run at the same time. Connecting one asks before it disconnects the other, and waits after that has ended. Where the value or its file cannot be read, every profile is kept apart from every other. A change disconnects nothing. A name that no profile has is passed over |
| `privacy.timing.apart_min_minutes` | whole number of minutes, default **5** | application | replace | the shortest such wait (D596). Each wait is drawn at random between the two |
| `privacy.timing.apart_max_minutes` | whole number of minutes, default **30** | application | replace | the longest such wait (D596) |
| `privacy.url_previews.server` | **`false`**, `true` | room | replace | ordered; never requested in encrypted rooms |
| `privacy.url_previews.client_fetch` | **`false`**, `true` | account | tighten-only | ordered; restricted; tag `third-party`; not in the first release. Fetches only when the sender asks for a preview in the composer, and the result is bundled with the message, so recipients never fetch |
| `privacy.url_previews.render_bundled` | **`true`**, `false` | room | replace | images follow `privacy.media.autoload` |
| `privacy.attachments.strip` | **`true`**, `false` | room | replace | ordered `true` ⊑ `false`; re-encode images, apply orientation, convert to sRGB. `kyubi-media` does the byte work, and `kyubi-core` decides from its inventory whether the file may be sent ([privacy-and-security.md](privacy-and-security.md#core-and-shell)). Registered 2026-12-12; the account actor reads it for the room each time it prepares an attachment. A file sent to several rooms was prepared once, as the room it was attached in says ([D232](architecture.md#decision-records)) |
| `privacy.attachments.original_quality` | **`false`**, `true` | room | replace | ordered; `true` uses the segment allow-list, never the raw bytes. Registered 2026-12-12 and read for the room; the review panel's toggle starts from it and replaces it for one file |
| `privacy.attachments.filename_mode` | **`neutral`**, `random`, `hash`, `original` | room | replace | ordered as listed, from the safest; `neutral` sends a name `kyubi-core` generates from the type, `random` and `hash` sixteen hexadecimal digits, `original` the file's own name ([D583](architecture.md#decision-records); [File names, bodies and generated text](privacy-and-security.md#file-names-bodies-and-generated-text)) |
| `privacy.attachments.unstrippable` | `refuse`, **`ask`** | room | tighten-only | ordered `refuse` ⊑ `ask`; what happens to a file whose metadata kyubi cannot remove |
| `privacy.attachments.review` | **`always`**, `when-unclean` | room | replace | ordered `always` ⊑ `when-unclean`, so a space someone else controls cannot switch the review off ([D145](architecture.md#decision-records)); when the pre-send review panel appears. Registered 2026-12-12 and read with the room's other attachment settings; not applied yet: the panel opens for every file ([TODO.md](../TODO.md), "Attachments: what is left") |
| `privacy.attachments.forward_without_copying` | **`false`**, `true` | room | replace | ordered `false` ⊑ `true`; an encrypted file that the same account forwards into an encrypted room is sent as the same file, address and key, without a download or an upload ([D1372](architecture.md#decision-records)). The room the file is in and the room it goes to must both have it on. Registered 2027-01-02; read for each of the two when a file is forwarded, and again right before it is sent |
| `writing.images.max_dimension` | pixels, 1 to 16384, default 2048 | room | replace | long-edge cap when re-encoding ([D85](architecture.md#decision-records)). Registered 2026-12-13; the bounds are the schema's `minimum` and `maximum`, and a typed read refuses a value outside them too. Applied since 2026-12-22 (D290); a value that cannot be read stops the attachment |
| `writing.images.jpeg_quality` | 1 to 100, default 85 | room | replace | the quality a re-encoded image is written at as JPEG ([D85](architecture.md#decision-records)). Registered 2026-12-13, bounded as `max_dimension` is, and applied since 2026-12-22 (D290) with the same refusal |
| `privacy.attachments.ffmpeg_path` | path or `none`, default unset | application | replace | restricted. Unset, kyubi looks for `ffmpeg` on `PATH` when an image needs it (HEIC or AVIF, [D51](architecture.md#decision-records)) and uses it only after the user approves its full path once; the answer is written here, a path or `none`, so it is asked once. Never used for `tor` and `tor-external` accounts until a test shows ffmpeg's whitelists stop all network access ([Q107](open-questions.md#settled-by-a-test-or-prototype)). ffmpeg's egress inventory row is 48 ([privacy-and-security.md](privacy-and-security.md#the-inventory)). Registered 2026-12-12 as text: a path, `none`, or empty for unset, the default; not applied yet: `kyubi-media` can run the ffmpeg it names, but the account actor gives it none until the re-encode is built (AT-22 and AT-23 change first for [D85](architecture.md#decision-records)) and [Q300](open-questions.md#for-the-user) is answered ([TODO.md](../TODO.md), "HEIC and AVIF through the user's ffmpeg") |
| `privacy.media.autoload` | `all`, **`joined`**, `never` | room | replace | ordered; also limited by `m.media_preview_config`. Registered 2026-12-16 and read for every avatar; a message's media is not shown yet |
| `privacy.media.autoload_other_servers` | `false`, **`true`** | room | replace | ordered; `false` holds back what another server than the account's own hosts until it is clicked ([D78](architecture.md#decision-records), Q160). Registered 2026-12-16 |
| `privacy.media.check_own` | `fetch`, **`downloaded`**, `never` | room | replace | ordered; whether kyubi looks for metadata in the files the account sent, and whether it downloads its pictures for that, once each and slowly ([D581](architecture.md#decision-records), [Q870](open-questions.md#for-the-user)). Read by the account actor for each file that is drawn. Registered 2026-12-23 |
| `privacy.media.mark_exposed` | **`false`**, `true` | room | replace | ordered; marks messages whose file gives something away, where the account may delete other people's messages ([D582](architecture.md#decision-records)). Registered 2026-12-23 |
| `privacy.media.share_downloads` | **`false`**, `true` | profile | replace | ordered; whether an account uses an encrypted file that another account of the profile has downloaded, in place of asking its own homeserver ([D1205](architecture.md#decision-records)). Read before each download of a message's media. Registered 2027-01-02 |
| `privacy.people.other_accounts` | `never`, **`on-refresh`**, `always` | profile | replace | ordered as listed; when the profile's other accounts ask their homeservers about a person whose panel one of them shows ([D1204](architecture.md#decision-records)). One that cannot be read counts as `never`. Read at each such act and again at each account's turn |
| `privacy.activity.read_receipts` | `none`, **`private`**, `public` | room | replace | ordered; what tells others how far the account read. With `none` nothing is sent, the homeserver is told nothing either, and how far a room was read is kept on this computer ([D522](architecture.md#decision-records)). Registered 2026-12-23 in place of `privacy.receipts.public` (`true` is `public`, `false` is `private`), which is an unknown setting since |
| `privacy.activity.typing_notices` | **`false`**, `true` | room | replace | ordered |
| `privacy.tooltips.look_up` | `never`, **`unencrypted`**, `always` | room | replace | ordered; where the homeserver may be asked, without a click, for the message or the picture that a link names. The room is the one the link stands in ([D713](architecture.md#decision-records)). Read by the account actor for each link that is looked at. Registered 2026-12-25 |
| `privacy.presence.publish` | **`false`**, `true` | account | replace | ordered; effect account |
| `privacy.profile.publish_timezone` | **`false`**, `true` | account | replace | ordered; effect account, since one publish acts on the account whatever window asks. Opts in to publishing the `m.tz` profile field, filled only from a value the user enters; kyubi never reads the OS timezone. `replace`, like `privacy.presence.publish`, so one account can opt in under an application-wide `false`. With max scope `account` no space or condition block can reach it, and the safety order would clamp an untrusted layer anyway. The owner kept it an opt-in rather than a fixed "never" on 2026-12-03 ([Q68](open-questions.md#for-the-user)) |
| `privacy.identity_server.url` | URL, default none | account | replace | |
| `security.lock.key_storage` | **`keyring`**, `passphrase` | application | replace | what an installation without accounts begins with; `keyring` falls back to a passphrase where no keyring exists (D14). Accounts keep their keys where they are, and actions move them ([D634](architecture.md#decision-records)) |
| `security.lock.auto_lock_minutes` | minutes, default 0, which is never | application | replace | [D636](architecture.md#decision-records): lock after so long without a key, click or pointer movement in a kyubi window; needs a passphrase |
| `security.lock.lock_on_screen_lock` | **`false`**, `true` | application | replace | D636: lock when the system locks its screen; needs a passphrase |
| `security.lock.lock_on_sleep` | `false`, **`true`** | application | replace | D636: lock when the computer goes to sleep; needs a passphrase |
| `advanced.logs.to_file` | **`false`**, `true` | application | replace | [D74, D635](architecture.md#decision-records): keep the log in encrypted files too, the newest ten of up to 8 MiB each |
| `advanced.logs.reports` | **`true`**, `false` | application | replace | [D1160](architecture.md#decision-records): keep an encrypted report on this computer when the window freezes or kyubi panics; nothing is sent |
| `advanced.logs.filter` | `EnvFilter` directives; default `info` for kyubi's crates and `warn` for `matrix_sdk*`, `ruma*`, `reqwest`, `hyper*` and `gpui*` | application | replace | [D34](architecture.md#decision-records): the level filter. `kyubi --log-filter` overrides it for one run in every build, and `RUST_LOG` overrides it in development builds only. Session allowed: the log view sets it until kyubi exits and reloads the running filter ([D108](architecture.md#decision-records)). No filter disables the redactor |
| `advanced.decoding.at_once` | 1 to 16, default **3** | application | replace | as many pictures are decoded at once, over all accounts; one account has one place fewer ([D1201](architecture.md#decision-records)). Followed while Kyubi runs, as the two below |
| `advanced.decoding.ready` | 0 to 16, default **3** | application | replace | as many confined processes wait for a picture (D1201) |
| `advanced.decoding.ready_minutes` | minutes, 0 to 1440, default **0**, which is for as long as Kyubi runs | application | replace | when they end after the last picture (D1201) |
| `privacy.screen_capture.exclude` | `false`, `true`; **`true`** on Windows, **`false`** elsewhere ([D42](architecture.md#decision-records)) | profile | replace | `true` in the built-in `private` profile; on Windows a first-time notice explains a blank share |
| `network.connections.ipv4_only` | **`false`**, `true` | account | replace | [D43](architecture.md#decision-records): `direct` clients connect over IPv4 only, for an IPv4-only VPN; an input of the egress decision. While it is on, such a client also verifies certificates against bundled roots, so that the operating system fetches no revocation data (EG-29). Its safe value is `true`, which stands in for one that [cannot be read](#what-cannot-be-read). An account may set its own ([D145](architecture.md#decision-records)); read when kyubi starts |
| `network.connections.key_exchange` | **`post-quantum`**, `classical` | account | replace | ordered `post-quantum` ⊑ `classical`; [D720](architecture.md#decision-records): which key exchange TLS connections offer, on every route and from a login's first request ([privacy-and-security.md](privacy-and-security.md#http2-and-tls)). The default refuses no server; `classical` never uses a post-quantum one. Read when kyubi starts, when a profile is activated and at a login, as `network.connections.ipv4_only`; a connected account keeps what it started with |
| `network.vpn_exits.fetch_lists` | **`when-asked`**, `never` | profile | tighten-only | ordered `never` ⊑ `when-asked`; [D1391](architecture.md#decision-records): whether the button in the account manager's "VPN exits" may ask Mullvad or IVPN for its list, through that VPN alone. Nothing asks without the button. A list from a file is taken either way |
| `network.vpn_exits.change` | **`by-hand`**, `when-connecting` | account | replace | ordered `by-hand` ⊑ `when-connecting`; [D1390](architecture.md#decision-records): whether an account that has a VPN exit also gets another one each time its profile is activated. Read then; a value that cannot be read changes nothing |
| `network.vpn_exits.countries`, `network.vpn_exits.avoid_countries` | lists of two-letter country codes, default empty | account | replace | [D1390](architecture.md#decision-records): where an exit may stand, and where none may, which counts first. An empty first list means any country. Read when an exit is drawn; an exit the account has stays. Where one of them cannot be read, or holds something that is no code, no exit is drawn |
| `network.vpn_exits.different_countries` | **`true`**, `false` | account | replace | [D1390](architecture.md#decision-records): whether a country in which no other account has its exit comes first. Read when an exit is drawn |
| `privacy.clipboard.mark_messages` | **`false`**, `true` | room | replace | ordered `true` ⊑ `false`; secrets are always marked. Registered 2026-12-12 and read by nothing yet: copied message text is not marked (TODO.md) |
| `privacy.clipboard.secret_clear_secs` | seconds, bounded, default 45 | profile | replace | Registered 2026-12-12 as a `u32`, whose range is its only bound so far ([Q268](open-questions.md#for-the-user)); read at each secret copy for the clear step's timer ([privacy-and-security.md](privacy-and-security.md#clipboard)) |
| `notifications.messages.enabled` | **`true`**, `false` | room | replace | session allowed; effect account |
| `notifications.details.content` | **`generic`**, `sender`, `full` | room | replace | ordered; effect account |
| `notifications.details.show_encrypted_text` | **`true`**, `false` | room | replace | [D503](architecture.md#decision-records): whether `full` shows the text of encrypted messages; ordered `false` ⊑ `true` |
| `notifications.details.show_room` | **`false`**, `true` | room | replace | [D503](architecture.md#decision-records): whether a notification names its room; ordered |
| `notifications.details.images` | **`false`**, `true` | room | replace | ordered |
| `notifications.details.show_account` | **`true`**, `false` | account | replace | |
| `notifications.messages.from_own_accounts` | **`false`**, `true` | room | replace | |
| `notifications.messages.when_on_screen` | **`false`**, `true` | account | replace | [D508](architecture.md#decision-records): whether a message that is on screen already notifies all the same |
| `notifications.messages.read_together` | `off`, **`local`**, `private` | profile | replace | [D1249](architecture.md#decision-records): what reading a message in one account does in the profile's other accounts that have it too. `local` counts it as read there on this computer and tells nobody. `private` also tells their homeservers, by a private receipt some seconds later, which shows them when you read and can tie two accounts on one homeserver together |
| `notifications.messages.invites` | `all`, **`known`**, `none` | account | replace | [D1248](architecture.md#decision-records): whose invitations to a room show a desktop notification; `known` are people the account has a direct chat with. The inbox lists every one |
| `notifications.messages.requests` | **`true`**, `false` | room | replace | [D1248](architecture.md#decision-records): whether somebody who asks to join a room notifies ([D742](architecture.md#decision-records)). The inbox lists every request |
| `notifications.quiet.hours` | **`false`**, `true` | room | replace | [D341](architecture.md#decision-records): no desktop notification during the quiet hours that the four settings below give |
| `notifications.quiet.from` | time of day, default `22:00` | room | replace | when a quiet span begins, by this machine's local time |
| `notifications.quiet.to` | time of day, default `08:00` | room | replace | when it ends; not after `quiet_from`, it ends the next day; equal to it, there is no span |
| `notifications.quiet.days` | set of weekdays, default all | room | replace | the days on which a span begins |
| `notifications.quiet.whole_days` | set of weekdays, default none | room | replace | days that are quiet from midnight to midnight |
| `notifications.taskbar.badge` | **`number`**, `dot`, `off` | application | replace | [D830](architecture.md#decision-records): what kyubi's icon in the taskbar or the dock shows of the unread messages that notify. On Linux `dot` shows the number, since the docks draw no dot (D832) |
| `notifications.taskbar.badge_profiles` | **`active`**, `shown` | application | replace | [D830](architecture.md#decision-records): whether the badge and the window's title count every profile whose accounts run, or only the one the window shows |
| `notifications.taskbar.badge_unread` | boolean, default `false` | application | replace | [D1243](architecture.md#decision-records): a dot on the icon while no unread message notifies and another one is unread. On Linux it changes nothing, since the docks draw no dot (D832) |
| `notifications.taskbar.flash` | `until-opened`, **`brief`**, `off` | application | replace | [D831](architecture.md#decision-records): how the icon asks for attention when a notification is shown and no window of kyubi is active |
| `notifications.sound` | sound name or `none` | room | replace | |
| `notifications.messages.level` | `all`, **`mentions`**, `quiet`, `mute` | room | replace | [D500](architecture.md#decision-records): which messages notify, and which leave a mark; sealed for a room or a space. `mute` for an account mutes the account, direct messages included ([D504](architecture.md#decision-records)) |
| `notifications.messages.room_mentions` | **`mention`**, `message` | room | replace | [D506](architecture.md#decision-records): what a message to everyone in the room (`@room`) counts as: a mention, or an ordinary message that the level decides about. One that names the user too, or holds a keyword, is a mention either way; sealed for a room or a space |
| `notifications.messages.direct_level` | **`all`**, `mentions`, `quiet`, `mute`, `same` | account | replace | [D500](architecture.md#decision-records): the level of direct messages, except in a muted account; `same` follows `notifications.messages.level` |
| `notifications.messages.follow_other_apps` | **`true`**, `false` | room | replace | [D1444](architecture.md#decision-records): whether a level that another Matrix app set for a room, a push rule on the homeserver, counts here while the room has none of its own. "Default" in a room's menu sets it to `false` for a room that has such a rule. Nothing is sent |
| `notifications.keywords` | set of strings | account | (homeserver) | stored as `m.push_rules` |
| `messages.timeline.show_membership_events` | **`true`**, `false` | room | replace | [D1030](architecture.md#decision-records): whether the timeline shows joining, leaving, invitations, removals and bans, and changes of names and pictures, which are one event type (`m.room.member`). Read since 2026-12-26 |
| `messages.timeline.event_visibility` | map: event type to `shown`, `collapsed`, `hidden`; default `m.room.power_levels` to `shown` | room | deep-merge | [D1030](architecture.md#decision-records): how each type of change of the room is drawn: a line of its own, one that folds together with its neighbours, or none. A type that is not in the map is `collapsed`. Messages are not changes. Read since 2026-12-26 |
| `messages.timeline.show_deleted_messages` | `all`, **`own`**, `none` | room | replace | [D1033](architecture.md#decision-records): which deleted messages leave a line where they stood: all of them, only one's own that somebody else deleted, with who did it and the reason given, or none. A message that began a thread, and one whose deletion failed, always has its line. Read since 2026-12-26 |
| `messages.timeline.unsupported_events` | **`show`**, `stub`, `hide` | room | replace | the generic fallback renderer of [features-and-mscs.md](features-and-mscs.md) |
| `messages.media.animated_images` | `always`, **`hover`**, `never` | room | replace | [D750](architecture.md#decision-records); while a room's value has not been read nothing plays there unasked |
| `messages.media.picture_size` | whole number from 80 to 640, default **`320`** | profile | replace | how wide and how high a picture in a message is drawn at most, in design pixels; stickers and drawings have sizes of their own ([D1207](architecture.md#decision-records)). Registered 2027-01-02 |
| `messages.media_limits.auto_mb` | MB, 1 to 256, default **8** | room | replace | a larger picture waits for a click where its message has no small copy ([D1202](architecture.md#decision-records)). Read, as the five below, by the account actor each time it asks for a file. One that cannot be read counts as its default. 1 MB is 1,048,576 bytes here |
| `messages.media_limits.largest_mb` | MB, 1 to 256, default **64** | room | replace | a larger picture or animation is not shown, not even after a click (D1202). The smaller of the two holds where `auto_mb` is larger |
| `messages.media_limits.svg_mb` | MB, 1 to 16, default **1** | room | replace | a larger SVG is shown as a file (D1202). A packed one is measured packed, and may unpack to 16 MB ([D1203](architecture.md#decision-records)) |
| `messages.media_limits.svg_seconds` | seconds, 1 to 30, default **2** | room | replace | how long the decoding process may draw one (D1202) |
| `messages.media_limits.text_preview_kb` | KB, 1 to 4096, default **256** | room | replace | a larger text file shows no first lines before a click (D1202) |
| `messages.media_limits.text_mb` | MB, 1 to 64, default **4** | room | replace | a larger text file does not open in Kyubi (D1202) |
| `messages.reactions.quick` | list of emoji or their names, default 👍 ❤️ 👎 | room | replace | [D515](architecture.md#decision-records): the reactions in a message's menu and under an image; `QuickReact` sends the nth; the first eight count |
| `messages.reactions.most_used` | integer, 0 to 6, default 3 | room | replace | [D515, D516](architecture.md#decision-records): how many of the most used stand behind them; 0 counts nothing, and for an account deletes its counts |
| `timeline.group_window_minutes` | integer, bounded | room | replace | |
| `writing.composer.send_key` | **`enter`**, `ctrl-enter` | room | replace | [D1193](architecture.md#decision-records): with `ctrl-enter`, `enter` starts a new line in the composer of a room or a thread. Read since 2027-01-02 |
| `writing.composer.silly_commands` | `true`, **`false`** | account | replace | offers `/shrug`, `/tableflip`, `/unflip` and `/lenny` ([D469](architecture.md#decision-records)); built 2026-12-26 |
| `writing.composer.markdown` | **`true`**, `false` | room | replace | |
| `writing.composer.notify_on_reply` | **`true`**, `false` | room | replace | whether the bell of a new reply is on, so that the reply mentions the person it answers ([D695](architecture.md#decision-records)); built 2026-12-26 |
| `writing.composer.confirm_send` | `always`, `first-in-session`, **`never`** | room | replace | |
| `writing.composer.read_only` | `true`, **`false`** | room | replace | ordered `true` ⊑ `false`; nothing others would see is done there as this account ([D350](architecture.md#decision-records)) |
| `writing.composer.paste_check` | `other-account`, **`other-profile`**, `never` | room | replace | ordered `other-account` ⊑ `other-profile` ⊑ `never`; which pastes of text copied as another account ask first ([D351](architecture.md#decision-records)) |
| `writing.long_messages.send_as_file` | `automatic`, **`ask`**, `off` | room | replace | whether a long message goes as a file ([D670](architecture.md#decision-records)); built 2026-12-23 |
| `writing.long_messages.characters`, `writing.long_messages.lines` | integers, default 4000 and 100; 0 for no limit | room | replace | a message with more is long ([D670](architecture.md#decision-records)) |
| `writing.long_messages.file_type` | **`markdown`**, `text` | room | replace | `message.md`, unless the text was not read as Markdown, or always `message.txt` ([D670](architecture.md#decision-records)) |
| `messages.search.history` | **`ask`**, `everything`, `5-years`, `1-year`, `90-days`, `arriving`, `off` | room | replace | how far back Kyubi fetches old messages from the homeserver into the encrypted index that a search reads ([D893](architecture.md#decision-records)). With `ask` nothing old is fetched, and the search view asks once for the profile. `arriving` fetches nothing older, only what syncs leave out from the moment it is chosen. `off` keeps nothing of the room for the search and deletes what is there. Tag `privacy`; built 2026-12-26 |
| `messages.search.delete_after` | `30-days`, `90-days`, `1-year`, `5-years`, **`never`** | room | replace | after how long a message is deleted from what is kept for the search, counted from when it was sent ([D894](architecture.md#decision-records)). It stays on the homeserver and in the room, and nothing older is fetched. Keeping messages for longer again fetches the room anew. Tag `privacy`; built 2026-12-27 |
| `messages.search.max_disk` | whole number of megabytes, default **1000** | profile | replace | how much the indexes of all accounts of the profile may take together ([D893, D894](architecture.md#decision-records)). When they take more, the oldest messages of the largest are deleted, by whole days, and nothing older is fetched. The newest day of each account always stays, so 0 keeps one day. Built 2026-12-26, the deletion 2026-12-27 |
| `writing.several_rooms.confirm_accounts` | **`ask`**, `allow` | profile | replace | ordered `ask` ⊑ `allow`; whether a broadcast through more than one account, or by a flag through another than the composer's, asks first ([D132, D230](architecture.md#decision-records)); built 2026-12-22 |
| `writing.several_rooms.keep_out` | `true`, **`false`** | room | replace | ordered `true` ⊑ `false`; the room gets no message, file or forward that goes to several rooms, through any account of the profile; for a space, every room it lists and those of the spaces it lists, also where it is not their primary parent, unless a room sets it itself. The account reads it again before each such send, for the room also where a thread is meant ([D237](architecture.md#decision-records)); built 2026-12-26 |
| `writing.several_rooms.preselect` | **`room`**, `group`, `shown`, `open` | profile | replace | what the broadcast picker starts with checked ([D132](architecture.md#decision-records)); built 2026-12-22 |
| `general.links.open_with` | **`ask`**, `last`, `system`, or a browser as `general.links.browsers` names it | room | replace | restricted, since it can name a program to start; tag `privacy`; which browser a link in a message opens in ([D900](architecture.md#decision-records)). "Don't ask again" beside a link writes it |
| `general.links.leave_unasked` | **`never`**, `proxy`, `tor` | room | replace | ordered `never` ⊑ `proxy` ⊑ `tor`; restricted; tag `privacy`; what a link may leave behind without a question. A value that cannot be read counts as `never` ([D902](architecture.md#decision-records)) |
| `privacy.links.own_server` | `never`, **`ask`**, `allow` | room | replace | ordered `never` ⊑ `ask` ⊑ `allow`; tag `privacy`; whether a link that is copied or written into a message may name a homeserver of the user's own. `ask` names one where an address of the room is on it, and asks first where no other server is there. A value that cannot be read counts as `ask` ([D1320](architecture.md#decision-records)); built 2027-01-01 |
| `general.links.browsers` | list of `{ browser, show = true, private = false }`, default empty | profile | replace | restricted; the browsers offered for a link, in order. `browser` is the name Kyubi gives one it finds (its entry in the system's list, or `tor-browser`), or the full path of a program. A browser found and not listed comes after them, shown ([D901](architecture.md#decision-records)) |
| `general.outside_links.matrix` | **`false`**, `true` | application | replace | have the system open `matrix:` links with Kyubi, which asks before it opens one and as which account ([D711, D712](architecture.md#decision-records)). Kyubi writes the system's entries itself, at the start and when the setting changes, and takes them back when it is off. It never takes the links from another program. Only a Kyubi on the platform's own data directory does so; not on macOS yet |
| `general.outside_links.kyubi` | **`false`**, `true` | application | replace | the same for `kyubi:` links, which show one of Kyubi's settings and change nothing ([D710](architecture.md#decision-records)). In Kyubi's own messages they work without it |
| `writing.spelling.enabled` | **`true`**, `false` | room | replace | underline misspelled words while somebody writes ([D1384](architecture.md#decision-records)); on, since it is done on this computer and asks nobody; built 2027-01-02 |
| `writing.spelling.languages` | set of language tags, default empty | room | union | the languages a word may be of: it is right if one of their dictionaries has it. With none set it is the system's language ([D1384](architecture.md#decision-records)). A tag without a country, or with one that has no dictionary, takes another of its language. Sixteen dictionaries ship with Kyubi; Hunspell's `.aff` and `.dic` files in the folder `dictionaries` of the configuration directory come before them, and those the system has behind them ([D1383](architecture.md#decision-records)); built 2027-01-02 |
| `composer.aliases` | map: alias to command | account | deep-merge | |
| `interface.navigator.sort` | **`recent`**, `name`, `space-order` | space | replace | the order the navigator lists the account's rooms in ([D175](architecture.md#decision-records)): by latest activity, by name, or as each space orders them. The navigator's button and `navigator::NextSort` write it: for the space alone while a space is shown, sealed, and `navigator::UseUsualOrder` takes that value away ([D450](architecture.md#decision-records)) |
| `interface.navigator.rows` | **`compact`**, `preview` | account | replace | one line for each room, or a larger picture with the room's latest message and who sent it under its name ([D175, D452](architecture.md#decision-records)). A space has one line either way, with its own unread message after its name in `preview` ([D454](architecture.md#decision-records)). The navigator's button and `navigator::ToggleRows` write it |
| `interface.navigator.tooltips` | `always`, **`as-rows`**, `never` | account | replace | which rooms show more of their latest message where the pointer rests on them: every room, only those whose row shows the message too (`interface.navigator.rows` = `preview`), or none ([D1404](architecture.md#decision-records)). `navigator::ShowLatest` shows it whatever this says |
| `interface.navigator.account_rail` | **`top`**, `bottom` | profile | replace | whether the accounts stand above the rooms and spaces or below them ([D941](architecture.md#decision-records)) |
| `interface.navigator.share_space_order` | **`false`**, `true` | account | replace | tags `privacy`, `homeserver`. `true` lets a move in the space rail write the order to the account's room account data, as Element does ([D940](architecture.md#decision-records)); turning it on sends nothing by itself |
| `interface.navigator.space_tab` | **`automatic`**, `shown`, `hidden` | space | replace | whether a space has a tab in the space rail; `automatic` is a tab for a space that is in no other. Kept sealed for the space that is pinned or taken off; only a space's own value counts, and the settings editor does not list it ([D940](architecture.md#decision-records)) |
| `interface.navigator.space_place` | text, default empty | space | replace | the order string of a space the user moved, sealed like `interface.navigator.space_tab` and not listed either ([D940](architecture.md#decision-records)) |
| `interface.navigator.follow_open_room` | `true`, **`false`** | profile | replace | whether the navigator goes to the room of the focused panel by itself, when that becomes another one and when the focus comes back to it: it shows a space that has the room, selects it and scrolls to it ([D453, D1321](architecture.md#decision-records)) |
| `accounts.names.tag` | text of up to 3 characters, default empty | account | replace | the marker's short tag, shown beside its identity colour or neutral swatch (D140) so colour is never the only signal. Empty shows the `label` instead ([accounts-and-crypto.md](accounts-and-crypto.md#account-markers)) |
| `accounts.connection.start_mode` | **`auto`**, `on-demand`, `paused` | account | replace | whether the account connects with its profile, when the user turns to it, or only when the user connects it ([D595](architecture.md#decision-records)). A value that cannot be read leaves the account paused, and its page says why. An account the user paused stays paused whatever this says (D594). `paused` is the safest value and `auto` the least safe one |
| `accounts.connection.idle_pause_minutes` | whole number of minutes, default **0** (never) | account | replace | how long an `on-demand` account stays connected after one of its panels last had the focus in a window the user is in, and up to a quarter more, at random ([D595](architecture.md#decision-records)). It does not pause while it sends, uploads, verifies or recovers something. What arrives while it is paused is neither fetched nor notified |
| `accounts.settings_sync` | **`false`**, `true` | account | replace | not built: kyubi writes no account data until it has a domain ([D39](architecture.md#decision-records)). restricted; never synced itself. `true` writes account data in kyubi's namespace ([Q18](open-questions.md#for-the-user)), which tells the homeserver the client's name, so it stays off by default and the UI says so when it is turned on ([D23](architecture.md#decision-records)) |
| `accounts.store_profile` | **`low-memory`**, `default` | application | replace | |
| `accounts.cross_verify` | list of `acct-id` pairs, default empty | application | replace | |
| `security.encryption.receive_from` | `cross-signed`, `cross-signed-or-legacy`, **`any-device`** | account | tighten-only | ordered; tag `security`. Registered 2026-12-12; default `any-device` since [D135](architecture.md#decision-records) (2026-12-21), with the SDK's shield drawn on the row; fixed when the account's client is built, so a change applies at the account's next start ([accounts-and-crypto.md](accounts-and-crypto.md#excluding-insecure-devices-msc4153)) |
| `security.encryption.send_to` | `verified-devices`, **`cross-signed-devices`**, `all-devices` | account | tighten-only | ordered; tag `security`. Registered 2026-12-21 ([D135](architecture.md#decision-records)); fixed when the account's client is built, as `security.encryption.receive_from` ([accounts-and-crypto.md](accounts-and-crypto.md#excluding-insecure-devices-msc4153)) |
| `encryption.strict_shields` | **`false`**, `true` | account | tighten-only | ordered `true` ⊑ `false` |
| `encryption.dehydrated_device` | **`false`**, `true` | account | replace | |
| `security.encryption.backup_download` | **`once`**, `once-and-per-message` | account | replace | ordered `once` ⊑ `once-and-per-message`; tag `security`. Fixed when the account's client is built, so a change applies at the account's next start. `once` downloads the whole key backup once after recovery; `once-and-per-message` also fetches a missing key per message, a request at the moment the account shows the message, which D46 accepts only when the user turns it on ([D46](architecture.md#decision-records), [accounts-and-crypto.md](accounts-and-crypto.md#backups-and-their-download)) |
| `security.encryption.backup_upload` | **`true`**, `false` | room | replace | ordered `false` ⊑ `true`: off is the safe end; tags `security` and `privacy`. Whether this device uploads a room's keys to the key backup, for an account, a space or a room. The default gives away that one key on the homeserver opens every message ever backed up, and keeps what people expect: a new device reads older messages. Keys already there stay, and other clients of the account may upload the same keys ([D1421](architecture.md#decision-records), [accounts-and-crypto.md](accounts-and-crypto.md#rooms-left-out-of-the-backup)); built 2027-01-02 |
| `security.encryption.share_after_join` | `never`, **`ask`**, `with-my-next-message`, `when-they-join` | account | replace | ordered as listed, `never` is the safe end; tags `security` and `privacy`. What an invitation to a space proposes for messages written between it and the day the person joins one of its rooms; the invitation itself decides. `when-they-join` shows at what time the account is online ([D1106](architecture.md#decision-records), [accounts-and-crypto.md](accounts-and-crypto.md#when-messages-came-after-the-sharing)); built 2026-12-27 |
| `labs.encrypted_state` | **`false`**, `true` | account | replace | offers to encrypt a room's name, topic and pinned messages, at creation and in Manage (MSC4362, [D1093](architecture.md#decision-records)). Off, nothing offers it; rooms that have it are read and written as they are either way |
| `security.key_pool.enabled` | **`true`**, `false` | profile | replace | ordered `false` ⊑ `true`: off is the safe end; tag `security`. The local key pool: another signed-in account of the profile decrypts what an account cannot ([D46](architecture.md#decision-records), [accounts-and-crypto.md](accounts-and-crypto.md#the-local-key-pool)). Editable in the settings editor; a policy file may lock it. It replaces the `key_share.*` keys of D12's copy, withdrawn by D46 on 2026-12-02: `key_share.allowed`, `key_share.share_with` and `key_share.link_acknowledged`. Registered in `kyubi-settings` (`src/groups.rs`) since 2026-12-02, when `key_share.share_with` was removed |
| `labs.native_menus` | **`false`**, `true` | profile | replace | opens a right-click menu in a window of its own on Windows 11, with the system's corners, shadow and blur ([D1225](architecture.md#decision-records)); nothing elsewhere |
| `labs.<id>` | **`false`**, `true` | room, or account | replace, or tighten-only for modules that publish data about the user | the switch of a module that is still an experiment, listed under "Labs" ([D651](architecture.md#decision-records), [features-and-mscs.md](features-and-mscs.md#flag-tier)): the gate's *flag* check. A finished module has none. Until 2026-12-26 every module but spaces had one, `features.<id>` |
| `labs.bots` | **`false`**, `true` | room | replace | the bots module's flag, for bots' [commands](features-and-mscs.md#commands-of-bots), [buttons](features-and-mscs.md#buttons-of-bots) and the [tag](features-and-mscs.md#marks-of-bots) of a bot, off while MSC4391 and MSC4604 are in review ([D920 to D922](architecture.md#decision-records)); built 2026-12-25 |
| `privacy.third_parties.calls` | **`false`**, `true` | room | tighten-only | ordered `false` ⊑ `true`; restricted; tag `third-party`. Off whatever the calls module's maturity, by [D16](architecture.md#decision-records)'s review rule ([D651](architecture.md#decision-records)). A [derived policy value](#derived-policy-values) pins `false` for `tor`, `tor-external` and `proxy` accounts ([D48](architecture.md#decision-records), Q19) |
| `privacy.third_parties.gifs` | **`false`**, `true` | room | tighten-only | ordered; restricted; tag `third-party`; not in the first release |
| `privacy.third_parties.widgets` | **`false`**, `true` | room | tighten-only | ordered; restricted; tag `third-party`; not in the first release, and no module is planned. A widget runs in a webview with its own network stack, and kyubi embeds none ([features-and-mscs.md](features-and-mscs.md#modules-that-reach-third-parties)) |
| `privacy.third_parties.integration_manager` | **`false`**, `true` | room | tighten-only | ordered; restricted; tag `third-party`; not in the first release, and no module is planned. An integration manager receives an OpenID token and so learns the MXID. Its address would be the module's own key `integration_manager.url`, default none ([privacy-and-security.md](privacy-and-security.md#matrix-leak-controls)) |
| `privacy.third_parties.map_tiles` | **`false`**, `true` | room | tighten-only | ordered; restricted; tag `third-party`; not in the first release. Loads a map on click only, from the homeserver's `m.tile_server` |
| `messages.threads.open_in` | **`split`**, `tab` | profile | replace | `split` opens a thread in its timeline's thread place, a tab group beside the timeline: another one the centre has, or a new one when it has none ([D615](architecture.md#decision-records)); `tab` opens it as a tab in the timeline's own tab group ([ui-and-keyboard.md](ui-and-keyboard.md)). There is no `replace` value, which would put the thread in the timeline's place and take away the timeline whose thread place [D17](architecture.md#decision-records) keeps |
| `messages.threads.tab_replaces` | **`true`**, `false` | profile | replace | with `messages.threads.open_in = "tab"`: whether a thread takes the place of its timeline's earlier thread tab (`true`) or opens as another tab ([D60](architecture.md#decision-records); the core's `open_thread_tab`, LT-43) |
| `messages.threads.subscriptions` | **`true`**, `false` | account | replace | use thread subscriptions (MSC4306, MSC4308) where the homeserver advertises `org.matrix.msc4306`; on by default ([D49](architecture.md#decision-records)). Read when an account's client is built, so a change applies at its next start ([features-and-mscs.md](features-and-mscs.md#threads)) |
| `messages.threads.notify` | `all`, **`subscribed`**, `mentions` | room | replace | which thread replies may notify: the core's `ThreadNotify` (TH-8, [verification.md](verification.md#27-thread-rules)). No desktop notification path exists yet ([TODO.md](../TODO.md), the threads module) |
| `general.start.profile` | **`last`**, `ask`, or a profile's name | application | replace | which profile launch activates ([D241](architecture.md#decision-records)) |
| `general.profile.label` | text, default empty | profile | replace | what the switcher calls the profile; empty shows its name (D241) |
| `interface.tabs.keep_previews` | **`when-used`**, `when-asked` | profile | replace | what makes a preview a tab: using it, such as writing in it ([D99](architecture.md#decision-records)), or only asking for a tab, with what was written waiting in its room ([D960](architecture.md#decision-records)), and one view beside a room, whose place the next takes ([D961](architecture.md#decision-records)); built 2026-12-25 and 2026-12-26 |
| `interface.tabs.overflow` | **`scroll`**, `shrink`, `wrap` | profile | replace | what a group's tabs do when there are more than fit: one row that scrolls, tabs that get narrower first, or up to three rows ([D962](architecture.md#decision-records)); built 2026-12-26 |
| `interface.tabs.pinned_names` | `true`, **`false`** | profile | replace | whether a pinned tab shows its name beside its icon ([D963](architecture.md#decision-records)); built 2026-12-26 |
| `interface.tasks.list_after_seconds` | 0 to 3600, default **5** | profile | replace | how long a task takes before it is listed in Tasks, where it is not from its start ([D1362](architecture.md#decision-records)); built 2027-01-02 |
| `interface.tasks.list_bulk_from` | 1 to 10000, default **2** | profile | replace | from how many people, rooms, settings or messages on a command is listed from its start and stays until it is cleared; one on several that is not done for all is listed anyway ([D1362](architecture.md#decision-records)); built 2027-01-02 |
| `interface.tasks.list_marked_read_from` | 1 to 10000, default **20** | profile | replace | the same for rooms that are marked read ([D1082, D1362](architecture.md#decision-records)); built 2027-01-02 |
| `interface.tasks.list_files_from_mb` | 0 to 100000 megabytes, default **0** | profile | replace | a smaller file that is sent, or fetched to be saved, is never listed ([D1362](architecture.md#decision-records)); built 2027-01-02 |
| `interface.tasks.keep_ended` | 0 to 1000, default **50** | profile | replace | how many ended tasks stay on the list; those not done for everything stay up to 50 at least, those that were cut off always ([D1362](architecture.md#decision-records)); built 2027-01-02 |
| `general.start.restore_layout` | **`true`**, `false` | profile | replace | |
| `advanced.files.new_file_format` | **`toml`**, `jsonc`, `yaml` | application | replace | format of files kyubi creates; not registered yet, so it is always `toml` ([D532](architecture.md#decision-records)) |

The per-account network fields (`network.policy`, `network.proxy.url`,
`network.tor.external_socks`) are registry fields in `accounts.enc`, not
settings. The settings UI shows them in the account's section with their
own editor, and no scope file can set them
([privacy-and-security.md](privacy-and-security.md#network-policies)).

There is no setting for the User-Agent, the OAuth client metadata or the
TLS and HTTP behaviour. [D23](architecture.md#decision-records) fixes
them: the User-Agent is exactly matrix-sdk's own default,
`matrix-rust-sdk` at 0.20.0, set explicitly because `http_client()`
bypasses the SDK's default and checked by a test against the constant in
the pinned SDK source; the client metadata is the minimum the server
accepts, never with a `logo_uri`; and TLS and HTTP are what matrix-sdk's
default feature set produces. A setting would let a user stand out from
the population of matrix-rust-sdk clients that D23 hides kyubi in.

Naming convention ([features-and-mscs.md](features-and-mscs.md) defers
it to this document):

- Keys are lowercase snake_case segments joined by dots. Enum values are
  lowercase kebab-case (`tor-external`, `ctrl-enter`), as in the
  glossary.
- The switch of an experiment is `labs.<id>`, a boolean
  ([D651](architecture.md#decision-records)). A module ID written with a
  hyphen in its crate name (`image-packs`) uses an underscore in keys
  (`labs.image_packs`).
- A path that sends data off the machine is switched by one setting. One
  that reaches a third party is under `privacy.third_parties.`,
  whichever module owns it (`privacy.third_parties.gifs`), but for the
  previews of links, which stand beside the other settings of previews
  (`privacy.url_previews.client_fetch`). Settings that refine a path
  without switching it go where they belong by their topic.

### Third-party egress keys

[D16](architecture.md#decision-records) requires that every way kyubi
sends data off the machine is in the egress inventory of
[privacy-and-security.md](privacy-and-security.md), and that no
third-party destination is reached unless its setting is on for that
context. The table maps each path that the egress review names to its
key, or to the fixed rule that replaces a key. The keys and fixed rules
are those of
[privacy-and-security.md](privacy-and-security.md#defaults), except
`privacy.third_parties.gifs`, `privacy.third_parties.widgets`,
`privacy.third_parties.integration_manager` and
`privacy.third_parties.map_tiles`, which are reserved here for paths
that do not exist in the first release. The evidence is
[research/privacy-third-party-egress.md](research/privacy-third-party-egress.md)
and
[research/privacy-content-metadata.md](research/privacy-content-metadata.md),
cited below as "egress §n" and "content-metadata §n".

| Path | Key | Why this max scope and merge kind |
|---|---|---|
| Client-side link previews | `privacy.url_previews.client_fetch` | `account`, `tighten-only`: a site learns the IP or Tor exit, the URL and the read time (egress §2), so no room or space can reach it |
| GIF search | `privacy.third_parties.gifs` | `room`, `tighten-only`, like every switch tagged `third-party`. The provider learns the query, the IP and timing (egress §3). Tenor's API is closed to new clients, and the first release has no provider |
| Map tiles | `privacy.third_parties.map_tiles` | `room`, `tighten-only`. A high-zoom tile reveals the shared location to within tens of metres (egress §4). Loaded on click only, from `m.tile_server`, never from a key built into kyubi |
| Calls | `privacy.third_parties.calls` | `room`, `tighten-only`. The SFU or TURN operator learns the real address (egress §5) |
| Widgets | `privacy.third_parties.widgets` | `room`, `tighten-only`. A widget runs in a webview with its own network stack, DNS, WebRTC and cookies (egress §6). No module is planned and kyubi embeds no webview; until one exists, widget state renders as a notice that loads nothing |
| Integration managers | `privacy.third_parties.integration_manager` | `room`, `tighten-only`. The manager receives an OpenID token and so learns the MXID (egress §6). No module is planned |
| Relay-only ICE for calls | no setting: fixed relay-only ICE over TURN-TLS or TCP, with no host or IPv6 candidates. Whether relay-only works and hides the ISP address is [Q77](open-questions.md#settled-by-a-test-or-prototype) | n/a |
| Opening a link | no setting: fixed. Links are copy-only on `tor` and `tor-external` accounts and confirmed with the full URL otherwise; `matrix:` and matrix.to links are parsed locally and never fetched | n/a. The browser opens outside the account's route (egress §10), and the D16 decision refuses that hand-off for Tor accounts |
| Attachment metadata | `privacy.attachments.strip`, `.original_quality`, `.unstrippable`, `.review`, `.max_dimension`, `.jpeg_quality` | the scopes, merge kinds and safety orders of [privacy-and-security.md](privacy-and-security.md#defaults), drawn from content-metadata §8. The switches that decide what a recipient can learn (`strip`, `original_quality`, `unstrippable`) and whether the user sees it first (`review`) are room-settable and security-ordered, so only a trusted layer can loosen them. `max_dimension` and `jpeg_quality` are room-settable (D145). matrix-sdk 0.20 strips nothing, so kyubi must (content-metadata §1) |
| Forwarding an encrypted file without a new copy | `privacy.attachments.forward_without_copying` | `room`, `replace`, ordered. It shows people in both rooms, and the homeservers, that the two have the same file ([D1372](architecture.md#decision-records)) |
| Generated file names | `privacy.attachments.filename_mode` | `room`, `replace`, ordered. Original names carry local time, UI language and the source app (content-metadata §5) |
| Fallback body language | no setting: fixed English constants from one `kyubi-core` table, with UTC ISO 8601 where a time is needed | n/a. Text in the UI's language would reveal it to every reader (content-metadata §6) |

- The six switches of third-party destinations
  (`privacy.url_previews.client_fetch`, `privacy.third_parties.gifs`,
  `privacy.third_parties.map_tiles`, `privacy.third_parties.calls`,
  `privacy.third_parties.widgets`,
  `privacy.third_parties.integration_manager`) carry the tag
  `third-party`. The [metadata rules](#setting-metadata) then require
  each to be off by default, `tighten-only`, `restricted` and
  security-ordered. Because each is `tighten-only`, a user who turns one
  off at a broad scope cannot turn it back on for one room; they set it
  on at the broadest scope they want and off below that
  ([worked example 1](#the-resolution-fold)).
- Generated text never contains a locale-formatted date, and the
  timezone is published only through `privacy.profile.publish_timezone`
  ([Q68](open-questions.md#for-the-user), answered 2026-12-03: the
  opt-in stays). Neither is a further setting.

## JSON Schemas

The schemas are generated from the registry. kyubi validates against
them in process, and external editors use them for completion and
squiggles.

### Per-scope schemas

| File | Contains |
|---|---|
| `<config>/schemas/application.schema.json` | Every file-stored setting; condition blocks |
| `<config>/schemas/profile.schema.json` | Settings with max scope `profile` or narrower; `extends`; condition blocks |
| `<config>/schemas/account.schema.json` | Settings with max scope `account` or narrower; `spaces` and `rooms` tables, whose values use the space and room sub-schemas in `$defs`; condition blocks |
| `<config>/schemas/policy.schema.json` | Every file-stored setting, plain values only |
| `<config>/schemas/keymap.schema.json` | The [keymap file](#keymap-files) |
| `<config>/schemas/theme.schema.json` | Theme files, as [ui-and-keyboard.md](ui-and-keyboard.md#themes-and-appearance) defines them |

These six are the set the
[on-disk layout](architecture.md#on-disk-layout) lists. The default and
session scopes and the derived policy values have no file, so they have
no schema.

- A property is present in a scope's schema only if that scope may set
  it, so an editor flags an account-only key in a room table. The
  generator asks the same `kyubi-core` predicate the resolver uses to
  skip a layer. Where that predicate accepts only the empty value
  ([`nonempty_scopes`](#setting-metadata)), the property is present with
  `maxItems: 0`.
- Condition blocks are `patternProperties` with two patterns. A block
  that asks for the system alone holds what its section's plain values
  may; every other block holds only room-settable settings.
- Each setting appears twice, as a flat dotted property
  (`"privacy.activity.read_receipts"`) and inside nested objects, so
  completion works in either style.
- Unknown properties are not allowed (`additionalProperties: false`),
  but kyubi reports them as warnings, not errors (see
  [diagnostics](#validation-and-diagnostics)).
- Descriptions go into `description` (Markdown stripped) and
  `markdownDescription`. Per-variant descriptions go into
  `enumDescriptions` and `markdownEnumDescriptions`, and deprecations
  into `deprecationMessage`. These are the extension keywords VS Code's
  JSON language service reads
  ([vscode-json-languageservice `jsonSchema.ts`](https://github.com/microsoft/vscode-json-languageservice/blob/main/src/jsonSchema.ts)).
  kyubi's own metadata goes into `x-kyubi-max-scope`, `x-kyubi-merge`,
  `x-kyubi-sync`, `x-kyubi-tags` and similar.
- Schemas use draft 2020-12, schemars' default. Every `$ref` is local
  (`#/$defs/...`). Schema `$id`s contain no account, room or path
  information.
- kyubi writes the schema files at every start, on a background thread,
  and on `kyubi config schema` (since 2026-12-23, D532). It compares
  each file's text and rewrites only one that differs, so an update of
  kyubi brings its schemas up to date and nothing else touches them. A
  start goes on where they cannot be written, with the log event
  `config.schemas_not_written`. The theme schema waits
  ([TODO.md](../TODO.md)).

### How each format references its schema

Paths are relative, so no file carries an absolute path that could
reveal a username.

| Format | Reference | Source |
|---|---|---|
| JSONC | top-level `"$schema": "./schemas/application.schema.json"` (the reader ignores the key) | JSON Schema convention; VS Code's JSON language server resolves a relative path from the file's own directory ([Q46](open-questions.md#settled-by-a-test-or-prototype), answered 2026-12-01); other editors depend on their host |
| YAML | first-line modeline `# yaml-language-server: $schema=./schemas/application.schema.json` | [yaml-language-server README](https://github.com/redhat-developer/yaml-language-server#using-a-modeline): relative paths resolve from the file's location |
| TOML | header directive `#:schema ./schemas/application.schema.json` | [Taplo directives](https://github.com/tamasfe/taplo/blob/master/site/site/configuration/directives.md): relative paths resolve from the document |

kyubi adds the reference when it creates a file. It never adds one to an
existing file unless the user runs "add schema reference" in the
settings text view. The path is relative to the scope file:
`./schemas/application.schema.json` and `./schemas/policy.schema.json`
at the top of `<config>`, `../../schemas/profile.schema.json` and
`../../schemas/account.schema.json` two directories down
(`kyubi_settings::schema::new_file`, M3, 2026-12-01). In TOML the
`#:schema` line stays the first line when the first key is added.

**With Tombi,** which Zed's TOML extension runs since 2026: its
[document directives](https://tombi-toml.github.io/tombi/docs/comment-directive/document-comment-directive/)
count only at the very start of a file and with an empty line after
them, so a new TOML file has both, and an object whose schema does not
say `additionalProperties` counts as closed. Checked with `tombi lint`
1.12.2 on 2026-12-23, on the files kyubi makes, on the printed defaults
and on a profile's file, whose `../../schemas/` path it resolved:
nothing to report, and a wrong value, an unknown key and an unknown
action are each reported at their place.

## Files and formats

### One file per scope

Each file scope has exactly one file, in one of three formats chosen by
its extension: `.jsonc`, `.yaml` or `.yml`, `.toml`. If two exist for
one scope (for example `settings.jsonc` and `settings.toml`), kyubi
reports an error on both and uses **neither**, since the user's intent
is unknown; the scope then [cannot be read](#what-cannot-be-read). Files
kyubi creates are TOML ([D532](architecture.md#decision-records)). One
that exists keeps its format until it is converted.

### Another format

`kyubi config convert <file> --to toml|jsonc|yaml` writes a file in
another format. `<file>` is `application`, `profile` (with
`--profile <name>`, else `default`), `policy` or `keymap`. An account's
file is not converted here.

- **What is kept.** Every value, in the order of the file, and the
  comments: one above an entry, one at an entry's end and those at the
  end of the file. Blank lines between entries stay. Indentation, quotes
  and whether a key was written flat or nested do not.
- **It is checked first.** The new text is read again, and is written
  only if it holds the same values in the same sections as the old one.
  A file with a syntax error, or one of two files for one scope, is
  refused.
- **One file is left.** The old file is renamed to `<name>.bak`, or
  `.bak1` and so on where that is taken; no reader takes such a name.
  The new file is written before that. Should kyubi be stopped between
  the two, both are there, neither is used, and the scope cannot be read
  until one of them is removed.

### Opening the files

The settings view has the button "Edit as text" while it shows the
settings of all profiles or of one profile. The command "Edit the
settings file" does the same from anywhere, for the window's profile
where no settings view has the focus, and "Edit keyboard shortcuts"
opens the [keymap file](#keymap-files). Each makes a file that is not
there, with its schema reference.

- **An account's, a room's and a space's settings have no such button.**
  What a user sets there says whom they talk to. They are edited in
  kyubi, or as D620 will have it.
- **Which program.** The one the system opens such a file with. Where
  there is none, which is usual on Windows for `.toml`, the plain text
  editor: Notepad on Windows, the default text editor on macOS and, on
  Linux, the program for `text/plain`. Where that fails too, the file's
  folder is shown. The status bar says which it was.
- **What it passes on.** The program is given the path and nothing else.
  Opening a file sends nothing anywhere, and no message or log line
  holds the path.

### Keys: flat dotted and nested

All three formats accept both styles, and they may be mixed in one file:

```jsonc
{
  "privacy.activity.read_receipts": "private",
  "privacy": { "activity": { "typing_notices": false } }
}
```

- **Normalisation.** A flat key is split on `.` only as far as a
  registered setting key. Inside a map-valued setting (event types, room
  IDs) keys are literal and are never split:
  `"messages.timeline.event_visibility": { "m.room.member": "collapsed" }`.
  A flat key that reaches into a map-valued setting's entries
  (`"timeline.event_visibility.m.room.member"`) is an error. Event types
  and room IDs contain dots, so splitting would be ambiguous.
- **TOML.** Dotted keys are already nested tables. Quoted keys
  (`"privacy.activity.read_receipts" = ...`) are a single key containing
  dots and are split like a JSONC flat key.
- **Duplicates.** A setting given twice in one file section, as two flat
  keys, as a flat and a nested key, or as a YAML or JSONC duplicate key,
  is an error on every occurrence. The setting is then unset in that
  section, so the layers below show through. Taking the last occurrence
  would make the result depend on order in the file, and users rarely
  mean that.
- **Reserved top-level keys.** `$schema` (JSONC), `extends` (profile
  files), `rooms` and `spaces` (account files), `settings_parent`
  (inside `rooms` and `spaces` tables). Anything else at the top level
  is a setting group, a setting key or a condition block.

### null

`null` has no meaning. TOML has no null, and giving it a meaning in
JSONC and YAML alone would make the formats unequal. A `null` value, and
a YAML key with no value, is an error saying "remove the key to reset
it", and the key is ignored. Settings that need "nothing" use an
explicit variant such as `"none"` or `"auto"`.

### YAML specifics

YAML is edited from the UI under [D40](architecture.md#decision-records)
(2026-12-01): an edit keeps the file's meaning and every byte outside
the edited entry, comments included, but a replaced value may not keep
the file's indentation unit or flow style, because yaml-edit 0.3.6
writes block values in its own style
([Q8](open-questions.md#settled-by-a-test-or-prototype)). Kyubi writes
the replacement value's text itself, matching the file where it can. The
settings editor and the docs say so.

- Anchors, aliases and merge keys (`<<`) are read. An edit whose path
  passes through an alias or a merge key is refused for that edit, and
  the UI offers to open the file. yaml-edit's path API refuses writes
  through aliases by default (`AliasPolicy::Refuse`), but kyubi
  navigates segment by segment (see
  [Format adapters](#format-adapters)), so the YAML adapter checks every
  node on the path for an alias or merge key itself.
- Only the first document of a multi-document file is read. Further
  documents produce an error, and edits are refused.
- Enum values such as `on` and `off` are written quoted (`"on"`), so
  tools that apply YAML 1.1 rules do not read them as booleans. The
  reader takes YAML 1.2 Core booleans only (serde-saphyr's
  `strict_booleans`), so bare `on`, `off`, `yes` and `no` are strings
  (Q8, 2026-12-01). Duplicate keys reach the normaliser and are
  diagnosed as in JSONC, and a further document is reported with its
  position.

## Lossless editing

### SettingEdit

Every write, whether it comes from the UI, settings sync, a quick fix or
the CLI, is a `SettingEdit` for one file:

```rust
// Illustrative.
pub struct SettingEdit {
    pub target: Target,            // Application | Profile(name) | Account(acct)
                                   // | Space(acct, space_id) | Room(acct, room_id)
                                   // | PolicyUser
    pub condition: Option<CondSet>,
    pub key: SettingId,
    pub op: EditOp,                // Set(Value) | Remove
}
```

**Reset is `Remove`** in every format. Session writes go to memory and
never reach this pipeline. The machine policy file is never written, and
the derived policy values are never a target.

### Format adapters

Each format has an adapter with one reader and one lossless editor. The
reader is the one source of values and spans. The editor only produces
new text. Both sit in `kyubi-settings` because they parse and serialize
file formats, one of the shell's classes under D15; what a value means
once it is read is decided in `kyubi-core`.

| | JSONC | TOML | YAML |
|---|---|---|---|
| Reader: values and spans | jsonc-parser 0.34.0 `parse_to_ast`; nodes carry `range()` | toml_edit 0.25.22 `Document::parse`, which keeps spans | serde-saphyr 2.2.0, with `Spanned` values and `Budget` limits |
| Lossless editor | jsonc-parser `cst` feature: `CstRootNode::parse`, `CstObject::{get, append, insert}`, `CstObjectProp::{set_value, remove}` | toml_edit `DocumentMut` | kyubi's own text editor, bounding values with yaml-edit 0.3.6's lexer and locating keys from the reader's spans; kyubi writes the value text (D40) |
| Parse options | comments and trailing commas on; JSON5 extras off | TOML 1.1 | YAML 1.2 Core booleans; duplicate keys passed through (see [YAML specifics](#yaml-specifics)) |
| Default style for new keys | flat dotted keys at the top level | tables (`[privacy]`) | nested mappings |
| UI editing | editable | editable | editable; style of a replaced value not guaranteed (D40) |

Evidence: [research/config.md](research/config.md) §3 for jsonc-parser,
toml_edit and serde-saphyr. The yaml-edit items were read on
[docs.rs for 0.3.6](https://docs.rs/yaml-edit/0.3.6/yaml_edit/path/trait.YamlPath.html):
its `YamlPath::{try_set_path, try_remove_path}` take a path string with
`.` as the separator and return a `PathError`. Room IDs and event types
contain dots, and the page does not document escaping. The YAML adapter
therefore navigates one segment at a time through the document's mapping
API rather than through path strings. As built (M3, 2026-12-01), the
adapter uses neither: it finds each key from the reader's spans and
bounds each value with the tokens of yaml-edit's lossless lexer
(`yaml_edit::lex`), because the reader's value spans leave out a flow
collection's closing bracket and start a block sequence at varying
places. The spike for Q8 read and used the mapping methods
(`find_entry_by_key`, `get`, `set`, `remove`,
`MappingEntry::set_value`); `set_value` is where the test failed
([research/yaml-lossless-editing.md](research/yaml-lossless-editing.md)).

toml_edit loses spans when a `Document` becomes a `DocumentMut`
(`despan()`), so the TOML adapter parses twice: once with `Document` for
diagnostics, once with `DocumentMut` for the edit.

### Placement of new keys

- If the setting already exists in the target section, it is edited in
  place, in whatever style it was written.
- Otherwise the new key follows the style of the nearest existing
  ancestor: inside an existing `privacy` object or `[privacy]` table if
  there is one, flat if the section already uses flat keys for that
  group.
- Otherwise the format's default style from the table above.
- A `Remove` that leaves an object or table empty removes the container
  too, unless the container holds comments.
- The file's line endings, final newline, indentation unit and BOM are
  kept.

### Write procedure

```mermaid
sequenceDiagram
    participant UI as settings UI
    participant St as settings store
    participant Ad as format adapter
    participant FS as file system
    participant W as watcher
    UI->>St: SettingEdit
    St->>FS: read target bytes (hash h0)
    St->>Ad: parse, refuse if syntax errors
    Ad->>Ad: apply edit to lossless tree, render text
    Ad->>Ad: re-read new text, compare with expected
    St->>FS: re-hash target, restart once if not h0
    St->>FS: write temp file, sync, rename over target
    St->>St: re-read the file, notify
    FS-->>W: change event
    W->>St: look: the files are as held, nothing to do
```

1. Locate the target file. If it does not exist, create it, with its
   schema reference, in the format of new files, and create missing
   directories.
2. Read the current bytes and hash them (h0).
3. Parse. **If the file has syntax errors, refuse the write**, as VS
   Code and Zed both do. Show the errors and offer "open file".
4. Apply the edit to the lossless tree and render the new text.
5. **Verify after editing.** Re-read the new text with the format's
   reader. Its values must equal the old values with exactly this edit
   applied, as `kyubi-core` computes that from the parsed old values.
   Otherwise abort and report an internal error. Nothing is written;
   both texts stay in memory for a bug report the user may choose to
   export.
6. Re-hash the file on disk. If it no longer matches h0, another program
   changed it. Start again from step 2, once. If it changes again, fail
   and show the conflict.
7. Write atomically. Write a temporary file in the same directory,
   `sync_all` it, then rename it over the target. `std::fs::rename`
   replaces an existing destination, and does not work across mount
   points, so the temporary file must be in the target's directory
   ([std docs](https://doc.rust-lang.org/std/fs/fn.rename.html)). Unix
   permissions of the old file are kept. If the target is a symlink, the
   resolved file is written, so dotfile managers keep working.
8. Re-read the file into the store and notify subscribers. The
   [watcher](#watching-files) then finds what the store holds.

### Property tests and the YAML fallback

Each adapter has a property test: generate a file with comments in every
legal position, apply a random sequence of `Set` and `Remove` edits, and
check that

- the reparsed values equal the expected values, and
- every comment token outside the edited key's span survives byte for
  byte.

YAML has its own property test with the weaker guarantee of
[D40](architecture.md#decision-records): the reparsed values equal the
expected ones, and every byte outside the edited entry survives, but the
edited value's own indentation and style are not checked. yaml-edit
0.3.6 failed the full test
([Q8](open-questions.md#settled-by-a-test-or-prototype), 2026-12-01);
the `yaml_edit_*` tests in `crates/kyubi-settings/tests/it/yaml.rs` pin
its output. A format whose test fails for the file's meaning, rather
than its style, becomes **read-only in the UI**: values still load, and
the settings UI shows "edit this file in a text editor" with an "open
file" button. A write that changes meaning is never offered.

**As built for JSONC and TOML** (M3, 2026-12-01). The tests are
`jsonc_edits_are_lossless` and `toml_edits_are_lossless` in
`crates/kyubi-settings/tests/it/`, 256 cases each, one to four edits per
case, over account files with a top level, a condition block, a room
table with a block and a space table. Generated files vary line endings,
BOM, final newline, indentation, trailing commas (JSONC) and flat,
nested, dotted and `[table]` keys (TOML), with numbered comments in
every position the format allows. The definition of lossless they check
is stricter than comments alone: every byte outside the edit survives,
in order.

- A `Set` of an existing key may change only the bytes of its old value.
- A `Remove` may change only the full lines of the removed entry (its
  own comments on those lines included), the separator comma before it
  when it was the last entry, and the full lines of each container the
  removal empties. A container goes only if it holds nothing else and no
  comment is written on its lines outside the removed entry's lines.
- A new key may only insert: the old text is a subsequence of the new,
  in at most four inserted runs.

Two library behaviours shaped the adapters. jsonc-parser's `remove`
collapses an emptied `{ … }` onto one line, and toml_edit's removal of a
key takes the comment lines above it, which it stores in the key's
decor; so both adapters remove entries by deleting exactly those lines
of text, located from the reader's spans, and use the library only when
another entry or a brace shares the lines. toml_edit 0.25.21 writes
every line break as LF, even with no edit; the TOML adapter edits an LF
copy of a CRLF file and restores CRLF after, and refuses a file that
mixes the two (`MixedLineEndings`).

**As built for YAML** (M3, 2026-12-01). The editor is
`kyubi_settings::yaml::edit`, and its test is
`yaml_edits_keep_meaning_and_comments` in
`crates/kyubi-settings/tests/it/yaml_d40.rs`: 256 cases, one to four
edits per case, over the same account sections as JSONC and TOML.
Generated files mix nested and flat keys; block, compact (`-` at the
key's column) and flow collections; plain, single- and double-quoted
scalars, among them strings YAML would misread (`on`, `~`, `a: b`,
`*a`); comments before keys, after values, on a container's key line and
between sequence items; 2-, 3- and 4-space indentation, CRLF, a BOM and
no final newline. Each edit must re-read to exactly the expected values,
and every byte outside the edited entry's lines must survive, in order.
The entry's lines are its key's line and every line indented deeper,
found by indentation alone. Beyond D40, the test checks that a file
which shows its indentation unit keeps it in every block mapping.

- A Set writes an inline value as an inline value, keeping a scalar's
  quoting where it can. A block sequence or mapping replaced by a
  non-empty one of the same kind stays a block at the old indentation;
  anything else goes after the colon, before a comment on the key's
  line. A plain scalar is written only when it is a letter followed by
  letters, digits, `_` and `-` and is no word YAML reads as a boolean or
  null; everything else is double-quoted.
- A Remove deletes the entry's lines and those of each container it
  empties that holds no comment, as in JSONC and TOML. A container that
  stays and would hold nothing gets `{}` after its colon, since
  `key: # comment` reads as null.
- A new key is written as nested block mappings in the file's
  indentation unit (the smallest step the file shows, else two spaces),
  or in flow style inside a flow mapping.
- Refused: a path through an anchor, an alias or a merge key, a mapping
  on the path that holds a merge key, a file with further documents, and
  keys after `-` or `? `.

## Watching files

While kyubi runs, a saved settings or keymap file is in force at once
([D533](architecture.md#decision-records), built 2026-12-23:
`kyubi_settings::watch`, `kyubi_settings::look`, `kyubi_ui::file_watch`,
`kyubi_ui::live_files`).

- **What is watched.** `notify` 9.0.0 watches **directories**, not
  files, because editors save by writing a new file and renaming it. The
  watched ones are `<config>`, `profiles` and each profile's directory
  in it, and the machine policy directory if it is there, each without
  what is below it. Links are resolved, and the directory that holds a
  linked file's target is watched too. The list is made again after each
  look, so a new profile's directory joins it. A directory that the
  system does not let kyubi watch leaves the others watched; the status
  line says so, and the log has `config.files_not_watched` with the
  reason, such as `permission_denied` or `too_many_watches`. When
  `<config>` itself is a link, one that is turned to another directory
  is noticed at the next start.
- **When it is looked at.** Once nothing was reported for 100 ms, or
  after two seconds of reports without a pause. What a report names does
  not matter: every settings file but the accounts' is read again and
  compared with what the store holds. A write of kyubi's own is what the
  store holds already, so it changes nothing. Accounts' settings are
  sealed and not among them
  ([Sealed account settings](#sealed-account-settings)).
- **Sealed files** (`kyubi_ui::sealed_files`, D623). Each account's
  directory is watched for `settings.enc` and `rooms.enc`, which
  [`kyubi config edit`](#editing-from-a-terminal) writes. They are read
  again as a whole, the rooms' by the account's actor, and what changed
  applies as after a change in the settings view. A change that comes
  just as the watch begins is found by the look that follows. If an
  account's directory cannot be watched, the status line says so.
- **A mistake keeps what was in force.** A file that does not parse, a
  second file for its scope or a link that leads nowhere leaves all the
  scope's values as they were, also where the scope had no file before.
  In a file that parses, a value that cannot be read is the safest one
  where its setting has a safety order
  ([D147](architecture.md#decision-records)), and else the one the
  setting had; the rest of the file holds. A condition block that is no
  table keeps the values it had, and an `extends` that cannot be read
  counts as a lost base. At the next start nothing is known of the last
  values, and D147's safest ones stand in.
- **What is said of it.** The status line names the file, the line and
  the setting, and points to `kyubi config check` for the rest. It never
  repeats what the file says there, which may be the name of a person or
  a room.
- **A file that is gone or empty** may be one that an editor is saving.
  It is looked at again after a second, and only then empties its scope.
  So is one that cannot be opened, which then keeps its values, with the
  diagnostic `unreadable`. No other file waits for it, and one that is
  gone only at the second look is looked at a third time.
- **What follows a change.** The store's observers act as after a change
  in the settings view. Accounts that `network.tor.required` refuses now
  are disconnected in the same turn
  ([D322](architecture.md#decision-records)). The status line says
  "Settings read again" and names the changed settings that wait for
  kyubi's next start (`advanced.logs.filter`, `network.tor.bridges`,
  `network.tor.keep_running_minutes`, `network.tor.detect_environment`,
  `privacy.timing.startup_delay_max_secs`), for their profile's next
  activation (`privacy.timing.within_profile`) or for an account's start
  (`security.encryption.backup_download`,
  `security.encryption.receive_from`, `security.encryption.send_to`,
  `network.connections.ipv4_only`, and those that feature modules name).
  activation (`network.vpn_exits.change`,
- **The keymap file** is looked at with them. Its shortcuts are bound
  again if its text changed.
- **The user's themes** have a watch of their own
  (`kyubi_ui::theme::live`), over `themes/`, each theme's directory, its
  `icons/`, its `images/` and each font's directory in its `fonts/`. All
  of them are read again after a report, and drawn if one says something
  else than before. A theme whose file is gone or empty stays for a
  second look too. The status line says "Read your themes again", and
  names a mistake in the theme in use. A report about a picture or a
  font has those read again too, with nothing said, and what is drawn
  stays until that is done.

## Validation and diagnostics

### Pipeline

For each file read:

1. **Parse** with the format's reader into an internal tree. Each node
   records its key span and value span. On a syntax error the file's
   last successful parse in this run stays in effect, so a half-saved
   file does not reset settings. At startup, with no earlier parse, the
   layer [could not be read](#what-cannot-be-read). Either way the error
   is shown. A parser library that panics on a file instead of returning
   an error gives a syntax error over the whole file, and the file is
   handled the same way ([D113](architecture.md#decision-records)).
2. **Normalise** flat and nested keys into one canonical tree, and build
   a side table from canonical JSON Pointer to source span. Duplicates,
   null, reserved-key misuse and alias room keys are diagnosed here.
3. **Scope checks.** Max scope, condition-block content,
   `effect = account` in profiles, `homeserver` settings in files, and a
   non-empty value at a scope outside the key's `nonempty_scopes`. The
   pipeline asks the `kyubi-core` predicate the resolver uses to skip a
   layer, so a diagnostic and the resolver never disagree. Each such key
   gets one clear diagnostic and is removed before schema validation, so
   the schema's "additional property" error does not repeat it.
4. **Validate** the canonical tree against the scope's schema with
   `jsonschema` 0.63.2, built with `default-features = false`. Its
   default features include `resolve-http` and `resolve-file`, which
   would let a `$ref` fetch from the network or disk. Turning them off
   also keeps reqwest out of `kyubi-settings`; only `kyubi-net` may
   build an HTTP client
   ([architecture.md](architecture.md#shape-of-the-system), boundary 3).
   The schemas are self-contained, so no retriever is needed.
   `Validator::iter_errors` yields every error, and each error's
   `instance_path()` is a JSON Pointer that the side table maps to a
   span.
5. **Deserialise per key** into the content twin, one setting at a time,
   using `serde_path_to_error` for nested values. A key that fails is
   dropped from that layer. The file stays partly effective.

Where a security-ordered setting is lost on the way, in any of these
steps but the scope checks, its layer holds the setting's safest value
instead ([below](#what-cannot-be-read)). The layers below show through
for every other setting.

Spans are byte ranges. They are converted to 1-based line and column (in
characters) for display and for the CLI.

### What cannot be read

A layer, or a key of it, that could not be read may have held the
stricter value. So it counts as holding the safest value of each
[security-ordered](#safety-orders) setting that it may set and that
could not be read ([D147](architecture.md#decision-records)). The safest
value is the least of the setting's safety order: the safe value of a
boolean, the first variant of an enum and the empty set of an
allow-list. An order without a least value (`lower`, `higher`,
`superset`) gives none; no registered setting has one.

| What could not be read | What counts as unreadable |
|---|---|
| The file does not parse at the start, is not UTF-8 text, its top level is not an object, or it has a second YAML document | Every setting each layer from the file may set: its top level, and in an account's file the context's room and spaces |
| The scope has two files | The same |
| An account's sealed room settings do not open under its key, or their text does not parse | Every setting the tables of the context's room and spaces may set |
| A name that would be the file's, or its directory's, is a link whose target is gone, or a directory stands under the file's name | The same |
| A room or space table is given twice or is not an object | Every setting that table may set |
| `rooms` or `spaces` is given twice or is not an object | The same, for every table of that kind |
| A condition block is given twice or is not an object | Every setting that block may set, while its conditions hold |
| A table's `settings_parent` is given twice or is not a room ID | Every setting that table may set, since the spaces the pin would have brought are lost (Q425) |
| A key is given twice, is null or fails the schema or its type | That key, in that layer |
| A group of keys such as `privacy` has a value that is not an object | Every setting of the group, in that layer |
| `extends` is given twice or is not a string, or its chain is cut because the base does not exist or would be the ninth profile | Every setting a profile may set, in a layer below the chain's root |

These are not unreadable: a file that does not exist, a key that names
no setting, a key its layer may not set, a condition kyubi does not
know, a table keyed by an alias, an `extends` in `default`, and a base
that is already in the chain. None of them could have been in force.

Three settings have no safety order and still do harm where another
layer answers for a lost one: `messages.search.history`,
`messages.search.delete_after` and `messages.search.max_disk` have
messages deleted from the search index. Where a layer that may set one
of them, or that key in it, could not be read, they have no value for
the index, whatever the other layers say, until the file is mended:
nothing is deleted or fetched by them (D894,
`nothing_answers_for_a_lost_setting_that_deletes`).

The layer takes its usual place, so the ordinary rules apply to it. A
narrower layer that was read overrides a `replace` setting; a
`tighten-only` setting stays at the safest value; a policy layer pins as
always, and a policy file that cannot be read pins the safest values.
`inspect` marks the layer as unreadable, and the settings editor says so
beside the setting.

A block of systems alone may set what the plain values around it may
([Syntax and content](#syntax-and-content)), so one that is given twice
or is not an object costs more than another block. On its system it
counts as holding the safest value of every security-ordered setting its
section may set, an application-wide one such as `network.tor.required`
included, until the file is mended. On the other systems it changes
nothing.

### Diagnostic shape

```rust
// Illustrative.
pub struct Diagnostic {
    pub file: ScopeFile,            // scope and path relative to <config>
    pub range: Range<usize>,        // bytes
    pub start: LineCol,             // 1-based line, column in characters
    pub severity: Severity,         // Error | Warning | Info
    pub code: &'static str,         // stable, e.g. "settings::max-scope"
    pub key: Option<SettingId>,
    pub message: String,            // never contains secrets; IDs only as written in the file
    pub fix: Option<SettingEdit>,   // quick fix through the lossless pipeline
}
```

Initial codes: `syntax`, `two-files`, `not-a-file`, `unreadable`,
`duplicate`, `null`, `unknown-key` (with a "did you mean"),
`module-absent` (info: a `labs.<id>` key or another of a module not in
this build), `max-scope`, `condition-content`, `nonempty-scope`,
`stored-on-homeserver`, `alias-key`, `reserved-key`, `type` (from the
schema), `deprecated`, `renamed`, `extends-chain`,
`restricted-from-sync`, `unopened` (an account's settings that could not
be opened).

### Where diagnostics appear

- **Problems panel.** A view listing every diagnostic of every scope
  file, grouped by file, with jump-to-location and quick fixes. Its
  badge counts errors.

- **Settings text view.** The raw-file view of a scope file, a text
  editor in the settings view, draws squiggles from the same diagnostics
  and shows them on hover. It re-runs the pipeline as the user types, on
  the background executor, without writing.

- **Settings UI rows.** A setting whose value in the edited scope is
  invalid shows the message under its control and offers "open file".

- **`kyubi config check`.** A CLI subcommand of the `kyubi` binary. It
  runs the pipeline over every scope file without starting the GUI,
  accounts or network, prints diagnostics (rendered with miette), and
  exits non-zero if any error exists. `--format json` prints
  machine-readable output for scripts and agents. `--scope <scope>`
  limits it. Accounts' settings and their rooms' are sealed, so of these
  commands only [`kyubi config edit`](#editing-from-a-terminal) reads
  them. Siblings: `kyubi config schema` writes the schemas,
  `kyubi config defaults` prints the defaults, `kyubi config path`
  prints the scope file paths.

  As built (M3, 2026-12-01): `kyubi_settings::check::report` collects
  every scope file's diagnostics from the store, limited by `--scope`,
  and prints them as `file:line:column: severity[code]: message` lines
  or as JSON (`--format json`), with paths relative to `<config>` and
  the machine file as `<machine>/`.
  `kyubi [--data-root <dir>] config check` loads the store from the
  configuration directory `kyubi_core::dirs::choose_root` picks, exits 1
  when any diagnostic is an error and 2 on a usage error or where it
  cannot do what was asked. It checks the keymap file too. Its siblings
  are built: `config path`, `config defaults`, `config schema`,
  [`config convert`](#another-format), and
  `config get <key> [--explain] [--profile <name>]`, which resolves for
  a window of the profile (`default` unless named). miette rendering and
  `get` for an account, room or space context wait
  ([TODO.md](../TODO.md)). No machine policy directory is read yet,
  since its locations are only proposed.

## Inspecting a setting

`inspect()` returns every layer's contribution for one key in one
context, as VS Code's `IConfigurationValue` does
([research/config.md](research/config.md) §1). It drives the settings
UI's indicators, tooltips and the CLI's
`kyubi config get <key> --explain`.

```rust
// Illustrative.
pub struct Inspection {
    pub key: SettingId,
    pub value: Value,                 // effective value, equal to resolve()
    pub default: Value,
    pub layers: Vec<LayerValue>,      // every layer that defines the key, in stack order
    pub winner: Option<LayerRef>,     // layer the value came from; None means default
    pub clamped_by: Vec<LayerRef>,    // layers whose meet changed the value
    pub ignored: Vec<(LayerRef, Ignored)>, // max scope, invalid, restricted, ...
    pub homeserver: Option<HomeserverValue>, // homeserver settings and constraints
    pub policy: Option<Value>,
}

pub struct LayerValue { pub layer: LayerRef, pub value: Value, pub trust: Trust }

pub struct LayerRef {
    pub scope: Scope,
    pub origin: Origin,   // profile name, space or room ID, user or machine policy,
                          // or the rule and fact behind a derived policy value
    pub condition: Option<CondSet>,
}
```

`occurrences(key)` is the context-free companion. It lists every file
section in every scope that defines the key, for the "also set in" line.

## The settings UI

The settings view is generated from the registry's metadata. No
hand-written table of settings exists, unlike Zed's `page_data.rs`
([research/config.md](research/config.md) §2). Its layout and keyboard
model belong to [ui-and-keyboard.md](ui-and-keyboard.md). What it shows:

- **Edit target.** A bar at the top chooses the scope being edited:
  Application, a Profile, an Account, a Space or a Room, and optionally
  a condition. Space and Room targets always name the account they are
  seen through ("Room *Design* via account *Work*"). The room picker
  lists only rooms that account has joined. Every value the view shows
  is resolved for that target's context.
- **Fan-out.** "Apply to all my accounts in this room" writes one edit
  per account file. With settings sync on, uploads after such an edit go
  out with independent jitter per account (D11).
- **Areas and sections.** They and their order come from
  [one list](#where-a-setting-goes), not from the structs. Each row has
  title, Markdown description and a widget chosen by type: toggle,
  dropdown with per-variant descriptions, bounded number, text, list
  editor, or map table. A map too complex for a table links to the file.
- **Indicators.**
  - a modified bar when the edited target's layer defines the key;
  - "Also set in: profile *private*, room *Design* (account *Work*), 3
    more", from `occurrences()`;
  - "Overridden by: room, `[dm]` in account", when a higher layer wins
    in this context;
  - "Limited by: space *X* (untrusted)" or "Limited by: `[public]`",
    from `clamped_by`;
  - "Managed" with a lock, when policy pins it, naming the lock file,
    the machine file, or the fact behind a derived policy value
    ("Managed by kyubi: this account uses Tor");
  - "Stored on your homeserver", for `homeserver` settings.
- **Row menu.** Reset (a `Remove` at the target), Copy ID, Copy as
  JSONC, Copy as YAML, Copy as TOML (a snippet in the format's default
  style, with the room or condition wrapper of the target), and Open in
  file (opens the scope file in the settings text view at the key's
  span, creating the file if needed).
- **Search.** Free text matches key, title, description and keywords.
  Filters:
  - `@modified`: defined at the edited target;
  - `@tag:<tag>`, for example `@tag:privacy`;
  - `@scope:<scope>`: settable at that scope, for example `@scope:room`;
  - `@id:<key>`;
  - `@feature:<module>`;
  - `@stored:homeserver`;
  - `@managed`: pinned by policy;
  - `@deprecated`.
- **Restricted and security-ordered settings.** Moving one toward its
  unsafe end asks for confirmation and names what will be sent or shown.
- **Deprecated settings** are hidden unless set, as in VS Code.
- **YAML edits keep meaning, not always style** (D40, 2026-12-01). When
  the edit target is a YAML file, the settings editor says that a
  changed value may be re-indented or rewritten in block style.

*As built (M3, 2026-12-01; rebuilt 2026-12-21,
[D150](architecture.md#decision-records)):* `kyubi_ui::settings_editor`.
The editor is the window's, and its edit targets are its tabs
([D660](architecture.md#decision-records), 2026-12-23): the application
file, shown as "All profiles", the file of the window's profile, and the
file of each account of the profile. An account's tab shows the values
resolved for that account, account-wide, and the other two those of a
window of the profile, where a row names each account of the profile
whose own value is used in its place. A setting the target may not hold
is not refused: a change goes to the nearest scope that may hold it, and
the row says whom it applies to.

The widget comes from the value type's own schema
(`kyubi_settings::shape`): a checkbox for a boolean, a drop-down list
with each choice's description for an enum, a text field for text, a
number with its bounds, and a list of words, a toggle per value for a
set of an enum's values, which can be typed as words too, and a field of
JSON for a map or anything else. Since 2026-12-26 a map to an enum's
values, `messages.timeline.event_visibility`, has a list instead
([D1032](architecture.md#decision-records)): a line for each entry with
its choices as buttons, those of the changes Kyubi has words for by
those words, and a way back for each entry the edited scope sets. A
press writes the scope's own entries with that one changed, never what
other scopes set. "Another type", or `enter`, opens the entries as text,
`name = value, …`. Other maps still have no such editor. A list of more
than 12 values, such as the fonts of the system, opens with a field:
typing leaves the values that fit, the arrows choose among them and
`enter` takes one
([D888](architecture.md#decision-records)).

A row's notes name an origin by its layer or `default`, without an
`acct-id` or room ID; a value from `kyubi --set` shows the command line
as its origin. The search takes free text, `@modified`, `@tag:`,
`@scope:`, `@id:` and `@feature:`; `@stored:`, `@managed` and
`@deprecated` are not built. Edits and resets go through
`Settings::write`, synchronously on the UI thread, and a `WriteError` is
shown by its own text. One room's or space's settings have an editor of
their own (built 2026-12-22,
[ui-and-keyboard.md](ui-and-keyboard.md#settingseditor)), opened from
its menu. It is drawn from a report without identifiers that the
account's actor has the store make (`Settings::report_room`), and its
edits go to the actor, which seals them
([Sealed room settings](#sealed-room-settings)). There is no room
picker. A file edited outside kyubi is shown as soon as it is saved
([Watching files](#watching-files)).
The keys are in
[ui-and-keyboard.md](ui-and-keyboard.md#settingseditor).

A setting's title is its field's name in words, or the `# Title` line
that opens its doc comment. Write one wherever the name does not read on
its own: search shows a setting apart from its section.

## Keymap files

The user keymap `<config>/keymap.{jsonc,yaml,toml}` is application-wide
([D531](architecture.md#decision-records)) and shares this machinery:

- the same three readers, with positions, so each problem names its line
  and column, and the same rules for two files, a syntax error while
  kyubi runs and a key given twice;
- `kyubi config check`, which checks it with the settings files, and
  `kyubi config path`;
- a generated `schemas/keymap.schema.json`, built from the registered
  actions with their descriptions and arguments, written with the
  others;
- [another format](#another-format) and
  [opening the files](#opening-the-files).

kyubi reads the file at its start, whenever it is saved
([Watching files](#watching-files)) and on `keymap::Reload` ("Read the
keyboard shortcuts file again"). Not built: recording a key in the
interface ([TODO.md](../TODO.md)).

The keymap is not resolved by the settings resolver. Its entries, the
chord grammar and the layering of the default keymap, feature-module
fragments and the user file belong to
[ui-and-keyboard.md](ui-and-keyboard.md#user-keymap-files). Settings
about the keymap (`controls.keyboard.preset`,
`controls.keyboard.which_key_delay`) are ordinary settings.

Theme files (`<config>/themes/<name>.*`, designed in
[ui-and-keyboard.md](ui-and-keyboard.md#themes-and-appearance)) use the
same adapters, watcher, diagnostics and a generated
`schemas/theme.schema.json` in the same way.

## Settings in Matrix account data

Matrix account data is synced between the user's devices and only the
user can read it through the API. It is **not** end-to-end encrypted:
the homeserver stores it in plaintext, and per-room account data also
reveals which rooms the user customises
([research/config.md](research/config.md) §4.6). kyubi's settings stay
in local files. Account data is used in two ways only.

### Interop events

Some preferences are defined by the spec, and other clients read them.
They must stay plaintext spec events. kyubi shows them in the settings
UI labelled "Stored on your homeserver" and edits them through
matrix-sdk 0.20.0. Settings with `storage = homeserver(...)` have no
file layers. A file key for one gets the `stored-on-homeserver`
diagnostic.

| Event | Shown as | Read and write through |
|---|---|---|
| `m.push_rules` | `notifications.messages.keywords`. A room's level is kyubi's own setting and not kept here since [D500](architecture.md#decision-records); a rule another client set for a room is read | `matrix_sdk::notification_settings::NotificationSettings`: `add_keyword`, `remove_keyword` |
| `m.ignored_user_list` | a list of ignored users under privacy | `Account::ignore_user`, `Account::unignore_user` |
| `m.media_preview_config` | `privacy.media.homeserver_previews`, `privacy.media.homeserver_invite_avatars`; both also limit `privacy.media.autoload` | `Account::observe_media_preview_config`, `Account::set_media_previews_display_policy`; room-level events through `Room::account_data` |
| `m.invite_permission_config` (spec v1.18) | invite blocking (MSC4380). Not designed yet: no kyubi setting, UI or design document covers it | `Account::set_invite_permission_config`, `Account::fetch_invite_permission_config`, `Account::get_invite_permission_config`, `Account::observe_invite_permission_config`, all on the stable type only |

The matrix-sdk names were read on
[docs.rs for matrix-sdk 0.20.0](https://docs.rs/matrix-sdk/0.20.0/matrix_sdk/struct.Account.html)
and in the `account.rs` source at tag `matrix-sdk-0.20.0`; the invite
permission methods were rechecked there on 2026-11-29. They read and
write `InvitePermissionConfigEventContent`, which is the stable
`m.invite_permission_config` type in
[ruma-events 0.36.0](https://docs.rs/ruma-events/0.36.0/ruma_events/invite_permission_config/struct.InvitePermissionConfigEventContent.html);
the unstable MSC4380 type exists there only behind the
`unstable-msc4380` feature, and the SDK methods do not fall back to it.
Servers reject writes of `m.push_rules` through the account-data
endpoint, so push rules always go through the push-rules API
([research/config.md](research/config.md), key facts).

### m.media_preview_config

The event is in spec main marked "added in v1.20", which is not
released; the latest release is v1.19 of 2026-07-08
([spec main source](https://github.com/matrix-org/matrix-spec/blob/main/content/client-server-api/modules/media_preview_config.md)).
Its rules:

- Clients MUST consult the resolved configuration before rendering a
  media preview automatically.
- Each property resolves independently: the room event's value, else the
  global event's, else `on`. A room value overrides the global one in
  either direction.
- Unrecognised values are treated as `off`. That includes a value that
  is not text, such as `false` or `null`: the property is there, so it
  does not pass to the global event or to `on` (SR-19). `private`
  permits previews only in rooms whose join rule is `invite`, `knock`,
  `restricted` or `knock_restricted`.

In matrix-sdk 0.20.0, `Account` reads the stable global event first and
falls back to the unstable `io.element.msc4278.media_preview_config`
type. Its setters write only the unstable type "until we know which
Matrix version will support it" (`account.rs`; type name from
[ruma-events 0.36.0](https://docs.rs/ruma-events/0.36.0/ruma_events/media_preview_config/struct.UnstableMediaPreviewConfigEventContent.html)).

kyubi handles the event as follows (proposed):

1. Two homeserver settings show the event's properties with the spec's
   own values: `privacy.media.homeserver_previews` (`off`, `private`,
   `on`, max scope room) and `privacy.media.homeserver_invite_avatars`
   (`off`, `on`, max scope account). They are resolved by the spec's
   rule (room event, then global, then `on`) from both the stable and
   the unstable event types. They have no file layers.
2. They act as a **homeserver constraint** on `privacy.media.autoload`.
   The value kyubi uses is the meet of the locally resolved autoload
   value and the constraint for the room: `off` means `never`; `private`
   means `never` unless the room is private by the spec's join-rule
   test; `on` imposes nothing. `invite_avatars = off` means no avatar
   loads for an invite, which the default `joined` already ensures.
3. kyubi therefore never shows more than the user's spec-level
   configuration allows, which satisfies the MUST, and never more than
   its own settings allow. `inspect()` reports both halves, and the UI
   says "Limited by your homeserver setting" when the constraint
   decides.
4. Editing a homeserver setting writes the global event with the SDK
   setter, or a room event with `Room::set_account_data`. The UI states
   that a room-level value tells the homeserver which room it is for.
5. The spec's resolution rule, the reading of unrecognised values as
   `off`, the join-rule test and the meet with `privacy.media.autoload`
   are `kyubi-core` decisions. `kyubi-matrix` reads the stable and
   unstable events and passes their raw values as plain data.

### Optional settings sync: one encrypted blob

Not built ([D39](architecture.md#decision-records), 2026-12-01): kyubi
writes no account data of its own until the project controls a domain
for its namespace. The design below waits for that.

Settings sync is **off by default**, per account
(`accounts.connection.settings_sync`, restricted). Its account-data
event type and secret name sit in kyubi's own namespace, so a homeserver
that stores them learns that the account uses kyubi.
[D23](architecture.md#decision-records) therefore keeps it off by
default, and the dialog that turns it on says that the homeserver will
learn the client's name. When the user turns it on:

- **What syncs.** The account scope of that account, including its
  `rooms` and `spaces` tables, limited to settings whose `sync` is
  `default`, or `opt-in` and included by the user. Application scope
  never syncs, because syncing Tor or proxy configuration would itself
  be a fingerprint. Profiles do not sync in the first release.
- **One blob.** The synced content is serialised, padded to a multiple
  of 4 KiB to blur its size, and encrypted with an AEAD
  (XChaCha20-Poly1305) under a random 32-byte key. It is stored as one
  global account-data event, never as per-room events. The event type
  and secret name need a namespace kyubi controls. The project has no
  domain, and `kyubi.dev` belongs to an unrelated product
  ([research/prior-art.md](research/prior-art.md), name check), so the
  namespace is [Q18](open-questions.md#for-the-user). This document
  writes `<ns>.settings.v1`.
- **The key** is stored in the account's secret storage (SSSS) through
  `matrix_sdk::encryption::secret_storage::SecretStore::{put_secret, get_secret}`
  ([research/config.md](research/config.md) §4.6), as secret
  `<ns>.settings_key`. An account without secret storage cannot sync
  settings. Each account has its own key and nonces, so blobs on
  different homeservers cannot be matched by ciphertext.
- **Timing.** Uploads are debounced and jittered per account, and no two
  accounts upload in the same instant (D11). Size and update times still
  leak, and the UI says so when sync is turned on.
- **Merging.** A three-way merge per key, between local, remote and the
  last synced base, as VS Code's settings sync does. The base is kept in
  the account's encrypted data directory. When both sides changed a key
  differently, the local value is kept and the conflict is listed in the
  problems panel with "take remote". Remote changes are written into the
  account file through the [lossless pipeline](#write-procedure), so the
  file stays the source of truth. `restricted` settings are never taken
  from the blob. A block for one operating system syncs as that block,
  and a remote plain value is written to the plain values, not where an
  edit on this computer would go (D530): what holds on one system must
  not reach the others as a value for all.
- **Placement.** `kyubi-matrix` performs the account-data reads and
  writes and the encryption, because it owns the `Client` and secret
  storage. `kyubi-settings` sees only plaintext content and turns the
  result into `SettingEdit`s. The decisions are in `kyubi-core`: which
  keys sync, the three-way merge and its conflicts, the refusal of
  `restricted` settings, the padded size, and the upload delays, which
  it computes from a random seed the shell supplies (D11, D15).

There is no standard encrypted account data. MSC4441 is an open proposal
that mentions an account secret for account data; kyubi does not depend
on it ([research/config.md](research/config.md) §4.6, search snippet
only).

## The resolver in kyubi-core

The resolver is pure, synchronous code in `kyubi-core` (decided, D9 and
the [crate map](architecture.md#crate-map)), proposed as module
`kyubi-core::settings` next to `kyubi-core::layout`. It sees no files,
no serde and no Matrix types. `kyubi-settings` converts parsed files
into layers, the account actor converts room state into facts, and
`kyubi-settings` calls the resolver with both. Every decision this
document describes is in this module or beside it in `kyubi-core`; the
shell crates read, write, parse, watch and render (D15).

### Interface

```rust
// Illustrative. Plain data in, decisions out. Verified with Verus.
pub enum Scope { Default, Application, Profile, Account, Space, Room, Session, Policy }
pub enum MergeKind { Replace, DeepMerge, Union, TightenOnly }
pub enum Trust { Trusted, Untrusted }

pub struct SettingMeta {
    pub max_scope: Scope,
    pub merge: MergeKind,
    pub order: Option<SafeOrder>,   // lattice description; Some = security-ordered
    pub session: bool,
    pub restricted: bool,
    pub on_homeserver: bool,        // storage = homeserver(...): no file layers
    pub nonempty_scopes: ScopeSet,  // where a non-empty set counts; all scopes by default
}

pub enum Permit {
    Any,                            // the layer may set any valid value
    EmptyOnly,                      // only the empty set: outside nonempty_scopes
    Never(Ignored),                 // max scope, condition content, session, restricted, ...
}

pub enum Value {                    // strings are interned by kyubi-settings
    Bool(bool), Int(i64), Enum(u16), Str(StrId),
    List(Vec<Value>), Map(Vec<(StrId, Value)>),
}

pub struct LayerKey {
    pub scope: Scope,
    pub depth: u8,                  // position in the profile chain or space chain
    pub condition: Option<CondSet>, // None = plain values
    pub source: Source,             // File | Sync | Session | MachinePolicy | Derived
}

pub struct Layer { pub key: LayerKey, pub entries: Vec<(SettingId, Value)> }

pub fn resolve(reg: &Registry, layers: &[Layer], facts: &Facts, id: SettingId) -> Value;
pub fn inspect(reg: &Registry, layers: &[Layer], facts: &Facts, id: SettingId) -> Inspection;
pub fn permits(meta: &SettingMeta, layer: &LayerKey) -> Permit;
pub fn trust(layer: &LayerKey, facts: &Facts) -> Trust;
pub fn space_chain(graph: &SpaceGraph, start: RoomRef, cap: u8) -> Vec<ChainEntry>;
pub struct ChainEntry { pub space: RoomRef, pub pinned: bool }
pub fn profile_chain(profiles: &[ProfileDecl], active: ProfileId) -> ProfileChain;
pub fn unread_value(meta: &SettingMeta, layer: &LayerKey) -> Option<Value>;
pub fn base_unread(profiles: &[ProfileDecl], active: ProfileId, unread: &[ProfileId]) -> bool;
pub fn derived_policy(env: &EnvFacts, detect_environment: bool,
                      account: Option<NetworkPolicy>) -> Layer;
```

- `kyubi-core` orders the layers itself by `LayerKey`, so the caller's
  storage order cannot change a result.
- `Facts` are the condition facts for the context (direct, encrypted,
  join rule, membership, tags, panel kind) and the context's space chain
  as `space_chain` returned it. `resolve` selects the blocks that hold.
- `permits` is the one answer to "may this layer set this key": the
  fold, the diagnostics pipeline and the schema generator all call it.
  `EmptyOnly` makes the fold skip a non-empty value, the pipeline report
  `nonempty-scope`, and the schema emit `maxItems: 0`.
- `trust` derives a layer's trust from its scope, its condition set and,
  for a space layer, the pin flag of its entry in the chain: a space
  layer is untrusted unless pinned, and a condition block is untrusted
  if any of its conditions is (see [the initial set](#the-initial-set)).
  The shell never supplies trust or pin flags.
- `unread_value` gives what a layer counts as holding for a setting that
  [could not be read](#what-cannot-be-read) there, and `base_unread`
  says whether a profile chain lost a base. The shell adds both to the
  layers as ordinary entries, so `resolve` and `inspect` treat them as
  any other.
- `space_chain` receives the raw facts listed under
  [the primary-parent rule](#the-primary-parent-rule) and decides
  candidacy and parent-event validity itself. Each entry says whether
  its binding is pinned. A space above the first unpinned hop is
  returned unpinned, as
  [the trust rule](#trust-consequence-for-space-scoped-settings)
  requires.
- `derived_policy` takes `network.tor.detect_environment` already
  resolved, which is possible because no rule sets that key.
- `kyubi-settings` caches results per (context, key) and invalidates
  them when a layer, a fact or the chain changes. Subscribers keyed by
  (context, key) are notified only when the value changes.

### Properties verification.md proves

[verification.md](verification.md) states the resolver's properties
precisely, as its SR properties, and proves them. The first seven below
are the ones [research/config.md](research/config.md) §4.7 lists, in its
order. Properties 12 to 16, and the derived policy values in property 4,
are new in this document and are still to be stated in verification.md.
So are properties for the other `kyubi-core` decisions placed here:
`permits`, the window's profile pick, condition evaluation, space
candidacy and parent-event validity, the `m.media_preview_config`
resolution and its meet, the expected values after an edit, and the sync
padding and upload delays.

1. **Precedence.** For a `replace` setting that is not security-ordered,
   the result is the value of the highest-precedence permitted layer
   that defines the key, or the default.
2. **Scope non-interference.** For max scope *s*, the result does not
   depend on any layer narrower than *s*. Since a condition block with a
   condition of a room or a panel may hold only room-settable settings,
   room and space state cannot affect application-only or account-only
   settings. This is the key security property.
3. **Tighten-only.** For a `tighten-only` setting that no policy layer
   pins, the result is ⊑ the value of every permitted layer from the
   anchor on, and ⊑ the default when the anchor is untrusted.
4. **Policy dominance.** If a policy layer defines the key with a value
   `permits` accepts, the result is the last such layer's value (derived
   policy values over the machine file over the user lock file),
   whatever the other layers hold and whatever the merge kind.
5. **Edit and reset correctness.** For a `replace` setting, after
   `Set(L, k, v)` on a trusted, permitted layer `L` with no higher
   permitted layer defining `k` and no later untrusted clamp, `resolve`
   returns `v`. After `Remove(L, k)` it returns what the stack without
   `L[k]` returns.
6. **Parent-chain selection.** `space_chain` terminates, is
   deterministic and independent of the order candidates are listed in,
   returns no duplicates and never the room itself, has at most `cap`
   entries, and each entry is the primary parent of the one before it by
   the stated rule.
7. **Condition-block ordering.** Layers are applied in the scope-major
   order of [Ordering](#ordering).
8. **Untrusted layers never loosen.** For a security-ordered setting,
   removing any set of untrusted layers yields a result at least as
   unsafe as the one with them: `resolve(with) ⊑ resolve(without)`.
9. **Determinism.** The result depends only on the multiset of layers
   and facts, never on their storage order.
10. **Profile locality.** Changing the window's profile changes a
    setting's result only if its profile-layer contributions differ.
    Settings with `effect = account` and max scope `application` never
    change.
11. **Inspect agrees with resolve.**
    `inspect(...).value == resolve(...)`, and `winner` and `clamped_by`
    name exactly the layers that set or limited it.
12. **Derived policy values only tighten.** Every value `derived_policy`
    returns is the safe end of its key's safety order, so for every key
    `resolve(with derived) ⊑ resolve(without)`. The layer depends only
    on its environment and registry inputs.
13. **Profile chain.** `profile_chain` terminates, ends at the active
    profile, repeats no profile, has at most 8 entries, and stops just
    before the first repeated, missing or ninth profile.
14. **Sync merge.** Per key, the merge takes the remote value only when
    the local value equals the base and the key is not `restricted`; it
    keeps the local value otherwise, and reports a conflict exactly when
    both sides differ from the base and from each other.
15. **Non-empty scopes.** For a setting with `nonempty_scopes` *S*, the
    result is non-empty only if some trusted layer whose scope is in *S*
    defines a non-empty value. No layer outside *S*, policy and the
    derived policy values included, can make the result non-empty.
16. **Trust is derived.** `trust` marks a layer trusted exactly when it
    is not a space layer with an unpinned entry and its condition set
    holds no untrusted condition. No input other than the layer's key
    and the facts' chain affects it.
17. **What could not be read is never less safe.** For a
    security-ordered setting whose order has a least value, a layer that
    [could not be read](#what-cannot-be-read) and counts as holding that
    value gives a result ⊑ the one the layer would have given, whatever
    it held. No other key changes, nor a setting without an order.
18. **A lost base profile.** `base_unread` holds exactly when the
    chain's root is not `default` and its `extends` could not be read,
    or names a profile that is missing or would be the ninth. A layer of
    the safest values below the root then gives results ⊑ those the lost
    base would have given.

### As built in kyubi-settings

M3, 2026-12-01. The store is `kyubi_settings::store::Settings`. It reads
every scope file through the pipeline with the core's `permits`
(`kyubi_settings::convert::file_permits`), so each `max-scope`,
`condition-content`, `nonempty-scope` and `stored-on-homeserver`
diagnostic carries the core's reason, and the schema generator renders
the same answer. For a context (a window's profile, or an account with
an optional room or space) it builds the layers of the
[layer order](#layer-order) and hands them to `LayerStack::new`, which
sorts them and derives their trust; `ContextStack::get` calls `resolve`
and `ContextStack::inspect` calls `inspect`. The space chain is the
core's `space_chain` over the account's space facts with the file's
`settings_parent` pins filled in; the profile chain is the core's
`profile_chain` over every profile file's `extends`. The derived policy
values come from `derived_policy`, with `network.tor.detect_environment`
resolved first without them.

- **Conversion.** A value of an enumeration with a safety order becomes
  its position, safest first; every other value keeps its shape, text as
  text, and maps in key order. A test checks that every security-ordered
  default has its order's shape, because a value of the wrong shape
  counts as the least safe.
- **What the store holds as data.** Each account's profile and network
  policy, given by the shell from the account registry, so an account
  always resolves with its own profile (D37). The command-line layer
  (`set_command_line`, SR-22) and session toggles (`set_session`) live
  in memory and are checked against `permits` and the schema.
- **The command line** (M3, 2026-12-01). `kyubi --set <key>=<value>` may
  repeat, and `--log-filter <directives>` is
  `--set advanced.logs.filter=<directives>`
  ([D34](architecture.md#decision-records)). The text after `=` is read
  as JSON when the setting's type takes that, and as a string otherwise
  (`SettingMeta::value_from_text`), so `--set advanced.logs.filter=warn`
  needs no quotes. An unknown key or a value of the wrong type refuses
  the start, naming the key. `kyubi` loads the store before its logging
  layer, and `advanced.logs.filter` comes from it: when the core's
  `choose_filter` picks the flag or the setting, the filter is
  `advanced.logs.filter` as the store resolves it. So a policy file that
  locks `advanced.logs.filter` beats `--log-filter` too, as SR-22 orders
  the layers; D34 did not address a lock.
- **Writes.** `Settings::write` follows the
  [write procedure](#write-procedure): it refuses a target that names no
  section (an invalid profile name or `acct-id`, a table not keyed by a
  room ID, a block in a policy file), a value `permits` or the schema
  refuses, and a file with syntax errors; it applies the edit through
  the format's adapter, re-reads the text through the whole pipeline,
  and writes only when the edited section holds exactly what the core's
  `expected_after` computes (SR-20) and nothing else changed, `extends`
  and `settings_parent` included. A file kyubi creates uses the format
  the store is given (`Options::new_file_format`, TOML in the app) until
  `advanced.files.new_file_format` is registered.
- **The system** (2026-12-23, D530). The store takes the system it was
  built for, and passes it with every context's facts. A write that
  names no block goes where the core's `edit_block` says (SR-27); one
  into a block that cannot be read is refused, with the reason. Tests
  and `kyubi-ui`'s previews give another system with
  `Settings::set_system`.
- **With no room** (an account-wide or window lookup) the store passes
  facts under which no condition holds.
- **What cannot be read** (2026-12-22, D147). The reader records each
  place it could not read (`read::Unread`), and the store adds what the
  core's `unread_value` names for it as ordinary values of that layer,
  or, where `base_unread` says that a base was lost, as a layer below
  the chain's root. `LayerReport::unread` marks them in an inspection,
  `Settings::unread_files` lists the files, and a window that opens on
  such settings says so in its status line. A cut chain also has its
  `extends-chain` diagnostic, from the core's `profile_chain_cut`. A
  write starts from the file's text, so it never saves one.
- Not built yet: built-in profiles and conditional defaults
  ([TODO.md](../TODO.md)).

### What is not verified

The format readers and editors, schema generation, the `jsonschema`
validation, the watcher, the settings UI, and settings sync's
account-data I/O and encryption. These are tested with property tests,
fuzzing of each reader on arbitrary bytes, and the integration tests
above, as [research/verus.md](research/verus.md) recommends. "Tested" is
never called "verified" ([glossary](architecture.md#glossary)).

## Crates used

Versions were checked on crates.io on 2026-11-28.
[dependencies.md](dependencies.md) is the authoritative list.

| Crate | Version | Use |
|---|---|---|
| `schemars` | 1.2.3 | schema generation from the content twins |
| `jsonschema` | 0.63.2, `default-features = false` | validation; no `$ref` retrieval |
| `jsonc-parser` | 0.34.0, feature `cst` | JSONC reading (`parse_to_ast`) and lossless editing |
| `toml_edit` | 0.25.22 | TOML reading (`Document`) and lossless editing (`DocumentMut`) |
| `serde-saphyr` | 2.2.0 (3.0.0-rc.1 exists; not used) | YAML reading with spans and budgets |
| `yaml-edit` | 0.3.6 | its lexer bounds YAML values for kyubi's own editor (D40) |
| `notify` | 9.0.0 | directory watching |
| `inventory` | 0.3.25 | setting-group registration |
| `serde_path_to_error` | 0.1.20 | per-key deserialisation errors |
| `miette` | 7.6.0 | CLI rendering of diagnostics only |
| `serde_yml`, `serde_yaml` | rejected | unsound or unmaintained ([research/config.md](research/config.md) §3) |

## Open points

Answered by the user on 2026-12-03:

- [Q19](open-questions.md#for-the-user): no calls on `proxy` accounts
  (D48).
- [Q68](open-questions.md#for-the-user):
  `privacy.profile.publish_timezone` stays, an opt-in that defaults to
  off.

Settled by a test:

- [Q8](open-questions.md#settled-by-a-test-or-prototype): whether YAML
  is editable from the UI. Answered 2026-12-01: not losslessly; the
  owner made it editable anyway under D40's weaker guarantee.
- [Q12](open-questions.md#settled-by-a-test-or-prototype): whether a
  device name an OAuth authorization server derived can be cleared,
  which `accounts.names.device` with no value relies on.
- [Q46](open-questions.md#settled-by-a-test-or-prototype): whether
  editors resolve a relative `"$schema"` path in a JSONC file. Answered
  2026-12-01: VS Code does, from the file's own directory.
