# Plan: settings per profile, account and room

Status: **accepted in outline** on 2026-12-21 as D145 and D146
([decision records](../architecture.md#decision-records)), with Q420 and
Q421 answered; the details those records list as proposed are proposed.
Researched the same day at master dfdc606. Nothing of it is built. It
covers where a setting may be set and where the values of a single room
are stored. The settings editor's look, search and widgets are separate
work. D134, which makes profiles the boundary between accounts that must
not be linked, was a draft when this was written and is accepted since
2026-12-22.

Terms follow the [glossary](../architecture.md#glossary): **scope**,
**max scope**, **profile**, **context**, **untrusted layer**. This plan
adds one, **preset**, defined [below](#presets).

## Problem

The owner raised three things on 2026-12-21:

- Too many settings cannot be set on a profile. A profile should hold
  the application's settings, with only rare exceptions above it.
- Most settings should also be settable for one account or one room.
- Writing room and account IDs into the configuration is a privacy
  concern. Named groups of settings, linked to rooms by an encrypted
  association, would avoid it, but changing one room from its
  right-click menu must stay simple, and a generated group per room
  would be clumsy.

## Recommendation

1. **Raise the max scope of 42 of the 48 application-only settings now**
   and of one more later, leaving five that belong to the whole process.
   Keep the application file as a shared layer, call it "All profiles"
   in the interface, and make the profile the place edits go by default.
2. **Store each room's own values in a sealed file per account**, never
   in the configuration files. A right-click change writes there
   directly, with nothing to name and no group to create.
3. **Add presets as a second step**: named groups of settings, written
   in the plain configuration files, that a room can use. Which rooms
   use which preset is in the sealed file.

Steps 1 and 2 need no change to the resolver's specification except the
rule for an unreadable file. Step 3 does.

## What is built

Read in the source on 2026-12-21.

- **Max scopes.** `kyubi-settings` registers 72 settings (before D140
  the same day, which added six colour switches, counted in the proposal
  below): 42 `application`, 3 `profile`, 8 `account`, 19 `room`. Of the
  42, 26 are the switches of `appearance.identity_colours`. Feature
  modules add their own, mostly at `room`. So on a profile more than
  half of the editor's rows are refused, with the core's reason
  `max-scope`.
- **The editor** offers the application, profile and account files. It
  has no space or room target (`Subject::targets` in
  `kyubi-ui/src/settings_editor.rs`), so the 19 room settings can be set
  for a room only by hand-editing the account's file.
- **Profile values are read from one profile only.** The appearance, the
  log filter and the startup settings are resolved for the constant
  `DEFAULT_PROFILE`, whatever the window's profile (for example
  `apply_appearance` in `kyubi-ui/src/workspace.rs`). Raising a max
  scope has no effect for other profiles until each of these reads takes
  the window's or account's own profile.
- **Room values are resolved by the account actor**
  ([D54](../architecture.md#decision-records)), so no room ID reaches
  the interface. That works today for attachments, receipts, media
  loading, notifications and module flags. Some room settings have no
  reader at all yet, such as `writing.composer.send_key` (TODO.md).
- **What identifies anyone in the files today.** An account's directory
  is named by a random `acct-id`, so the account is not named. Room and
  space tables in its file are keyed by the real room ID, in plain text.
  [D32](../architecture.md#decision-records) accepted that on 2026-11-30
  (Q22) so that the files stay editable by hand, and
  [privacy-and-security.md](../privacy-and-security.md#what-value-level-encryption-leaves-visible)
  lists it as a known leak. On Windows `<config>` is also in the roaming
  folder.

The account scope therefore needs no new design. The privacy problem is
the room and space tables.

## Part 1: which scope each setting gets

### The rule

A setting's max scope is the narrowest place where a different value
could take effect. `application` is only for a setting that

- configures something the process has one of (its log, its Tor helper,
  its state key, an external program), or
- must hold across profiles to do its job (the delays between profiles
  of D134, which profile starts).

Nothing is `application` because only one value has been needed so far.

### Registered settings that are application-only today

| Setting | Proposed | Why, and what it needs |
|---|---|---|
| `appearance.colours.mode`, `.focus_mark`, `.expand_palette`, `.emoji` | `profile` | A window has one profile. Two open windows need Q424 |
| `appearance.identity_colours.*` (32) | `profile` | As above |
| `network.tor.required` | `profile` | It is `tighten-only`: "all profiles" on cannot be turned off by a profile, and a profile can require Tor for its own accounts. Resolved for each account at launch, not once for all; a value that does not resolve stops the launch, as before |
| `network.connections.ipv4_only` | `account` | The network policy it refines is per account. Never a room or space |
| `privacy.clipboard.secret_clear_secs` | `profile` | Read at each copy |
| `writing.images.max_dimension`, `.jpeg_quality` | `room` | The room's other attachment settings are read together with them |
| `privacy.attachments.review` | `room` | Needs a safety order, `always` before `when-unclean`, so that a space someone else controls cannot switch the review off |
| `controls.keyboard.preset` | `profile`, later | GPUI has one keymap per process. [keybindings-and-actions.md](keybindings-and-actions.md) already designs scoped bindings through an opaque key-context tag; this waits for it |
| `advanced.logs.filter` | stays | One log per process |
| `network.tor.detect_environment` | stays | A fact about the machine, read before any account |
| `privacy.attachments.ffmpeg_path` | stays | The path of a program on this machine, approved once. Removed on 2026-12-26 (D852) |
| `privacy.timing.startup_delay_max_secs` | stays | Under D134 it bounds the delays between profiles, which no profile may lower |
| `window.default_profile` | stays | Chooses the profile; D134 replaces it with `general.start.profile` |

That is 42 raised now, one later and five left.

### Settings designed but not yet registered

- To `profile`: `appearance.light_theme`, `appearance.dark_theme`,
  `network.connections.default_policy`,
  `security.encryption.cross_verify` (D134 allows pairs within one
  profile only).
- To `account`: `advanced.storage.store_profile`.
- Staying `application`: `network.tor.bridges`, `.transports` and
  `.dormant_when_idle` (one Tor helper), `security.lock.key_storage`
  (one state key), `advanced.files.new_file_format`.
- A zoom level, when it is added: `profile`.

### Settings that stop at the profile or account

Nearly all of these stay, because nothing narrower exists for the value
to act on. `encryption.*` is fixed when the account's client is built.
Presence, the device name and the timezone are one value per account on
the server. `privacy.screen_capture.exclude` protects a whole window.
`keyboard.*` acts on the window. `messages.threads.open_in` and
`messages.threads.tab_replaces` go from `profile` to `room`, since a
thread is opened from a room's timeline.

### "All profiles" and the profile

| Option | For | Against |
|---|---|---|
| **Keep both layers; edit the profile by default (recommended)** | Matches a profile being the application's settings. A shared value stays possible without `extends`. No resolver change | Two layers to explain, once there is a second profile |
| Remove the application layer; `default` becomes the base of every profile | One layer fewer. VS Code keeps its application-wide settings in the default profile this way | Whatever is set in `default` reaches every other profile unasked, a poor fit for profiles that exist to keep accounts apart |
| Keep both; edit the application file by default, as today | Nothing to build | A second profile then changes far less than its owner expects |

In the interface:

- The scope bar reads "All profiles", "Profile: " and the profile's
  name, then the account, space or room where there is one, from the
  broadest to the narrowest. With a single profile the "All profiles"
  tab is still there, but not selected.
- A setting that can only be shared is never shown as a refused row. It
  carries the note "Applies to all profiles", and editing it from the
  profile's tab writes the application file.
- The row menu has "Use for all profiles", which moves the value from
  the profile's file to the application file. VS Code has the same
  action, "Apply Setting to all Profiles".

**Timing between profiles.** A shared value can make several profiles
act on the network in the same instant: turning presence on for all
profiles would send a request from every active account at once, which
is what D134 rules out. A shared edit of a setting whose metadata says
`effect = account` therefore applies to the active window's profile at
once, and to each other active profile after its own delay from the
core's schedule, as after a network change.

## Part 2: where a room's values live

### Options

| | Right-click on one room | Same settings for many rooms | IDs on disk | Hand editing |
|---|---|---|---|---|
| **A. Room IDs in the account's file** (today, D32) | Simple | Repeat it per room, or a space table | Room and space IDs in plain text | Full |
| **B. Presets only, association sealed** | Needs a generated preset per room | One preset | None; the generated presets show how many rooms are customised, and with what values | Presets yes, associations no |
| **C. Random handles** (`rooms.r-7f3a`), handle-to-room map sealed | Simple | Repeat it per room | None; the number of rooms and their values are visible | Possible, but nobody can tell which room `r-7f3a` is |
| **D. Sealed file per account** | Simple | Repeat it per room | None; the padded file size only | None for rooms, except in the app |
| **E. D, then presets on top (recommended)** | Simple | One preset | None; preset names and values are visible | Presets yes, rooms in the app |

E keeps the two jobs apart. "Change this one room" is a sealed value
with no name. "Treat these ten rooms alike" is a preset, created only
when the user wants one. B is the owner's idea taken alone, and its
clumsiness comes from making the first job go through the second.

Its price is that a room's values can no longer be edited in a text
editor, versioned with dotfiles or carried over with a copied
configuration directory. That gives up the room and space part of
requirement R7's "editable in files". Q422 asks how much of it to
restore through the app.

### The sealed file

- `<data>/accounts/<acct-id>/rooms.enc`, one per account: a JSON
  document sealed as D32's files are, under the account's store key with
  its own purpose label. It opens with the account's stores, so an
  inactive profile's file stays closed (D134), and goes when the account
  is removed.
- It holds the `rooms` and `spaces` tables, each room's
  `settings_parent` pin, and each room's list of presets. The content
  has today's table format, checked by the same schema and the same
  `permits` rule, so the resolver receives the same layers as now.
- The content is padded to a multiple of 4 KiB before sealing, so the
  size gives only a coarse idea of how much is customised.
- `<data>` does not roam on Windows, unlike `<config>`.
- **If it does not open or parse**, the window says so. The lost values
  may have been the stricter ones, such as "never load media here".
  Until the user discards the file, every room of that account takes the
  safe end of each security-ordered room setting (D147), and changes are
  refused. The file stays in place until then, since setting it aside at
  once would loosen the rooms at the next start; discarding renames it
  to `rooms.enc.rejected-N`.
- **Leaving a room keeps its values; forgetting it deletes them.** The
  settings editor lists the rooms with their own values, since no file
  shows them any more.

What sealing covers: copies of the disk, backups, synced folders and a
configuration directory shared by mistake. A program running as the
user, with the keyring unlocked, can still read the file, as it can read
the accounts themselves.

### From the right-click menu

The menu itself is separate work. What this plan needs from it, each
entry being a named action with a palette entry (D25):

| Entry | Action | Effect |
|---|---|---|
| Notifications, media and other quick switches | the setting's own action | Writes the room's value |
| Room settings… | `room::OpenSettings` | Opens the editor with this room as its target, listing the settings a room can hold |
| Preset ▸ | `room::UsePreset { name }` | Adds or removes a preset (step 3) |
| Save as preset… | `room::SaveAsPreset { name }` | Makes a preset of the room's own values and uses it here (step 3) |
| Reset to defaults | `room::ResetSettings` | Removes the room's own values; asks first |

The same entries on a space act on the space's table, and on an account
they open the account's settings. The interface names the room by its
`RoomKey`; the account actor turns that into the ID and passes the edit
on, the way D54 already does for reads. An inspection's origins that
carry a room or space ID are mapped to keys on the way back.

Every value shows where it comes from, for example "This room", "Preset
quiet", "Space (not pinned)" or "This profile".

### Presets

A **preset** is a named group of settings that rooms, spaces and
accounts can use. The word is always qualified where it could be taken
for the keymap's `controls.keyboard.preset`. "Tag" is avoided: Matrix
has room tags, and settings metadata has tags.

```toml
# In the "All profiles" file or a profile's file.
[presets.quiet]
"notifications.messages.sound" = "none"
"messages.timeline.show_membership_events" = false
```

- **Content.** Only settings whose max scope is `room`, without
  condition blocks. The same preset in several files of the profile
  chain merges key by key, as other values do.
- **Order.** A room's presets apply after its space chain and before its
  own values, in the order listed, so a later preset wins over an
  earlier one and the room's own value wins over both. In the core this
  is a new layer source inside the `room` scope.
- **Trust.** A room's preset is trusted, since only the user assigns it.
  A space's preset is exactly as trusted as that space's own table.
- **Accounts.** An account's file may list presets in plain text, since
  its directory name is random. They apply below the account's own
  values.
- **Names are visible.** The preset's name and content are plain text;
  which rooms use it is not. The dialog that creates one says so.
- **Renaming** in the app updates the sealed lists. A preset removed by
  hand leaves rooms naming nothing: the editor reports how many, and the
  remaining layers apply.

Condition blocks such as `"[dm]"` stay for groups that Matrix itself
defines. Presets are for groups the user picks.

### Existing room tables

No editor writes them today, so only hand-written ones exist. Ignoring
them at once could loosen a room silently. Proposed: they keep applying,
each file shows one warning, and an action moves its tables into the
sealed file and removes them from the plain one. A key set in both takes
the sealed value.

## How others do it

- **VS Code** has application-wide settings that live only in the
  default profile, and an action that applies any one setting to all
  profiles. Its profiles cannot inherit from each other
  ([docs](https://code.visualstudio.com/docs/configure/profiles), read
  2026-12-21 from a copy of 2026-11-04;
  [research/config.md](../research/config.md)).
- **Element Web** orders its levels `device`, `room-device`,
  `room-account`, `account`, `room`, `config`, `default`
  ([settings.md at v1.11.85](https://eugit.opencloud.lu/OpenCloud/riot-web/raw/tag/v1.11.85/docs/settings.md),
  a mirror of an old release, read 2026-12-21). Its account levels store
  values in account data on the homeserver, which D39 rules out for
  kyubi.

## Questions

- Q420 (how one room's settings are stored) and Q421 (whether the
  application layer stays) were
  [answered by the user](../open-questions.md#for-the-user) on
  2026-12-21: option E, and yes.
- Q422 (editing room settings as text, answered since by D622) and Q423
  (a room upgrade) are [open](../open-questions.md#for-the-user), each
  with a recommendation this plan follows.
- Q424 (two windows with different themes) is open and
  [needs a test](../open-questions.md#settled-by-a-test-or-prototype).

## Work

1. Done 2026-12-21: the owner's answers and the documentation. D145's
   timing rule and `general.start.profile` wait for D134.
2. Done 2026-12-21, but for the two `threads` settings, whose room
   values need the thread module's room lookup (D54) and come with step
   5: the max scopes, the safety order of `privacy.attachments.review`,
   the schemas and the generated table. Each read of `DEFAULT_PROFILE`
   takes the real profile. The Tor and IPv4 reads change what leaves the
   machine, so the `shell-reviewer` reviews them (D90).
3. Done 2026-12-22 in the rebuilt settings editor
   ([D150](../architecture.md#decision-records)): the scope bar, the
   profile as the scope edited by default, and the "Applies to all
   profiles" note. Left: "Use for all profiles", which waits for the
   editor's row menu.
4. Done 2026-12-22: the core's rule for what cannot be read, through the
   specifier, auditor and prover (D89), and the store that applies it
   ([D147](../architecture.md#decision-records)). Then `rooms.enc` and
   its write path through the account actor
   ([configuration.md](../configuration.md#sealed-room-settings)).
5. Done 2026-12-22, in part: an editor for one room or space, opened
   from its menu, and "Reset settings"
   ([ui-and-keyboard.md](../ui-and-keyboard.md#settingseditor)). Left:
   the move of old tables, the quick switches in the menu, the two
   `threads` settings of step 2, and what becomes of a room's values
   when the user forgets it, which waits for the app to have a way to
   forget a room.
6. Presets: the core's new layer source and its properties, the reader,
   the editor and the menu.
7. Q424's test, then the appearance of two windows at once.
