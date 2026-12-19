# Plan: the profile switcher

Status: **proposed** (researched 2026-12-18). No code depends on this
plan. It lays out the options for
[Q347](../open-questions.md#for-the-user) with a recommendation and does
not answer it: the owner decides, and the answer becomes a D-record.
Tracked by the TODO item "A profile switcher in the title bar" and in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans). Its own
open questions are Q356 and Q357.

Terminology follows the [glossary](../architecture.md#glossary):
**profile**, **window**, **workspace**, **panel**, **account**.

## Problem

The owner asked on 2026-12-18 for a switcher in the title bar, between
the app's name and the palette: it shows the window's profile on a
background colour drawn from its name, switches to another profile,
keeps profile names unique and saves each profile's layout, perhaps with
a switch to turn that off.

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
- The theme's palette is `hashed_colors` since 2026-12-18 (D106,
  formerly `user_colors`), and the core's `user_colour` choice colours
  people, rooms and spaces from it; the switcher is to take a profile's
  colour from it the same way.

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
| **A1. Switch in place** | The window saves its workspace as the old profile's layout, then loads the new profile's saved workspace whole (or a fresh one with the start panel). The OS window stays | Yes: the workspace is replaced, not edited; no panel moves between windows. It supersedes configuration.md's `profile::Switch` (panels closing one by one) | One window can show different profiles over time, so the window's title, its screen-capture exclusion (D42; the built-in `private` profile turns it on) and its colour change with it |
| **A2. Open or focus the profile's window** | Choosing a profile focuses its window, or opens one with its saved layout; this window is unchanged | Yes, trivially | Window juggling; one window per profile is the common case anyway |
| **A3. Both** | `enter` switches in place, `secondary-enter` opens a window (VS Code's two commands) | Yes | Two behaviours to explain |

### B. Whether hidden profiles keep running

| Option | For | Against |
|---|---|---|
| **B1. Keep running**: sync, notify, unread on the switcher | Nothing is missed; no burst of starts when switching; what is built today | Memory and traffic for every profile; notifications from a profile the user is not looking at |
| **B2. Stop when no window shows them** | Saves resources; a hidden profile cannot interrupt | Missed notifications; showing the profile starts every account at once, which links them by timing (D11) unless each waits its startup-schedule delay, so a switch shows stale rooms for a while |
| **B3. A profile-scope setting** (`profile.when_hidden`: `run`, `quiet`, `stop`) | Each profile as the user wants it: a work profile quiet after hours, a throwaway one stopped | One more setting; `quiet` (run, no notifications, badge only) is Telegram's "active account only" |

Under B2 and B3's `stop`, starting a hidden profile's accounts goes
through the core's startup schedule like a launch (D73), never all at
once, and stopping them must not happen at one instant for all either: a
stop is visible to the homeservers as sync requests ending, which is a
timing signal shared across the profile's accounts.

### C. Layout per profile and its off-switch

- **C1. Saved per profile**, keyed by profile name, sealed like
  `session/windows.enc` (D32); a window restores its profile's last
  layout. Off-switch: an application setting `window.profile_layouts`
  (default on); when off, switching loads the start panel and nothing is
  saved.
- **C2. Saved per window only** (today): switching keeps nothing.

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

- **A3**, with `enter` switching in place (the owner's switcher sits in
  a window's title bar, which reads as "this window's profile") and a
  second key for a new window. Switching replaces the workspace whole;
  `profile::Switch { name }` is redefined that way and
  configuration.md's close-one-by-one text is superseded when the owner
  accepts it. If the target profile is already shown by another window,
  `enter` focuses that window rather than showing one profile in two
  places, which keeps "where is profile X" one answer.
- **B3**, default `run`: what is built, and the only choice that misses
  nothing. `quiet` and `stop` exist for the owner's "should hidden
  profiles keep syncing". Notifications from a hidden profile name it
  ("work"), and opening one switches to or opens its window (Q357).
- **C1**, on by default, with `window.profile_layouts` as the
  off-switch.
- **D2**, the switcher's background plus a thin edge in the window's
  frame in the same colour, so a screenshot or a glance tells profiles
  apart. The default palette has more colours than most users have
  profiles, and the override settles the collisions XEP-0392 warns of.
- **Names** stay the file-name keys; a profile may carry a display label
  (`profile.label`, any text) shown in the switcher, so the key's
  restrictions do not limit what the user reads (Q356).

### Actions and keys (D25)

| Action | Key (`kyubi` preset, proposed) | Notes |
|---|---|---|
| `profile::OpenSwitcher` | `space w p`, and a click on the switcher | a picker over profile labels with each profile's colour, unread count and running state |
| `profile::Switch { name }` | `enter` in the picker | in place, or focuses the window that shows it |
| `profile::OpenWindow { name }` | `secondary-enter` in the picker | a new window on that profile |
| `profile::Next` / `profile::Previous` | none by default | for users who bind them |
| `profile::Create`, `profile::Rename`, `profile::Delete` | palette | delete refuses while accounts belong to it, naming how to move them |

The picker's snapshot lists profile keys, labels, colour indices and
running state, never an account's user ID. The switcher has role button,
a label "Profile: work", and an `accessibility_id`
`kyubi.titlebar.profile`.

## Consequences

- A switch in place changes the window's screen-capture affinity when
  the two profiles' `privacy.screen_capture.exclude` differ (D42), and
  must do so before the new profile's first frame is drawn.
- Nothing about a switch is sent anywhere: no receipt, no typing, no
  presence change (D11). Focus lands on the restored workspace's focused
  panel without sending a receipt until the user acts.
- The key pool (D46) works within one profile; hiding a profile under
  `stop` takes its accounts out of the pool until shown again.
- D37's "several profiles may run at once" stands; D79 stands. A
  D-record for the switcher would supersede configuration.md's
  `profile::Switch` paragraph.

## Open questions

- [Q347](../open-questions.md#for-the-user) (existing): switching in
  place or another window; hidden profiles running; where the colour
  shows. This plan's options are A, B and D.
- **Q356.** Profile names: keep the file-name key as the only name, or
  add a display label; and whether rename and delete belong in the
  switcher.
- **Q357.** A hidden profile's notifications and unread: shown as posted
  today, narrowed by `profile.when_hidden`, and what a click on one does
  (switch this window, or open the profile's own).

## Work

1. The answer to Q347, Q356 and Q357 as a D-record, superseding
   configuration.md's `profile::Switch` paragraph.
2. The core: the workspace replaced on a switch, the window-to-profile
   rule (focus the window that already shows a profile), and the
   hidden-profile start and stop through the startup schedule.
3. Per-profile layouts, sealed, with `window.profile_layouts`.
4. The switcher in the title bar, the picker, its actions, keys, palette
   entries, snapshot and accessibility IDs.
5. `profile.when_hidden` and the notification and unread rules.
6. The colour, through the shared hashed palette (its own TODO item),
   with `profile.colour` and the window edge.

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
