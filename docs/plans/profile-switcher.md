# Plan: the profile switcher

Status: the model is **accepted** as
[D134](../architecture.md#decision-records) (2026-12-22), and what is
built follows D240 to D242, which are proposed. This plan keeps the
research of 2026-12-18 and the reasoning of 2026-12-21; where it and the
records differ, the records decide. Open questions: Q347, Q356, Q357,
Q412 and Q414 to Q416. Tracked by the `TODO.md` item "A profile switcher
in the title bar".

Terminology follows the [glossary](../architecture.md#glossary):
**profile**, **window**, **workspace**, **panel**, **account**.

## Problem

The owner asked on 2026-12-18 for a switcher in the title bar, between
the app's name and the palette: it shows the window's profile on a
background colour drawn from its name, switches to another profile,
keeps profile names unique and saves each profile's layout, perhaps with
a switch to turn that off.

On 2026-12-21 the owner proposed a model in which the switcher also
carries kyubi's protection against linking accounts by timing:

- Accounts that must never be correlated go in **separate profiles**.
  The profile, not random delays, is the primary protection.
- A profile's accounts do not connect until the user activates the
  profile, and the app starts with the profile activated most recently.
- Activating a profile leaves the profiles already active running in the
  background; a manual action disconnects and unloads one.
- Random delays between accounts of one profile stay available as an
  option, not the recommendation. Where a profile's accounts are set to
  use them, an unload uses them too: each account disconnects after its
  own delay.

What is decided, and what is built:

- **D37** (accepted): each account belongs to one profile; a window
  belongs to one profile and shows only its accounts; several profiles
  may run at once in one process, each with its own windows.
- **D79** (accepted): a window's workspace holds its profile, and no
  edit carries a panel to another window; every edit that adds a panel
  checks it against the workspace's profile.
- [configuration.md](../configuration.md#how-a-window-picks-its-profile)
  (proposed) designs `profile::Switch { name }` as a change of the
  active window's profile in which panels of the old profile's accounts
  close and other panels re-resolve their settings. That predates D79
  and saves no per-profile layout.
- **Profile names** are file names under `<config>/profiles/<name>/`,
  matching `^[a-z0-9][a-z0-9_-]{0,31}$`
  (`crates/kyubi-settings/src/schema.rs`, read 2026-12-18): unique by
  construction, lower case, no spaces.
- **Built today** (read in the source on 2026-12-18): one window, always
  on profile `default`; every enabled account of the registry starts at
  launch under one startup schedule (D11, D73), whatever its profile; no
  `profile::Switch`; per-window layouts in `session/windows.enc`, sealed
  (D32).
- **Notifications** are per account, decided by the core
  (`decide_notification`), posted through GPUI (D62), with one
  notification per event across a profile's accounts (`ProfileIds`).
- **D118** (accepted, 2026-12-20): `session/windows.enc` keeps one saved
  window per profile, so option C below is decided.
- **D11** (proposed): accounts start after independent random delays,
  receipts and typing go only from the focused panel's account, and no
  action fans out to several accounts in one instant. Its delays are
  computed by `kyubi-core::timing` (verification.md §11, TM-1 to TM-10,
  verified 2026-12-05).
- The theme's palette is `hashed_colors` since 2026-12-18 (D106,
  formerly `user_colors`), and the core's `user_colour` choice colours
  people, rooms and spaces from it; the switcher is to take a profile's
  colour from it the same way.

## Profiles as the boundary between accounts

### The model

| Term | Meaning |
|---|---|
| **Inactive profile** | None of its accounts has a client, a sync or a store open. Nothing of it reaches the network. It is listed in the switcher by its name, label and colour only |
| **Active profile** | Its accounts were started by an activation and run until the profile is unloaded or the app quits: sync, notifications, timers. Several profiles may be active at once (D37) |
| **Shown profile** | The profile of a window (D79). Only an active profile is shown |
| **Activation** | The user switches to an inactive profile, or launch starts the last activated one. Its enabled accounts start through the startup schedule (D73) |
| **Unload** | The user disconnects an active profile: its accounts stop, their clients and stores close, its windows switch to another active profile or close |

Within one profile, kyubi no longer promises that accounts cannot be
linked by timing. Between profiles it does, as far as timing goes: no
action, setting, schedule or store reaches the accounts of two profiles,
and the moments that change several profiles at once are spread apart by
the core.

What a profile cannot separate, and the plan says so where the user sets
profiles up:

- **The address.** Two profiles whose accounts reach their homeservers
  from the same address (both `direct`, or the same proxy) are linked by
  it, at any timing. Profiles separate timing; network policies separate
  addresses ([per-account-vpn-proxies.md](per-account-vpn-proxies.md),
  D6, D20).
- **One operator.** A homeserver that holds accounts of two profiles can
  link them by content, membership and address, as today
  ([accounts-and-crypto.md](../accounts-and-crypto.md#timing-linkage-d11)).
- **One person's attention.** The user reads and writes in one profile
  at a time, so two active profiles' activity interleaves and never
  overlaps. Private receipts and the default of no typing notices and no
  presence keep that signal to the user's own homeservers, but those are
  the observers D11 is about, so this is a limit, not a defence; the
  daily rhythm stays out of scope
  ([privacy-and-security.md](../privacy-and-security.md)).
- **Being online together.** Two profiles active for the same hours are
  online for the same hours. An observer that sees both over many days
  can weigh that. Unloading the profile not in use is the remedy, and
  the reason the unload exists.

### Where profiles can still meet in time

| Moment | What a colluding pair of homeservers can line up | Proposed handling |
|---|---|---|
| **Launch** | Only the last activated profile starts, so nothing across profiles | Within the profile, the startup schedule's delays only when the profile's delays are on (Q413) |
| **Activating profile B while A runs** | B's connections begin at the user's click, seconds after A's last receipt | No added delay: the user's click already falls at a time of the user's choosing, which a random delay would barely blur (the owner's point, 2026-12-21). B's accounts start at once, or each after its own delay when B's delays are on |
| **Switching between two active profiles** | Nothing: a switch sends nothing (no receipt, typing or presence) | As in [Consequences](#consequences) |
| **Unloading A** | A's accounts stop together, which links A's accounts to each other only | Each account stops after its own delay when A's delays are on (the owner's note of 2026-12-21); at once otherwise |
| **Unloading A, then activating B** | A stops and B starts seconds apart, each time the user swaps one for the other | Two manual actions, so the user's own pace separates them. Repeated swaps still accumulate evidence; the switcher's help says so |
| **Quit** | Every active profile stops in the same instant, at every quit | The windows close at once; the process unloads the profiles one at a time in the background, with gaps from the core's schedule, within a bounded total, and then exits (Q414). An OS shutdown or a killed process stops all at once, and nothing can prevent that |
| **Resume from sleep, network change** (D111) | Every active profile reconnects together | One independent delay per profile within the startup bounds, then each account's own wake delay (SY-1 to SY-10) |
| **Tor helper restart** | Every `tor` account of every active profile waits on one helper | `gate_open_delay` per account, as today; its bounds must not be turned off by a profile's choice to drop its own delays (see below) |
| **Cross-verifying two own accounts** | The two accounts query each other | Only within one profile: `security.encryption.cross_verify` refuses a pair across profiles |
| **Settings sync, key pool, broadcast** | Uploads, decryptions or sends for several accounts | Each stays within one profile: the key pool already does (D46), a broadcast reaches the window's profile only (D132), and settings-sync uploads are scheduled per profile |
| **Moving an account to another profile** | The account's past is already linked to its old profile's accounts | A registry edit, as D37 says; the dialog says that the move does not undo what was seen before |

### Delays within a profile, and delays between profiles

D11's delays become two kinds:

- **Between profiles, where no person acts.** Activation and unload are
  the user's own actions at the user's own times, so they need no delay
  of their own. What does is an event that moves every active profile in
  one instant without the user: the per-profile delay after a resume or
  network change, the gaps between profiles at quit, and
  `gate_open_delay` after a Tor helper restart. These are the D134
  guarantee. They take their bounds from
  `privacy.timing.startup_delay_max_secs` at application scope (default
  30), which no profile can lower.
- **Within a profile, by choice.** The per-account startup delays, the
  per-account stops at unload, and the gaps of an explicit multi-account
  action (`fan_out_schedule`). A profile-scope switch
  `privacy.timing.within_profile` turns them on; the recommended default
  is off (Q413), so a profile's accounts come up together, quickly.

Receipts and typing from the focused panel's account only are not a
delay and stay as D11 has them, in every profile. Timers that already
carry a random per-account phase (dehydrated-device rotation,
server-facts refresh) keep it; they cost nothing.

## Prior art

Read 2026-12-18. *Secondary* marks a third party's page, *inference* a
reading of code or docs.

| Product | Switching | Hidden profiles or accounts | Per-profile state | How the current one is marked |
|---|---|---|---|---|
| VS Code profiles ([docs](https://code.visualstudio.com/docs/configure/profiles)) | "Switch Profile" changes the window in place; "New Window with Profile" opens another | other windows keep theirs | settings, keys, extensions, snippets, **UI layout**; parts may come from Default | name in the title bar; without a chosen icon, a badge with **the first two letters of the name** |
| Firefox profile management ([support](https://support.mozilla.org/en-US/kb/profile-management), rollout from 2025-10-14) | a profile opens in its own window | separate instances keep running (inference) | everything | a chosen theme tints the profile's windows; an avatar on the taskbar icon |
| Chrome ([help](https://support.google.com/chrome/answer/2364824)) | its own window per profile (secondary) | separate windows | bookmarks, history, settings | chosen name, photo and colour scheme |
| Edge profiles and Workspaces ([help](https://support.microsoft.com/en-us/edge/getting-started-with-microsoft-edge-workspaces)) | a new window each; workspaces "in the same window" announced as coming | | tabs and favourites per workspace | a chosen colour, drawn as **an outline around the window** since Edge 125 |
| Thunderbird | another profile in another window; one profile holds many accounts in one window | | | |
| Slack ([help](https://slack.com/help/articles/1500002200741)) | the workspace switcher replaces the window's contents | other workspaces show unread as a badge on their icon | notification preferences per workspace | workspace icon |
| Discord ([FAQ](https://support.discord.com/hc/en-us/articles/4412732047127)) | swaps the window to another account, up to 5 | reportedly not loaded and not notifying (secondary) | drafts lost on switching | avatar |
| Telegram Desktop ([changelog](https://raw.githubusercontent.com/telegramdesktop/tdesktop/dev/changelog.txt)) | in place since 2.2 (2020); since 4.6 (2023) an account can open in its own window | **all accounts notify by default**; a setting limits notifications to the active account; the menu shows other accounts' unread | per account | name and avatar; 3 accounts, 6 with Premium (`kMaxAccounts`, `kPremiumMaxAccounts` in `main_domain.h`) |
| Element X ([Android PR 5285](https://github.com/element-hq/element-x-android/pull/5285), [iOS PR 6549](https://github.com/element-hq/element-x-ios/pull/6549)) | in place, from settings or a swipe on the avatar | every account gets push; a tap opens the right account and room | per account | avatar; the notification names the account only when several share the room |
| Fractal | one session shown at a time in one window | every session syncs and notifies (inference from its rustdoc) | per session | avatar |
| Element Desktop, Nheko | `--profile` / `-p`: a separate instance per profile | separate processes | whole instance | |
| Ferdium ([config](https://github.com/ferdium/ferdium-app/blob/v7.2.3/src/config.ts)) | workspaces filter the services shown | idle services hibernate (default after 300 s, off per service by default) and wake on a timer | per service | icons with unread counts |
| Arc | Spaces switch in place in one window (`ctrl`-digit, swipe) | one browser | tabs, theme, icon; a profile may back several Spaces | a chosen colour per Space |

Two models recur: **a window per profile** (browsers, Thunderbird,
Element Desktop, Nheko) and **switching in place** (Slack, Discord,
Telegram, Element X, Fractal, Arc, VS Code's default). VS Code offers
both, and keeps the layout per profile, which is the owner's request.
Whether hidden ones notify splits: Telegram and Element X notify for
every account (Telegram can narrow it), Discord reportedly does not run
hidden accounts at all, and Ferdium unloads idle ones to save memory.

**Colours from names.** Every browser lets the user choose; none derives
a colour from the name. VS Code derives a two-letter badge.
[XEP-0392](https://xmpp.org/extensions/xep-0392.html) (Stable, 1.0.1,
2025-10-03) derives a hue from SHA-1 of the name, with HSLuv lightness
adapted to the background, and says implementations "SHOULD allow the
user to turn off any colorization", should allow a user-chosen colour
instead, and "MUST NOT rely on colors being unique". Element hashes an
ID onto six colour classes (compound-web `useIdColorHash.ts`, AGPL or
commercial, so not copied). Kyubi already chooses a sender's colour in
the core from the theme's palette (`kyubi_core::theme::user_colour`).

## Options

### A. What switching does

| Option | What happens | Fits D37/D79? | Cost |
|---|---|---|---|
| **A1. Switch in place** | The window saves its workspace as the old profile's layout (D118), then loads the new profile's saved workspace whole (or a fresh one with the start panel). The OS window stays | Yes: the workspace is replaced, not edited; no panel moves between windows. It supersedes configuration.md's `profile::Switch` (panels closing one by one) | One window can show different profiles over time, so the window's title, its screen-capture exclusion (D42; the built-in `private` profile turns it on) and its colour change with it |
| **A2. Open or focus the profile's window** | Choosing a profile focuses its window, or opens one with its saved layout; this window is unchanged | Yes, trivially | Window juggling; one window per profile is the common case anyway |
| **A3. Both** | `enter` switches in place, `secondary-enter` opens a window (VS Code's two commands) | Yes | Two behaviours to explain |

In every option, choosing an inactive profile activates it first.

### B. Which profiles run

Superseded on 2026-12-21 by the owner's model above. The options of
2026-12-18 were: B1, every profile always runs (what is built); B2, a
profile runs only while a window shows it; B3, a per-profile
`profile.when_hidden` of `run`, `quiet` or `stop`. The owner's model is
none of them: a profile runs from its activation until the user unloads
it, whether a window shows it or not, and only the last activated one
starts at launch. `profile.when_hidden` keeps `run` and `quiet` (runs,
no notifications, unread on the switcher only); `stop` becomes the
unload action (Q357).

### C. Layout per profile

Decided by D118 (2026-12-20): one saved window per profile. An off
switch (`window.profile_layouts`) is not part of D118 and is left out
unless the owner asks for it.

### D. Colour

- **D1. Hashed from the name** through the core's palette choice, as
  sender names are; contrast checked against the theme like the other
  palette colours.
- **D2. Hashed, with an override**: a profile-scope setting
  `profile.colour` (a palette index or a colour), as XEP-0392 asks for.
- **D3. Chosen at creation**, as browsers do.
- Where it shows: the switcher's background only, or also the window's
  edge or title bar (Edge's outline), so two windows of two profiles are
  told apart at a glance.

## Recommendation

- **The owner's model**, as [D134](../architecture.md#decision-records):
  profiles are the boundary, only the last activated profile starts at
  launch, an activated profile runs until unloaded, delays between
  profiles only where an event moves them all without the user (quit,
  resume, network change), and within a profile by choice (default off).
- **A3**, with `enter` switching in place (the owner's switcher sits in
  a window's title bar, which reads as "this window's profile") and a
  second key for a new window. Switching replaces the workspace whole;
  `profile::Switch { name }` is redefined that way and
  configuration.md's close-one-by-one text is superseded when the owner
  accepts it. If the target profile is already shown by another window,
  `enter` focuses that window rather than showing one profile in two
  places, which keeps "where is profile X" one answer. Closing a
  profile's last window does not unload it.
- **Background profiles notify**, each notification naming its profile,
  and a click on one switches the focused window to that profile (Q357);
  `profile.when_hidden = quiet` silences a profile while no window shows
  it.
- **D2**, the switcher's background plus a thin edge in the window's
  frame in the same colour, so a screenshot or a glance tells profiles
  apart. The default palette has more colours than most users have
  profiles, and the override settles the collisions XEP-0392 warns of.
- **Names** stay the file-name keys; a profile may carry a display label
  (`general.profile.label`, any text) shown in the switcher, so the
  key's restrictions do not limit what the user reads (Q356).
- **Launch** takes, in order: `kyubi --profile <name>`, then
  `general.start.profile` (`last` by default; a profile's name; or
  `ask`, which shows the picker before anything connects), then
  `default` (Q412). The last activated profile's name is kept sealed in
  `session/windows.enc` (D32), since a profile's name can say what it is
  for.
- **A shared address is pointed out, not refused**: activating a profile
  while another active profile has an account on the same route (both
  `direct`, or one proxy) shows a one-line warning naming the two
  profiles, with a "don't warn for this pair" choice (Q415).

### Actions and keys (D25)

| Action | Key (`kyubi` preset, proposed) | Notes |
|---|---|---|
| `profile::OpenSwitcher` | `space w p`, and a click on the switcher | a picker over profile labels with each profile's colour, unread count (active profiles only) and state: inactive, active, shown |
| `profile::Switch { name }` | `enter` in the picker | in place, or focuses the window that shows it; activates an inactive profile first |
| `profile::OpenWindow { name }` | `secondary-enter` in the picker | a new window on that profile; activates it first |
| `profile::Unload { name }` | `secondary-backspace` in the picker, and a button on an active profile's row | the owner's "disconnect and unload"; asks first when a send or upload is in flight; a window showing it switches to the most recently shown other active profile, or shows the picker when none is active |
| `profile::Next` / `profile::Previous` | none by default | over active profiles; for users who bind them |
| `profile::Create`, `profile::Rename`, `profile::Delete` | palette | delete asks what becomes of each account ([D244](../architecture.md#decision-records), which replaced refusing while there are any) |

The picker's snapshot lists profile keys, labels, colour indices and
states, never an account's user ID. The switcher has role button, a
label "Profile: work", and an `accessibility_id`
`kyubi.titlebar.profile`; the unload button `kyubi.switcher.unload`.

## Consequences

- A switch in place changes the window's screen-capture affinity when
  the two profiles' `privacy.screen_capture.exclude` differ (D42), and
  must do so before the new profile's first frame is drawn.
- Nothing about a switch is sent anywhere: no receipt, no typing, no
  presence change (D11). Focus lands on the restored workspace's focused
  panel without sending a receipt until the user acts.
- An inactive profile shows no unread count: nothing of it is open, and
  a count from the last session would be stale.
- The key pool (D46) works within one profile and only while it is
  active.
- D37's "several profiles may run at once" and D79 stand. D134 replaces
  D73's "every enabled account starts at launch" with "every enabled
  account of the launch profile", and supersedes configuration.md's
  `profile::Switch` paragraph and its `window.default_profile`, which
  `general.start.profile` replaces.
- D132 (accepted, landed 2026-12-21 as an exception to D11) no longer
  needs that exception under D134: a broadcast stays within the window's
  profile, and within a profile D134 promises nothing about timing. Its
  warning on sending through several accounts says that accounts which
  must stay apart belong in separate profiles.
- What is built today starts every enabled account of the registry at
  launch, whatever its profile. Until the switcher lands, D134's launch
  rule is met only by keeping every account in `default`.

## Open questions

- [Q347](../open-questions.md#for-the-user) (existing): switching in
  place or another window; where the colour shows. Its second bullet,
  whether hidden profiles run, is the owner's model of 2026-12-21.
- [Q356](../open-questions.md#for-the-user). Profile names and labels.
- [Q357](../open-questions.md#for-the-user). A background profile's
  notifications, and what a click on one does.
- [Q412](../open-questions.md#for-the-user). Which profile launch
  starts: always the last activated, or also a fixed one or a picker.
- [Q413](../open-questions.md#for-the-user). Whether delays within a
  profile are on or off by default.
- [Q414](../open-questions.md#for-the-user). How quitting stops several
  active profiles.
- [Q415](../open-questions.md#for-the-user). Whether two active profiles
  that share an address are warned of, refused, or left alone.
- [Q416](../open-questions.md#for-the-user). What "most recently
  activated" means when the user moves between active profiles.

## Work

1. The owner's review of D134, and its records. Done 2026-12-22.
2. The core: profile states and their transitions (activate, switch,
   unload, quit), the profile-level delays and the quit order through
   `kyubi-core::timing`, the launch profile, the window-to-profile rule,
   and the rule that no multi-account schedule spans two profiles.
   Through the specifier, auditor and prover (D89).
3. The account manager: start and stop per profile, closing clients and
   stores on unload; the restore at launch limited to one profile.
4. The switcher in the title bar, the picker, its actions, keys, palette
   entries, snapshot and accessibility IDs.
5. `profile.when_hidden` and the notification and unread rules.
6. The colour, through the shared hashed palette (its own TODO item),
   with `profile.colour` and the window edge.
7. The shared-address warning.

## Sources

All read 2026-12-18.

- VS Code profiles:
  <https://code.visualstudio.com/docs/configure/profiles>.
- Firefox: <https://support.mozilla.org/en-US/kb/profile-management>,
  <https://www.firefox.com/en-US/blog/profile-management/> (2025-10-07),
  <https://support.mozilla.org/en-US/kb/profile-manager-create-remove-switch-firefox-profiles>.
- Chrome: <https://support.google.com/chrome/answer/2364824>; the
  window-per-profile detail from a secondary source (PCWorld).
- Edge:
  <https://support.microsoft.com/en-us/edge/getting-started-with-microsoft-edge-workspaces>,
  <https://learn.microsoft.com/en-us/deployedge/microsoft-edge-relnote-stable-channel>.
- Slack: <https://slack.com/help/articles/1500002200741>,
  <https://slack.com/help/articles/360025446073>.
- Discord:
  <https://support.discord.com/hc/en-us/articles/4412732047127>;
  inactive accounts not notifying from secondary sources only.
- Telegram Desktop: changelog
  <https://raw.githubusercontent.com/telegramdesktop/tdesktop/dev/changelog.txt>;
  `Telegram/SourceFiles/main/main_domain.h`; issues
  [26938](https://github.com/telegramdesktop/tdesktop/issues/26938) and
  [29917](https://github.com/telegramdesktop/tdesktop/issues/29917).
- Element X:
  [Android PR 5285](https://github.com/element-hq/element-x-android/pull/5285),
  [iOS PR 6549](https://github.com/element-hq/element-x-ios/pull/6549).
- Fractal: <https://gitlab.gnome.org/World/fractal> and its rustdoc for
  `Session` (inference about syncing).
- Nheko: <https://github.com/Nheko-Reborn/nheko> README.
- Ferdium:
  <https://github.com/ferdium/ferdium-app/blob/v7.2.3/src/config.ts>.
- Arc: release notes at <https://resources.arc.net>; help pages could
  not be fetched (secondary source only).
- XEP-0392: <https://xmpp.org/extensions/xep-0392.html>.
- Element's ID colour: compound-web
  `src/components/Avatar/useIdColorHash.ts`.
