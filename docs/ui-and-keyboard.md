# UI and keyboard

This document designs kyubi's interface: the tiling workspace, the views
that fill it, how the mouse and the keyboard each drive all of it, the
timeline and composer, themes, and accessibility. It covers requirements
R2 and R3 from
[architecture.md](architecture.md#requirements).

Status: **built in part**, checked 2026-12-18. The workspace's regions,
docks, splits, tab groups, previews and drops, the navigator, the
command palette, which-key, the default keymap, themes and the
accessibility pass exist ([milestones.md](milestones.md) gives when,
with evidence), and what is left is in [TODO.md](../TODO.md). Every
element below is marked as one of:

- **Decided (Dn)**: backed by a decision record in
  [architecture.md](architecture.md#decision-records).
- **Proposed**: the recommendation, open to revision before code depends
  on it.
- **Open (Qn)**: waiting on a question in
  [open-questions.md](open-questions.md).

GPUI facts were read in the `gpui-pre` 0.3.14 crate (a snapshot of
`zed@f126950`), the version D2 pins, unless a line says otherwise.
gpui-component facts were read in the `gpui-component` 0.11.0 and
`gpui-base` 0.11.0 crates. Background is in
[research/gpui.md](research/gpui.md) and
[research/prior-art.md](research/prior-art.md).

## Contents

- [Requirements covered](#requirements-covered)
- [For newcomers and power users alike](#for-newcomers-and-power-users-alike)
  - [Names of own accounts](#names-of-own-accounts)
- [What kyubi-core decides](#what-kyubi-core-decides)
- [The workspace model](#the-workspace-model)
- [The layout tree](#the-layout-tree)
- [Views](#views)
- [The keyboard model](#the-keyboard-model)
- [Default keymap](#default-keymap)
- [Keyboard tools: which-key, palette, switcher, hints](#keyboard-tools-which-key-palette-switcher-hints)
- [Mouse gestures and their keyboard equivalents](#mouse-gestures-and-their-keyboard-equivalents)
- [Quiet](#quiet)
- [Focus rules](#focus-rules)
- [Keymap files, feature bindings and conflicts](#keymap-files-feature-bindings-and-conflicts)
- [The timeline](#the-timeline)
- [The composer](#the-composer)
- [The status bar](#the-status-bar)
- [Themes and appearance](#themes-and-appearance)
- [Accessibility](#accessibility)
- [Testing](#testing)
- [Open items](#open-items)
- [Sources](#sources)

## Requirements covered

| # | Requirement | Where it is met |
|---|---|---|
| R2 | GPUI layout of tiling panels | [The workspace model](#the-workspace-model), [The layout tree](#the-layout-tree) |
| R2 | Optimized for the keyboard | [The keyboard model](#the-keyboard-model), [Default keymap](#default-keymap), [Keyboard tools](#keyboard-tools-which-key-palette-switcher-hints) |
| R2 | Mouse fully optional | [Mouse gestures and their keyboard equivalents](#mouse-gestures-and-their-keyboard-equivalents), the click rule below |
| R2 | Familiar to someone who uses only the mouse (clarified 2026-12-22, D200) | [For newcomers and power users alike](#for-newcomers-and-power-users-alike) |
| R3 | Light and dark themes, following the system by default | [Themes and appearance](#themes-and-appearance) |

R2 is held to one testable rule (**proposed**): every mouse handler in
`kyubi-ui` dispatches a registered GPUI action instead of running a
closure. Every action has a key where it acts, or an entry in the
command palette, or an entry there that does the same (D165), so
anything the mouse can do, the keyboard can do. The same rule serves
D19's "actions are the interface" rule, which D25 (accepted) keeps:
every behaviour in kyubi is reachable through a named action, so the
automation endpoint (which `kyubi-ctl actions` lists and `kyubi-ctl do`
dispatches), the palette, the keymap and the mouse all draw on the same
set. A unit test walks the action registry and fails on any kyubi action
that has no documentation (`App::action_documentation`), cannot be built
from its name and JSON arguments, or is neither bound in the default
keymap nor listed in the palette
([testing-and-automation.md](testing-and-automation.md#4-gpui-view-tests),
the action-registry drift test).

That rule covers the keyboard's side of R2. The mouse's side is the next
section's ([D200](architecture.md#decision-records)).

## For newcomers and power users alike

**Decided** ([D200](architecture.md#decision-records)); what is not
built says so. One interface serves two people, and neither gets it as
an afterthought.

**The newcomer** has used Discord or Element and has never split a
window. They see a list of rooms, one conversation and its members. They
click, scroll, right-click and type, and meet no mode and no key they
must learn. What they click opens in the one place there is, the
[preview](#preview-panels), and a group of one panel in the centre draws
no tab bar: a room has its header, and so has a view alone (D205). A
room they write in is kept (D99), so the first tab bar appears when they
then open another.

**The power user** never touches the mouse. Focus decides what the bare
keys do ([the keyboard model](#the-keyboard-model)), chords and the
palette reach the rest from the composer too, and the keys are the ones
that vim, tmux and VS Code users have in their hands, except where
another is easier to reach. They split the window to watch several
rooms, link panels, act on many things at once and script the app.

The first becomes the second a step at a time. A tooltip and a menu name
the key of what was just clicked, the palette teaches the rest, and a
drag to an edge makes the first split. No setting has to be found first.

What a change to the interface is asked, before it is done:

- **With the mouse alone:** is it where someone coming from another chat
  app looks for it? A thing done to a message, a room or a person is on
  its right-click menu, and a frequent one is a button too, on hover or
  always. Does typing after a click on a room write a message?
- **With the keyboard alone:** is it one chord, or one key where it
  acts, or an entry of the palette found by plain words?
- **At rest:** does a window with one room open look the same as before?
  What only a power user wants does not show until it is used.
- **In words:** does it say what it does without kyubi's own terms? The
  [glossary](architecture.md#glossary) is for the documents.
- **People:** is an account of the user's named as anybody else is?
  [Names of own accounts](#names-of-own-accounts) says where "you" is
  right.

| What someone with a mouse expects | State on 2026-12-23 |
|---|---|
| A click shows a room in the same place as the last | built; a room that was written in stays as a tab, by decision (D99), unless `interface.tabs.keep_previews` says that only asking makes one (D960), beside a room too (D961) |
| Typing after a click on a room writes in its composer | built (D205) |
| Settings and accounts open in that same place | built (D205): each is a preview, and a view alone in the centre has a header, not a tab bar. After a room that was written in, it is a second tab, as another room is |
| A right click opens a menu of what can be done | built (D161, [the table of gestures](#mouse-gestures-and-their-keyboard-equivalents)) |
| Pointing at a message shows its buttons | built (D206, [Buttons on pointing](#buttons-on-pointing-and-scroll-bars)) |
| A scroll bar on the timeline, the rooms and the members | built (D206), on every list that scrolls but the pinned messages, the menus and the pickers |
| Dragging over a message's text selects it | built (D207, [Selecting text](#selecting-text)) |
| A copy keeps its formatting, and a paste becomes Markdown | built (D1330, D1331, [Selecting text](#selecting-text), [Pasting](#pasting-into-the-composer)) |
| The mouse's back and forward buttons | built (D205) |
| A click on a thread in the list opens it, and a thread has buttons | built (D260) |
| A question is answered with a button | built (D261) |
| A room's pinned messages have a button, and a click goes to one | built (D262) |
| A click on a room of a space opens it, or asks to join it | built (D263) |
| Several messages of one person stand under one name | built (D264) |
| A button leads back to the newest message | built (D265) |
| An address in a message is a link, however it was typed, and so is a `#room:server` or `@user:server` | built (D266, D269) |
| A narrow panel still shows the room's name and how to close it | built 2026-12-23 (`workspace/header_fit.rs`): "More" has the buttons there is no room for |
| The source panel copies with a button | built (D268) |
| Dividers and docks' edges drag | built (D161) |
| A tab closes with its X or a middle click, and moves by dragging | built (D100, D102) |
| The accounts and the spaces are put in order by dragging, and a space is pinned or unpinned from its menu | built 2026-12-25 (D940, D941, [Arranging the rails](#arranging-the-rails)) |
| The empty window says what to click | built for the start panel (D205) |
| Several things are ticked by clicking their boxes, and a bar says what can be done with them | built 2026-12-26 for the members and a room's messages (D1010, D1011); the navigator's rooms are open |
| A filter is emptied by a button in its field, and by one where nothing matches | built 2026-12-23: the rooms, the members, the log, the settings and a new tab; the message search has the one in its field |
| Verification opens in the one place too, and a click elsewhere does not end it | built 2026-12-23 (D811) |
| One place has what is of no room: search everywhere, zoom, do not disturb, layouts, quit | built 2026-12-23: the menu of the mark in the window bar (D810) |
| A pointer thrown at the edge of a maximized window hits what stands there | built 2026-12-25: [Thrown to the edge](#thrown-to-the-edge) (D812) |

[TODO.md](../TODO.md) has the items, done: "One place that a click opens
into" and "What the mouse cannot do yet", under *Workspace*.

### Names of own accounts

Wherever people are listed or named, an account of the user's is there
by its display name, with its avatar, its colour and its place in the
order, as others in the room see it
([D1230](architecture.md#decision-records)). It is never "You", "Me" or
"Kai (you)". With several accounts in one window "You" doesn't say
which.

| Instead of | Write |
|---|---|
| "You, Mika and Ren reacted" | "Kai, Mika and Ren reacted" |
| "You: see you there" under a room's name | "Kai: see you there" |
| "Mika deleted your message" in the room's timeline | "Mika deleted this message", under the sender's name |

A text that speaks to the user says "you", since it names nobody: "You
can't send messages here", "Mika invited you", "Take back your vote".
`just own-name-check`, part of `just lint`, finds the usual forms of the
first kind in the code and the mockups.

## What kyubi-core decides

**Decided (D15):** code that decides goes in `kyubi-core`. `kyubi-ui`
reads its inputs from GPUI, converts them to plain data, calls the core
and carries out the answer. The placements below apply D15 to this
document and are **proposed**. The properties to prove belong in
[verification.md](verification.md).

| Decision | Inputs the shell converts | Designed in |
|---|---|---|
| Every workspace edit in every region; the directional focus target; reading order of tab groups (`ctrl-w w`, `workspace::FocusGroup`); dock sizes and what yields when the window is too narrow; how each tab group is drawn (hidden, a strip, in full); the link graph and its repair; where an open lands (target, open-existing, preview, thread place); pruning, shape-only saving, weight normalization and per-region fallback when a layout is loaded; the closed-panel list, the jump list and layout undo | the regions' layout trees, the focus history `mru`, the link graph, each panel's interned context key, role and account facts, the window's size in whole text units | [The workspace model](#the-workspace-model), [The layout tree](#the-layout-tree), [Navigation keys](#navigation-panels) |
| Which-key entries: which pending bindings are shown, grouped by next keystroke, with which label; when the overlay appears | the pending keystrokes, the bindings GPUI returns for them, the key-group registry, the elapsed time | [Which-key overlay](#which-key-overlay) |
| Palette ranking | candidate titles and action names, the query, the run history | [Command palette](#command-palette) |
| Hint labels: assignment in reading order, narrowing, completion and cancel | target IDs with integer bounds, the alphabet, the typed letters | [Hint mode](#hint-mode) |
| Conflict findings and their severities | the matcher's results for each context stack, each binding's source layer | [Conflict detection](#conflict-detection) |
| Timeline selection and diffs: the `ListState` splice for each `VectorDiff`, selection moves over the rows the core's `selectable` takes (KS-35: messages, undecryptable rows, the rows a feature module's renderer or the generic fallback draws and, since D1030, changes of the room, so virtual items and hidden rows are skipped), re-resolving the selected stable ID, the back-pagination trigger | row IDs and kinds, the visible range, whether a request is in flight | [The timeline](#the-timeline) |
| Rich-text sanitizing: the allowlist, the limits, colour checks and contrast adjustment | the node tree an HTML parser library produces | [Rich text](#rich-text-formatted_body-to-kyubis-span-model) |
| Mention ranges in the draft under edits; the order in which `escape` unwinds composer state | the draft's edits and ranges; the composer's state | [The composer](#the-composer) |
| What `enter` does in the composer: accept the selected completion while a completion menu is open (`completing`), otherwise send; `secondary-enter` always sends | the key pressed, whether a completion menu is open and which entry is selected | [Composer](#composer), [The composer](#the-composer) |
| Whether a receipt or typing notice is sent, and from which account (D11) | focus, composer focus and draft state, tail state, window activity | [Focus rules](#focus-rules) |
| The theme mode | `appearance.colours.mode` and the OS appearance, both as enums | [Following the OS](#following-the-os) |
| Theme contrast checks | 8-bit colour channels, with an integer linearization table | [Themes and appearance](#themes-and-appearance) |
| Announcements: which events, coalescing, rate and politeness | events for the focused panel, the clock | [Accessibility](#accessibility) |

What stays in `kyubi-ui` falls under D15's exception classes: GPUI calls
and rendering; pixel geometry in floating point (element bounds and a
divider drag's pixel delta, before they are rounded to integers);
converting text units to pixels and a window's pixel size to whole text
units; Unicode tables (case folding for palette matching), done by a
library before the core sees the strings; parsing HTML and Markdown and
serializing `formatted_body` with libraries; and async control flow
(draining diff streams, sending commands to account actors).

## The workspace model

A **window** shows one active profile, through that profile's
**workspace**. **Decided (D17):** the workspace is made of **regions**:
the **centre**, a free tiling layout tree, and three **docks** at the
left, right and bottom edges. Each region holds its own **layout tree**
of splits and tab groups, and the workspace also holds the **links**
between its panels (glossary,
[architecture.md](architecture.md#glossary)). A panel is one **view**
instance bound to its **context**, for example the timeline of (account
A, room R). Accounts are not switched: panels of different accounts sit
side by side in one window, which is how R4 shows up in the UI
([accounts-and-crypto.md](accounts-and-crypto.md)).

The default `classic` preset, after two rooms and a thread have been
opened:

```mermaid
flowchart LR
    subgraph leftdock["left dock: 28 em, shown"]
        direction TB
        nav["panel: navigator (the window's accounts)"]
    end
    subgraph centre["centre: split, horizontal, 5000 / 5000"]
        tg1["tab group: timeline (acct A, room R), timeline (acct B, room S)"]
        tg2["tab group: thread (acct A, room R, root $e)"]
    end
    rightdock["right dock: empty, hidden"]
    bottomdock["bottom dock: empty, hidden"]
    nav -. "target: default (most recently focused centre group)" .-> tg1
    tg1 -. "thread place" .-> tg2
```

### Regions

**Decided (D17)** unless marked:

- **The centre** is a free tiling tree: any splits, any tab groups, two
  chats side by side, panels merged into tabs and split out again. Its
  edits are the ones in [The layout tree](#the-layout-tree).
- **Each dock** holds a tab group or a small layout tree of its own. A
  dock with no panels is empty. Hidden, it takes no space; shown, it
  draws its empty state
  ([Panel chrome and empty states](#panel-chrome-and-empty-states)).
- **Region-wide operations act only on the region that holds focus.**
  Equalize, rotate and close-others with focus in the centre never touch
  a dock. `ctrl-w w` stays inside its region, `workspace::FocusGroup`
  always counts centre groups, and a directional focus move
  (`ctrl-w h/j/k/l`) between centre groups never stops in a dock, so
  moving across the centre skips the docks. Only at the centre's own
  edge does a directional move step into the dock on that side, and from
  a dock's inner edge back into the centre
  ([Directional focus](#directional-focus), **proposed**). Docks are
  also entered with their own bindings ([Workspace](#workspace),
  [TabGroup](#tabgroup)). With focus in a dock, the region-wide
  operations that are not refused there act on that dock's own tree
  (**proposed**).
- **A dock is shown and hidden, not closed and split**
  ([D160](architecture.md#decision-records)). The keys that close the
  active panel, its group, the group's other tabs or the region's other
  groups, that split, split out or collapse, act on the centre only.
  With focus in a dock they change nothing, and the status line names
  the dock and the key that hides it. A dock's tabs have no X, and its
  tab bar ends in a button that hides the dock. One of its panels is
  closed by name (`panel::Close { panel }`): from its tab's
  [menu](#context-menus) or by a middle click on the tab.
- **A view that belongs in a dock goes back there**
  ([D780](architecture.md#decision-records)). The log and the inbox
  belong in the bottom dock. Closed anywhere else, by any key, button or
  menu that closes tabs, they go back to it in place of closing. The
  dock stays shown or hidden as it was, with the same tab in front; when
  it is hidden, the status line says where the view went.
- **Zoom** makes one tab group fill the window and hides every other
  group, docks included, until unzoom. Focus stays on the zoomed group:
  an edit that focuses any other group clears the zoom first
  ([Zoom](#zoom)).
- **Opened content never lands in a dock** unless a link names a dock
  group ([Where an open lands](#where-an-open-lands)).
- **Each dock is shown, hidden or set to auto-hide** from the keyboard.
  A hidden dock keeps its panels alive but undrawn, and focus is never
  in it: focusing one of its groups shows it, and hiding the dock that
  holds focus moves focus to the centre. An auto-hide dock is drawn only
  while one of its groups has focus, over the edge of the centre, and
  hides again when focus leaves it (**proposed**). The dock's button and
  key go by what is drawn, not by what is stored
  ([D491](architecture.md#decision-records)): they bring in a dock that
  is not on screen, with the focus where it needs the focus to be drawn,
  and put away one that is. "Has focus" means the workspace's own
  `focus` field ([Data model](#data-model)), which overlays never
  change. Opening the palette, the switcher, hint mode or a confirmation
  dialog from an auto-hide dock therefore leaves the dock drawn and its
  entries available as hint targets. A dock that loses its last panel to
  a move or a close is set to hidden, keeping its size (**proposed**).

**Dock sizes (proposed).** A dock's size is its own and is measured in
text units, so it keeps a list readable whatever the window does. Window
resizes and centre edits never change it.

| Dock | Unit | Default | Minimum | Step |
|---|---|---|---|---|
| Left, right | em of the UI font at the current UI scale | 28 (left), 32 (right) | 12 | 2 |
| Bottom | line height of the UI font | 16 | 4 | 1 |

The side docks run the full height of the window, and the bottom dock
spans the width between them. The centre gets what the shown docks
leave, but never less than `CENTRE_MIN`, 30 em by 8 lines. When the
window is too small for that, shown docks are drawn as auto-hide docks,
the right dock first, then the bottom, then the left, until the centre
fits. Their stored sizes and visibility do not change, so they return
when the window grows. A dock that yields this way looks and behaves
exactly like an auto-hide dock, so the user meets one state, not two;
its edge marker adds "window too narrow". `kyubi-ui` converts the
window's pixel size into whole text units (floating-point pixel
geometry, a D15 exception), and `kyubi-core` decides which docks yield.

### Views go anywhere

**Decided (D17; D94 for the navigator).** The user arranges
*which views go where*. Every view but the navigator can live in a dock
or in the centre: the account list, room list, thread list, member list,
search results and timelines included. Any panel moves by keyboard
between the centre and any dock, and within the centre it can be split,
merged into a tab group, split out again, collapsed, zoomed or moved to
another window ([Edit operations](#edit-operations),
[TabGroup](#tabgroup)). A view may have several panels at once, for
example a room list per account. No view is required: the command
palette and the quick switcher reach everything in any layout.

**The navigator's sidebar (D94).** The left dock is the navigator's, and
the navigator is its one panel. It is shown, hidden, set to auto-hide,
resized and focused as any dock is, and nothing else is done to it: it
is not split, split out, zoomed, collapsed or moved, no other panel
moves into the left dock, and no target link names its group. Each of
these says "Refused" in the status line, and so does closing it with
`ctrl-w q` or `secondary-w` (D160). `panel::Close` on the navigator
hides the dock, and `space o r` brings the same navigator back. The core
decides it
([verification.md](verification.md#43-the-navigators-sidebar)), and
every edit the workspace makes that could change the sidebar asks first.

### Navigation panels and links

A **navigation panel** is a panel whose view lists things to open:
account list, navigator, room list, thread list, members, search
results, notifications and the space browser ([Views](#views) marks
them). **Decided (D17):** what keeps a free arrangement working as a
chat client is links between panels, and links are `kyubi-core` data.

- **Target link.** A navigation panel's target is the tab group where
  what it opens lands. **Decided (D17):** with no explicit target, it is
  the centre's most recently focused tab group. **Proposed:** if the
  navigation panel is itself in that group, the target is the most
  recent other centre group; if the centre has no other group, the open
  makes a new group to the right of the navigation panel's group,
  without setting a link. A target link never names the group that holds
  its own source; `link` refuses that with `SelfTarget`, and an edit
  that would produce it clears the link instead.
- **Default target and thread places (proposed refinement, needs a D17
  amendment).** Under D17's wording, reading a thread in its split and
  then opening a room from the docked room list puts the room in the
  thread's group, because that group was focused last. The proposal is
  that the default target skips centre groups that are some timeline's
  live thread place, unless every centre group is one. Until D17's
  sentence is amended, the rule is D17's and the drift is accepted: the
  room opens as a tab beside the thread, and the next `t` from the
  timeline still replaces only its own thread panel
  ([Threads beside their timeline](#threads-beside-their-timeline)).
- **Filter link.** A navigation panel may drive other panels' filters:
  selecting an account in the account list filters the panels it is
  linked to. The proposed pairs are account list to room list, thread
  list and notifications. The navigator needs none: its space tabs
  filter its own room tree
  ([D38, D59](architecture.md#decision-records)). The panel's own
  account filter, when it names an account (the room list's `a`),
  overrides a linked account filter instead of intersecting with it, so
  cycling `a` never produces an empty list by accident. An account-list
  filter link to a panel bound to one account fails with `Incompatible`.
  The account list has an "All" entry first, and `escape` in it clears
  its selection, which un-filters the driven panels. Filter links have
  no cycles; adding one that would close a cycle fails.
- **Shown in the header** (decided, D17). Every panel's header shows the
  links it is an end of as chips: on a navigation panel, "opens in: last
  centre group" for the default target, or "opens in: right dock" or
  "opens in: group 3" for an explicit one; on a timeline, "threads:
  beside" while it has a thread place and "threads: tab" under
  `messages.threads.open_in = "tab"`; on a filtered panel, the driver
  and its current value. A target link names a tab group, not a panel,
  so the named group's tab bar carries the incoming chips: "← Rooms" for
  a navigation panel that opens there, "← threads of #room" for a thread
  place. Someone about to close, merge or fill that group can see what
  depends on it. While a panel with a target has focus, its target
  group's frame is also marked.
- **Re-pointed from the keyboard** (**proposed** keys in
  [Workspace](#workspace)). `space l t` puts hint labels on every tab
  group in every shown region; typing a label makes that group the
  focused navigation panel's target. `space l f` labels the panels that
  can drive the focused one and toggles a filter link to the chosen one.
  `space l c` clears the focused panel's links, which returns it to the
  default target. `space l shift-c` clears the target links that name
  the focused group. Labels are assigned by the same core function as
  hint mode ([Hint mode](#hint-mode)).

**Repair (decided by D17; rule proposed).** No link dangles. When a
group named by a target link disappears because all its panels moved
into one other group (a merge), the link follows them to that group.
When it disappears in a `close` or a move that collapses it, the link
moves to the group that inherited its space: the sibling that took its
weight if that is a tab group, otherwise that sibling's tab group
nearest the removed one: the one in the corner that touches it, at the
sibling's bottom right if the sibling came before, at its top left if
after. That is not always the sibling's last group in reading order:
where the sibling holds `a` above `b`, both beside `c`, and the removed
group was to the right of `c`, the last is `b`, and `c` is the one that
touches it ([D330](architecture.md#decision-records), 2026-12-22; until
then this said "its last in reading order"). Three cases clear the link
instead, and the panel uses the default target, and a timeline gets a
thread place again with its next `t`
([Threads beside their timeline](#threads-beside-their-timeline)):

- the group was the last in its region;
- the group was a thread place removed by `close`, as when `q` closes
  the thread panel, which was the only panel in its group;
- the group the rule picks holds the link's own source. In the centre
  split [timeline | thread], closing the thread would otherwise point
  the thread place at the timeline's own group, and every later thread
  would open as a tab over the timeline.

The same self-target check runs after every edit, so a move or merge
that puts a source into its own target group clears that link too. A
link is removed when its source closes, and a filter link also when the
panel it filters closes. When a panel moves to another window alone,
every link it is an end of is removed, and the status line says when
that loses a thread place. When a whole group moves, links between
panels that move together go with them
([Edit operations](#edit-operations), `transfer`). Target links naming a
group that leaves follow the rules above.

### Where an open lands

**Proposed** rules, in order; the decision is one `kyubi-core` function
over the workspace, the opening panel, the context key and the kind of
open (D15):

1. **Open-existing focuses** (decided, D17). If a panel with the same
   context key (view kind plus context) is open anywhere in the window,
   the open focuses it: its region is shown, its tab is activated and
   its group is focused, which clears a zoom on any other group. Among
   several, the one whose group is most recent in `mru` wins. No
   duplicate is made. `ctrl-w v` and `ctrl-w s` are the one deliberate
   way to get a second panel of one context. An open of kind `Preview`
   (a click or `p` in the navigator) only *reveals* the existing panel:
   it activates its tab and shows its region, clearing a zoom if the
   panel is outside the zoomed group, and no preview is made or closed.
   After `p` focus stays in the navigation panel, so glancing at a room
   that is already open in a background tab sends no read receipt (D11).
   After a click it goes on to the room's composer (D200).
2. **Explicit target.** If the opening panel has a target link to a live
   group, the open lands there, in a dock too.
3. **Default target.** Otherwise it lands in the default target above,
   which is always a centre group. With
   `interface.tabs.keep_previews = "when-asked"` a view that belongs
   beside a room goes to the one place there instead, before rule 2 too
   ([Preview panels](#preview-panels)).
4. **A preview replaces a preview.** If the opening panel already has a
   preview open, a new preview takes its place, in its group and at its
   tab index, and the old one closes. A navigation panel has at most one
   preview at a time. Any other open leaves the preview where it is, as
   in VS Code and the mockup (2026-12-17; until then every open replaced
   it, so `v` on a second room did not split).
5. **The start panel is replaced.** If the target group's active panel
   is the centre's start panel (below), the new panel replaces it.
6. **Otherwise** the new panel is inserted as a new tab after the active
   one and made active. `v` and `s` in a navigation panel put it in a
   new group beside the target instead, in the target's region. The
   target link keeps naming the old group; the new group does not become
   the target. Rule 1 still comes first: `v` or `s` on a context that is
   already open focuses its panel, and the status line says "already
   open; split and choose it in the new-tab panel to duplicate".

The [quick switcher](#quick-switcher) opens a room as the navigator
does, wherever the focus is ([D370](architecture.md#decision-records)),
so the rules above say where: `enter` as the navigator's preview,
`shift-enter` as a tab that is kept, `secondary-enter` and
`secondary-shift-enter` beside the target. While zoomed, a room that is
not open anywhere opens as a tab in the zoomed group, which keeps the
zoom; a room open in another group is focused by rule 1, which clears
the zoom. Opening a room starts that one account's room subscription; no
other account acts (D11). Built (2026-12-03): the account's actor
subscribes the room of every live timeline it has open, in one set with
its in-room verifications' rooms; a subscription carries the room's
`m.room.pinned_events`, which the room list does not.

Open-existing works within one window. Another window may hold a panel
of the same context. Its composer shares the draft
([The composer](#the-composer)). *Proposed, not built:* the switcher
marks such an entry "open in window N", and `enter` on it focuses that
window and that panel instead of opening a second one.

### Preview panels

**Decided** ([D99](architecture.md#decision-records)), built on
2026-12-17. A **preview panel** is a room opened to look at. A click on
a room in the navigator, `p` and `enter` open one, by the rules above
(rule 4 puts it in place of the previous one). `p` leaves focus in the
navigator, `enter` focuses the preview, and a click puts the keyboard in
the room's composer ([D200](architecture.md#decision-records), built on
2026-12-22), as `i` in the navigator does (`navigator::Write`).
Settings, the account manager, the Labs view (D205) and an account's
verification (D811) open as previews too, with focus. Its title is in
italics in the tab, in the header of a room without a tab bar and in the
navigator's *On screen*, and its accessible name ends in "preview", the
convention of VS Code's preview editors
([VS Code user interface](https://code.visualstudio.com/docs/editing/getting-started/userinterface),
read 2026-11-28). The next preview from the same navigation panel
replaces it, and so does a closed room that back or forward leads to
(D205, proposed). It becomes an ordinary tab when:

- the user double-clicks the room in the navigator, or the tab;
- `navigator::OpenTab` (`shift-enter`) opens the room, or
  `panel::KeepOpen` (`shift-p`, "Keep open" in a lone preview's header)
  keeps the panel;
- it is moved or dragged, or pinned ([Pinned tabs](#pinned-tabs));
- it is a verification panel and something is done in it, a request
  arrives, or it shows a recovery key (D811);
- a draft is typed in it or quoted into it, or a message is sent from
  it;
- its navigation panel's target link changes. Without this rule, a
  preview left in a dock after the link was cleared would let the next
  open land in that dock.

Focusing it, scrolling it and selecting a message in it do not keep it.
Until 2026-12-17 focus did, so reading one room after another left a tab
for each.

**Only when asked** ([D960](architecture.md#decision-records), built
2026-12-25). With `interface.tabs.keep_previews = "when-asked"` nothing
done in a preview keeps it: of the list above only the double click,
`shift-enter` and `shift-p` or "Keep open", pinning, a move and a
changed target link do. A room that a link, a notification, a search or
the inbox leads to takes the preview's place too. What was written
waits: a draft in its room, an unsent edit and unsaved changes of a
room's settings for the next panel of the room, a shown recovery key for
the account's next verification panel. Closing the panel ends the last
three, as it does a tab's.

**One view beside a room** ([D961](architecture.md#decision-records),
built 2026-12-26). With `when-asked` a room's info, search, members, a
person, its thread list, a message's source and a thread share one place
beside the room, the one the next section gives to threads. Each that is
opened takes the place of the one before it, from whichever of the two
panels it is opened. Its title is in italics too, and `shift-p`, a
double click on its tab, "Keep open" in the tab's menu or a move keeps
it. From the navigator, and with no room on screen, such a view is the
navigator's preview. When its room goes, it becomes the preview if there
is none, and otherwise closes with the room, in one step to undo. Back
and forward bring it back beside the room.

Previews open only on a click or a key, never as the selection moves,
because each opened room starts that account's room subscription. A
preview without focus sends no read receipts and no typing notices
(D11), so glancing at a room does not mark it read; with focus it is a
panel like any other ([Focus rules](#focus-rules)).
*Proposed, not built:* `shift-j` and `shift-k` in the navigation panel
scroll the preview half a page down and up without focusing it. A `p` on
a room that is already open only reveals that panel
([Where an open lands](#where-an-open-lands), rule 1). Previews are
saved as previews, with their mark
([D110](architecture.md#decision-records),
[Persistence](#persistence)); until 2026-12-18 a saved layout left them
out.

### Threads beside their timeline

**Decided (D17):** threads open beside their timeline and reuse that
place. **Proposed** mechanics: each timeline panel has a *thread place*,
a target link of its own. Opening a thread (`t`) from a timeline in the
centre lands in the group its thread place names. If it names none, and
`messages.threads.open_in` is `split`
([configuration.md](configuration.md)), the thread opens in the split
that is there ([D615](architecture.md#decision-records), 2026-12-25;
until then it always made a new one):

1. in the most recently used other centre group that holds a timeline's
   thread panel, so that the threads of several rooms gather (a thread
   that was kept or moved is an ordinary tab and does not count);
2. without one, in the most recently used other centre group, as a tab
   after the active one, or in place of a lone start panel;
3. in a new group to the right only when the timeline's group is the
   centre's only one.

A thread never opens over its own room, so of two rooms side by side
with nothing else, each has its thread in the other's group. The thread
place is set to that group. The core does both in one edit, so one undo
takes both back ([D330](architecture.md#decision-records)). A thread
that is open already is focused, and the thread place stays as it was. A
new split halves the timeline's group, unless that would take a list
from beside its messages
([The room's sidebar](#the-rooms-sidebar)).

A room previewed in place of another one goes on with its thread place
(D615, proposed): the thread beside it stays on screen, and the new
room's first thread takes its place. So reading the threads of one room
after another leaves one thread tab. A preview that is no timeline, such
as the settings, takes nothing over: the thread stays as an ordinary
tab. A thread that back leads to in the preview's place does take it
over, and hands it to the room that follows it there.

The thread panel records which timeline opened it, as the core's
`opened_by` fact ([Data model](#data-model)). The next thread opened
from that timeline replaces that one panel, at its tab index, but only
while it is still in the thread place's group and still marked. In every
other case the new thread is added as a tab in the thread place:

- the user moved the thread panel, or ran `panel::KeepOpen` (`shift-p`
  in the thread panel) on it;
- it was closed.

Which panel is active in the group does not matter: if another
timeline's thread is active there, only this timeline's thread panel is
replaced, and it becomes the active tab. Focusing a thread panel does
not end its mark, because reading a thread means focusing it. If `q`
closes the thread panel and the group goes with it, the thread place is
cleared, so the next `t` looks for a place as the first one did, and
makes the split again where the centre is not split
([Repair](#navigation-panels-and-links)).

With `messages.threads.open_in = "tab"`, the thread opens as a tab in
the timeline's own group and no thread place is set, because a target
link never names its source's own group. Whether it replaces the
timeline's earlier thread tab is `messages.threads.tab_replaces`
([D60](architecture.md#decision-records), default `true`): with it on,
the core's `open_thread_tab` (LT-43) puts the thread at the earlier
thread tab's index and closes that tab, and with it off the thread is
another tab after the active one, by the same edit, and the earlier one
stays. A timeline in a dock has no thread place unless the user links
one, so its threads open in the default centre target, keeping opened
content out of docks; `open_thread_tab` does the same for a docked
timeline (LT-16), whatever `messages.threads.tab_replaces` says.

### Button tooltips

*Built 2026-12-21* ([D170](architecture.md#decision-records)). A
button's tooltip says what it does and ends with its key as a small cap.
The key is read when the tooltip opens, from the keymap in force where
the button acts: its own panel, the composer for a composer's button, or
the focused panel for a button of the window. A button whose action has
no key shows its words alone, and a button with its word drawn on it has
a tooltip only when there is a key to name. An account on the rail and a
space's tab show the key of their place.

### Panel chrome and empty states

**Proposed.** Every panel, in any region, has the same chrome:

- **Header**: the panel's title, its context in words (room and account,
  or the scope for settings), the **account identity marker**, and its
  link chips: where it opens things, its thread place, and the filters
  that drive it. The tab bar carries the incoming chips of target links
  that name its group
  ([Navigation panels and links](#navigation-panels-and-links)). A panel
  whose context has no account (settings, log viewer) carries no marker.
  A marker is the account's name, colour, optional tag and avatar
  ([Account identity markers](#account-identity-markers)), following the
  prior-art lesson that every room-list entry and composer needs an
  account marker so the user never sends from the wrong account
  ([research/prior-art.md](research/prior-art.md), lesson 1). The
  composer header names the sending account in words
  ([architecture.md](architecture.md#data-flow)).
- **Tab**: short title, the account's colour with its tag (its user ID
  when no tag is set), and what is unread there: the number of mentions
  and keywords, or a dot, as on the room's row in the room list (D505,
  built 2026-12-23). A thread's tab has the thread's own, and a
  collapsed group's strip those of all its tabs together.
- **States**: a preview tab is in italics with a "preview" label. A
  collapsed group is drawn as a strip as thick as a tab bar in its place
  in the split, showing the mark of the active panel's tab, its name
  where the strip lies flat, and the group's panel count. A press on it
  focuses it. While it holds focus it is drawn in full at its weight,
  and it returns to a strip when focus leaves, the way an auto-hide dock
  behaves; the focused group is never drawn as a strip
  ([Directional focus](#directional-focus)). A zoomed group always has a
  tab bar, with a "Zoomed" badge that ends the zoom when pressed. A
  placeholder keeps a saved panel's spec when it cannot open. An
  *unavailable view* names the module that provides it. An
  *unavailable context* names what is missing: an account that is not in
  the registry, or a room the account is no longer joined to. The
  placeholder offers to close itself. A placeholder is never rebound to
  another account or room ([Persistence](#persistence)). A timeline
  whose room was upgraded is not a placeholder: it stays open, and a bar
  over its composer leads to the room that replaced it
  (`timeline::GoToNewRoom`; "About this room" has it too, and
  `timeline::GoToOldRoom` the way back;
  [features-and-mscs.md](features-and-mscs.md), room upgrades).

Empty states say what to do next, for either hand
([D200](architecture.md#decision-records)): the next step is a button,
with its key beside it. The table gives the words and the keys; the
filters draw no button yet ([TODO.md](../TODO.md), "What the mouse
cannot do yet"):

| Where | Shown | Hints |
|---|---|---|
| The centre with nothing open | the **start panel**: "No room open", or "Welcome to Kyubi" with no account, where to click, and buttons to find a room in the [quick switcher](#quick-switcher), create or join one, and open the settings, the accounts and all commands; with no account the first adds one, and none needs a room (D205) | the key of each button's action, beside it |
| A dock with no panels | nothing of it is drawn, but its button stays in the window bar: a press opens the view that belongs there ([D1211](architecture.md#decision-records)), the inbox below and the theme editor at the right; the left dock's is faint and says that the dock is empty, as `space d h/l/j` do | `space m l` or `space m j` moves the focused panel there |
| The navigator with no account | its empty account strip with the `+`, the space rail, the filter field, and "No accounts yet" with an "Add an account" button | the `+` and the button open the account manager's form (`account_manager::Add`) |
| The account manager with no account | the form for a new account; once it is closed, "No accounts" and an "Add an account" button | `a` opens the form again |
| A list whose filter matches nothing | "Nothing matches" and the active filters | `escape` clears the text filter, `space l c` clears links |
| A navigation panel whose target was cleared | the chip reads "opens in: last centre group" | `space l t` |

The start panel is a panel like any other, with its own view kind, so
the centre is never an empty tree. It is to list the window's recent
contexts too, taken from the session-only jump list, so nothing new is
stored at rest (**proposed**, not built). It is not a required view: it
holds no context of its own, and the next open into its group replaces
it (rule 5 above). It lives only in centre groups, so it never keeps a
dock alive (invariant 9). The centre is never an empty tree
([D29](architecture.md#decision-records)).

### What a tab leads with

[D965](architecture.md#decision-records), built 2026-12-26. The tab of a
room, a person or a space leads with its picture, and that of an
account's search or verification with the account's
([D496](architecture.md#decision-records)). Any other view's tab leads
with the view's icon, the one of the button that opens it: the inbox,
the log and the tasks in the bottom dock have the same signs in their
tabs as in the status bar. The menu of all tabs shows the same.

### When tabs don't fit

[D962](architecture.md#decision-records), built 2026-12-26. What the
tabs of a group do when there are more than fit is
`interface.tabs.overflow`:

| Value | One row or more | A tab's width |
|---|---|---|
| `scroll`, the default | one row that scrolls sideways, by the wheel too | as its name needs, up to a limit |
| `shrink` | one row, which scrolls once the tabs are at their narrowest | the shown tab keeps its name; the others get narrower together, down to their avatar and a few letters, with their X only under the pointer |
| `wrap` | up to three rows, which then scroll | as its name needs |

Whichever it is:

- **The shown tab is in view.** It is scrolled to when another tab is
  shown, one opens or closes, or the window changes its width. The wheel
  may move it out again, and nothing brings it back until then.
- **A button at the end says how many tabs are out of view**, such as "6
  more", with what is unread in them: the number of mentions, or the
  dot. A tab that is cut counts, but not the one shown. The button is
  there only while there is something out of view.
- **It lists every tab**, those in view too, each with its avatar or
  icon, its name and its mark, and the shown one chosen.
  `tab_group::ListTabs` opens the same list by key, also where every tab
  fits.

Which tabs are out of view, and whether the button is needed, is the
core's to say
([verification.md, 169](verification.md#169-tabs-that-dont-fit-and-pinned-tabs)).
The button has the same width whatever it says, a shorter one with the
number or the mark alone in a narrow group, and with `wrap` its room is
kept free, so its coming and going never moves a tab to another row.

### Pinned tabs

[D963](architecture.md#decision-records), built 2026-12-26. A tab of the
centre can be pinned, from its menu ("Pin tab"), by key or from the
palette (`panel::TogglePin`). A pinned tab:

- **Stands before the others** of its group, in the order the user
  pinned or dragged them. One dropped among the others goes back.
- **Shows its avatar only**, or the icon of its view where it has none,
  with its unread mark. Its name is its tooltip. With
  `interface.tabs.pinned_names` it shows its name, and a small pin in
  place of the X. It has its tab bar also when it is the only tab.
- **Does not close easily.** The close key and a middle click leave it
  and say so in the status bar, and it has no X. "Close other tabs",
  "Close other groups" and "Close group" leave it and say how many
  stayed. "Close" in its own menu closes it. A room that was left closes
  as before.
- **Is kept open.** Pinning a preview ends that it gives way, so the
  next room opens beside it.
- **Is still pinned** after a move to another group and after a restart,
  and in a layout saved with its rooms. While it is in a dock, where
  panels stay anyway, it is drawn as any other, and it is pinned again
  when it comes back. What opens in its place, such as the room chosen
  in a pinned new-tab panel, is pinned too. Closed and opened again it
  is an ordinary tab.

While tabs don't fit, the pinned ones stay in view and the others scroll
beside them. Only when the others are down to a width of about one tab
do the pinned ones scroll as well. With `wrap` they are the first tabs
of the rows.

"Pin" means this, and a pinned message; what makes a preview an ordinary
tab is "Keep open" everywhere.

### Layout presets and saved layouts

`space w o` lists the workspace the last layout replaced, the profile's
saved layouts and the built-in presets, and opening one replaces the
window's workspace: its regions, trees, dock sizes and visibility, and
links. Panels it has no place for are closed. The workspace it replaced
is kept for the session as "previous", so trying a layout and going back
is two keystrokes in the same list. A room's unsent draft shows in
whichever layout is open (D412). A layout that fails to load is refused
with the reason, and the current workspace is kept
([D480](architecture.md#decision-records)).

| Preset | Left dock | Centre | Right and bottom docks |
|---|---|---|---|
| `classic` (default) | shown: the navigator, for the window's accounts ([D38, D59](architecture.md#decision-records)) | the start panel | empty, hidden |
| `two chats` | as `classic` | two groups side by side (5000 / 5000), each starting with the start panel | empty, hidden |

There is no "focus" preset: zoom (`ctrl-w o`) already shows one group
alone with the docks hidden, and it is reversible without closing
anything.

Presets are shape only. A preset is a compiled-in nested layout that
goes through the same verified `Layout::from_nested` as a file
([Persistence](#persistence)). Three steps around that call decide
things, so they are `kyubi-core` functions too (D15):

- `prune(nested, unavailable)` removes the preset panels whose view is
  unavailable, such as a thread list while the threads module is off. It
  also removes their links and any group or dock they leave empty, and
  re-balances the weights of a split that loses a child. A saved layout
  is not pruned; it keeps such panels as placeholders.
- `apply_layout(current, nested)` builds the new workspace. When the old
  workspace's focused panel has a room, thread or space context that the
  new layout does not already hold, it is carried into the new layout's
  first centre group in reading order, replacing a start panel there, so
  the room being read stays open.
- `shape_only(layout)` produces the shape-only form of a save (below).

**Saved layouts** (D480, built 2026-12-23: `kyubi-ui`'s
`workspace/saved_layouts.rs` and `workspace/layout_list.rs`). A layout
is saved under a name into its profile's entry of the sealed
`session/windows.enc` ([Persistence](#persistence)), with its rooms or
as the arrangement alone. The list of layouts is a dialog over the
panels, with a filter field that has the keys:

| In the list | Key | Mouse |
|---|---|---|
| open the selected layout | `enter` | click its row |
| save the workspace as a new layout | `secondary-s` | "Save this layout" |
| save the workspace over the selected one, after a question | `secondary-enter` | the row's button |
| rename the selected one | `f2` | the row's button |
| delete the selected one, after a question | `ctrl-d` | the row's button |
| while naming a new one, keep its rooms or not | `secondary-r` | the tick box |
| one step back, then out | `escape` | "Cancel", or a press outside |

- **A row** says how many rooms the layout holds and how many other
  views, the navigator left out, or that it is the arrangement only.
- **The order** is previous, the saved ones in the order they were
  saved, then the presets, whose rows have no buttons. Typing keeps the
  rows whose name has the text.
- **A name** is tidied first: white space goes from its ends, and each
  run of it becomes one space. The core then says whether it may be used
  ([verification.md §116](verification.md#116-names-of-saved-layouts)).
  A name that is taken asks before it replaces that layout, and `escape`
  there goes back to the name as it was typed.
- **Reached from** `space w o` and `space w s`, `secondary-shift-o`, a
  tab's right-click menu ("Save this layout", "Layouts") and the
  palette, which also opens each layout by its name.
- **The actions** take arguments for automation and keymap files:
  `workspace::OpenLayout { name, place }`,
  `workspace::SaveLayout { name, rooms, replace, place }`,
  `workspace::RenameLayout { name, to, place }` and
  `workspace::DeleteLayout { name, place }`. `previous` is a name to
  `OpenLayout`. Without its name, saving asks for one, and opening shows
  the list; without its new name, renaming asks for one. `place`, which
  the list gives, is a layout's number among the saved ones, from 0: it
  tells two of one name in a damaged file apart, and counts only while
  the layout there has the name.
- **A save keeps what is open when it is asked for**, though an account
  may first have to name its rooms. Another save waits until that one is
  done.
- **Accessibility IDs** are `kyubi.layouts.*`, with a row's place in the
  list and never its name, which is the user's text. Neither it nor
  anything of the layout is logged but how many panels and rooms it has.

**The presets, built 2026-12-12** (`kyubi-ui`'s `workspace/layouts.rs`):
`classic` and `two chats` are compiled-in descriptions (`LayoutDesc`)
that the core's loader reads. Since D38 and D59 the navigator takes the
place of the space list and room list, so `classic` as built is the
navigator alone in the shown left dock (12 em) and the start panel in
the centre, with focus on the navigator; `two chats` has the same left
dock. A new window is `Layout::from_nested` of `classic`. A preset opens
with `Layout::apply_layout`, and `workspace::ResetLayout` applies
`classic`. The loaded workspace numbers its panels afresh, so the shell
drops every state it keeps by panel number, except that the composer and
selection of a carried timeline go with it, so its draft survives; a
panel that has a draft of its own there keeps it. The other drafts,
those of threads among them, are those of the previous layout and come
back with it; they are lost once a second layout replaces that one,
until drafts are stored with the account. An answer that comes after a
layout opened never goes by a panel's number: a send has a number of its
own, by which its answer finds the panel it came from, also in the
previous layout, and a question asked of an account for one panel is
dropped when that panel's workspace is not shown any more. No preset has
a panel whose view can be unavailable yet, so nothing is pruned.

### Why docks, and why still free

In vim, a file tree such as NERDTree is an ordinary window in the same
split tree as the files, so every window command treats it as one.
`:only` (`CTRL-W o`) closes it with every other window, and `:edit` run
from it loads a file into it. Each protection is a per-window flag that
every command must honour: NERDTree sets `winfixwidth` so that
`CTRL-W =` keeps its width, and Vim added `winfixbuf`, which makes
`:edit` refuse to replace a window's buffer, only in patch 9.1.0147
([Sources](#sources): Vim's `windows.txt`, `options.txt` and
`version9.txt`, NERDTree's `creator.vim`). In kyubi the protection is
structural rather than a flag: a dock is not part of the centre's tree,
so equalize, rotate and close-others cannot reach it, focus moves across
the centre never stop in it, and the open rules never choose a dock
group unless a link names it. As in vim, where `CTRL-W h` from the
leftmost window reaches the file tree, a directional move off the
centre's edge does enter the dock on that side. None of this limits what
goes where. The centre is a free tiling tree like vim's windows or Zed's
panes, the docks sit at the edges as Zed's docks and VS Code's side bars
and panel do ([research/gpui.md](research/gpui.md) §12;
[VS Code user interface](https://code.visualstudio.com/docs/editing/getting-started/userinterface)),
and any kyubi view, a timeline included, may live in either. Links keep
a moved room list knowing where rooms should open.

## The layout tree

**Decided (D8):** the layout is a flat arena of splits and tab groups
with generational IDs, in `kyubi-core::layout`. Verus proves that every
edit (`split`, `close`, `move`, `swap`, `resize`, `focus_move`)
preserves well-formedness and never loses a panel. Directional focus is
computed on the tree's own integer geometry. **Decided (D17):** each
region holds one such tree, and the regions, the link graph and the
opening rules are `kyubi-core` data and decisions too. The constants,
the extra operations and the exact semantics below are **proposed**. The
proof obligations are listed here, and
[verification.md](verification.md) owns the specifications and proofs.

### Data model

The workspace is four regions, each holding a layout tree, plus the
facts the core needs about each panel and the link graph. All of it is
one value, `kyubi-core::layout::Layout`, inside `verus!` (D8, D15, D17),
and `kyubi-ui`'s `Workspace` entity owns it. `Layout` is the whole
workspace's value, not one region's layout tree and not a saved layout;
the name is
[verification.md](verification.md#1-workspace-and-layout-tree)'s. The
trees of all four regions live in one arena with one root per region, as
[verification.md](verification.md#1-workspace-and-layout-tree) proposes,
so a move between regions is a move inside one structure.

```rust
// kyubi-core::layout, inside verus! { }. Shapes are proposed; names are not final.
pub struct NodeId     { index: u32, generation: u32 } // unique in the workspace's arena
pub struct PanelId    { raw: u64 }                    // unique in the workspace, from a counter
pub struct ContextKey { raw: u64 }                    // interned by kyubi-ui: view kind plus context
pub struct AcctRef    { raw: u32 }                    // interned by kyubi-ui from an acct-id

pub enum Axis       { Horizontal /* children left to right */, Vertical /* top to bottom */ }
pub enum Region     { Centre, Left, Right, Bottom }
pub enum Visibility { Shown, Hidden, AutoHide }

pub enum Node {
    Split    { axis: Axis, children: Vec<NodeId>, weights: Vec<u32>, parent: Option<NodeId> },
    TabGroup { panels: Vec<PanelId>, active: usize, collapsed: bool, parent: Option<NodeId> },
}

pub struct Slot { generation: u32, node: Option<Node> }

pub struct Dock { root: Option<NodeId>, size: u32 /* em or lines */, visibility: Visibility }

pub enum PanelRole     { Start, Navigation, Timeline, Other }
pub enum PanelAccounts { NoAccount, One(AcctRef), All }   // the accounts a panel's context names
pub enum OpenedAs      { Preview, Thread }

pub struct PanelInfo {
    context:   ContextKey,
    role:      PanelRole,
    accounts:  PanelAccounts,
    per_room:  bool,                         // the context names a room, thread or space
    opened_by: Option<(PanelId, OpenedAs)>,  // Preview: that navigation panel's preview;
                                             // Thread: the panel that timeline's next thread replaces
}

pub enum Link {
    Target { from: PanelId, to: NodeId },   // `from` opens into tab group `to`; a timeline's is its thread place
    Filter { from: PanelId, to: PanelId },  // `from`'s selection filters `to`'s contents
}

pub struct Arena {                // everything layout undo restores
    slots:      Vec<Slot>,
    free:       Vec<u32>,
    centre:     NodeId,           // the centre always has a tree
    docks:      [Dock; 3],        // left, right, bottom; a dock may be empty
    panels:     Vec<(PanelId, PanelInfo)>,
    links:      Vec<Link>,
    focus:      NodeId,           // a tab group in any region; the focused panel is its active panel
    zoomed:     Option<NodeId>,   // a tab group, or none; while set, no other group is drawn
    mru:        Vec<NodeId>,      // focus history of tab groups in every region, most recent first, bounded
}

pub struct Layout {               // the whole workspace's value; kyubi-ui's Workspace entity owns it
    arena:      Arena,
    closed:     Vec<(PanelInfo, NodeId, usize)>,  // recently closed: facts, old group (may be stale), tab index
    jumps:      Vec<PanelInfo>,   // jump list of focused room, thread and space panels, oldest first
    jump_at:    usize,            // position in `jumps` while walking it
    undo:       Vec<Arena>,       // earlier arrangements, most recent last
    redo:       Vec<Arena>,
    next_panel: u64,
}
```

A freed slot bumps its generation, so a stale `NodeId` held by the UI (a
pending action, a closure) fails to resolve instead of naming a new
node. `PanelId`s come from the counter, so a panel keeps its ID when it
moves between regions; counter exhaustion is an error, not a wrap.
`kyubi-core` has no serde (architecture boundary 1), so these types are
never serialized directly. The view's state and its full spec live in
`kyubi-ui`, keyed by `PanelId`. The core sees only the `ContextKey`,
which `kyubi-ui` interns from the view kind and the context (account,
room, thread root, scope), so no identifier enters the core and two
panels have equal keys exactly when they show the same thing. That is
what open-existing compares. The interner keeps the spec behind every
key that the closed list, the jump list or an undo entry still names, so
any of them can be opened again. Three more plain facts per panel let
the core decide what would otherwise need an identifier:

- `accounts` (no account, one interned `AcctRef`, or all) for account
  removal, filter-link compatibility and saved layouts;
- `per_room` for shape-only saves;
- `opened_by` for previews and thread replacement.

"The region's previous group" and "the centre's most recently focused
group" are the first group of that region in `mru`.

**Well-formedness** (the invariant every edit preserves; verification.md
states it as WF-1 to WF-17):

1. The centre's root and every present dock root are live and have no
   parent, and no node is the root of two regions. Every other live node
   has exactly one parent, whose `children` lists it exactly once, and
   its `parent` field names that parent.
2. Every live node is reachable from exactly one region's root, and the
   parent relation has no cycles.
3. A split has from 2 to `MAX_CHILDREN` children and one weight per
   child. Each weight is at least `MIN_WEIGHT`, and the weights sum to
   exactly `WEIGHT_TOTAL`.
4. A tab group has at least one panel, and `active < panels.len()`.
5. Every panel in `panels` appears in exactly one tab group, exactly
   once, and every panel in a tab group is in `panels`.
6. `focus` is a live tab group, never in a hidden dock. `zoomed` is none
   or a live tab group, and when it is set, `focus` is that group. `mru`
   holds only live tab groups, with no duplicates.
7. No path from a root to a leaf passes more than `MAX_DEPTH` splits.
8. Every split keeps at least one child that is not a collapsed tab
   group, so every region with a tree shows at least one group.
9. A start panel is only ever the single panel of a centre tab group. An
   edit that adds a panel to that group removes the start panel; `move`,
   `move_group`, `split_out`, `transfer` (of the panel or its group),
   `replace_context`, and `split` asked to make one, refuse a start
   panel with `StartPanel`, and `merge` closes it instead of moving it.
   A start panel is never recorded in `closed` or `jumps`.
10. Every link's ends are live. A target link's `from` is a navigation
    panel or a timeline, and each has at most one target link. Its `to`
    is never the group that holds `from`. A filter link's `from` is a
    navigation panel and its `to` another live panel. The filter links
    have no cycle.
11. An `opened_by` of kind `Preview` names a live navigation panel, and
    one of kind `Thread` a live timeline. Each panel is named, for each
    kind, by at most one panel's `opened_by`.
12. Each dock's `size` lies between its minimum and `DOCK_MAX`, and
    every `PanelId` is below `next_panel`.
13. `closed`, `jumps`, `undo` and `redo` hold at most `CLOSED_MAX`,
    `JUMPS_MAX` and `UNDO_MAX` entries, `jump_at` is at most
    `jumps.len()`, and every `Arena` in `undo` and `redo` is itself well
    formed by 1 to 12.

Two splits of the same axis may nest. Flattening them would need integer
rescaling of weights that could break invariant 3, so the tree does not
normalize them away.

### Weights and integer geometry

Proposed constants, chosen so that every rectangle is non-empty and no
product overflows `u64`:

| Constant | Value | Consequence |
|---|---|---|
| `WEIGHT_TOTAL` | 10 000 | Weights are basis points of the parent split |
| `MIN_WEIGHT` | 500 | No child is narrower than 5 % of its parent, so `MAX_CHILDREN` = 20 |
| `MAX_DEPTH` | 8 | Nesting limit; a `split` that would exceed it fails |
| `EXTENT` | 2^40 | Side of each region's root square in geometry units |
| `RESIZE_STEP` | 500 | One resize keystroke moves 5 % of the parent |
| `DOCK_MAX` | 120 em, 40 lines | Upper bound on a stored dock size; the window may still force a dock to auto-hide |
| `CENTRE_MIN` | 30 em by 8 lines | The least the centre is given before docks yield ([Regions](#regions)) |
| `CLOSED_MAX`, `JUMPS_MAX`, `UNDO_MAX` | 20, 100, 50 | Bounds on the closed-panel list, the jump list and each of the undo and redo stacks |

Each region's root occupies its own `[0, EXTENT) × [0, EXTENT)`. A split
on its axis gives child `i` the interval `[start_i, start_{i+1})`, where
`start_i = s + floor(len · W_i / WEIGHT_TOTAL)`, `W_i` is the sum of the
weights before child `i`, and the last child ends at the parent's end.
The intervals tile the parent exactly, with no gaps or overlaps,
whatever the rounding. The smallest possible extent is
`EXTENT · (1/20)^8`, about 42 units, less at most 8 units of rounding,
so it is never zero. `len · W_i` is below `2^40 · 10^4 < 2^54`.

GPUI draws splits with flex ratios taken from the same weights, so the
pixel layout has the same adjacency as the integer geometry. A collapsed
group keeps its weight in the geometry and is drawn as a fixed strip,
with its expanded siblings sharing the rest by their weights, so
collapsing changes drawn sizes but not adjacency. Focus moves never read
pixels, and a window resize never changes which group is "left of"
which. kyubi sets no pixel minimum on panels (**proposed**), because a
pixel minimum could make the drawn layout diverge from the geometry. The
5 % weight floor is the only minimum inside a region; dock sizes are in
text units ([Regions](#regions)).

### Edit operations

Each operation is a pure function from `Layout` (the whole workspace) to
`Result<Layout, EditError>`. On error the workspace is unchanged. A tree
operation acts only inside the named group's region. D8's six operations
come first; the rest are **proposed** additions with the same
obligations. Four rules apply after every edit and are not repeated in
each row:

- **Zoom.** An edit that moves focus to a group other than the zoomed
  one, or opens or reveals a panel outside it, a preview included,
  clears the zoom (invariant 6).
- **Links.** Links are repaired, and a target link whose source now sits
  in its target group is cleared
  ([Navigation panels and links](#navigation-panels-and-links)).
- **Docks.** A dock whose last panel an edit removes is set to hidden,
  keeping its size. (Showing an empty dock on purpose is allowed; it
  draws its empty state.)
- **Undo.** An edit that changes a tree, the panel set, a dock's
  visibility or the links pushes the arrangement it replaced onto `undo`
  and clears `redo`. Consecutive `resize` steps of one split share one
  entry. Focus moves, `activate` and the queries push nothing.

| Operation | Semantics |
|---|---|
| `split(group, axis, side, panel)` | Places a new tab group holding the new `panel` before or after `group` along `axis`, in `group`'s region. If `group`'s parent is a split on `axis` with fewer than `MAX_CHILDREN` children, the new group becomes a sibling and takes half of `group`'s weight. If that half would fall below `MIN_WEIGHT`, the operation fails with `TooSmall`. Otherwise `group` is replaced by a new split `[group, new]` (or `[new, group]`) with weights 5000 and 5000, which fails with `DepthLimit` past `MAX_DEPTH`. Focus moves to the new group. |
| `close(panel)` | Removes `panel` from its tab group and records it at the front of `closed`. If it was active, the tab before it becomes active, or the one after it when it was first. If the group is now empty, the group is removed from its parent split and its weight goes to the preceding sibling, or to the following sibling when it was first. If the parent split is left with one child, that child is **promoted**: it takes the split's place in the grandparent, with the split's weight, or becomes `root`, and the split's slot is freed; a promoted tab group is expanded if it was collapsed. If focus was on the removed group, focus goes to the most recent live group of the same region in `mru`, else to the promoted node's first tab group. A dock whose last panel closes becomes empty and hidden, and focus goes to the most recent live group in `mru` that is not in a hidden dock, else the centre's first tab group; so no close shows a dock the user has hidden (B274). When the centre's last panel closes, a start panel takes its place. Closing a start panel that is the centre's only panel fails with `LastPanel`. A thread place whose group this removes is cleared. |
| `move(panel, dest)` | `dest` is `Into(group, index)`, `Beside(group, direction)` or `Region(region)`. The destination is resolved before removal and may be in another region. The panel is removed with `close`'s collapse rules and inserted at the destination with `insert` or `split` rules. `Region` inserts it as a new tab in that region's most recent group in `mru`, or makes it the single group of an empty dock and shows the dock. A navigation panel moved by `Region(Centre)` instead goes `Beside` the most recent centre group on the edge nearest the dock it came from (left dock: the left edge, and so on), so it does not cover the conversation; if that split fails, it becomes a tab as above. It keeps its `PanelId`, so `kyubi-ui` keeps its entity, scroll position and draft. A moved preview stops being a preview, and a moved thread panel loses its `opened_by` mark. When the destination would vanish in the collapse (moving a group's only panel beside that group), the result is `Ok` with the workspace unchanged. |
| `join_group(group, into, index)` | Moves every panel of `group`, in order, into `into` before the tab at `index`, in any region, as one edit. The tab that was active in `group` is active in `into`, which is focused. `group` is removed with `close`'s collapse rules, its previews and thread marks end, and links naming `group` move to `into`. A start panel in `into` is replaced. D102. |
| `swap(a, b)` | Exchanges two tab groups' positions in one region. Weights stay with the positions. `ctrl-w x` swaps the focused group with the next group of its region in reading order, or with the previous one when it is last. |
| `resize(split, i, delta)` | Moves `delta` weight from child `i + 1` to child `i` (negative `delta` moves it the other way), clamped so both stay at or above `MIN_WEIGHT`. The sum is unchanged. The keyboard uses `resize_toward(group, direction, step)`: it finds the nearest ancestor split on the matching axis in the group's region. In a side dock with no horizontal split above the group, a horizontal step changes the dock's width instead, and likewise height for the bottom dock, by `resize_dock`. |
| `focus_move(direction)` | Moves focus to the neighbouring tab group by the rule in [Directional focus](#directional-focus): inside the focused region, or across the region's edge into the adjacent region when nothing inside qualifies. It pushes the old focus onto `mru`. |
| `insert(panel, group, index)` | Opens a panel as a tab in an existing group and makes it active. |
| `activate(group, index)` | Makes a tab active. |
| `focus(group)` | Focuses a group directly, in any region (hint mode, the switcher, `workspace::FocusGroup`, the dock bindings). Focusing a group in a hidden dock shows the dock. A preview that gets focus stays one (D99). |
| `toggle_zoom(group)` | Sets or clears the workspace's `zoomed`. Zoom moves focus to `group` and hides every other group, docks included. |
| `equalize(region)` | Sets every split's weights in the focused region to `WEIGHT_TOTAL / n`, giving the remainder to the first children one unit each. Collapsed groups stay collapsed. |
| `rotate(group, forward)` | Rotates the children of `group`'s parent split by one position. Weights stay with the positions, as in `swap`. |
| `flip_axis(group)` | Changes the axis of `group`'s parent split, keeping its children and weights, the operation Zed's pane tree names `invert_axies` ([research/gpui.md](research/gpui.md) §12 records the name, not its behaviour). Fails with `NoSplit` when `group` is its region's root. |
| `close_others(group)` | Closes every panel of `group`'s region that is not in `group`, by `close`'s rules. Other regions are unchanged. |
| `close_group(group)`, `close_other_tabs(group)` | Close every panel of `group`, or every panel of `group` but its active one, by `close`'s rules. |
| `merge(group, into)` | Moves all of `group`'s panels, in order, after `into`'s active tab in the same region, removes `group` with `close`'s collapse rules, and focuses `into`. The tab that was active in `group` is active in `into`, as after `join_group` (**proposed**, [D331](architecture.md#decision-records)). A start panel is closed, not moved: one in `into` gives its place up, and when `group` holds it, `into`'s active tab stays. Links naming `group` move to `into`. |
| `split_out(panel, axis, side)` | Moves `panel` out of its group into a new group beside it, by `split`'s rules. Fails with `Alone` if it is the group's only panel. |
| `move_group(group, dest)` | Moves every panel of `group`, in order and keeping its active tab, as one new group at `Beside(target, direction)` or `Region(region)`, removing the old group with `close`'s collapse rules. Links between the moved panels and links naming the group follow it. |
| `collapse(group)`, `restore(group)` | Collapse a tab group to a strip, or expand it; only its collapsed flag changes, so its weight is kept. Collapsing the focused group also moves focus to the most recent other expanded group of its region in `mru`, else the first in reading order, because the focused group is never drawn as a strip. `collapse` fails with `LastExpanded` if its parent split would have no child left that is not a collapsed group, or if it is its region's only group. |
| `open(from, key, info, kind)` | Applies the rules in [Where an open lands](#where-an-open-lands) and returns the workspace with the plan carried out, plus the `PanelId` that was focused, revealed or created. `kind` is `Target`, `Preview`, `Beside(axis, side)` or `Thread`. `info` carries the new panel's role and account facts. A `Thread` open that makes the timeline's thread place sets its target link in the same edit ([D330](architecture.md#decision-records)). |
| `replace_context(panel, key, info)` | Send-as (`composer::SwitchAccount`). If a panel with `key` is already open, it is focused and nothing else changes. Otherwise a new panel with `key` takes `panel`'s place, in its group and at its tab index, `panel` closes, and every link `panel` was an end of, its thread place included, now names the new panel, which also takes over its preview or thread mark. Returns the new `PanelId`. |
| `open_in_place(panel, key, info)` | What a new-tab panel opens (D112). A new panel with `key` takes `panel`'s place, in its group and at its tab index, as its active tab, and its group is focused; `panel` goes without being recorded in `closed`. Links and marks naming `panel` move to the new panel as for `replace_context`. Unlike an `open` or `replace_context`, it makes the panel even when another panel shows `key`. When `panel` is the start panel, the new panel replaces it as an `insert` would. |
| `close_account(acct)` | Closes every panel whose `accounts` is `One(acct)`, by `close`'s rules, removes `acct`'s entries from `closed` and `jumps`, and empties `undo` and `redo`, so nothing brings a panel of the removed account back. `kyubi-ui` runs it in every window when an account is removed ([accounts-and-crypto.md](accounts-and-crypto.md#removing-an-account)). |
| `transfer(item, to, dest)` | Moves a panel, or a whole group with `move_group`'s rules, into another window's workspace at `dest`. Both workspaces are inputs and outputs. Each moved panel gets a fresh `PanelId` from the destination's counter, and the map from old to new IDs is returned so `kyubi-ui` can re-key the entities. Links between panels that move together are carried; every other link a moved panel is an end of is removed, and the result says when that cleared a thread place, for the status line. Both workspaces' `undo` and `redo` are cleared, because an undo entry could otherwise bring back a panel that now lives in the other window. Since 2026-12-07 the public edit is `transfer_within(item, to, dest, homes, window)`, which first asks whether every moved panel's account is at home in the destination window's profile and refuses with `OtherProfile` otherwise ([verification.md §1](verification.md#1-workspace-and-layout-tree), LT-44; D37). *Withdrawn on 2026-12-12 ([D79](architecture.md#decision-records)): a panel never moves between windows, and the core has neither edit.* |
| `focus_dock(dock)`, `toggle_dock_focus()` | `focus_dock` focuses the dock's first group in `mru`, else its first group in reading order, showing the dock if hidden. It fails with `EmptyDock` on a dock with no panels. The toggle goes from the centre to the dock whose group comes first in `mru`; with none in `mru`, to the first non-empty dock in the order left, right, bottom; with every dock empty it fails with `NoDock`. From a dock it goes back to the centre's first group in `mru`, else the centre's first in reading order. |
| `set_dock_visibility(dock, visibility)`, `resize_dock(dock, delta)` | Change a dock's visibility, or its size clamped to between its minimum and `DOCK_MAX`. Neither touches any tree. Hiding the dock that holds focus moves focus to the centre's most recent group. |
| `link(link)`, `unlink(link)`, `clear_links(panel)`, `clear_incoming(group)` | Edit the link graph. A `Target` link replaces its source's previous one and fails with `NotNavigation` unless the source is a navigation panel or a timeline (whose target is its thread place), and with `SelfTarget` when `to` is the group that holds the source. Changing a navigation panel's target ends its preview. A `Filter` link fails with `Cycle` when it would close a cycle and with `Incompatible` for a pair the views do not support, an account-list link to a one-account panel included. `space l f` on an existing filter link calls `unlink`. `clear_incoming` removes the target links that name `group` (`space l shift-c`). |
| `pin_preview(panel)` | Ends a panel's preview, or its thread mark (`panel::KeepOpen`). Nothing else but a move, a draft, a sent message, something done in a verification panel (D811) or a changed target link ends a preview (D99); with `interface.tabs.keep_previews = "when-asked"` only a move and a changed target link do (D960), and the mark is on each view beside a room, not on threads alone (D961). |
| `reopen_closed()` | Takes the front of `closed` and opens it again: open-existing first, else as a tab at its old index in its old group if that group is still live, else in the default target. Fails with `NothingClosed` when the list is empty. |
| `jump(back)`, `jump(forward)` | Walks `jumps`, which records each room, thread or space panel that receives focus, dropping the entries after `jump_at` as vim's jump list does. Back goes to the current entry when no tab group has it in front, and otherwise to the one before it; forward goes to the one after it. The entry's panel is focused when it is open. Otherwise a new panel takes the place of a preview, the first preview tab of the most recently focused centre group that holds one, and is the same navigation panel's preview; with no such preview it opens in the centre's most recent group (D205, both rules for back proposed). |
| `undo()`, `redo()` | Restore the arrangement on top of `undo` (or `redo`) and push the current one onto the other stack. Every restored node gets a generation higher than any its slot has had, so a `NodeId` the shell held before the restore never resolves to a restored node, and `next_panel` keeps its current value, so no `PanelId` is reused. Panels the restored arrangement lacks are closed; panels it brings back are re-created by `kyubi-ui` from the specs it keeps for every key an undo entry names. |

Queries, also in the core: `reading_order(region)` for `ctrl-w w` and
`workspace::FocusGroup`; `default_target(from)`;
`dock_extents(window_em, window_lines)`, which returns each dock's drawn
size and whether it is drawn as an overlay ([Regions](#regions));
`draw_state(group, window_em, window_lines)`, which says whether a group
is drawn hidden, as a strip or in full (the window size decides which
docks have yielded), and is never a strip or hidden for the focused
group; `swap_next(group)` for `ctrl-w x`; `filters_for(panel)`, the
driver selections a panel's filter is combined with; and `find(key)`,
which another window's switcher uses to mark a room "open in window N".
The loading functions `from_nested`, `normalize_weights`,
`restore_session`, `prune`, `shape_only` and `apply_layout` are in
[Persistence](#persistence) and
[Layout presets and saved layouts](#layout-presets-and-saved-layouts).

**Closing the last panel.** No region's tree is ever an empty tree: a
dock without panels has no tree at all, and the centre falls back to the
start panel. Closing the window is a separate action,
`workspace::CloseWindow`. The centre always has a start panel when
nothing else is open ([D29](architecture.md#decision-records), Q24).

### Directional focus

`focus_move(Right)` from the focused group F, with rectangle
`[x0, x1) × [y0, y1)` in its region's geometry:

1. The candidates are the tab groups C of the same region with
   `C.x0 == F.x1` whose vertical interval overlaps `[y0, y1)`.
2. Otherwise pick the candidate that appears first in `mru`. If none of
   them is in `mru`, pick the one with the largest overlap. If two tie,
   pick the one with the smallest `y0`.
3. If no group qualifies, F is on its region's right edge. Focus then
   steps into the adjacent region when there is one in that direction
   and it is not hidden (**proposed**; the core's `edge_step`). There is
   no wrap.
   - From the centre, `Left`, `Right` and `Down` lead to the left, right
     and bottom docks, and `Up` leads nowhere.
   - From the left dock `Right`, from the right dock `Left`, and from
     the bottom dock `Up` lead back to the centre.
   - A dock with no tree, or a hidden one, is not entered; focus stays.
     An auto-hide dock, or one yielded because the window is narrow, is
     entered and drawn.
   - In the region entered, the candidates are its groups on the facing
     edge: `x1 == EXTENT` in the left dock, `x0 == 0` in the right dock,
     `y0 == 0` in the bottom dock, and the matching edge of the centre.
     The rule in step 2 picks among them, with the smallest cross-axis
     start breaking a tie, since the two regions' geometries do not
     overlap.

The other directions are symmetric. Choosing by `mru` first means that
`ctrl-w l` then `ctrl-w h` returns to the group you came from, even when
the left side is split into several groups. A move between two centre
groups never stops in a dock, because step 3 runs only when the centre
has no candidate. The setting `controls.keyboard.focus_enters_docks`
(proposed default `true`) turns step 3 off, so focus stays at a region's
edge.

Collapsed groups are candidates like any other. Focusing one draws it in
full at its weight until focus leaves it, when it is drawn as a strip
again; its collapsed flag does not change
([Panel chrome and empty states](#panel-chrome-and-empty-states)). So
the focused group is always on screen in full: never a strip, never in a
hidden dock, and never behind a zoom (invariant 6). The focused panel's
content is visible whenever receipts may be sent from it
([Focus rules](#focus-rules)).

**Reading order** (for `ctrl-w w` and `workspace::FocusGroup`) is the
order of a region's tab groups by `y0`, then by `x0`, on the same
geometry (**proposed**).

Proof obligations for [verification.md](verification.md):

- Geometry: the children's rectangles tile their parent exactly, and
  every tab group's rectangle is non-empty under the constants above.
- Edits: each operation maps a well-formed workspace to a well-formed
  workspace, and the multiset of live `PanelId`s changes exactly as the
  operation says (`close` removes one, `insert`, `split` and an `open`
  that creates add one, `replace_context` and `open_in_place` swap one
  for one, `transfer` moves one panel or one group's panels between two
  workspaces, `close_group`, `close_other_tabs` and `close_account`
  remove exactly the panels they name, `undo` and `redo` give the
  restored arrangement's set, the rest preserve it).
- Regions (D17): every panel lives in exactly one region and one tab
  group; moves between regions lose no panel; `equalize`, `rotate`,
  `close_others` and `focus_move` with focus in the centre leave every
  dock unchanged; filter links have no cycles; and no link dangles after
  any edit, by the repair rule, nor names its own source's group.
- Opening: `open` never creates a panel whose `ContextKey` is already
  open in the workspace; `open_in_place`, what a new-tab panel opens, is
  the one edit that does so on purpose (D112, LT-57), and since D105 the
  split keys open a new-tab panel, not a second view. The group an
  `open` lands in is a dock group only when it is in the dock that holds
  the group an explicit target link of the opening panel names; and an
  open of kind `Preview` never moves focus.
- Focus: if `F.x1 < EXTENT`, at least one candidate exists for `Right`
  inside F's region (likewise for the other directions); `focus_move` is
  deterministic and leaves the region only by step 3; and the focused
  group is drawn in full after every edit.
- Load: `Layout::from_nested` (below) returns a workspace only if it is
  well-formed, and the lenient loaders return well-formed workspaces
  whatever their input.

### Zoom

**Proposed.** While `zoomed` is set, `kyubi-ui` draws only that tab
group, full size, and shows a "zoomed" badge in its tab bar. Every other
group, the docks included, is hidden, and their entities stay alive.
Focus is always the zoomed group (invariant 6), so no keystroke reaches
an undrawn panel and no receipt is sent from one. Any edit that would
focus or reveal another group clears the zoom first: `toggle_zoom`,
`focus_move`, `focus` (`ctrl-w w`, `ctrl-w p`, `workspace::FocusGroup`,
hint mode), the dock focus operations, `split`, `move`, an open that
lands in or reveals another group, open-existing included, and closing
the zoomed group. Opening a room from the switcher while zoomed opens it
as a tab in the zoomed group when it is not open elsewhere.

### Persistence

**Proposed.** Persistence lives in `kyubi-ui`. The serialized form is
nested, not an arena, so files are readable:

```jsonc
{
  "version": 1,
  "regions": {
    "left": { "visibility": "shown", "size": 28,
      "root": { "split": { "axis": "vertical", "children": [
        { "weight": 3500, "node": { "tabs": { "active": 0, "panels": [
          { "view": "account_list" } ] } } },
        { "weight": 6500, "node": { "tabs": { "active": 0, "panels": [
          { "view": "room_list", "accounts": "all" } ] } } }
      ] } } },
    "centre": {
      "root": { "tabs": { "active": 0, "panels": [
        { "view": "timeline", "account": "acct-…", "room": "!…" } ] } } },
    "right":  { "visibility": "hidden", "size": 32 },   // no "root": an empty dock
    "bottom": { "visibility": "hidden", "size": 12 }
  },
  // A panel is named by its region, the child indices to its tab group, and its tab index.
  "links": {
    "filters": [ { "driver": ["left", [0], 0], "driven": ["left", [1], 0] } ],
    "targets": []                                 // empty: every navigation panel uses the default
  },
  "focus": ["centre", []],                        // region and path to the focused tab group
  "mru": [ ["centre", []], ["left", [1]] ]        // focus history, most recent first; optional
}
```

- **Loading.** `kyubi-ui` parses the file into a plain nested value,
  interns each panel's context into a `ContextKey`, and hands it to the
  core. Every decision about the value is the core's (D15):
  - `normalize_weights` scales each split's weights, which a file may
    write as any positive integers ("1" and "2" for a one-third split),
    to sum to `WEIGHT_TOTAL` by the largest-remainder method. The result
    must still give every child at least `MIN_WEIGHT`. A file written by
    kyubi already sums to `WEIGHT_TOTAL` and is unchanged by it.
  - `Layout::from_nested` is strict: it returns a workspace only if the
    value is well-formed (weights in range and summing to
    `WEIGHT_TOTAL`, depth, non-empty groups, dock sizes in range, links
    whose ends exist, no filter cycle, no self-target).
  - `restore_session(nested, fallback)` is what the session uses. It
    checks the regions in order (centre, left, right, bottom), each
    together with the regions already accepted, loads each region that
    passes as written, and replaces each region that fails with the same
    region of `fallback`, the `classic` preset. Checking in order rather
    than each region alone is what makes the merge well formed: a thread
    mark between two regions, or the node limit, is a property of the
    pair, not of either region (2026-11-30, LT-37 in
    [verification.md](verification.md#1-workspace-and-layout-tree)).
    Links with an end in a replaced region are dropped. Focus and `mru`
    entries that pointed into it are dropped too, and focus falls back
    to the first remaining `mru` entry that is not in a hidden dock,
    else the centre's first group; the group it falls to heads `mru`. It
    returns the workspace and a report: which case was taken (as
    written, merged, merged without links and focus history, the
    fallback alone, or a start panel), the rejected regions with their
    reasons, and the indices of the dropped links, focus history entries
    and thread marks, and whether focus was dropped. A missing `mru`
    means `[focus]` followed by each region's groups in reading order,
    centre first.
  - Values that are out of range are never silently repaired: a region
    is either loaded as written or replaced, and every replacement is a
    diagnostic in the log viewer.
- **A rejected file is kept.** Before the first save after a load whose
  report is not "as written", `kyubi-ui` renames the file to
  `windows.enc.rejected-N`, with the next free `N`, and the log viewer
  names it, so the next debounced save does not overwrite the only copy
  of the session. At most three such files are kept, the oldest deleted
  first. They name contexts as the session file does and are sealed like
  it ([D32](architecture.md#decision-records)). A saved layout that does
  not load as written is refused with the reason, and the current
  workspace is kept
  ([Layout presets and saved layouts](#layout-presets-and-saved-layouts)).
- **Unknown views and missing contexts.** A panel spec whose view kind
  is not registered, for example because its feature module is compiled
  out or disabled, loads as an "unavailable view" placeholder that keeps
  the spec. Re-enabling the module restores the panel. A spec that names
  an `acct-id` not in the registry or not at home in the window's
  profile, or a room its account no longer has, is dropped as `close`
  drops a panel, and the rest loads
  ([D110](architecture.md#decision-records), Q267). It is never rebound
  to another account.
- **What is not saved.** Zoom, the closed-panel list, the jump list and
  the undo history live only for the session. Everything on screen is
  saved, previews included (D110). A thread panel's `Thread` mark is
  saved as an `"opened_by"` path to its timeline, and a preview's mark
  as a `"preview_of"` path to its navigation panel, so after a restart
  the next `t`, or the next preview, still replaces it.
- **Per-window session.** Each window's layout, `mru` and profile name
  are saved, debounced, after every edit and at exit. At startup each
  window reopens with its last layout
  ([architecture.md](architecture.md#data-flow)), in
  `<data>/session/windows.enc`
  ([architecture.md](architecture.md#on-disk-layout)). The file names
  `acct-id`s and room IDs, and D14's keys are per account while a window
  spans accounts. It is sealed under the installation's state key, which
  spans accounts ([D32](architecture.md#decision-records)). A window
  opened with `workspace::NewWindow` gets the opener's profile and the
  `classic` preset, so it is usable on its own. For a profile view the
  file names a user ID too.
- **Saved layouts.** `workspace::SaveLayout` saves the current window's
  workspace (regions, trees, dock sizes and visibility, links) under a
  name, and `workspace::OpenLayout` replaces the current window's
  workspace with a saved one or a preset
  ([Layout presets and saved layouts](#layout-presets-and-saved-layouts)).
  They live in the `"layouts"` list of their profile's entry in
  `session/windows.enc`, each with its name and in the form of the
  window's own layout ([D480](architecture.md#decision-records); until
  then they were designed as plain files under `<config>`). Another
  profile's list is neither shown nor changed. There are two forms, and
  the core's `shape_only` computes the second.
  - *With its rooms*, the default, keeps every context.
  - *The arrangement only* keeps view kinds, weights, dock sizes and
    links. It drops each panel with a room, thread or space context and
    the links that ended at it. A centre group left with no panel keeps
    one start panel, and a dock group left with none is removed.
  - An account that leaves the profile takes its panels out of all of
    them at once.
- **Commands that had not ended** are in the `"tasks"` list of their
  profile's entry (D682, [Tasks](#tasks)): the account, what is done
  with its reason, and each person or room with how far it is. They are
  written at each request, not a second after the last change as the
  layout is.
- **Drafts and scroll positions** are not part of the layout. Drafts are
  stored with the account's encrypted data, one per context
  ([The composer](#the-composer);
  [privacy-and-security.md](privacy-and-security.md#at-rest)).

*Built, 2026-12-18, the per-window session (D110), reworked the same day
after its shell review (D90), and again on 2026-12-19 after the
re-review; one entry per profile, with each timeline's member list and
each account's navigator, built 2026-12-20 (D118); the window's size,
place and state, built 2026-12-20 (D121).* The file form is `kyubi-ui`'s
`workspace::session_file`. Which panel is shown, kept, waits or is
dropped, and when saving is on, are plain functions in
`workspace::session_plan`, tested on their own until they move into the
core ([TODO.md](../TODO.md), "Saved window layouts"). The sealed file,
its rejected copies, its one writer and the actor commands that turn
room and thread keys into Matrix IDs and back are in `kyubi-matrix`
(`storage::windows`, `account::layouts`, `account::saved`). Where it
differs from the above:

- **The form.** The top level is `{ "version": 1, "windows": [ … ] }`,
  one entry per profile (D118). A window entry holds the example's
  `regions`, `links`, `focus` and `mru`, `"profile"`, the profile's
  name, left out for the default profile, and `"navigator"`, one entry
  per account of the window that has something to keep: `"account"` (its
  `acct-id`), `"folded"` (the room IDs of the spaces folded in its
  tree), and for the account the navigator browses, `"browsed": true`
  and `"space"` (the room ID of the space tab it browses) or
  `"direct": true` (the tab of direct messages), both left out for the
  rooms outside any space. A panel holds `"view"` (its snapshot name),
  `"role"` (`start`, `navigation`, `timeline` or `other`), `"account"`
  (an `acct-id`), `"room"`, `"thread"` (the root's event ID), its mark
  as `"opened_by"` or `"preview_of"`, and for a timeline whose member
  list is shown at its side, `"members": true`, and for a pinned tab
  `"pinned": true` (D963). The member list and the navigator are view
  state, not the layout tree's, so they stay out of the core's
  description and the file carries them beside the panel or account they
  belong to. The role lets a build that lacks the view still load the
  panel with the role its marks and links need; a file without it takes
  the role from the marks and links that name the panel. A navigation
  panel's account set is not written: the built navigator spans every
  account, and `"accounts": "all"` is not read. The fields this build
  does not read of every panel it restores, whether made as it is, kept
  as a placeholder or shown again after its account answered, are
  written back unchanged, and so is every other profile's entry. Fields
  it does not read above panel level (of a window entry, a navigator
  entry, a region, a group of tabs, a split or a split's child) are not
  kept: a save writes those entries from what this build knows.
- **Per profile** (D118). A window reads the entry of its own profile,
  the one whose `"profile"` names it, or names none for the default
  profile, and a save writes over that entry alone, in its place; every
  other profile's entry is written back as it was read, whatever it
  holds. Of two entries of one profile the first is read; the later ones
  can never be read, so they are not written back, and the file is set
  aside (`not_as_written`) before the first save, so they survive in the
  copy. A profile with no entry starts from the `classic` preset, and
  its first save adds its entry. Each active profile has its own
  workspace, which saves to its own entry, and a switch changes which
  one the window shows ([D240](architecture.md#decision-records),
  [Profiles in the window](#profiles-in-the-window)).
- **What is open** (D118). A timeline saved with its member list shown
  shows it again when its placeholder is shown, after its account
  answered; one saved hidden stays hidden. Placeholders of one room that
  differ in their member list do not share a context. Each account's
  navigator entry is read for the accounts here and at home in the
  window's profile, and held until that account answers, through the
  same question as its panels: the spaces it still has fold again, and
  the navigator browses the saved account and space, unless the user
  moved the navigator since the restore. A space it no longer has is
  dropped: unfolded, and not browsed (the account is browsed outside any
  space); so is a space it has that is no longer one of its tabs, as the
  core's `kept_tab_after` says (RL-14), such as one that became a
  subspace. An answer that comes before the account's spaces waits for
  them (RL-16, B464). A browsing whose account went away before its
  answer browses nothing. An entry of an account that is gone is not
  read, and a save writes entries only for the accounts here, so a
  removed account's entry goes with it. The docks' visibility is part of
  the layout and was saved before (D110); nothing at start, at an
  account's start or answer, or when the navigator browses changes it
  after a restore.
- **What the core is asked, and when.** The registry's rows are listed
  before any account's keys are read, so a keyring that waits for the
  user does not hold the restore back; each account's user ID and its
  real state come after its keys are read. Once the rows are listed, in
  the same turn and before the user can edit, the entry of the window's
  profile goes through `normalize_weights` and then
  `restore_session_within`, the checked loader, with the window's
  profile, the registry's homes and the list of panels the core drops:
  those whose `acct-id` is not in the registry. Every room and thread
  panel of an account that is here loads as a placeholder with its
  view's role and its account, holding its file entry. Then each account
  with such a panel is asked, through its own actor alone, which of
  those rooms and threads it still has (D11), and each answer is taken
  on its own as it comes. An actor answers only once its room list is
  complete in this run: the room list service running, and the store
  holding at least the server's count of every room (matrix-sdk-ui
  0.20.0 keeps the list's own loading state private). A store that held
  rooms before the run may reach the count sooner; the rooms a saved
  layout names were in it then. Until then it holds the question, and
  every question held is answered once, at that moment, so a room a sync
  has not listed yet is never called gone. An answer that names fewer
  rooms than were asked leaves the rest waiting; it never closes them.
  Placeholders of the same room, view and account, as a room split in
  two panels, share one context and one entry, and are shown or closed
  together. A panel whose room the account has is shown under the same
  panel and context: the shell moves the placeholder's context to the
  view's table and asks the actor for what it shows, and the core is not
  called, so focus, the layout's revision and undo are unchanged. A
  panel whose room the account no longer has (not joined, invited or
  knocked, or the ID does not parse) is closed through the core's
  `close`, which records it in the closed-panel list and undo as any
  close does ([TODO.md](../TODO.md), "Saved window layouts", for a drop
  that records nothing); focus moves only if it was on that panel. Each
  save asks `describe`. The core cannot give a panel another context, so
  a room the user opens while its placeholder waits gets a context of
  its own, and once the answer comes two panels show the room. Every
  lookup of a room's context gives the lowest key a panel shows, so a
  later open of the room focuses one of them and makes nothing.
- **Kept as written.** A panel whose view this build does not have, a
  room or thread panel whose account has not answered, and a panel this
  build cannot open again from the file show an "unavailable view"
  placeholder. It keeps the file's entry, and every save writes it back
  unchanged, with its marks, so the panel returns once the view exists
  or the account answers. It names its account, if that account is here,
  so the account's removal or move to another profile closes it as it
  closes the account's other panels. A panel shown again is saved with
  the IDs it was restored from, so a save after a restore, the one at
  quit included, never writes a room panel with less than it was read
  with. An account that drops the question (paused, locked, stopped) is
  asked again when it next syncs; one that is offline holds it, and its
  panels wait, until a sync completes its room list. A waiting panel
  closed and brought back (reopened, or by a jump) after its account
  answered is asked about again.
- **Threads.** A thread panel or thread list whose account has the room
  while the threads feature is off for it waits, and is shown when the
  feature comes on for that account.
- **When it is saved.** No save is made before the file is read, so the
  layout a window starts with never overwrites it. After an edit, and
  after a fold, a browse of another account or space, or a member list
  shown or hidden (D118), the save waits one second for the next one,
  and asks the actors for the names it lacks. The window also saves when
  it closes (its close button or Alt+F4) and at quit, with the names
  already known, since GPUI gives quit handlers 200 ms; a panel opened
  in this run whose room was never named is saved without it and kept as
  a placeholder at the next start. Every write goes through the account
  manager's one writer, in the order asked: a write that a later one has
  replaced before it runs is skipped, so an older layout never lands
  after a newer one. A set-aside and the save after it are queued in the
  same turn, so no save, the one at quit included, lands before the
  set-aside; if the set-aside fails, the writer refuses every later
  write and saving stops for the run.
- **The window's size, place and state** (D121). Each profile's entry
  holds `"window"`: `"state"` (`windowed`, `maximized` or
  `full_screen`), `"x"`, `"y"`, `"width"` and `"height"`, the bounds the
  window returns to when it is no longer maximized or full screen, in
  logical pixels as GPUI reports them (across all displays on Windows
  and Linux, relative to the window's display on macOS), and
  `"display"`, the uuid the system gives the display it was on, left out
  when there is none. A file without `"window"` loads as before and the
  window opens at the default size, centred. Moving, resizing,
  maximizing or going full screen schedules the save as an edit does;
  the window's bounds are read only when that save runs, when the window
  closes and at quit, and only while the window is visible, so a
  minimized window (which GPUI on Windows reports at its minimized place
  before it reports it hidden) saves the state and bounds it had before.
  The entry is read before the window opens, in the same read that
  restores the layout, and the window opens in its saved state, at its
  saved bounds, on its saved display, so it does not jump after it
  appears. The bounds are kept while a current display shows at least
  120 by 36 pixels of the window bar: the saved display if it does, else
  the one holding the window's centre, else the one showing the most of
  the bar. Otherwise the window is centred on the main display at its
  saved size shrunk to fit that display, and the log says so
  (`LAYOUT_WINDOW_PLACED`, with the state and whether it was moved,
  never a coordinate or a display). Saved bounds smaller than that strip
  open at the default. These rules are the pure function
  `workspace::window_place::place`, with Kani harnesses, until it moves
  into the core ([TODO.md](../TODO.md), "Saved window layouts"). A
  window opened by automation hidden or minimized
  (`WindowPresence::Background` or `Minimized`) opens at the default
  size and place and writes back the geometry it read, so it never
  replaces a shown window's. A profile switch leaves a shown window
  where it is: the next save writes its geometry into the new profile's
  entry, and the old profile's entry keeps the geometry last read.
- **No restore and no saving.** When the registry could not be listed or
  was set aside at start, when the accounts were already listed once in
  this run (a second listing gives no answer), or the file could not be
  read for a reason other than its seal (an I/O error, which may pass),
  the window is neither restored nor saved in this run, and the log says
  why (`LAYOUT_SAVE_SKIPPED`).
- **Space browsers** are saved with their space's room ID and come back
  as room panels do, once the account has answered that it still has the
  space and the spaces feature is on for it
  ([D490](architecture.md#decision-records)). One of a space that the
  account is not in names no space in the file and is left out.
- **Not rebuilt.** Single-event panels and source panels are saved by
  view and account only and are left out of a restore (D268).
- **Rejected files.** The file is set aside as `windows.enc.rejected-N`,
  numbered after the highest copy there, the three newest kept, when it
  does not open (`unreadable`), does not parse (`unparsed`; an entry of
  another profile is not parsed, and when only the window's own entry
  does not parse, the others are written back around its new one), or
  loads with a panel dropped, a region replaced, or a second entry of
  the window's profile left out (`not_as_written`). A file whose panels
  are only kept, closed by an account's answer, or dropped because their
  account is no longer in the registry, is not set aside: a removed
  account's panels have nothing to keep, and a copy would bring its room
  IDs back. The log names the reason, never the file's contents. When an
  account's removal finishes, every rejected copy is deleted, since a
  copy may name its rooms; `windows.enc` loses the account's panels with
  the next save.

### Reconcile into GPUI entities

`kyubi-ui`'s `Workspace` entity owns the core's `Layout` value, a
version counter, and a map
`PanelId → PanelEntry { spec, view: AnyView }`. **Decided (D8):** it
reconciles the trees into GPUI entities each frame they change.
**Proposed** mechanics:

1. An action handler calls a core edit. On `Ok`, it bumps the version
   and compares the live `PanelId`s with the map. It creates entities
   for new panels from their specs through `kyubi-ui`'s registry of view
   kinds. It releases removed ones after the view's `on_close` hook has
   saved its draft. Then it calls `cx.notify()`.
2. While `zoomed` is set, `render` draws that tab group alone over the
   whole window, wherever its region, and walks no region's tree;
   `dock_extents` then draws no dock ([Zoom](#zoom)). Otherwise `render`
   asks the core's `dock_extents` which docks are drawn and at what
   size, converts their text units to pixels, and lays out the shown
   side docks at full height, the bottom dock between them and the
   centre in the rest. Auto-hide and overlaid docks are drawn over the
   centre's edge only while the workspace's `focus` is in them. Then it
   walks each drawn region's tree from `root`. A split becomes a flex
   row or column whose children have `flex_grow` set to their weights,
   with a divider element between them; a child that the core's
   `draw_state` reports as a strip gets a fixed strip instead. A tab
   group becomes a tab bar plus the active panel's view. Inactive panels
   and the panels of hidden docks keep their entities but are not drawn.
3. Every element ID derives from the region and a `NodeId`, or from a
   `PanelId`, so IDs are stable across frames, which accessibility needs
   ([Accessibility](#accessibility)).

Dragging a divider with the mouse makes one `resize` edit for each move
of the pointer, so the groups follow it
([D161](architecture.md#decision-records)). Each edit's weight delta is
worked out from where the split is drawn in that frame, never from where
the drag began, and rounded to an integer. Dragging a dock's inner edge
does the same in whole text units with `resize_dock`, and stops before
the dock, or another, would no longer fit beside the centre and yield.
The conversions are floating-point pixel geometry, one of D15's
exceptions. The clamping is the core's. The core workspace stays the
only source of truth. The part of a divider that takes the pointer is 7
pixels wide and of a dock's edge 5, wider than the line drawn, and it
shows a line in the accent colour while the pointer is on it.

### What gpui-component's dock is and is not used for

kyubi's docks (D17) share a name and a rough shape with this widget, not
its code. The data model is in `gpui-base` 0.11.0: a pure-data
`PaneTree` with `Split` and `Tabs` containers, edits that return
`EditResult`, and a `DockArea` that projects the tree into entities, a
centre plus left, right and bottom docks. Its sizes are
`Vec<Option<Pixels>>` (`src/dock/dock_area.rs`,
`src/dock/layout/edit.rs`). gpui-base's dock declares no actions.
`gpui-component` 0.11.0 re-exports those types from its `dock` module
and declares the only dock actions, `dock::ToggleZoom` and
`dock::ClosePanel` (`actions!` in `src/dock/mod.rs`), and neither crate
binds them to any key ([research/gpui.md](research/gpui.md) §11.1; the
0.11.0 sources of both crates, checked against their crates.io checksums
and read 2026-11-29).

- **Not used for:** the regions, layout data, edits, sizes, focus, links
  or persistence. `DockArea`, `PaneTree` and `DockAreaState` are not the
  source of truth (D8, D17). Pixel sizes would break both the integer
  geometry and the text-unit dock sizes, and the tree is not verified.
- **Used for (proposed):** stateless presentation pieces that take
  kyubi's data as input: the tab-bar and tab components, `Kbd` for
  shortcut hints, and panel chrome where it can be rendered without a
  `DockArea`. If one of these cannot be used without the dock's state,
  kyubi writes its own.
- **Read for design:** `gpui-base`'s tree and normalization are
  Apache-2.0 and are a useful reference for the reconcile step (D21
  allows vendoring with its notice and a recorded origin; nothing is
  planned).

### Profiles in the window

**Proposed** ([D240, D241, D242](architecture.md#decision-records)), for
the accepted D134; built 2026-12-22 (`kyubi-ui` `stage.rs`). A window
shows one profile at a time. The title bar names it between the app's
name and the palette's field, as a chip: its label on a tint of the
profile's identity colour, with a border and text of that colour
([D494](architecture.md#decision-records)). A dot on the chip says that
a profile in the background has an unread mention. Clicking the chip, or
`profile::OpenSwitcher` by its key or from the palette, opens the
**profile switcher** under it; the same again, `escape` or a press
elsewhere closes it.

The menu of Kyubi's icon in the taskbar has the entry "Choose a profile"
([D1340, D1341](architecture.md#decision-records)). It opens Kyubi at
the switcher with no profile connected, where a plain start would
connect the one shown last. While Kyubi runs, it brings the window to
the front with the switcher open. Windows shows the entry in the icon's
jump list, and a Linux desktop in the icon's menu in its dock and
launcher, both also while Kyubi does not run. On macOS the Dock shows it
only while Kyubi runs. The entry names no profile.

The switcher lists every profile with its colour, its label, how many
accounts it has and what it is doing: shown, running in the background
(with its unread count, which only an active profile has), disconnecting
or not connected. Typing filters. `enter` or a click switches: an active
profile's workspace is shown as it was left, and one that is not active
is activated first, which connects its accounts. The row says "Connects
3 accounts" before that is chosen, because nothing else tells the user
that choosing it reaches a server, and "Same internet address as Work"
when the choice would show one address to the servers of two profiles
([Q415](open-questions.md#for-the-user)).

| Action | Key | What it does |
|---|---|---|
| `profile::OpenSwitcher` | `secondary-shift-s`, `space w p`; click the chip | opens the switcher |
| `profile::Choose` | none; "Choose a profile" in the menu of the taskbar's icon, and the palette | brings the window to the front with the switcher open; one that is open stays so |
| `profile::Switch {name, disconnect}` | `enter` or click in the switcher | shows the profile, activating it if needed; `disconnect` names the profiles the user agreed to disconnect for it |
| `profile::Next` / `profile::Previous` | `secondary-shift-pagedown` / `secondary-shift-pageup`, `space w ]` / `space w [` | shows the next or previous active profile; never activates one |
| `profile::Unload {name}` | `ctrl-d` in the switcher; the cross on the row, and "Disconnect" in the chip's right-click menu | disconnects the profile and closes its stores; asks first while something is still being sent. For a profile that waits: it is not connected any more |
| `profile::ConnectNow {name, agreed}` | `ctrl-enter` in the switcher; the button on the row of a profile that waits, and the palette | connects it without the rest of its wait, once the user agreed |
| `profile::Create` | the switcher's last row, "New profile" | asks for a name, then shows the new profile, empty |
| `profile::Rename {name, label}` | `f2` in the switcher; the pencil on the row, and the chip's right-click menu | asks for a name and renames the profile, its folder included; one that is connected disconnects for it and connects again |
| `profile::Delete {name}` | `ctrl-shift-d` in the switcher; the bin on the row, and "Delete profile" in the chip's right-click menu | asks what becomes of each account, then deletes the profile |
| `profile::ConfirmKeyLoss` | `ctrl-enter` in the switcher while it warns; the last row | deletes the profile although accounts that are signed out may lose their encrypted history |
| `profile::MoveAccount {account, to, new}` | `m` in the account manager; "Move to another profile" in the right-click menu of an account on the rail | asks for the profile, or makes a new one, and moves the account there |

All of them are in the palette, which also offers each profile by what
it is called. The keys with a letter alone are in the `kyubi` preset and
with [Vim keys](#vim-keys), as everywhere.

When the profile shown is disconnected, the window shows the active
profile shown most recently before it. With none, or at a launch that
asks, the list of profiles fills the window and nothing is connected.

**Profiles that never run together**
([D596](architecture.md#decision-records), `privacy.timing.apart`; built
2026-12-25, `kyubi-ui` `stage/apart.rs`). Choosing a profile while
another of its group runs asks in the switcher first: it names the
profiles that would be disconnected and says how long the wait after
that is. `enter` or the button agrees, `escape` or "Cancel" changes
nothing. The profile chosen then waits, first until the other has ended
and then a random time. Its row says "Waits until the other profile has
ended" or "Connects in about 12 minutes", and has a button that connects
it now, which asks and says what that gives away, and one that ends the
wait. When the time has come the profile connects behind the one that is
shown, or in the window where none is, and the status line says so. Only
one profile waits: asking for another ends the first wish, and the
status line says that too. If the other profile can't be disconnected,
because something is still being sent, the wait ends and the status line
gives the reason.

**Moving an account** ([D242](architecture.md#decision-records)). The
switcher opens as "Move @alice:example.org to", without the profile the
account is in, and says that its open rooms close and that whoever saw
it beside the others can still link them. The window stays on the
profile it left. When the other profile is connected the account
connects there at once, and otherwise when that profile does, which the
status line says.

**Renaming a profile** ([D243](architecture.md#decision-records)). The
form holds the present name and says, for a connected profile, that its
accounts disconnect and connect again if its folder's name changes. A
profile that was shown is shown again, and one in the background goes
back there. It stays in the groups of profiles that never run together;
if another of its group waits to be connected, the renamed one stays
disconnected for it, and the status line says so.

**Deleting a profile** ([D244](architecture.md#decision-records)). The
switcher opens as "Delete Work", with a row for each of its accounts and
"Delete profile" after them. A row says what becomes of the account:
"Choose what happens to it", "Moves to Home" or "Signed out and removed
from this computer". `enter` or a click on it lists the other profiles,
and "Sign out and remove" after them, which a profile that is not
connected offers as "Connect Work to sign it out". An account whose keys
would be lost says so on its row. "Delete profile" does nothing until
every account has its row settled, and says how many are left; where
keys would be lost it says for which accounts, and a second row, "Delete
profile and lose that history" (`ctrl-enter`), is the answer. A profile
without accounts has the last row alone. `escape` goes back to the list,
and nothing has happened. While it runs the rows say what is being done.
A deletion asked for in the list goes back to it when the profile is
gone; one of the profile shown closes the switcher when that
disconnects, and the status line says how it ended.

A notification from a profile in the background names no profile, and
choosing it switches to that profile first. The log viewer shows the
whole process's log in every profile, with each record's account by the
start of its `acct-id` (D155): it is where a fault that spans profiles
is found.

**For assistive tools and automation.** The switcher is a `Dialog`,
`kyubi.switcher`, with the field `kyubi.switcher.query` and a `ListBox`
whose options are `kyubi.switcher.profile.<n>` and `kyubi.switcher.new`;
a row's buttons are `kyubi.switcher.rename.<n>`,
`kyubi.switcher.delete.<n>`, `kyubi.switcher.unload.<n>` and, while the
profile waits, `kyubi.switcher.now.<n>`. An account of a profile being
deleted is `kyubi.switcher.account.<k>` by its place from 1, and the
last rows are `kyubi.switcher.remove`, `kyubi.switcher.delete` and
`kyubi.switcher.lose_history`. The answers of a question are
`kyubi.switcher.no` and `kyubi.switcher.yes`, and the chip is
`kyubi.bar.profile`. `<n>` is the profile's number in this process: no
ID and no snapshot has its name in it
([The semantic snapshot](testing-and-automation.md#the-semantic-snapshot)).

## Views

The catalogue of view kinds. "Context" is what a panel of that view
needs before it can open. "Key context" is the GPUI key-context
identifier it pushes, which the keymap matches.

Feature modules may not depend on `kyubi-ui`'s internals, yet the thread
view is a timeline plus a composer. The crate map settles this
([architecture.md](architecture.md#crate-map)): the thread panel, thread
list and space browser views are hosted in `kyubi-ui`, because they need
its timeline, composer and list components, and the threads and spaces
modules' gates enable them. Such a view is available only while its
module is active and its gate is open for the panel's context. The
module contributes the actions, bindings, settings, gate and data wiring
([features-and-mscs.md](features-and-mscs.md) owns the trait).

| View | Key context | Context it needs | Data source | Provided by | Navigation panel |
|---|---|---|---|---|---|
| Account list | `AccountList` | none | the account registry and each account actor's status | `kyubi-ui` | yes; drives account filters |
| Navigator | `Navigator` | The window's accounts; it browses one at a time ([D38](architecture.md#decision-records)) | per account: `SpaceService` for the space tabs, and a second view of `RoomListService::all_rooms()` under an SDK filter for the chosen tab ([Navigator](#navigator)) | `kyubi-ui` (built M3, 2026-12-01) | yes |
| Room list | `RoomList` | A set of accounts (all, or one) | `RoomListService::all_rooms()` per account; order, account filter and the folding of shared rooms are `kyubi-core` decisions ([accounts-and-crypto.md](accounts-and-crypto.md#the-merged-room-list)) | `kyubi-ui` | yes |
| Timeline | `Timeline` | (account, room) | `Timeline` with `TimelineFocus::Live` | `kyubi-ui` | |
| Thread | `ThreadPanel` around `Timeline` | (account, room) plus the thread root event | `TimelineFocus::Thread { thread_id }` | `kyubi-ui`, enabled by `kyubi-feature-threads` | |
| Thread list | `ThreadList` | (account, room) | `ThreadListService` | `kyubi-ui`, enabled by `kyubi-feature-threads` | yes |
| Event source | `EventSource` | (account, room) plus the row | the row's `RowSource` in the account's mirror of the room's timeline, or the one the panel took when it opened; built 2026-12-13 ([features-and-mscs.md](features-and-mscs.md#the-generic-fallback-and-view-source)) | `kyubi-ui` | |
| Members | `Members` | (account, room) | room membership, as a `uniform_list`, followed through the panel's account; built 2026-12-07, one membership at a time in the core's order under a filter ([below](#views)) | `kyubi-ui` | yes; opens the DM with a member, or offers `room::StartDm` when there is none (built 2026-12-13) |
| Manage | `Manage` | (account, room) | what a room or a space is set to, from its state, followed through the panel's account ([D471](architecture.md#decision-records)); built 2026-12-22 ([below](#manage-view)) | `kyubi-ui` | no |
| Several rooms | `SeveralRooms` | (account, rooms) | what several rooms and spaces are set to, from their state or from Kyubi's own settings, and one change for all of them ([D1020, D1021](architecture.md#decision-records)); built 2026-12-26 ([below](#several-rooms-view)) | `kyubi-ui` | no |
| Space browser | `SpaceBrowser` | (account, space), or all accounts merged by space ID; as built (2026-12-03), (account, space) only | `SpaceRoomList` per browser, paged under the core's `HierarchyPermit` ([Space browser](#spacebrowser)) | `kyubi-ui`, enabled by `kyubi-feature-spaces` (built 2026-12-03) | yes; opens joined rooms |
| Room info | `RoomInfo` | (account, room) | the account's own store, followed through its actor; built 2026-12-22 ([Room info](#room-info), D362) | `kyubi-ui` | yes; opens the members and the search |
| Profile | `Person` | (account, room, person) | the account's own store, followed through its actor, and the homeserver when the user opens it; the profile's other accounts for the shared rooms and the devices' names; built 2026-12-22 ([Profile](#profile), D440 to D443) | `kyubi-ui` | yes; opens a shared room or space as any account in it, and the direct chat |
| Search | `MessageSearch` | (account, room), one account, or all accounts of the window | each account's own message index, looked up by its actor; built 2026-12-22, the index 2026-12-25, all accounts at once 2026-12-26 ([Search](#search), D360, D361, D890, D892) | `kyubi-ui` | yes; opens a message in its room |
| Settings editor | `SettingsEditor` | The window, with a tab for all profiles, its profile and each of the profile's accounts (D660); or one room or space through an account | `kyubi-settings` registry ([configuration.md](configuration.md)) | `kyubi-ui` | |
| Verification | `Verification` | One account | the account actor's verification flows and its device, recovery and backup states; built 2026-12-07 ([accounts-and-crypto.md](accounts-and-crypto.md#verification)) | `kyubi-ui` | |
| Keymap editor | `KeymapEditor` | none | the loaded keymap layers ([below](#keymap-files-feature-bindings-and-conflicts)) | `kyubi-ui` | |
| Log viewer | `LogViewer` | none; optional filter by `acct-id` | the in-memory log, unredacted (D155) | `kyubi-ui` | |
| Account manager | `AccountManager` | none | account registry, login and logout, network policy, devices and their names, deactivation | `kyubi-ui` | |
| Labs | `Features` | none; one section per account | each account's account-level gate resolutions and its module services' last statuses, as `kyubi-ui`'s `FeatureState` keeps them ([features-and-mscs.md](features-and-mscs.md#the-gate)) | `kyubi-ui` (built 2026-12-13) | |
| Tor status | `TorStatus` | none; one entry per account whose network policy is `tor` or `tor-external` | `kyubi-net` bootstrap status stream | `kyubi-ui` | |
| Notifications, titled "Inbox" | `Notifications` | none; the accounts of the window's profile | each account's room list for the counts, and the events its push rules flagged while kyubi ran ([The inbox](#the-inbox), D430) | `kyubi-ui` (built 2026-12-22) | yes; opens the room at the event |
| Privacy dashboard, titled "Privacy" | `PrivacyDashboard` | none; the accounts of the window's profile | the settings store, the account registry, the room lists, each account's own store of devices, and what its homeserver answered when the user asked ([The privacy dashboard](#the-privacy-dashboard), D590) | `kyubi-ui` (built 2026-12-23) | |
| Theme editor, titled "Theme" | `ThemeEditor` | none | the themes that were read, the settings store and the draft ([The theme editor](#the-theme-editor), D889) | `kyubi-ui` (built 2026-12-26) | |
| Tasks | `BackgroundTasks` | none; the accounts of the window's profile | the commands, broadcasts, saves and images that go on in the window ([Tasks](#tasks), D680) | `kyubi-ui` (built 2026-12-23) | yes; opens the room a row is about |
| Start (the start panel) | `Start` | none | the window's jump list for recent contexts, the keymap for the main keys; the centre's empty state ([Panel chrome and empty states](#panel-chrome-and-empty-states)) | `kyubi-ui` | |
| New tab (the new-tab panel) | `NewTab`, its filter under `Palette mode=new_tab` | none | every account's room list in the window's profile, and the views that open in a tab; what is chosen opens in its place (`open_in_place`, [D112](architecture.md#decision-records)) | `kyubi-ui` | no: it opens nothing elsewhere |

Service names are from [research/matrix-sdk.md](research/matrix-sdk.md)
§3 (matrix-sdk-ui 0.20.0). Notes:

- **Every panel has a `Panel` key context** above its view's context,
  carrying `view=<kind>`, `region=centre|left|right|bottom`, and
  `preview` while it is a preview. A navigation panel also pushes
  `Navigation` between `Panel` and its view's context. Key-context
  values never carry identifiers (no MXIDs, room IDs or `acct-id`s),
  because they show up in debugging tools and logs.

- **Every view works in every region** (D17). A view lays itself out for
  its panel's size, not for its region: a timeline in a 28 em dock wraps
  as it would in a narrow centre group.

- **Room entries across accounts.** Kyubi browses rooms with the
  navigator ([D38](architecture.md#decision-records)): an account rail,
  space tabs and a room tree. In its all-accounts view a room that two
  local accounts have joined is listed once per (account, room) context,
  each entry with its account's marker and its own unread and highlight
  counts
  ([accounts-and-crypto.md](accounts-and-crypto.md#a-room-joined-by-two-local-accounts);
  RL-3 in [verification.md](verification.md#14-room-list)). Every
  binding on an entry acts through that entry's own account, and no
  binding acts through several accounts at once (D11).

- **What navigation panels open.** Every navigation panel opens through
  the rules in [Where an open lands](#where-an-open-lands), so `p`, `v`
  and `s` work in each. Opening a member opens the direct-message room
  that the panel's account already shares with that user. When there is
  none, it offers `room::StartDm` in a confirmation dialog and creates
  nothing by itself. Opening an entry in the space browser opens a room
  the account has joined; an unjoined room goes through `room::Join`.
  Opening a notification opens its room at the event. Opening an entry
  in the account list selects it as a filter instead
  ([Navigation panels](#navigation-panels)).

- **Device names in the account manager.** Logins send no device name,
  and no default name says kyubi
  ([D23](architecture.md#decision-records), decided). Where an OAuth
  authorization server derived a name from the browser, kyubi clears it
  if the server allows; whether it can is
  [Q12](open-questions.md#settled-by-a-test-or-prototype). Renaming the
  device opens a dialog that shows the spec's warning that device names
  are public before it accepts a typed name, and offers a neutral name
  from the verified generator instead (decided by D23). A typed name is
  checked for the MXID localpart, the server name and the OS host and
  user names, and the chosen name is the account's
  `accounts.names.device`
  ([privacy-and-security.md](privacy-and-security.md#user-agent-and-device-display-names)).
  That the dialog lives in the account manager is proposed.
  *Built, 2026-12-07:* in context `AccountManager`, `j` / `k` (and
  `down` / `up`) select an account (`account_manager::SelectNext`,
  `SelectPrev`) and `r` opens the dialog for it
  (`account_manager::RenameDevice`), a `Dialog`
  (`kyubi.panel.account_manager.<p>.rename`) whose warning
  (`.rename.warning`) comes first; the panel's context then says
  `renaming`, and `enter` goes on to the name field (`.rename.name`,
  `device_rename::Continue`) and `escape` closes it
  (`device_rename::Cancel`). In the field, `alt-g` offers a generated
  name (`Generate`), `enter` renames (`Submit`), `ctrl-enter` sends a
  flagged name as it is (`SendAnyway`), and `escape` cancels. A flagged
  name shows an `Alert` (`.rename.flagged`) that says what it holds.
  *Since 2026-12-26* the name can be taken away
  ([D545](architecture.md#decision-records)): `alt-r` or the button
  "Remove the name" (`RemoveName`), or `enter` in the empty field, opens
  a question (`.rename.question`) that says what will be left.
  `alt-enter` takes the name away (`ConfirmRemoval`); `enter` and
  `ctrl-enter` do nothing there, so that pressing either twice in an
  empty field sends nothing; `escape` goes back to the field with what
  was typed. The status bar says whether the device now has no name or a
  blank one, or what to do if it has the old one still. The account's
  own actor checks the name; the chosen name is not kept as
  `accounts.names.device` yet ([TODO.md](../TODO.md)).

- **Adding an account** happens in the account manager
  ([accounts-and-crypto.md](accounts-and-crypto.md#adding-an-account)).
  *Built, 2026-12-17, and with a choice of connection and the browser
  since 2026-12-22 ([D310, D311](architecture.md#decision-records)):*
  the navigator's `+`, its button while there is no account, and `a` in
  the account manager (`account_manager::Add`) open a form
  (`kyubi.panel.account_manager.<p>.add`), and the panel's context then
  says `adding`. Opening the account manager opens it too while there is
  no account.
  - *Fields.* The username, which is the whole user ID
    (`@name:example.org`), and a masked password. The homeserver is
    found from the user ID. A field for its address appears on request
    (`alt-h`, `add_account::ToggleHomeserver`, or its button), and by
    itself after a login that found no server.
  - *Connection.* One button for each policy the account may have
    (`.add.connection.<policy>`): "Direct", "Tor", "Your own Tor" and
    "Proxy", with a sentence on what the chosen one shows to whom, a
    field for the address where it needs one, and the core's warnings
    about that address (AA-9). `alt-c` takes the next one. The first
    choice is `network.connections.default_policy`'s.
  - *Logging in.* "Log in" with the password, or "Log in with the
    browser" (`alt-b`, `add_account::SubmitBrowser`), which needs only
    the server. Where the server's browser login is OAuth, the form asks
    first, says that it marks the user as one of the few who run Kyubi,
    and "Use OAuth anyway" (`ctrl-enter`, `add_account::UseOAuth`) goes
    on.
  - *The login page.* While the login waits for the browser the context
    says `login_page` too, and the form shows the page's address with
    "Copy link" (`alt-l`), "Open in browser" (`alt-o`) where the account
    may use the system's browser (AA-7), and a field for the address the
    browser ended at (`enter`, `add_account::Answer`). An address that
    is no answer to this login is said to be none, and the login goes on
    waiting.
  - *Tor.* While a login waits for Tor the form says how far it is, and
    that it seems blocked where it does. "Restart Tor" (`tor::Restart`)
    is in the palette once Tor has given up, and on the page of an
    account that uses it.
  - *Stopping and failing.* "Cancel" (`escape`) stops a login and undoes
    what it did. A login that adds no account is told in the form in an
    `Alert` (`.add.problem`), with everything but the password kept, and
    so is a device it left on the server, or may have. One that adds an
    account closes the form, and the navigator browses it. A server that
    signs in another user than the one typed adds no account
    ([D96](architecture.md#decision-records)). When the panel is closed,
    a password login goes on and its outcome is told in the status line;
    one that waits for the browser stops.

  Nothing is sent before the form is submitted, and the password leaves
  its field as the login starts. No field's value is in the
  accessibility tree, and the snapshot gives lengths and the names of
  states, never the page's address (protocol 47).

- **Removing an account** happens in the account manager
  ([accounts-and-crypto.md](accounts-and-crypto.md#removing-an-account)).
  *Built, 2026-12-07 (M6 R6-A):* `shift-d` opens the removal dialog for
  the selected account (`account_manager::RemoveAccount`), `shift-f` the
  same dialog without the sign-out (`account_manager::ForgetAccount`), a
  `Dialog` (`kyubi.panel.account_manager.<p>.removal`); the panel's
  context then says `removing`. The account's settings go with it (until
  2026-12-23 a `CheckBox` offered to keep them, D620). `enter`
  (`account_removal::Confirm`) has the account's own actor read whether
  this is its last device and whether recovery is set up, and asks the
  core whether the removal begins. With the keys at stake an `Alert`
  (`.removal.key_loss`) says that encrypted history becomes unreadable
  everywhere, and only `ctrl-enter` (`account_removal::ConfirmKeyLoss`)
  goes on. A `Status` (`.removal.progress`) names the step the run is
  at, or the step it stopped at; `escape` (`account_removal::Cancel`)
  closes the dialog before the run starts. A removed account leaves the
  rail and the account manager's list; its `acct:<n>` stays its own,
  with the state `removed`. `shift-d` and `shift-f` type a letter, so
  they are bound in the `kyubi` preset and with [Vim keys](#vim-keys);
  in `standard` alone the palette runs both, as it runs
  `account_manager::RenameDevice`, and the dialog's own keys are in
  every preset. With the keys at stake, `alt-r`
  (`account_removal::SetUpRecoveryFirst`, since 2026-12-13) answers the
  warning the other way: the dialog closes with nothing removed, the
  account's verification panel opens and the account starts setting up
  recovery there, as `verification::SetUpRecovery` does; the user runs
  the removal again afterwards, and its facts are read again.

- **Editing an account** happens on its page in the account manager,
  beside the list ([D540 to D544](architecture.md#decision-records);
  [accounts-and-crypto.md](accounts-and-crypto.md#editing-an-account)).
  *Built, 2026-12-23.* The page has a button for each act, under
  `kyubi.panel.account_manager.<p>.account`: Connection, Devices,
  Encryption and Profile, then "Remove from Kyubi", then, last and by
  itself, "Deactivate on the homeserver". Showing the page asks no
  server anything. One form or question is open in it at a time.
  - *Connection* (`c`, `account::Connection`). The same choices, address
    field and warnings as for a new account (`.connection.<policy>`),
    beginning at the connection the account has, and a sentence on what
    the change does and what it cannot undo. "Connect this way"
    (`enter`) restarts the account in its place: its tabs, drafts and
    place in the list stay. An account that the change left stopped says
    so and offers "Connect as before" (`account::ConnectAsBefore`);
    Kyubi never goes back by itself.
  - *The Tor circuit* (`account::TorCircuit {account}` opens the page
    from anywhere; [D1350](architecture.md#decision-records)).
    *Built, 2027-01-01.* Under the connection of an account over Kyubi's
    own Tor stands the way its open connections take, from this computer
    over each relay to the homeserver, each stop
    `.connection.circuit.<n>.stop.<m>`. A relay has its country, and its
    IP address and network as dots; a press on any of them, or `i`
    (`account::ToggleCircuitAddresses`), shows or hides them for the
    whole page, and they are hidden again when the window loses the
    focus or the page is left. [`network.tor.circuit`](configuration.md)
    says what is drawn without a press. The user's own bridge never has
    an address here. Of an onion homeserver's own relays the page says
    that nobody here can see them. Where there is no circuit to draw, it
    says why, and for the Tor the user runs that Kyubi cannot show it.
    It is asked again every three seconds while the window is in front,
    and never over the network. The snapshot has what the stops are and
    whether addresses are drawn; neither it nor the accessibility tree
    has an address or a network.
  - *New Tor circuit* (`t`, `account::NewTorCircuit`), for an account
    over Tor alone.
  - *New exit* (`e`, `account::NewExit`), for an account with a VPN exit
    alone ([D1390](architecture.md#decision-records)). The page names
    the exit and where it stands, and says what it hides and from whom
    not. The name is drawn for the eye: the snapshot and the
    accessibility tree say only that there is an exit.
  - *VPN exits* (`v`, `vpn_exits::Open`, from anywhere by the palette).
    The lists take the place of the whole panel, whose context is then
    `VpnExits`, also over an open form, which has the keys again after
    `escape`. Each list (`.exits.<mullvad|ivpn|own>`) says how many
    exits it has, in how many countries and from when it is, with a
    button that names the host it is asked of. Both forms that connect
    an account have "Use a Mullvad exit" and the like below the address
    of a proxy, one for each list that is kept, and a button that leads
    to the lists. The exit counts as one while the address stays as it
    was filled in.
  - *Pause* and *Connect* (`p`, `account::Pause`; `shift-p`,
    `account::Resume`; [D594](architecture.md#decision-records)).
    Pausing ends everything of the account that is connected, in its
    place: its panels keep what they show, each with a strip that says
    the account is paused and offers "Connect". Nothing is asked first,
    unless messages wait to be sent or something is just being sent:
    then the status line says so, and a second press within 30 seconds
    pauses it all the same. The page says why an account rests: because
    the user paused it, because its start mode does so
    ([`accounts.connection.start_mode`](configuration.md)), or because
    its settings can't be read. One on `on-demand` connects when the
    user moves into one of its panels, opens one or chooses it in the
    navigator or a switcher; a window that comes to the front, a
    notification and the pointer connect nothing. The keys that step
    along the rail don't either: they pass accounts on their way.
  - *Kyubi's own Tor gave up.* The page of an account that uses it says
    so and has "Restart Tor" (`.restart_tor`, `tor::Restart`), which is
    in the palette then too. The account connects no other way.
  - *Devices* (`d`, `account::Devices {account, device}`). The list
    takes the page's place, and the panel's context says `devices`. Each
    row (`.devices.device.<n>`) has the device's name, whether it is
    this one, who vouches for it
    ([D1300](architecture.md#decision-records)), and when it was last
    seen. The address the homeserver saw is hidden until "Show
    addresses" (`i`), and neither the snapshot nor the accessibility
    tree has it. `device` is the number the account gives a device while
    it runs, not a place in the list.
  - *Signing devices out*: one, or all but this one, after a question
    (`.deed`) that says what the devices lose, and with the account's
    password where the homeserver wants it. For an account that was
    logged in with OAuth the homeserver's own page does it: "Manage on
    the homeserver's page" shows its address to copy, and to open where
    the account may use the system's browser, which one over Tor may
    not.
  - *Deactivating* (`account::Deactivate`, in this panel and the palette
    from it only) wants the word "deactivate" typed. It deletes nothing
    here; when the homeserver has done it the question offers to remove
    the account from Kyubi, which asks by itself.
  - *What is out cannot be cancelled.* While a request for one of these
    is out, `escape` does not close its question. Where no answer came,
    the question says that nobody knows, and does not send it again.

- **The account's menu** is one menu, for a right click on the account
  in the rail and for a click on it in the status bar: browse its rooms,
  "Pause" or, while it rests, "Connect", "Show the Tor circuit" and "New
  Tor circuit" for an account over Tor, its connection, its devices,
  verification, mute, then "Edit account", "Move to another profile"
  where there are profiles, and "Remove from Kyubi…", which asks first.
  Deactivating is not in it (D540).

- **Settings that name kyubi to the homeserver.** Turning on a setting
  whose data sits in kyubi's own namespace, such as
  `accounts.connection.settings_sync`
  ([Q18](open-questions.md#for-the-user)), opens a confirmation dialog
  that says the homeserver will learn the client's name
  ([D23](architecture.md#decision-records), decided). The settings
  editor also shows that note beside the setting (proposed).

- **Media viewer, dialogs and pickers** are overlays, not panels. They
  take GPUI focus and restore it on close, and they never change the
  workspace's `focus` field ([Focus rules](#focus-rules)).

### The passphrase window

*Built, 2026-12-23 ([D392, D634](architecture.md#decision-records)).* A
small window of its own, before the main one, wherever kyubi's keys are
behind a passphrase or are about to be (`kyubi-ui`'s `unlock.rs`). There
is no workspace yet, so it is no panel and has no palette. Its forms:

- **Enter your passphrase**, where there is a `keys.enc`: one masked
  field, and "I lost my passphrase…" (`unlock::StartOver`), which asks
  before it puts the locked accounts into a folder of their own.
- **Choose a passphrase**, at the first start on a system without a
  keyring (ST-20): what it is for, that a lost one cannot be recovered,
  and two masked fields.
- **Protect Kyubi with a passphrase**: the same for an installation
  whose keys are in the keyring. Once they are in the file it asks for
  the new passphrase once more, and only when that opened the file are
  the keys deleted from the keyring.
- **Change the passphrase**: the old one, and the new one twice.
- **Keep the keys in the system's keyring**: the passphrase, one last
  time.
- **Kyubi cannot open your accounts**, where the accounts are sealed
  under a keyring that did not open: no field, and that nothing was
  changed. Kyubi ends with a failure's exit code once it is closed.
  While the key file from before a move to the keyring is kept, "Use my
  earlier passphrase…" goes on to a form that asks for that passphrase
  (*built 2026-12-25*). It says that an account that was added after the
  move stays locked, and nothing changes before the passphrase has
  opened the file.

Each form that takes a passphrase lists the key files joined to it, by
their number, with a button to add some and one to forget them. The
three that move keys can be called off with "Back", which leaves
everything as it was.

The window opens as tall as its form at the interface's zoom, or as tall
as the screen allows. Where that is too little, or the user made it
smaller, the heading, the text, the fields and the key files scroll, by
the wheel or with `pagedown` and `pageup` (`unlock::PageDown`,
`PageUp`), and what has the keys stays in sight. What was said last and
the buttons stand below that part and are always in sight
(*built 2026-12-26*, B1052).

Focus starts in the first field. `enter` in a field, or in a form
without one (`unlock::Submit`), does what the first button does, `tab`
goes through fields and buttons, `escape` goes back (`unlock::Back`),
and `ctrl-q` (`cmd-q`) or the Quit button quits (`unlock::Quit`), as
closing the window does. `secondary-o` adds key files and `alt-o`
forgets them; with `shift` they do so for the new passphrase; `alt-l` is
the lost passphrase. A passphrase that will not do, or does not open the
keys, is said in an `Alert` under the fields, which are then empty
again. From the fourth wrong one in a row the button waits, up to 30
seconds, and says so. The fields publish no value.

### Locking

*Built, 2026-12-23 ([D636](architecture.md#decision-records)).*
`secondary-shift-k`, `space k l`, the palette, and "Lock Kyubi" in the
Kyubi menu and the settings (`app::Lock`) lock kyubi: its windows close,
the accounts end, and the [passphrase window](#the-passphrase-window)
comes back, which says why it is there. Opened again, kyubi has the
windows and tabs it had. It locks by itself as the settings under
`privacy.at_rest` say: before the computer sleeps, with the system's
screen, or after a time without a key, click or pointer movement.

A lock needs a passphrase. The section "Security" of the settings has
all of it together, on every tab
([D991](architecture.md#decision-records), *built 2026-12-26*). Under
its heading it says whether there is a passphrase. Without one it offers
"Protect Kyubi with a passphrase…" (`passphrase::Set`), and with one
"Lock Kyubi", "Change the passphrase or key files…"
(`passphrase::Change`) and "Stop asking for the passphrase…"
(`passphrase::UseKeyring`), which moves the keys back to the system's
keyring. The settings of `privacy.at_rest` follow. The Kyubi menu has
one entry, to set a passphrase or to lock, and the palette has them all.
Each change starts kyubi again, since the keys move while no account
runs.

### The inbox

The view `Notifications`, titled "Inbox"
([D430 to D437](architecture.md#decision-records)). It answers "what did
I miss" over every account of the window's profile: it lists the
messages that would have notified, and each opens where it stands.
`space o n`, `secondary-shift-m` and the palette open it as a tab of the
bottom dock, and the button in the [status bar](#the-status-bar) shows
it there and puts it away again.

- **The tabs** are Messages, Invites, Requests and Removals (D437,
  D1080, D1247), each with the number that waits on it where any does.
  Each comes back as it was left, with its filter and its selected row.
- **The head** of Messages also holds the filters (All, Mentions,
  Direct, Threads), "Show read" and "Mark all read", on a line of their
  own where the panel is narrow. Marking twenty rooms or more, or one
  that takes more than five seconds, is a [background task](#tasks)
  (D1082), which can be paused and cancelled. "All" is every message
  that would have notified, by what its room is set to notify of.
- **A group** is one (account, room). Its line shows the account's
  marker, the room's avatar and name, `@` with the number of unread
  mentions, the number of unread messages, and a button that marks it
  read. Where none of its messages is held, as after a restart, only the
  row about those that are not loaded stands under it (D1244).
- **A message** under it is one line: the sender's name, "In a thread"
  where it is in one, its text and its time. One that mentions the user
  has the mention's colour at its edge. A message with a spoiler shows
  no text, as in a notification, and one whose key had not come says
  that it is encrypted. One to everyone in the room says "To everyone",
  and has that colour only where `@room` counts as a mention (D506).
- **"Show 12 more"** stands under the fifth message of a room that has
  more, and shows them all. Used again, it shows five. `e` does the same
  for the selected row's room.
- **"3 unread messages not loaded. Look for them"** stands last under a
  room that was not looked through back to where the user stopped
  reading (D434), where its account counts more messages that notify
  than it has heard (D1145, D1244), and looks further back when used;
  `o` does so for the selected row's room. It goes once the room was
  read past that point. It also stands under a room whose mute has just
  ended, if messages waited there since before kyubi started.
- **"12 rooms were not checked further back"** is the last line of the
  tab, for the rooms of which nothing is known to be missing (D1244).
  "Check them", or `O`, looks through them one after another as a
  [background task](#tasks), which can be paused and cancelled.
- **An invitation** is a line on the Invites tab, the latest first. It
  opens its page (D280), and has buttons to accept and to decline; `a`
  and `d` do so for the selected one, and `shift-d` declines it with a
  reason (D463). Its second line says who sent it, by name and user ID,
  what this device knows of them in short (D282), and the start of the
  reason they gave. The app reads that from the account's own store
  while the tab is on screen, one invitation after another in each
  account. Where several accounts are live, the row says in bold which
  one is invited. If the list has moved under the selection since it was
  drawn, the answer is refused. Invitations of a muted account, and to a
  muted room, are listed and not counted. One from somebody the account
  has a direct chat with brings a desktop notification, which opens this
  tab; `notifications.messages.invites` chooses everybody or nobody
  (D1248).
- **A request to join** is a row on the Requests tab (D742, D1080), for
  each person who asks to join a room that an account of the profile may
  let them into, turn them down from or ban them from. It shows their
  picture, name and user ID, the room, the reason they gave on one line,
  whole in the tooltip, and when they asked. "Let in" and "Turn down"
  are buttons where the account may do that; `a`, `d` and `shift-b` let
  in, turn down and ban for the selected row, and so does its menu.
  Turning down and banning ask first and take a reason. The question
  begins in the field for it, here and in the members view, so that no
  letter of the reason answers it: `secondary-enter` agrees from there,
  and `escape` leaves the field, then the question. A click or `enter`
  opens the room's members at *Asking to join* with the person selected,
  `u` shows their profile, and `p`, `v` and `s` show the room. A room
  that several accounts are in stands once, under the account that may
  do the most there. Those of a muted room are listed and counted.
  `notifications.messages.requests` turns their desktop notifications
  off (D1248).
- **The Removals tab** (D1247) has what others did to the user: the next
  three. Its head has "Show read" and "Mark all read", which asks
  nothing first, since nothing is sent.
- **Being removed from a room, or banned from it** (D438) is a line
  under the room's heading, drawn as a mention and counted as one: who
  did it, the reason in quotes or that none was given, and when. It
  stays after the room has left the navigator and after a restart. Where
  the homeserver does not say who or why, the line says that. In a muted
  room it is listed and raises no desktop notification.
- **Bans from rooms one was never in** (D439) ask for nothing: they are
  in no number, raise no notification and are no mention. One folded
  line at the end of the tab says "Banned from 12 other rooms". A click,
  `enter`, `b` or the palette opens it in place, and it lists each room,
  who, the reason and when, the latest first. A room without a known
  name is drawn by its ID. The button on the line, or `shift-r`, marks
  them read, and the line is gone until another such ban comes; "Show
  read" lists them all. "Mark all read" covers them. An entry opens the
  room's panel, which asks the homeserver for nothing and has the bar
  below, with "Join" once the ban was lifted.
- **A message of the user's own that somebody else deleted** (D1081) is
  a line under its room's heading, in the numbers as an unread message
  is and no mention: "Kenji deleted your message", or "Kenji deleted 12
  of your messages" for what one person deleted one after another for
  one reason, then the reason in quotes or that none was given. It is
  listed in a muted room too, and raises no desktop notification.
  Opening it goes to where the newest of the messages stood, or where
  the room draws no line for it to the message after that place (before
  it where none is after), and marks the line read; a look at it (`p`)
  does not. "Mark read" on its room in the inbox and "Mark all read" on
  this tab cover it and send nothing for it; marking the room read from
  its timeline leaves it. "Next unread" passes it by. It shows no
  deletion in a room where `messages.timeline.show_deleted_messages` is
  `none`, none of a message this computer had no copy of, and one from
  while kyubi was closed only as far back as kyubi looks through the
  room after a start.
- **Order.** Rooms with an unread mention, then the other rooms with
  unread messages, then those listed only for read messages; the latest
  first in each, by the newest message listed, and in a room the newest
  message first.
- **A click** on a message opens it: in its room's timeline, or in its
  thread for a reply that stands there alone, selected and in view, and
  ready to type in, as a click in the navigator does (D435). A click on
  a heading opens the newest mention under it, or else its newest
  message. A right click opens a menu with open, open in a split, mark
  read, mute and "Does this room notify?".
- **Muting** (`space q m`) and "Why?" (`space q w`) are about the
  selected row's room. The room of an invitation cannot be muted: it is
  not joined yet, and the status line says so.
- **A room one is out of** opens from its line with a bar in place of
  the message field, which says the same with the reason in full, and
  when. Looking at it marks the line read, and so does "Mark read";
  neither sends anything. "Join again" (`room::JoinAgain`, `space i j`)
  is on the bar, in the row's right-click menu and in the palette. After
  a ban it is offered only once the ban was lifted. A room that takes
  requests to join and does not let the account in opens the question
  for one ([Asking to join](#asking-to-join)). A panel that already
  shows the room gets the bar at once, and keeps the messages it has.
- **When a row leaves**, because its room was read here or elsewhere,
  the selection goes to the row that takes its place, so `shift-r` again
  and again goes through the list.
- **Nothing unread** says "You're all caught up", or "No unread
  messages" where an invitation waits. While an account is still looking
  for what waited before the start (D434), it says "Looking for older
  unread messages" in its place (**proposed**).
- **The button in the status line** has the sum of the tabs' numbers.

*Built (2026-12-22, by single messages 2026-12-23)* in
`workspace/inbox.rs` and `workspace/inbox_view.rs`, with being put out
of a room (2026-12-26) in `workspace/put_out.rs`, the folded line of
other bans (2026-12-26) in `workspace/other_bans.rs` and deleted
messages (2026-12-26) in `workspace/own_deleted.rs`; what each account
reports is in
[accounts-and-crypto.md](accounts-and-crypto.md#notifications-and-unread-counts).
The way to a message is `workspace/landing.rs`, for the inbox and for a
desktop notification: the timeline is loaded back to it, at most 10
pages, then an event panel opens on it (D68). A preview opens nothing
beside the room, and says so where the message is too far back. What is
left is in [TODO.md](../TODO.md) ("The inbox: what is left").

### The privacy dashboard

The view `PrivacyDashboard`, titled "Privacy"
([D590 to D593](architecture.md#decision-records)). It lists what the
accounts of the window's profile give away, how serious each thing is,
who can see it, and the way to the remedy. `secondary-shift-y`, the
palette, the new-tab panel and the shield in the window bar
(`kyubi.bar.privacy`, D599) open it as a tab of the centre. While a High
finding is open the shield is drawn as a warning with the number of
them, and opens the dashboard with those listed.

- **The head** holds the filters by severity, each with its number of
  findings, and with several accounts "Show all addresses", "Check all"
  and a filter by account.
- **What homeservers see**: one line for each account with its avatar,
  its name, how it connects, the address its homeserver saw, when it was
  checked, and *Check*. The address is drawn as "IP", ten dots and an
  eye, so that a screenshot or somebody beside the user does not see it.
  A click on any of them, or `v`, shows that account's address, as a
  password field does, and the next one hides it. It is hidden again
  when the window loses the focus. An account that was not asked says
  so.
- **Check** asks the account's own homeserver for its devices, its
  profile and the addresses bound to it (D591). Nothing else in the view
  sends anything, but for the buttons that remove the time zone,
  download older photos and show a device, and the one that goes to a
  picture's message where kyubi has to load what stands around it.
- **Where the address is from** (D980 to D982) comes from a table that
  is part of kyubi, so nobody is asked. After a check the line has a
  word for the network: *Home network*, *VPN network*,
  *Hosting network*, *No known VPN or hosting network*,
  *Not a public address* or *Unknown network*, with "Tor exit" before it
  for an account over Tor. The country, the network's owner and its
  number are drawn only while the address is.
- **"This is my home network"** on the line of an account that was seen
  from no known VPN marks that network (`privacy::MarkHomeNetwork`), and
  "Not my home network" takes the mark off. An account seen from a
  marked network is a High finding. So is one seen from no known VPN
  while `network.connections.expect_vpn` is on for it.
- **Older photos** (D584). Under an account's line stands how many of
  the user's own pictures nobody has looked at because they are not on
  this computer, with *Download and check* (`media::CheckOlderPhotos`).
  It says that the homeserver sees each download. While a check runs,
  the line says how many are left and has *Stop*
  (`media::StopCheckingPhotos`). The view counts them from what is
  stored, whenever it gets the focus, and downloads nothing. An account
  with none to download has no such line, nor has one that is not
  connected, and nothing says that its other pictures are clean. Where a
  room could not be read, the line says that there may be more.
- **The user's own pictures** that give something away (D581) are one
  finding, whose *Show the newest* opens the newest of them where it was
  posted; where some say a place, the newest that does. A picture whose
  message was deleted is no longer counted.
- **The findings** stand in four sections: between your accounts,
  devices, profile and chats, and settings and protection. Each has its
  severity as a word and as a coloured bar, what is exposed, what
  follows, "Visible to" with who sees it, and its buttons.
- **The buttons**: a setting's default is put back, the rooms that set
  their own are reset, the settings editor opens at the setting, the
  time zone goes off the profile, direct chats are shown in the
  navigator. *Show the device* opens the account's devices with that one
  selected, which asks its homeserver for them; none is selected where
  the homeserver no longer lists it. *Change the connection* opens the
  form that changes how the account connects. What kyubi cannot change,
  such as rooms in common, has no button.
- **No passphrase** (D985). While Kyubi has none of its own, one finding
  for the whole window says that its keys are in the system's keyring.
  Its *Security settings* opens the settings where a passphrase is set.
- **Dismiss** takes a finding out of the list and the status bar's count
  until it gets worse (D593). The line at the foot shows the dismissed
  ones again, each with "Bring back".
- **By mouse**, a click on a line selects it and each button acts on its
  own line. **By key**, `j` and `k` go through the accounts and the
  findings, and `enter` does what the first button of a finding does.
- **The foot** says what the view did not look at: accounts of other
  profiles that have not run since kyubi started. They are counted and
  never named.
- **An empty list** never says that all is well. It says that nothing
  was found in what kyubi compares, or that an account was not checked.

*Built (2026-12-23)* in `workspace/privacy.rs`, `privacy_view.rs`,
`privacy_words.rs` and `privacy_settings.rs`; what each account reports
comes from `kyubi-matrix`'s `account/exposure.rs` and
`account/linked.rs`, and where an address is from (2026-12-25) from its
`networks.rs`. Addresses, names of devices and bound addresses are drawn
and in no label or snapshot. The findings themselves are the core's
([verification.md §126](verification.md#126-the-privacy-audit)).

### The theme editor

The view `ThemeEditor`, titled "Theme"
([D889](architecture.md#decision-records)). It changes the colours, the
shape, the fonts and the icons of the theme in use, and stands in the
right dock beside what it changes. "Edit the theme" in the palette and
beside the theme in the settings, the new-tab panel and, with Vim keys,
`space o shift-t` open it.

- **The head** is one line: the theme in use with four of its colours,
  and buttons for light, dark, high contrast and "Point at a colour",
  whose tooltips name them. A press on the theme, or `t`, opens the list
  of all themes, each with its colours, where one is found by typing.
  Choosing there is saved at once.
- **Five tabs** hold the values: Colours, Shape, Text, Icons and Window.
  The first line of each says which theme the part is taken from, and
  choosing another there is a change like any other: drawn at once, and
  written into the theme you chose when it is saved
  ([D1210](architecture.md#decision-records)).
- **A colour** opens into three sliders, for lightness, colourfulness
  and hue, and a field for its text. Below stands its lowest contrast
  and the one it needs. "Fix it" makes it readable with the least change
  (D883).
- **Every change is drawn at once** and is in no file. The foot counts
  the changes and says where saving puts them: in the chosen theme, or
  in a copy of the user's own where that one comes with Kyubi. "Undo
  all" drops them. A part that only the user's settings take from
  another theme is named there, and saving puts that into the theme too.
- **Nothing moves when a value changes.** The button at a value's end
  that takes its change back has its place there before it is drawn, and
  the foot's buttons are faint while there is nothing to save, never
  gone. A slider that moved under the pointer would take another value
  (B1571).
- **Point at a colour** frames what the pointer is on and names its
  colour. A click selects that colour and does nothing else. `escape` or
  the button ends it.
- **"Put aside"** goes back to the theme that comes with Kyubi and keeps
  the files in `themes/.aside`.

*Built (2026-12-26)* in `workspace/theme_editor.rs`,
`theme_editor_view.rs` and `pointing.rs`; what is written is
`kyubi_settings::theme::save_theme`'s. An element says which colour it
is drawn in with `.shows(Token::…)` (`pointing.rs`); the large surfaces,
the rows, marks and badges do, and the rest is found in the list.

### Tasks

The view `Tasks`
([D680, D681, D682, D684](architecture.md#decision-records)), lists what
goes on by itself in the window's profile. `secondary-shift-b`,
`space o t` with Vim's keys and the palette open it as a tab of the
bottom dock, and the button in the [status bar](#the-status-bar) or
`space d t` shows it there and puts it away again.

- **What is listed.** At once: a command on several people or rooms, a
  save of several of a room's settings, and a message to several rooms.
  So is marking twenty rooms read or more (D1082). After five seconds:
  an act on one person or room, marking fewer rooms read, a file that is
  sent, or fetched to be saved, a room's images that load, and the
  [fetching of old messages](#fetching-old-messages). These numbers, the
  five seconds and how many ended tasks stay are settings of the
  profile, `interface.tasks.*`, and a file can be kept off the list by
  its size ([D1362](architecture.md#decision-records)). They hold at
  once. None of them hides a command on several that was not done for
  all of them.
- **The head** says how many tasks go on, and has "Pause all" (or "Go on
  with all") and "Clear finished".
- **A task** is one line: what it does, how it stands, a bar with how
  far it is, and its buttons. It says when the homeserver asked for a
  pause and counts down, and what was done, not done and not sent. An
  image, or a file that is fetched, has no bar, only how long it has
  been loading, since the SDK does not tell how much has come.
- **A file that is sent** says "3.2 MB of 8.1 MB sent". It can be
  cancelled, which takes its whole message back. It can't be paused,
  since the messages behind it in its room would wait too. One that was
  not sent says why, and its room asks what to do with it. A file that
  an earlier start left in the queue is listed again
  ([D1365](architecture.md#decision-records)).
- **What nobody can stop** is listed once it is slow, without buttons
  ([D1366](architecture.md#decision-records)): an account that is
  removed, with the step it is at; Kyubi's own Tor that starts, with its
  percentage, where an account of the window uses it; the setting up of
  recovery, with how many room keys are saved; and the keys of older
  messages that are fetched once a recovery key was typed in. The
  account can be used meanwhile
  ([D1368](architecture.md#decision-records)).
- **What the user waits for on screen** is listed once it is slow, one
  line for all of a kind in an account: the messages of rooms that open
  or are read further back, a search in older messages, and a room that
  is joined ([D1367](architecture.md#decision-records)).
- **The check of the account's older photos** is listed in the same way,
  with how many are left to download, and can be cancelled. A file that
  is fetched to be forwarded can too, and then no review opens. One that
  is fetched for a new copy of it ends with its review, and a cancel
  leaves the review open with the file as it is.
- **Leaving a space with its rooms** is one task, whose steps are the
  rooms and then the space. A room that could not be left does not stop
  the others.
- **A step** is one person, room or setting of a task. The arrow, `l` or
  `enter` lists them under it, each with what came of it and why.
- **Pausing and cancelling take effect between two requests.** Until the
  request under way is answered, the line says "Pauses after the request
  under way" or "Cancelling: the request under way may still be done".
  The button that cancels says that what is done stays done.
- **"Try again"** asks about those that were not done, in the command's
  own question. Nothing is sent before the answer.
- **What has ended stays** until it is cleared, fifty at most unless
  `interface.tasks.keep_ended` says otherwise. One that was cut off,
  because its account stopped, stays until it is cleared or gone on
  with, and "Clear finished" leaves it.
- **A quit, and a disconnected profile,** end every command before the
  accounts stop: no request goes out after that, and one that had gone
  out counts as not known.
- **Marking rooms read** asks nothing again: "Try again" marks those
  that are still unread. It is not kept over a restart.
- **After a restart** a command on several people or rooms that had not
  ended is listed as "Cut off before Kyubi started", and so is one of a
  profile that was disconnected. Nothing of it is sent. "Go on with the
  rest" opens its question once the account has listed its rooms. A room
  the account is not in any more is left out of it, and its line says
  so.
- **The question of a command** says how it stands too, with "Pause",
  "Continue in background" and "Stop". Another command, or closing the
  panel, sends the one under way to the background.
- **A screen reader** hears once that a listed task ended, and nothing
  of its progress. An image or a file that came says nothing.

#### Fetching old messages

An account that fetches old messages for the search
([D683, D685, D893](architecture.md#decision-records)) has one task for
all of them, whose steps are the rooms. Built 2026-12-26 in
`workspace/tasks/fetching.rs`.

- **A room's line** says "Fetched back to 2025-03-14". One that is
  finished says "Done", "The homeserver gives no more" or "The
  homeserver refuses it". Rooms that need something fetched later are
  added at the end. Of one room alone the task's own line has its name
  and says how far back it is.
- **What holds it up** is on the task's line: "Waits for the
  connection", or "The space for old messages is used up".
- **A pause** holds at once, and over a restart, also where Kyubi quits
  before the request on its way has its answer. Going on waits up to
  thirty seconds, drawn at random, before the first request, since "Go
  on with all" may reach several accounts.
- **A cancel** takes the task off the list, keeps what was fetched, and
  sets `messages.search.history` of the account to `arriving`. The
  status line says so, or that the setting could not be written, as
  where a policy or the command line holds it. The cancel holds then
  too, over restarts, until that setting is changed.
- **A room that is finished and has more to fetch again**, as after a
  sync that left messages out, comes in the next task, which begins when
  this one is over.
- **It is gone from the list** once every room is finished or the
  account has stopped. Nothing is said of either.
- **From another view** `Workspace::fetching_task` names the listed task
  of an account, and `tasks::Open` with `tasks::Select` leads to it.

In `BackgroundTasks && !Input`:

| Keys | Action |
|---|---|
| `j` / `k`, `g g` / `shift-g` | `tasks::SelectNext` / `SelectPrev`, `SelectFirst` / `SelectLast` |
| `l` / `h` | `tasks::Unfold` / `Fold`: list the steps, or the task alone |
| `enter` | `tasks::OpenSelected`: fold or unfold a task, or open the room of a step |
| `p` / `shift-p` | `tasks::TogglePause` / `TogglePauseAll` |
| `x` | `tasks::Cancel` |
| `r` | `tasks::TryAgain` |
| `d`, `delete` / `shift-d` | `tasks::Clear` / `ClearFinished` |

A click selects a row, the arrow before a task folds and unfolds it, and
a right click has everything in a menu. Accessibility IDs are
`kyubi.panel.tasks.<p>`, with `.task.<k>` for a task by its number,
`.task.<k>.step.<n>` for a step by its place, and a button by its name
after either. The snapshot's `tasks` has each task's number, kind, state
and counts, and what is offered, never whom or what it is about
(automation protocol 74).

*Built (2026-12-23)* in `workspace/tasks.rs` and
`workspace/tasks_view.rs`, over `kyubi-core::tasks`
([component 138](verification.md#138-background-tasks)); what is kept
over a restart since 2026-12-25 in `workspace/tasks/kept.rs`. Uploads,
larger downloads and the key backup are not listed
([TODO.md](../TODO.md)).

## The keyboard model

### Decision: focus is the mode

**Proposed**, and amended on 2026-12-23 for composers that have modes
([D561](architecture.md#decision-records)). kyubi has no global mode
variable. What a key does depends on what has focus:

- **Non-text elements** (room-list entries, timeline events, tab bars,
  lists in views) take bare keys: `j`, `k`, `r`, `e`, `space`, `f`. They
  are in the `kyubi` preset and with [Vim keys](#vim-keys), and stand
  for Vim's normal mode outside text.
- **Text inputs** (the composer, filters, palette queries) take text.
  Commands there are single chords (`secondary-k`,
  `workspace::FocusGroup`) or `escape`. No multi-keystroke sequence is
  bound there: `ctrl-w` in a text input deletes the word before the
  caret, as it does in vim's insert mode
  ([Multi-stroke sequences](#multi-stroke-sequences-and-the-1-s-timeout)).
- `escape` leaves a text input for the nearest non-text element (from
  the composer, the selected timeline event). `i` or `a` on the timeline
  enters the composer. To a vim user this is normal and insert mode; the
  mode indicator is the focus ring.
- **In the `vim` preset a composer has modes of its own**
  ([Modes](#modes)). It is still focus that says which keys apply: the
  mode belongs to the one composer, starts as Insert, and means nothing
  while something else has focus. There `escape` leads from Insert to
  Normal and stays there, and `k` on the first line leads to the
  messages. What is said above of text inputs holds for Insert, and for
  every other text input.

Alternatives considered:

| Model | Example | Why not the default |
|---|---|---|
| Global modal state (normal, insert, visual) | iamb ([research/prior-art.md](research/prior-art.md)) | With several panels, each with its own composer, a window-wide "insert mode" is ambiguous about which input it means. GPUI dispatches on focus and key context already. A mode variable would have to be pushed into every key context and kept consistent with focus across panels and windows, and when it drifts the user types commands into a message. The modes of [Vim keys](#vim-keys) are not this: each composer has its own, and the window has none (D561). |
| Modeless chords only (every command uses `ctrl`, `alt` or `cmd`) | Element, Zed's default keymap | Fine for occasional use, but scrolling, selecting and replying to messages are frequent, and chords for all of them are slow. kyubi keeps this layer anyway: the palette, the switcher and `workspace::FocusGroup` are chords that work from anywhere, including the composer, and the `ctrl-w` window commands work everywhere outside text. |

Focus-as-mode gives the vim speed where nothing is being typed, and it
cannot get out of sync because the mode *is* the focus. The chord layer
means a user who never learns the bare keys can still drive everything
from the palette.

The keys come in three presets, each complete by itself
(`controls.keyboard.preset`, [D566](architecture.md#decision-records)):

- `kyubi`, the default ([D101](architecture.md#decision-records)): bare
  keys on what has focus, and one chord for each app-wide action.
- `standard`, what a desktop app or a web browser has: no letter does
  anything by itself, and no key waits for another
  ([D568](architecture.md#decision-records)).
- `vim`: Vim's keys and modes, with the chords of `kyubi` that do not
  get in their way.

The tables below hold the keys of all of them. Which has what:

| Keys in the tables | Who has them |
|---|---|
| bare keys (`j`, `r`, `shift-d`, `g g`) outside text | `kyubi` and `vim` |
| `ctrl-w` and a key | `vim` alone |
| `space` and more, the feature modules' own among them ([D564](architecture.md#decision-records)) | `vim` alone |
| `f` and `shift-f` for hint mode, `ctrl-o` and `ctrl-i` | `vim` alone |
| `1` … `9` on a message | `kyubi` alone |

"Vim keys" in the tables means the `vim` preset.
[The kyubi preset](#the-kyubi-preset),
[The standard preset](#the-standard-preset) and
[Lists, messages and windows](#lists-messages-and-windows) say what is
different in each. Until 2026-12-26 Vim's keys were a setting of their
own on top of either preset; whoever had it on has the `vim` preset now
([A keymap that changes](#a-keymap-that-changes)).

### Key contexts

```mermaid
flowchart TB
    Root["Root (gpui-component)"] --> Workspace
    Workspace --> TabGroup
    TabGroup --> Panel["Panel view=… region=… preview?"]
    Panel --> Navigation
    Navigation --> RoomList
    Panel --> Timeline
    Panel --> ThreadPanel
    ThreadPanel --> Timeline2["Timeline"]
    ThreadPanel --> Composer2["Composer"]
    Timeline --> TimelineEvent
    Timeline2 --> TimelineEvent2["TimelineEvent"]
    Panel --> Composer
    Composer --> Input["Input (gpui-base TextareaState)"]
    Composer2 --> Input2["Input (TextareaState)"]
    RoomList --> Input3["Input (filter)"]
    Root --> Palette["Palette mode=commands|switcher"]
    Palette --> Input4["Input (query)"]
    Root --> HintMode
    Root --> Dialog["dialogs, media viewer"]
```

Overlays are mounted under `Root`, outside `Workspace` (**proposed**).
GPUI runs key bindings before `on_key_down` listeners (`gpui-pre` 0.3.14
`src/window.rs`, the dispatch loop precedes
`finish_dispatch_key_event`). An overlay inside `Workspace` would
therefore see `f`, `space` and `:` taken by workspace bindings before
its own handlers ran, and hint mode's own alphabet contains `f`. Mounted
under `Root`, no workspace, tab-group or panel binding matches while an
overlay has focus. The overlay's focus trap keeps `Root`'s `tab` binding
from moving focus out.

Three facts about GPUI's matcher shape the keymap. All were read in
`gpui-pre` 0.3.14 (`src/keymap.rs`, `src/keymap/context.rs`,
`src/window.rs`):

1. **Deeper contexts win; later bindings win at equal depth.** A
   binding's depth is the deepest position in the focused element's
   context stack at which its predicate matches. Among bindings for the
   same keystrokes, the deepest wins, and at equal depth the one added
   later wins.
2. **Bindings beat typing.** When a binding matches, GPUI dispatches it
   before text input, unless the key event has `prefer_character_input`
   set. On Windows that flag is set only for dead keys and AltGr input
   (`gpui-pre-windows` 0.3.14, `src/events.rs::process_key`). So a
   bare-letter binding in `Workspace` would fire while the user types in
   the composer.
3. **`!X` means "X nowhere on the stack".** A `Not` predicate fails if
   `X` matches at any depth of the full stack. An identifier such as
   `RoomList` matches whenever `RoomList` is on the stack, including
   when its filter `Input` is focused.

Hence two rules (**proposed**):

- **Every binding whose first keystroke is a printable key without
  `ctrl`, `alt` or `cmd` has `!Input` in its predicate.** The tables
  mark these "not in text". The conflict checker reports violations
  ([below](#conflict-detection)).
- **Overrides of `gpui-base`'s bindings in the `Input` key context are
  written `Composer > Input`** (or `Palette > Input`,
  `RoomList > Input`). Every `gpui-base` text field pushes that context,
  the multi-line `TextareaState` of the composer as well as the
  single-line `InputState` of filters and queries. Such a predicate
  matches at the `Input`'s depth, which is the same depth as
  `gpui-base`'s own `Input` bindings. kyubi's bindings are added after
  `gpui_component::init` installs its own, so kyubi's win. `gpui-base`
  0.11.0 binds, among others, `enter`, `shift-enter`, `secondary-enter`,
  `escape`, `up`, `down`, `tab`, `shift-tab`, `pageup` and `pagedown` in
  `Input`, and, on Windows and Linux, `ctrl-a`, `ctrl-c`, `ctrl-x`,
  `ctrl-v`, `ctrl-z`, `ctrl-y`, `ctrl-f` (search) and `ctrl-h` (replace)
  (`src/input/base/state.rs`). It binds neither `ctrl-w` nor `ctrl-k`.
  On Windows and Linux it binds `ctrl-backspace` to
  `input::DeleteToPreviousWordStart` (`alt-backspace` on macOS), the
  action kyubi also binds to `ctrl-w` in `Input` (gpui-base 0.11.0
  `src/input/base/state.rs`, read 2026-11-29).

### Multi-stroke sequences and the 1 s timeout

GPUI keystrokes separated by spaces form sequences (`"ctrl-w l"`).
`gpui-pre` 0.3.14 declares
`pub(crate) const PENDING_INPUT_TIMEOUT: Duration = Duration::from_secs(1)`
in `src/window.rs`. kyubi cannot change it. The timeout is not armed for
every pending sequence. It is armed only when one of these holds:

- the keystrokes typed so far are themselves a complete binding, so GPUI
  must decide between the short and the long binding. This holds only
  when the long binding was bound after the winning short one: for one
  bound before it, the sequence is not pending, GPUI runs the short
  binding at once and the long one can never be typed
  (`Keymap::bindings_for_input` in `src/keymap.rs`, read 2026-12-19);
- the focused element's input handler accepts text and the keystroke has
  a character (`key_char`), so the character must eventually be typed;
- the pending input is a lone modifier key;
- a timeout was already running for this sequence.

Otherwise the sequence waits until the next keystroke, with no limit.
Pending input is also dropped when focus changes:
`Window::pending_input` returns it only for the focus it started in.

Consequences for kyubi (**proposed** rules):

1. **No default binding is a strict prefix of another in overlapping
   contexts.** Then no sequence has a one-second ambiguity, and `g`
   followed by a pause and then `g` still means `g g`. The conflict
   checker reports user bindings that create such prefixes.
2. **No sequence that starts with a printable key is bound in a context
   that can contain a text input.** Otherwise every typed `j` would wait
   a second to see whether `k` follows (the vim `jk` escape trick). This
   is the `!Input` rule again.
3. **No default sequence is bound in a context that can contain a text
   input, chord prefixes included.** Out of habit, users press `ctrl-w`
   in a text field. In vim's insert mode and in readline it deletes the
   word before the cursor (Vim's `insert.txt`, `i_CTRL-W`); in browsers
   and editors on Windows and Linux it closes a tab. A `ctrl-w` prefix
   in the composer would turn the letters typed next into window
   commands: "quick" would run `ctrl-w q` and close the panel, and
   "hello" would run `ctrl-w h` and send "ello" as bare keys to another
   panel, moving focus and with it the account that sends receipts. So
   every `ctrl-w` sequence is bound `TabGroup && !Input`. In `Input`,
   `ctrl-w` alone is bound to gpui-base's
   `input::DeleteToPreviousWordStart`, the insert-mode meaning. From a
   text input, window commands are one `escape` away, or in the palette.
   A composer in Vim's Normal mode is the exception (D563): letters are
   not typed there, and `ctrl-w` leads the window commands. Vim also
   accepts a ctrl chord as the second keystroke (`CTRL-W CTRL-H` for
   `CTRL-W h`, Vim's `windows.txt`). kyubi does not bind those forms in
   text either. Each collides with an editing chord that the habit would
   produce next, such as `ctrl-h` (backspace in readline, replace in
   gpui-base), `ctrl-v` (paste) or `ctrl-w` again. Two facts matter for
   user bindings that put a chord prefix into a text context anyway. On
   Windows a `ctrl-letter` keystroke carries no `key_char`, because GPUI
   drops control characters from `ToUnicode`'s result (`process_key`),
   so the text-input timeout is not armed; macOS and Linux are
   [Q43](open-questions.md#settled-by-a-test-or-prototype). Whether GPUI
   types the keystrokes of an unmatched pending sequence into the input
   was [Q109](open-questions.md#settled-by-a-test-or-prototype),
   answered by a test on 2026-12-14: it does, once the sequence fails or
   times out, unless a held keystroke is bound on its own (then its
   binding runs) or focus moved (then it is dropped). The conflict
   checker reports every such user binding
   ([Conflict detection](#conflict-detection)).
4. **The which-key overlay pauses an armed timeout while it is shown**,
   using `Window::set_pending_input_timeout_paused`, so reading the
   overlay never races the flush. Under rule 1 this rarely matters for
   the default keymap.

### Default keymap

**Proposed.** `secondary` is GPUI's portable modifier: `cmd` on macOS,
`ctrl` on Windows and Linux; `KeyBinding::load` resolves it per OS. "Not
in text" means the predicate includes `&& !Input`. Action names are
illustrative of their namespaces; the registry fixes them. Keys such as
`?`, `<`, `+` and `:` depend on the keyboard layout
([Q45](open-questions.md#settled-by-a-test-or-prototype)).

#### Workspace

Context `Workspace`. These work anywhere in the window unless marked.

| Keys | Action | Not in text |
|---|---|---|
| `secondary-shift-p`, `f1` | `palette::Open` | |
| `:` | `palette::Open` | yes |
| `secondary-k` | `switcher::Open`, the [quick switcher](#quick-switcher), in every preset; again closes it | |
| `space space` | `switcher::Open`, with Vim keys | yes |
| `secondary-j` | `hint::Start`: label every element on screen that can be pressed and every tab group; a label does what a click on its target does, and one finished with `shift` opens its target in a split where it can be ([Hint mode](#hint-mode), D122) | |
| `f` / `shift-f` | with Vim keys alone: `hint::Start` / `hint::StartSplit` (every label opens its target in a split where it can be); `standard` and `kyubi` reach `hint::StartSplit` from the palette | yes |
| `?` | `help::Bindings` (all bindings for the focused context) | yes |
| `secondary-,` | `workspace::OpenSettings`, the window's settings ([SettingsEditor](#settingseditor)) | |
| `space o r` / `o s` / `o k` / `o a` | open the navigator (D38; the room list before M3) / settings / keymap editor / account manager; an open one is focused, so `space o r` is the way to reach the navigator wherever it is | yes |
| `secondary-shift-y`, with Vim keys `space o y` too | open the privacy dashboard, or focus it where it is (`privacy::OpenDashboard`, D590, D598); the chord works in text too | yes |
| `space o shift-t`, with Vim keys; the palette | open the theme editor in the right dock, or focus it where it is (`theme_editor::Open`, D889) | yes |
| `space o n` | open the inbox in the bottom dock, or focus it where it is (`notifications::OpenInbox`, D430) | yes |
| `space n n` | open the next unread room of any account, mentions first (`notifications::OpenNextUnread`, D430) | yes |
| none; the palette | open the room of the latest desktop notification, through the account it names first (`notifications::Open`, built 2026-12-05, D62); activating a notification dispatches the same action with its number (`id`) | |
| `space n f` | go to the user's newest message whose file gives something away, and show what (`media::ShowExposed`, D581; [Metadata of files](#metadata-of-files)) | yes |
| `space n p` / `n shift-p` | check the user's own older photos for what they give away, downloading those that are not here (`media::CheckOlderPhotos`, D584) / start no further download (`media::StopCheckingPhotos`) | yes |
| `space n d` | turn "do not disturb" on until kyubi exits, or off again (`notifications::DoNotDisturb`, built 2026-12-05: the session toggle of `notifications.messages.enabled`; the timed form `{ "minutes": n }`, through the palette or `kyubi-ctl do`, built 2026-12-07, ends by itself when the core's `dnd_holds` says it no longer holds, and since 2026-12-13 says so in the status line) | yes |
| `space q m` / `q u` | `notifications::Mute` / `notifications::Unmute`: mute the room for a while, or take the mute off ([Quiet](#quiet), built 2026-12-22); `standard` and `kyubi` reach them through menus and the palette | yes |
| `space q n` | `notifications::Levels`: choose how much the room notifies ([Quiet](#quiet), D500, built 2026-12-23); `standard` and `kyubi` reach it through menus and the palette | yes |
| `space q e` | `notifications::SetRoomMentions`: have `@room` count as a mention in the room, or no longer ([Quiet](#quiet), D506, built 2026-12-26); `standard` and `kyubi` reach it through menus and the palette | yes |
| `space q w` / `q r` | `notifications::Why`: say why the selected message did or did not notify, or whether the room notifies now | yes |
| `space o t` | open the [tasks](#tasks) in the bottom dock, or focus them where they are (`tasks::Open`, built 2026-12-23, D680) | yes |
| `space o shift-t` / `o l` | open Tor status (not built) / log viewer | yes |
| `space o shift-l` | `log::OpenReports`: show the [reports of freezes and crashes](#reports-of-freezes-and-crashes), or put them away (built 2027-01-01, D1160); the other presets reach it through the log viewer, its menu and the palette | yes |
| `space o m` / `o i` / `o h` / `o b` | open members / room info / thread list / space browser for the focused room | yes |
| `space o /` | search every room of the focused account (`search::InAccount`); `/` in a timeline searches that room ([Search](#search)) | yes |
| `space o v` | `verification::Open`: the verification panel of the focused panel's account, of the one selected in the account manager, or of the only account (built 2026-12-07; [Verification](#verification-panel)) | yes |
| `space o c` | `account::OpenSettings`: the settings on the tab of the focused panel's account, of the one selected in the account manager, or of the only account; with `account`, of that one by its place on the rail (built 2026-12-23, D660). The other presets reach it through the account's menu and the palette | yes |
| `space o f` | `features::Open`: the Labs view, each account's experiments and finished feature modules and why each is active or not (built 2026-12-13; [Labs view](#labs-view)); the `standard` preset reaches it through the palette | yes |
| `space d h` / `d l` / `d j` | `workspace::FocusDock(side)`: focus the left / right / bottom dock, showing it if hidden | yes |
| `space d shift-h` / `d shift-l` / `d shift-j` | `workspace::ToggleDock(side)`: show or hide that dock | yes |
| `space d a h` / `d a l` / `d a j` | `workspace::ToggleDockAutoHide(side)`: turn auto-hide on or off for that dock | yes |
| `space d n` / `d g` / `d t` | `notifications::ToggleInbox` / `workspace::ToggleLog` / `tasks::Toggle`: show the inbox / the log viewer / the tasks, or hide their dock while they are on screen there (built 2026-12-23, D436) | yes |
| `space d <` / `d >` | `workspace::ResizeDock`: the focused side dock, or from the centre the most recent side dock in `mru`, narrower / wider by 2 em | yes |
| `space d -` / `d +` | `workspace::ResizeDock`: the bottom dock shorter / taller by 1 line | yes |
| `space m l` / `m j` / `m c` | `workspace::MoveToRegion(region)`: move the focused panel to the right / bottom dock / centre; the left dock is the navigator's (D94) | yes |
| `space m w` | `workspace::MoveToWindow`: move the focused panel to another window, or a new one, from a picker | yes |
| `space m shift-l` / `m shift-j` / `m shift-c` / `m shift-w` | `workspace::MoveGroupToRegion(region)`, `workspace::MoveGroupToWindow`: the same for the whole focused group, all its tabs at once | yes |
| `space l t` | `link::SetTarget`: hint labels on every tab group but the navigator's sidebar (D94); the chosen one becomes the focused panel's target | yes |
| `space l f` | `link::ToggleFilter`: hint labels on the panels that can drive this one; toggles a filter link | yes |
| `space l c` | `link::Clear`: clear the focused panel's links (back to the default target) | yes |
| `space l shift-c` | `link::ClearIncoming`: clear the target links that name the focused group | yes |
| `space w s` / `w o` / `w r` | save the workspace as a layout (`workspace::SaveLayout`) / list the layouts, to open, rename, replace or delete one (`workspace::OpenLayout`) / reset to `classic` (`workspace::ResetLayout`) ([Layout presets and saved layouts](#layout-presets-and-saved-layouts)) | yes |
| `space w n` / `w shift-n` | `workspace::FocusWindow`: focus the next / previous kyubi window | yes |
| `space b s` / `space b r` | `broadcast::Stop` / `broadcast::RetryFailed`: stop sending to several rooms / send again to those that did not get the message ([Sending to several rooms](#sending-to-several-rooms)) | yes |
| `ctrl-o` / `ctrl-i` | `workspace::JumpBack` / `workspace::JumpForward`: the previous / next room, thread or space panel in the jump list, reopened if it was closed; back leads to the one last looked at while no tab group has it in front (D205) | yes |
| `secondary-shift-t` | `workspace::ReopenClosed`: reopen the most recently closed panel; also in a tab's menu in the centre, "Reopen closed tab" | |
| from the palette; until 2026-12-26 `secondary-1` … `secondary-9` in `standard` | `workspace::FocusGroup(n)`: the nth centre group in reading order | |
| `secondary-shift-n` | `workspace::NewWindow` | |
| `secondary-shift-k`, `space k l` | `app::Lock`: lock Kyubi ([Locking](#locking)) | the sequence: yes |
| `space k s` / `k c` / `k r` | `passphrase::Set` / `Change` / `UseKeyring`: protect Kyubi with a passphrase, change it, or keep the keys in the system's keyring | yes |
| `secondary-=`, `secondary-+` / `secondary--` / `secondary-0` | `app::ZoomIn` / `app::ZoomOut` / `app::ResetZoom`: draw everything larger / smaller / at its usual size, in every preset (built 2026-12-21; [Interface zoom](#interface-zoom)) | |
| `secondary-q` | `app::Quit` | |

#### TabGroup

Context `TabGroup`. Every `ctrl-w` sequence is bound
`TabGroup && !Input`: inside a text input `ctrl-w` deletes the previous
word instead
([Multi-stroke sequences](#multi-stroke-sequences-and-the-1-s-timeout)).
The single chords at the end of the table (`ctrl-tab`,
`secondary-pageup`, `alt-1..9`, `ctrl-shift-pageup`, `cmd-w`) also work
in text.

| Keys | Action | Layout edit | Not in text |
|---|---|---|---|
| `ctrl-w h` / `j` / `k` / `l` (or arrow keys) | focus left / down / up / right; at the region's edge, into the dock on that side or back to the centre | `focus_move` | yes |
| `ctrl-w w` / `ctrl-w shift-w` | focus next / previous group of the region in reading order | `focus` | yes |
| `ctrl-w p` | focus the region's previous group (its most recent other group in `mru`) | `focus` | yes |
| `ctrl-w d` | focus the most recent dock (else the first non-empty one: left, right, bottom), showing it if hidden; from a dock, back to the centre | `toggle_dock_focus` | yes |
| `ctrl-w v` | split right, in the centre only (D160); the new group shows a new-tab panel (D105), where choosing the room the active panel shows makes the one deliberate duplicate (both share one draft) | `split` | yes |
| `ctrl-w s` | split below, likewise | `split` | yes |
| `ctrl-w shift-v` / `ctrl-w shift-s` | split the active panel out into a new group right / below | `split_out` | yes |
| `ctrl-w shift-h` / `shift-j` / `shift-k` / `shift-l` | move the active panel into the neighbouring group as a tab, or to a new group at the region's edge | `move` | yes |
| `ctrl-w m` | merge this group's panels into the region's previous group | `merge` | yes |
| `ctrl-w x` | swap with the next group of the region in reading order (the previous one when last) | `swap_next` | yes |
| `ctrl-w shift-x` | flip the parent split between side by side and stacked | `flip_axis` | yes |
| `ctrl-w r` / `ctrl-w shift-r` | rotate the groups of the parent split forward / back | `rotate` | yes |
| `ctrl-w q`, `ctrl-w c` | close the active panel; refused in a dock (D160), as the next two are | `close` | yes |
| `ctrl-w shift-q` | close the group, every tab in it | `close_group` | yes |
| `ctrl-w shift-o` | close every other group of the centre | `close_others` | yes |
| `ctrl-w o`, `ctrl-w z` | toggle zoom | `toggle_zoom` | yes |
| `ctrl-w shift-c` | collapse the group to a strip, focusing the region's previous group, or expand it; not in a dock (D160) | `collapse`, `restore` | yes |
| `ctrl-w shift-t` | move the active panel to a new window | `transfer_within` | yes |
| `ctrl-w u` / `ctrl-w shift-u` | undo / redo the last layout change | `undo`, `redo` | yes |
| `ctrl-w =` | equalize every split of the region | `equalize` | yes |
| `ctrl-w <` / `ctrl-w >` | narrower / wider by `RESIZE_STEP`; in a side dock with no horizontal split, the dock by 2 em | `resize`, `resize_dock` | yes |
| `ctrl-w -` / `ctrl-w +` | shorter / taller; in the bottom dock with no vertical split, the dock by 1 line | `resize`, `resize_dock` | yes |
| `ctrl-tab` / `ctrl-shift-tab`, `secondary-pagedown` / `secondary-pageup` | next / previous tab; from the navigator, of the group its rooms open in (D860) | `activate` | |
| `g t` / `g shift-t` | next / previous tab | `activate` | yes |
| `alt-1` … `alt-9`; on macOS `cmd-1` … `cmd-9`; in `standard` `secondary-1` … `secondary-8` too, and `secondary-9` for the last | activate tab n (`tab_group::ActivateTab {tab}`); from the navigator, of the group its rooms open in (built 2026-12-23, D860) | `activate` | |
| `ctrl-shift-pageup` / `ctrl-shift-pagedown` | move the tab left / right within its group | `move` | |
| `space t l` | list every tab of the group (`tab_group::ListTabs`, D962); Vim keys only | | yes |
| `space t p` | pin the tab or unpin it (`panel::TogglePin`, D963); Vim keys only | `settle_pins` | yes |
| `cmd-w` (macOS only) | close the active panel | `close` | |

`ctrl-w o` toggles zoom rather than closing the other windows as in vim:
zoom is reversible, and it hides the docks without touching them.
Close-others is `ctrl-w shift-o`, and it closes only the centre's other
groups, never a dock's (D17, D160). `ctrl-w =` equalizes the whole
region, as vim's `CTRL-W =` equalizes all windows. The group order
behind `ctrl-w w` and `workspace::FocusGroup` (reading order: top to
bottom, then left to right, on the region's integer geometry) is
computed in `kyubi-core::layout`, like directional focus. `ctrl-w x`
exchanges with the next group in reading order rather than only within
the current row or column, which is where vim's `CTRL-W x` stops (Vim's
`windows.txt`). The `ctrl-w`, dock, move, link and layout bindings all
work only outside text, and in the composer's Normal mode; from another
text field, press `escape` first, or use the palette. The which-key
group names are `space d` "Docks", `space m` "Move to", `space l`
"Links" and `space w` "Layouts and windows". The `ctrl-w` and the
`space` sequences are Vim keys' alone. The `kyubi` preset, the default,
has single chords in place of both, and the palette for the rest
([The kyubi preset](#the-kyubi-preset), D101, D119). The `standard`
preset gives the common actions single chords and leaves the rest to the
menus and the palette ([The standard preset](#the-standard-preset), D50,
D568).

#### Navigation panels

Context `Navigation`, which every navigation panel pushes above its
view's context ([Views](#views)). Where an open lands is decided by the
rules in [Where an open lands](#where-an-open-lands).

| Keys | Action | Not in text |
|---|---|---|
| `enter`, `o`, `l` | open the selected entry: focus it if already open, else open it in the target | yes |
| `p` | open the selected entry as a preview, or only reveal it if it is already open; focus stays here | yes |
| `shift-p` | keep this panel's preview open (`panel::KeepOpen`) | yes |
| `shift-j` / `shift-k` | scroll this panel's preview half a page down / up without focusing it | yes |
| `v` / `s` | open it in a new group right of / below the target group, in the target's region; an open context is focused instead | yes |

In the account list, `enter` selects the entry as the filter for the
panels it drives instead of opening anything. The list starts with an
"All" entry, and `escape` clears the selection, so the driven panels
show everything again. `l` selects like `enter`, and `o` opens the
account manager at that account. These bindings sit in `AccountList`,
which is deeper than `Navigation`, so they win. The navigator filters by
space with its own space tabs instead: `]` and `[` move between them,
and its pinned tab clears the filter ([Navigator](#navigator)).

#### Navigator

Context `Navigator`, inside `Navigation`
([D38](architecture.md#decision-records)).
*Built, 2026-12-01 (M3), minimal:* the navigator replaces M2's room list
in the left dock of the default layout. Its context is the set of the
window's accounts, and it browses one of them at a time; the
all-accounts item is proposed in D38 and not built. The account rail
shows one marker per account of the window's profile, in the order the
accounts were added until the user gives them another
([Arranging the rails](#arranging-the-rails)). The space tabs are a
pinned tab, "Rooms", for the browsed account's rooms that are not spaces
or direct chats and that no space's list holds, a pinned tab for its
direct messages (D176, built 2026-12-21), then one tab per top-level
space it has joined, in the SDK's order; since 2026-12-25 in the user's,
with the subspaces the user pinned and without the spaces taken off
(D940). Which tabs there are, which rooms a tab lists and which tab
stays when the account's spaces change are `kyubi-core` decisions
(`kyubi_core::room_list`, RL-10 to RL-14, RL-16 and RL-17 in
[verification.md §14](verification.md#14-room-list)), which the actor
and the navigator call since 2026-12-05 (TODO.md, "The navigator's lists
from the core"). Each tab's rooms come from one SDK room-list filter
that the account's actor sets on the account's room list, a closure that
converts each room into the core's `RoomFacts` (its key, whether the
account has left it, by `room_facts`, whether it is a space and whether
it is a direct chat) and asks `tab_lists` whether the tab lists it. The
actor converts the SDK's `SpaceFilter`s into the core's `SpaceList`s for
it, a level-0 filter being a top-level space's list, and sets the filter
again when the tab or the space graph changes. The navigator asks
`nav_tabs` for its tabs over the spaces its tab strip shows, which the
core's `strip_after` holds while the SDK replaces the list (RL-20).
Nothing is requested from the server to browse. The core's rule lists a
room unless the account has left it or is banned from it, so an invited
room is listed ([Q137](open-questions.md#for-the-user)), and since
2026-12-22 an invitation to a space too, as a room on the Rooms tab
(RL-24), or on the tab of direct messages when `m.direct` names it,
until the account joins it. Such a row says "Invited" or "Asked to join"
([Invitations and leaving](#invitations-and-leaving)).
Every entry carries the browsed account's marker and opens through that
account alone. When a space browser leaves the space whose tab the
navigator browses, through the browsed account, the navigator browses
the pinned tab (built 2026-12-04, M6, with the core's `First` move,
NV-3). A space left any other way, such as from another client, moves
the navigator too (built 2026-12-05): after every batch of changes to
the browsed account's spaces, the workspace asks the core's
`kept_tab_after` (RL-16) with the tab it browses, the kinds of the
batch's changes and the spaces once the batch is applied, and browses
the pinned tab when the tab's space is gone (`kyubi-ui`'s
`workspace/nav_tab.rs`). matrix-sdk-ui 0.20.0 replaces the list of
joined spaces with a `clear` and an `append`, which two batches may
carry; the core answers a batch that ends in a clear with `Wait`, so the
navigator keeps its tab while the list is briefly empty. The GUI tier's
step `space_left_elsewhere` checks a space left from another device
(built 2026-12-13, not yet run by CI; TODO.md, Spaces).

*Built (2026-12-16), in the look of
[Suzuri](design-language.md#navigator)
([D91, D98](architecture.md#decision-records), living spec in
[design/README.md](design/README.md#navigator-left-dock-d94)):* the
accounts are a row of avatars along the top, the space tabs a column of
avatars down the left, the two pinned ones before them and a `+` that
creates or joins after them (D177), and beside them the chosen tab's
rooms are a tree.

- **The tree** has the tab's plain rooms first, then its subspaces, each
  with its own rooms under it. A room stands under every unfolded
  subspace that holds it (D38), and a subspace in one place, so spaces
  that hold each other end. The rows are the core's
  `kyubi_core::room_order::ordered_rows`, over the account's rooms and
  the direct children of its spaces, which the actor sends from the
  store (`AccountEvent::SpaceChildren`): nothing is asked of the server.
- **The order** of the rooms is `interface.navigator.sort`: by latest
  activity, by name, or as each space orders them (D175, built
  2026-12-21). The button in the tree's head goes on to the next one,
  and its right-click menu names them. While a space is shown, a change
  is for that space alone, which keeps it, and the button's label says
  whose the order is. On the other tabs it changes the usual order,
  which every space without its own follows. "Use the usual order" in
  the menu of the button or of the space's tab is the way back (D450,
  built 2026-12-22).
- **The rows** are `interface.navigator.rows` (D175, built 2026-12-21):
  one line for each room, or a larger picture with the room's latest
  message, cut to fit, under its name. The button beside the last one
  changes them. The snapshot's entries carry the line as `latest`,
  redacted like any message.
- **A space has one line** among them (D454, built 2026-12-26). A
  message that somebody wrote in the space itself, and that is unread,
  stands faded after the space's name, cut to fit, with its sender in
  front. The name takes at most three fifths of the line, and a list too
  narrow for both shows the name. Once the message is read the name
  stands alone.
- **A space's own messages** open as a room does
  (`navigator::OpenMessages`): with a click on the message after its
  name, "Open its messages" in the menu of its row or tab, `m` for the
  selected space and `shift-m` for the one shown. While the shown space
  has something unread of its own, a button with a dot beside its name
  at the head of the list opens it (D454).
- **The marks** at the end of a row are a number or a dot for an unread
  room, an open lock for one that is not encrypted, and an icon for how
  much the room notifies. They stand in one column, and where a row has
  several, that icon stands first and what is unread last (D451). The
  number counts the messages that notify at the room's level (D1145):
  all of them at "All messages", mentions and keywords otherwise, and
  replies in threads with them (D1240). It has the mentions' colour
  while one of them is a mention, and in a direct chat always, unless
  `appearance.colours.direct_counts` is `same` (D1245). Otherwise it has
  the colour of the dot that would stand there, or always the mentions'
  with `appearance.colours.unread_counts` at `mention` (D1146). A room
  with nothing but other unread messages has a dot, in the room's colour
  (`room_list_unread`), unless its level is "Mentions and keywords, no
  unread dot". A room at "Mute" has neither.
- **The icon for how much a room notifies** (D507, built 2026-12-26)
  stands where the room's level is set for the room itself, in kyubi or
  by another client: a ringing bell for "All messages", an `@` for
  "Mentions and keywords", a crossed-out eye for "Mentions and keywords,
  no unread dot", a crossed-out bell for "Mute". A room that is silent
  by its space's or its account's level, or muted for a while (D340),
  has the crossed-out bell too. A room that follows what is set outside
  it has none. The tooltip says the level and who set it, the row's
  label ends in it, and a press opens "Notifications…" for the room, as
  `space q n` does ([Quiet](#quiet)). The snapshot's entries have it as
  `sign`.
- **A folded subspace, a space on the rail and a pinned tab** have the
  number of all the rooms in them, through every subspace, each room
  counted once, or a dot where there is no number and one of the rooms
  has a dot (D501, built 2026-12-23). What is unread in the space itself
  counts too, and an unfolded subspace shows that alone (D454, NL-8). A
  room that is muted for a while is left out (D1240).
- **An account on the rail** has the number of what notifies in all its
  rooms at the top right of its picture, or there a dot where only other
  messages are unread (D1241). Its tooltip says the same. With
  `interface.navigator.open_account_dot` an account with an open tab has
  a small square on the left of its picture (D1246).
- **Folds** are the user's, per account, and last until kyubi quits.
- **Who wrote a room's latest message** stands before it, in a direct
  room too. The name takes at most two fifths of the line, and a list
  too narrow for both shows the message alone (D452, built 2026-12-23).
- **More of the latest message** (D1404, built 2027-01-02) is in the
  tooltip of a row: who sent it, with their picture if that is on this
  computer, and up to twelve lines of it, with its own line breaks. A
  spoiler stays hidden. By default (`interface.navigator.tooltips` =
  `as-rows`) only a row that shows the message has the tooltip, so a
  list of names alone puts no message on the screen; `always` gives it
  to every row and `never` to none. By key, `g m`
  (`navigator::ShowLatest`) opens a card under the list with the whole
  message of the selected room, whatever the setting says. The card
  follows the selection, `pagedown` and `pageup` scroll it, and `escape`
  or `g m` closes it. No server is asked for anything.
- **The filter** field above the tree lists the tab's matching rooms
  flat, each once and from folded subspaces too, the best match first
  (D551, KT-23 to KT-27).
- **Reveal** (`navigator::RevealFocused`) shows the room in view: the
  focused panel's, or from the navigator the one last looked at. It
  browses that account, keeps the browsed space if the room is in it and
  takes the first that holds it otherwise, unfolds what is above it and
  selects it. Focus does not move. Of several rows of the room it
  selects the one nearest to the selection.
- **Always show the open room** (`interface.navigator.follow_open_room`,
  off by default; D453, built 2026-12-25; D1321, built 2027-01-01) does
  the same by itself whenever the focus comes to a panel of a room, also
  from the navigator. Who browses in the navigator is left alone until
  then. It keeps the tree it shows where that has the room, waits while
  there is text in the filter or the form that creates or joins is open,
  and scrolls after the room when new messages move its row. The button
  with the crosshair turns it on and off and looks pressed while it is
  on. A right click on it also shows the open room once.
- **The selection stays on its room** when the list changes, and goes to
  the row that takes its place when the room leaves the list (D824,
  built 2026-12-25).
- **On screen** lists the panels that are shown below the tree, one for
  each tab group, from left to right and from top to bottom, once there
  are two.
- A click previews a room, ready to type in (D200), and a double click
  opens it as a tab that stays (D99); a click on a subspace folds or
  unfolds it. A room's row and a row of *On screen* can be dragged into
  the workspace ([Drag and drop](#drag-and-drop)). A preview's name in
  *On screen* is in italics.

| Keys | Action | Not in text |
|---|---|---|
| `j` / `down`, `k` / `up` | next / previous room of the tree (`navigator::SelectNext`, `SelectPrev`) | yes |
| `a` / `shift-a` | browse the next / previous account on the rail (`navigator::NextAccount`, `PrevAccount`) | yes |
| `1` … `9` | browse the account at that place of the rail (`navigator::BrowseNthAccount {place}`) | yes |
| `>` / `<` | move the browsed account one place to the right / left on the rail (`navigator::MoveAccountRight`, `MoveAccountLeft`, D941) | yes |
| `]` / `[` | the next / previous space tab (`navigator::NextTab`, `PrevTab`) | yes |
| `}` / `{`, `alt-down` / `alt-up` | move the space shown one place down / up on the space rail (`navigator::MoveSpaceDown`, `MoveSpaceUp`, D940) | yes |
| `enter`, `o` | open the selected room through the browsed account as the preview and focus it, or fold or unfold the selected space (`navigator::Open`) | yes |
| `i` | the same, and go to the room's composer, as a click does (`navigator::Write`, D205) | yes |
| `shift-enter` | open the selected room as a tab that stays, and focus it (`navigator::OpenTab`) | yes |
| `p` | open it as a preview, which the next preview replaces; focus stays (`navigator::Preview`) | yes |
| `g m` | show the selected room's whole latest message in a card under the list, which follows the selection, or close that (`navigator::ShowLatest`, D1404) | yes |
| `l` / `right` | unfold the selected space, or open the selected room (`navigator::Expand`) | yes |
| `h` / `left` | fold the selected space, or go up to the space the entry is under (`navigator::Collapse`) | yes |
| `z` | fold or unfold the selected space (`navigator::ToggleFold`) | yes |
| `/` | put focus in the filter (`navigator::FocusFilter`); there `down` and `up` move the selection, `enter` opens and `escape` clears the filter and goes back to the tree. Where no room matches, a button and `ctrl-k` (`switcher::Open`) look for the same words in every account and space | yes |
| `v` / `s` | open it in a new group right of / below the target (`navigator::OpenRight`, `OpenBelow`) | yes |
| `m` / `shift-m` | open the messages in the selected space itself, or in the space shown (`navigator::OpenMessages`, D454); `shift-enter`, `v` and `s` on a space open them in the place they name | yes |
| `space r r` | report the selected room to the browsed account's homeserver, through the report dialog (`reporting::ReportRoom`; reporting module, 2026-12-06) | yes |
| `space i a` / `space i d` / `space i c` | accept the selected invitation, decline it, or withdraw the request to join ([Invitations and leaving](#invitations-and-leaving)) | yes |
| `space i l` / `space i s` | ask to leave the selected room, or the space the navigator shows | yes |

`space o r` opens or focuses the navigator (`workspace::OpenNavigator`),
and `space n r` reveals the room in view in it, from any panel
(`navigator::RevealFocused`). From any panel too, `space n m` shows the
direct messages (`navigator::ShowDirect`), `space n s` lists the rooms
in the next order (`navigator::NextSort`), `space n u` takes the shown
space's own order away (`navigator::UseUsualOrder`), `space n v` changes
the rows (`navigator::ToggleRows`), `space n a` has the navigator always
show the open room or stops that (`navigator::ToggleFollow`), and
`space n c` creates or joins (`navigator::OpenCreateJoin`). `space n k`
(keep) pins the subspace selected in the tree to the space rail
(`navigator::PinSpace`), `space n shift-k` takes the space shown off it
(`navigator::UnpinSpace`), and `space n b` puts the account rail at the
bottom or back at the top (`navigator::ToggleAccountRail`).
`navigator::SetSort {sort}` and `navigator::SetRows {rows}` name an
order and the rows for a keymap. `navigator::Select {entry, under}`
selects a row by its room's key, and by the subspace it stands under
where it has several rows. Every selection move, on the rail, the space
tabs and the room tree, is the core's
`kyubi_core::navigator::move_selection` (NV-1 to NV-5, 2026-12-01): it
stops at the ends without wrapping. The rail shows each account's
avatar, the browsed one underlined and with no ring (D127;
[Account identity markers](#account-identity-markers)); the tree's
heading names the browsed account, so its entries carry no marker.

##### Arranging the rails

**Decided** ([D940, D941](architecture.md#decision-records)), built
2026-12-25 (`kyubi-ui`'s `workspace/rails.rs`).

- **By the mouse.** An account is dragged along the account rail and a
  space along the space rail. A line shows between which two it would
  stand, and none is shown where letting go changes nothing. The Rooms
  and Direct messages tabs stay first. The right-click menu of either
  has the same moves by one place.
- **By key and by command.** The keys are in the table above, and the
  palette has each move where there is one to make.
  `navigator::MoveAccount {account, place}` and
  `navigator::MoveSpace {space, place}` are what a drop dispatches.
- **Pinning.** "Pin to the space rail" in the menu of a subspace in the
  tree gives it a tab. "Unpin from the space rail" takes any space off.
  A subspace is then only in the list of the space that holds it, and a
  top-level space is a folded row of the Rooms tab, with its rooms under
  it. The number or the dot on that tab counts them too.
- **The account rail at the bottom**
  (`interface.navigator.account_rail`) is under the rooms and the space
  rail, with the mark of the browsed account on its upper edge. The menu
  of an account changes it.
- **What is kept** is in D940 and D941. The rail changes at once. A move
  that could not be kept goes back, and the status line says why.

**Creating and joining** (D177, built 2026-12-21). The `+` after the
last space opens a dialog in place of the tree, for the browsed account,
which it names. It has three pages, each with one field: a new room, a
new space, and an address, which is a room's, a space's or a user's, or
a Matrix link. A new room is encrypted unless that is turned off; the
dialog says that the name is not. With `labs.encrypted_state` a second
box encrypts the name and topic too, and the dialog then says what the
homeservers still see and that it can't be undone
([D1093](architecture.md#decision-records)). An address goes the way of
a link in a message (LA-8 to LA-10), and the button says whether it
joins or starts a chat. Nothing is joined or made before the button is
pressed; an alias that a joined room claims is looked up first (B263).
What was made or joined opens, if the dialog still has the keys, and the
navigator shows it once the account lists it; otherwise the status line
says that it is there. A failure is told in the dialog, which keeps what
was typed. Browsing another account or space closes the dialog. Context
`NavigatorDialog` in place of `Navigator`, and `CreateJoinField` around
the field:

| Keys in the dialog | Action | Not in text |
|---|---|---|
| `tab` / `shift-tab` | next / previous page (`create_join::NextPage`, `PrevPage`; `create_join::ShowPage {page}` names one) | |
| `secondary-e` | turn a new room's encryption off, or on again (`create_join::ToggleEncryption`) | |
| `secondary-shift-e` | with `labs.encrypted_state`: encrypt the new room's name and topic too, or not (`create_join::ToggleStateEncryption`) | |
| `enter` | create, join or start the chat (`create_join::Submit`) | |
| `escape` | close the dialog; what was sent goes on (`create_join::Cancel`) | |

#### Invitations and leaving

**Built on 2026-12-22** ([D280, D281](architecture.md#decision-records);
the core's rule is
[verification.md §95](verification.md#95-joining-and-leaving-a-room)).

A room the account is invited to, or has asked to join, is a row of the
navigator like any other, marked "Invited" or "Asked to join". Opening
it opens a timeline panel whose place for messages and composer is taken
by the **invitation's page**: the room's avatar, name, address, topic
and member count, who sent the invitation and the reason they gave, the
invited account's marker in bold, and the buttons "Accept" and
"Decline", or "Withdraw request". The key context is `Invitation` in
place of `Timeline`. A click on the room, which goes to a joined room's
composer (D205), goes to the page. When the account has joined, the same
panel shows the timeline. Declining asks nothing more, and "Decline with
a reason…" opens a question with a field for it
([D463](architecture.md#decision-records), since 2026-12-23). An
invitation that is taken back, or answered from another device, leaves a
page that says so.

Since 2026-12-23 the page also says
**what this device knows of the sender**
([D282](architecture.md#decision-records)): whether the account has
verified them, or had before their identity changed; whether the
invitation says that the room is encrypted; and the rooms and spaces
shared with them, up to five of each, with how many there are. Since
2026-12-26 those are the ones of every account of the profile, each once
and with a badge for each account in it where there are several
([D283](architecture.md#decision-records)). A room anybody can join is
marked "Anyone can join" and comes after those that take only people
somebody let in. Where the room's name and topic are encrypted (D1093,
since 2026-12-26) the page says so, and that what stands on it may be an
older name, since an invitation can't show the present one. Where the
device knows of nothing in common it says that, and that opening the
profile asks the server; while one of the accounts has not been read, as
when it is paused, it says that there may be more. None of this asks a
server for anything, and it is read again when an account's rooms or
somebody's identity change. Once the user has opened the profile, the
page also lists what the servers answered. Names, topic and reason are
cut; the sender's user ID and the room's address never are. The sender's
name and "Show profile" open their [profile](#profile), which may ask
the homeserver. A page longer than its panel scrolls, by wheel and by
key.

**Leaving asks first**, in the panel it was asked from. The question
names the room and the account, and says how the account could come back
(at any time, while it is in another room that lets it in, by asking, or
only with a new invitation), and where it is so, that the room is empty
afterwards or loses its last administrator. While it waits, the panel's
key context is `LeavingRoom`. The room's panels close once it is left,
in that account alone. Leaving a space opens the leave question of its
[browser](#spacebrowser).

**A reason** can be given in each of these questions (D463, since
2026-12-23), in a field that says that everyone in the room can read it
(`….reason`, key context `ReasonField`). `r` or `tab` (`reason::Focus`)
puts the keys in it. There every letter is text, and `enter`, `tab` or
`escape` (`reason::Leave`) goes back to the answers; `secondary-enter`
answers from the field where the question has that key. The reason typed
when a space is left goes to each room left with it.

| Keys | Where | Action | Not in text |
|---|---|---|---|
| `a`, `secondary-enter` | the invitation's page, the inbox | accept (`room::AcceptInvitation`) | yes |
| `d`, `secondary-backspace` | the invitation's page, the inbox | decline (`room::DeclineInvitation`) | yes |
| `shift-d`, `secondary-shift-backspace` | the invitation's page, the inbox | decline with a reason (`room::DeclineWithReason`) | yes |
| `space i shift-d` | the page, the navigator | the same | yes |
| `u`, `shift-u` | the invitation's page | show the sender's [profile](#profile) as a tab / in a split of its own | yes |
| `j`, `k`, `g g`, `shift-g`; `down`, `up`, `home`, `end` | the invitation's page | scroll it | yes |
| `space i a` / `space i d` / `space i c` | the page, the navigator | accept / decline / withdraw a request to join (`room::WithdrawRequest`) | yes |
| `space i l` | a timeline, the navigator | ask to leave the room (`room::Leave`) | yes |
| `space i j` | a timeline, the inbox | join a room again that one was removed from (`room::JoinAgain`, D438) | yes |
| `space i s` | the navigator | ask to leave the space it shows (`room::LeaveSpace`) | yes |
| `y`, `secondary-enter` | the question | leave (`leave_room::Confirm`) | yes |
| `n`, `escape` | the question | stay (`leave_room::Cancel`) | yes |
| `r`, `tab` | the question | type a reason (`reason::Focus`) | yes |

`enter` alone neither joins nor leaves, so a key pressed a moment too
long on the navigator does not answer an invitation. When another entry
has moved under the navigator's selection since the user chose, an
answer is refused once and says so. The palette offers each action where
it would do something, and the room's [menu](#context-menus) lists them.
A snapshot gives the page as `invitation` and the question as `leaving`,
with the names of its warnings; of the inviter's name and reason, which
other people wrote, it says only that there is one and how long it is.
Of what the device knows it gives the verification, the encryption, how
many rooms and spaces are shared, and for each one listed its number, as
the profile's snapshot gives it, and the accounts in it.

#### Asking to join

**Built on 2026-12-23**
([D740 to D742](architecture.md#decision-records); the core's rules are
[verification.md §144](verification.md#144-asking-to-join)).

Where a room's join rule is `knock`, "Ask to join" stands in place of
"Join": in a space's [browser](#spacebrowser), on a link or an address,
for `/knock`, and after "Join again" was refused. A room with the rule
`knock_restricted` is joined first, and asked when the homeserver
refuses that. While a request waits the browser's row has no button, and
opening it shows the request.

**The question** opens in the panel the user is in. It names the account
that asks, says that the room's members will see its name, its picture
and the reason, and has a field for that reason, which may stay empty.
While it is open the panel's key context is `KnockQuestion`, and in the
field `KnockReason`. A request that failed leaves the question open with
its reason. An answer of the homeserver that comes after the user has
typed or opened something else opens nothing and says so in the status
line.

**The page of a request** is the invitation's page above, with "Withdraw
request". Once it ends the page says how: turned down, with the reason
that came with it, or banned. "Ask again…" opens the question anew,
except after a ban. The panel keeps the room's name, which the room list
has lost by then. A room that lets the account in shows its invitation,
headed "You asked to join, and were let in".

**Those who can answer** see a button with the number who ask in the
room's header and in the Manage view, and "Who asks to join" in the
room's menu. Each opens the members view at *Asking to join*, where a
row has the reason under the name, on one line, and the whole of it in
its tooltip, and the buttons "Let in" and "Turn down" where the account
may do that. While people are marked the acts are for them all, by key
or from the menu. The other acts there are those on any member. The
requests to all rooms stand on the inbox's tab Requests
([The inbox](#the-inbox)).

| Keys | Where | Action | Not in text |
|---|---|---|---|
| `y`, `secondary-enter` | the question | send the request (`knock::Confirm`); in the field `secondary-enter` alone | yes |
| `n`, `escape` | the question | send nothing (`knock::Cancel`) | yes |
| `r`, `tab` | the question | go to the reason (`knock::FocusReason`) | yes |
| `enter`, `escape`, `tab` | the reason's field | back to the buttons (`knock::LeaveReason`) | |
| `a`, `secondary-enter` | the page of a request that was turned down | ask again (`room::AskToJoin`) | yes |
| `space o shift-m` | a timeline, the navigator, the Manage view | who asks to join (`timeline::OpenRequests`) | yes |

`enter` alone never sends a request. A snapshot gives the question as
`knock` and the lists as `requests`; of a reason it says only how long
it is, and of a room's name only whether there is one.

#### Reading a room before joining

**Built on 2026-12-23** ([D730, D731](architecture.md#decision-records);
the core's rules are
[verification.md §143](verification.md#143-previews-of-rooms-not-joined)).

`preview::Open` shows the latest messages of a room the account is not
in, where the room lets anyone read them. It is offered wherever such a
room is named, as a button "Preview" and by key: the question before a
link's room is joined, the dialog that joins a room by its address, and
an invitation's page and menu, but for one to a direct chat, which
nobody can read beforehand. In a space's browser the button is "Read
messages", in the summary and in the question before a join. Nothing is
asked of the homeserver before the button or the key is pressed, and a
notice says that it is asked.

The preview is an event panel (D68) in the context
`EventPanel previewing`: `j`, `k` and the other moves, selecting,
copying, links, spoilers and media work as they do there. Its head names
the room, its topic, how many are in it, who may join and the account
that reads, and says why there is nothing to read where there is nothing
(D730). Older messages come only on the user's word, never by scrolling.
A failed reload keeps the messages and is told in the status line. An
answer that comes after the user went on opens nothing, and a notice
says so. A preview draws no question: leaving, and declining with a
reason, are refused there, while a plain decline works. The question
before a request to join is the one exception.

| Keys | Where | Action | Not in text |
|---|---|---|---|
| `p` | a link's question, the invitation's page | preview the room (`preview::Open`) | yes |
| `shift-p` | a space's browser | preview the selected room, or the one asked about | yes |
| `space i p` | the invitation's page, the navigator | preview the invited room | yes |
| `alt-p` | the dialog that joins a room | preview the address's room | no |
| `a`, `secondary-enter` | the preview | join, or ask to join, or accept the invitation, or go to the room where the account is in it by now (`preview::Join`) | yes |
| `r`, `f5` | the preview | load the newest messages again (`preview::Reload`) | yes |
| `b` | the preview | load older messages (`preview::LoadOlder`) | yes |

`enter` alone does not join. *Join* is offered where the room is public
or lets members of its spaces in. "Ask to join…" stands in its place
where the room takes requests, and opens the question of
[Asking to join](#asking-to-join) under the messages; a join the
homeserver forbids leads there too, with the room and the servers the
preview was asked for with. While a request waits the button is "Go to
your request". Once the account is in the room, its timeline, or the tab
of a space, takes the preview's place if the user is still there;
otherwise the preview offers "Go to the room". A closed preview that is
opened again asks anew, and none comes back after a restart (D268). A
snapshot is the event panel's, `opened_from` `preview`, with `preview`:
what the panel says, the request under way, the one that failed, and
what *Join* would do.

#### Sharing older messages

**Built on 2026-12-26**
([D1100, D1101](architecture.md#decision-records); what goes and to whom
is in
[accounts-and-crypto.md](accounts-and-crypto.md#sharing-history-with-somebody-already-in-the-room)).

Somebody who joins an encrypted room without an invitation can't read
what was said before. A member shares it with them by
`/sharehistory <person>`, "Share older messages…" in the person's menu
in the member list, the button of that name in their profile, or the
palette. The menu and the profile have it only in encrypted rooms, for
people who are in them.

**The question** opens in the panel the user is in, over the composer of
a timeline. It names the room, the person and, below, their user ID, and
says what they will be able to read and that this can't be taken back.
What is unusual has a line of its own: another member with the same
name, an identity that is not the first one Kyubi saw, devices that get
nothing. While it is open the panel's key context is `SharingHistory`.
If something changed by the time of the yes, nothing goes, and the
question shows what holds now. A command whose question is ready only
after the user typed or opened something else opens nothing and says so.

**What somebody offers** stands over the composer of the room, a card
for each person, until the user takes it or not. Until then the messages
say that a member can share their keys. A snapshot gives the question as
`sharing_history` and the cards as `offered_history`, with nobody's
name.

| Keys | Where | Action | Not in text |
|---|---|---|---|
| `space i h` | a timeline with a message selected, the members, a profile | ask about that person (`share_history::Open`) | yes |
| `y`, `secondary-enter` | the question | share (`sharing_history::Confirm`) | yes |
| `n`, `escape` | the question | share nothing (`sharing_history::Cancel`) | yes |
| `space i g` / `space i n` | a timeline where one person offers messages | get them / not now (`share_history::GetMessages` / `NotNow`) | yes |

The `space` keys are Vim's; without them the palette and the card's
buttons reach the same.

**Along with an invitation to a space**
([D1104 to D1107](architecture.md#decision-records), built on
2026-12-27). Inviting somebody to a space shows the question before an
act on people, which opens for several people anyway, for one person too
where rooms of the space can go along. Where they could, but the person
has no encryption identity yet, the invitation goes out alone and the
status bar says so. Under what it asks stands a ticked box, "Also share
the older messages of 6 rooms", the button "Choose rooms", which lists
them with a box each, and below it what happens to messages written
until the person joins, one of four: ask me, with my next message there,
as soon as they join, never. It starts at
`security.encryption.share_after_join`. The sending is a
[background task](#tasks) with a step for each room. `/invite --yes`
ticks all rooms and takes the setting's choice. The snapshot has it as
`ahead` in `acting`.

**Who lacks keys** is a card over the composer: "Carol, whom you invited
to Garden, has no keys from you to messages since 3 May", with *Share*
and *Not now*. Several people are one card. The snapshot has it as
`lacking_keys`.

| Keys | Where | Action | Not in text |
|---|---|---|---|
| `a`, `alt-a` | the question | share the ticked rooms, or none (`share_ahead::ToggleAll`) | `a` |
| `o`, `alt-o` | the question | list the rooms or hide them (`share_ahead::ShowRooms`) | `o` |
| `l` / `h`, `right` / `left` | the question | the next or previous choice for later messages (`share_ahead::NextChoice` / `PrevChoice`) | yes |
| `j` / `k`, `down` / `up` | the listed rooms | move (`share_ahead::NextRoom` / `PrevRoom`) | yes |
| `x`, `alt-x` | the listed rooms | tick the room or leave it out (`share_ahead::ToggleRoom`) | `x` |
| `space i k` / `space i shift-k` | a timeline whose card names people | share with them / not now (`share_history::ShareMissing` / `KeepMissing`) | yes |

#### SpaceBrowser

Context `SpaceBrowser`, inside `Navigation`, with
`SpaceBrowser confirming` while a join waits for the user,
`SpaceBrowser previewing` while a child's summary shows,
`SpaceBrowser editing` while a change to the space's rooms waits and
`SpaceBrowser leaving` while the leave question waits
([features-and-mscs.md, Spaces](features-and-mscs.md#spaces)).
*Built, 2026-12-03 (M6):* a panel of context (account, space) that lists
the space's direct children, page by page, through the panel's account
only (SH-1). It opens only where the `spaces` module is active for the
account. Its header and every entry name the account it browses as. The
actions are the module's, in the `spaces::` namespace, with its default
bindings (2026-12-04); their handlers are on space browsers, and
`spaces::OpenBrowser`'s on the navigator too, through the panel's
account, and they reach the browser through the view host (D57). Another
module's action is on a space browser where its `when` predicate matches
the browser's key context (2026-12-13); none does yet. The earlier names
`space_browser::*` and `workspace::OpenSpaceBrowser` are gone.

| Keys | Action | Not in text |
|---|---|---|
| `b` (`kyubi`), `secondary-shift-b` (`standard`), `space o b` with Vim keys | in the navigator or a browser: open the browser of the navigator's space tab, or of the subspace selected in a browser (`spaces::OpenBrowser`) | yes |
| `j` / `down`, `k` / `up` | next / previous child (`spaces::SelectNext`, `SelectPrev`); reaching the last child loads the next page | yes |
| `enter`, `o`, `l` | open the selected child (`spaces::Open`): a joined room's timeline, a subspace's own browser, or the join question for an unjoined room | yes |
| `shift-enter` | ask to join the selected room through the panel's account (`spaces::Join`) | yes |
| `y` / `enter`, `n` / `escape` | while the question waits: join (`spaces::ConfirmJoin`) or not (`spaces::CancelJoin`) | yes |
| `m` | load the next page (`spaces::LoadMore`) of the list that holds the selected child: the space's own, or that of the subspace shown in place above it | yes |
| `right` / `left` | show the selected subspace's children in place (`spaces::Expand`, built 2026-12-05), paged through the panel's account under the core's `descendant_permit`; or stop showing them (`spaces::Collapse`), which on a child shown in place collapses its parent and selects it. Rows shown in place carry their depth (`aria_level`, the snapshot's `depth`) and a subspace whether it is expanded; "browse as" drops every expansion | yes |
| `a` / `shift-a` | browse the space as the next / previous account of the rail (`spaces::NextAccount`, `PrevAccount`): the panel is replaced through `replace_context` and pages through that account from then on (SH-3) | yes |
| `p` | show a summary of the selected child through the panel's account (`spaces::Preview`): the room summary endpoint for a room the account has not joined, its own store for one it has | yes |
| `shift-p` | [read the messages](#reading-a-room-before-joining) of the selected child, or of the one asked about, without joining it (`preview::Open`) | yes |
| `escape` | while the summary shows: close it (`spaces::ClosePreview`); moving the selection closes it too | yes |
| `shift-l` | ask to leave the space through the panel's account (`spaces::Leave`): the question lists the space and the rooms and subspaces under it the account has joined, the space last and alone chosen, each marked where the account is its last owner | yes |
| `j` / `k`, `x`, `y` / `enter`, `n` / `escape` | while the leave question waits: move through its rooms, choose the selected room to leave with the space or not (`spaces::ToggleLeaveRoom`; the space itself stays chosen), type a reason with `r` or `tab` (`reason::Focus`), leave (`spaces::ConfirmLeave`), or not (`spaces::CancelLeave`); other browser actions refuse until it is answered | yes |
| `c` | add a room to the space (`spaces::AddChild`, built 2026-12-05, D63): the browser offers the first local account the core lets change the space's rooms (RL-7) in an `AlertDialog` (`kyubi.panel.space_browser.<p>.edit`), and `enter` opens a room picker over that account's joined rooms, filtered like the palette and answered with the palette's keys (`kyubi.room_picker`, `kyubi.room_picker.item.<k>`) | yes |
| `shift-d` | remove the selected child from the space (`spaces::RemoveChild`), through an account offered the same way | yes |
| `x` | while the room to add is chosen and the account may set its home space: tick or clear "Also make this space the room's home space" (`spaces::ToggleHomeSpace`, built 2026-12-22, D81; also a click on the box), which starts clear | yes |
| `tab`, `y` / `enter`, `n` / `escape` | while a change waits: offer the next account (`spaces::NextEditor`), go on (`spaces::ConfirmEdit`: open the picker, or remove), or not (`spaces::CancelEdit`) | yes |

#### SettingsEditor

Context `SettingsEditor`
([configuration.md](configuration.md#the-settings-ui)).
*Built, 2026-12-01 (M3); rebuilt 2026-12-21
([D150](architecture.md#decision-records)):* `workspace::OpenSettings`
(`secondary-,`, `space o s`, and the settings button in the window bar,
`kyubi.bar.settings`) opens the window's settings, called "Settings"
whatever has the focus, and opening them again focuses them as they are.
Since 2026-12-23 they belong to no account
([D660](architecture.md#decision-records)): `account::OpenSettings`
(`space o c`, "Settings" in an account's menu, and the palette) opens
the same panel on that account's tab. The panel's tab has the settings
icon and no account's avatar or colour.

From the top: the heading and how many settings are listed, the search
field, and the scope tabs: "All profiles", "Profile: <name>" and one for
each account of the profile, with its avatar and its user ID, in the
rail's order. The tabs go on in further lines where they need to, and
scroll past four. The editor opens on the profile. Below them is one
scrolling list of every registered setting under a heading for each
section, and at its left, where the panel is at least 640 px wide, the
sections, each group of related ones under a bold heading (its area,
[D1190](architecture.md#decision-records)). A press on that heading
folds the area, so that its sections leave the list at the left, and
another unfolds it ([D1192](architecture.md#decision-records)); the
settings have the same headings and never fold. While a search is on,
every section with a hit is shown. The section in view is marked as the
settings are scrolled, and the selected setting's after a move or a
press ([D661](architecture.md#decision-records)); in a folded area its
heading is marked. The list keeps the selected setting in view. A row
has the setting's title, description, widget and key, and notes in plain
words: whom a change applies to where that is not the tab's scope, the
default, and what overrides, limits or manages it, on the first two tabs
each account of the profile that has a value of its own among them, from
`inspect`, `occurrences` and the core's `permits`. A bar at its left
edge and a reset button mark a setting the edited file sets. The widget
follows the value's type
([configuration.md](configuration.md#the-settings-ui)). The search's
words and filters are D150's, and the core decides which settings it
lists (SE-1 to SE-8).

A write goes through `Settings::write`, and a refusal shows the
`WriteError`'s text, which names the step and never the value. A YAML
file being edited shows D40's style notice. A move closes the value
field and the list of choices, and so does another scope tab, so what
was typed for one setting or account is never applied to another. When
the account of the tab shown leaves the profile, the editor lists
nothing and says to choose another tab, and until then no key or press
changes a setting. A feature module's settings name it; an
`Experimental` module's come last, under "Labs"
(`kyubi.panel.settings.<p>.heading.labs`); a setting read when an
account's client is built says that it takes effect at the account's
next start; `network.connections.ipv4_only`, read when kyubi starts,
that it takes effect when kyubi is restarted; and
`network.tor.required`, which stops the accounts it rules out as soon as
it is on, that turning it off waits for a restart. On an account's tab a
module whose gate is closed for the account marks its settings "inactive
here"
([features-and-mscs.md](features-and-mscs.md#settings-contributions)).

`network.connections.key_exchange` has the same note as
`network.connections.ipv4_only`.

| Keys | Action | Not in text |
|---|---|---|
| `j` / `down`, `k` / `up` | next / previous setting, or choice while a list of choices is open (`settings_editor::SelectNext`, `SelectPrev`); `settings_editor::Select {key}` selects one by key | letters only |
| `g g` / `home`, `shift-g` / `end` | first / last (`settings_editor::SelectFirst`, `SelectLast`) | letters only |
| `}` / `pagedown`, `{` / `pageup` | the first setting of the section after / before the marked one (`settings_editor::NextSection`, `PrevSection`); `settings_editor::SelectSection {section}` goes to one by name, as a click in the list of sections does | brackets only |
| `z` | fold the area of the marked section in the list of sections, or unfold it (`settings_editor::FoldArea`); `settings_editor::ToggleArea {area}` does it to one by name, as a click on its heading does | yes |
| `shift-z` | fold every area, or unfold them all where none is open (`settings_editor::FoldAreas`) | yes |
| `]` / `right`, `[` / `left` | the next / previous scope tab (`settings_editor::NextTarget`, `PrevTarget`; the arrow keys since 2026-12-23, B661); `settings_editor::SetTarget {scope, account}` picks `application`, `profile`, or `account` with the account's place on the rail, which may be left out where there is only one | brackets only |
| `enter`, `e` | change the selected setting (`settings_editor::Edit`): turn a checkbox over, open a list of choices, or open the value field; `settings_editor::Set {key, value}` gives a setting a value by its text | `e` only |
| `x` / `delete` | remove the setting from the edited file, so that broader scopes show through (`settings_editor::Reset`) | `x` only |
| `shift-y` / `secondary-c` | copy a link to the setting, `kyubi://settings/<key>`, which opens it for whoever clicks it in a message (`settings_editor::CopyLink`, [D710](architecture.md#decision-records)); the button beside each setting's title does the same | `shift-y` only |
| `/` / `secondary-f` | search (`settings_editor::FocusSearch`) | `/` only |
| `o` | open the settings shown in the text editor (`settings_editor::OpenFile`; the "Edit as text" button): for an account, a room or a space a [file without names](configuration.md#editing-sealed-settings-as-text) (D622) | yes |
| `shift-o`, `shift-d` | while that file is open: be done with it, or discard a last save that has a mistake (`settings_editor::FinishText`, `DiscardText`; the "Done" and "Discard last save" buttons) | yes |
| `escape` | empty the search (`settings_editor::ClearSearch`) | |
| `enter` / `escape` in a list of choices or the value field | write it (`settings_editor::Apply`) / close it (`settings_editor::Cancel`) | |
| `enter` / `down`, `escape` in the search field | go to the settings listed (`settings_editor::LeaveSearch`); empty the search and leave it | |
| `secondary-shift-,`, anywhere in the window | open the settings of the focused panel's room, or of the room or subspace selected in the navigator (`room::OpenSettings`); with `space: true`, of the space whose tab the navigator shows | |
| `shift-x` / `shift-delete` | ask before removing everything the room sets of its own (`room::ResetSettings`, with the same `space`) | `shift-x` only |
| `enter`, `y` / `escape`, `n` while it asks | reset it (`room::ConfirmReset`) / change nothing (`room::CancelReset`) | letters only |

*The editor of one room or space, built 2026-12-22
([D146](architecture.md#decision-records)):* the room's menu, a
subspace's and a space tab's ([Context menus](#context-menus)) and
`room::OpenSettings` open an editor for that room alone, seen through
one account. Its only scope tab is "This room" or "This space", and it
lists the settings a room can hold. A row's notes say where a value
comes from, "This room" and "This space" among them. The window knows a
room by its `RoomKey` only: the account's actor has the store report the
room's settings (`Command::ReportRoomSettings`) and makes each change
(`Command::ChangeRoomSettings`), and neither the report nor the panel
holds a room ID. While a change is being saved, a second one is refused.
A value field stays open until its change is made, so a refusal loses
nothing. The report is made again whenever the settings change. An
editor of a room is restored with the session, like its members panel.

"Reset settings" opens that editor, so that what would go is in view,
and asks there (`kyubi.panel.settings.<p>.reset`, with `.confirm` and
`.cancel`; context `SettingsEditor` with `resetting`). It cannot be
undone. Where an old plain table of the account's settings file still
sets something for the room, the editor says so.

The row menu, condition-block targets, the lock file, fan-out and the
confirmation for security-ordered settings are not built (TODO.md).

#### AccountManager

Context `AccountManager`, with `renaming` while its device-rename dialog
is open, `removing` while its removal dialog is, `adding` while its form
for a new account is, and `login_page` too while that waits for the
browser ([Device names in the account manager](#views)); `connecting`
while the form for an account's connection is open, `devices` while its
devices are listed, and `deciding` while signing out or deactivating is
asked about ([Editing an account](#views)). *Built, 2026-12-07:* the
list, the rename dialog and the removal dialog; the form, 2026-12-17;
the account's page, 2026-12-23.

| Keys | Action | Not in text |
|---|---|---|
| `j` / `down`, `k` / `up` | next / previous account (`account_manager::SelectNext`, `SelectPrev`); `account_manager::Select {account}` selects one by position | yes |
| `a` | add an account (`account_manager::Add`): opens the form | yes |
| `tab` / `shift-tab` in the form | next / previous field (`add_account::NextField`, `PrevField`) | |
| `alt-h` in the form | show or hide the field for the homeserver's address (`add_account::ToggleHomeserver`) | |
| `alt-c` in the form | the next connection (`add_account::NextConnection`); `add_account::UseConnection {connection}` takes one by name | |
| `enter` / `escape` in the form | go on to the next field, and in the password log in (`add_account::Submit`) / stop a login, and with none close the form (`add_account::Cancel`) | |
| `alt-b` in the form | log in with the browser (`add_account::SubmitBrowser`) | |
| `ctrl-enter` in the form | go on with OAuth after the form asked (`add_account::UseOAuth`) | |
| `alt-o` / `alt-l` with the login page | open the page in the system's browser, where the account may (`add_account::OpenPage`) / copy its address (`add_account::CopyPage`) | |
| `enter` / `escape` with the login page | hand kyubi the address the browser ended at (`add_account::Answer`) / stop the login (`add_account::Cancel`) | |
| `r` | rename the selected account's device (`account_manager::RenameDevice`): the dialog shows the public-name warning first | yes |
| `enter` / `escape` while `renaming` | go on past the warning to the name field (`device_rename::Continue`) / close the dialog (`device_rename::Cancel`) | yes |
| `alt-g` / `alt-r` in the name field | offer a generated name (`device_rename::Generate`) / ask whether to take the name away (`device_rename::RemoveName`) | |
| `alt-enter` / `escape` at that question | take the name away (`device_rename::ConfirmRemoval`) / go back to the name field (`device_rename::Cancel`) | |
| `enter` / `ctrl-enter` / `escape` in the name field | rename, or with an empty field ask whether to take the name away (`device_rename::Submit`) / send a flagged name as it is (`device_rename::SendAnyway`) / close the dialog (`device_rename::Cancel`) | |
| `c` / `t` / `d` | the selected account's connection (`account::Connection`) / new Tor circuit (`account::NewTorCircuit`) / devices (`account::Devices`) | yes |
| `e` / `v` | another VPN exit for the selected account (`account::NewExit`) / the lists of VPN exits (`vpn_exits::Open`) | yes |
| `i` | show or hide the IP addresses and networks of the relays in the selected account's Tor circuit (`account::ToggleCircuitAddresses`) | yes |
| `p` / `shift-p` | pause the selected account (`account::Pause`) / connect it again (`account::Resume`) | yes |
| `alt-c` / `enter` / `escape` while `connecting` | the next connection (`account_connection::NextConnection`; `UseConnection {connection}` takes one by name) / reconnect that way (`Submit`) / close the form (`Cancel`) | |
| `alt-m` / `alt-i` / `alt-e` / `alt-v` in either form, at the choice of a proxy | fill in a Mullvad exit (`vpn_exits::PickMullvad`) / an IVPN exit (`PickIvpn`) / an exit of the user's own list (`PickOwn`) / the lists (`Open`) | |
| `m` / `i` / `o` in context `VpnExits` | get Mullvad's list (`vpn_exits::FetchMullvad`) / IVPN's (`FetchIvpn`) / load one's own from a file (`LoadFile`) | yes |
| `shift-m` / `shift-i` / `shift-o` / `escape` there | forget that list (`vpn_exits::ForgetMullvad`, `ForgetIvpn`, `ForgetOwn`) / back to what the panel showed (`Close`) | yes |
| `j` / `down`, `k` / `up` while `devices` | next / previous device (`account_devices::SelectNext`, `SelectPrev`; `Select {place}` takes one by its place) | yes |
| `r` / `x` / `shift-x` / `i` while `devices` | rename the selected device (`account_devices::Rename`) / sign it out (`SignOut`) / sign out all but this one (`SignOutOthers`) / show or hide the addresses (`ToggleAddresses`) | yes |
| `f5` / `alt-m` / `escape` while `devices` | ask the homeserver again (`account_devices::Refresh`) / the homeserver's page for them (`ManageOnPage`) / back to the account's page (`Close`) | |
| `enter` / `alt-e` / `alt-r` / `escape` while `deciding` | go on, with the word or the password typed (`account_deed::Confirm`, `SendPassword`) / ask that the messages be erased too (`ToggleErase`) / once deactivated, remove the account from Kyubi (`ForgetHere`) / close the question while nothing is out (`Cancel`) | |
| `alt-o` / `alt-l` with the homeserver's page | open it in the system's browser, where the account may (`account_devices::OpenPage`, `account_deed::OpenPage`) / copy its address (`CopyPage`) | |
| `shift-d` / `shift-f` | remove the selected account, signing its device out (`account_manager::RemoveAccount`) / forget it locally, without the sign-out (`account_manager::ForgetAccount`): both open the removal dialog | yes |
| `enter` / `ctrl-enter` / `alt-r` / `alt-e` / `escape` while `removing` | remove as the dialog says (`account_removal::Confirm`) / go on past the key-loss warning (`account_removal::ConfirmKeyLoss`) / set up recovery first instead (`account_removal::SetUpRecoveryFirst`) / save the keys to a file first, where recovery is set up and some are on this device only (`account_removal::ExportKeysFirst`) / close the dialog (`account_removal::Cancel`) | yes |

#### Labs view

Context `Features`. *Built, 2026-12-13; "Labs" since 2026-12-26
([D651](architecture.md#decision-records)):* `features::Open`
(`space o f`) opens it. For each account it lists the experiments, which
are the modules with a switch (`labs.<id>`), or says that this version
has none, and under them the finished modules, whose work depends on the
server alone. Each module stands with its title, "On", "Off" or
"Waiting", and why in a few plain words: that the server has not
answered yet, the check that failed when the module is inactive (its
switch, the network policy, the server, the capability), or the server
tier when it is active, for example "Part of the Matrix version the
server has" ([features-and-mscs.md](features-and-mscs.md#the-gate)).
Under a module it lists each of its background services that reported a
status (`AccountEvent::ServiceStatus`) with the word it reported last; a
module's are dropped when its services stop. A word that arrives when
the module's services do not run, such as one sent just before the stop,
is not shown (*built, 2026-12-15*, the core's `status_counts`, GT-15).

Each account has two lists
(`kyubi.panel.features.<p>.account.<n>.experiments` and `….finished`) of
one item per module (`….account.<n>.module.<id>`), labelled with the
module's title, the reason and the statuses. The snapshot's `features`
model gives the modules of both, in module order, as codes (protocol
19); the view's name in snapshots and saved layouts is still `features`.
The view has no selection or keys of its own, sends no command when it
opens, and does not show room-level resolutions.

#### LogViewer

Context `LogViewer`. `workspace::OpenLog` (`space o l`) opens the log
viewer in the bottom dock, or focuses it where it is, and gives a dock
that nobody has sized 16 lines, or two fifths of a window too low for
that ([D108, D155, D268](architecture.md#decision-records)). It is a
table: one row a record, under a header of six columns, each a button
that sorts by its column and reverses the sort on a second press.

| Column | Shows | First press sorts |
|---|---|---|
| Time | local time to the millisecond | oldest first, by the order recorded |
| Level | `error` to `trace`, coloured | most severe first |
| Account | the account's user ID, or its `acct-id` tag once it is gone | A to Z, records of no account first |
| Event | the event's name | A to Z |
| Source | the module that emitted it | A to Z |
| Details | the event's message, then its other fields and its spans' as `name=value`, in the clear; escaped as an identifier is where a value holds one | A to Z |

Resting the mouse on a cell shows its whole value in a tooltip, the time
with its day; in the details cell the tooltip is of the one field under
the pointer, with its name. It wraps, and a value of more than 1,200
characters is cut there and says how many more it has: the fields under
the table (`enter`) hold every value whole. A line over those fields
gives the selected record's other cells whole, so the keyboard reaches
what the tooltips say.

Two rows a column does not tell apart stand in the order recorded. The
opposite direction is the exact reverse of the first. The table opens
sorted by time, oldest first, following the newest record. Only an order
by time follows it: sorting by another column stops that, and
`log::ToggleFollow` then goes back to time, oldest first. A selected
record stays selected when the order changes.

Rows are chosen as in a file list
([D157](architecture.md#decision-records)). A click selects its row
alone. A click with `secondary` (`ctrl`, or `cmd` on macOS) adds the row
to the selection or takes it off (`log::MarkRecord`). A click with
`shift` selects the rows from the one the keys are on to it in place of
the others, and with `secondary` and `shift` beside them
(`log::SelectTo`). The keys do the same: `x` marks the row they are on,
after which they move without changing the selection until `u`. The row
the keys are on has a bar at its left edge while it may differ from the
selection. Records keep their selection under another sort; one the
filter or the ring drops loses it, and where it was the one the keys are
on, they go on from the first selected one left.

| Keys | Action | Not in text |
|---|---|---|
| `j` / `down`, `k` / `up` | select the next / previous row | yes |
| `g g`, `home` | select the first row | yes |
| `shift-g`, `end` | follow the newest record, sorted by time, or stop | yes |
| `v` | start or end a range (a `shift`-click takes in the rows up to it) | yes |
| `x` | mark the row, or take its mark off; an open range is kept as marked rows | yes |
| `u` | take every mark off | yes |
| `secondary-a` | select every record shown | yes |
| `s` / `shift-s` | sort by the next column / reverse the sort | yes |
| `y` (`secondary-c` in `standard`) | copy the selected records as JSON Lines, unredacted | yes |
| `shift-y` (`secondary-shift-c` in `standard`) | copy the selected records as JSON Lines, redacted | yes |
| `enter` | show or hide the selected record's fields, one a line | yes |
| `l` / `right`, `h` / `left` | the next / previous of those fields | yes |
| `/` | edit the query; there `escape` clears it and `enter` keeps it | yes |
| `1` … `5` | keep `error` … `trace` and above | yes |
| `a` | keep the account of the panel focused before | yes |
| `shift-l`, `shift-x` | set / reset the session's `advanced.logs.filter` | yes |
| `r` | show the reports of freezes and crashes (`log::OpenReports`, D1160) | yes |

With Vim keys `f` and `shift-f` stay hint mode's. The rows are a
`uniform_list` (`kyubi.panel.log.<p>.list`) whose items are labelled
with the record's names and types alone; a value and an account's user
ID, in a tooltip too, are drawn as text with no role, so neither the
accessibility tree nor the snapshot's `log` model holds one.

##### Reports of freezes and crashes

*Built (2027-01-01, [D1160](architecture.md#decision-records)).* After
the window did not respond for five seconds and then went on, the status
bar says that there is a report of it; after a freeze that did not end,
or a panic, it says so at the next start. The log viewer's "Reports"
button, "Freezes and crashes" in its menu, `r` and the palette open the
list, a dialog over the window: each report with what it is about and
its time, newest first, and under them the text of the selected one.
What is in a report is in
[privacy-and-security.md](privacy-and-security.md#reports-of-freezes-and-crashes).

Context `FreezeReports`. Every key has its button or row for the mouse.

| Keys | Action |
|---|---|
| `j` / `k`, `down` / `up` | select the next or previous report (`freeze_reports::SelectNext`, `SelectPrev`) |
| `pagedown` / `pageup`; with Vim keys also `ctrl-d` / `ctrl-u` | scroll its text (`freeze_reports::PageDown`, `PageUp`) |
| `y`, `secondary-c` | copy its text (`freeze_reports::Copy`) |
| `d`, `delete` | delete it, after a question that `enter` answers with yes and `escape` with no (`freeze_reports::Delete`, `Confirm`) |
| `escape` | close the dialog (`freeze_reports::Close`) |

#### Notifications

The inbox ([The inbox](#the-inbox), D430), beside the keys of
[navigation panels](#navigation-panels).

| Keys | Action |
|---|---|
| `j` / `k`, `down` / `up` | select the next or previous row (`notifications::SelectNext`, `SelectPrev`) |
| `g g` / `shift-g`, `home` / `end` | select the first or last row (`notifications::SelectFirst`, `SelectLast`) |
| `enter` | open the row's room, at the message for a message's row (`notifications::OpenSelected`) |
| `i` | the same, and go to the room's composer, as a click does (`notifications::WriteSelected`, D205) |
| `p` | show the row's room as a preview and stay here (`notifications::PreviewSelected`) |
| `v` / `s` | open it in a split to the right or below (`notifications::SplitSelected {direction}`) |
| `w` | open the row's message in another account that has it, by default the first (`notifications::OpenAs {account}`, D1249) |
| `shift-r` | mark the row's room read, through its own account (`notifications::MarkRead`, D431) |
| `m` | mark the row's room read for its account only, where others have its messages too (`notifications::MarkReadAlone {room}`, D1249) |
| `shift-a` | mark every unread room the filter shows as read, after a question (`notifications::MarkAllRead`, D431) |
| `e` | list all messages of the row's room, or the newest five again (`notifications::ShowMore`) |
| `b` | show or hide the bans from rooms one was never in (`notifications::ToggleBans`, D439) |
| `o` | look for the unread messages of the row's room that are not loaded (`notifications::LookFurther`, D434, D1244) |
| `O` | look through every room that was not checked further back, as a background task (`notifications::CheckRooms`, D1244) |
| `]` / `[` | the next or previous tab, and round (`notifications::NextTab`, `PrevTab`; `notifications::SetTab {tab}`, which also opens the inbox; D437) |
| `}` / `{` | on the Messages tab, the next or previous filter, and round (`notifications::NextFilter`, `PrevFilter`; `notifications::SetFilter {filter}`, which also shows that tab) |
| `a`, `secondary-enter` / `d`, `secondary-backspace` | on the Invites tab, accept or decline the selected invitation (`room::AcceptInvitation`, `DeclineInvitation`, D280) |
| `shift-d`, `secondary-shift-backspace` | on the Invites tab, decline the selected invitation with a reason, after a question under the tabs (`room::DeclineWithReason`, D463) |
| `a`, `secondary-enter` | on the Requests tab, let the selected person in (`notifications::LetIn`, D1080) |
| `d`, `secondary-backspace` / `shift-b` | on the Requests tab, turn the selected person down or ban them, after a question that takes a reason (`notifications::TurnDown`, `BanAsker`) |
| `u` / `shift-u` | on the Requests tab, show the selected person's profile, or to the right (`person::Open`, `person::OpenRight`) |
| `r` | on the Messages and the Removals tab, show or hide what was already read (`notifications::ToggleRead`) |

#### PrivacyDashboard

The privacy dashboard ([The privacy dashboard](#the-privacy-dashboard),
D590). `privacy::Fix`, `Dismiss` and `Check` take the finding or the
account as an argument too, for the palette and `kyubi-ctl`.

| Keys | Action |
|---|---|
| `j` / `k`, `down` / `up` | select the next or previous line (`privacy::SelectNext`, `SelectPrev`; `privacy::Select {account, finding}`) |
| `g g` / `shift-g`, `home` / `end` | select the first or last line (`privacy::SelectFirst`, `SelectLast`) |
| `enter` | do what the finding's first button does; on an account, open it in the account manager (`privacy::Fix {finding, way}`) |
| `s` | open the settings editor at the finding's setting (`privacy::Fix {way: setting}`) |
| `r` | reset the rooms that set the setting themselves (`privacy::Fix {way: rooms}`) |
| `x`, `delete` | dismiss the finding, or bring a dismissed one back (`privacy::Dismiss`) |
| `c` / `shift-c` | ask the selected account's homeserver, or every account's in turn (`privacy::Check`, `CheckAll`, D591) |
| `v` / `shift-v` | show or hide the selected account's addresses, or every account's (`privacy::ToggleAddress {account}`, `ToggleAddresses`) |
| `h` | mark the network that the selected account was seen from as the home network, or take the mark off (`privacy::MarkHomeNetwork {account}`, D982) |
| `p` / `shift-p` | download and check the selected account's older photos, or stop every such check of the window (`media::CheckOlderPhotos`, `media::StopCheckingPhotos`, D584); refused on a finding about several accounts |
| `d` | show or hide the dismissed findings (`privacy::ToggleDismissed`) |
| `]` / `[` | the next or previous severity (`privacy::NextFilter`, `PrevFilter`; `privacy::SetFilter {severity}`, `privacy::ShowAccount {account}`) |

#### ThemeEditor

The theme editor ([The theme editor](#the-theme-editor), D889).

| Keys | Action |
|---|---|
| `j` / `k`, `down` / `up` | select the next or previous value (`theme_editor::SelectNext`, `SelectPrev`; `theme_editor::Select {row}`) |
| `g g` / `shift-g`, `home` / `end` | select the first or last value (`theme_editor::SelectFirst`, `SelectLast`) |
| `h` / `l`, `left` / `right` | one step down or up: the slider, a number, a switch, or the choice before or after (`theme_editor::Adjust {by}`; `theme_editor::Slide {to, slider}`) |
| `shift-h` / `shift-l`, `shift-left` / `shift-right` | ten steps |
| `s` / `shift-s`, `shift-down` / `shift-up` | the next or previous slider of the colour (`theme_editor::NextSlider`, `PrevSlider`) |
| `]` / `[`, `pagedown` / `pageup` | the next or previous tab (`theme_editor::NextTab`, `PrevTab`; `theme_editor::ShowTab {tab}`) |
| `enter`, `e` | type the value, or choose it from its list; in the field or list, `enter` takes it and `escape` doesn't (`theme_editor::Edit`, `Apply`, `Cancel`; `theme_editor::Set {row, value}`) |
| `t` | open the list of themes, where `enter` takes one (`theme_editor::ChooseTheme`) |
| `f` | make the colour readable (`theme_editor::Fix`) |
| `x`, `delete` | take back the change of the value (`theme_editor::Reset`) |
| `u` | take back every change that is not saved (`theme_editor::UndoAll`) |
| `p` | point at a colour in the window; `escape` ends it (`theme_editor::PointAt`) |
| `secondary-s` | save (`theme_editor::Save`) |
| none; the palette | save as a new theme, or put the user's own copy aside (`theme_editor::SaveAsNew`, `PutAside`) |

#### RoomList

Context `RoomList`, inside `Navigation`, so the open keys above apply.
The filter field is `RoomList > Input`. "Target group" is the room
list's target link, or by default the centre's most recently focused tab
group ([Navigation panels and links](#navigation-panels-and-links)), a
`kyubi-core::layout` query.

| Keys | Action | Not in text |
|---|---|---|
| `j` / `down`, `k` / `up` | next / previous entry | yes |
| `g g` / `home`, `shift-g` / `end` | first / last entry | yes |
| `ctrl-d` / `ctrl-u` | half a page down / up | yes |
| `/` | focus the filter | yes |
| `a` / `shift-a` | next / previous account filter (all, then each account) | yes |
| `u` / `shift-u` | next / previous room with unread messages | yes |
| `shift-o` (proposed) | open the selected entry through a chosen account (`room_list::OpenAs`): a picker of the accounts with a chip in it; on an entry with one account it opens as `enter` does | yes |
| `shift-r` | mark the room read, through the entry's one account only ([Views](#views)) | yes |
| `i` / `m` | room info / members, in the target group, through the entry's one account | yes |
| `escape` (in the filter) | clear the filter and focus the list | `RoomList > Input` |

#### Timeline

Context `Timeline`. When the timeline has focus and a row is selected,
that row holds focus, so these bindings apply alongside the
`TimelineEvent` ones. A focused timeline selects no row by itself, and a
selection on the newest row stays there as messages arrive
([Q157](open-questions.md#for-the-user),
[D81](architecture.md#decision-records)).

| Keys | Action | Not in text |
|---|---|---|
| `j` / `down`, `k` / `up` | select next / previous event; with Vim keys a count repeats it (D563) | yes |
| `ctrl-d` / `ctrl-u`, `pagedown` / `pageup` | move the selection half a page down / up, a page down / up (`timeline::HalfPageDown`, `HalfPageUp`, `PageDown`, `PageUp`) | yes |
| `shift-g`, `end` | select the newest event and resume following the tail | yes |
| `alt-end` (`ctrl-alt-end` on macOS) | go to the newest message and follow new ones (`timeline::SelectNewestRow`, [D521](architecture.md#decision-records)) | no |
| `g @`, `alt-a` (`ctrl-alt-a` on macOS) | go to the next mention that has not been on screen (`timeline::GoToNextMention`, D521) | yes for `g @` |
| `alt-left`; `cmd-[` on macOS; `ctrl-o` with Vim keys | go back to the message a jump was made from, and with none to the panel before (`workspace::JumpBack`, D521, D205) | yes |
| `g g`, `home` | select the oldest loaded event and paginate backwards | yes |
| `g shift-u` | mark the room read, its threads too, without leaving the place it shows (`timeline::MarkRead`, D431, D521) | yes |
| `g u` | jump to the first unread message (`timeline::GoToUnread`) | yes |
| `g b` | go back to the event selected before `escape` in the composer, `ctrl-up` there, `g g` or `shift-g` chose another; again, and the two change places (`timeline::ReturnToRow`, [D863](architecture.md#decision-records)); in a thread too | yes |
| `i`, `a` | focus the composer | yes |
| `/` | search this room (`search::InRoom`; [Search](#search)) | yes |
| `m` / `shift-m` | show or hide the room's members at the right of the messages (`timeline::ToggleMembers`) / show them and go there (`timeline::FocusMembers`); [The room's sidebar](#the-rooms-sidebar) | yes |
| `shift-t` | show the room's threads at the right of the messages and go there (`threads::FocusList`, where the threads module is active for the account); there, hide them | yes |
| `space o p` | show or hide the room's pinned events above the rows (`timeline::ShowPinned`; where the pins module is active for the account) | yes |
| `]` / `[` | select the next / previous pinned event of the shown list (`timeline::NextPinned` / `PrevPinned`) | yes |
| `g p` | select the shown list's selected pinned event among the timeline's rows, where it is loaded; else open it in an event panel (D68) (`timeline::GoToPinned`) | yes |

#### TimelineEvent

Context `TimelineEvent`, on the selected row. The row's context carries
`own` when the event was sent by the panel's account and
`kind=message|media|state|other`.

| Keys | Action | Not in text |
|---|---|---|
| `enter` (`kyubi`); `shift-r` with Vim keys | reply (`timeline::Reply`) | yes |
| `r` | pick a reaction, as `+` does (`timeline::PickReaction`) | yes |
| `t` | open the thread, or start one from this event, in the timeline's thread place ([Threads beside their timeline](#threads-beside-their-timeline); threads module) | yes |
| `e` (`TimelineEvent && own`) | edit (`timeline::EditMessage`, D250) | yes |
| `shift-d`, `delete`; `d d` with Vim keys | delete, after a confirmation dialog (`timeline::DeleteMessage`, D250) | yes |
| `g a` | send again what failed and holds back the room's sends, whichever message it is of (`timeline::SendAgain`, D251) | yes |
| `g x` | give that up: drop the edit, the deletion, the reaction or the vote, or take the message back after a question (`timeline::GiveUp`, D251) | yes |
| `g shift-v` | verify the person of whom the notice over the composer says that their identity changed (`timeline::VerifyIdentity`, D870) | yes |
| `g y` | take note of the changed identities the notice tells of: dismiss a reset, or go on without verifying (`timeline::AcceptIdentity`, D870) | yes |
| `g shift-b` | block all devices of the people that notice is about, those they add later too (`timeline::BlockIdentity`, D1301), which asks: `enter` or `y` blocks them (`timeline::ConfirmBlock`), `escape` or `n` does not (`timeline::CancelBlock`) | yes |
| `g f` | forward the message: choose a room of any account, where it waits in the composer, or its file in the attachment review, to be sent (`timeline::Forward`, D252; [Forwarding a message](#forwarding-a-message)) | yes |
| `+` | open the [emoji picker](#the-emoji-picker) for a reaction (`timeline::PickReaction`) | yes |
| `1` … `9`, not with Vim keys, where digits are a count | toggle the nth existing reaction | yes |
| `y` / `shift-y` | copy the text with its formatting, or the part of it that is selected (`timeline::CopyText`, D207, D1330) / copy a permalink | yes |
| `secondary-shift-c` | copy the same as plain text (`timeline::CopyPlain`, D1330) | yes |
| `o`; `enter` in the `standard` preset | open what the message holds (`media::Open`, D301): an image, a [drawing](#drawings), a text file or a video in the [media viewer](#media-viewer), a sound where it is, another file in the save dialog, else the message's first link. In the `kyubi` preset `enter` replies (D101) | yes |
| `s`, `secondary-s` | save the message's file, or give up fetching it (`media::Save`, D300; [Files in messages](#files-in-messages)); the `standard` preset has `secondary-s` alone. In a thread panel and an event panel too, as `o` is | yes |
| `shift-o`; `shift-enter` in the standard preset | open the message's first link and ask which browser does, whatever is set (`timeline::OpenLink` with `ask`, D900; [Links and mentions](#rich-text-formatted_body-to-kyubis-span-model)) | yes |
| `shift-v`; `v` too with Vim keys | open the event's text read-only, to select a part of it by key (`timeline::SelectText`, D207): there `y` or `enter` copies the part, or all of it, and closes it, and `escape` closes it. With Vim keys it opens in Normal mode, with every motion, object and yank (D563) | yes |
| `ctrl-c` (`cmd-c`) | copy the text selected in the window, from anywhere, or the selected message where none is (`input::Copy`; in a field, the field's own selection first) | no |
| `>` / `@` | quote into the composer / mention the sender in the composer | yes |
| `u` / `shift-u` | show the sender's [profile](#profile) as a tab / in a split of its own (`person::Open`, `person::OpenRight`; D440) | yes |
| `g s` | view the event source (JSON) | yes |
| `g n` | say in the status line when the event was sent, and when it came in where that differs (D709), to the second (D702), and its notes: its shield, edited, pinned, the key pool's and its send state, as its icons show them (`timeline::ShowRowNotes`, D138, D703), and who has read it | yes |
| `g +` | show who reacted to the event, or close that: a card with every reaction large, the people who sent it and its digit, which follows the selection; `pagedown` and `pageup` scroll it and `escape` closes it (`timeline::ShowReactions`, D267) | yes |
| `g e` | show the emoji of the event large, each once with its name and short codes, or close that: a card like that of who reacted, in its place (`timeline::ShowEmoji`, D514) | yes |
| `g k` | show what each link of the event names, or close that: a card like that of who reacted, in its place (`timeline::ShowLinks`, D713; [What a link names](#what-a-link-names)) | yes |
| `g v` | show who has read the event, or close that: a card with every reader and when they read it, which follows the selection as that of `g +` does (`timeline::ShowReaders`, D704) | yes |
| `g h` | reveal the message's spoilers, or mask them again (`timeline::ToggleSpoilers`; also a click on the masked text) | yes |
| `g d` | open the message's collapsed `details`, or close them again (`timeline::ToggleDetails`, D139; also a click on a summary). On a [change of the room](#changes-of-the-room), show or hide what changed (D1031); on a folded run of them, open it | yes |
| `z a` | open the run of [changes of the room](#changes-of-the-room) the selected line is in, or fold it into one line again (`timeline::ToggleFold`, D1030; also a click on the run's line) | yes |
| `g z` | show the code of the message's drawings, or the drawings again; also draws one that waits for a click or failed (`timeline::ToggleDrawing`, D932; [Drawings](#drawings); also a click on the words under it) | yes |
| `g l` | load the message the selected reply answers, after that failed (`timeline::LoadReplied`, D691; also *Try again* on the quote) | yes |
| `g shift-k` | look in the account's key backup for the key of a message that cannot be decrypted (`timeline::LookForKey`, D773); the status line says how that ended. Not offered where a key would not help | yes |
| `g i` | load the message's image where it waits for a click or did not load (`timeline::ShowImage`, D190; also a click on the tile in its place) | yes |
| `g o` | go to the message this one answers (`timeline::GoToReplied`, D521; also a click on the quote over it); one that is not loaded opens in an event panel (D68). In a thread panel and an event panel too (D693) | yes |
| `g m` | show what the message's file gives away, such as where a picture was taken, or hide it again (`media::ShowDetails`, D580; [Metadata of files](#metadata-of-files)). This key and the next two hold in a thread panel and an event panel too | yes |
| `g shift-p` | play the message's animated image, or pause it (`timeline::PlayImage`, D750; also its badge) | yes |
| `g shift-m` | hide the warning about a file of the user's own until kyubi quits (`media::HideWarning`, D581) | yes |
| `g w` | with the details open, write to the sender about them: a draft in the direct chat (`media::TellSender`, D581) | yes |
| `g r` | select the root of the thread this reply is in, where replies show inline; a root not loaded opens in an event panel (D68) (`timeline::SelectThreadRoot`) | yes |
| `b 1` … `b 9` | press the nth button that a bot put under the message (`timeline::PressButton` with `nth`, D921; [Buttons of bots](#buttons-of-bots)); further ones are in the message's menu and the palette. In a thread panel too | yes |
| `space p p` / `space p u` | pin the event / unpin it, or the pinned list's selected entry (`pins::Pin` / `pins::Unpin`; pins module, only where the user may send `m.room.pinned_events`) | yes |
| `space r r` / `space r e` / `space r u` | report the room / this event / its sender to the account's own homeserver, through the report dialog (`reporting::ReportRoom` / `ReportEvent` / `ReportUser`; reporting module) | yes |
| `space i u` | invite someone to the room through the panel's account, sharing the room's history (`invite::Open`; in the dialog `up` and `down` select a suggested person, `enter` puts them in the field and then invites, `tab` goes to the field for a reason and back, `escape` cancels; D498). In the navigator, to the selected room or space; "Invite someone…" in their menus does the same (2026-12-27) | yes |
| `space i shift-u` | invite a user to the space the navigator shows (`invite::OpenSpace`) | yes |
| `space i r` / `space i w` | for the room's failed invite: retry, sharing the history again / invite without history (`invite::RetryWithHistory` / `SendWithoutHistory`; [accounts-and-crypto.md](accounts-and-crypto.md#when-the-history-share-fails-q70)) | yes |
| `v 1` … `v 9` / `v e` (`kyubi`); `space v` (Vim keys) in place of `v`; none in `standard`, where the buttons and the palette do it | toggle the nth answer of the selected poll / end it (`polls::Vote` with `number`, `polls::End`; polls module, also in a thread panel) | yes |
| `.`, `shift-f10`, `menu` | the action menu for this event | yes for `.` |

##### Buttons of bots

*Built 2026-12-26 ([D921](architecture.md#decision-records);
[what they do](features-and-mscs.md#buttons-of-bots)), where `labs.bots`
is on.* The buttons stand under the text of their message
(`kyubi.panel.<view>.<p>.row.<key>.button.<n>`, counted from 1). A click
presses one, and so do `b` and its number on the selected row, the row's
menu and the palette. An entry of a menu or of the palette that was
opened before the bot edited its message is refused. A label ends in "…"
where a form comes first. The label for screen readers says what the
button does and whom it is for, or why it is off, and no label or
snapshot has a user ID.

The form stands over the composer (`kyubi.panel.<view>.<p>.button_form`,
context `ButtonForm`), and takes the focus when it opens.

| Keys | Action |
|---|---|
| `enter`, `tab` | the next field; `enter` in the last one sends (`button_form::Next`) |
| `shift-tab` | the field before (`button_form::Previous`) |
| `alt-down`, `alt-up` | the next or the previous of a field's fixed values, which are buttons too (`button_form::NextChoice`, `PreviousChoice`) |
| `secondary-enter` | send from any field (`button_form::Send`) |
| `escape` | close the form and send nothing (`button_form::Cancel`) |

A value that is missing or does not fit is named under its field, which
gets the focus. A form or question that is taller than its panel
scrolls, so its answers and the composer stay in reach.

*Built (2026-12-22, [D250](architecture.md#decision-records)):* editing
and deleting (`workspace/message_edit.rs`). `e` opens the selected
message in the composer ([The composer](#the-composer), Edits), and
`shift-d` or `delete` asks before deleting it: the panel adds `deleting`
to its context and draws an `AlertDialog`
(`kyubi.panel.timeline.<p>.delete`) that names the account, and `enter`
(`delete_message::Confirm`) or `escape` (`delete_message::Cancel`)
answers it, as its two buttons do. Both keys work in a thread panel too
(`kyubi.panel.thread.<p>.delete`), and both are in the message's menu,
the palette and `kyubi-ctl do`. Where a message can't be edited or
deleted, the menu leaves the entry out and the key says why in the
status line. `kyubi-core` decides both
([verification.md §93](verification.md#93-message-edits-and-deletions)).

*Built (2026-12-22, [D251](architecture.md#decision-records)):* what was
not sent (`workspace/unsent.rs`). While a request that failed holds back
the sends of the panel's room, a `Status` over the composer says what it
is and why it was not sent (`kyubi.panel.<view>.<p>.unsent`), and
whether Kyubi keeps trying by itself
([D320](architecture.md#decision-records)), in each timeline and thread
of the room, with the buttons "Send again" (`.unsent.send_again`) and
"Take back", "Drop the edit", "Keep the message", "Drop the reaction" or
"Drop the vote" (`.unsent.give_up`), which `g a` and `g x` press. The
row says it as well: "sending the edit", "edit not sent: ...",
"deleting" or "not deleted: ...". The question before deleting somebody
else's message has a field for an optional reason
(`kyubi.panel.<view>.<p>.delete.reason`, key context
`DeleteReason > Input`), which has the keys; `enter` and `escape` answer
the question from it. The question about an own message has the field
too since 2026-12-23 (D463), and there `r` or `tab` goes to it and `tab`
comes back.

*Built (2026-12-25, [D870 and D871](architecture.md#decision-records)):*
what a room says of its members' changed identities
(`workspace/identity_notice.rs`;
[When somebody's identity changes](accounts-and-crypto.md#when-somebodys-identity-changes)).
A bar over the composer of each timeline and thread of an encrypted room
(`kyubi.panel.<view>.<p>.identity`; a `Status`, or an `Alert` while
nothing encrypted goes out) names whom it is about, up to three people
and of more two and how many others, by display name and user ID; its
accessible label has the display names alone. It has the error colour
where the user had verified the person and the warning colour otherwise.
Its buttons are "Verify", or "Verify again", where it is about one
person (`.identity.verify`, `g shift-v`), and "OK" or "Go on without
verifying" (`.identity.accept`, `g y`). Both actions are in the palette.
The bar goes away when the account says that it is settled, and an
answer about an identity that changed once more meanwhile does nothing
and says so. A message that is held back stays in the composer, with the
reason in the status line. The snapshot has the timeline's and the
thread's `identity`: `change`, `people` as a number and `holds`
(automation protocol 84).

*Built (2027-01-02, [D1301](architecture.md#decision-records)):* for a
reset and a broken identity the bar has a third button, "Block their
devices" (`.identity.block`, `g shift-b`). It asks below the bar
(`.identity.ask`), whose own buttons are gone meanwhile, says what the
block does and what it does not, and takes the keys from the message
field; whoever was writing has them back with the answer. The block
covers everybody the bar is about but the user's own accounts, and there
is no such button where nobody else is left. A question about an
identity that has changed once more is gone. The key context is
`Timeline dialog_open identity_blocking`, or `ThreadPanel` with the same
two. The snapshot's `identity` has `blockable`, how many the button
covers, and `asks`, the question's text (protocol 95).

*Built (2026-12-26, [D1110](architecture.md#decision-records)):* what
does not go out (`workspace/outages.rs`). Where that bar tells of no
failure, a `Status` in its place (`kyubi.panel.<view>.<p>.outage`) says
that the account's homeserver can't be reached or answers with errors,
once that has lasted four seconds, or that the message or sticker just
sent was not taken within two. The panel of a room where nothing can be
written shows none. Another `enter` while a message is not taken sends
nothing and says in the status bar that the last one is still being
sent. *Built (2026-12-13):* `shift-y` (`timeline::CopyPermalink`, in
`Timeline && !Input`) copies the selected row's `matrix.to` permalink,
which the panel's account writes through the core's `of_event` and
`format_matrix_to` (ID-13, ID-14) from the room ID, the event ID and the
servers that the core chooses (VS-1 to VS-10,
[D1320](architecture.md#decision-records), since 2027-01-01), each
identifier read first by the core's parser. Those are servers of the
room's addresses and of its other members, never the homeserver of one
of the user's accounts where another will do. Where only that one is
left, a question in the panel says so before anything is copied
(`privacy.links.own_server`). The status line says "Permalink copied"
only when the clipboard took it
([privacy-and-security.md](privacy-and-security.md#clipboard)), and
never shows the link. `link::OpenUri` (an argument, no binding;
`kyubi-ctl do`) opens a `matrix:` URI given as text in the focused
timeline's account, read with the core's `MatrixUri::parse` and sent as
a link in a message is, never confirmed, so a join or a new chat asks
first; it opens a `kyubi://settings/<key>` link from any panel (since
2026-12-23, [D710](architecture.md#decision-records)), as a click on one
in a message does, which shows the setting and changes nothing. A key or
a click that was meant for something else does not change it either: the
first key only says that a link opened the setting, and acts when it is
pressed again a second later. The link does nothing while a question
waits in the panel whose place the settings would take. A link that the
operating system hands over asks first
([Links from outside](#links-from-outside)).

*Built (2026-12-22):* the paging keys and `g u`, on the readings that
[Q272](open-questions.md#for-the-user) and
[Q470](open-questions.md#for-the-user) recommend, which stay the owner's
to confirm. A page is as many rows as stand on screen, half a page half
of that, and the list follows the selection (`page_selection`, TL-15 to
TL-17). `g u` selects the first message after the one the account's own
read receipt stood on when the room last came into focus, since the
receipt itself moves on as soon as the newest message is on screen
(`workspace/unread.rs`). Coming back to a room with nothing new keeps
the place, so a look at another window does not lose it. A place the
timeline has not loaded opens in an event panel (D68). Nothing is sent
for it. Since 2026-12-23 a line is drawn there, and the room opens at it
([Opening at the first unread message](#opening-at-the-first-unread-message)).

*Built (2026-12-07):* `g g`/`home` (`timeline::SelectOldestRow`) and
`shift-g`/`end` (`timeline::SelectNewestRow`), and `j` and `k` move
through the core's `move_selection` (TL-5, TL-6): from no selection both
go to the newest row ([Q158](open-questions.md#for-the-user)). The panel
draws its rows through a `ListState`, scrolls the selected row into
view, and asks for older rows near the start
([verification.md §36](verification.md#36-timeline-list)).

*Built (2026-12-02):* `j`/`down` and `k`/`up` (`timeline::SelectNextRow`
and `timeline::SelectPrevRow`, over the rows the panel draws: messages
and undecryptable events), `r` (`timeline::Reply`), `>`
(`timeline::Quote`) and `+` (`timeline::React`, which takes the reaction
key as its argument; `+` reacts with a thumbs-up until the reaction
picker exists), bound in `Timeline && !Input` until the `TimelineEvent`
context exists. On a row the key pool decrypted, each asks first
([accounts-and-crypto.md](accounts-and-crypto.md#acting-on-a-pooled-message)):
the panel's context adds `confirming`, and `enter`
(`pooled_row::Continue`), `o` (`pooled_row::OpenInDecrypter`) and
`escape` (`pooled_row::Cancel`) answer, in
`Timeline && confirming && !Input`. The confirmation is the panel's
`AlertDialog` (`kyubi.panel.timeline.<p>.confirm`), the shared-key badge
a `Status` under its row (`kyubi.panel.timeline.<p>.row.<k>.badge`,
since D138 a key icon, since D703 at the row's right edge), and the
reply target a `Status` above the composer
(`kyubi.panel.timeline.<p>.reply`); `escape` in the composer cancels a
pending reply before it leaves. *Built (2027-01-01):* it has two lines,
whom the reply goes to and the message on one line, with its formatting,
as a quote shows it. A click on them (`.reply.message`, a link) or
`alt-o` goes to the message (`composer::GoToReplied`), as do the
composer's menu and the palette
([D1251](architecture.md#decision-records)). *Built (2026-12-26):* at
the end of that line stand a bell (`.reply.bell`, a toggle button),
which says whether the reply notifies the person it answers, and a cross
that ends the reply and leaves the text (`.reply.cancel`,
`composer::CancelReply`). A click or `alt-i` turns the bell
(`composer::ToggleReplyBell`), as do the composer's menu and the
palette; struck through and faint it is off. It belongs to that reply
and starts as `writing.composer.notify_on_reply` says for the room.
There is none on an answer to one's own message, or while the message is
still looked for ([D695](architecture.md#decision-records)). In a thread
the line, the bell and the cross are there too, since 2027-01-02
([D1437](architecture.md#decision-records)). The snapshot's `reply_bell`
is `notifies`, `silent` or nothing (protocol 85). *Built (2026-12-05):*
a message, reply or reaction the account's actor answers with "confirm
first" (`writing.composer.confirm_send`,
[accounts-and-crypto.md](accounts-and-crypto.md#never-sending-from-the-wrong-account))
waits in the panel, which adds `send_confirming` to its context and
takes focus from the composer; the `AlertDialog`
(`kyubi.panel.timeline.<p>.send_confirm`) names the account, and `enter`
(`send_as::Confirm`) sends it with the confirmation or `escape`
(`send_as::Cancel`) drops it, in
`Timeline && send_confirming && !Input`. The draft stays in the composer
until the message is queued. Snapshots show the dialog as the timeline's
`send_as` (`message`, `reply` or `react`, the account and the text).
`send_as::Cancel` keeps a reply's target set. A thread panel's reply
asks the same way (2026-12-05): its `AlertDialog` is
`kyubi.panel.thread.<p>.send_confirm`, the keys are bound in
`ThreadPanel && send_confirming && !Input`, its draft stays until the
reply is queued, and its snapshot's `send_as` names `thread_reply`. A
reaction to a thread's message waits there too, as `react` (2026-12-23,
D614). A reply the actor refuses because the thread's root is one the
key pool shows from another account's keys (KS-24), from a thread panel
opened other than from the root's row, waits behind the same dialog
(2026-12-13): its text names the account whose keys decrypted the root
and the one replying (D46), `send_as::Confirm` sends that reply again
confirmed, the next reply asks again, and the snapshot's `send_as` names
`pooled_thread_reply`. A module's send from a timeline panel waits
behind the same dialog (2026-12-05): the polls module hands the view
host the vote, end or new poll the actor asked about (`HeldSend`),
`send_as::Confirm` has the module send it again with the confirmation,
and the snapshot's `send_as` names `poll_response`, `poll_end` or
`poll`. From a thread panel, such as a vote on a poll in the thread, it
waits behind the thread panel's own dialog (2026-12-06), whose
snapshot's `send_as` names the module's kind. One send waits a panel
([D70](architecture.md#decision-records), built 2026-12-07): while one
waits, another that would also have to wait is refused, with "Refused:
another send waits for confirmation in this panel" in the status line,
and the waiting send and its dialog stay. A refused message keeps its
draft, a refused reply its target, and a module's refused send is
answered with `HostError::SendWaits`.
*Built (2026-12-03; a panel of its own since 2026-12-13, M6 task 12A):*
`g s` (`timeline::ViewSource`) opens the selected row's source panel
(view `source`, key context `EventSource`) with the layout core's
`open(from, facts, OpenKind::Target)`, or focuses the open one: a
`Paragraph` labelled with how the event was encrypted
(`kyubi.panel.source.<p>.encryption`), the copy button
(`kyubi.panel.source.<p>.copy`), and the JSON, which carries no role or
label. `g c` (`timeline::CopySource`) copies the source in the source
panel, and the selected row's on a timeline panel. The snapshot's
`source` model names the row (`msg:<k>`), whether the panel holds a
source and whether the timeline still holds the row, whether it is a
local echo or edited, and its encryption and shield, never the JSON
(automation protocol 22). *Built (2026-12-14, M6 task 19D):* a source
longer than the panel scrolls, in the `EventSource` context: `j` or
`down` and `k` or `up` a line (`source::ScrollDown`,
`source::ScrollUp`), `g g` or `home` to its start and `shift-g` or `end`
to its end (`source::ScrollToTop`, `source::ScrollToBottom`). Each panel
keeps its own scroll position. The paging keys are not bound there
([features-and-mscs.md](features-and-mscs.md#the-generic-fallback-and-view-source)).
*Built (2026-12-26):* the panel also shows the source redacted
([D1120](architecture.md#decision-records)): `g shift-s`
(`timeline::ViewRedactedSource`) opens it so, and in the panel `r`
(`source::ToggleRedacted`), `t` (`source::ToggleRealText`) and `m`
(`source::ToggleMyAccounts`) are the check boxes
`kyubi.panel.source.<p>.redacted`, `.real_text` and `.my_accounts`, over
a `Paragraph` (`.caution`) that says what to think of before the copy is
passed on. The snapshot says which of them are on (automation protocol
83). Rows a feature module's renderer or the generic fallback draws are
`Article`s of the feed too, and the widget kit names a module's controls
under their row (`kyubi.panel.timeline.<p>.row.<k>.<id>`).

*Built (2026-12-03, M6):* the pinned-events list and the report dialog
([features-and-mscs.md](features-and-mscs.md#pinned-events),
[Reporting](features-and-mscs.md#reporting)), both parts of the timeline
panel. `space o p` shows the list above the rows, a `List`
(`kyubi.panel.timeline.<p>.pinned`) of `ListItem`s labelled "sender,
text" (`.pinned.entry.<k>`, with `<k>` the entry's row key, which the
list makes in a key space of its own); `]` and `[` select in it, and
*Unpin* (`pins::Unpin`) then unpins the selected entry, unless a message
of the timeline was chosen by pointer since. A button in the header
shows it too, and a click on an entry goes to it (D262). With Vim keys,
`space p p` and `space p u` are the pins module's fragment and act only
where its handlers are installed, which is where the user may pin.
`space r r`, `space r e` and `space r u` are the reporting module's,
with Vim keys too; without them the menus and the palette pin and report
(D564). Each opens the report dialog under the rows, a `Dialog`
(`kyubi.panel.timeline.<p>.report`) that says what is reported and that
the homeserver's administrators see it, with its reason field, a
`TextInput` labelled "Reason for the report" (`.report.reason`), which
takes focus. The dialog pushes the key context `ReportDialog`: `enter`
(`report_dialog::Send`) sends and `escape` (`report_dialog::Cancel`)
drops it, both in `ReportDialog > Input`, and focus returns to the
panel. The status line says whether the homeserver took the report. A
panel's snapshot gives the shown list (entries and selection) and the
open dialog (what it reports, and the reason's length only). In the
navigator, `reporting::ReportRoom` opens the same dialog for the
selected room (2026-12-06), under the room tree: the `Dialog` is
`kyubi.panel.navigator.<p>.report` and its field
`kyubi.panel.navigator.<p>.report.reason`, and the navigator's snapshot
gives it as the timeline's does.

*Built (2026-12-06, M6):* the polls module's keys and its dialog. `v 1`
to `v 9` toggle that answer of the selected poll row (`polls::Vote` with
the answer's `number`, since answer IDs are random) and `v e` ends it
(`polls::End`; `space v` with Vim keys and `secondary-shift-v` in
`standard` in place of `v`, since 2026-12-25, D564), in
`(Timeline || ThreadPanel) && !Input`; given no `row`, both act on the
panel's selected row, which the view host gives the module with the
panel's thread (`PanelPlace`). A refused vote or end says why in the
status line. A poll row's label is the poll's own: "sender, poll, open:
question, N voted, you voted" (a renderer may give its row's label,
`RendererRegistry::register_labelled`), and a vote button an answer
counts the account for reads "Take back your vote for …". A thread panel
draws a module's rows as the timeline does, named under
`kyubi.panel.thread.<p>.row.<k>`.

*Built 2026-12-26 ([D1050](architecture.md#decision-records)):* the poll
dialog, which replaced a plainer one of 2026-12-06. The button in a
room's composer and `secondary-l` (`composer::TogglePoll`) open it and
close it again, and the palette's and the composer menu's "Create poll"
(`polls::Create` with no question) and `/poll` open it too. It is a
`Dialog` (`kyubi.panel.timeline.<p>.poll`) over the composer, in place
while the panel shows the room, with these parts:

- **The question** (`.poll.question`), which has the keys at first.
- **The answers**, each a field of its own (`.poll.answer_<n>`), with an
  empty one under the last while it holds text, up to 20. Before each
  stands the mark of a choice, round for one answer and square for
  several. It is dragged by the handle before it, and the button at its
  end takes it out (`.poll.remove_<n>`). Past about seven the answers
  scroll by themselves, so the buttons stay in sight.
- **People can choose several answers** (`.poll.several`). Once ticked,
  as many as they like, until the buttons beside it (`.poll.fewer`,
  `.poll.more`) set a number.
- **Hide the results until the poll ends** (`.poll.undisclosed`).
- **Send the poll** (`.poll.send`) and *Discard* (`.poll.discard`), or
  *Cancel* (`.poll.cancel`) while nothing is written. What is missing
  yet stands beside them (`.poll.missing`), and *Send the poll* is faint
  until then; pressed all the same, it goes to the field that is
  missing.
- **A cross** (`.poll.close`) that closes it and keeps what is written.

| Keys | Predicate | Action |
|---|---|---|
| `enter`, `down` / `up` | `PollQuestion > Input`, `PollAnswer > Input` | the next field (`poll_dialog::Next`) / the one before (`Previous`) |
| `alt-up` / `alt-down` | `PollAnswer > Input` | move the answer up / down (`MoveAnswerUp`, `MoveAnswerDown`) |
| `alt-x` | `PollAnswer > Input` | take the answer out; the keys go to the one before it (`RemoveAnswer`, whose `answer` names another, from 1) |
| `backspace` | `(PollAnswer && empty) > Input` | the same, in an empty field |
| `alt-m` | both fields | whether several answers may be chosen (`ToggleSeveral`) |
| `alt--` / `alt-=` | both fields | one fewer / one more of them (`FewerSelections`, `MoreSelections`) |
| `alt-d` | both fields | whether the results wait for the end (`ToggleDisclosed`) |
| `secondary-enter` | both fields | send it, or go to what is missing (`Send`) |
| `escape` / `secondary-l` | both fields / `PollDialog` | close it and keep what is written (`Cancel` / `composer::TogglePoll`) |
| `alt-shift-x` | both fields | close it and drop what is written (`Discard`) |

Which fields there are, where the keys go and how many may be chosen is
the core's ([verification.md §181](verification.md#181-the-poll-form)).
The draft is its room's, in memory alone: when its panel closes or shows
another room, it waits for the room's next panel (D1051). The button in
the composer then says "Go on with the poll". Writing in it keeps a
preview (D99). The panel's snapshot gives the question's length, how
many answers hold text, whether the results wait and how many may be
chosen, while the dialog is open.

The composer's `secondary-u` (`composer::Attach`), in a room and in a
thread, attaches a file: the platform's file dialog asks for it, or the
action's `path` argument names it (how `kyubi-ctl` attaches one). The
panel's account runs `kyubi-media`'s processing step on it and the
review dialog opens under the rows
([privacy-and-security.md, The pre-send review panel](privacy-and-security.md#the-pre-send-review-panel)),
a `Dialog` (`kyubi.panel.timeline.<p>.attachment`, in a thread
`kyubi.panel.thread.<p>.attachment`) naming the message the file answers
(`.reply`: the composer's reply, which the file takes with it, B1060),
the sending account (`.account`), the name the item is sent under
(`.name`), read from the core's `outbound_name`, the MIME type,
dimensions and size (`.type`), each kind of thing found (`ListItem`s
`.finding_<n>`), what `Send` will do (`.status`), the picture as it is
sent (`.picture`), and a caption field (`.caption`), which takes focus.
Its choices are boxes to tick and the ways to name the file; `Send`,
filled as the button that does what the dialog is for
([D694](architecture.md#decision-records)), and `Cancel` are buttons,
each with its key in its tooltip; a press on one leaves the keys with
the caption. In the caption field (`AttachmentCaption > Input`) `enter`
sends (`attachment_review::Send`) and `shift-enter` makes a new line, as
in the composer. `tab` and `shift-tab` (`NextControl`, `PrevControl`) go
from the caption to `Send`, the other buttons, the boxes and the ways to
name the file, and around; on one of those (`AttachmentControl`) `enter`
presses it (`PressControl`), and so does `space`, but not while a
sequence of Vim's keys or of a feature module begins with it. Only what
has the keys has an outline. In all of them `ctrl-enter` sends too,
`escape` drops the item (`Cancel`), `alt-q` asks for original quality
and runs the step again (`ToggleOriginalQuality`), `alt-c` confirms
every kind of thing found (`ConfirmFindings`), once it is shown, and
`alt-i` turns the bell of the reply the file goes as (`ToggleReplyBell`,
`.bell`), where it has one ([D695](architecture.md#decision-records)).
`alt-m` makes a new copy of a file that is
[forwarded as it is](#forwarding-a-message) (`MakeCopy`, `.copy`).
`secondary-shift-enter` (`SendToRooms`), or the button
*Send to several rooms…* (`.several`), sends the item and its caption to
[several rooms](#sending-to-several-rooms), where the broadcast module
is on.

How the file is named (D583) is a group of four buttons, one of which is
chosen (`.names`, with `.name.neutral`, `.name.random`, `.name.hash` and
`.name.original`): *By type* (`alt-1`, `NameByType`), *Random* (`alt-2`,
`NameRandom`), *Hash* (`alt-3`, `NameHash`) and *Its own name* (`alt-4`,
`NameOriginal`), which a pasted picture does not have. `alt-n` goes to
the next one (`NextName`). The dialog starts at the room's
`privacy.attachments.filename_mode` and shows the name as it will be
sent. Under *Hash* a line says what the name tells (`.name_note`), and
more where the file is sent unchanged
([Q871](open-questions.md#for-the-user)). In the caption or on any of
the dialog's controls these keys work alike, and `tab` stops at each
way.

A picture or a file pasted into the composer, and a file dropped
anywhere on the timeline or the thread, open the same dialog, one file
at a time. A file attached in a thread goes to that thread. The dialog
takes the keys only in the focused panel; where the user went on to
another panel meanwhile, it takes them when they come back; a clipboard
that holds text beside a picture pastes the text. An item whose parse
failed has nothing to confirm and is not sent
([Q141](open-questions.md#for-the-user)). The timeline's snapshot gives
the dialog's stage, what the step did, the kinds found, the flags, the
caption's length, how the file is named (`naming`, protocol 71), the
name while it is the neutral one (protocol 13), the dimensions and
whether a picture is shown and whether it is an animation (protocol 44),
and whether the file answers a message (protocol 85, with the dialog of
a thread). An animation plays in the dialog as it would be sent
([Animated pictures](#animated-pictures)); `alt-p` plays or pauses it
(`PlayPicture`).

#### Composer

Context `Composer`, around the composer's multi-line text field,
`gpui-base`'s `TextareaState` ([The composer](#the-composer)). Its
element pushes the key context `Input`, the same as single-line fields,
so the `Input` predicates below match it. The composer adds `empty` to
its context when the draft is empty and `completing` while a completion
menu is open. With `completing`, whether `enter` accepts or sends is the
core's answer ([What kyubi-core decides](#what-kyubi-core-decides)), so
one binding serves both. The predicate grammar accepts the parenthesized
forms below, and the `Composer > Input` rows win over gpui-base's
`Input` bindings of the same keys
([Q44](open-questions.md#settled-by-a-test-or-prototype), partly
answered by a test on 2026-12-14;
[D87](architecture.md#decision-records)).

| Keys | Predicate | Action |
|---|---|---|
| `enter` | `(Composer && (completing \|\| !enter_breaks)) > Input` | send; with `completing`, accept the completion |
| `enter` | `Input` (gpui-base default), with `writing.composer.send_key` at `ctrl-enter` and no menu open | new line ([D1193](architecture.md#decision-records)) |
| `shift-enter` | `Input` (gpui-base default) | new line |
| `secondary-enter` | `Composer > Input` | send |
| `escape` | `Composer > Input` | in order: close the completion menu, cancel the edit, cancel the reply, leave the composer for the newest event on screen, scrolling nothing (D863); with Vim keys [the modes](#modes) come first and it never leaves, nor does it in [`standard`](#the-arrow-keys-and-the-composer) (`composer::Cancel`) |
| `up` | `(Composer && empty) > Input` | edit the last message this account sent that can be edited (`composer::EditLast`, D250) |
| `up` | `Composer > Input`, in `standard` | a line up, and from the first line to the newest message (`composer::Up`, D1060) |
| `up` / `down`, `ctrl-p` / `ctrl-n` (not in `standard`), `shift-tab` | `(Composer && completing) > Input` | previous / next entry of the completion menu (`composer::PrevCompletion`, `NextCompletion`), wrapping |
| `tab` | `(Composer && completing) > Input` | accept the selected completion, or the first while none is selected (`composer::Accept`) |
| `tab` | `Composer > Input` | with no menu open, complete the word before the caret as a person's name, or what may stand at the caret of a slash command (`composer::Complete`) |
| `secondary-e` | `Composer` | the emoji picker (`composer::PickEmoji`, [The emoji picker](#the-emoji-picker)); once more, its stickers |
| `secondary-b` / `secondary-i` / `` secondary-` `` | `Composer > Input` | bold / italic / inline code (Markdown markers around the selection) |
| `secondary-shift-enter` | `Composer` | send the draft to several rooms (`broadcast::Open`; broadcast module): opens the [picker](#sending-to-several-rooms) |
| `secondary-u` | `Composer` | attach a file through the platform's file dialog (`composer::Attach`), then review it before it is sent |
| `secondary-l` | `Composer` | open the dialog that drafts a poll, or close it and keep the draft (`composer::TogglePoll`, D1050); in a room, where polls are offered |
| `secondary-v` | `Input` (gpui-base default) | paste; in a composer, formatted text [as Markdown](#pasting-into-the-composer) |
| `secondary-shift-v` | `Input` | paste as plain text (`composer::PastePlain`, D1331); in every text input |
| `secondary-.` | `Composer` | the menu of the [misspelled word](#spelling) at the caret, or else of the last one before it, or else of the next (`composer::SuggestSpelling`, D1386); `z =` too in Vim's Normal mode |
| `f7` / `shift-f7` | `Composer` | the next / previous misspelled word, around the end (`composer::NextMisspelling`, `PreviousMisspelling`); `] s` and `[ s` too in Vim's Normal mode |
| `z g` | `Composer`, in Vim's Normal mode | add the word that `z =` is of to your dictionary (`composer::AddToDictionary`) |
| `alt-o` (`ctrl-alt-o` on macOS) | `Composer` | go to the message that the reply answers (`composer::GoToReplied`, [D1251](architecture.md#decision-records)) |
| `alt-i` (`ctrl-alt-i` on macOS) | `Composer` | have the reply notify the person it answers, or not (`composer::ToggleReplyBell`, [D695](architecture.md#decision-records)) |
| `secondary-shift-a` | `Composer` | send as (`composer::SwitchAccount`): replace this panel, in place, with the same room seen through the next local account that has joined it, or focus that account's panel if one is open ([accounts-and-crypto.md](accounts-and-crypto.md#choosing-send-as)); the layout edit is `replace_context` |
| `ctrl-w` | `Input` | delete the word before the caret (`input::DeleteToPreviousWordStart`), as in vim's insert mode; in every text input, not only the composer |

`tab` opens the menu or takes from it instead of moving focus, so
`escape` is the documented way out of the composer, with Vim keys
`escape` and `k`, and in `standard` `up` and `f6`. That keeps the
composer from being a keyboard trap (WCAG 2.2 SC 2.1.2,
<https://www.w3.org/TR/WCAG22/#no-keyboard-trap>).

#### Dictionary

Your dictionary, open above a composer ([Spelling](#spelling)).

| Keys | Predicate | Action |
|---|---|---|
| `enter` | `Dictionary > Input` | the next line, for another word |
| `secondary-enter` | `Dictionary > Input` | save the words (`dictionary::Save`) |
| `escape` | `Dictionary > Input` | close it and keep the words it had (`dictionary::Close`) |

#### ThreadPanel

Context `ThreadPanel`, around the thread's timeline and composer. The
bindings of the thread itself are `kyubi-feature-threads`' keymap
fragment; the view is hosted by `kyubi-ui`.

**Decided** ([D1436](architecture.md#decision-records)), built on
2027-01-02: every key of a [timeline](#timelineevent)'s message acts on
the selected message of a thread, in each preset, and so do the keys
that move the selection, go to the composer (`i`, `a`) and
[select several](#selecting-several). Only `t` and `z a` have nothing to
do here. The table has the keys that are the thread's own, and those
that came to threads one by one before that.

| Keys | Action | Not in text |
|---|---|---|
| `g r` | select the thread root; in a long thread the oldest message loaded so far, which has the panel load the ones before it | yes |
| `g p` | focus the parent room's timeline panel, opening it if closed | yes |
| `q` | close the thread panel and focus the parent timeline | yes |
| `shift-p` | keep this thread panel: the next thread opened from the timeline is added beside it instead of replacing it (`panel::KeepOpen`) | yes |
| `shift-s` | toggle the thread subscription (MSC4306; gated per account) | yes |
| `g shift-u`; `shift-r` too in the `kyubi` preset | mark the thread read (`threads::MarkRead`) | yes |
| `e`; `shift-d`, `delete` | edit, delete the selected message, as in a [timeline](#timelineevent) (D250) | yes |
| `g a` / `g x` | send again / give up what was not sent, as in a [timeline](#timelineevent) (D251) | yes |
| `g shift-v` / `g y` | verify the person whose identity changed / take note of it, as in a [timeline](#timelineevent) (D870) | yes |
| `g f` | forward the selected message, as in a [timeline](#timelineevent) (D252) | yes |
| `g l` | load the message the selected reply answers, after that failed, as in a [timeline](#timelineevent) (D691) | yes |
| `g shift-k` | look for the selected message's key in the backup, as in a [timeline](#timelineevent) (D773) | yes |
| `g o` | go to the message the selected one answers, as in a [timeline](#timelineevent) (D693) | yes |
| `y`; `secondary-shift-c` | copy the selected message's text with its formatting (`timeline::CopyText`); as plain text (`timeline::CopyPlain`, D1330) | yes |
| `.` | the menu of the selected message | yes |
| `+`; `1` … `9`; `g +` | pick a reaction to the selected message, toggle its nth reaction, show who reacted, as in a [timeline](#timelineevent); the `kyubi` preset's quick reactions `l`, `h` and `d` too (built 2026-12-23, D614), and `r` since D1436 | yes |
| `o`, `g h`, `g d`, `g z` | on the selected message, as in a timeline panel: open what it holds, an image, a drawing, another file or its first link (`media::Open`, D301), reveal or mask its spoilers, open or close its `details`, show the code of its [drawings](#drawings) (`timeline::ToggleDrawing`, D932) (`timeline::ToggleSpoilers`, `ToggleDetails`; built 2026-12-22, D382; also a click). The link's question waits in this panel and is answered with the timeline's keys | yes |

*Built (2026-12-03):* the thread panel (view `thread`, key context
`ThreadPanel`) and the thread list (view `thread_list`, key context
`Navigation ThreadList`), hosted in `kyubi-ui`
(`src/workspace/threads.rs`) for the threads module. The module's
fragment binds `t` and, with Vim keys, `space o h` (`threads::OpenList`)
in `Timeline && !Input`; `g r`, `g p`, `q`, `shift-s`, `g shift-u` and,
without Vim keys, `shift-r` (`threads::MarkRead`, a threaded read
receipt), `n`/`shift-n` (`threads::NextUnread`/`PrevUnread`) and `j`/`k`
(`threads::SelectNext`/`SelectPrev`) in `ThreadPanel && !Input`; and
`enter`/`o`, `shift-s`, `f` (`threads::ToggleFilter`), `m`
(`threads::LoadMore`), `n`/`shift-n` and `j`/`k` in
`ThreadList && !Input`. Accessibility IDs: `kyubi.panel.thread.<p>`, its
`.header`, `.badge`, `.composer` and `.row.<k>`;
`kyubi.panel.thread_list.<p>`, its `.filter` and `.entry.<k>`, with
`<k>` the thread's interned key. `threads::NextUnread` and `PrevUnread`
go to the thread the core's `next_unread` names (TH-13): the nearest
listed thread with something unread, wrapping, never a quiet one. In the
thread list they select it (built 2026-12-04). In a thread panel they
show it in the panel's place (built 2026-12-05): the core's
`replace_context` (LT-31) puts the new thread's panel in the same group
at the same tab index, with the old panel's links and its mark as its
timeline's thread panel, or focuses the panel that shows the thread
already. The move goes through the room's thread list. Where none is
loaded, the first move asks for it through the panel's own account, says
so, and waits; since 2026-12-13 it is made by itself once the list's
first page has ended, while the panel still has focus and shows the
thread it was asked from, and dropped otherwise: when the user leaves
the panel, when the list fails to load, when the page ends with no other
unread thread, when a later press takes its place, or when the panel's
composer holds a draft, which the move would drop (the notice says the
panel stayed). Since 2026-12-22 the core decides both the press and what
becomes of the wait (`UnreadWait`, TH-14 to TH-17, D381), and the press
after a list that could not be loaded asks for it again. Opening a
thread asks for no list. The thread panel draws its rows through a list
as a timeline panel does (since 2026-12-13): it follows its tail, and
its read receipt goes out only while it shows its newest row. Only the
threads the list has loaded count, and a draft in the old thread's
composer goes with its panel, as on `q`.

*Built (2026-12-22, [D260](architecture.md#decision-records); in one
header since 2026-12-23, [D612](architecture.md#decision-records)):*
each one's head. It is part of the panel's header, or a strip under the
tabs where these take the header's place. The thread panel's says how
the thread begins, and has the buttons `.read` (`threads::MarkRead`,
while something is unread), `.follow` (`threads::ToggleSubscription`,
where the account can follow threads), `.threads` (`threads::FocusList`)
and `.room` (`threads::FocusParent`); its tab is "Thread · " and how the
thread begins. The thread list's has its count and the filter's answers
`.all` and `.mine` (`threads::ToggleFilter`); under the entries `.more`
(`threads::LoadMore`) stands while the server has more. An entry shows
the avatar and the name of who started the thread, when it was last
active, up to two lines of its text, its number of replies and, on a
line of its own, the latest one. A click opens it, as `enter` does; a
press from the accessibility tree selects it, as in every list. An entry
whose thread is on screen or in a tab carries a mark at its left. A
right click, or `.`, opens its menu: open, open in the other place
(split or tab), follow or stop following, mark as read. A thread draws
the same day rules as a room, and says "Loading the thread…" until its
messages are there.

<a id="the-rooms-sidebar"></a>

*Built (2026-12-23, [D610, D611](architecture.md#decision-records)):*
the room's sidebar. At the right of a timeline's messages stands one
list, the room's members or the room's threads; showing one puts it in
the other's place. The header's Members and Threads buttons
(`timeline::ToggleMembers`, `threads::ToggleList`) show and hide their
list, and `shift-m` and `shift-t` (`timeline::FocusMembers`,
`threads::FocusList`) send the keys to it, showing it first. In the
threads, every key of the thread list works; `shift-enter`
(`threads::OpenOther`) opens the selected thread in a tab where
`messages.threads.open_in` says a split, and in the split where it says
a tab; `shift-t` hides the list and `escape` goes back to the messages.
A thread opens where `messages.threads.open_in` says, and the list
stays, with the thread marked. A new split gives the thread less than
half where that keeps the list beside the messages and leaves the thread
320 px ([D613](architecture.md#decision-records)). In a panel too narrow
for both, a list lies over the messages while it has the keys, and hides
once a thread is opened from it or the messages get them. Which list a
timeline shows is saved with the window and with a layout. What is drawn
and what a press leaves is `kyubi_core::room_sidebar`
([verification.md §128](verification.md#128-the-rooms-sidebar)); the
view is `workspace/room_sidebar.rs`. Accessibility IDs: the buttons
`.members` and `.threads` of `kyubi.panel.timeline.<p>`, and under the
latter the thread list's own suffixes.

*Built (2026-12-04):* the main timeline's thread rows. Under a thread
root's row a `Status` (`kyubi.panel.timeline.<p>.row.<k>.thread`) says
its reply count, its latest reply and, where the threads module is
active, the core's badge; under a thread reply shown inline (the module
off) a `Link` with the same ID, labelled "in thread", runs
`timeline::SelectThreadRoot`, bound to `g r` in `Timeline && !Input`,
which selects the thread's root when it is loaded. The row's label ends
with the same text. Since 2027-01-01 the latest reply is one line with
its formatting, here and in the thread list, as a quote shows a message
([D1250](architecture.md#decision-records)).

*Built (2026-12-16):* the member sidebar. `timeline::ToggleMembers` (`m`
in `Timeline && !Input`, and a button in the timeline's header) shows
the room's members at the right of that timeline's messages and hides
them again. Each timeline panel has its own. `shift-m`
(`timeline::FocusMembers`) sends the keys there, showing it first: the
context `Members` then holds, so the members view's keys work, and
`escape` (`members::LeaveSidebar`) sends them back to the messages. The
panel stays the timeline, so its account, its receipts and what an open
is placed beside do not change. The sidebar is the members view's list
under its role headings, with the same order, filter and actions, and
its accessibility IDs are `kyubi.panel.timeline.<p>.members…`. Since
2026-12-23, in a panel too narrow for both, it lies over the right part
of the messages, which keep their width, and covers neither a dialog nor
the composer; the same keys and buttons hide it. It shares its place
with the room's threads ([The room's sidebar](#the-rooms-sidebar)).

*Built (2026-12-23):* a narrow room header. As the panel gets narrower
the header leaves out, in this order, the words beside the lock (its
tooltip keeps them), the split buttons, room info, pins and threads,
keeping a preview, and search and members. The room's name and the
button that closes the panel stay. In place of what is left out stands
"More" (`.more`), which opens the panel's menu (`context_menu::Open`),
the one of a right click on the header; every button of the header has
its entry there. The widths are in `workspace/header_fit.rs`.

*Built (2026-12-07):* the members view. `timeline::OpenMembers`
(`space o m` in `Timeline && !Input`) opens the focused room's members
from its timeline, through the timeline's account, where the layout
core's open rules place it. The actor follows the room's members until
no members view shows the room: it sends the joined, invited, left and
banned members when read and again whenever a member or power-levels
event arrives for the room, read from the store then. Since 2026-12-26
([D972](architecture.md#decision-records)) the members the account knows
are listed while its homeserver is asked for the rest, with "Loading the
rest…" above them and "so far" behind their number, and they stay when
the rest does not come. Each member is named by the actor's interned key
and shown by its display name and, since 2026-12-17
([D92](architecture.md#decision-records)), its user ID under it, or by
the user ID alone, with its role and power level as the actor read them
from the room's power levels (a creator of a version 12 room shows as
"creator", with no number). The user ID is drawn and is in no label,
accessibility ID or snapshot: a member without a name is labelled "A
member without a display name" ([Q207](open-questions.md#for-the-user)).
The view shows one membership at a time, joined first; `]`/`[`
(`members::NextMembership`, `PrevMembership`) show the next or previous
of joined, invited, left and banned
([Q206](open-questions.md#for-the-user)). Which of them it lists and in
which order is the core's `member_order`
([verification.md §38](verification.md#38-member-order-and-filter), for
the owner to confirm, [Q178](open-questions.md#for-the-user)), over the
names and the filter field's text, each case-folded; `/`
(`members::FocusFilter`) puts focus in the field, and in it `escape`
(`members::ClearFilter`) clears it and `enter` (`members::LeaveFilter`)
keeps it, each going back to the list (`MembersFilter > Input`). The
rows are a `uniform_list`. `j`/`k` and `down`/`up`
(`members::SelectNext`/`SelectPrev`) select; the selection stays on its
member while the list changes and is dropped when the member is no
longer listed ([TODO.md](../TODO.md), the members view). `enter`, `o`
and `l` (`members::OpenChat`) open the joined direct room the panel's
account shares with the selected member, as a link to the member would
(the core's `link_opens`). *Built (2026-12-13):* with none the panel
asks whether to start one, an `AlertDialog`
(`kyubi.panel.members.<p>.chat`, key context
`Navigation Members chat_asking`, the snapshot's `chat` naming the
member by key; automation protocol 23) that keeps the member it asks
about while the selection moves; `enter` (`room::StartDm`) has the
panel's account ask the core again, confirmed, and create the direct
room only on its `Chat`
([privacy-and-security.md](privacy-and-security.md#the-inventory), row
47), and `escape` (`room::CancelStartDm`) drops the question. Nothing is
created without it. `r` (`members::Refresh`) reads the list again, and
`reporting::ReportUser` (in the member's menu; `space r u` with Vim
keys, the reporting module's binding in `Members && !Input`) reports the
selected member through the report dialog. Key context
`Navigation Members`; accessibility IDs `kyubi.panel.members.<p>`, its
`.membership` (a `Heading` naming the membership shown and its count),
`.filter` (a `SearchInput`), `.state`, `.list`, `.member.<k>` (each a
`ListItem` labelled with the name, role and power, the selection
`aria-selected`), `.identity` and `.report`. Its snapshot model is
`members` (automation protocol 13): the account, the room, `state`,
`membership`, `filter`, the members listed in the view's order (`ref`
`user:<k>`, the display name, `own`, `membership`, `power`, `role`),
`selected` and the report dialog. In the `standard` preset the bare keys
above are not bound: `enter` opens the direct room, the filter field's
`escape` and `enter` are the same, and the palette runs the rest.

How the panel's account trusts a member's identity is told in the
member's profile, which `u` opens, and not in the list
([D497](architecture.md#decision-records), 2026-12-23).

*Built (2026-12-22, [D470, D473](architecture.md#decision-records)):*
acting on members. The lists that have somebody stand over the members
as tabs (`members::Show`), *Asking to join* among them, which holds the
requests to join. A tab is an icon and a count, so that they fit on one
line of the sidebar; the heading, the tooltip and the label say its
name. `x` (`members::Mark`), or `secondary` and a click, marks the
selected member and goes to the next; a click with `shift` marks
everyone from the selected member to there (`members::MarkTo`), and the
member's menu has *Mark* too; `secondary-a` marks everyone listed under
the filter; while somebody is marked, `u` (`members::ClearMarks`) takes
the marks off instead of opening a profile. A right click on somebody
without a mark also takes them off, so that the menu is about whom it
was opened on. The acts take the marked members, or without marks the
selected one: `a` (`members::LetIn`: lets in who asked, invites who
left), `shift-x` (`Remove`), `shift-b` (`Ban`), `shift-u` (`Unban`,
among the banned; it opens a profile in a split elsewhere) and `shift-r`
(`SetRole`). They are in the member's menu and, while somebody is
marked, on the bar under the list. A menu offers an act where the power
levels let the account do it to this member. Since 2026-12-23
*Change role* says the role and the power level somebody has now, and
where the account may not change it, a line of the menu says it (D443).
The members of a space are opened from its tab's menu
(`timeline::OpenSpaceMembers`), and those of a selected room by
`space o m` in the navigator.

Since 2026-12-26 members are selected as in every list
([Selecting several](#selecting-several)), which replaces the marks of
the paragraph above: a box at each row's left edge ticks a member, `x`
ticks the one the keys are on and stays there, and a right click on
somebody without a tick is about them alone and leaves the ticks. While
somebody is ticked, `escape` takes the ticks off too, and the acts are
on the bar under the list.

The question before an act is one for the window, drawn at the foot of
the panel it was asked from, over the composer in a timeline
(`kyubi.panel.<view>.<p>.acting`, an `AlertDialog`, key context
`Acting`). It names the act, the people, the room and the account; lists
everyone where there is more than one, with why the core refuses some;
says what the account could not take back; and has the reason, the roles
to choose from with the power level beside them, the one they have now
marked (D443), and in a space the box for its rooms. `y` or
`secondary-enter` (`moderate::Confirm`) agrees, `n` or `escape`
(`moderate::Cancel`) closes it or stops what is under way, `p`
(`tasks::TogglePause`) pauses it between two requests or goes on, `b`
(`tasks::ToBackground`) closes the question while the work goes on in
the [tasks](#tasks), `r` or `tab` goes to the field, where a question
about people who ask to join begins (D1080), `h` and `l` choose the
role, `s` or `alt-s` takes the space's rooms in, `d` and `shift-d`, or
`alt-d` and `alt-shift-d` also from the field (`moderate::NextDelete`,
`PrevDelete`; a click is `SetDelete`), choose how far back the messages
of whoever is removed or banned are deleted too
([D1261](architecture.md#decision-records)), and `w` or `alt-w`
(`moderate::WithoutHistory`) goes on with invitations that failed over
the room's earlier messages without sharing them. `enter` alone agrees
to nothing. While requests go out it counts them. Afterwards it closes
if all were done and otherwise stays with why not, and "Try again" for
those that failed. The snapshot's `acting` names nobody, and a member's
`marked` says who is marked (automation protocol 50).

*Built (2027-01-02, [D1261](architecture.md#decision-records)):* "Delete
their messages" in the question before a removal or a ban, as *None*,
*Last hour*, *Last day* and *Last week*, where the account may delete
what others wrote in one of the rooms. It starts at *None*. With a span
the button says that messages are deleted too, and a line under the
choice says that this cannot be undone. Once the people are out their
messages are looked for and then deleted, each as a background task that
shows in the [tasks](#tasks) when it takes longer than a moment. Nothing
takes the keys meanwhile, and a search that is cancelled deletes
nothing. Where everybody on the list is out already, the button says
*Delete messages*. The snapshot's `acting` has `offers_delete` and
`delete_past` (automation protocol 93).

*Built (2027-01-02, [D1262, D1263](architecture.md#decision-records)):*
`/kick` and `/ban` take `--joined` with a time, such as
`/ban --joined 10m -d 1h`. The question then lists everybody who came
into the room in that time, and says of how many others the homeserver
does not say when they came, which it asks about in spite of `--yes`.
The account itself and whoever has power in the room are left out. A
reason goes behind `--reason` here. Changing or clearing the command
ends the reading.

#### Manage view

*Built (2026-12-22, [D471, D472](architecture.md#decision-records)):*
what a room or a space is set to, for everyone in it. `manage::Open`
(`space o e`; "Manage room" or "Manage space" in the menus of a room, a
subspace, a space's tab and a room's panel; the gear over the members)
opens it for the room in focus, and `manage::OpenSpace` for the space
the navigator shows. Its head says that everyone sees what is set here
and leads to the members and to Kyubi's own settings. It opens in place,
in the preview tab, and stays open once something in it is changed.

It is a list of lines in the sections *Overview*, *Access*, *Addresses*,
*Permissions* and *Servers*. In `Manage && !Input`, `j`/`k` select a
line, `]`/`[` or `pagedown`/`pageup` the first of the next or previous
section, whose heading comes to the top, `l`/`h` choose the next or
previous value, `enter` goes into a line's field, turns it on or off, or
opens the field for a power level of any number, `x` takes an entry off
the server list or puts it back, shuts a server out or lets it in, and
takes an address or the picture away, `p` chooses a picture
(`manage::SetPicture`), `u` takes the line's change back, `shift-u` all
of them, `r` reads the room again and `secondary-s` saves, from the
fields too. In the field for a new entry `enter` shuts out what is typed
and `secondary-enter` lets it in. Each list shows 60 entries or servers
at most; what is typed there narrows a longer one. A server with people
here says how many they are, and how many of them are creators, admins
and moderators. By mouse every value, box and button is a control of its
own.

The picture ([D1264](architecture.md#decision-records), since
2027-01-02) is chosen from a file, and is drawn from then on as it would
be uploaded. Nothing of it leaves this computer before the save. With
`path`, `manage::SetPicture` takes that file instead of asking for one.

Addresses ([D1265](architecture.md#decision-records), since 2027-01-02)
have a line each: what was just added on top, then the main one. Its
values are *Main*, *Listed* and *Not listed*, and "Take away" beside
them; an address of another homeserver is listed or none of the room's.
In the field over them (key context `ManageAddress`) `enter` adds what
is typed (`manage::AddAddress`): a name alone is an address of the
account's homeserver. The old main address is listed once there is a new
one, and has the dot of a change; `u` on it takes the new main address
back. An address of the account's homeserver that the room names and
that leads nowhere, or to another room, says so, and is made when it is
chosen to be *Listed* or *Main*. A save asks before an address is freed,
and names it. Where an address is not taken, its line is selected, and
the reason at the foot names none.

The room's version ([D1266](architecture.md#decision-records), since
2027-01-02) has a line in *Overview*, which says what the homeserver
recommends, or why there is nothing to do. "Upgrade…" on it, `enter` or
`v` (`manage::Upgrade`) reads what it would mean here and asks at the
foot (key context `manage_upgrading`). `l`/`h` or the arrows choose the
version (`manage::NextVersion`, `manage::PrevVersion`), `c` all who can
be creators beside the account, or none (`manage::ToggleCreators`), `i`
whether the others are invited (`manage::ToggleInvite`) and `s` whether
the new room takes the old one's place in its spaces
(`manage::ToggleSpaces`), each with `alt` held in every preset. By mouse
each version, person and choice is a control of its own. `y` or
`secondary-enter` agrees; a bare `enter` does not. Changes that wait are
saved or discarded first. In a room that was replaced the button is
"Bring the others along…", and asks the same without a version, with the
name of the room that replaced it. The upgrade goes on as one of the
[tasks](#tasks) when the view is closed.

The topic is written as Markdown, whatever `writing.composer.markdown`
says of the room's messages (D950). Its field starts from the Markdown
that gives the topic again; where no Markdown does, a line under the
field says that saving a change loses the rest of the formatting. A
topic that hides something and is too long to be sent with formatting is
not sent.

A changed line has a dot, and a bar at the foot counts the changes. A
save asks the account what each would do first: if the core refuses one,
nothing is sent and the foot says why; what it asks about stands in one
question (key context `Manage manage_asking`), under which the lines
stay where they are, answered with `y` or `secondary-enter`, or closed
with `n` or `escape`. A save under way is paused and goes on with `p`
and is stopped with `escape`; one of several settings is among the
[tasks](#tasks) too. What was not done stays a change, with why. Another
administrator's edit is shown as it arrives and leaves the changes made
here alone. Whoever lacks the power reads the same view without its
controls, and is told whose power it takes.

Accessibility IDs `kyubi.panel.manage.<p>`, `.title`, `.section.<name>`,
`.list`, a `ListItem` for each line (`.name`, `.join`, `.level.ban`; a
server, an entry and an unknown permission by their place, `.server.31`)
with its controls under it (`.value.<n>`, `.toggle`, `.field`),
`.question`, `.problem.<n>`, `.save` and `.discard`. The snapshot model
is `manage` (automation protocol 50): the lines with their value,
whether changed and whether locked, the count of changes, how far a save
is and what its question warns of. No server's name is in either.

*Overview* has "Encrypt the name and topic too"
([D1093](architecture.md#decision-records), since 2026-12-26) where
`labs.encrypted_state` is on for the account, and in any room that has
it. It turns the encryption of messages on with it, and the question of
the save says what stays visible and which apps won't show the name.
While a member's changed identity would hold the name back, nothing is
saved, and the view says what to settle first
([D1144](architecture.md#decision-records)).
Once it is on, it stays on, and the line has the button "Send again"
(`s`, `manage::ResendState`, [D1094](architecture.md#decision-records)),
which sends every value the account can read and may change once more,
for people who have no key to it. `/resendstate` does the same without
the Manage view. Both say how much was sent, and what was not and who
can send it. Each value sent can notify people in their other apps
([D1096](architecture.md#decision-records)). The lines are
`.encrypt_state` and its button `.encrypt_state.resend`.

#### Several rooms view

*Built (2026-12-26, [D1020, D1021](architecture.md#decision-records),
`workspace/several.rs`):* one page that sets several rooms and spaces of
an account together. With more than one ticked in the navigator,
*Manage* (`manage::Open`) and *Settings* (`room::OpenSettings`,
`secondary-shift-,`) open it, from the bar, a ticked row's menu or by
key. The rooms stand at its head, each with a button that takes it out
of the page; ticking another room later does not add it. It opens in
place, in the preview tab, and becomes a tab of its own once something
is chosen in it.

It has two sides that are never on one screen. *For everyone in them* is
the rooms' Matrix state: topic, encryption, who can join and read, the
server's public list, and each permission alone. *For you alone* is
Kyubi's own settings for them. `s` or `alt-s` (`several::OtherSide`)
goes to the other one.

- **A line says whether the rooms agree.** Where they do, their value is
  the chosen one. Where they do not, *As they are* is, and the line
  opens into which room has what (`o`, `alt-enter`). Each value says how
  many rooms have it. What could not be read, and rooms without such a
  setting, are listed there too, and never counted as agreeing.
- **Nothing is written that was not chosen.** Under a chosen value the
  line says how many rooms and spaces it changes, which it cannot and
  why ("that takes an admin"), and what it opens to whom. *Undo* takes
  it back. A setting that nobody may change from here says so and offers
  nothing.
- **The list of changes comes before anything is changed**, on both
  sides: every room with its value now and the new one, by setting or by
  room, each with a box that leaves it out. Warnings stand under what
  they are about, and the foot counts them. While the list is open it
  stays as it is, whatever happens in the rooms.
- **Kyubi's own settings** then change at once. **Matrix state** goes
  out one request after another as one of the
  [background tasks](#tasks), and goes on if the page is closed. Just
  before a room's first request, and again before each other one, its
  values are read from the homeserver. If one of those listed is another
  by now, the rest of that room is left alone. A request that would do
  something the list did not warn of is not sent.
- **The list then says what became of each change.** If all were made it
  closes. If not, the choices stay on the page, and *Try again* in the
  background tasks goes back to them: the rooms that have the value by
  then are no change any more.

| Keys | Where | Action |
|---|---|---|
| `j` / `down`, `k` / `up` | lines, changes | the next / previous one (`several::SelectNext`, `SelectPrev`) |
| `]` / `pagedown`, `[` / `pageup` | lines, changes | the first of the next / previous section or heading (`several::NextSection`, `PrevSection`) |
| `l` / `right`, `h` / `left` | lines | the next / previous value for all (`several::NextValue`, `PrevValue`) |
| `enter` | lines | write one value for all, where the setting takes one (`several::Write`); again to take it (`Apply`), `escape` to go back (`LeaveField`) |
| `o`, `alt-enter` | lines | which room has what (`several::ShowRooms`) |
| `u` / `delete`, `shift-u` / `shift-delete` | lines | take back the line's choice (`several::Undo`), or all of them (`Discard`) |
| `s`, `alt-s` | the page | the other side (`several::OtherSide`) |
| `secondary-s` | the page | the list of changes (`several::Review`) |
| `x`; `space` without Vim keys; `secondary-shift-x` in `standard` | changes | leave one out, or put it back (`several::Mark`) |
| `b`, `alt-b` | changes | by room, or by setting again (`several::GroupByRoom`) |
| `secondary-enter` | changes | make them (`several::Make`) |
| `p` | changes being sent | pause, or go on (`tasks::TogglePause`) |
| `escape` | changes | go back; while they are made, stop after the one under way (`several::Back`) |

By mouse every value, box and button is a control of its own;
`several::Select`, `Choose`, `MarkChange`, `ShowSide`, `Group` and
`TakeOut` are what a click does. Key contexts `SeveralRooms` with
`several_asking`, `several_making` or `several_made` while the list is
open, and `SeveralValue > Input` in the field.

Accessibility IDs `kyubi.panel.several_rooms.<p>`, `.title`,
`.side.<name>`, `.rooms` with `.room.<n>`, `.section.<name>`, `.list`
with a `ListItem` for each line (`.line.join`, `.line.level.ban`; an
unknown permission by its place) and its controls under it, `.review`,
`.changes` with `.change.<n>`, `.group.<name>` and `.make`. The snapshot
model is `several_rooms`: the rooms by number, the lines with whether
the rooms agree, what is chosen, whether locked and how many warnings,
and the list of changes with what became of each. No value that somebody
wrote is in either.

#### Search

*Built (2026-12-22):* the message search
([D360, D361](architecture.md#decision-records), `workspace/search.rs`,
`kyubi-matrix`'s `account/search.rs`). `search::InRoom` opens it for the
room in focus: the focused panel's, or the one selected in the
navigator. `search::InAccount` opens it for every joined room of the
account in focus, and `search::InAllAccounts` for those of every account
of the profile ([D892](architecture.md#decision-records), built
2026-12-26). In an open search they only narrow or widen it.

| Keys | Where | Action |
|---|---|---|
| `/` | a timeline, room info | search this room (`search::InRoom`) |
| `space o /` | outside text | search every room of the account (`search::InAccount`) |
| `space /` | outside text | search all accounts (`search::InAllAccounts`) |
| `secondary-f` / `secondary-shift-f` / `alt-shift-f` | the `kyubi` preset, text too | the three of them |
| `j` / `down`, `k` / `up` | the messages found | the next / previous one (`search::SelectNext`, `SelectPrev`) |
| `g g` / `home`, `shift-g` / `end` | the messages found | the newest / the oldest shown (`search::SelectFirst`, `SelectLast`) |
| `enter`, `o`, `l` | the messages found | go to the message (`search::Open`), as a click does |
| `/` | the messages found | back to the field (`search::FocusField`) |
| `a`; `alt-a` in the field | the search | the next of this room, this account and all accounts (`search::ToggleScope`); the buttons over the field go to each (`search::SetScope`) |
| `shift-a` | the messages found | have the selected one open as the next of the accounts that found it (`search::NextAccount`); a click on an account's badge opens it as that one at once |
| `b` | the messages found | load older messages of the room and search them (`search::LoadOlder`), as its button does |
| `alt-d` | the search, while it asks how far back to fetch | the next answer (`search::NextDepth`); a click on one picks it (`search::PickDepth`) |
| `alt-enter` | the same | give the answer picked (`search::StartFetching`), as its button does |
| `enter`, `down` | the field | go to the messages found (`search::LeaveField`) |
| `escape` | the field | clear the search and go to the list (`search::ClearField`) |

- **It searches while the user types**, and shows what it finds newest
  first, with the words found marked, the sender, the time and, in a
  search of every room, the room. At most 200 are shown, with how many
  there are.
- **It looks words up in the account's message index** (built
  2026-12-25, [D890, D891](architecture.md#decision-records)), which
  holds every message this computer has had since. Right after the
  update that brought the index, the rooms are read into it once; a
  search of every room shows what it finds as they are, and says that it
  goes on. A search of one room has that room read first.
- **A line under the field** says how many messages it looked through,
  how far back they go, and how many could not be decrypted. Where
  several accounts answered it names how many accounts instead, since a
  message that two of them have would count twice. A search finds only
  what this computer holds, so a search of one room can load older
  messages, and a search of every room that finds nothing says where to
  do that.
- **It asks how far back to fetch old messages**, once for each profile
  ([D893](architecture.md#decision-records), built 2026-12-26), while
  `messages.search.history` is `ask`. The question stands under the
  field and holds nothing up: what is typed is searched meanwhile. Its
  answers are everything, 5 years, 1 year, 90 days, and only what
  arrives, which asks the homeservers for nothing older than that
  moment, only for what came while kyubi was not connected. The answer
  goes to the profile's settings, and each account and room can have its
  own there. A policy or the command line that holds the setting is said
  in the status line.
- **It says since when nothing is missing** in the rooms it looked
  through, once all of them were, and which rooms that is not said of:
  those that the settings leave out, and those whose homeserver gives no
  older messages. It says nothing of it while that is not known for one
  of them, and that it holds up to the last connection while one of the
  accounts has none. While old messages are fetched, while that is
  paused and when there is no space left for them, a button beside it
  says so and opens the [tasks](#tasks).
- **Every word has to be in the message**, anywhere in it and in any
  case. `from:hana` finds one person's messages, and `has:image` those
  with an image; `has:` also takes `video`, `audio`, `file`, `link`,
  `poll` and `sticker`. The view says so while the field is empty.
- **A spoiler stays hidden**: its text is neither shown nor found, and
  "[Spoiler]" stands in its place.
- **Opening a message** selects it in its room's timeline, and opens it
  in an event panel (D68) where the timeline has not loaded it. The
  search stays open.
- **In a search of all accounts** every account looks through its own
  messages, and one list shows what they found. A message that several
  have stands once, with the badge of each; the outlined one is the
  account it opens as, the search's own where that one has it. Where two
  accounts hold different text for one message, both are listed. The
  count says "Up to" where accounts found more than they list and may
  share some. An account that is paused or stopped is not searched, and
  the line under the field says so, as it does where an account could
  not read its messages. With one account the choice is not there.
- **Where and when to look** can be typed: `in:garden` for the rooms
  with that in their name or address, `account:work` for one's own
  accounts by name, user ID or tag, `before:2025-03` and `after:2025`
  for a time. The date is a year, a month or a day, which itself is left
  out. These alone, without another word, list all there is. The line
  under the field says so where a date cannot be read.
- **Kept with the layout** are the panel and its room, never what was
  typed. A search of all accounts comes back as one of its own account.

Key contexts `Navigation MessageSearch` and, in the field,
`SearchField > Input`; both have `depth_asking` while the view asks how
far back to fetch. Accessibility IDs `kyubi.panel.search.<p>`, its
`.field`, `.scope` (a `RadioGroup`, with `.scope.room`, `.scope.account`
and `.scope.all`), `.state` (a `Status`), `.list` (a `List`),
`.result.<k>` (each a `ListItem`), `.result.<k>.as.<n>` for account
`n`'s badge, `.older`, `.here` (a `Status`: what is missing) with
`.here.tasks`, and the question `.depth` with `.depth.choices` (a
`RadioGroup`), `.depth.<value>` for each answer and `.depth.start`. The
snapshot's `search` model (automation protocol 43; the scope and the
accounts, 74; what is missing and the question, 83) has the counts and,
for each message found, a `found:<k>` reference, its room by number and
the accounts that found it; the query and the messages are redacted
unless values are asked for.

#### Room info

*Built (2026-12-22):* what a room is
([D362](architecture.md#decision-records), `workspace/room_info.rs`,
`kyubi-matrix`'s `account/room_info.rs`). `room_info::Open`
(`space o i`, a timeline's info button, a room's menu, the palette)
opens it for the room in focus. It shows the avatar, name and
[whole topic](#the-topic), with a button to change it for whoever may,
how many members there are, whether messages are encrypted, who can join
and who can read earlier messages, the account's own role, the room's
version, its address and its room ID. Buttons lead to the search, the
members, the [Manage view](#manage-view) and, once the account has
joined, the room's own settings (`room::OpenSettings`, D146). It follows
the room while it is open and sends nothing but, at most, the fetch of
the room's avatar.

A space has the same view since 2027-01-02, opened from a change that
names it ([D1408](architecture.md#decision-records)), without the search
and with "Manage space". Where the room or the space is not open in a
panel already, "Go to the room" or "Go to the space" opens it.

| Keys | Action |
|---|---|
| `enter` | go to the room or the space (`room_info::GoTo`), as its button does |
| `y` | copy the room's address (`room_info::CopyAddress`), as its button does |
| `shift-y` | copy the room ID (`room_info::CopyId`), as its button does |
| `shift-e` | save the room's message keys to a file (`room_info::ExportKeys`), as its button does in an encrypted room: the account's verification panel asks for the passphrase (D1422) |
| `/` | search this room |
| `j` / `k`, `down` / `up` | scroll by a line, with the source panel's actions (`source::ScrollDown`, `source::ScrollUp`) |
| `g g` / `shift-g`, `home` / `end` | scroll to the start or the end (`source::ScrollToTop`, `source::ScrollToBottom`) |

In a room with encrypted state (D1090) a line says so, and a note stands
under the topic for a name, topic or picture that is not simply the
encrypted one: it isn't encrypted, its key is missing, or somebody set
an unencrypted one later, which isn't shown. The Manage view has the
same notes under the name and the topic. Key context
`Navigation RoomInfo`, with `link_asking` while a link of the topic
asks. The address and the room ID are drawn and copied, and are in no
label, accessibility ID or snapshot (D92).

#### Profile

*Built (2026-12-22):* who somebody is
([D440 to D444](architecture.md#decision-records),
`workspace/person.rs`, for what the other accounts of the profile add
`workspace/shared_rooms.rs`, and for blocking a device
`workspace/device_blocks.rs`; `kyubi-matrix`'s `account/person.rs` and
`account/device_blocks.rs`; what it asks, lists and says is decided by
`kyubi-core::person`,
[verification.md §111](verification.md#111-person-panel)). It opens for
the sender of a message or for a member of a room, with a click on their
avatar or name, for a person a link names, with a click on the mention
or `o` ([D714](architecture.md#decision-records)), *Show profile* in the
menu, `u`, or the palette. It opens where any other view does, as a tab
of the target group or to the right of a lone group; `shift-u` and
*Show it to the right* always split. One person of one room has one
view, which another opening focuses.

It shows, as the panel's account sees them: the banner; the picture and
the name of their profile; the pronouns; the user ID, with a button that
copies it; the status; the biography, as plain text; whether this
account has verified them; what time it is for them; each of their
devices, with who vouches for it
([D1300](architecture.md#decision-records)) and whether it can read what
this account sends and why not; and the profile fields kyubi does not
know, folded. Where the profile has several accounts it names the one
that trust and actions go through. A line names the room it was opened
from only where the person is not in it.

Since 2026-12-23 it lists the **rooms you share** and, in a group of
their own, the **spaces**, those of every account of the profile (D442),
each once: with a badge for each of your accounts in it where there are
several, the person's role there, and the name they have only there
(D443). A role is quiet for an ordinary member and clear for a moderator
and above; a power level without a name is shown as its number, and the
exact one is in the tooltip. A press opens the room as the account whose
badge is outlined, a press on another badge as that one. The first 12
devices, rooms and spaces are drawn until the rest is asked for. The
view says while an account still asks, when one failed, and when one is
offline.

Opening it asks the homeserver for the profile and for the shared rooms,
and so does *Refresh*. The other accounts ask nothing when it opens, and
their rooms are those this computer knows of, which the view says. On
*Refresh* they ask their own homeservers in turns, seconds apart
([D1204](architecture.md#decision-records)). With
`privacy.people.other_accounts` set to `always` they ask when it opens
too, but not for somebody the panel's account knew of no shared room
with at that moment, as a link may name them
([D714](architecture.md#decision-records)); with `never` they don't ask
at all. A view that comes back with a saved window asks nothing, says
so, and offers *Load the profile*. The devices are asked for only by
*Ask for the devices*, which is there where the account does not keep
their list up to date by itself (D441). Names of devices that the
panel's account was not given come through an account of yours on the
person's homeserver, if there is one, and the view says which.

Since 2026-12-23 each device of another person has a **Block** button
(D444). It asks first, under the device, and says what a block does and
what it does not: the device gets no key from the next message on, keeps
what it could read, is told, and the person's other devices can pass on
what they read. Where the profile has several accounts the question
names the view's own and has a second answer, for every account of the
profile that shares a room with the person and does not block the device
yet, and it names those too. Where the accounts differ, a third answer
does the reverse for the others alone. A blocked device is shown as
blocked and has *Unblock* in the button's place, which asks the same
way; a line under it names the other accounts that block it, those that
first have to ask for the device, and those that could not block it,
with the reason. An act goes on when the view closes; what fails then is
said in the status line. The user's own devices cannot be blocked. One
that was, while the account it belongs to was locked or had not joined
the profile, has *Unblock*.

Since 2027-01-02 a button under the devices blocks them all, those the
person adds later too, or lifts the block of them all
([D1301](architecture.md#decision-records)). It asks in the same place,
for the view's own account alone. While the person is blocked a line
over the devices says so. There is no button for the user's own
accounts, nor where the account can't tell whether it blocks the person,
as where it knows no identity of theirs and has none of its own.

| Keys | Action |
|---|---|
| `m` | open the direct chat with them, or ask whether to start one (`person::Message`): `enter` starts it (`person::StartChat`), `escape` drops the question (`person::CancelChat`) |
| `shift-v` | ask them to verify each other, and open the verification panel (`person::Verify`) |
| `r` | ask the homeserver for the profile and the shared rooms again (`person::Refresh`) |
| `y` | copy the user ID (`person::CopyId`) |
| `v` | show the picture whole in the [media viewer](#media-viewer) (`person::ViewPicture`), as a click on it does; it is not saved from there |
| `b` | load the banner, where the settings hold it back or it did not load (`person::LoadBanner`); a button in its place does the same |
| `d` | ask for their devices (`person::CheckDevices`) |
| `shift-d` / `shift-m` / `i` | show all devices / all shared rooms / the other profile fields, or fold them again (`person::ToggleDevices`, `ToggleRooms`, `ToggleFields`) |
| `shift-j` / `shift-k`, `shift-down` / `shift-up` | select a shared room or space (`person::SelectNextRoom`, `SelectPreviousRoom`) |
| `enter` | open the selected one (`person::OpenRoom`), as a click on it does |
| `a` | have the selected one open as the next of your accounts in it (`person::NextAccount`); a click on a badge opens it as that account at once |
| `]` / `[`, `alt-shift-down` / `alt-shift-up` | select a device (`person::SelectNextDevice`, `SelectPreviousDevice`); the keys are on a device or on a room, never on both |
| `shift-b`, `shift-delete` | block the selected device or lift its block (`person::BlockDevice`), which asks: `enter` or `y` for this account (`person::BlockHere`), `a` or `alt-enter` for all of them (`person::BlockForAll`), `o` or `shift-enter` for the reverse for the others alone (`person::BlockForOthers`), `escape` or `n` for neither (`person::CancelBlock`) |
| `g shift-b`, `alt-shift-delete` | block all devices of the person, those they add later too, or lift the block of them all (`person::BlockPerson`, D1301), which asks: `enter` or `y` does it, `escape` or `n` does not |
| `space r u` | report them to the account's homeserver (`reporting::ReportUser`; reporting module), as the *Report* button does |
| `j` / `k`, `g g` / `shift-g`, and their other keys | scroll, as in [Room info](#room-info) |

Key context `Navigation Person`, `Navigation Person chat_asking` while
it asks about the chat, and `Navigation Person block_asking` while it
asks about a device or about all of them. The snapshot's `person` model
(automation protocol 51; the accounts, the roles and the spaces since
64, the blocks since 65, those of a person since 95) names the person by
key, the shared rooms and the devices by numbers of the window's own,
and has the texts, redacted unless values are asked for. The user ID and
the device IDs are drawn and copied and are in no label, accessibility
ID or snapshot, and the snapshot only counts the fields kyubi does not
know (D92). A saved window names the person by their user ID, in the
sealed file alone, as it names rooms.

#### Verification panel

*Built (2026-12-07):* the verification panel of one account
([accounts-and-crypto.md](accounts-and-crypto.md#verification)).
`verification::Open` (`space o v`) opens it for the focused panel's
account, or for the account its argument names (`{"account": n}`).
`shift-v` in `Members && !Input` (`members::RequestVerification`) asks
the selected member to verify and opens the panel. In
`Verification && !Input`:

| Keys | Action |
|---|---|
| `v` | `verification::VerifyDevice`: ask the account's other devices to verify this one (built 2026-12-17) |
| `j` / `k`, `down` / `up` | `verification::SelectNext` / `SelectPrev`: select a verification |
| `a` | `verification::Accept`: accept the selected request |
| `s` | `verification::StartSas`: start emoji verification |
| `shift-a` | `verification::AcceptSas`: accept the emoji verification the other side started |
| `y` | `verification::Confirm`: the emoji match |
| `x` | `verification::Cancel`: cancel, for example because the emoji differ |
| `shift-r` | `verification::SetUpRecovery`: set up recovery and show its key once |
| `e` | `verification::EnterRecoveryKey`: open the masked recovery-key field |
| `shift-n` | `verification::RenewRecoveryKey`: ask whether to make a new recovery key, where this device has one to replace (built 2026-12-22) |
| `shift-i` | `verification::ResetIdentity`: ask whether to reset the account's identity (built 2026-12-22) |
| `m` | `verification::NoteIdentity`: take note that the account's identity was replaced elsewhere, "It was me" (D872, built 2026-12-25) |
| `shift-e` | `verification::ExportKeys`: save the account's message keys to a file, under a passphrase typed twice (D1422, built 2027-01-02) |
| `i` | `verification::ImportKeys`: take message keys from a file (D1422, built 2027-01-02) |

In the form about a file of keys (`KeyFileEntry > Input`) `enter`
(`SubmitKeyFile`) goes on to the second field, and from the last one to
where the file is saved or to the import. `escape` (`CancelKeyFile`)
closes it.

While the recovery key is shown the key context adds `key_shown`: `c`
(`CopyRecoveryKey`) copies it marked and `d` (`DismissRecoveryKey`)
stops showing it. In the field (`RecoveryEntry > Input`) `enter`
(`SubmitRecoveryKey`) recovers with it and `escape`
(`CancelRecoveryKey`) closes it. Since 2026-12-17 the panel says in
sentences whether the device is verified, what each verification waits
for and how recovery and the backup stand, and has a button for each
action: on a verification, exactly those the core's `allowed` gives for
its step. A key with no verification selected, or with one selected that
has ended, acts on the only live one. An action the core does not permit
sends nothing. While the browsed account's device is unverified, a
banner in the navigator opens the panel, and so does a button on the
account's row in the account manager. In the `standard` preset
([D50](architecture.md#decision-records)) `down` / `up` select and the
field's `enter` and `escape` are the same; every other action of the
panel, and `shift-v`'s, has no chord yet and is reached through the
palette. Key context `Verification`; accessibility IDs
`kyubi.panel.verification.<p>`, its `.state` (a `Status`), `.flows` (a
`List`, there while there is a verification), `.flow.<k>` (each a
`ListItem`, the selection `aria-selected`, with a Click that runs
`verification::Select`), `.flow.<k>.emoji` and `.flow.<k>.emoji.<i>`
(each emoji a `ListItem` labelled with the emoji and its name),
`.recovery` (a `Status`), `.trouble` (an `Alert`: why the last command
did nothing), the buttons `.verify_device`, `.enter_recovery_key`,
`.submit_recovery_key`, `.cancel_recovery_key`, `.set_up_recovery`,
`.copy_recovery_key`, `.dismiss_recovery_key` and `.flow.<k>.<action>`,
`.recovery_key` (a `Dialog` whose label is fixed: the key is drawn as
plain text, which has no node), `.recovery_entry_dialog` and
`.recovery_entry` (the masked field, which publishes no value). What
leads to the panel is `kyubi.panel.navigator.<p>.verify_banner` with its
button `.verify`, and
`kyubi.panel.account_manager.<p>.entry.<n>.verify`. Its snapshot model
is `verification`: the account, `device`, `recovery`, `backup`, the
flows (`ref` `flow:<k>`, `step`, `outgoing`, `own_user`, the emoji in
clear, `actions`), `selected`, `recovery_key_shown`,
`recovery_entry_open`, `recovery_task` and `clipboard`, and never the
key or the field's text.

*Built (2026-12-25, [D872](architecture.md#decision-records)):* the
alert that the account's own identity was replaced elsewhere. The
panel's first part says it (`.replaced`, an `Alert`), with the buttons
"Look at its devices" (`.replaced.devices`, `account::Devices`) and "It
was me" (`.replaced.note`, `m`), above the ways to verify this device.
The navigator's banner leads there, in the error colour and before all
but a recovery key that waits, and the status line says it as it
happens, by the account's place on the rail. The snapshot has
`replaced`.

*Built (2026-12-22):* the reset of the account's identity and a new
recovery key without one
([Resetting the identity](accounts-and-crypto.md#resetting-the-identity),
[D390](architecture.md#decision-records)). Both ask in the panel first
and send nothing before the answer. The reset's question names what
loses nothing, another device or the recovery key, unless the account is
known not to have it, and then what the reset costs. Its button shows
where the core says (`shows_reset`: the device is known not to be
verified, or recovery is incomplete); the palette offers it always.
While a reset runs the panel says where it stands and has a button for
each move the core takes there (`takes`):

| Context | Keys | Action |
|---|---|---|
| `asks_reset` | `ctrl-enter` | `verification::ConfirmQuestion`: reset the identity. `enter` alone does nothing |
| `asks_new_key` | `enter` | `verification::ConfirmQuestion`: make the new recovery key |
| either question | `escape` | `verification::CancelQuestion` |
| `ResetPassword > Input` | `enter`, `escape` | `verification::SubmitResetPassword`, which sends the password and empties the field; `verification::CancelReset` |
| `reset_approval` | `enter`, `o`, `c` | `verification::ResetApproved`: the user says they approved the reset on the server's page; `OpenApproval` and `CopyApproval`: open that page, or copy its address |
| `reset` | `escape` | `verification::CancelReset`, once, while the server has not taken the new identity |
| `reset_stopped` | `enter` | `verification::RetryReset`: the step that failed again |

The panel shows the approval page's whole address, and opens it by the
rules for any link, so a Tor account only copies it, and an address that
is never opened is not offered for copying either. The new recovery key
is shown as the first one is. One that comes while no panel of the
account is on screen, which a tab behind another is not, is kept until
one has shown it; a notice says where it waits, and so does the
navigator's banner, before anything else it has to say. Accessibility
IDs, under `kyubi.panel.verification.<p>`: `.reset_identity` and
`.renew_recovery_key` (buttons), `.question` (an `AlertDialog`, either
question) with `.confirm_question` and `.cancel_question`, `.reset` (a
`Status`, an `Alert` when something went wrong), `.reset_password` (the
masked field, which publishes no value) and the buttons
`.submit_reset_password`, `.open_approval`, `.copy_approval`,
`.reset_approved`, `.retry_reset` and `.cancel_reset`. The snapshot's
`verification` model carries `reset` (`question`, `safer`, `stage`,
`said`, whether there is an `approval` page, and the moves it `offers`;
automation protocol 49), and never the password, the page's address or
the key.

*Built (2026-12-22):* a request that arrives opens the account's panel
behind what the user is at, through the core's `open_background` (LT-47,
[Q251](open-questions.md#for-the-user)): as a tab that is not activated,
or in the place of a start panel that is not focused. Focus stays. While
the panel is not on screen the notice and the navigator's banner say
that a request waits; on a focused start panel no panel opens and they
alone say it.

*Built (2026-12-07):* the event panel
([D68](architecture.md#decision-records)). `timeline::GoToPinned` on a
pinned entry, and `timeline::SelectThreadRoot` on a reply whose root is
not loaded, open the event with its context in a panel of its own,
through the timeline panel's account, where the layout core's
`open(from, facts, OpenKind::Target)` places it; the timeline keeps its
live tail, its context and its selection. The panel reads and does not
write: its rows, oldest first, with the event selected, and no composer,
read receipt or action that sends. Links, spoilers and `details` act in
it (D382). Key context `EventPanel`; accessibility IDs
`kyubi.panel.event.<p>`, its `.state` (a `Status` while it loads or when
it failed), `.rows` (a `List`) and `.row.<k>` (each a `ListItem`, the
event's `aria-selected`). Its snapshot model is `event`: the account,
the room, `opened_from` (`pinned` or `thread`), `state` (`loading`,
`shown` or `failed`), the rows and the `target` row. `q` closes it, and
the account's actor closes the focused timeline. Since 2026-12-13 (M6
task 10B) the panel draws its rows through a `ListState`, as a timeline
panel does: the rows arrive whole when it opens and as diffs after that,
each carried out by the core's `list_call` (a diff that does not fit
asks for the timeline again), the panel opens scrolled to the event's
row, and older rows are asked for when the core's `PageWatch` says so,
with the first row on screen and the event's place (TL-11 to TL-13). A
preview of a room the account is not in is this panel too, without an
event to open at
([Reading a room before joining](#reading-a-room-before-joining)). Newer
rows than the context brought are not asked for: the core has no rule
for when. A row the key pool decrypted carries the shared-key badge, and
one it hides the trust notice, read from the account's seat as on the
timeline (D46), and the snapshot's rows carry `pool`.

*Built (2026-12-13, M6 task 11B):* the panel's selection moves by key,
as a timeline panel's does (D25), in context `EventPanel && !Input`:

| Keys | Action | Not in text |
|---|---|---|
| `j` / `down`, `k` / `up` | select the next / previous row (`event::SelectNextRow` / `SelectPrevRow`) | yes |
| `ctrl-d` / `ctrl-u`, `pagedown` / `pageup` | half a page down / up, a page down / up (`event::HalfPageDown`, `HalfPageUp`, `PageDown`, `PageUp`; built 2026-12-22) | yes |
| `g g`, `home` | select the oldest loaded row (`event::SelectOldestRow`) | yes |
| `shift-g`, `end` | select the newest loaded row (`event::SelectNewestRow`) | yes |
| `o`, `g h`, `g d`, `g z` | open what the selected message holds, an image, a drawing, another file or its first link (`media::Open`, D301), reveal or mask its spoilers, open or close its `details`, show the code of its [drawings](#drawings) (`timeline::ToggleDrawing`, D932), as in a timeline panel (`timeline::ToggleSpoilers`, `ToggleDetails`; built 2026-12-22, D382; also a click) | yes |
| `g f` | forward the selected message, as in a [timeline](#timelineevent) (D252) | yes |
| `g l` | load the message the selected reply answers, after that failed, as in a [timeline](#timelineevent) (D691) | yes |
| `g shift-k` | look for the selected message's key in the backup, as in a [timeline](#timelineevent) (D773) | yes |
| `g o` | go to the message the selected one answers, as in a [timeline](#timelineevent) (D693) | yes |

Each goes where the core's `move_selection` says (TL-4 to TL-7) over the
rows as the panel draws them: the selection rests where it would on a
timeline panel (KS-35), and on a row a timeline would dispatch to a
module or the fallback, which this panel draws as its one-line stub. It
reveals the row, and steps the panel's `PageWatch` with its place, so a
move among the first rows asks for older ones as a scroll there does
(TL-11). The watch reads the selected row's place, the event's until a
row is selected. The snapshot (protocol 20) gives the panel's `selected`
row beside its `target`.

#### Palette

Context `Palette`, with `mode=commands` for the command palette and
`mode=switcher` for the quick switcher. The query field is
`Palette > Input`.

| Keys | Predicate | Action |
|---|---|---|
| `up` / `down`, `ctrl-p` / `ctrl-n` | `Palette > Input` | previous / next entry |
| `enter` | `Palette > Input` | run the action, or go to the place |
| `shift-enter` | `Palette mode=switcher > Input` | open the room in a tab that is kept (`switcher::OpenTab`) |
| `secondary-enter` / `secondary-shift-enter` | `Palette mode=switcher > Input` | open the room in a new group right of / below the group it would open in (`switcher::OpenRight`, `OpenBelow`) |
| `tab` / `shift-tab` | `Palette ticks > Input`, the list a message is forwarded from | tick or untick the room and go down / up (`forward::Tick`, `TickBack`; D235) |
| `secondary-enter` | `Palette ticked > Input`, the same once a room is ticked | send to the ticked rooms, or review the file for them (`forward::Send`) |
| `alt-c` | `Palette ticked > Input` | untick every room (`forward::Clear`) |
| `tab` | `Palette > Input` | fill the query with the selected entry |
| `alt-enter` | `Palette mode=commands > Input` | edit the selected action's binding in the keymap editor |
| `escape` | `Palette > Input` | close and restore the previous focus |

`HintMode` (below) reads raw key-down events instead of bindings,
because its labels change every time it opens.

#### The kyubi preset

The default (`controls.keyboard.preset = kyubi`,
[D101](architecture.md#decision-records)), built on 2026-12-17, its
chords since 2026-12-20 D119's
([D119](architecture.md#decision-records), which supersedes D101's and
D104's chords for this preset) and those of tabs, spaces and rooms since
2026-12-23 [D860](architecture.md#decision-records)'s. It has the bare
keys of the tables above, which act on what has focus, and neither their
`space` sequences nor the `ctrl-w` sequences: every app-wide action has
one chord or is in the palette, and every chord holds in text too.

The panel modifier, written `P` here, is `alt` on Windows and Linux and
`ctrl-alt` (`ctrl-option`) on macOS, where `alt` alone types characters
and `ctrl` alone edits text. VoiceOver takes `ctrl-option` chords while
it runs. `secondary` is `ctrl`, and `cmd` on macOS.

| Keys | Where | Action |
|---|---|---|
| `P-h` / `-j` / `-k` / `-l` | everywhere, text too | focus the group or dock to the left / below / above / to the right (`tab_group::FocusLeft` …) |
| `P-shift-h` / `-j` / `-k` / `-l` | everywhere, text too | move the panel that way (`tab_group::MovePanel {direction}`): into the group there, or into a new one at that edge when there is none |
| `P-shift-` arrows | everywhere, text too, over the input's own `alt-shift` arrows | move the whole group that way (`tab_group::MoveGroup {direction}`), past the group there (D102) |
| `P-v` / `P-s` | everywhere, text too | split right / down; the new group shows a new-tab panel (D105) |
| `P-n` / `P-r` / `P-b` | everywhere, text too | show or hide the navigator (the left dock), the right dock, the bottom dock (`workspace::ToggleDock {side}`) |
| `P-t` | everywhere, text too | list every tab of the focused group, from the shown one on (`tab_group::ListTabs`, [D962](architecture.md#decision-records)); from the navigator, of the group its rooms open in |
| `P-p` | everywhere, text too | pin the focused tab, or unpin it (`panel::TogglePin`, [D963](architecture.md#decision-records)) |
| `P-m` | everywhere, text too | show or hide the focused timeline's member list (`timeline::ToggleMembers`) |
| `alt-1` … `alt-9`; on macOS `cmd-1` … `cmd-9` | everywhere, text too | bring that tab of the focused group forward (`tab_group::ActivateTab {tab}`, [D860](architecture.md#decision-records)); from the navigator, of the group its rooms open in |
| `alt-shift-1` … `alt-shift-9`; on macOS `ctrl-alt-1` … `ctrl-alt-9` | everywhere, text too | open that room of the shown space as the navigator's preview and focus it, counting the room rows the tree draws and not the subspace rows (`navigator::OpenNthRoom {room}`) |
| `secondary-f` / `secondary-shift-f` / `alt-shift-f` | everywhere, text too | search the messages of the room in focus / of every room of its account / of all accounts (`search::InRoom`, `search::InAccount`, `search::InAllAccounts`; [Search](#search)) |
| `secondary-k` | everywhere, text too | go to a room of any account, a space, an open panel or a view by its name (`switcher::Open`, the [quick switcher](#quick-switcher), D370); until 2026-12-22 `navigator::FindRoom`, which the palette still has |
| `secondary-p`, `secondary-shift-p`, `f1` | everywhere, text too; inside the palette's input `ctrl-p` stays the previous entry | open the palette (`palette::Open`) |
| `secondary-,` | everywhere, text too | open settings |
| `secondary-shift-a` | everywhere, text too | open the account manager (`workspace::OpenAccountManager`) |
| `secondary-shift-k` | everywhere, text too | lock Kyubi (`app::Lock`, [Locking](#locking)) |
| `secondary-shift-m` | everywhere, text too | open the inbox (`notifications::OpenInbox`, D430) |
| `secondary-shift-l` | everywhere, text too | open the log (`workspace::OpenLog`, D813) |
| `secondary-shift-y` | everywhere, text too | open the privacy dashboard (`privacy::OpenDashboard`, D598); in the `standard` preset too |
| `secondary-shift-o` | everywhere, text too | list the layouts (`workspace::OpenLayout`) |
| `secondary-shift-h` | everywhere, text too | show the rooms outside any space, the strip's first tab (`navigator::ShowOutside`) |
| `secondary-shift-d` | everywhere, text too | show the direct messages, the strip's second tab (`navigator::ShowDirect`, D176) |
| `secondary-shift-b` | everywhere, text too | open the tasks (`tasks::Open`, D680) |
| `secondary-n` | everywhere, text too | create or join a room or a space, or start a chat (`navigator::OpenCreateJoin`, D177) |
| `ctrl-1` … `ctrl-8` | everywhere, text too | show the first to eighth space of the strip, the tab of rooms outside spaces not counted (`navigator::ShowNthSpace {space}`) |
| `ctrl-9` | everywhere, text too | show the strip's last space (`navigator::ShowLastSpace`) |
| `alt-shift-pagedown` / `alt-shift-pageup`; on macOS `cmd-alt-shift` with them | everywhere, text too | open the room after / before the one in view, among the room rows the tree draws (`navigator::OpenNextRoom`, `OpenPrevRoom`, D860); it stops at the ends |
| `alt-pagedown` / `alt-pageup`; on macOS `cmd-alt` with them | everywhere, text too | show the next / previous tab of the strip, the pinned ones too (`navigator::NextTab`, `PrevTab`) |
| `secondary-t` | everywhere, text too | open a new-tab panel after the focused group's active tab (`workspace::NewTab`, D104, D112) |
| `secondary-w` | everywhere, text too | close the panel (`tab_group::Close`); refused in a dock, which `P-n`, `P-r` and `P-b` hide (D160) |
| `secondary-=`, `secondary-+` / `secondary--` / `secondary-0` | everywhere, text too | draw everything larger / smaller / at its usual size (`app::ZoomIn`, `ZoomOut`, `ResetZoom`; [Interface zoom](#interface-zoom)) |
| `secondary-j` | everywhere, text too, and in hint mode, which it ends as `escape` does (D1143) | hint mode over every element that can be pressed (`hint::Start`, [D122](architecture.md#decision-records)); a label finished with `shift` opens its target in a split where it can be |
| `ctrl-tab` / `ctrl-shift-tab`, `secondary-pagedown` / `secondary-pageup` | in a group, text too, in every preset | the next / previous tab |
| `ctrl-down` / `ctrl-up`; on macOS `P-down` / `P-up` | a timeline, a thread or an event panel, and their composers, in every preset | the next / previous message; from the composer the newest message, wherever the messages are scrolled to, while a reply or an edit begun there waits (`composer::LeaveDown`, `LeaveUp`, D860, D863) |
| `alt-left` / `alt-right`; on macOS `cmd-[` / `cmd-]` | everywhere, text too, in every preset ([D494](architecture.md#decision-records)); on macOS the `alt` keys too, outside text | back / forward through the panels that had focus (`workspace::JumpBack`, `JumpForward`) |
| `enter` | a selected message | reply |
| `r`, `+` | a selected message | pick a reaction (`timeline::PickReaction`) |
| `l`, `h`, `d` | a selected message | react at once with the first, second and third of the [quick reactions](#quick-reactions), 👍, ❤️ and 👎 unless you set others (`timeline::QuickReact`, D515); a pooled message asks first (D46, D80) |

*Built 2026-12-20* (`keymap.rs`, `kyubi_rows`;
[D119](architecture.md#decision-records)). `secondary-f` and
`secondary-shift-f` search messages since 2026-12-22. `secondary-0` was
kept free for resetting the zoom, which it does since 2026-12-21 (D170).
`ctrl-tab` stays `ctrl` on macOS too, as browsers there have it, since
`cmd-tab` is the system's application switcher. The dialogs' own `alt`
keys (the attachment review's `alt-n`, the account form's `alt-h`, the
removal dialog's `alt-r` and `alt-k`) are bound deeper and win inside
their dialogs. The composer's planned `secondary-shift-a` for send as
collides with the account manager's chord here
([Q395](open-questions.md#for-the-user)).

Never `ctrl` with `alt` on Windows or Linux, where `AltGr` is `ctrl-alt`
(Windows) and such a chord takes a character (`@`, `{`, `ł`) from the
composer on many layouts, and no chord holds punctuation that common
layouts reach only through `AltGr` (`\`, `|`, `[`, `]`, `{`, `}`, `@`).
A test walks the preset's bindings on Windows and Linux for both. Its
one exception is Linux's `alt-@` below.

*The digits* ([Q344](open-questions.md#for-the-user), answered
2026-12-18, and D119): the spaces the navigator's strip shows and the
room rows it lists, as drawn, whichever account the focused panel is of.
A room chord is refused while the browsed tab's rooms are not here, as
just after a switch of account or space, and when no navigator is open;
it does not wait for them. A shifted digit chord is bound as written
and, on Linux, again with the character a US layout types for the
shifted digit (`alt-!` for `alt-shift-1`), because GPUI reports the
shifted character in place of `shift` and the digit there
([gpui.md, Shifted digits](implementation/gpui.md#shifted-digits)). On
Windows GPUI maps the written form through the layout, and a typed form
would reach `AltGr` there; on Linux `AltGr` is a level of its own, so
`alt-@` takes no character. On another layout on Linux neither form
matches, so the rooms have no digits there. On macOS the rooms' chord
has no `shift`.

*In the palette alone* in this preset (D119): the log, features,
verification, focusing a dock by name, moving a panel or a group to a
named dock, auto-hide, resetting the layout, revealing the focused room
in the navigator, invites, a link's target and filter, the pinned list,
pinning and unpinning, reporting, the list of threads as a panel of its
own, the members view, do not disturb, the n-th tab group of the centre
(`workspace::FocusGroup`), and zoom, merging, swapping, rotating, equal
sizes, collapsing and keyboard resizing. The feature modules' own
`space` sequences belong to the Vim keys too since 2026-12-25
([D564](architecture.md#decision-records)): here `v` leads the answers
of a selected poll and `b` opens the browser of the navigator's space.
The plan's other keys wait for the actions they name
([TODO.md](../TODO.md#planned-features-and-exploratory-plans)).

`secondary-shift-t` (reopen the panel closed last,
`workspace::ReopenClosed`) is bound in the `standard` preset too. The
bare keys of this preset include `shift-p` (`panel::KeepOpen`), `y`
(copy the selected message's text, `timeline::CopyText`), `1` to `9` on
a message (add or take back that reaction,
`timeline::ToggleNthReaction`) and `:` for the palette, outside text.
Hint mode is `secondary-j` in every preset, text too (D122).

*`ctrl-c`* copies what is selected and is `escape` where nothing is
([Ctrl+C for Escape](#ctrlc-for-escape), D569).

*The `vim` preset has these chords too* (D560, D563, D566), with these
differences: `l`, `h`, `d` and the digits send no reaction, `shift-r`
replies beside `enter`, `ctrl-o` and `ctrl-i` go through the jump list,
`f` and `shift-f` start hint mode, `space` and `ctrl-w` lead their
sequences, `ctrl-c` is always `escape`, and `secondary-w` closes nothing
on Windows and Linux, where it is `ctrl-w`.

The keys that act on a message at once (`enter`, `r`, `+`, `l`, `h`, `d`
and the digits) rest while the panel asks something or has a dialog
open: its context then holds `confirming`, `send_confirming`,
`link_asking`, `paste_asking` or `dialog_open`.

#### The standard preset

The `standard` preset (`controls.keyboard.preset = standard`, opt-in by
[D50](architecture.md#decision-records)) is what somebody expects who
knows desktop apps and a web browser and has read nothing about Kyubi
([D568](architecture.md#decision-records), 2026-12-26):

- **No printable key does anything by itself**, so a letter pressed in
  the wrong place never deletes, sends or opens. `space` and `enter`
  press the focused button or tick the focused row, as everywhere.
- **No key waits for another.** `ctrl-w` closes the tab and `ctrl-c`
  copies, and neither leads a sequence.
- Both hold for the feature modules' keys too; a test reads every
  binding of every module (`crates/kyubi/src/features.rs`).

##### What browsers and desktop apps have

Every key of the preset was held against what somebody knows from
elsewhere on 2026-12-26 ([D1060](architecture.md#decision-records)): the
lists of [Chrome](https://support.google.com/chrome/answer/157179),
[Firefox](https://support.mozilla.org/en-US/kb/keyboard-shortcuts-perform-firefox-tasks-quickly),
[Slack](https://slack.com/help/articles/201374536) and
[Discord](https://support.discord.com/hc/en-us/articles/225977308). The
rule: a key known from there does the same here, or what comes nearest
to it, or nothing. The keys chosen are **proposed**.

| Keys | Known as | In `standard` |
|---|---|---|
| `secondary-t` / `secondary-w` / `secondary-shift-t` | new tab / close the tab / open the closed tab again | the same, in text too; a draft is kept (`workspace::NewTab`, `tab_group::Close`, `workspace::ReopenClosed`) |
| `ctrl-tab` / `ctrl-shift-tab`, `secondary-pagedown` / `secondary-pageup` | next / previous tab | the same |
| `secondary-1` … `secondary-8` / `secondary-9` | that tab / the last tab | the same (`tab_group::ActivateTab`, `LastTab`); on Windows and Linux `alt` with a digit too, as Firefox has it on Linux |
| `alt-left` / `alt-right`; on macOS `cmd-[` / `cmd-]` | back / forward | the same |
| `f6` / `shift-f6` | the next / previous part of the window | the same (`tab_group::FocusNext`, `FocusPrev`) |
| `f11`; on macOS `ctrl-cmd-f` | full screen | the same, in every preset (`app::ToggleFullScreen`) |
| `secondary-=` / `secondary--` / `secondary-0` | zoom | the same |
| `secondary-f` / `secondary-shift-f` | find here / everywhere | search the messages of the room / of every room of its account |
| `secondary-k` | find a chat | the switcher |
| `alt-up` / `alt-down` | previous / next chat | the same (`navigator::OpenPrevRoom`, `OpenNextRoom`) |
| `secondary-n` | new window, new message | create or join a room, or start a chat |
| `secondary-,` | settings | the same |
| `secondary-c`, `-x`, `-v`, `-z`, `-a` | copy, cut, paste, undo, select all | the same; `secondary-v` outside a field pastes into the composer |
| `secondary-shift-c`, `secondary-shift-v` | copy, paste as plain text | the same (D1330, D1331); `secondary-shift-v` in a text field |
| `secondary-s` | save | save the message's file |
| `secondary-e` / `secondary-u` | emoji / attach a file | the same in the composer, `secondary-u` among the messages too |
| `up` in an empty composer | edit the last message | the same; without one to edit, go to the messages |
| `escape` | close, cancel | the same. It never leaves the composer |
| `f1` | help | the palette, which finds every action |
| `f5` | reload | load again, where a view can |
| `shift-f10`, the menu key | the context menu | the same |

Keys that mean something else than in a browser, each kept because
nothing there is lost or destroyed by the mistake: `secondary-j` (hint
mode; downloads), `secondary-shift-p` (the palette, as in VS Code; a
private window), `secondary-shift-o`, `-e`, `-b`, `-h`, `-l`, `-j`, `-y`
and `-k` below (bookmarks, developer tools). In the lists of layouts and
profiles `ctrl-d` deletes a layout, after a question, or unloads a
profile; each list names its keys.

These have **no key**, since Kyubi has nothing like it: `secondary-d`,
`-g`, `-h`, `-l`, `-o`, `-p`, `-r`, `f3`. The first landing of the
preset still had `ctrl-d` and `ctrl-u` for half pages and `ctrl-n` and
`ctrl-p` in lists; they are in the other presets alone. Without a key,
and in menus, on buttons and in the palette: everything that acts on a
message (reply, react, edit, forward, copy a link, pin, report) but
`delete`, `enter`, `secondary-s` and `secondary-c`; splits, docks and
their sizes, tab groups and links between panels; mutes; the inbox, the
accounts, the log; the answers of a poll. [Hint mode](#hint-mode) and
`shift-f10` reach all of it without a mouse, and a user can bind it in a
keymap file.

The remaining keys are Kyubi's own. The letters of D50's chords are
**proposed**.

| Keys | Action | With Vim keys |
|---|---|---|
| `secondary-shift-h` / `-l` / `-j` | `workspace::FocusDock(side)`: focus the left / right / bottom dock, showing it if hidden | `space d h` / `d l` / `d j` |
| `secondary-shift-e` | open the navigator | `space o r` |
| `secondary-shift-o` | list the layouts, to open or save one | `space w o` |
| `secondary-shift-b` | in the navigator or a space browser: browse the space ([D564](architecture.md#decision-records)) | `space o b` |

The chords work in text too, so they reach the docks from the composer.
`secondary-shift-a` is not used, because the composer binds it to "send
as". `secondary-shift-s`, which D50 meant for saving a layout, is the
profile switcher's; a layout is saved from the list `secondary-shift-o`
opens, with `secondary-s`. Until 2026-12-26 the preset still had the
`ctrl-w` sequences ([Q203](open-questions.md#for-the-user)) and the
feature modules' bare keys (D840), and `secondary` with a digit focused
a tab group.

##### Typing outside a text field

Since no printable key does anything by itself, one that is typed
outside a text field is the beginning of a message
([D1060](architecture.md#decision-records)). It goes into the composer
of the room or thread in view, its first character included, and the
focus goes with it. A paste does the same (`composer::Paste`), with its
[formatting](#pasting-into-the-composer).

- **Which composer.** The focused panel's. From a dock whose panel shows
  no messages, such as the navigator, the room or thread in front where
  a room opened from there goes. From a panel in the centre without
  messages, such as the settings, none.
- **When not.** While a dialog, a menu, the palette or a question has
  the keyboard, in this panel or the one the text would go to. In a room
  the account only reads, the status line says so (D350). A paste as
  another account asks first (D351).
- **`space` and `enter`** press the focused button or tick the focused
  row, and never begin a message.
- Dead keys, `AltGr` and input methods work: the window hears text as a
  field does, not keys, and what an input method has begun goes on in
  the composer.

The core answers it (`kyubi_core::composer::typed_into`,
[SL-14 and SL-15](verification.md#32-the-composers-draft)).

##### The arrow keys and the composer

The composer is the last lines of the messages above it, as with
[Vim keys](#vim-keys) (D566). `up` goes line by line, the wraps of a
long line included, and from the first line to the newest message
(`composer::Up`). `down` on the newest message leads back, to where the
caret was. A key held down stops at the edge. With text selected in the
composer the key is the field's.

`escape` in the composer closes the completion menu or cancels the edit
or the reply, one at a press, and then does nothing
(`composer::Cancel`): it is no way out here. Those are `up`, `f6`,
`ctrl-up` and the mouse.

#### A keymap that changes

A change of `controls.keyboard.preset` counts at once, from the settings
and from an edited file ([D565](architecture.md#decision-records)): the
default keymap and the feature modules' keys are bound again, open menus
and hints show the new keys, and a composer gets its modes or loses them
with its draft as it was. The entries of the
[user's keymap file](#user-keymap-files) stay bound after them. In the
`vim` preset it then starts in Insert.

Whoever had `keymap.modal = "vim"` has
`controls.keyboard.preset = "vim"` since 2026-12-26: at the first start
the old keys `keymap.modal` and `keymap.modal_scope` are taken out of
the settings file, which is otherwise left as it is
([D566](architecture.md#decision-records)).

#### Ctrl+C for Escape

`escape` is far from the home row, and users of Vim press `ctrl-c`
instead. So there ([D569](architecture.md#decision-records)):

| Preset | `ctrl-c` |
|---|---|
| `vim` | is `escape`, in every field, list, dialog and mode. `y` copies. Text that was selected with the mouse outside a field is copied first, and the next press is `escape` |
| `kyubi` | copies the selected text or the selected message, and is `escape` where nothing is selected |
| `standard` | copies |

It is `escape` in full (`app::Escape` presses that key), so it does what
`escape` does wherever the keyboard is, and drops the beginning of a
sequence. Held down it acts once. A list that copies its selected rows
with `secondary-c`, as the log does, still does. On macOS `cmd-c`
copies, and `ctrl-c` is always `escape` in `vim` and `kyubi`. `ctrl-[`
is `escape` with Vim keys too.

#### Context menu

Context `ContextMenu`, in every preset
([Context menus](#context-menus)).

| Keys | Where | Action |
|---|---|---|
| `shift-f10`, `menu` | the workspace, outside text | open the menu of what is selected (`context_menu::Open`) |
| `.` | a selected message, the navigator and a member list, outside text; not in `standard` | the same |
| `up` / `down`, `ctrl-p` / `ctrl-n`, `k` / `j` (not in `standard`) | the menu | previous / next entry |
| `left` / `right`, `h` / `l` (not in `standard`) | a message's menu, on its quick reactions, which `up` from the first entry leads to | the one before / after (`context_menu::SelectLeft`, `SelectRight`) |
| `enter` | the menu | run the entry |
| `escape` | the menu | close it |

#### Quiet dialog

Context `QuietDialog`, in every preset ([Quiet](#quiet)): `up` and
`down`, `shift-tab` and `tab`, `ctrl-p` and `ctrl-n`, and `k` and `j`
(not in `standard`) move between its buttons, `enter` presses the
selected one and `escape` closes it.

### Held keys

A key held down repeats. That moves a selection on, and runs an action
that sends, answers a question or starts a reply only once: its repeats
do nothing until the key is released (built 2026-12-17; opening a link,
and changing a setting in the editor, since 2026-12-23, D710). So
holding `l` reacts once, and holding `enter` starts a reply, from a menu
too, without sending the draft. Since 2026-12-22 (D370) a named key such
as `enter` that ran such an action does nothing at all until it is
released, though its modifiers are let go first: holding
`secondary-enter` in the quick switcher does not send the draft of the
room it goes to. Keystrokes from `kyubi-ctl` have no release and always
count as presses.

## Keyboard tools: which-key, palette, switcher, hints

### Which-key overlay

**Built** (the delay's setting on 2027-01-02), its design **proposed**.
The overlay (`which_key.rs`) subscribes with
`cx.observe_pending_input(window, …)`. When
`Window::pending_input_keystrokes()` returns a non-empty sequence that
is still pending after `controls.keyboard.which_key_delay` (300 ms
unless set, a setting in [configuration.md](configuration.md)), the
overlay appears at the bottom of the focused tab group:

- Its entries come from `Window::possible_bindings_for_input(pending)`,
  grouped by the next keystroke. An entry says what the command palette
  says for its action, and the first sentence of the action's
  documentation (`App::action_documentation()`, built from doc comments)
  only where the palette has no words; a prefix says the group name from
  kyubi's key-group registry (`ctrl-w` → "Window", `space o` → "Open",
  `g` → "Go to"). GPUI bindings carry no description, so the group names
  are kyubi data that the default keymap, feature modules and user
  keymap files can all contribute. While no binding that acts here goes
  on from the keys there is nothing to list, and no overlay.
- When `Window::pending_input()` reports an armed timeout, the overlay
  shows the time remaining and pauses it with
  `set_pending_input_timeout_paused` while visible.
- **The overlay never takes focus.** Pending input belongs to the focus
  it started in, so a focus change would discard the sequence.
- `escape` while a sequence is pending should cancel it without also
  running the focused element's `escape` binding (leaving the composer,
  for instance). Whether GPUI's replay of the unmatched sequence
  dispatches `escape` afterwards is
  [Q43](open-questions.md#settled-by-a-test-or-prototype). If it does,
  the overlay intercepts it with `App::intercept_keystrokes`.
- **Where the decisions are.** `kyubi-ui` makes the GPUI calls and
  converts their results to plain data: the pending keystrokes and the
  bindings `possible_bindings_for_input` returns, as keystroke strings
  and action names. `kyubi-core` decides which entries are shown, how
  they are grouped and labelled, and whether the delay has passed (D15).

All API names above exist in `gpui-pre` 0.3.14 (`src/window.rs`,
`src/app/context.rs`).

### Command palette

**Built 2026-12-21** ([D165](architecture.md#decision-records)). The
palette answers "what can I do from here". It lists, in plain words with
their keys, the commands that do something where focus was when it
opened. It does not list every action: `kyubi-ctl actions` does.

- **Entries.** Each action of `kyubi-ui` that is a command has a row in
  `palette/catalogue.rs`: its title, a group, more words that find it
  ("preferences" finds "Open settings"), and the key-context predicate
  of the panels it works in. It is offered where that predicate matches
  the focused panel, a handler is there (`Window::is_action_available`),
  and the workspace does not know that it would be refused or change
  nothing now (`workspace/commands.rs`, `idle`). A module's entry
  (`PaletteEntry`) is offered by the same rules, from its own `when`.
- **Arguments.** An action that takes arguments has an entry for each
  set worth offering now, by name: each account and space of the
  navigator, each tab of the group, each dock, layout preset and theme
  mode, a reaction of the selected message, the directions a panel can
  move in.
- **What is left out.** Moving a selection, stepping to the next of
  something, and answering a question on screen. Those are keys.
  `workspace::palette_tests` names each action left out, with the
  offered action that does the same or, where there is none, a check
  that every preset binds it where it acts.
- **Order.** With nothing typed, the up to ten commands run from the
  palette last stand first, the latest ahead
  ([D334](architecture.md#decision-records), built 2027-01-02), and the
  others in the table's order: what a newcomer looks for, then what the
  focused panel can do, then the modules' entries, then the layout. With
  a query, the commands each typed word fits (D550): one that starts a
  word of the title before one that starts a hidden word (the finding
  words, the group, the action's name), and either also with a plural
  `s` too many. Of equal commands those whose title begins with what is
  typed stand first, then those run lately, then the table's order. Only
  when nothing fits so, those that have the typed letters scattered over
  them, those with the letters closest together first (D551, KT-23 to
  KT-27).
- **The list** scrolls, twelve entries in view, and the selection wraps
  from the last to the first. An entry draws its title, its group and
  its key. The action's name is its accessible description. A query
  nothing fits says "Nothing here matches". The space around the palette
  grows with the interface zoom (D170) up to a tenth of the window.
- **Running.** Closing the palette restores the previous focus and then
  dispatches the action, so it runs as if its key had been pressed
  there.
- **Accessibility IDs.** An entry's is `kyubi.palette.item.<action>`,
  with `.<j>` appended for the `j`th entry offered of an action that
  takes arguments, counted from 0. No title of an account or space
  enters it.

Not built: unavailable actions greyed with the reason, and editing an
action's binding from its entry.

### Quick switcher

**Built 2026-12-22** ([D370](architecture.md#decision-records), whose
choices are proposed). `secondary-k` (`switcher::Open`) opens the
palette's list over places instead of actions, in every preset and in
text too; with Vim keys there is `space space` outside text as well.
Pressed again it closes. The command palette's key changes it to the
palette, and its own changes the palette to it. The palette's entry "Go
to a room, a space or a view", its first while nothing was run from it,
opens it too, and so does the left half of the field in the window bar,
"Go to a room", whose right half, "Run a command", opens the palette.

- **What it lists.** Every room and every top-level space of each
  account the window shows, the open panels that are not a room's
  timeline, and the views no panel shows. A room joined by two accounts
  has one entry per (account, room) context
  ([D38](architecture.md#decision-records)), and each opens through its
  own account.
- **An entry** shows the avatar, the name, what is unread as the
  navigator draws it, "Direct message", "Space", "Open panel" or "View"
  where it is no ordinary room, and, in a window of several accounts,
  the account's marker. The address is drawn only beside rooms of one
  account that share a name.
- **The order** is the core's
  ([verification.md, 104](verification.md#104-the-quick-switchers-order)).
  With nothing typed: the five places focused last, the latest first, so
  `secondary-k` `enter` goes back to the room left last; then rooms with
  a mention, rooms with something unread and the rest; and last where
  the focus is. The rest are the rooms of all accounts together, the one
  written in last first. With something typed, the places whose name or
  alias fits best come first: it is what is typed, starts with it, has a
  word that does, has it inside, or has its letters close together
  ([D551](architecture.md#decision-records)). The order with nothing
  typed decides between two that fit equally well.
- **`#` and `@`.** A query that starts with `#` lists only rooms that
  are not direct messages, one that starts with `@` only direct
  messages.
- **Going there.** `enter` shows a room as a click in the navigator
  does: where it is open, or else as the navigator's preview
  ([Where an open lands](#where-an-open-lands)), with the keyboard in
  its composer. `shift-enter` opens a tab that is kept,
  `secondary-enter` a new group to the right and `secondary-shift-enter`
  one below; a click takes the same modifiers, and the list says the
  keys under it. A space is shown in the navigator, which takes the
  focus, an open panel is focused, and a view opens. With nothing found
  `enter` does nothing.
- **What leaves the machine.** Nothing while it lists and matches: it
  reads what the accounts hold. Opening a room starts that one account's
  room subscription; no other account acts (D11).
- **Accessibility IDs.** An entry's is `kyubi.switcher.item.` and then
  `room.<n>.<k>` or `space.<n>.<k>`, with `<n>` the account's position
  and `<k>` the room's key, `panel.<p>` or `view.<view>`. Neither an ID
  nor a label holds a Matrix identifier.

Not built: threads that no panel shows, rooms open in another window,
and rooms the user has not joined, which are reached through "Create or
join" in the palette ([TODO.md](../TODO.md)).

### Key badges

Holding `ctrl`, `alt` or `cmd`, alone or together, for
`controls.keyboard.key_badges_delay_ms` (default 500) shows on every
control on screen the rest of its key: with `alt` held, `b` on the
bottom dock's button and `1` to `9` on the tabs
([D861](architecture.md#decision-records)).
`controls.keyboard.key_badges` turns them off.

- **What has a badge.** Every element whose tooltip names a key, since
  `kyubi-ui`'s `badge_tip` with `key_tipped` gives both, and the tabs,
  spaces and rooms that a digit chooses. One of several buttons whose
  key acts on one of them, such as a row's, has the tooltip alone, from
  `key_tip`. The binding is the one a press would run now: it is looked
  up where the focus is, and an element that belongs to a panel or
  dialog without the focus has none.
- **What it says.** What is left to press: `b` for `alt-b`, and for a
  sequence such as `ctrl-w v` both keys, `w v`. A key that needs `shift`
  as well is dim and starts with `⇧`, and shows only where the element
  has no key with the held modifiers alone. On Linux a chord bound to
  the character a US layout types for a shifted digit counts as `shift`
  with that digit
  ([gpui.md, Shifted digits](implementation/gpui.md#shifted-digits)). It
  stands on a button's lower right corner, and over the picture at the
  start of a tab or a room.
- **When.** `shift` alone shows none. A further modifier pressed while
  the delay runs does not start it again, and one pressed or let go
  while badges are on screen changes them at once. A key or a mouse
  button pressed meanwhile, or a scroll, hides them, or keeps them from
  coming, until `ctrl`, `alt` and `cmd` are all let go. They go when the
  window is no longer the active one.
- **They take nothing.** No focus, no key and no click. They are not in
  the accessibility tree, where each control already carries its
  shortcut; the snapshot lists them with hint mode's labels.

### Hint mode

**Built 2026-12-20** ([D122](architecture.md#decision-records), which
moved it from `f` to `secondary-j` and from a list of target kinds to
everything that can be pressed). `secondary-j` (`hint::Start`) labels
every element on screen that can be pressed, vimium-style, so that any
of them is two or three keystrokes away. It is bound in every preset, in
text too, so it starts from the composer; Vim keys have `f` and
`shift-f` outside text as well.

- **Targets.** Every tab group in every shown region, docks included
  (focus it), and every element that carries a role, a label and a press
  action: the space rail's tabs, the navigator's accounts, space tabs,
  rooms, subspace folds and *On screen* rows, tabs and their close
  buttons, the title bar's and the panels' buttons, timeline and thread
  rows, the threads button, reactions, links and spoilers inside a
  message, members, the entries of the account manager, the log, the
  palette, the room picker, the new-tab panel, the space browser, the
  verification panel and the settings editor, and the buttons of every
  dialog. A target's action is what a click on it does. Text fields are
  targets where they are wired: the timeline and thread composers and
  the navigator's and member list's filters (pressing one focuses it).
  `link::SetTarget` and `link::ToggleFilter` (`space l t`, `space l f`
  with Vim keys, else the palette) run the same mode restricted to tab
  groups ([Navigation panels and links](#navigation-panels-and-links)).
  Elements opt in through `kyubi-ui`'s `a11y::Pressable` (`pressable`,
  `pressable_or_split`, `selectable`), which sets the element's
  `accessibility_id` and click handler and records its bounds and press
  during prepaint into a window-scoped registry (`a11y::Pressables`),
  cleared as each frame begins and clipped to what the window shows; a
  link or spoiler records the bounds of its first run of text. A test
  (`a11y.rs`) fails on a click handler outside `Pressable` that it does
  not list. Only what the last frame drew registers, so a virtualized
  list's hidden rows do not. Over the [media viewer](#media-viewer) only
  what it shows itself is labelled (2026-12-23). A group's label stands
  at its middle, a line high, so that the group's extent does not join
  the rows beside it into one row of reading order. The bounds are
  rounded to integer pixels before they leave `kyubi-ui`. The snapshot
  names each target by its `accessibility_id`,
  `kyubi.group.<index.generation>` for a group (automation protocol 31).
  Not yet targets: the other text fields, and what an overlay covers is
  still labelled
  ([TODO.md](../TODO.md#planned-features-and-exploratory-plans), "Hint
  mode in the shell").
- **Labels.** Drawn from `controls.keyboard.hint_alphabet` (default
  `asdfghjklqwertyuiop`, D122). With `n` targets and an alphabet of `k`
  distinct letters, `k` at least 2, every label has length
  `max(1, ceil(log_k n))`, so a single target still gets a one-letter
  label. Labels of equal length are prefix-free, so a label completes
  the moment its last letter is typed. They are assigned in reading
  order by rows ([D79](architecture.md#decision-records), the owner's
  answer to [Q145](open-questions.md#for-the-user) of 2026-12-12):
  targets whose vertical extents overlap read as one row, rows go top to
  bottom, and targets go left to right within a row
  ([verification.md](verification.md#15-keyboard-tools), KT-19, which
  lists its readings; [Q263](open-questions.md#for-the-user)). Until
  2026-12-12 the core took the order as it is defined for tab groups, by
  the top edge of a target's bounds and then by its left edge, and it
  still computes that order until KT-19 is proved. Assignment is a
  `kyubi-core` function over target IDs, integer bounds and the alphabet
  (D15). Its property: every target gets exactly one label, and the
  labels are distinct and of length `max(1, ceil(log_k n))`
  ([verification.md](verification.md#15-keyboard-tools), KT-4).
- **Input.** The overlay takes focus with key context `HintMode` and
  handles raw key-down events. Typing narrows the labels, `backspace`
  removes a letter, and `escape` or a letter that matches nothing
  cancels. So does what started it, `secondary-j` again
  ([D1143](architecture.md#decision-records)), and a press of the mouse,
  which then does what it does without the labels (B569). Another start,
  such as `link::SetTarget`, labels anew. A letter matches without
  regard to case, and a chord with `ctrl`, `alt`, `cmd` or `fn` is no
  letter. Completing a label does what a click on its target does: a
  target inside a panel first focuses that panel, as a press there does,
  and then its click handler runs. A label whose last letter is typed
  with `shift` runs the target's "open in a split" variant where it has
  one (a navigator room opens in a group right of the target, as `v`
  does) and otherwise presses it; `hint::StartSplit` (`shift-f` with Vim
  keys) does so whatever the last letter. The narrowing state (typed
  letters in, the remaining labels or a completed or cancelled result
  out) is part of the same core function. `kyubi-ui` only forwards
  key-down events and runs the result.
- **Focus.** On cancel, focus returns to where it was. On success, it
  goes back there before the target acts, and then wherever the action
  puts it.

## Mouse gestures and their keyboard equivalents

**Proposed.** Every mouse affordance has a keyboard path. The table
below lists the ones that most often lack one. The reverse, what the
mouse must reach by itself, is in
[For newcomers and power users alike](#for-newcomers-and-power-users-alike).

| Mouse gesture | Keyboard equivalent |
|---|---|
| Drag a split divider (built 2026-12-21, D161) | `ctrl-w <`, `>`, `-`, `+`, `=`; the divider is also an accessibility `Splitter` with increment and decrement actions |
| Double-click a split divider for sides of equal size (built 2026-12-23) | `ctrl-w =`, for the focused region |
| Drag a tab, a lone room's header or an *On screen* row to another group or an edge | `alt-shift-h/j/k/l` (`ctrl-alt-shift` on macOS) in the `kyubi` preset; `ctrl-w shift-h/j/k/l`; `ctrl-shift-pageup/pagedown` within a group; `ctrl-w shift-v`/`shift-s` to split it out; `ctrl-w m` to merge |
| Drag a group by the free part of its tab bar | `alt-shift` and an arrow (`ctrl-alt-shift` on macOS) in the `kyubi` preset; `ctrl-w m` to join the group before it; `space m shift-l`/`j`/`c` for a dock |
| Drag a room from the navigator | `shift-enter` for a tab, `v` or `s` for a new group |
| Drag a space along the space rail (built 2026-12-25, D940) | `}` / `{` or `alt-down` / `alt-up` in the navigator, for the space it shows |
| Drag an account along the account rail (built 2026-12-25, D941) | `>` / `<` in the navigator, for the account it browses |
| Click Kyubi's mark in the window bar (D810) | the key of each entry, which the menu shows, or the palette |
| Press the X in a filter field, or *Clear the filter* where nothing matches | `escape` in the field |
| Click the box at a row's or a message's left, or `secondary` and a click on the row (D1010) | `x` in the list |
| `shift` and a click, on the row or its box | `shift-j`/`k` or `shift` and an arrow, a row at a time |
| The box of the bar under a list with ticks, and the button that takes them off | `secondary-a`, `escape` |
| Press the X of a tab, or of a lone room's header | `secondary-w` in the `kyubi` preset; `ctrl-w q` |
| Middle-click a tab, a dock's too; a pinned tab stays, by the key too | the same in the centre; in a dock, *Close* in the panel's menu |
| Double-click a tab, or press "Keep open" in a lone preview's header | `shift-p` |
| "Pin tab" and "Unpin tab" in a tab's menu ([D963](architecture.md#decision-records)) | `P-p` in the `kyubi` preset; `space t p` with Vim keys |
| Press the button that says how many tabs are out of view, or turn the wheel over the tabs ([D962](architecture.md#decision-records)) | `P-t` in the `kyubi` preset; `space t l` with Vim keys; a tab chosen by any key comes into view |
| Drag a tab into a dock or out of one | `space m l`/`j`/`c`; `space m shift-l`/`j`/`c` for the whole group |
| Drag a tab out of the window | `ctrl-w shift-t`, `space m w` |
| Drag a dock's inner edge (built 2026-12-21, D161) | `space d <`/`>`/`-`/`+` from anywhere outside text; `ctrl-w <`/`>` in a side dock, `ctrl-w -`/`+` in the bottom dock |
| Click a dock's show/hide or pin button, or the hide button at the end of its tab bar | `P-n`, `P-r`, `P-b` in the `kyubi` preset; `space d shift-h/l/j`, `space d a h/l/j` |
| Click a panel to focus it | `ctrl-w h/j/k/l`, `ctrl-w w`, `ctrl-w d`, `space d h/l/j`, `workspace::FocusGroup`, hint mode (`secondary-j`) |
| Click a link chip and pick a group | `space l t`, `space l f`, `space l c` |
| Click a collapsed group | focus it (`ctrl-w h/j/k/l`, hint mode, `secondary-j`) to see it in full, or `ctrl-w shift-c` on it to expand it for good |
| Single-click a room (opens a preview and focuses its composer, D200) | `i` in the navigator; `enter` for its messages, `p` to look without entering |
| The title bar's back and forward buttons, or the mouse's own (D205, D494) | `alt-left` and `alt-right`, on macOS `cmd-[` and `cmd-]`; `ctrl-o` and `ctrl-i` too with Vim keys |
| Click a subspace (folds or unfolds it) | `z`, or `h` and `l`, in the navigator |
| Click a timeline's members button | `m` |
| Click the topic in a timeline's header (D950) | `space o d`, or the palette |
| Click the number who ask to join, in a room's header | `space o shift-m` |
| Click a timeline's search or info button | `/` or `secondary-f`; `space o i`, or the palette |
| Click a message a search found | `enter`, `o` or `l` on it |
| Scroll the timeline | `j`/`k`, `ctrl-down`/`ctrl-up`, `ctrl-d`/`ctrl-u`, `pageup`/`pagedown`, `g g`, `shift-g` |
| Scroll anything with `alt` held, `controls.mouse.fast_scroll` times as far (D862) | `ctrl-d`/`ctrl-u`, `pageup`/`pagedown` |
| Scroll with `secondary` held, to zoom the interface (D862) | `secondary-+` and `secondary--` |
| Drag over a message's text to select it, double-click a word, triple-click a line ([Selecting text](#selecting-text)) | `shift-v` opens the text read-only; select with `shift`+arrows, and `y` or `enter` copies |
| Point at a message for its buttons | Select it with `j` and `k`: the selected message shows them, each with its key |
| Drag a scroll bar, or press beside its thumb | The list's own keys: `ctrl-d`/`ctrl-u`, `g g`, `shift-g` |
| Right-click a message, a room, a space's tab, an account, a panel's tab, a member or a dock | `.`, `shift-f10` or the `menu` key for what is selected ([Context menus](#context-menus)) |
| Hover to see a timestamp or read receipts | Shown on the selected event: selection reveals everything hover reveals |
| Hover an emoji in a message to see it large with its name and short codes | `g e` on the selected event, for all its emoji (D514) |
| Hover a time for the day, the second and the offset from UTC, and for when the message came in where that differs | `g n` on the selected event (D702, D709) |
| Hover a reaction to see it large and who sent it | `g +` on the selected event, for all its reactions (D267) |
| Hover a link to a message or a person to see what it names | `g k` on the selected event, for all its links (D713) |
| Hover the avatars of a message's readers for who they are, or press them for the whole list | `g v` on the selected event (D704) |
| Click a link or a mention | `o` on the event, or hint mode (`secondary-j`) |
| Click a browser in the panel at a link, or *Ask again* in the status line | the browser's number, or an arrow key and `enter`; `link::AskAgain` in the palette |
| `secondary` with a click on a link, or "Open link with…" in its menu, to be asked whatever is set | `shift-o` on the event (`shift-enter` in the standard preset) |
| Click a sender's avatar, name or user ID, or a member's avatar, for their [profile](#profile) | `u` on the message or the member; `shift-u` for a split |
| In a profile: click the picture, a room, or a button | `v`; `shift-j` and `shift-k`, then `enter`; the button's key, which its tooltip names |
| Click an image, or *Save* on a file (built 2026-12-22, D300, D301) | `o` (or `enter`, by preset); `s` |
| In the media viewer: click the image, drag it, turn the wheel, click a side or beside the image | `enter`; `shift` and an arrow; `+` and `-`; the arrows; `escape` |
| Click anything else that can be pressed: a button, a tab, a room, a member, a reaction, a field | hint mode (`secondary-j`): its label does what the click does, and with `shift` on the last letter opens it in a split where it can be (D122) |
| Click a reaction | `1` … `9` on the selected event, `+` for the picker |
| Drop a file on the composer | `secondary-u`, or paste an image from the clipboard |
| Double-click a room in the list | `shift-enter` in the navigator or the quick switcher |
| Click an entry of the quick switcher, with `shift`, `secondary` or both | `enter` with the same modifiers |

### Spelling

**Decided** ([D1382 to D1386](architecture.md#decision-records)), built
on 2027-01-02 (`kyubi-ui` `workspace/spelling.rs`, `own_words.rs`).

A misspelled word in a composer has a wave under it, in the colour of
what is wrong. The word being typed has none until the caret leaves its
end. Names that were mentioned, links, code, markup, commands, and what
looks like a name of a program, a file or a number have none
([verification.md §233](verification.md#233-spell-checking)).

- **With the mouse**, a right click on the word opens the composer's
  menu with up to five words first. A click on one replaces the word,
  which `secondary-z` takes back in one step. "Add to your dictionary"
  is below them.
- **With the keys**, `f7` goes from one to the next and `secondary-.`
  opens the same menu, where `enter` takes the first word. The word that
  the menu is of has a background while it is open.
- **"Your dictionary…"** is in the same menu, and in the palette as
  "Open your dictionary". It lists the words you added, one a line, to
  change as any text. A word added in small letters is right at the
  start of a sentence too. The words are the profile's and are saved
  sealed (D1385).
- **Languages** are a setting, down to a room
  ([configuration.md](configuration.md)): with two set, a word is right
  if either has it, and their suggestions take turns. A language without
  a dictionary is named in the menu.
- **Nothing that is written leaves the computer**, and the system's own
  checker is not asked. Words are looked up away from the window's
  thread, so typing never waits; a word is marked a moment after it is
  typed.

### Context menus

**Decided** ([D161](architecture.md#decision-records)), built on
2026-12-21 (`kyubi-ui` `workspace/context_menu.rs`).

A right click opens a menu of what lies under the pointer. `shift-f10`
and the `menu` key open it outside text, and `.` where bare keys act on
a list, for what the focused panel has selected, or for the panel when
it selects nothing. All of them dispatch
`context_menu::Open { on, at }`, which `kyubi-ctl do` can run too: `on`
names the subject by its per-process key and `at` a place in the window.

| Subject | Entries |
|---|---|
| A message | open image and save file, where it holds one; reply, reply in thread, react, who reacted, emoji in this message, who has read it, quote, forward, edit; copy text (or the selected text), select text, copy link, view source, view source redacted; show sender's profile, or show it to the right; "Did this notify?"; what `@room` counts as here, where it used that (D506); send again or give up what was not sent; pin or unpin, report message, report sender; delete |
| A message in a thread panel | the same but for reply in thread (D1436) |
| A room | open, open in a new tab, to the right, below; search messages, room info; notifications, mute or take the mute off, "Does this room notify?"; settings, reset settings; report room; leave |
| A room where people ask to join, if the account may answer | who asks to join, besides |
| An invitation or a request to join | open and its places; room info; accept and decline, or withdraw |
| A subspace | fold or unfold; notifications; settings, reset settings; pin to the space rail, or unpin; leave |
| A space's tab | show its rooms, use the usual order (a space with an order of its own), browse space; notifications; space settings, reset space settings; move up or down, unpin from the space rail; leave space |
| The button for the order of the rooms | the orders the list is not in, use the usual order (D450) |
| An account of the rail | show its rooms, verification and recovery, settings, mute or take the mute off; move left or right, show the accounts at the bottom or the top; manage accounts, move to another profile |
| The profile's chip in the window bar | switch profile, rename profile, new profile, disconnect, delete profile (not for `default`) |
| A panel, by its tab, a room's header or its row under *On screen* | keep open (a preview); for a room, go to the first unread message, search messages, room info; close, close other tabs, close the group; move to a split right or below; zoom; collapse to a strip, or keep expanded, beside other groups; move to the centre, the right or the bottom dock |
| The same in a dock | close; move to the centre or the other dock; hide and auto-hide the dock |
| Any tab, with the entries above | pin or unpin the tab (D963) |
| A dock, by its button in the window bar or the free part of its tab bar; the navigator | show or hide, auto-hide or stop |
| A task, or one of its steps | show or hide the steps, or open the room; pause, go on, try again, cancel, take off the list |
| The status bar | hide or show the keys, the log button, the tasks button, the accounts; keep messages; hide the bar |
| A member | show profile, show it to the right; open direct chat, verify |
| The composer of a room or a thread | on a [misspelled word](#spelling), up to five words to put in its place, add to your dictionary, your dictionary; insert an emoji, attach a file, create a poll (in a room), send to several rooms |
| The log, by a right click on a record or its "More" button (built 2026-12-23) | on a record: copy, copy redacted, show or hide its fields; by the button: follow the newest record or stop; both: select all; show errors only, warnings and errors, info, debug or every level; only the account used last; change what is logged, log as this run started |
| A row of the account manager | what its account has on the rail |
| Kyubi as a whole, by the mark in the window bar (D810; a click opens it too) | search the rooms of the focused account; new tab, reopen closed tab; do not disturb; zoom in, out, reset; layouts, reset the layout; inbox, accounts, settings, log, show the status bar while it is hidden; protect Kyubi with a passphrase, or lock it (D991); quit |

- **It points at its subject**
  ([D705](architecture.md#decision-records)): a tip on the menu's edge
  aims at the middle of it, and the menu stays clear of the pointer. For
  a tab, an account, a space or a button it is at the same place
  wherever the pointer is on it, and by key; for a row or a message it
  stands beside the pointer, at the middle of the row's height, or at
  the pointer's in a high one. It stands right of that, else left, under
  or over it, and for a tab under or over it first, where it fits with
  its tip.
- **An entry is a named action** with its key beside it, which a key or
  the palette also reaches. The menu decides nothing: what the action
  may do is decided where it always is. A feature module's entry
  (threads, pins, reporting, spaces) is listed only where the palette
  would list its action.
- **A message's menu starts with the
  [quick reactions](#quick-reactions)** in one line, where the message
  takes any.
- **Its subject is chosen again** before an entry runs, by its key,
  since a sync may move or remove a row while the menu is open. When it
  is gone, the status line says "Refused" and nothing is done to what
  took its place.
- **Keys in it:** `up` and `down`, `ctrl-p` and `ctrl-n`, and in the
  presets with bare keys `k` and `j` move and wrap; `enter` runs the
  entry; `escape` closes it. The focus goes back to where it was, a
  composer's too. A press elsewhere closes it and then does what it does
  there, and opening the palette closes it. No tooltip is drawn while a
  menu is open.
- **A space's tab and an account** are not selected by any key, so their
  menus open by a right click or by the action. When the navigator has
  no entry selected, the keys open the menu of the space it shows.
- **Settings of one room or space** (built 2026-12-22, D146): "Settings"
  opens the [settings editor](#settingseditor) of it alone, and "Reset
  settings" asks there before everything it sets of its own goes.

### Buttons on pointing, and scroll bars

**Decided** ([D206](architecture.md#decision-records)), built on
2026-12-22.

- **Buttons.** The message under the pointer shows its buttons on the
  line of its sender's name, before its time, as icons, each with its
  name and key in the tooltip. They cover neither its shield nor its
  readers and take the pointer from neither, so that a shield's reason
  opens under it (`g n` says it by key). Nothing is selected by
  pointing. A press on one acts on its message and selects it. The
  selected message keeps its own, with their names and keys drawn.
  *React* opens the [emoji picker](#the-emoji-picker), and the buttons
  stay where they are while it is open (D700). After a key press the
  message pointed at shows none until the pointer moves.
- **Scroll bars.** The timeline, a thread, an event panel, the thread
  list, the member list, the navigator's rooms, its rail and its
  *On screen* list, the log and a record's details, the settings, the
  space browser, the source view, the new-tab view, the account manager
  and the longer dialogs each have a bar down the right edge
  (`kyubi-ui`'s `scroll.rs`). It shows as the system shows its own and
  takes no width, and so has the pinned list. The pickers and the menus
  have none.
- **Back to the newest message.** While a timeline is scrolled away from
  its end, a round button over its lower edge leads back, as `shift-g`
  and `end` do ([D265](architecture.md#decision-records), built on
  2026-12-22). It leaves the keys where they are.
- **How long a list is** is known only once each row was drawn. Until
  then a message is taken to be 44 pixels tall, so the bar spans the
  whole list, and its thumb settles as rows are drawn.

### Selecting several

**Decided** ([D1010](architecture.md#decision-records)), built on
2026-12-26 for the members view and its sidebar, for the messages of a
room and, since 2027-01-02, of a thread (`kyubi-ui` `workspace/tick.rs`)
and for the navigator (`workspace/nav_ticks.rs`). The core decides what
every step ticks
([verification.md §174](verification.md#174-ticks)).

Ticking a row is apart from selecting it: `j`, `k` and a plain click
move the selection and leave the ticks alone.

| With the mouse | With the keys | What it does |
|---|---|---|
| click the box at the row's left, or `secondary` and a click on the row | `x`; `space` without Vim keys; `secondary-shift-x` in `standard` (`members::Mark`, `timeline::Mark`) | tick the row, or take the tick off |
| `shift` and a click, on the row or its box | `shift-j` and `shift-k`, `shift` and an arrow (`MarkNext`, `MarkPrev`) | tick everything from the selected row to there; again, from the same start |
| the box on the bar | `secondary-a` (`MarkAll`) | tick every row shown, or none |
| the X on the bar | `escape` (`ClearMarks`) | take every tick off; the next `escape` does what it always does |
| *Select* in the row's menu | the same | tick the row beside those that are |

- **The box** shows on the row under the pointer, and on every row while
  anything is ticked. The whole side it stands in takes the click, and
  no row moves when it comes. A message has it inside its frame, in a
  side as wide as the one for the encryption
  ([D1430](architecture.md#decision-records)). It stands in the middle
  of its row, a message's too
  ([D1401](architecture.md#decision-records)); where that middle is
  scrolled out of sight, it stays at the nearest place where it is seen
  whole.
- **The bar** stands at the foot of the list while anything is ticked:
  "3 selected, 1 hidden", where a filter hides one, and the acts as
  buttons. The status bar names the key that ticks the selected row. An
  act takes the hidden ones too, and its question lists them.
- **No box** stands on the rows of a list where the account may do
  nothing to anybody, as in most rooms for most members.
- **The menu** of a ticked row is about all of them, says how many an
  act takes ("Ban from room (3)", or "(2 of 3)" where the account may
  not do it to one), and leaves out what is about one alone. A right
  click on another row is about that row alone and leaves the ticks. `.`
  and `shift-f10` take what a key would take.
- **For a screen reader** the box is a check box named after its row
  ("Select Ana", ID `<row>.tick`), a ticked row's label says so, and the
  bar's box is ticked, mixed or empty (`<list>.ticked.all`).

#### Several messages

**Decided** ([D1011](architecture.md#decision-records)), built on
2026-12-26 for a room's timeline (`workspace/message_ticks.rs`,
`several_messages.rs`, `message_tasks.rs`) and on 2027-01-02 for a
thread ([D1438](architecture.md#decision-records)). The bar stands in
the place of the room's or the thread's title bar, so no message moves
when it comes. Each act has the key it has for one message, and takes
the ticked messages it can be done to:

| Act | Keys | With several ticked |
|---|---|---|
| React | `r` | the picker once; the emoji goes to those that lack it, or is taken back where all have it; a [background task](#tasks) |
| Copy text | `y` | one text, each message under its sender and time |
| Copy links | `shift-y` | one a line |
| Save files | `s`, `secondary-s` | one folder is asked for; a background task |
| Forward | `g f` | the texts as one message |
| Pin, unpin | the menu, the palette | one request |
| Report | the menu, the palette | one reason for all; a background task |
| Delete | `shift-d`, `delete` | one question for all, which says how many of whom go; a background task |
| Remove, ban | the menu, the palette | the senders, each once, in one question |

React, copy, save, forward and delete are on the bar and the rest is
under *More* there, which is the menu of the ticked messages. Deleting
takes the way of `/delete` (D468): the question about the ticked
messages is that command's, with its field for a reason, and names the
accounts whose keys decrypted any of them (D46), also one whose keys do
so while the question is open. Each goes with its sender's edits, which
keep its text otherwise (D467), and an own edit that still waits to be
sent is dropped. A message that was not sent is left out, since taking
it back is no request. The snapshot's rows say `ticked`. What is drawn
on a message (its buttons, its reactions, its file's *Save*) is about
that message alone. A click with `shift` on a message whose text is
being selected extends that text instead, unless a message is ticked.

#### Rooms and spaces

In the navigator the same keys are `navigator::Mark`, `MarkNext`,
`MarkPrev`, `MarkAll` and `ClearMarks`.

- **The ticks are of the browsed account.** They stay while another of
  its spaces or a filter is looked at, and the bar counts those neither
  listed nor on the rail as hidden. Browsing another account takes them
  off, and a room the account no longer has loses its tick.
- **A ticked space is the space alone**, never its rooms. Every room in
  it and in its subspaces is ticked by *Select the rooms in this space*
  (`navigator::MarkRoomsUnder` for the selected space,
  `space n shift-x`; `MarkSpaceRooms` for the one shown, `space n x`),
  and a second time takes those ticks off.
- **A space of the rail** is ticked by a click on its tab with
  `secondary`, by *Select* in its menu, or, for the one shown, by
  `shift-x` (`navigator::MarkSpace`). Its tab then has a small box.
- **The acts**, on the bar and in a ticked row's menu: *Leave…*
  (`room::Leave`), *Mark read* (`navigator::ReadMarked`, `space n e`)
  and *Open in tabs* (`navigator::OpenMarked`, `space n o`). The last
  two pass over spaces, which have no messages, and say how many rooms
  they are about when spaces are ticked too. An act on ticked rooms is
  never done to the selected row instead, not even if every ticked room
  has gone since: it is refused.
- **Marking read** asks nothing, since the rooms were chosen one by one,
  and sends a receipt only for those with something unread, muted or not
  ([D1022](architecture.md#decision-records)). It is a background task
  that can be paused, cancelled and tried again. What arrives in a room
  while the task waits stays unread. Where
  `privacy.activity.read_receipts` is `none` for a room, how far it was
  read is kept on this computer and nothing is sent (D522).
- **Leaving** opens the question of `/leave` in the navigator
  ([The composer](#the-composer)), with every ticked room and space and
  what leaving it loses. Nothing is sent to leave a room before the user
  agrees, and closing the question keeps the ticks. It then goes on as a
  background task. A panel has one such question at a time.

In a question about several rooms each has a box, ticked at first.
Taking a tick off leaves the room out: with the mouse by a click on the
row, with the keys by `j` and `k` (`rooms::SelectNext`, `SelectPrev`)
and `x` (`rooms::Mark`). The title counts what is ticked. A room taken
off when a background task is tried again goes from the task, too.

### Thrown to the edge

**Decided** ([D812](architecture.md#decision-records)), built on
2026-12-25. In a window that fills the screen, the screen's edge stops
the pointer, so what stands there can be hit by throwing the pointer at
it, without aiming. Every control beside an edge of the window takes the
outermost pixel for that.

- **The window bar.** The mark, the profile's chip, both halves of the
  field in the middle and the buttons are as high as the bar. The mark
  takes the corner beside it, and the last button the other corner where
  the window's own buttons are not there.
- **The other three sides.** The pointer in a narrow band along the
  left, right or bottom edge acts as it would just inside the band
  (`kyubi-ui`'s `edges.rs`), in every panel: it takes the thumb of a
  scroll bar, points at a button and opens a menu there. A side that
  still resizes the window has no band.
- **Scroll bars** stand at the edge of their panel, not at that of its
  text: a list inside a panel's padding says so with `past_inset`.
- **The media viewer** covers the window bar, so its top edge has a band
  too, and its Close button takes the corner. A text file with no next
  file has its scroll bar at the window's edge.

Nothing looks different for it. A new button in the window bar is a
`bar_button`; a panel needs nothing of its own unless its list is inset.

### Selecting text

**Decided** ([D207](architecture.md#decision-records)), built on
2026-12-22 (`kyubi-ui` `workspace/text_select.rs`,
`workspace/text_dialog.rs`).

- **What can be selected:** the text of messages in a timeline, a thread
  and an event panel. A selection stays in its list and may take in
  several messages. The pinned list's entries, a system line and what a
  fallback or a module draws cannot be selected.
- **What is copied is what is shown.** A masked spoiler is copied as
  "(spoiler)", whichever part of it was selected, and its text shows
  through no selection. Once revealed it is copied as text. The core
  decides which part is which
  ([component 86](verification.md#86-copied-text)).
- **Its formatting goes with it**
  ([D1330](architecture.md#decision-records), built 2027-01-01). Beside
  the plain text the clipboard gets the same text as HTML, and the
  program it is pasted into takes the one it wants. Bold, italic,
  underlined and struck text, code, links, headings, quotes, lists, code
  blocks and tables are kept, and of a part of one block only the
  formatting inside it. Text in which nothing is formatted is copied as
  plain text alone. The HTML says nothing more than the plain text but
  the address of a link that has a label, and not that one where a
  masked spoiler hides any of the link
  ([component 224](verification.md#224-the-shape-of-a-formatted-copy)).
- **What copies it:** `ctrl-c` from anywhere, `y` and the menu's
  *Copy selected text* where it takes in some of the message they act
  on. The right click that opens the menu keeps the selection.
  `ctrl-shift-c` and *Copy as plain text* in the menu
  (`timeline::CopyPlain`) copy the same without formatting. What
  `shift-v` shows, several ticked messages, links, sources and log lines
  are always copied plain.
- **What ends it:** a press elsewhere, or a scroll so far that the
  message at one of its ends is no longer drawn.
- **A drag presses nothing:** one that ends on the link, spoiler or
  summary it began on selects its text and does not press it.
- **By key:** `shift-v` opens the selected message's text under the
  messages, read-only and with its spoilers masked.

### Drag and drop

**Decided** ([D100, D102](architecture.md#decision-records)), built on
2026-12-17 after the mockup
([design/mockups/workspace.html](design/mockups/workspace.html)), which
has no drag of a whole group.

- **What can be dragged:** a room's row in the navigator, a row of
  *On screen*, a tab, and the header of a room that has no tab bar. A
  room alone in its group has none, and its header ends with an X that
  closes it; any other panel but the navigator and the start panel shows
  its tab also alone. The free part of a tab bar, after its tabs, drags
  the group with all of them; some of it is always left. A chip with the
  name follows the pointer, for a group the active tab's name and how
  many more there are.
- **Where it can be dropped:** on a tab group's panel, near an edge for
  a new group on that side (within 26 % of it) or further in to join the
  group, and on a tab bar, before or after the tab under the pointer or
  after the last. While dragging, the area the panel would take is
  washed in the accent colour, or a line shows the place in the tab bar.
  Nothing is shown where a drop is refused or does nothing. A split that
  turns out too small is refused when it is dropped, and the status line
  says so.
- **What it does:** the panel is moved, not copied, then kept, made
  active and focused. A group goes as one: at an edge it is a group
  there with the same tab active, and in another group its tabs join in
  their order. Dropped on itself it stays as it is. A room that is not
  open is opened there. The navigator is neither dragged nor dropped on.
  `escape` or a release elsewhere cancels. When the layout changes
  during a drag, nothing is under the pointer until it moves again.
- **Who decides.** `kyubi-core`'s `drop_zone` picks the zone and
  `Layout::drop_plan` names the edit, from integers and the layout
  ([verification.md §1](verification.md#1-workspace-and-layout-tree)).
  The overlay draws the same plan the drop then runs. A drop dispatches
  `panel::Drop { what, onto, place }`, which `kyubi-ctl do` can run too;
  `tab_group::MovePanel` asks the core's `move_plan`, and
  `tab_group::MoveGroup` its `move_group_plan`.

The rails' own drags are apart from these: what is dragged along a rail
is dropped on that rail alone
([Arranging the rails](#arranging-the-rails)).

Dragging out of the window and dragging a room onto the composer are not
built.

### Smooth scrolling

**Decided** ([D1040, D1041](architecture.md#decision-records)), built on
2026-12-26 (`kyubi-ui` `workspace/wheel.rs`, `workspace/slide.rs`).

- **The wheel.** A line is 100/3 pixels at a zoom of 100 %, so that
  three are 100, as in a browser, in every view
  ([D1310](architecture.md#decision-records), 2027-01-01). It grows with
  the zoom and the rest of what makes text larger, and
  `controls.mouse.wheel_speed` changes it. How many lines a notch is, or
  that it is a screen, is the system's. A notch takes 150 ms, in
  everything that scrolls. The network map and the image viewer count
  notches and get them whole. Notches add up, and turning back answers
  at once. A key, a mouse button and leaving the panel end it. Buttons
  that lie over the messages do not stop it. What a touchpad and a wheel
  of high resolution send is smooth already and passes as it comes.
- **Jumps.** The keys and buttons that lead to a message of a room, a
  thread or an event panel slide there: the last screenful of the way at
  most. A key that repeats does not wait for the slide. Where messages
  on the way were never drawn, their heights are not known and the list
  jumps as before.
- **Off** with `controls.mouse.smooth_scrolling`, and by itself while
  [less motion is asked for](#what-the-system-asks-for).

## Quiet

**Proposed** ([D340 to D342](architecture.md#decision-records)), built
on 2026-12-22 (`kyubi-ui` `workspace/quiet.rs`). What quiet means is in
[accounts-and-crypto.md](accounts-and-crypto.md#timed-mutes-quiet-hours-and-reasons).

| Action | Mouse | With Vim keys |
|---|---|---|
| Choose how much a room or a space notifies (`notifications::Levels`, D500) | "Notifications…" in its menu | `space q n` for the room |
| Say what `@room` counts as in a room or a space (`notifications::SetRoomMentions`, D506) | the checkbox in that dialog, or the menu of a message that used `@room` | `space q e` for the room |
| Mute a room or an account (`notifications::Mute`) | "Mute…" in its menu | `space q m` for the room |
| Take the mute off (`notifications::Unmute`) | the same menu, which then says so | `space q u` for the room |
| Ask about the selected message, or the room where none is selected (`notifications::Why`) | "Did this notify?" in a message's menu | `space q w` |
| Ask about the room (`notifications::Why { "room": true }`) | "Does this room notify?" in a room's menu | `space q r` |

Without Vim keys there is no key for them. The palette lists all of
them, for each account too. The room is the focused panel's, or the one
selected in the navigator.

- **The levels** stand in the same dialog, each with a line that says
  what it does: "Default", "All messages", "Mentions and keywords",
  "Mentions and keywords, no unread dot" and "Mute". The one the room or
  space has is ticked and selected. So is a level that another app set
  for the room, which says so and is not shown as the default (D1444).
  "Default" always names the level that it stands for. Choosing it in a
  room where another app set a level leaves that one behind, in kyubi
  alone, and "As another app set it" then stands under the levels as the
  way back. The text above them says where the level in force comes from
  while the room has none of its own, and the last button opens that
  setting. `notifications::SetLevel` sets a level at once:
  `{ "level": "mentions" }`, `"default"` or `"other_app"` among them,
  and with `"space": true` for the space whose tab the navigator shows.
- **"@room counts as a mention"** is a checkbox under the levels, ticked
  unless the room or what it follows says otherwise. `enter` or a press
  changes it, and the dialog stays open. Without the tick a message to
  everyone is like any other: the level decides, it has no colour of its
  own in the timeline, and no number counts it. One that also names the
  user, or holds a keyword, still counts. `kyubi-ctl do` gives
  `notifications::SetRoomMentions` what it is to be,
  `{ "counts": "mention" }`, `"message"` or `"default"`, which takes the
  room's own value away; without `counts` it changes to the other of the
  two.
- **Muting asks how long** in a small dialog whose buttons are the
  lengths. `kyubi-ctl do` gives it as an argument instead:
  `{ "length": { "minutes": 60 } }`, `"morning"` or `"always"`, with
  `"account": 1` for the first account of the rail.
- **What shows a mute.** The row of a room that is muted, for a while or
  by its level, has a struck-out bell and its label ends in ", muted"
  (other levels set for a room have icons too, D507); an account's label
  and tooltip say it too. A timed mute's goes away when it ends, within
  a minute of it after the machine slept or its clock was set.
- **A message is one of any panel**: the room's timeline, a thread or an
  event panel. An answer that comes when the keys are elsewhere by then
  is said in the status line instead of a dialog.
- **The answer** to "Did this notify?" is one sentence, with a button
  for what decided where kyubi can change it: change the level, take the
  mute off, end "do not disturb", or open the setting, which the
  settings editor then has selected.
- **What is on screen does not notify** (D508, built 2026-12-26): a
  message whose room or thread is open at its newest message in the
  window the user is in, focused or beside it in a split, with nothing
  over the messages. After five minutes without a key, a click or a
  movement of the pointer in the window it notifies again. "Did this
  notify?" says so, and its button opens
  `notifications.messages.when_on_screen`, which notifies all the same.
- **One thing at a time.** The dialog, a context menu and the palette
  close one another, and the focus goes back to the panel that had it.

## Focus rules

**Proposed** unless marked.

- **One focused panel per window** (glossary), in whichever region.
  Inside it, one element has GPUI focus: an entry, an event, the
  composer or a field.
- **Proposed (D11).** Read receipts and typing notices go only from the
  focused panel's account. A typing notice is sent only while that
  panel's composer has focus and a non-empty draft. A read receipt is
  sent only when the focused panel's timeline is at its tail, the window
  is active, and not while the room still looks for its first unread
  message (D520) and nothing lies over the panels: no overlay (below)
  and no menu that has the keys ([Q383](open-questions.md#for-the-user),
  part (b), built 2026-12-23). Moving focus between panels of different
  accounts is therefore a privacy-relevant act, and the focus frame
  makes it visible. Whether a receipt or notice may be sent, and from
  which account, is a `kyubi-core` decision (D15). `kyubi-ui` passes it
  the focus, composer and tail state and sends only what it allows.
- **Panels without one account.** A focused navigator in its
  all-accounts view, notifications view or any panel whose context spans
  accounts sends no receipts and no typing notices. Explicit commands on
  one entry, such as `shift-r` (mark read) in the room list, act through
  one account alone, the entry's account as [Views](#views) picks it for
  a shared entry. D11 restricts automatic sending and fan-out, and a
  deliberate action on one account is neither.
- **Unfocused panels** send nothing automatically, previews among them.
  `p` in the navigator leaves focus there, so peeking at a room sends no
  receipt ([Preview panels](#preview-panels)), and on a room that is
  already open it reveals it without focusing it. A click does focus the
  room (D200). A preview asked for from another panel, as the palette
  can, moves the focus to the navigator, so that it never lands on the
  new one. A preview that has focus, after `enter` or a click in it, is
  a focused panel like any other and sends what one sends (D99).
- **The focused group is always drawn in full.** A panel in a hidden or
  auto-hide dock cannot hold focus while undrawn: focusing it shows the
  dock first. A focused collapsed group is drawn in full until focus
  leaves it. While zoomed, focus is the zoomed group. So the focus frame
  is always on screen, and a timeline "at its tail" is one the user can
  see when a read receipt is sent
  ([Directional focus](#directional-focus), [Zoom](#zoom)).
- **Focus moves only on user action.** Incoming messages, notifications
  and sync never move focus. Opening a room focuses its composer
  (setting `writing.composer.focus_on_open`, proposed default on); with
  the setting off, it focuses the newest event.
- **Closing** a panel moves focus as the `close` edit defines (the most
  recent live group of its region in `mru`, or the most recent group
  when a dock empties).
- **Another tab** has the keys where the one before had them: composer
  to composer, messages to messages, the list of members or threads to
  that list. Where nothing of a conversation had them, or the tab has no
  such list, its composer gets them, and its messages where nobody may
  write. This holds for a click on a tab, the keys that step or go by a
  number, the list of places, and the tab that a close shows. With Vim's
  keys Insert and Replace become Insert and any other mode Normal
  ([D964](architecture.md#decision-records), built 2026-12-26).
- **After a click** on a room in the navigator the keyboard is in that
  room's composer ([D200](architecture.md#decision-records)). After a
  click on a message it is on the timeline's rows, where bare keys act
  on that message.
- **Opening** from a navigation panel moves focus to the opened panel,
  except for a preview opened with `p`. Opening an already-open context
  focuses its panel (D17).
- **Overlays** (palette, switcher, hint mode, dialogs, the media viewer)
  trap GPUI focus while open and restore the previous focus on close.
  `gpui-base` 0.11.0 has a `focus_trap` module to build on. They never
  change the workspace's `focus` field, so an auto-hide dock stays drawn
  while an overlay opened from it is up.
- **Tab order.** `tab` and `shift-tab` walk tab stops in window order:
  `gpui-base`'s `Root` binds them to `Window::focus_next` and
  `focus_prev`. Each panel's root is a GPUI tab-stop group, set with
  `.tab_group()` and not to be confused with kyubi's tab groups, so a
  panel's stops stay together. Inside a text input `tab` belongs to the
  input.

**Focus-visible styling.** GPUI's `.focus_visible(…)` applies a style
only when focus came from the keyboard
([research/gpui.md](research/gpui.md) §4). kyubi draws a thin outline in
the `focus_ring` token on a field that a key gave the focus, and a small
wedge in that colour at the left edge of the row the keys are on in the
navigator and the inbox, while keys are used
([D495](architecture.md#decision-records)). By default the focused tab
group gets a quiet 1 px solid frame (D141) and an active-coloured tab
bar *always*, mouse or not, because which panel has focus decides which
account sends receipts. The ring and the tab bar must reach 3:1 contrast
against adjacent colours (WCAG 2.2 SC 1.4.11,
<https://www.w3.org/TR/WCAG22/#non-text-contrast>); the theme validator
checks this ([Themes and appearance](#themes-and-appearance)). The frame
is quieter on purpose: its colour is mixed 40% into the theme's
`border`, below 3:1 by the owner's choice
([D141](architecture.md#decision-records)).

## Keymap files, feature bindings and conflicts

### User keymap files

**Decided** ([D531](architecture.md#decision-records)). The user keymap
is `<config>/keymap.{jsonc|yaml|toml}`
([architecture.md](architecture.md#on-disk-layout)), in any of the three
formats. `keymap::OpenFile` ("Edit keyboard shortcuts") makes it, with
examples in comments, and opens it in the user's editor.

```toml
#:schema ./schemas/keymap.schema.json

# This is <config>/keymap.toml.
# Ctrl+J on Windows and Linux, Command+J on macOS.
[[bindings]]
keys = "secondary-j"
action = "timeline::SelectNextRow"
when = "Timeline"

# Two keys for one action, on one system only.
[[bindings]]
keys = ["f4", "ctrl-alt-n"]
action = "workspace::ToggleDock"
args = { side = "left" }
when = "Workspace && os=macos"

# Take a key away.
[[bindings]]
keys = "l"
action = false
when = "Timeline"
```

```jsonc
// <config>/keymap.jsonc: the first entry again
{
  "$schema": "./schemas/keymap.schema.json",
  "bindings": [
    { "keys": "secondary-j", "action": "timeline::SelectNextRow", "when": "Timeline" }
  ]
}
```

- **`keys`** is one binding or a list of them, each a keystroke or
  several pressed in turn, separated by spaces (`"g g"`). Modifiers are
  `ctrl`, `alt`, `shift`, `cmd` (`super` and `win` are the same key) and
  `secondary`, which is Command on macOS and Ctrl elsewhere.
- **`action`** is an action's name, as the palette's actions are named
  in the schema, or `false`. `false` takes the keys away where `when`
  holds: it becomes GPUI's `zed::NoAction`, which disables every binding
  of those keys that is not in a deeper context.
- **`args`** are the action's arguments.
- **`when`** says where the entry holds; without it, everywhere, text
  fields included. It is GPUI's predicate language: a
  [key context](#key-contexts) such as `Timeline`, a value such as
  `mode=switcher`, `!`, `&&`, `||`, parentheses, and `A > B` for a B
  somewhere inside an A. `context` is accepted for `when`, as Zed names
  it.
- **The operating system** is `os=linux`, `os=macos` or `os=windows`.
  Its answer is put in when the file is read
  ([verification.md §120](verification.md#120-the-operating-system-in-when)):
  the rest of the condition is what GPUI is given, and an entry that can
  only hold on another system is checked and not bound. `os != macos`
  and `!(os=macos)` work. The system may stand on a side of `>` only
  where some other condition is left there on every system on which the
  side can hold: `(Timeline && os=macos) > Input` is right, while
  `os=macos > Input` and `(Timeline || os=macos) > Input` are errors on
  every system.
- **Which entry wins.** GPUI prefers the binding whose context is
  deepest at the focus, then the later one. The layers are the component
  library's bindings, the preset, the modules' fragments and the user
  file, so the file wins at equal depth. An entry for `Workspace` does
  not win over a preset's key for `Timeline`; give the entry the deeper
  context.
- **Problems.** An entry with an error is left out, and the rest of the
  file applies. Errors are an unknown action, arguments the action does
  not take, keys or a condition that do not parse, an unknown system,
  and a member no entry has. Warnings are keys the operating system
  takes before kyubi sees them
  ([Conflict detection](#conflict-detection)), a bare letter that would
  act while text is typed, an old name of an action, and a key name GPUI
  does not know. The status bar says how many problems a read found and
  names the first; `kyubi config check` lists all.
- **When it is read.** At the start, whenever it is saved
  ([configuration.md](configuration.md#watching-files)), and by
  `keymap::Reload` ("Read the keyboard shortcuts file again"). A file
  that no longer parses leaves the keys of its last good read, and the
  status bar says what is wrong. Of two keymap files neither is used.
- **Loading.** After `gpui_component::init`, the preset and the modules'
  fragments are bound, kyubi keeps a copy of every binding in the
  keymap. Each read of the user file clears the keymap and binds that
  copy, then the file's entries. So the component library's own bindings
  survive, although its `init` functions are private
  ([Q60](open-questions.md#settled-by-a-test-or-prototype)).
- **Profiles.** A profile has no keymap of its own: GPUI holds one
  keymap for all windows, and the user's file serves every profile
  ([Q366](open-questions.md#for-the-user)).
- **Not built:** names for key groups, the keymap editor, and the whole
  conflict checker on the user's file ([TODO.md](../TODO.md)).

### Feature-module bindings

**Proposed;** the trait is defined in
[features-and-mscs.md](features-and-mscs.md). A feature module
contributes a default keymap fragment as data: keystrokes, action name,
JSON arguments and a context string, plus key-group names and any new
key-context identifiers. Fragments go through the same loader as user
files, so they are validated the same way.

Fragments are installed for every compiled-in module, whatever its flag
(built 2026-12-03). Gating by flag, per account and per room happens
through action availability: a view registers a module's action
listeners only when the module's gate passes for that panel's context.
An action with no listener on the dispatch path does not stop
propagation, so GPUI tries the next matching binding or lets the key
through to text input (dispatch loop in `gpui-pre` 0.3.14
`src/window.rs`). A module's bindings may only name actions in its own
namespace.

*Built, 2026-12-13:* a module names key groups with
`FeatureModule::key_groups` (`KeyGroupSpec`: a prefix written as a
binding's keystrokes, and a name) and its new key-context identifiers
with `FeatureModule::key_contexts`. At install `kyubi-ui` spells each
group's prefix for the OS as the which-key overlay spells pending
keystrokes, `secondary-` resolved, and leaves out, with its error, a
group whose prefix does not parse. The overlay's key-group registry is
the core's groups and then the modules', in module-ID order, so where
both name one prefix the core's name is shown, as the core's `which_key`
takes the first group of a prefix (KT-3). Nothing reads the declared key
contexts yet: the keymap loader and the conflict checker's shell, which
would check a fragment's predicate against them, are not built, and a
startup check of the contexts and groups modules declare is a TODO.md
item.

### Conflict detection

**Proposed.** GPUI's predicates are boolean expressions, so overlap
between two predicates is not decidable by inspecting them. kyubi checks
bindings against the context stacks it actually produces instead:

1. Every view and overlay registers the key-context stacks it can
   produce, for example
   `Workspace > TabGroup > Panel view=timeline > Timeline > TimelineEvent own`
   or `… > Composer empty > Input`.
2. For every stack and every keystroke sequence that appears in the
   keymap, the checker calls
   `Keymap::bindings_for_input(sequence, stack)`, which returns the
   winning bindings and whether the sequence is also pending, and
   `Keymap::possible_next_bindings_for_input(sequence, stack)`, which
   returns the longer bindings it starts that dispatch would run for
   their full keystrokes (not one that a `false` or `unbind` entry
   disables at its full length). The pending flag alone does not say
   that the sequence is a prefix: `gpui-pre` 0.3.14 sets it only for a
   longer binding bound after the winning complete one, and clears it
   again for a `false` or `unbind` entry of the same keystrokes bound
   later and enabled in the stack, whatever its depth or action. Where
   the flag is not set for a longer binding that dispatch would run (one
   bound before the winning one, or one whose flag such a later entry
   cleared), GPUI runs the complete binding at once and the longer one
   can never be typed; only the second call lists it (`src/keymap.rs`,
   read 2026-12-19). From `Keymap::bindings()` the checker also lists,
   by place, each binding other than a `false` or `unbind` entry whose
   predicate matches the stack, or which has none, and whose keystrokes
   are the sequence, or start with it and are longer, in the keymap's
   order. These say which binding set the pending flag when the second
   call omits it, and which bindings a `false` or `unbind` entry took
   out of the matches.
3. `kyubi-ui` converts those results, with each binding's source layer,
   into plain data. A `kyubi-core` function classifies them into the
   findings and severities below (D15). Evaluating GPUI's predicates
   stays a library call.

| Finding | Severity in defaults and modules | Severity in the user file |
|---|---|---|
| Two bindings for the same keys in the same stack from the same layer, different actions | error | warning |
| A user binding overriding a default | — | info |
| A sequence that is both complete and a prefix in some stack (arms the 1 s timeout, or, where GPUI does not wait for the longer binding, makes it unreachable) | error | warning |
| A printable first keystroke reachable in a stack containing `Input` | error | warning ("typing … will run …") |
| A sequence of two or more keystrokes, chord prefixes included, reachable in a stack containing `Input` | error | warning ("`ctrl-w` in a text field will wait for the next key, and the letters typed next run …") |
| An unknown action, or arguments that fail the action's schema | error | error (entry skipped) |
| A deprecated action name | error | warning naming the replacement |
| A chord the OS reserves (for example `alt-f4` and `alt-space` on Windows, `cmd-space` and `cmd-tab` on macOS, `ctrl-space` for IME switching) | error | warning |
| An action bound only in stacks where no view handles it (a `false` or `unbind` entry, and a binding one disables wherever it applies, are none; a binding disabled in some stacks: [Q375](open-questions.md#for-the-user)) | warning | warning |

A unit test runs the checker over the defaults plus every feature module
and fails on any error. The keymap editor runs it on every user edit.

The classification is specified since 2026-12-07 as KT-12 to KT-18 of
[verification.md](verification.md#15-keyboard-tools). What it takes two
bindings to be "from the same layer", whether a deeper binding over a
shallower one is a finding, and what the component library's own
bindings count as, are readings made there:
[Q175](open-questions.md#for-the-user). Which chords an operating system
reserves is a table proposed there on 2026-12-12 (KT-20 to KT-22), of
which only the five examples above are this document's:
[Q273](open-questions.md#for-the-user).

## The timeline

### Rendering with ListState

**Proposed.** Each timeline panel owns a GPUI `ListState` and a mirror
of the timeline's items. Verified API, all present in `gpui-pre` 0.3.14
`src/elements/list.rs`:

- `ListState::new(0, ListAlignment::Bottom, overdraw)`: `Bottom` is
  documented as "like a chat log".
- `set_follow_mode(FollowMode::Tail)`: the list scrolls with the tail
  while scrolled to the bottom, and re-engages when the user returns
  there. `pause_following_tail()` freezes the position without leaving
  tail mode.
- `splice(old_range, count)` and
  `splice_focusable(old_range, focus_handles)`, `reset`,
  `remeasure_items(range)`, `set_item_measurement_readiness`,
  `scroll_to_reveal_item`, `logical_scroll_top`, `set_scroll_handler`.

The list's module documentation warns that rows outside the viewport
must not change height unless the list is told through `splice` or
`reset`. kyubi follows that rule strictly.

### What the timeline stream carries

`matrix_sdk_ui::timeline::Timeline::subscribe()` returns the current
items and a stream of `Vec<VectorDiff<Arc<TimelineItem>>>`
(matrix-sdk-ui 0.20.0, `src/timeline/mod.rs`). `TimelineItem::new` is
`pub(crate)` there (`src/timeline/item.rs`), so code outside
matrix-sdk-ui cannot construct one, and a UI test fake could not produce
them. The account actor therefore converts each item into a kyubi-owned
**row**, a `TimelineRow`, and forwards `Vec<VectorDiff<TimelineRow>>`
through the `AccountHandle`
([architecture.md](architecture.md#runtimes-and-threads), glossary).
**Proposed** fields: a stable ID from `TimelineItem::unique_id()`,
sender, timestamp, a content enum, shield state, and access to the raw
JSON for feature renderers (for an encrypted item it is the decrypted
event: [Q48](open-questions.md#settled-by-a-test-or-prototype), answered
2026-12-06). Since 2026-12-21 also the people who have read up to the
event, each with their name, avatar and the receipt's time
([D185](architecture.md#decision-records)). The renderer registry
([features-and-mscs.md](features-and-mscs.md)) matches on `TimelineRow`
content.

### Applying VectorDiffs

A GPUI-side `cx.spawn` loop drains the stream, applies each batch to the
mirror and the `ListState` together, and calls `cx.notify()` once per
batch ([architecture.md](architecture.md#runtimes-and-threads)). The
`VectorDiff` variants are those of `eyeball-im` 0.9.1, the version
matrix-sdk 0.20.0 uses:

| `VectorDiff` | `ListState` call (`len` = item count before the diff) |
|---|---|
| `Append { values }` | `splice(len..len, values.len())` |
| `PushBack { value }` | `splice(len..len, 1)` |
| `PushFront { value }` | `splice(0..0, 1)` |
| `Insert { index, value }` | `splice(index..index, 1)` |
| `Set { index, value }` | `splice_focusable(index..index + 1, [handle])`, keeping the row's focus handle |
| `Remove { index }` | `splice(index..index + 1, 0)` |
| `PopBack` / `PopFront` | `splice(len - 1..len, 0)` / `splice(0..1, 0)` |
| `Truncate { length }` | `splice(length..len, 0)` |
| `Clear` | `reset(0)` |
| `Reset { values }` | `reset(values.len())`, then re-select by stable ID |

Rows that hold a focus handle are always spliced with
`splice_focusable`, passing the existing handle, so a `Set` (an edit, a
late decryption, a reaction) does not drop focus. Selection is stored as
the row's stable ID, not its index, and is re-resolved after every
batch. The mapping in the table, selection moves and the re-resolution
are `kyubi-core` functions over row IDs and kinds (D15). `kyubi-ui`
makes the `ListState` calls they return.

**Back-pagination.** The `ListState` scroll handler runs inside the
list's `RefCell` borrow (`gpui-pre` 0.3.14 `src/elements/list.rs`,
`StateInner::scroll`), so calling `logical_scroll_top()` or any other
`ListState` method there panics. The handler reads nothing from the
list. The panel steps after each layout of its list that changed what it
draws, and takes the first row on screen from the rows that layout drew
in its view. Requests that one frame's steps ask of several accounts go
out one after another, with the core's fan-out gaps (D11).
`logical_scroll_top()` is not used for it: at the end of a list aligned
to the bottom it answers the list's length, no row on screen. When fewer
than 10 rows the selection may rest on stand before the first row on
screen or before the selected row, the panel sends one paginate command
to its account actor (`paginate_backwards(20)` on the SDK side), with at
most one request in flight. Rows nothing draws, and other rows the
selection skips, are not counted (amended 2026-12-19 after the audit's
C-1 and C-2, which had "within 10 items of the oldest loaded item" stop
on them). The trigger (the rows, the first row on screen, the selected
row and the in-flight flag in, paginate or not out) is a `kyubi-core`
decision.

A thread panel does the same for its thread (built 2026-12-25, B616): it
opens with the thread's 30 newest messages and asks for 20 more each
time, until the thread's first message is there
(`workspace/thread_paging.rs`, `ThreadCommand::Page`). A request for a
thread takes its account's turn in the same queue as a room's, and is
one request to the server, or two where the replies held came by sync
and the server's newest page adds nothing to them. A thread's start is
taken from its first message being loaded, not from the SDK's word,
which calls such a thread complete (matrix-sdk 0.20.1).

*Specified and verified, 2026-12-07:* the mapping, the selection's moves
and its place after a batch, and the trigger are
[verification.md, Timeline list](verification.md#36-timeline-list) (TL-1
to TL-14, `kyubi-core::timeline_list`; the half page and the page of the
key table are specified since 2026-12-12 as TL-15 to TL-17, not yet
proved and with no action yet, and their readings are
[Q272](open-questions.md#for-the-user); the owner's answers of
2026-12-12 on `j` and `k` from no selection and on a loaded page (D82)
are TL-18 and TL-19, specified that day, not yet proved, and not yet
what the panel does); the panel calls them since 2026-12-07
(`kyubi-ui`'s `workspace/timeline_list.rs`, through `Command::Paginate`,
which loads 20 events back and answers how it went). That section lists
where it reads this one: a diff that names a place the list does not
hold is refused and applied to neither the mirror nor the list; a row
that is gone gives the selection to the nearest row left, the one after
it first; the trigger also reads the selected row's place, and the core
keeps the in-flight flag and whether the timeline's start is reached.
Two readings are the owner's to confirm
([Q157](open-questions.md#for-the-user),
[Q158](open-questions.md#for-the-user)).

### Late media and remeasuring

Media arrives after the row is first laid out. Images are fetched
through the account actor (authenticated media, over Tor when the
account uses it), decrypted, decoded on GPUI's background executor, and
handed to `img()` as an in-memory `ImageSource`. A URL is never passed
to `img()` ([research/gpui.md](research/gpui.md) §6;
[privacy-and-security.md](privacy-and-security.md)). Whether the decoded
image is freed when its panel closes is
[Q59](open-questions.md#settled-by-a-test-or-prototype).

- When the event's `info` carries `w` and `h`, the row reserves the
  scaled box at once, so its height never changes and no remeasure is
  needed.
- When it does not, `set_item_measurement_readiness` reports the row as
  not ready while its media is pending, so its measured height stays
  provisional. When the image decodes, the panel calls
  `remeasure_items(ix..ix + 1)` and requests a frame.
  ([Image previews](#image-previews) remeasure the row, and do not use
  the readiness.)
- While the user has a selection above the tail,
  `pause_following_tail()` keeps their place when rows below grow.

### Image previews

*Built (2026-12-22, [D190](architecture.md#decision-records)).* An image
message (`m.image`) shows its image in the timeline, a thread panel and
an event panel. Only its preview is fetched here; a click on it opens
the [media viewer](#media-viewer), which fetches the image itself.

- **Which file.** The core's `preview_fetch`
  ([verification.md §82](verification.md#82-image-previews)) names the
  one file a preview is made from: the homeserver's thumbnail for an
  image that is not encrypted, else the sender's encrypted thumbnail,
  else the encrypted image. An encrypted file declared over 8 MiB waits
  for a click, and one over 64 MiB is not fetched, unless the settings
  of the room give other sizes
  ([D1202](architecture.md#decision-records)); an image known to have 8
  MiB or fewer is fetched in place of a thumbnail that has more. The
  core's `media_loads` then says whether that file may load, as for an
  avatar. The account's own image that is still being sent is read from
  the store the SDK put it in. An image whose event declares an SVG is
  always fetched itself, up to 1 MiB or what the settings say, and one
  over that is not, clicked or not
  ([D931](architecture.md#decision-records)). It may be packed, as
  `.svgz` is ([D1203](architecture.md#decision-records)).
- **Where it comes from.** As [avatars](#avatars) do: drawing the row
  asks the actor of the panel's account once, naming the image by an
  interned key and the room it is shown in; a request nobody clicked for
  waits up to a second; at most four run at a time for an account; and
  the rules are read again just before one goes out. Where the panels of
  two accounts show one room, both fetch its images; that only the
  focused panel's account does so by itself is decided and not built
  ([Q481](open-questions.md#for-the-user)). The actor decodes the image
  (jpeg, png, gif or webp, the still picture alone, or an SVG, which is
  drawn as [Drawings](#drawings) says) in the decoding process, shrinks
  a picture to at most 640 pixels a side and hands the window its
  pixels. No bytes from a server or a sender reach GPUI. A file is kept
  in the account's media cache once it proved to be an image, a
  decrypted one under a hash of its keys, so no other message is drawn
  from it.
- **Its size.** It is drawn at the size the event declares, shrunk to
  fit 320 by 320 design pixels and the panel's width, and never
  enlarged; an SVG gets the place of a [drawing](#drawings). A row whose
  event declares no size is measured again when the image comes. It is
  resized to the device pixels it covers off the main thread
  ([D143](architecture.md#decision-records)); while a new size is made,
  the one made last is drawn.
- **While it is not shown** a tile stands in its place and says why:
  "Loading image", "Show image" with its declared size where it waits
  for the user, "Image could not be loaded. Try again", "Image too large
  to preview", or "Kyubi was updated. Start it again to see this image"
  after an update that changed the program that decodes
  ([D1130](architecture.md#decision-records)), which the status bar says
  too. The file's name stands under a tile and goes once the image is
  there; a caption stays under both.
- **Loading one by hand.** `timeline::ShowImage` (`g i`, or a click on
  the tile) loads the image of the selected message, or of the row it
  names, whatever the media settings say. In thread and event panels,
  whose rows take no click yet, the tile only says why.
- **What it keeps.** A window keeps up to 128 MiB of decoded previews
  and drops those drawn longest ago first; a removed account's go with
  it. What did not come is asked for again when a setting changes or the
  account syncs again, as an avatar is.
- **Without pixels.** The image has the role `Image` and the tile that
  takes a click the role `Button`, with the accessibility ID
  `kyubi.panel.<view>.<p>.row.<k>.image`; the snapshot's row says
  `rich.image` (`loading`, `shown`, `held`, `failed`, `too_large` or
  `updated`, automation protocols 37 and 83). None names the file or its
  URI. The log has `account.preview` with the outcome alone.

Not drawn as previews: videos, images inside a formatted body that are
no custom emoji, and the images of messages that only the key pool could
decrypt. A spoiler mark on an image is not read
([Q350](open-questions.md#for-the-user)).

### Animated pictures

*Built (2026-12-26, [D750 to D752](architecture.md#decision-records)).*
An animated GIF, WebP or APNG plays in its place: as the image of a
message, as a sticker, as a custom emoji in a text, on a reaction or in
a picker, in the attachment review and in the
[media viewer](#media-viewer). Avatars and a person's picture stand
still, but in the viewer.

- **When it plays.** `messages.media.animated_images` says so, for a
  room or wider: `hover` (the default) plays what the pointer is on and
  the selected message while its list has the keys, `always` what is on
  the screen, `never` nothing. Custom emoji in a text play while the
  pointer is anywhere on that text. The viewer plays whatever the
  setting is.
- **Playing and pausing by hand.** A picture that stands still and is
  known to move has a badge, *GIF*, in its corner. A click on it, or
  `g shift-p` for the selected message, plays the picture; the message's
  menu and the palette hold the same. `g shift-p` again pauses it. One
  that would play on without the pointer shows a pause button while the
  pointer is on it. In the viewer it is `p` or `alt-p` and a button in
  the head, in the attachment review the badge and `alt-p`. What was
  pressed counts until the picture leaves the screen.
- **What stops it.** The pointer leaving it brings the still picture
  back. In a window that is not active, or under the viewer, it holds
  its frame. Off the screen it is closed. A file that names how often it
  plays ends at its last frame, with the badge again.
- **Less motion.** Where the system asks for less motion nothing plays
  until it is pressed, in the viewer either.
- **What it costs.** The file is fetched whole, once the pointer or the
  selection has rested for 150 milliseconds, and what
  `privacy.media.autoload` holds back or is over 8 MiB waits for a
  press. A window plays at most 64 animations of 256 MiB together, and
  none of more pixels than 3840 by 2160; what is over a limit stands
  still, and a press says why. A frame is decoded only once the one
  before it was painted.
- **Without pixels.** The label says "Animated image" or "Animated
  sticker". The buttons are `kyubi.panel.<view>.<p>.row.<k>.image.play`
  and `.pause`, and `kyubi.media_viewer.play_pause`. The snapshot says
  `rich.motion` for the row and `motion` for the viewer: `plays`,
  `holds`, `ended` or `still` (automation protocol 84). The log has
  `account.animation` with the outcome alone.

### Drawings

*Built (2026-12-26, [D932 and D933](architecture.md#decision-records);
`kyubi-ui` `workspace/drawings.rs`).* A code block tagged `svg` in a
formatted message is shown as the drawing it is, in a timeline, a thread
panel and an event panel. What a bot has to send is in
[for-bot-authors.md](for-bot-authors.md).

- **What stands there** is the core's answer
  ([verification.md §161](verification.md#161-received-drawings)): a
  quiet tile with "Drawing", then the drawing with *Show code* under it.
  Where the room's media waits for a click the code stands with
  *Show drawing*, and where nothing could be drawn with "Could not be
  drawn. Try again". A ninth block and one that is no SVG are ordinary
  code.
- **Its code** is a click on *Show code* or `g z`
  (`timeline::ToggleDrawing`) away, for all drawings of the selected
  message; the palette and `kyubi-ctl do` can name one. Each panel keeps
  which it shows as code.
- **Its size.** At most 600 by 400 design pixels, never wider than the
  message and never larger than the file says it is. One more than half
  as tall again as would fit shows its upper part at two thirds of its
  size, over the words "Goes on. Open to see it all".
- **In the viewer.** A click, or `o` for the message's first, opens it
  in the [media viewer](#media-viewer), which steps through a message's
  drawings as through images. There is no file to save.
- **The theme.** Colours the file takes from the reader's theme follow
  it, and a change of theme draws it again, with the old one standing
  until then. Any other drawing stands on white in a dark theme.
- **Missing text** is said beside it, "Some text may be missing", where
  the file has HTML in it.
- **The SVG of an image message** has the same place, ground, edge and
  words, and no code to show.
- **An SVG that was sent as a file**
  ([D1376](architecture.md#decision-records), built 2027-01-02) keeps
  its [card](#files-in-messages), and is drawn under it by the same
  rules. Under the drawing stands "Show text", and under the text "Show
  drawing"; `g z` does either. One that waits for a click or failed
  shows its text and offers the drawing. One over the room's limit for
  an SVG (`messages.media_limits.svg_mb`, 1 MB by default) says "Too
  large to be drawn". A file is taken for an SVG by the type its event
  declares or by a name that ends in `.svg`.
- **As text** a drawing is the word "Drawing": in a notification, the
  navigator, the inbox, a list of pins, a reply's quote and a masked
  message. Copying gives the code.
- **Without pixels.** The drawing is a `Button` with the accessibility
  ID `kyubi.panel.<view>.<p>.row.<k>.drawing.<n>`, and the words under
  it are one with `.code` after that. The snapshot's row says for each
  in `rich.drawings` whether it is `loading`, `shown`, `code`, `held`,
  `failed` or `masked` (automation protocol 84). None holds a word of
  the file. That of a file has `file` for `<n>`; its row says in
  `rich.image` how the drawing is, and has a `rich.text` only while its
  text stands.

### Custom emoji and stickers

*Built (2026-12-23, [D510](architecture.md#decision-records)).* A custom
emoji in a message, a custom reaction and a sticker are drawn as
pictures. Each is an [image preview](#image-previews): the same rules
say whether it may load, and it is fetched, kept and dropped the same
way.

- **A custom emoji** in a message stands in its line, as high as the
  text and in a square place, so that nothing moves when it comes. The
  place is one character of a face that draws nothing (Kyubi Blank,
  [Bundled fonts](dependencies.md#bundled-fonts)), and the picture is
  painted over it. While its picture may not load, or did not, its name
  stands there instead, `:like_this:`. `timeline::ShowImage` (`g i`) is
  for images and stickers, and does not load it.
- **In a composer** one is a unit, as a [mention](#the-composer) is: the
  caret passes it in one step and `backspace` takes it whole. The `:`
  menu offers the packs' emoji with the name of their pack, and a short
  code that is closed by its second colon becomes the emoji, Unicode's
  first. An edit of a message brings its custom emoji back as units.
- **A reaction** shows the picture and the count. Its label, its card
  and the snapshot call it by the name the account's packs give the
  picture, or "custom emoji". Pressing it adds the same reaction,
  whether or not the account has the pack.
- **A sticker** is at most 160 design pixels a side and has a tile while
  it is not shown, as an image does: "Show sticker", "Loading sticker".
  A click opens it in the [media viewer](#media-viewer).
- **As text** a custom emoji is `:name:`: in what is copied or quoted,
  in the message list and for a screen reader. A sticker is its
  description.

No label, snapshot or log line holds the address of a picture. Not
built: a message of emoji alone drawn larger, and making or editing a
pack (`TODO.md`).

### Files in messages

*Built (2026-12-22, [D300](architecture.md#decision-records)).* An
image, a video, a sound or another file can be saved from a message in a
timeline, a thread panel and an event panel.

- **What a message shows.** A message with a file other than an image
  shows a card: a symbol, the file's name, its declared size and *Save*.
  The card of a text file has its first ten lines under that,
  highlighted, and how many follow
  ([D570](architecture.md#decision-records)). They load as an image's
  preview does, by `privacy.media.autoload`, where the event names a
  size of at most 256 KiB. A click on the card, `o` and *Open file* in
  the menu open it in the [media viewer](#media-viewer). A video shows
  the picture its sender sent along, with a sign to play it, its length,
  its name and its size; without one it has a card. Both open it in the
  viewer. [A sound plays where it is](#sounds-in-messages). An image
  shows its preview, with *Save* among the message's buttons and in its
  menu. The size is the sender's word and decides nothing. The name, or
  the declared type, only says which card a plain file gets: `lake.mkv`
  that was sent as a file is offered as a video.
- **Saving.** `media::Save` (`s`, `secondary-s`, the button, *Save file*
  in the menu and in the palette, and the same in the media viewer). The
  account's actor fetches the file whole and decrypts it. Then the
  system's save dialog opens with the name `saved_name` allows
  ([Saved files](privacy-and-security.md#saved-files)), in the folder
  last saved to, or the downloads folder at first. Then it is written to
  a new file beside the chosen one, which takes the name last.
- **Meanwhile** the button says "Fetching", and the same key or button
  gives the file up. Nothing gives it up once the dialog is open, but
  the dialog. Several files may be fetched at once.
- **What is replaced.** A file that was there when the dialog answered,
  which the dialog asked about, and no other. A window saves at most
  eight files at once. Quitting removes what is half written.
- **At the end** the status line says that the file was saved, or why it
  was not. It adds that the file is not marked as coming from the
  internet only where the disk could have held that mark
  ([D304](architecture.md#decision-records)). It names neither the file
  nor the folder.
- **For scripts** the action takes a `path`, which skips the dialog and
  never replaces a file that is there. A log or a snapshot never holds
  the path. The snapshot's row says `rich.file` (`here`, `fetching`,
  `asking` or `writing`, automation protocol 40). The log has
  `account.file` with the outcome alone.

#### Sounds in messages

*Built 2026-12-26 ([D851](architecture.md#decision-records); `kyubi-ui`
`workspace/sounds.rs`).* A sound or a voice message has a card with a
button to play, a bar and the time. The button, `o`, and `enter` in the
`standard` preset play it, pause it and go on (`media::Open`). A press
on the bar jumps, and `shift-left` and `shift-right` go 5 seconds back
and on (`media::JumpInSound`), from any message. One sound plays at a
time in a window. It ends when its panel shows another room or closes,
and pauses when a video is opened or the window shows another profile.
It is played by the process, and under the rules, that
[a video](#videos-in-the-viewer) is, and fetched only when it is played.

Where the rest of it doesn't arrive, it plays what is here, the card
says how much that is, and playing it again fetches it anew and goes on
from there.

The snapshot's `rich.file` says `playing`, `paused`, `waiting`, `done`
or `cut_short` of it in place of `here`.

Not built: opening a saved file with another program, a list of
transfers with their progress, and saving the file of a message that
only the key pool could decrypt.

### Metadata of files

*Built (2026-12-23, [D580 to D582](architecture.md#decision-records))*
(`kyubi-ui` `workspace/file_facts.rs`).

- **Asking for it.** `media::ShowDetails` (`g m`, *Metadata* in the menu
  and in the palette, and `m` or the button in the media viewer) opens a
  box under the message, and closes it again. It has a line for each
  kind of thing the file holds: a location, a date and time, a serial
  number or other unique ID, the name of a person, the software or
  computer, a small copy of the picture, other hidden data, the camera
  or phone, the lens, the exposure. The messages scroll until the box is
  in view.
- **What the lines say.** In a file of the account's own, everything. In
  somebody else's, the camera, the lens and the exposure, with a note
  that these can tell which phone or camera was used and link pictures
  of one person; every other kind is named and "not shown".
- **What is not here.** The timeline mostly has a small copy of a
  picture, which holds no metadata. The box then says so and offers to
  open the picture or to save the file (the viewer does not draw every
  type), and is filled in once the file is here. It also says where
  kyubi does not read a type, and where a file may hold more than was
  read.
- **The user's own files.** Where one holds anything, a line under the
  message says so without being asked, with *Show details*,
  *Delete message* and *Hide* (`media::HideWarning`, `g shift-m`), which
  hides it until kyubi quits. `privacy.media.check_own` says which files
  are looked at. `media::ShowExposed` (`space n f`) goes to the newest
  such message, of any account in the window or of the one it names. One
  that no timeline has loaded opens with its context.
- **The user's older photos** (D584). `media::CheckOlderPhotos`
  (`space n p`) checks one account's own pictures in the messages kyubi
  has: those that are here at once, the others by downloading them, one
  every two to ten seconds, which the status line says the homeserver
  sees. `media::StopCheckingPhotos` (`space n shift-p`) starts no
  further download. The status line says when a check has ended, how
  many files give something away, and how many pictures were not
  downloaded and so not checked; it never says that the rest are clean.
  [The privacy dashboard](#the-privacy-dashboard) has both as buttons,
  with how many pictures a check would download and how many are left. A
  download that failed is tried again by the next check alone.
- **Telling the sender.** *Tell the sender* (`media::TellSender`, `g w`)
  is there while the details of somebody else's file are open. It opens
  the direct chat and puts a draft behind what stood there: when the
  file was posted and the kinds, no value and not the file's name.
  Nothing is sent until the user sends it. Without a direct chat the box
  asks first; the same key or button again starts one.
- **For moderators.** Where `privacy.media.mark_exposed` is on and the
  account may delete other people's messages, a message whose file holds
  more than camera, lens and exposure has an eye among the notes in its
  head, which names the kinds.
- **Without pixels.** The box is a `Group`,
  `kyubi.panel.<view>.<p>.row.<k>.metadata`, the warning `.exposed`, the
  note `.exposes`. The box's label reads out what it shows, values
  included; the status line and the snapshot name kinds alone. The
  snapshot's row says `rich.metadata` (automation protocol 62). The log
  has `account.file_looked_at` and `account.own_picture_fetched` with
  the outcome alone, and `account.older_pictures_checked` with how many
  were left.

Not built: audio, documents and archives, and what XMP and IPTC blocks
say.

### Forwarding a message

*Built (2026-12-22, [D252](architecture.md#decision-records))*
(`kyubi-ui` `workspace/forward.rs`).

- **Choosing a room.** "Forward" in a message's menu, `g f` or the
  palette opens the [quick switcher](#quick-switcher)'s list with the
  joined rooms of every account in the window and nothing else. It takes
  the same keys, clicks and modifiers, so `shift-enter` or a split opens
  the room beside the one the message is in. `escape` forgets the
  message.
- **What happens then.** The room opens and has the focus. A text stands
  in its composer, behind what was there; a file is fetched ("Fetching
  the file to forward") and opens in the attachment review with its
  caption. Nothing is sent until the user sends it.
- **Several rooms** ([D235](architecture.md#decision-records), built
  2026-12-23). Every room of the list has a tick box. A press on it or
  `tab` ticks the room, and from then on a press on a row or `enter`
  ticks too, so neither sends by surprise. Under the list stand the
  message, the number of rooms with the accounts they go through,
  "Untick all" and "Send to 3 rooms" (`secondary-enter`). A text is then
  sent as [a message to several rooms](#sending-to-several-rooms) is,
  with its question, its count in the status bar and "Try again", and
  the window stays where it is; going back from the question opens the
  list with its ticks. For a file the button says "Review for 3 rooms…":
  the review opens in the first of them, names all, and sends to all. A
  room that cannot receive the message says why. Where the broadcast
  module is off there are no tick boxes.
- **An encrypted file as it is**
  ([D1372](architecture.md#decision-records), built 2027-01-02). With
  `privacy.attachments.forward_without_copying` on for both rooms, a
  file the same account forwards into an encrypted room isn't fetched:
  the review opens at once, without a picture, and says "Ready to send:
  not downloaded, and not checked for metadata". *Make a new copy*
  (`alt-m`, `attachment_review::MakeCopy`, `.copy`) fetches it, keeps
  the caption and the rooms, and goes on as for any other file. For
  several rooms this takes the setting, the encryption and the account
  to be right for all of them; otherwise each gets a new copy.
- **For a room that was not open yet** a text first waits for the room's
  settings, since they say whether its composer reads Markdown. The
  status line says so. A second text takes the place of one that waits,
  and a second file that of one being fetched.
- **Refusals** are said in the status line: the message shows nothing
  that can be forwarded, another account read it, it is gone, it hides
  words that the other room would see, or something in the other room is
  in its way: for a text an open edit, a message on its way or a draft
  that would undo the hiding, for a file another review. A room that was
  closed or replaced while a file was fetched gets nothing.
- **For scripts** `timeline::Forward` acts on the selected message and
  opens the list; `kyubi-ctl keys` and `type` choose in it. While it is
  open the snapshot's `broadcast` counts the ticked rooms of each
  account. A tick box is `kyubi.switcher.item.room.<n>.<k>.tick`.

### Media viewer

*Built for images (2026-12-22,
[D301](architecture.md#decision-records)), for text files (2026-12-23,
[D570, D571](architecture.md#decision-records);
[Text files](#text-files-in-the-viewer)) and for videos (2026-12-26,
[D851](architecture.md#decision-records);
[Videos](#videos-in-the-viewer)).* `media::Open` on a message with an
image, by a click on its preview, `o`, or `enter` in the `standard`
preset, covers the window with the image. It is an overlay: no tab
opens, nothing under it moves, and the focus goes back to the panel it
came from.

| Keys (context `MediaViewer`) | Action |
|---|---|
| `left` / `right`, and `h` / `l` with Vim keys | the image, text file or video before / after it among those the panel has loaded; at either end it stays |
| `enter` (`kyubi`), `shift-r` with Vim keys | reply to its message (`timeline::Reply`) |
| `r` | pick a reaction to it (`timeline::PickReaction`) |
| `l` / `h` / `d` (`kyubi`, not with Vim keys) | react with the first / second / third of the [quick reactions](#quick-reactions), or take that back (`timeline::QuickReact`) |
| `+`, `=`, `up`, `k` / `-`, `down`, `j` | closer / farther, by fixed steps |
| `0`, `home` / `1`, `end` | the whole image / one pixel of the image for one of the screen |
| `z`, and `enter` but for the `kyubi` preset | between those two |
| `shift` with an arrow or `h`, `j`, `k`, `l` | move a larger image |
| `s`, `secondary-s` | save the file |
| `m`, `secondary-i` | close, and show what the file gives away under its message (`media_viewer::ShowDetails`; [Metadata of files](#metadata-of-files)) |
| `f5` | fetch it again, after it failed |
| `p`, `alt-p` | play an [animated image](#animated-pictures), or pause it (`media_viewer::PlayPause`) |
| `escape`, `q` | close |

With Vim keys `h` and `l` step, `shift-r` replies and `enter` zooms
(`kyubi`'s `enter` replies). The `standard` preset has no bare letters.
With the mouse, a click on the image does what `z` does, a drag moves
it, the wheel zooms round the pointer (with `secondary` held it zooms
the interface, as everywhere), the sides of the window step, and a click
beside the image closes the viewer.

- **What it draws.** The preview stands in, stretched to the image's
  place, until the whole image is there and resized to the window, so no
  frame is without either. The place is that of the size the sender
  declares. Where they declare none, or one of another shape, a preview
  that was shrunk is taken to be of an image that fills the window. The
  actor fetches that up to 64 MiB, or what the settings say, decodes it
  as it does a preview and hands over at most 4096 pixels a side. The
  scale in the head counts those pixels, so a larger photo at 100 % is
  not drawn at its camera's pixels; saving it gives the file as it was
  sent. An animation plays ([Animated pictures](#animated-pictures)).
- **What it fetches** is the image it shows and never its neighbours.
- **A drawing** ([Drawings](#drawings)) is stepped to like an image. It
  is all of the drawing, on white where it has to be, and follows a
  change of theme. A code block has no file, so *Save* is not there.
- **Answering it** ([D303](architecture.md#decision-records)). Under the
  image stand *Reply*, the message's reactions, the
  [quick ones](#quick-reactions) it does not have, and *React* for the
  emoji picker, which opens over the viewer. They act on the message
  shown, whichever is selected under the viewer. A reply closes the
  viewer and goes to the composer; a reaction leaves it open, unless it
  has to be confirmed.
- **Who sent it,** when, the file's name, and which of how many images
  it is stand at the top, a caption at the bottom. A message of the
  status bar, which the viewer covers, lies over the lower edge of the
  image or text and moves nothing. A click dismisses it.
- **When it closes by itself:** its message is deleted, its account is
  removed, the palette opens, or something it covers takes the focus. A
  message that only left the loaded rows is still shown. A menu's key is
  refused while it is open.
- **Hint mode** labels the viewer's own buttons, a document's links and
  the question about a link, and nothing under the viewer. It is refused
  while the emoji picker is open over it.
- **Which scale comes next** and what a message opens are the core's
  ([verification.md §97](verification.md#97-received-files)). Where the
  image is drawn is pixel geometry (`kyubi-ui`
  `workspace/view_place.rs`).
- **Without pixels.** The viewer is a `Dialog` (`kyubi.media_viewer`)
  with the image (`.image`) and its buttons (`.previous`, `.next`,
  `.zoom_out`, `.toggle_size`, `.zoom_in`, `.save`, `.retry`, `.close`,
  `.reply`, `.react`, `.reaction.<n>`, `.quick.<n>`, `.most_used.<n>`).
  The snapshot's `viewer` names the panel, the row, the image's state,
  the scale and which of how many it is (automation protocol 40). For a
  text file `text` says whether it is shown as `text`, `document` or
  `source`, and `line` is the first line in sight; a row's `rich.text`
  is the state of its card (automation protocol 62). None holds a word
  of the file.

#### Text files in the viewer

*Built 2026-12-23 ([D570, D571](architecture.md#decision-records);
`kyubi-ui` `workspace/text_page.rs`,
`workspace/rich_rows/document.rs`).* A text file fills the window's
width, with its lines numbered, wrapped and highlighted by the file's
name. A Markdown file opens rendered, in a column of 760 design pixels,
and *Show the source* goes to its text and back.

| Keys (a text file in the viewer) | Action |
|---|---|
| `j` / `k`, `down` / `up` | three lines on / back |
| `pagedown` / `pageup`, `ctrl-d` / `ctrl-u` | a page / half a page on / back |
| `g g`, `home` / `shift-g`, `end` | the beginning / the end |
| `y`, `secondary-shift-c` in the `standard` preset | copy the whole file (`media_viewer::CopyText`) |
| `m`, `secondary-shift-v` in the `standard` preset | a Markdown file's source or its document, or an SVG file's text or its drawing (`media_viewer::ToggleSource`) |

The other keys are the viewer's, but those of the zoom. An SVG file
opens as its drawing, with the keys of an image and this one `m`
([D1376](architecture.md#decision-records)).

- **Selecting.** A drag selects, and `secondary-c` copies the file's own
  characters, without the numbers and the breaks at the window's width.
- **What cannot be seen is named:** `[U+202E]`, in the colour of an
  error, stands for a control character, one that turns the direction of
  the text and one without a width. A copy of the file or its source
  holds the character. A document names them too, in the colour of its
  text.
- **Links** of a document do what a message's do, with the same panel
  that asks for a browser, over the viewer. A link to a room closes the
  viewer first. A relative link is text. Nothing is fetched for a
  document: an image is its description.
- **What it says instead of a file:** that it is loading, that it is not
  text, that it is over 4 MiB, or that fetching it failed, with *Save*
  in reach. A document cut short, and a Markdown file shown as its
  source for its size, its depth or its HTML, has a line that says so.

Not built: a search in the file, text in other encodings than UTF-8 and
UTF-16, and selecting by key.

#### Videos in the viewer

*Built 2026-12-26 ([D851 to D854](architecture.md#decision-records);
`kyubi-ui` `workspace/player_page.rs`).* A video that is opened plays at
once, while it is still being fetched. One that is only stepped to waits
with its picture and a sign to play it, and nothing of it is fetched.
Under it stand a button to play or pause, the time, a bar that shows
where it is and how much is here, how many megabytes are here while it
loads, and the volume.

| Keys (a video in the viewer) | Action |
|---|---|
| `space`, but with Vim keys; `p`, but in the `standard` preset; `enter` in the `standard` preset | play or pause (`media_viewer::TogglePlay`) |
| `left` / `right`, `h` / `l` with Vim keys | 5 seconds back / on |
| `shift` with those | the file before / after it |
| `up` / `down`, `k` / `j` | louder / quieter, by a tenth |
| `m`, `alt-m` in the `standard` preset | sound off or on |
| `,` / `.`, `secondary-left` / `secondary-right` in the `standard` preset | stop, and show the picture before / after |
| `0` to `9`, `home` | jump to that tenth; the start |
| `backspace` | back to where it was before a jump that still loads (`media_viewer::ReturnFromJump`) |

The other keys are the viewer's. What the file gives away is at
`secondary-i`. By mouse, a click on the picture pauses, the bar and the
volume are pressed or dragged, and a click beside the picture closes the
viewer.

- **A jump ahead** of what is here waits, says so after 0.3 seconds, and
  offers the way back. Many servers send a file from its start only.
- **Where the rest doesn't arrive**, the video plays to the end of what
  is here and says so there. Playing it fetches it again and goes on
  from that place.
- **What it says instead of a video:** that what arrived is not what was
  sent, that Kyubi can't play it, that it is over 512 MiB, that the
  settings hold it back, or that fetching it failed. *Save* is in reach,
  and refuses an altered file.
- **The volume** is kept until kyubi quits, for every file.
- **A video closes** when the window shows another profile.
- **Without pixels.** The bars are sliders (`kyubi.media_viewer.time`,
  `.volume`) that read out the time and the volume. The snapshot's
  viewer says `ready`, `playing`, `paused`, `waiting`, `done` or
  `cut_short`, with `position_ms`, `length_ms`, `volume` and `muted`
  (automation protocol 83).

Not built for the viewer as a whole: subtitles, a choice of the sound
track, playing faster, a room's media apart from its messages, and a
strip of thumbnails.

### Keyboard selection and focusable rows

**Proposed.**

- Selection is a `TimelineRow` stable ID. `j`/`k` move over the rows the
  core's `selectable` takes (KS-35, verified 2026-12-02): messages, the
  key pool's included, rows that show as undecryptable, and, since
  2026-12-04 ([D55](architecture.md#decision-records)), the rows a
  feature module's renderer or the generic fallback draws, such as a
  poll or an unsupported event's stub, and, since 2026-12-26
  ([D1030](architecture.md#decision-records)),
  [changes of the room](#changes-of-the-room), a folded run once. They
  skip virtual items (date dividers, the read marker, the timeline
  start) and a row that is hidden.
- The selected row owns a `FocusHandle` and receives GPUI focus. Its
  element pushes the `TimelineEvent` key context. Because the row was
  spliced with `splice_focusable`, the list keeps rendering it when it
  scrolls out of view, so keyboard actions on it keep working
  ([research/gpui.md](research/gpui.md) §4, §7).
- Selecting any row but the newest calls `pause_following_tail()`.
  `shift-g` selects the newest and calls
  `set_follow_mode(FollowMode::Tail)` again.
- Moving the selection calls `scroll_to_reveal_item(ix)`.
- The selected row shows what hover shows elsewhere: full timestamp,
  read receipts, reaction senders, the shield explanation and the action
  hints.

### Changes of the room

*Built 2026-12-26 ([D1030, D1031](architecture.md#decision-records)).*

**A change is one muted line** in the timeline and in an event panel: an
icon where a message has its avatar, what happened in plain words, and
the time at the right. It names the old value and the new one where both
are known: "Mei made Kenji a moderator (was member)", "Aiko changed the
name from “Garden” to “Garden club”". A type of change Kyubi has no
words for says "Aiko changed `<type>`". Where the homeserver did not
send what the content was before, the line leaves the old value out.

**It says what it concerns** (since 2027-01-02,
[D1406](architecture.md#decision-records)): "Mei put the room in the
space Garden club", "Aiko added the room Seed swap to the space", "Kenji
banned the server spam.example", with the addresses, messages, rooms and
people that came and went. Rooms and spaces go by the names that the
panel's account has for them, or that a preview has shown since Kyubi
started; any other is "an unknown room" or "an unknown space", with its
ID in the tooltip. No server is asked to draw a line. Where there is no
place for all, the line counts, and the difference has the rest.

**Names have their identity colours** while the pointer is on the line
or the selection rests on it, and are muted like the rest at other
times. `appearance.identity_colours.change_names` makes that `always` or
`never` (D1407). Nothing moves when the colours come.

**A name is a link** (D1408). A click on a person opens their profile,
on a pinned message goes there, and on a room or a space the account is
in opens its [info](#room-info), with a button to go to it. One the
account is invited to, or asks to join, opens its own page; any other
opens its preview, which has "Join" or "Ask to join" where the room
allows it, and asks the homeserver only then. With the keys, `o` opens
the first name, `g k` or "Named in this line" in the menu lists all of
them, and the link hints reach each. Servers, addresses and the rooms on
a ban list open nothing.

**Changes in a row fold into one line**, "Mei, Kenji and 3 others joined
· Aiko left", with an arrow. A click on it, `g d` or `z a` shows a line
for each, and `z a` or a click on the run's line folds them again. A
message, a day's divider or a change that is set to stand by itself ends
a run; roles and permissions are set so unless the settings say
otherwise. A folded line has at most two lines of text. An opened run is
open in every panel of the same room and account until Kyubi quits.
Going to a change inside a folded run opens the run.

**What changed.** A click on a line or `g d` opens what differs under
it: a line for each value that was changed, added or taken away, with
where it stands, the old value struck through in red and the new one in
green. An added value has a `+` and a removed one a `−`, so the colours
are not needed to read it. Values that stayed the same are left out.
Permissions are compared by what applies, a missing level by its
default. Past six lines a button, "Show all", has the rest. Where the
homeserver did not send the content before, a sentence says so and the
content as it is now is listed. The whole event is one step further, in
"View source" (`g s`).

**In a room with encrypted state** (D1090) a change that came encrypted
has the same line and the same differences
([D1098](architecture.md#decision-records), since 2027-01-01). Without
its key the line says "Mei changed the name; it is encrypted, and can’t
be read here", until the key comes. It has the shield a message would
have, and a change sent in the clear that should have been encrypted has
the red one ([D1409](architecture.md#decision-records)); a folded line
has the worst of its changes'. Changes that are never encrypted, and all
changes in other rooms, have none.

**With the mouse** the line's right-click menu has "Show each change" or
"Fold into one line", "Show what changed", "Copy link", "View source",
"Show who did it" and, for somebody else's, "Report". **With the keys**
`j` and `k` stop on each line, and what only a message can take, such as
a reply or a reaction, is refused with a word on why.

**Which are shown** is up to two settings, for everything or for a
profile, an account, a space or a room:
`messages.timeline.show_membership_events` and
`messages.timeline.event_visibility`
([configuration.md](configuration.md#the-initial-set)). Hiding a type
moves no message: the rows above and below stay where they are.

A change never counts as unread and is not announced to a screen reader
as it arrives; its line and its differences are read as the selection
comes to them. Labels, snapshots and logs name no user, room or server
ID: they say "an identifier" in its place.

### Deleted messages

*Built 2026-12-26 ([D1033](architecture.md#decision-records)).*

`messages.timeline.show_deleted_messages` says which leave a line, for
everything or for a profile, an account, a space or a room: every one,
only one's own that somebody else deleted (the default), or none. The
line stands where the message stood, under its sender's name and time,
with a bin before it and in the muted colour. What was written is gone;
Kyubi keeps and shows none of it.

| Who deleted it | The line |
|---|---|
| somebody else | "Kenji deleted this message: “off topic”", with the reason in full if one was given; one's own message has the same words (D1230) |
| its writer | "Message deleted" |
| the homeserver does not say | "Message deleted" |
| nobody: the deletion failed | "Message not deleted" |

- **Several in a row fold** into one line like other
  [changes of the room](#changes-of-the-room), "Mei deleted 12
  messages", which a click or `z a` opens. One's own that somebody else
  deleted never folds.
- **A message that began a thread** keeps its line, whatever the
  setting, with the line about its thread under it; `t` or a click opens
  the thread.
- **The menu** has "Copy link", "View source", "Show sender's profile",
  for somebody else's "Report", and on a thread's first message "Open
  thread". A failed deletion has "Send again" and "Keep the message".
  There are no buttons over the line, and a reply, a reaction, an edit
  or a copy is refused with a word on why.
- **Thread panels and event panels** follow the setting, with a line for
  each and no folding.
- A deletion is never new, moves no other message but by the height its
  own row lost, and is not announced. Labels, snapshots and logs name no
  ID.

### Opening at the first unread message

[D520](architecture.md#decision-records) has a room open at the first
message the user has not read, under a line that says "New messages",
and [D521](architecture.md#decision-records) puts up to three buttons
over the lower edge of the messages, in the middle:

| Button | Shows while | Does |
|---|---|---|
| Back | the message a jump up was made from is below the view | `workspace::JumpBack` |
| Next mention, with a number | mentions after the unread mark have not been on screen | `timeline::GoToNextMention` |
| Newest, with a number where something new is below | the newest message is below the view | `timeline::SelectNewestRow` |

- **IDs.** `kyubi.panel.timeline.<p>.go_back`, `.next_mention` and
  `.newest`; the button at the top that leads to a first new message the
  room did not open at is `.first_unread` (`timeline::GoToUnread`), and
  beside it is `.mark_read` (`timeline::MarkRead`) while the newest
  message is below the view. These two show their label in words. Each
  says its number in its label ("Newest message, 5 new"), and its
  tooltip names its key. The line is a `Status` labelled "New messages".
  The quote over a reply is a `Link` labelled "Go to the message this
  replies to", `.row.<k>.quote`.
- **The message gone to** is drawn as selected also while the composer
  has the keys. Its buttons name their keys only while those act on it.
- **They keep the focus where it is.** A click on one makes its panel
  the focused one, as a click anywhere in a panel does, and leaves the
  keys in the composer if they were there. They lie over the messages,
  so nothing moves when one comes or goes.
- **While the mark is looked for**, a line at the top of the messages
  says "Looking for where you stopped reading". Scrolling, selecting,
  sending or going to a message ends the search; what was loaded stays.
- **The line** belongs to the message below it, which always has its
  head ([D264](architecture.md#decision-records)): what is new does not
  start in the middle of somebody's messages.
- **On screen** is what the list drew in its latest layout
  ([verification.md §36](verification.md#36-timeline-list), reading 38),
  in an active window. A room that scrolls by in a window without the
  focus of the system does not count as seen.

*Built (2026-12-23):* `workspace/reading.rs`, over
`kyubi_core::reading`; `kyubi-matrix`'s `account/unread.rs` says where
the receipt stands and `account/heard.rs` waits for the first sync
answers. Tried in the running app by mouse alone and by keys alone.
Thread and event panels have neither the line nor the buttons.

### Successive messages of one person

**Decided** ([D264](architecture.md#decision-records)), built on
2026-12-22 (`kyubi-ui` `workspace/runs.rs`), in a room's timeline, a
thread panel and an event panel. A message that continues the one above
it is drawn without its sender's avatar, name and user ID.

- It continues the row above when both are messages of one sender whose
  name, user ID and avatar are drawn the same, it shows no quote and is
  no thread's reply among the room's messages, and at most five minutes
  lie between them, in either order. The row above is the nearest one
  the panel draws. A day divider drawn between two messages ends the
  run, a message that arrived late always has a head (D701), and a row
  that is not drawn does not.
- Nothing continues a thread's reply shown among the room's messages, or
  a thread's root, whose row ends with the line about its thread: the
  message below either has its head.
- A message that arrived late (D701) has a small clock with an arrow
  before its time, `.row.<k>.late` in the accessibility tree, whose
  tooltip, label and `g n` say so. Where it was sent on an earlier day,
  its date stands before its time, and no rule names that day. Where the
  account knows when it came in, the mark's tooltip says that too.
- The tooltip of a message's time says when it was sent and, on a line
  of its own, when this computer received it, where the two are a minute
  or more apart (D709). Nothing is said where the account does not know:
  a joined room's first messages, history loaded later, and what stands
  after a gap. The list of pinned messages says it too; search results,
  the inbox and the media viewer say only when a message was sent.
- Every other row has its head, also a message whose time is not known.
  A message that could not be decrypted, or was deleted, counts as
  answering nothing, since its row shows no quote.
- The row's shield stands under that of the message above it
  ([D703](architecture.md#decision-records)). Its time shows where the
  avatar would stand while the row is pointed at or selected, and the
  row's height is the same either way. Where the font of code makes a
  time wider than an avatar, the margin is as wide as the time on every
  message (B1772).
- Its buttons (D206) lie on the row itself while the pointer is used,
  over the end of its first line and as high as that line, so the
  pointer gets to them without crossing another message, whose own
  buttons would take their place (D700). The row above has the selected
  message's buttons at its end while the keys are used, so that the
  selected message can be read whole. They end as far from the right on
  every message, with a head or without, and stand in the middle of the
  line they are on (B1770, B1771). Either way they are clear of the
  shield, the time and the readers (B216).
- The rows of a run stand closer together than two people's messages,
  and the background of one's own messages runs through.
- The row's label and its snapshot name the sender and the time as
  before (**proposed**).
- Which rows have a head is asked for the whole list each time the panel
  is drawn. A row whose answer changed is measured again
  (`ListState::remeasure_items`), since its height changed.

The rule, and that no message stands under another person's name, are
`kyubi-core::message_heads`
([verification.md](verification.md#94-message-heads), section 94).

### Read receipts

In a room's timeline and in a thread panel, the avatars of the people
who have read up to a message stand at its right edge, level with its
last line: of its text, or of the reactions or the thread's line after
it ([D185, D1400](architecture.md#decision-records)).

- The text has the message's whole width. Its last line leaves room for
  the avatars, on every message, read or not, so a receipt that moves
  changes no row's height. Where that line is too full, they stand on an
  empty one under it, and never over the text
  ([D1431](architecture.md#decision-records)).
- Each person stands once, at the last drawn message they have read. The
  account itself is never among them, nor a message's sender at that
  message. Whoever read a reaction, an edit, a deletion or a vote stands
  at the last message before it, and so does who reacted (B1000).
- The newest receipt is at the right edge. Three readers are three
  overlapping avatars; of more than three, two are avatars and the rest
  a count.
- What is being sent, or was not, has its icon there until somebody can
  read it ([D703](architecture.md#decision-records)).
- The tooltip has a line for each of the ten newest readers, with their
  avatar, name, user ID and the time, and counts the rest. A press on
  the avatars, "Who has read it" in the message's menu, or `g v`
  (`timeline::ShowReaders`) shows all of them in a card between the rows
  and the composer, as [who reacted](#who-reacted) has
  ([D704](architecture.md#decision-records)).
- `timeline::ShowRowNotes` (`g n`) says the selected row's readers in
  the status line, after its notes.
- The group's `accessibility_id` is
  `kyubi.panel.<view>.<p>.row.<k>.readers`, a `Button`, and its label
  names the readers by display name alone.

Where each reader stands, the order and the number of avatars are
`kyubi-core::readers`
([verification.md](verification.md#78-row-readers), section 78).

*Built (2026-12-21):* `workspace/row_readers.rs`, over the rows'
`readers`, which `kyubi-matrix`'s `account/readers.rs` fills from the
SDK's receipts and the account's stored member list. A name or avatar
that changes is drawn at once. The snapshot's rows have the number as
`readers` (automation protocol 38).

### The topic

The header of a room has one line of its topic, without formatting. A
click on it shows all of it in a card over the messages, under the
header ([D950](architecture.md#decision-records)); another click closes
it, and so does `escape`, its button or a press elsewhere. Nothing moves
and nothing opens. From the keys it is `timeline::ShowTopic`
(`space o d`, "Show the topic" in the menu of the room's panel, the
palette).

| Keys | Where | Action |
|---|---|---|
| `space o d` | a timeline | show the topic, or close it (`timeline::ShowTopic`), as a click on it does |
| `escape` | the messages or the composer, while the card is open and nothing completes what is typed | close it (`topic::Close`) |
| `pagedown` / `pageup` | the messages, while the card is open | scroll it (`topic::ScrollDown`, `topic::ScrollUp`) |

- **It takes no keys** from the messages or the composer, and has at
  most three fifths of the panel's height; a longer topic scrolls. A
  press on the topic's text gives them to the panel, as one on a message
  does, so that `enter` answers the question of a link.
- **Formatting is drawn as in a message**, here, in the
  [room info](#room-info) and, for whoever cannot change it, in the
  [Manage view](#manage-view). A spoiler is masked until it is pressed
  (`topic::ToggleSpoilers`), for that panel alone. A link asks and opens
  as one in a message does (`topic::OpenLink`), in the browser that
  "Don't ask again" remembered for the room too, with its question in
  the same panel; hint mode reaches both. A custom emoji is its name,
  and nothing is fetched.
- **What a spoiler hides stays hidden.** The header shows no topic until
  the account's actor has read it, for the room list's plain text may
  give it away, and another topic is masked again.
- **Its buttons** lead to the room info and, where the account may
  change the topic, to the field that does: `topic::Edit` ("Change the
  topic" in the palette) opens the Manage view with the keys there.
- An invitation has no card: its page says the whole topic.

While the card is open the panel's key context is `Timeline topic_open`.
Accessibility IDs `kyubi.panel.timeline.<p>.topic` for the line in the
header, a `Button` that says whether it is expanded, `.topic_card` with
`.edit`, `.info` and `.close`, and `.topic_text` with `.link.<n>` and
`.spoiler.<block>.<n>`, which room info and the Manage view have too.

*Built (2026-12-25):* `workspace/topic.rs` and
`workspace/rich_rows/topic_text.rs`, over `kyubi-matrix`'s
`account/topic.rs`.

### Who reacted

Pointing at a reaction under a message shows its emoji large and the
people who sent it ([D267](architecture.md#decision-records)); `g +`
(`timeline::ShowReactions`) shows the same of every reaction to the
selected message, in a card between the rows and the composer. Both name
the emoji and give its short codes above the people
([D514](architecture.md#decision-records)). A thread panel's messages
have both, and the card of a message's emoji (`g e`) too (built
2026-12-23, [D614](architecture.md#decision-records)).

- The names come from the account's stored member list, as those of the
  readers do, and a name that changes is drawn at once.
- A reaction's label is its key, its count and the display names, such
  as "👍 3: Mika, Kai and Ren", the account itself by its name like
  anybody else ([D1230](architecture.md#decision-records)). The card is
  `kyubi.panel.timeline.<p>.reacted`, in a thread panel
  `kyubi.panel.thread.<p>.reacted`, a `Group`, with a `List` of the same
  labels, or of the readers' names while it shows those (D704).
- While the card is open the panel's key context has `reactions_open`,
  and the rows keep their keys.

*Built (2026-12-22):* `workspace/who_reacted.rs`, over the reactions'
`people`, which `kyubi-matrix`'s `account/readers.rs` fills.

### Emoji, large

Pointing at an emoji in a message shows it at 44 design pixels, with its
name and its short codes, as `:tada:`; a custom emoji with its picture,
its name and "Custom emoji" ([D514](architecture.md#decision-records)).
`g e` (`timeline::ShowEmoji`) shows the same of every emoji of the
selected message, each once, in a card like that of
[who reacted](#who-reacted); one of the two is open at a time.

- An emoji in a link or a mention keeps the link's tooltip, and one in a
  masked spoiler has none and is not in the card.
- A toned emoji has the name of its tone and the plain one's codes. One
  that has no short code shows its name.
- A custom emoji whose picture is not there is its name already, so it
  has no tooltip; the card lists it by that name.
- Nothing is asked for: the picture is the one the message shows.
- Past the first 200 emoji of one paragraph there are no tooltips, so
  that a message of thousands is quick to draw. The card has each kind.
- The card is `kyubi.panel.timeline.<p>.emoji`, a `Group`, with a `List`
  whose items are labelled as "party popper, :tada:".

*Built (2026-12-23):* `workspace/emoji_large.rs`.

### What a link names

Pointing at a link to a person shows their picture, their name and their
user ID; at a link to a message, who sent it, the room it is in and its
text, up to eight lines ([D713](architecture.md#decision-records)).
`g k` (`timeline::ShowLinks`, in the message's menu "Links in this
message") shows the same of the links of the selected message, the first
50 of them and how many more there are, in a card like that of
[who reacted](#who-reacted), and the address of a link to anything else.
One of the three cards is open at a time. An entry opens its link, as a
click on it in the message does: a link to a person opens their profile
([D714](architecture.md#decision-records)).

- What the account holds is shown at once. A message that is not on this
  computer is asked of the homeserver while the tooltip or the entry is
  on screen, where `privacy.tooltips.look_up` allows it: by default for
  a link in a message that is not encrypted. Elsewhere the words are
  "This message is not on this computer. Open the link to load it."
- A message that was deleted, that cannot be decrypted, or whose sender
  the account ignores says so, in the words of a
  [reply](#the-composer)'s quote.
- A link in a spoiler that is still hidden has no tooltip and is not in
  the card.
- A tooltip may show a user ID. The card's labels do not: they name the
  person, as "Link to a message from Mika: see you there".
- A link to a room, and a link in the document viewer, keep the address
  as the tooltip.
- The card is `kyubi.panel.timeline.<p>.links`, in a thread panel
  `kyubi.panel.thread.<p>.links`, a `Group`, with a `List`.

### Links from outside

*Built (2026-12-26, [D711, D712](architecture.md#decision-records)).*
Where the user turns on `general.outside_links.matrix` or
`general.outside_links.kyubi`, the system starts Kyubi for such a link
on a web page, in a mail or in another program. A Kyubi that runs
already gets it from the one that was started. No such link opens
anything by itself. A card over the window asks:

- **A Matrix link** is shown whole, with what it leads to in words, and
  a button for each account of the profile in the window, since the link
  does not say who should open it. The chosen account does what a click
  on the link in one of its rooms does, and the other accounts hear
  nothing of it. A room it has not joined is asked about again, in the
  same card.
- **A link to a setting** is shown with the setting's title, and one
  button that shows the setting. It changes nothing.
- **In a low window** the accounts' buttons scroll and the link keeps
  three lines, so that it can be read and the button that opens nothing
  is always seen.
- **No button is chosen** when the card comes up, so `enter` alone opens
  nothing. A key or a click within a second of the card, or of a change
  of what it asks, does nothing but start that second again, and the
  card says so.
- **Where the window was active** when the link came, the keys stay
  where they are, so that somebody who writes does not answer.
  `space o u` or `secondary-shift-r` goes to the card. Where another
  program had the keys, the card has them. Both give them back
  afterwards.
- **A newer link** takes the place of one that waits. While the
  passphrase is asked for, the newest one waits behind it and nothing of
  it is drawn.
- **A link that this version does not know** opens no card. The status
  line says that a newer Kyubi may know it.

| Action | Key | What it does |
|---|---|---|
| `link_question::GoTo` | `secondary-shift-r`, `space o u`; a click on the card | gives the card the keys |
| `link_question::Next` / `link_question::Prev` | `tab`, `down`, `j` / `shift-tab`, `up`, `k` | chooses the next or previous button |
| `link_question::Confirm` | `enter`; a click on a button | does what the chosen button says |
| `link_question::Dismiss` | `escape`; the last button | opens nothing |
| `link_question::ScrollDown` / `link_question::ScrollUp` | `pagedown` / `pageup`; the wheel | scrolls a long link |
| `link::FromOutside {uri}` | none; for `kyubi-ctl do` and a keymap | asks about a link as if another program had given it |

`GoTo` and `Dismiss` are in the palette while a question waits. The card
is `kyubi.link_question`, an `AlertDialog`, and its buttons are
`kyubi.link_question.answer.<n>`. The link stands in the card's text
alone: the labels, the snapshot (`link_question`, with what the question
is about, how many buttons it has and which is chosen), the status line
and the log do not have it. A screen reader is told what the link leads
to, and that is all: the address itself is not read out.

The two settings are off by default. Where one is on and the system does
not open its links with Kyubi, the settings editor says why under it:
that another program does and how to choose Kyubi, or what kept Kyubi
from being registered ([configuration.md](configuration.md)).

### Reactions of one meaning

*Built (2026-12-23, [D513](architecture.md#decision-records)).* An
emoji, any of its short codes between colons and the same emoji with or
without its variation selector are one reaction, drawn as the emoji,
which counts each person once. Skin tones stay apart, and so does a code
that no emoji of Unicode's has.

- Pressing it when the account has not reacted sends the plain emoji, as
  a reaction from the picker does.
- Pressing it when the account has takes back every form of it the
  account sent, one request each.
- What stands in the room does not change, so other clients may go on
  showing them apart.

The account's actor joins them (`kyubi-matrix`'s `account/reactions.rs`,
over the core's `reactions`), so the rows, the card, the media viewer
and the snapshot have them joined.

### Quick reactions

*Built (2026-12-25, [D515, D516](architecture.md#decision-records)).*
`messages.reactions.quick` lists the reactions that are one press away,
each an emoji or its name: `["👍", ":heart:", ":fox:"]`. Behind them
stand as many of the account's most used ones as
`messages.reactions.most_used` says, from 0 to 6.

- **Where.** At the top of a message's menu, in a room and in a thread:
  a click sends one, and one the account has sent is marked and taken
  back. Under an image in the media viewer: those the message does not
  have.
- **Keys.** `timeline::QuickReact {nth}` sends the nth of the list. The
  `kyubi` preset has the first three on `l`, `h` and `d`; a
  [keymap file](#user-keymap-files) can bind the others, and the palette
  lists each. In the menu, `up` from the first entry goes to them,
  `left` and `right` move along them and `enter` sends. The most used
  ones have no key of their own, since they change.
- **A custom emoji** goes by its name and is the one the first of the
  room's packs that has the name calls so. In a room without it there is
  no button, and its key says so; the others keep their places. With
  such a name in the list, a room's packs are asked for when it is
  opened, as when a message shows a custom emoji.
- **What is used most** is counted for each account apart, from what is
  sent on this computer
  ([where it is kept](privacy-and-security.md#at-rest)). With 0 nothing
  is counted. In the emoji picker the most used stand behind what was
  picked last.
- **Accessibility IDs.** `kyubi.menu.quick.<n>` and
  `kyubi.menu.most_used.<n>`, and the same under `kyubi.media_viewer`.

Which are offered, what a key sends, how uses are counted and the steps
in the menu are the core's
([verification.md §165](verification.md#165-quick-reactions)); the rest
is `workspace/quick_reactions.rs` and `kyubi-matrix`'s
`account/reaction_uses.rs`.

### Who is typing

Between a timeline panel's rows and its composer, a line names the other
people typing in the room ([D186](architecture.md#decision-records)):
"Mara is typing…", "Mara and Tove are typing…", and of more than three
people the first two and a count. Of a bot it says "Helper is preparing
a reply…", after the people
([D922](architecture.md#decision-records),
[Marks of bots](features-and-mscs.md#marks-of-bots)).

- The line keeps its height with nobody in it, so nothing moves.
- It empties when the account stops syncing.
- Its `accessibility_id` is `kyubi.panel.timeline.<p>.typing`, a
  `Status` that is not announced, with display names alone in its label.
  The snapshot has the number as `typing`.
- Showing it sends nothing. The user's own notices follow
  `privacy.activity.typing_notices` and the [focus rules](#focus-rules).

*Built (2026-12-21):* `workspace/typing.rs`, from the account's
`AccountEvent::Typing`.

### Rich text: formatted_body to kyubi's span model

**Proposed.** Received HTML is never rendered as HTML. `kyubi-ui` parses
`formatted_body` (format `org.matrix.custom.html`) with an HTML parser
library into a plain node tree; parsing a wire format is shell work
under D15. The sanitizer in `kyubi-core` maps that tree onto kyubi's own
`RichText` model under the allowlist and limits below, and GPUI draws
the result with `StyledText::with_runs` and `InteractiveText`.
gpui-component's Markdown and HTML renderer is not used for received
messages: kyubi needs the spec's allowlist, its own link and mention
handling, and stable accessibility IDs.

- **Allowlist.** The spec's suggested tags: `del`, `h1`–`h6`,
  `blockquote`, `p`, `a`, `ul`, `ol`, `sup`, `sub`, `li`, `b`, `i`, `u`,
  `strong`, `em`, `s`, `code`, `hr`, `br`, `div`, `table`, `thead`,
  `tbody`, `tr`, `th`, `td`, `caption`, `pre`, `span`, `img`, `details`,
  `summary`. Attributes are limited to the spec's list: `span` with
  `data-mx-bg-color`, `data-mx-color`, `data-mx-spoiler` and
  `data-mx-maths`; `a` with `href` only for the schemes `https`, `http`,
  `ftp`, `mailto` and `magnet`, and for a link to something in Kyubi
  ([D710](architecture.md#decision-records)); `img` with `src` only for
  `mxc://`; `ol` with `start`; `code` with `language-*` classes; `div`
  with `data-mx-maths`. `mx-reply` is stripped together with its
  content, as are `script` and `style`. Any other tag is dropped and its
  text kept
  ([spec v1.19, m.room.message msgtypes](https://spec.matrix.org/v1.19/client-server-api/#mroommessage-msgtypes)).

- **Model.** Blocks: paragraph, heading (1–6), quote, list (ordered with
  `start`), list item, code block (language), rule, table, details and
  summary. Inlines: text, bold, italic, underline, strike, code,
  superscript, subscript, link, mention (user, room or event), colour,
  spoiler (with reason), image and line break.

  *Built (2026-12-23):* a table is drawn as a grid
  (`workspace/rich_rows.rs`): each column is as wide as its longest
  text, the columns share the width where that does not fit, and a
  header cell is bold. A cell holds blocks of its own; a table inside a
  cell is lines of that cell's text. A row is copied, and read in the
  message's label, as one line with ` │ ` between its cells. At most 16
  columns and 500 rows are laid out so: what follows the last column
  goes on in it, and later rows are lines of text.

- **Links and mentions.** `matrix:` URIs and `https://matrix.to/#/…`
  links are parsed with `kyubi-core`'s verified Matrix URI parser and
  become in-app navigation through the panel's account. Other links show
  their real target when the selection reaches them. What opening one
  does follows the links and permalinks policy in
  [privacy-and-security.md](privacy-and-security.md#matrix-leak-controls)
  and [D900](architecture.md#decision-records): a web link asks which
  browser opens it, in the panel described below, under every
  connection; `magnet:` links are copied; and `file:` URLs and UNC paths
  are never linkified. The choice is a `kyubi-core` function of the
  parsed link, the browsers, the settings and the account's network
  policy (D15). The permalinks `shift-y` copies are text and contact
  nothing.

  *Built (2026-12-23):* a `matrix:` URI, a user ID and a room alias
  typed as text are links in a message as well
  ([D269](architecture.md#decision-records)), found by the core
  (`matrix_names`, MT-9 to MT-16) and read with its parsers in
  `kyubi_matrix::typed_links`. The composer does not colour links while
  they are written yet ([TODO.md](../TODO.md)).

  *Built (2026-12-07, M6 R11-B; the panel 2026-12-26, D900 to D902):*
  every link the sanitizer keeps is drawn clickable, and a click on it,
  or `o` on the selected message where it holds no file (its first link;
  `media::Open` since 2026-12-22), runs `timeline::OpenLink`, which asks
  the core's `decide`
  ([verification.md §158](verification.md#158-which-browser-a-link-opens-in))
  with the panel's policy: the workspace keeps the policy each account
  was started under and reads the resolved `network.tor.required` for
  it, and where that cannot be read the policy is not known. A Matrix
  link opens in the app. A web link opens at once where
  `general.links.open_with` names a browser and
  `general.links.leave_unasked` covers what that leaves behind, and the
  status line then says "Opened in Firefox without asking" with
  *Ask again* beside it. Otherwise the panel at the link asks. A refused
  link opens nothing and the status line says so.

  *The panel at a link* (`workspace/link_panel.rs`, an `AlertDialog`
  named `kyubi.link`) stands at the pointer, or at the link where a key
  followed it. It shows the whole address with its host marked, as text
  with no role or label; a warning where the message names another site
  than the link goes to, or the address has a user name in it; a warning
  where the account uses Tor or a proxy; and the browsers of this
  computer with their icons, of which one press opens the link. The
  browser used last is marked, else the system's; in an account over Tor
  only Tor Browser is ever marked, and in doubt none is. The keys stay
  with the messages, whose key context gets `link_asking` and
  `link_browsers`. A press elsewhere closes the panel, as does whatever
  takes the focus from its messages.

  | Key | Does |
  |---|---|
  | `1` … `9`; `alt-1` … `alt-9` in the standard preset | open the link in that browser (`link::OpenWith`) |
  | `right`, `tab`, `l` / `left`, `shift-tab`, `h` | mark the next browser, or the one before (`link::NextBrowser`, `link::PrevBrowser`) |
  | `enter` | open the link in the marked browser (`link::Confirm`) |
  | `a`, `alt-a` | tick "Don't ask again", or untick it (`link::ToggleRemember`) |
  | `w`, `alt-w` | where that holds: this room, this account, or this profile where the panel does not warn (`link::NextScope`) |
  | `c`, `ctrl-c` | copy the link instead (`link::Copy`) |
  | `escape` | open nothing (`link::Cancel`) |

  The letters are not in the standard preset. "Don't ask again" writes
  `general.links.open_with`, and where the panel warned
  `general.links.leave_unasked` too, for the place that is chosen; what
  a narrower place had of its own changes with it, so that the room it
  was said in does not go on asking. While Kyubi cannot tell how the
  account connects, it is not offered (D904). *Ask again* in the status
  line, or `link::AskAgain` from the palette, takes both back. `shift-o`
  on a message (`shift-enter` in the standard preset), `secondary` with
  a click on the link, and "Open link with…" in its context menu bring
  the panel whatever is set.

  A Tor Browser that already runs and was not started to take links gets
  none: the link is copied, the panel says so, and `backspace`
  (`link::ChooseAnother`) goes back to the browsers. A `mailto:` or
  `ftp:` link has the same panel with the system's program alone, and
  asks every time. Every address is handed over by
  `kyubi_ui::workspace::link_opener::hand_over` alone, which asks the
  core's `may_open` with the policy as it stands then: where the
  connection changed so that more would be left behind than the panel
  said, nothing opens and the panel asks anew.

  The browsers are looked for when the first link or the settings need
  them, and again after ten minutes or on request
  (`link::FindBrowsers`). `general.links.browsers` has their order,
  which are offered and which open a private window; its row in the
  settings editor is a list with a line for each browser, and "Add a
  browser…" (`link::AddBrowser`) adds a program by its path. Where links
  go to the system's browser and the list has it open private windows,
  Kyubi starts it itself, since the system can't be asked for one. After
  a setting has changed, a room's rules count for a link once its
  account has said what they are now, and until then a link asks: an
  account that is paused says it when it runs again.

  A `magnet:` link waits in the panel of messages as a question that
  offers "Copy link" alone, and `enter` copies. A Matrix link to a room
  the account has not joined asks there too (the core's `AskJoin`):
  `link::Confirm` joins over the link's routing servers, and the room
  opens. A link to a user, so every @ mention, opens their profile view
  since 2026-12-26 ([D714](architecture.md#decision-records)), for the
  panel's account and as `u` does for a sender; a direct chat is started
  from there. `/msg` asks in the panel before it starts a chat (`chat`,
  the core's `AskChat`), as a link to a user did before. One question
  waits at a time: while it does, or a pooled row's or a send's
  confirmation waits, another link is refused with "Refused: a question
  waits for an answer in this panel". A link to an event selects it
  where the room's timeline has loaded it, and opens it in an event
  panel beside the timeline where it has not (D68; the event panel's
  snapshot says `opened_from: link`).

  Snapshots show the question as the panel's `link`: `browser`,
  `program`, `copy`, `join` or `chat`, its text, and for the first two
  what is left behind, whether the address is in doubt, the browsers by
  name with the marked one, and "Don't ask again" (automation protocol
  73). They never hold the link.

- **Inline images** render only if the setting allows; otherwise their
  `alt` text shows. Any image fetch goes through the account actor.

- **Limits.** Nesting is capped at 32 levels, with deeper content
  flattened into its parent block. The last level is kept for a spoiler,
  so that a spoiler nested that deep stays one and its text is never
  flattened out of it (2026-12-19; verification.md HS-4, HS-9). Each
  event's output is also capped by two constants (**proposed**), the
  per-event limits of the sanitizer's HS-5 property
  ([verification.md](verification.md#16-rich-text-sanitizer)):

  | Constant | Value | What it counts |
  |---|---|---|
  | `RICH_TEXT_MAX_SPANS` | 4,096 | Spans: inline nodes of the output model (a text run, or one bold, italic, underline, strike, code, superscript, subscript, link, mention, colour, spoiler, image or line-break node), counted over the whole event |
  | `RICH_TEXT_MAX_TEXT` | 65,536 bytes | Text: the UTF-8 bytes of every text run in the output, counted over the whole event |

  The text limit equals the size the spec allows a whole event
  ([spec v1.19, size limits](https://spec.matrix.org/v1.19/client-server-api/#size-limits)),
  so an ordinary message stays well inside both. The cut is made in
  document order: the sanitizer keeps content until the next span or the
  next byte would pass a limit, cuts a text run only at a Unicode scalar
  boundary (no grapheme tables in the core), and drops the rest. A cut
  event ends with a "Message shortened" notice, and `g s` shows its
  source. Colours from `data-mx-color` must be `#RRGGBB`. They are
  adjusted to keep 4.5:1 contrast against the theme's background, and
  ignored under a high-contrast theme.

  *Built (2026-12-13, M6 task 11B):* the notice is a button
  (`kyubi.panel.timeline.<p>.row.<k>.shortened`, "Message shortened:
  show its source") that selects its row and runs
  `timeline::ViewSource`, as `g s` does on the selected row, and the
  snapshot's row says `rich.shortened`. A row's body is parsed on GPUI's
  background executor the first time the row is drawn: the row shows
  `body` until the answer is in, and its list item is then measured
  again. An action on a row whose answer is not in yet (`o` on a row
  never drawn) parses it on the spot.

- **Details.** A `details` block is drawn collapsed: its `summary` (or
  "Details" when it has none) is a line with a chevron, and what it
  holds shows only once it is opened. A click on the summary, or `g d`
  (`timeline::ToggleDetails`) on the selected message, opens or closes
  it; the panel keeps which blocks are open, and the snapshot's row says
  `rich.details`. Since 2026-12-22 a thread panel and an event panel do
  the same, each with its own open blocks (D382); before, they drew
  every block open. Matrix does not list the `open` attribute, so every
  block starts closed ([D139](architecture.md#decision-records)).

- **Spoilers.** A spoiler's text is drawn masked, in the colour of its
  own background. *Built (2026-12-13):* `g h`
  (`timeline::ToggleSpoilers`, in the palette under `standard`) reveals
  the selected message's spoilers, or masks them again, and a click on
  masked text reveals that message's; a link inside a masked spoiler
  takes no click until it is revealed. `o` refuses such a link too, and
  says why (2026-12-23). The panel keeps which rows are revealed, and
  the snapshot's row says `rich.spoilers` (`masked` or `revealed`).
  Since 2026-12-22 a thread panel and an event panel do the same, each
  with its own revealed rows, and forget them when the thread or the
  event is loaded again (D382). The spoiler's reason is not shown yet.
  Since 2026-12-14 (M6 task 19D) `g h` also reveals the spoilers of a
  row the generic fallback draws from a formatted `m.text`
  ([features-and-mscs.md](features-and-mscs.md#the-generic-fallback-and-view-source)).

  A message's plain `body` holds a spoiler's text in the clear, so a
  message whose formatted body names `data-mx-spoiler` (in any ASCII
  case, a superset of the spoilers the sanitizer keeps) never shows its
  `body` until the panel reveals it: not drawn, not in its label, not in
  the snapshot's text. While its body is being read, or when the
  sanitizer kept nothing of it, the row shows "Message with a spoiler";
  once read, its label and snapshot text are the parsed text with each
  spoiler read as "(spoiler)". The pinned list draws no rich text, so it
  shows "Message with a spoiler" for such a message, and so does a
  desktop notification at a content level that would show the text. The
  quote `>` puts in the composer takes the parsed text with each spoiler
  as "(spoiler)", even one the panel revealed, since a quote is sent, or
  "Message with a spoiler" while the body is not parsed (2026-12-13, M6
  task 11B). Since 2026-12-21 ([D136](architecture.md#decision-records))
  a media message's formatted caption is parsed and drawn as a text
  message's body is, so its spoilers are masked, and `g h` reveals them,
  the same way.

- **White space and layout** ([D136](architecture.md#decision-records),
  2026-12-21). Text is laid out as HTML lays it out: outside `pre` and
  `code` each run of white space, line breaks included, is one space,
  only `br` breaks a line, and a space that would open a line, a block
  of nothing but white space and the white space that ends a block are
  not drawn; inside `pre` and `code` the text keeps its spaces and line
  breaks, but for those that end a code block. The parser collapses the
  runs and the renderer drops the edges; the sanitizer is unchanged. A
  block whose text is all superscript or subscript (a `-#` line as Sable
  sends it, `<sub>` around the line) is drawn small and muted; a
  superscript or subscript inside a line is drawn fainter. A code block
  whose `code` names a language is highlighted with `syntect` and bat's
  syntax collection, coloured from the theme's tokens (keywords accent,
  strings success, constants warning, comments muted italic, names link
  colour); an unknown language, or a block over 32 KiB, stays plain.
  Thread panels and the event panel draw a message's rich text too, and
  since 2026-12-22 its links, spoilers and `details` act there as in a
  timeline panel (D382).

- **Fallback.** Without `formatted_body`, or when sanitizing leaves
  nothing, `body` is shown as plain text with URLs detected. Received
  plain text is not parsed as Markdown. "Leaves nothing" is read as
  nothing to draw: no text but white space, no image and no rule, so
  `<p></p>` or a paragraph that held only a remote image shows `body`
  (2026-12-19; verification.md HS-8,
  [Q367](open-questions.md#for-the-user)).

- **Verification and testing.** The sanitizer's properties are proved in
  `kyubi-core` (HS-1 to HS-9): no output contains a disallowed
  construct, nesting never exceeds 32, the output stays within
  `RICH_TEXT_MAX_SPANS` and `RICH_TEXT_MAX_TEXT`, and its size is
  bounded by a linear function of the input size. The HTML parser in
  `kyubi-ui` is fuzzed, and the whole path is property-tested. The
  sanitizer exists since 2026-12-04 (`kyubi-core::rich_text`). What it
  fixed where this section left room is in
  [verification.md](verification.md#16-rich-text-sanitizer) and waits
  for the owner's review: the parser's tree and the model are both
  written as flat token lists in document order, the contrast rule moves
  a colour toward white or black an eighth at a time, and a background
  colour is not kept ([Q142](open-questions.md#for-the-user)).

## The composer

**Proposed** unless marked.

- **Binding.** A composer is part of its panel and bound to the panel's
  (account, room) or (account, room, thread root). Its header always
  names the sending account with its marker
  ([architecture.md](architecture.md#data-flow)). Sending goes to that
  account's actor and through matrix-sdk's send queue, so the local echo
  appears at once.
- **Input and IME.** The composer's text field is `gpui-base` 0.11.0's
  multi-line `TextareaState`, an alias for
  `InputBaseState<TextareaMode>`, drawn by a `Textarea` element: the
  unstyled one in `gpui-base`, or `gpui-component`'s styled wrapper of
  the same state. The single-line `Input` and `InputState` are the same
  engine in `InputMode`. The state's element pushes the key context
  `Input` (`src/input/textarea/mod.rs`, `src/input/base/state.rs`, read
  2026-11-29), so the `Composer > Input` bindings apply to it.
  `InputBaseState` implements `EntityInputHandler`, so platform IME
  composition, marked text and candidate-window placement work without
  kyubi code (UTF-16 ranges; [research/gpui.md](research/gpui.md) §6).
  `Textarea` also renders atomic inline tokens (`Textarea::token`, over
  `src/input/base/inline_tokens.rs`), which are the mentions (D410).
  Whether kyubi's `Composer > Input` overrides of `enter`, `escape`,
  `up` and `tab` interfere with an active IME composition or the input's
  own menus is [Q44](open-questions.md#settled-by-a-test-or-prototype),
  partly answered on 2026-12-14: the textarea has no menu that keys
  reach, and GPUI runs the overrides whether or not text is marked, so a
  composition is safe only because the platform gives a composing IME
  the key first, which gpui-pre 0.3.14's source does on macOS and X11,
  which Windows is expected to do by Win32's input model, and which no
  test has checked with a real IME.
- **Sending.** `gpui-base` 0.11.0's `InputBaseState::enter` always emits
  `InputEvent::PressEnter`, and in multi-line mode it also inserts a
  newline unless `submit_on_enter(true)` is set
  (`src/input/base/state.rs`). Of the two possible routes, kyubi uses
  the key binding: `enter` and `secondary-enter` under
  `Composer > Input` dispatch `composer::Send`, which the composer
  handles. Because that binding wins over `gpui-base`'s own `Input`
  binding for `enter`, `InputBaseState::enter` does not run for those
  keys, so no newline is inserted and no `PressEnter` is emitted. The
  composer leaves `submit_on_enter` unset and ignores `PressEnter`.
  `shift-enter` keeps `gpui-base`'s binding and inserts a newline. The
  binding route keeps send an action that the palette lists and the user
  can rebind, and it lets one handler choose between sending and
  accepting a completion, a choice the core makes
  ([What kyubi-core decides](#what-kyubi-core-decides)), specified since
  2026-12-12 as SL-12 and SL-13 of
  [verification.md](verification.md#32-the-composers-draft); an open
  menu always has a selected entry, so
  [Q271](open-questions.md#for-the-user) does not arise. The test for
  [Q44](open-questions.md#settled-by-a-test-or-prototype) found nothing
  that moves the composer to the event route (`submit_on_enter(true)`
  and a `PressEnter` subscription), which would not protect a
  composition either, so the binding route stands
  ([D87](architecture.md#decision-records), proposed). The code-level
  form is in
  [implementation/gpui.md, The composer](implementation/gpui.md#the-composer).
- **Markdown** ([D180](architecture.md#decision-records), built
  2026-12-21). The draft is Markdown: CommonMark with strikethrough,
  tables, bare links, `||spoiler||`, `-# small text` and
  `__underline__`. On send, kyubi renders it to `formatted_body` through
  the same sanitizer that reads received messages, and puts the draft as
  typed in `body`, or, when it hides something, the text with
  `[Spoiler]` in each hidden place. If the Markdown produces no
  formatting, only `body` is sent. Both composers colour the draft as it
  is typed, from the same parse. The setting `writing.composer.markdown`
  turns both off for a room. A web address, a `matrix:` link, a room
  alias and a user ID are coloured as links in either case
  ([D269](architecture.md#decision-records), built 2026-12-23), since
  the message will show them as links.
- **A read-only room** (`writing.composer.read_only`,
  [D350](architecture.md#decision-records), proposed; built 2026-12-22).
  A line stands in place of either composer, with the account's avatar,
  an eye and "Read-only as" the account
  (`kyubi.panel.<view>.<p>.read_only`), and a button that opens the
  room's own settings (`room::OpenSettings`), where it can be turned off
  for the room alone. `i`, a reply, a quote, a reaction, a pin, an edit,
  a deletion, sending again, a message forwarded there and an
  attachment, dropped files included, each say in the status line why
  nothing happens. A draft written before is kept and comes back with
  the composer.
- **A paste as another account** (`writing.composer.paste_check`,
  [D351](architecture.md#decision-records), proposed; built 2026-12-22).
  A timeline or thread panel that asks adds `paste_asking` to its
  context and takes the focus from the field. The `AlertDialog`
  (`kyubi.panel.<view>.<p>.paste`) names both accounts, not the text;
  its buttons and, in `paste_asking && !Input`, `enter`
  (`paste::Confirm`) and `escape` (`paste::Cancel`) answer it, and the
  focus goes back to the field. It is answered before any other question
  the panel holds. Snapshots carry it as the panel's `paste`. It goes by
  the plain text, whether the paste is formatted or plain.
- **Formatted text** is pasted as Markdown
  ([Pasting into the composer](#pasting-into-the-composer)).
- **Height** (built 2026-12-21). Both composers are one line tall and
  grow with the draft, wrapped lines counted, up to ten lines; a longer
  draft scrolls.
- **Completion** ([D410](architecture.md#decision-records), built
  2026-12-22). `@` opens a menu over the room's members as the panel's
  account sees them, `#` over the rooms it has joined, `:` over the
  emoji by short code and `/` at the start over the room's slash
  commands. The menu lies over the composer and shows up to eight
  entries at once, the best match selected
  ([D551](architecture.md#decision-records)): a name or a user ID typed
  in full stands before one that only has the letters, and of people who
  fit equally well the one who wrote last in what the panel has loaded
  comes first. The keys above move in it, `enter`, `tab` or a click
  takes an entry, and a closing colon takes the emoji whose whole short
  code was typed (`:tada:`). An entry replaces the whole word the caret
  stands in, not only what stands before the caret
  ([D413](architecture.md#decision-records), built 2026-12-26); a comma,
  a bracket or a full stop behind the word stays, and one `undo` brings
  the old word back. An emoji is also found with letters left out
  (`:thmbup`) or one slip of the finger (`:thumsbup`), and of those that
  fit equally well the ones used most stand first
  ([D517](architecture.md#decision-records)). When the best of them is
  no near match, nothing is selected: `enter` sends the text as it
  stands, `tab` takes the first entry, and the arrow keys select one.
  What the menu completes, which bytes an entry replaces and whether a
  space follows it are the core's `completion` module's.
- **Mentions** ([D410](architecture.md#decision-records), built
  2026-12-22). A chosen person, room or `@room` is one inline token of
  the text field, drawn as a pill, deleted as a unit and kept in place
  by edits around it. What an edit does to the tokens is said by SL-6 to
  SL-9 of [verification.md](verification.md#32-the-composers-draft), and
  the field does the same: a view test holds the two to one answer over
  every edit of a draft with two mentions. What an edit that reaches
  into a mention should do is [Q176](open-questions.md#for-the-user).
  `@` on a selected message (`timeline::MentionSender`, also in its
  menu) mentions its sender. On send a mention becomes a
  `https://matrix.to/#/@user:server` link in `formatted_body`, the
  display name in `body`, and an entry in `m.mentions`
  ([spec, user and room mentions](https://spec.matrix.org/v1.19/client-server-api/#user-and-room-mentions)).
  Room-wide `@room` requires an explicit completion and sets
  `m.mentions.room`.
- **Replies.** `r` on an event sets the draft's reply target, shown
  above the input with the quoted sender; `escape` clears it. Sending
  uses matrix-sdk-ui's `Timeline::send_reply`. Reply fallbacks are not
  added
  ([spec, rich replies](https://spec.matrix.org/v1.19/client-server-api/#rich-replies)).
  Over a reply's head stands the message it answers, its sender in their
  colour and its text, on one small faint line, with a thin curve from
  the replier's avatar up to it
  ([D693](architecture.md#decision-records), built 2026-12-25). The line
  stands in a box, so that it is not taken for the sender's line below
  it (D1252, built 2027-01-01). The text keeps what of its formatting
  fits on a line: custom emoji as pictures, bold, italic and
  struck-through text, code and mentions
  ([D696](architecture.md#decision-records), built 2026-12-26). A
  spoiler in it is covered and stays so, whatever is revealed in the
  message; what the message quotes itself or folds away is left out, and
  a table or a picture is a word in brackets. Labels and snapshots give
  a covered part as "(spoiler)" and an emoji by its name. A click on it,
  or `g o`, goes to that message, in every panel that shows messages.
  Where the timeline has not loaded that message, it is looked for on
  the device and then asked of the homeserver, when the reply is on
  screen, and the quote says what came of it: deleted, not decryptable,
  from someone the account ignores, refused, or failed with a
  *Try again* button (`kyubi.panel.<view>.<p>.row.<row>.quote.retry`;
  D690, D691, built 2026-12-23).
- **Edits** (built 2026-12-22,
  [D250](architecture.md#decision-records)). `e` on an own event, or
  `up` in an empty composer, loads the event's text into the draft in
  edit mode, shown with an "editing" bar whose X cancels
  (`kyubi.panel.<view>.<p>.edit` and `.edit.cancel`). Sending calls
  `Timeline::edit`, which sends an `m.replace` with `m.new_content`
  ([spec, event replacements](https://spec.matrix.org/v1.19/client-server-api/#event-replacements)).
  An edit that changes nothing is not sent, and one emptied of its text
  asks to delete the message. `escape` cancels and restores the previous
  draft and its reply target. An edit starts from Markdown that gives
  the message's formatting again, and a message whose hidden text the
  composer could not hide again is not opened. The order `escape`
  unwinds in is SL-10 and SL-11 of
  [verification.md](verification.md#32-the-composers-draft) since
  2026-12-07, where an edit is cancelled before a reply
  ([Q176](open-questions.md#for-the-user)).
- **Typing notices** follow D11 (focused panel only) and the user's
  typing-notice setting.
- **Slash commands** ([D460 to D462](architecture.md#decision-records),
  built 2026-12-23; which there are is in
  [features-and-mscs.md](features-and-mscs.md#composer-slash-commands)).
  The composer's own and those of the feature modules active in the room
  complete like mentions. In a command the menu offers its flags at a
  `-`, the words a flag takes, people at `@` and rooms at `#`; an empty
  place opens it on `tab` alone, so `enter` behind a finished command
  runs it. Commands and flags are all listed, and the menu scrolls. A
  line under the menu (`kyubi.panel.<view>.<p>.command`) says how the
  command is written, with the part at the caret marked, and what is
  wrong with it once the caret has left the mistake. Snapshots carry it
  as the panel's `command`. `composer::StartCommand` ("Run a slash
  command" in the palette) puts the `/` in an empty composer, and
  `composer::RunCommand` runs a line given to it, for a key of one's own
  or `kyubi-ctl do composer::RunCommand '{"line":"/me waves"}'`; the
  draft stays as it is.
- **Commands of bots** ([D920](architecture.md#decision-records), built
  2026-12-25, where `labs.bots` is on; how they are typed is in
  [features-and-mscs.md](features-and-mscs.md#commands-of-bots)) stand
  below Kyubi's in the same menu, under a line with their bot's name and
  the tag "Bot", and are chosen with the same keys and clicks. An
  entry's label ends in "from the bot Gatekeeper". The line of the
  command also says what the bot wrote about the part at the caret
  (`kyubi.panel.<view>.<p>.command.about`). Of what a bot wrote
  `kyubi-ctl` shows the length alone, unless it may show texts. No label
  and no snapshot has a bot's user ID.
- **The question of `/join`, `/leave`, `/topic` and `/roomname`** stands
  in the panel, takes the focus and lists every room with what leaving
  it loses (`kyubi.panel.<view>.<p>.rooms`, context `RoomsQuestion`).
  `y` or `secondary-enter` agrees (`rooms::Confirm`), and `n` or
  `escape` closes it or stops the rest (`rooms::Cancel`); `enter` alone
  does nothing, since it was just pressed to run the command. For
  `/join` and `/leave` it has the field for a
  [reason](#invitations-and-leaving), which starts with what `--reason`
  gave; `r` or `tab` goes there. The rooms are asked for one after the
  other, and one that fails stays listed with the reason. Snapshots
  carry it as the panel's `rooms`. The commands about people open the
  moderation question ([D470](architecture.md#decision-records)); with
  `--dry-run` that has nothing to agree to, and its title says so. A dry
  run leaves its command in the composer, to be run without the flag
  (2026-12-23). No question that comes after an answer of the homeserver
  takes the keys from whoever writes on meanwhile: the command is
  refused, or, where it is under way, the status line says that it has a
  question, and `escape` in the composer goes there.
- **Drafts** ([D412](architecture.md#decision-records), built
  2026-12-22) survive their panel and restarts, sealed in the account's
  own store. There is one draft per context: every composer of one
  (account, room) or (account, room, thread) in the window shows the
  same text, mentions and reply target, as two vim windows show one
  buffer. Each composer keeps its own `TextareaState`, since one state
  cannot be drawn by two panels (it holds one layout and one IME
  anchor), and what is typed in one is written to the others at once. A
  second window does not exist yet. While the message a stored draft
  answers is looked for, or where it cannot be answered, the composer
  says so and does not send; after a failure *Try again* is there, and
  `escape` drops the reply ([D692](architecture.md#decision-records)).
  What that keeps of IME composition and undo in gpui-base's textarea is
  [Q108](open-questions.md#settled-by-a-test-or-prototype), answered by
  a prototype on 2026-12-14: a composition stays in its own composer,
  but a composer's undo history is cleared once another composer has
  changed the draft, and a write into a composing input drops its
  composition.

### The emoji picker

Built 2026-12-22 ([D411](architecture.md#decision-records)). One picker
serves the composers and reactions: a grid of every emoji by category,
with a filter over names and short codes, over the panel that asked. It
opens with `secondary-e`, the smiling face beside a composer's text
field or the composer's menu, and with `+` on a selected message, its
row button or its menu, for a reaction. In a panel too narrow for the
text field and every button, the buttons go under the field.

Context `EmojiPicker > Input`; the filter has the keys while the picker
is open.

| Keys | Action |
|---|---|
| typing | filter; a name or short code matches where it holds what was typed, or nearly does (D517) |
| the four arrows | move in the grid (`emoji_picker::SelectLeft`, `SelectRight`, `SelectUp`, `SelectDown`; the core's `grid_move`) |
| `alt-t` | the next of the six skin tones (`emoji_picker::NextTone`) |
| `secondary-e` | over a composer, turn from the emoji to the stickers and back (`emoji_picker::ToggleStickers`) |
| `enter` | take the emoji and close (`emoji_picker::Take`) |
| `shift-enter` | take it and leave the picker open, over a composer (`emoji_picker::Take {keep_open}`) |
| `ctrl-pagedown` / `ctrl-pageup` | next / previous category (`emoji_picker::NextCategory`, `PrevCategory`; `emoji_picker::ShowCategory {nth}` names one) |
| `escape` | close (`emoji_picker::Close`) |

By mouse, a click takes an emoji, one with `shift` leaves the picker
open, moving the pointer shows the emoji under it at the bottom, large
and with its name and short codes (D514), the categories are buttons,
the hand beside the filter goes to the next skin tone, and a press
outside closes. Every emoji that has skin tones is shown and taken in
the one in use, and so are those a short code completes. What was picked
last since the window opened stands first, then what the account sends
most as a reaction (D515), and common emoji fill the two rows behind it.
A reaction goes to the message the picker was opened for, though another
is selected since, with the questions a reaction asks; when the focus
goes to another panel the picker closes.

**Image packs** (built 2026-12-23,
[D511, D512](architecture.md#decision-records)). Behind the common emoji
stand those of the account's image packs, each pack under its name, and
one button among the categories leads to them. Over a composer, two tabs
at the top, "Emoji" and "Stickers", turn the picker, as `secondary-e`
does. A sticker is sent as soon as it is taken, by a click or `enter`,
as an answer to the reply target if there is one, and the draft stays.
The filter finds a picture by its short code and its description, in one
order with Unicode's emoji, which come first where both fit equally well
(D517). The foot names the pack a picture is from, and in an encrypted
room says that the picture is not encrypted. `composer::PickSticker`
("Send a sticker" in the palette and in the composer's menu) opens the
picker at the stickers. Which pictures show at all follows the media
settings, as
[below](#custom-emoji-and-stickers).

### Pasting into the composer

**Decided** ([D1331](architecture.md#decision-records)), built on
2027-01-01 (`kyubi-ui` `workspace/rich_paste.rs`,
`edit_source/pasted.rs`).

- **`secondary-v`** pastes formatted text, such as a part of a web page,
  a document or a message, as the Markdown that gives the same
  formatting when it is sent. Bold, italic, struck text, code, links,
  headings, quotes, lists, code blocks and tables are kept. Colours,
  fonts and sizes are not, and a picture leaves its description. What no
  Markdown gives is pasted as its text.
- **`secondary-shift-v`**, *Paste as plain text* in the composer's menu
  and in the palette (`composer::PastePlain`), paste the plain text. So
  do `/paste` and Vim's `p`.
- **Where it is plain anyway:** with `writing.composer.markdown` off, in
  a slash command, inside code, and in every field but a composer. Text
  copied from a code editor, whose only formatting is its colours, is
  pasted as typed.
- **Where it goes:** a single line of text goes in at the caret. A
  heading, a list, a table or several paragraphs are set apart from the
  text around them by an empty line
  ([component 223](verification.md#223-what-a-paste-puts-in)).
- **Undo** takes the whole paste back in one step. Nothing is sent by
  it, and nobody is mentioned by a name in it.
- **The source is untrusted**, and nothing in it is loaded
  ([privacy-and-security.md](privacy-and-security.md#clipboard)).

### Long messages

**Decided** ([D670](architecture.md#decision-records)), built on
2026-12-23 (`kyubi-ui` `workspace/long_message.rs`; the rules are
[verification.md §135](verification.md#135-long-messages)).

A message past the limits of `composer.long_messages`, or too long for
one Matrix event, can go as a file. Whether it does by itself, after a
question or not at all is
[a setting](configuration.md#initial-registry-outline), and what the
file is called and holds is in D670.

**The question** stands in the panel, in the place of the question that
`writing.composer.confirm_send` asks, so one send waits a panel. It says
how long the message is, not what it says. The text stays in the
composer until it is sent.

| Key, in `(Timeline \|\| ThreadPanel) && long_asking` | Button | Action |
|---|---|---|
| `enter` | *Send as a file* | `long_message::SendAsFile` |
| `alt-m` | *Send as a message*, not where it is too long for one | `long_message::SendAsMessage` |
| `alt-r` | the box *Remember my choice for this profile*, *account* or *room* | `long_message::ToggleRemember` |
| `escape` | *Cancel* | `send_as::Cancel` |

The box is empty at first. With it ticked, *Send as a file* sets
`writing.long_messages.send_as_file` to `automatic`, and
*Send as a message* sets it to `off`, for the profile, account or room
it names; the status line says so, or why it could not be saved.
*Cancel* changes nothing, whatever the box says. There is no box where
its answer would not hold: where something stronger than the room
decides ([Q960](open-questions.md#for-the-user)), in a thread while any
settings file has a value for threads, and for a message that a file
would change, since that one asks under `automatic` too. A note then
says what is lost: the text it hides, or that it is an emote or a
notice.

**`/paste`** sends a file without asking: `/paste --as rs <text>`, or
`/paste` alone, which first puts the clipboard's plain text behind the
command to be looked at, through the
[check of every paste](#the-composer). Run by its action
(`composer::RunCommand`) while the composer holds a draft or an edit, it
is refused and writes over neither. Text that begins on a line of its
own keeps its indentation, and text that begins with a dash gets the
`--` that says it is no flag.

**An edit** too long for one event is not sent, and one message for
[several rooms](#sending-to-several-rooms) that is too long for any of
them goes to none; both say why, and the text stays.

**For automation**, a timeline's and a thread's snapshot has
`long_message` (protocol 64): the question, its note, whether the
message can go as one, and whose settings would remember the answer. The
question is the `AlertDialog` `kyubi.panel.<view>.<p>.send_confirm`.

### Sending to several rooms

**Decided**
([D132, D230, D231, D232, D236](architecture.md#decision-records)),
built on 2026-12-22 (`kyubi-ui` `workspace/broadcast.rs`,
`broadcast_tree.rs` and `broadcast_view.rs`).

One message can go to several rooms at once. `secondary-shift-enter` in
a composer, *Send to several rooms…* in the composer's right-click menu
or the palette, and `/broadcast <text>` open a picker over the window.
The composer keeps its draft until the sending starts. A reply or an
edit is dropped, since it names a message of one room, and the picker
says so.

**A file** goes the same way from its [review dialog](#the-composer), by
the button *Send to several rooms…* or the same key, with its caption as
the message. What the dialog shows is what every room gets. A file with
something to confirm asks for that first, and a room whose settings
refuse what was found does not get it. The dialog closes when the
sending starts, and the composer's draft stays where it is.

**The picker** has a filter field, a tree and a summary. The tree starts
with *This window*: this tab group, what is shown, and everything open.
Below it is one node for each account of the window's profile, with its
spaces, its rooms outside spaces and its direct messages. A thread that
a panel shows stands under its room. Every row has a checkbox. A
parent's stands for everything under it that can receive. A room that
cannot is dimmed and says why, also one that is read-only for the
account ([D350](architecture.md#decision-records)); its actor refuses a
message there whatever the picker says. A room listed twice is one
checkbox, and ticking it under a second account moves it there.

**A room can be kept out** of such messages
([D237](architecture.md#decision-records)) with
`writing.several_rooms.keep_out`, in its own settings or those of an
account, or of a space for every room the space lists. Its row cannot be
ticked and says "kept out by its settings", by a space it is in, or by
another account's: a room that one account of the profile keeps out is
out for all. A tick on several rooms at once, by a flag, a key or a
parent's checkbox, passes over it, and the picker, the question and the
status bar at the end name the rooms that were passed over. When an
account of the profile does not answer in time, the message always asks
first, and the question says that a room kept out there may not be shown
as such. Forwarding to that room alone still works.

A press on a row ticks it, and a press on its triangle folds it. The
summary names each account that would send, with its number of rooms.

**Mentions** stay mentions in every room
([D236](architecture.md#decision-records)): a person is notified in the
rooms they are in and is a link in the others. The picker and the
question say how many people the message mentions and in how many rooms
`@room` may notify everyone, and the row of a room where it will not
says that.

| Keys, in the filter field | Action |
|---|---|
| `up` / `down` | previous / next row (`broadcast::SelectPrev`, `SelectNext`) |
| `tab` / `shift-tab` | tick or untick the row and go down / up (`broadcast::Toggle`, `ToggleBack`) |
| `left` / `right`, with an empty filter | fold / unfold the row (`broadcast::Fold`, `Unfold`) |
| `alt-g` / `alt-d` / `alt-o` | tick this tab group / what is shown / everything open (`broadcast::CheckRelation`) |
| `alt-a` | tick every match of the filter, or untick them (`broadcast::ToggleMatches`) |
| `alt-c` | untick everything (`broadcast::Clear`) |
| `secondary-enter` | send, or ask first (`broadcast::Send`) |
| `escape` | close without sending (`broadcast::Cancel`) |

Plain `enter` does nothing, so the key that sends one message never
sends many.

**The question** comes when more than one account would send, when a
flag picks a room of another account than the composer's, when the
message notifies somebody the picker did not say, or when a room's
`writing.composer.confirm_send` asks. The third is so after a flag and
when trying again, which show no picker, and when `@room` notifies more
rooms by now than was said. It shows the text, or the file with its
name, type, size and small picture, names every account with its number
of rooms and their names, and says what gives the accounts away as one
person's. `ctrl-enter` sends (`broadcast::Confirm`) and `escape` goes
back (`broadcast::Decline`), to the picker with its ticks or to the
composer.

**While it sends**, the [status bar](#the-status-bar) counts
("Broadcast: 5 of 9 sent") beside a *Stop* button (`space b s`), also
when the bar is hidden. When rooms were not reached, it names them, and
says why where the user can do something about it, with *Try again*
(`space b r`) and *Dismiss* (`broadcast::DismissFailed`). Trying again
follows the same rules, and sends only to those rooms. The picker draws
only the pictures that are here already; it asks no homeserver for one.

**For automation**, the window's snapshot has `broadcast`: the picker's
rows by place, kind, depth, checkbox and reason, the number of rooms of
each account by position, whether a file is sent (protocol 50), how many
rooms were passed over because they are kept out (protocol 77), and the
run's counts. It holds no name and no text. The rows'
`accessibility_id`s are `kyubi.broadcast.row.<n>`.

## Vim keys

**Design, 2026-12-23**
([D560 to D563](architecture.md#decision-records)); a preset of its own
since 2026-12-26 ([D566](architecture.md#decision-records)).
`controls.keyboard.preset = "vim"` has Vim's keys everywhere: modes in
the composer and in a message's text, and Vim's keys in lists, messages
and for windows, with the chords of
[the kyubi preset](#the-kyubi-preset) beside them. A chord that would
keep a Vim key waiting or do something else gives way.

### Modes

A composer has a mode of its own: Insert, Normal, Visual, Visual Line or
Replace. Elsewhere there is no mode: lists and messages take bare keys,
as they do in the `kyubi` preset, and a one-line field is written in as
in Insert ([Other text fields](#other-text-fields)).

- **A composer starts in Insert**, since a chat is opened to write, and
  whatever is meant to lead to writing enters Insert: `i` and `a` on the
  messages, a reply, an edit, a chat opened from the navigator to write.
  Focus that comes back in any other way finds the mode it left.
- **Insert is the ordinary field**, with its completion, its emoji and
  its input method. `ctrl-w` deletes the word before the caret, `ctrl-u`
  to the line's start, and `ctrl-r` and a register's name inserts what
  it holds before the caret; `escape` in between drops the `ctrl-r`
  alone. In the other presets on Windows and Linux `ctrl-u` attaches a
  file and `ctrl-w` closes the tab, which the buttons and the palette
  still do.
- **`enter` in Insert sends**, with `shift-enter` for a new line, as
  without Vim's keys. With `writing.composer.send_key` at `ctrl-enter`
  it starts a new line there too (D1193). **`enter` in Normal sends**,
  whatever the setting.
- **`escape`** leads from Insert and Replace to Normal, whether a
  completion menu is open or not, and closes the menu; it drops a
  command that is not complete; it leads from Visual to Normal. In
  Normal with nothing pending it cancels an edit, or else a reply, and
  otherwise does nothing: the way to the messages is up. `ctrl-c` and
  `ctrl-[` are `escape` ([Ctrl+C for Escape](#ctrlc-for-escape)).
- **After a message was sent the mode stays.**
- **The composer is the last lines of the messages' document**
  ([D566](architecture.md#decision-records)). In Normal `k` on the first
  line goes to the newest message on screen, scrolling nothing, and `j`
  on the newest message goes to the draft's first line, in Normal, where
  the caret was if it was on that line. So do the arrow keys. A count
  goes on over the edge with what is left of it: `3 k` on the second
  line leads to the second newest message, and `4 j` from there to the
  third line. A line is the text's, not the window's. A key held down
  stops at the edge, so that scrolling down does not end in the draft;
  the next press crosses. Threads have the same. Under an operator and
  in Visual, `k` stays in the text. Where the account only reads there
  is no composer, and `j` stays on the newest message.
- **A pointer** may put the caret or select at any time. In Normal the
  caret then rests on a character, and a selection made with it is a
  Visual one.
- **The mode is shown** by the caret (a bar in Insert, a block in Normal
  and Visual, an underline in Replace and while a command waits for its
  next key), and with the keys of the pending command at the left of the
  status bar. A change of mode is announced to a screen reader.

### What the keys do

The keys work on the draft's characters as they are drawn: an emoji of
several code points is one, and so is a mention. *Line* means a line of
the text, not of the window: a long one wraps and stays one.

| Keys | Meaning |
|---|---|
| `h` `l` `j` `k`, arrows, `backspace`, `space` | left, right, down, up; `j` and `k` keep the column |
| `0` `^` `$`, `home`, `end` | the line's start, its first character that is not blank, its end |
| `w` `b` `e`, `W` `B` `E` | next word, word back, end of word; the capitals part words at blanks alone |
| `g g`, `G` | first and last line, or the line a count names |
| `{` `}` | paragraph back and on |
| `f` `F` `t` `T` and a character, `;` `,` | find it in the line, or stop beside it; again, and the other way |
| `%` | the bracket that matches the next one on the line |
| `d` `c` `y` `>` `<` `g ~` `g u` `g U`, then a motion or an object | delete, change, yank, indent, outdent, swap case, lower, upper; the operator's own key again takes lines |
| `i` or `a`, then `w` `W` `"` `'` `` ` `` `(` `)` `b` `[` `]` `{` `}` `B` `<` `>` | inside or around a word, a quotation, brackets |
| `x` `X` `D` `C` `s` `S` `Y` | `d l`, `d h`, `d $`, `c $`, `c l`, `c c`, `y y` |
| `i` `a` `I` `A` `o` `O` | to Insert: here, after, at the first character, at the end, on a new line below or above |
| `r` and a character, `R` | replace, Replace mode |
| `~` `J` | swap case and move on; join lines |
| `p` `P`, `"` and a register's name | put after or before; the register for the next command |
| `v` `V`, `o`, and an operator, `x` `s` `r` `u` `U` `~` `J` `p` `P` or an object | Visual and Visual Line; the other end |
| `u` `ctrl-r` `.` | undo, redo, again |
| `:` `/` | the command palette; search in the room |
| a count | before a command, and before a motion after its operator; the two are multiplied; at most 9,999 |

Every other key that is not bound does nothing in Normal and Visual, and
never reaches the text field.

The rules, where Vim has a choice or a quirk. A prototype was compared
with Vim 9.1 on random texts and commands (2026-12-23), and what follows
is what it does unless
[listed as different](#where-kyubi-differs-from-vim).

- **Words.** Letters, digits and `_` make one kind of word; characters
  of other scripts are parted by script (Han, Hiragana, Katakana,
  Hangul); an emoji and a mention are words of their own kind;
  punctuation is another. An empty line is a word for `w` and `b` and
  not for `e`. With no word left, `w` and `e` go to the end of the text
  and `b` to its start.
- **A caret in Normal rests on a character**, or on an empty line. In
  Visual it may stand on a line's break: `v $` and `v l` at the end take
  it in, and so may `j` and `k`.
- **What a motion takes under an operator.** `h l 0 ^ w b { F T` take
  the text up to where they lead and not the character there;
  `e $ % f t` take that character too; `j k g g G` take whole lines. `}`
  stops before the empty line, or takes the text to its end where there
  is none.
- **`w` under an operator stays in the line** where its last word ends
  it: the text to the line's end is taken and not the break. On an empty
  line it takes the line.
- **`c w` on a word is `c e`**, but does not leave a word whose last
  character the caret is on.
- **Whole lines instead.** Text up to the start of a later line gives up
  the last break, and is whole lines if it begins at or before its
  line's first character that is not blank. So is what `d` with a motion
  takes over several lines, if it begins there and nothing but blanks is
  left behind it.
- **Lines** are deleted with one break, the one after them, or for the
  last lines the one before. The caret goes to the first character that
  is not blank of the line that took their place, or of the last one.
  Changed lines leave one empty line.
- **`p`** puts characters after the caret and lines below. The caret
  ends on the last character put, on the first if there is a break among
  them, or at the first character that is not blank of lines. In Visual
  it takes the place of the selection, whose text goes to the unnamed
  register with `p` and nowhere with `P`. Lines put into a line part it.
- **`J`** joins the line with the next, or as many as the count says: it
  drops the blanks at the start of each and puts one space between,
  unless the text ends in a blank already, the next line is empty or
  begins with `)`, or nothing stands before it. The caret stands where
  the last two met.
- **`>` and `<`** add and take two spaces; an empty line gets none. In
  Visual the count says how often, at most 20 times.
- **`r`** with a count needs as many characters in the line, or does
  nothing. `r enter` puts one break in place of them. In Visual it
  replaces every character but breaks, and `r enter` does nothing.
- **`;` after `t`** passes the character it stands before.
- **The caret after `g ~`, `g u` and `g U`** goes to the start of what
  they took; after whole lines named by the operator's own key, to the
  first character of the first that is not blank. A yank or a change of
  case in Visual Line leaves it at the start of the first line.
- **`h` or `l` that cannot move** changes nothing, the kept column
  included.

#### Where Kyubi differs from Vim

- **A count greater than what there is** takes what there is. Vim
  refuses some of these.
- **Quotations** are paired from the line's start. An object means the
  pair the caret is in, or else the next one on the line. `%` pays no
  heed to quotation marks.
- **Bracket objects** mean the brackets around the caret and never look
  further on; inside means all that is between the two, breaks included.
- **Word objects** stay in the line, and `a w` on blanks with no word
  after them does nothing. A count before an object is ignored, and an
  object in Visual takes the place of the selection.
- **`J` over an empty line** behind a line that ends in a blank adds no
  second space.
- **`space` and `backspace`** stay in the line.
- **The caret** after `g u u` and its like, and after a yank in Visual
  Line, goes where [the rules](#what-the-keys-do) say, also where Vim
  leaves it in the indentation or in its line.
- **An empty yank or change** leaves the registers as they were, and
  putting an empty register does nothing.
- **Undo** goes back to where the caret stood before the change.
- **`.`** after a Visual command repeats it on as many lines, or on as
  many characters of one line, and does nothing after one over parts of
  several lines, after a put in Visual or after `R`.
- **Not there**: macros, marks, blocks (`ctrl-v`), `:s` and the other
  commands on text, `g j` and `g k`, `g e`, `g v`, `g i`, paragraph and
  sentence objects, a count before `i` or `o`, registers of numbers past
  `0`, and capital registers, which add. [TODO.md](../TODO.md) lists
  them.

### Registers, undo and the clipboard

- **Registers are an account's.** The composers of one account share
  them; no other account sees them, and they go when the account does.
  They are in memory alone. A mention stays one when it is put.
- **Which register.** Without a name, a yank goes to the unnamed
  register, to `0` and to the clipboard; a delete, a change and what `p`
  replaces go to the unnamed register alone. With a name `a` to `z`,
  text goes there and to the unnamed one. `"+` and `"*` are the
  clipboard, and what goes there goes to the unnamed register too; `"_`
  keeps nothing. The register `p` is given is read and never written.
- **What is deleted never goes to the clipboard** unless `"+` says so: a
  clipboard history or another program would keep it.
- **`p` without a name** puts what the clipboard holds if it changed
  since the unnamed register was last written, and else the unnamed
  register. Text copied in another program is thus put without `"+`.
- **The clipboard is read** at a put, and at a yank or a delete, to tell
  later whether it changed since; the repeats of a key held down do not
  read it again. Its text is not kept, only a hash of it.
- **Text that comes from the clipboard** is asked about like any paste
  (D351), and a copy is refused where copies are (D156).
- **Undo** takes back one command, or all that was typed between
  entering Insert and leaving it. At most 100 steps are kept, and none
  past the sending of the message. What another part of Kyubi does to
  the draft (a completion, an emoji) counts as typing in Insert, and is
  a step of its own in Normal.

### Lists, messages and windows

Outside text:

- **A count** before a key that moves (`j`, `k`, `ctrl-d`, `ctrl-u`,
  `g T`, `ctrl-o`, `ctrl-i`) repeats it, at most 500 times, and `3 g t`
  goes to the third tab, as in Vim. Digits therefore no longer add a
  reaction or choose an account in the navigator. Where a view has its
  own use for a digit, that stays: the levels of the log view and the
  actual size in the media viewer. The count is shown in the status bar,
  and any other key drops it, as a press of a mouse button does.
- **On a message**, `r` picks a reaction and `R` replies, as in the
  Matrix client matui and in concord; `d d` deletes, and asks first; `v`
  and `V` open the message's text in Normal mode, read-only, where every
  motion, object and yank works and nothing can be changed, undone or
  sent. `escape` closes it, `enter` copies the selection and closes it.
- **The reactions that `l`, `h` and `d` send at once are off**: in Vim
  these keys move or wait, and what they would do here is seen by
  others.
- **Windows** are `ctrl-w` and a key, in Normal mode in the composer
  too, as in the table of [TabGroup](#tabgroup). In the composer a key
  that means nothing behind `ctrl-w` is dropped with it, as in Vim: it
  sends and changes nothing. `ctrl-o` and `ctrl-i` go back and on. `f`
  and `F` label what can be pressed.
- **`space`** leads the sequences of the tables above, outside text.
- **`:`** opens the command palette, in the composer's Normal mode too,
  where Vim's names stand for what they mean and come first: `q` (close
  the tab), `qa` (quit), `vs`, `sp`, `on`, `tabonly`, `tabnew`, `e` and
  `b` (go to a room or view), `set` (settings), and their longer and
  shorter forms.
- **`secondary-w`** closes nothing on Windows and Linux: it is `ctrl-w`.
  `ctrl-w q` closes.

### Other text fields

Filters, searches, dialogs and forms have one line and no modes: one
writes in them as in Insert, and they are left as Insert is
([D567](architecture.md#decision-records)).

- **`ctrl-w`** deletes the word before the caret and **`ctrl-u`** all
  before it, as in Vim's Insert.
- **`escape`**, `ctrl-c` or `ctrl-[` leads out of the field, to the list
  or panel it belongs to. There `ctrl-w` leads the window keys, `:` the
  palette, and `/`, `i` or `a` goes back to the field. The panel of a
  new tab has such a list too: `j` and `k` choose, `enter` or `o` opens.
- **No field keeps the keyboard.** The workspace walk presses `escape` a
  few times wherever it ended and then expects `ctrl-w` to lead.

### Remapping

`modal=vim` and `vim_mode=normal`, `insert`, `visual`, `visual_line`,
`replace` or `waiting` (for the character `f`, `r` or `"` needs) stand
in the key context beside `Composer` and `MessageText`. Any binding wins
over the modes. `vim::Press { "keys": "d d" }` does what the keys do, so
that `j k` in `vim_mode == insert` can be
`vim::Press { "keys": "escape" }`; it is also how the palette and
`kyubi-ctl do` reach them. Of several keys, those behind one that led
out of the field, to the messages, a question or the palette, are
dropped.

### Prior art

Read on 2026-12-23, none run: iamb (commit `c297c79`), siggy 1.8.0,
vimgram 0.2.3, concord 2.2.11, matui, and weechat's vimode.

- **Taken**: the message as a read-only text with motions and yanks
  (iamb, there the whole timeline); `k` from the first line of the draft
  to the messages (iamb), and since 2026-12-26 `j` from the newest
  message into the draft (iamb); `enter` sends from Insert (iamb, siggy,
  vimgram); `r` and `R` (matui, concord); `d d` (siggy); keys that are
  not complete are shown (siggy); `d`, `g` and `o` never do anything
  alone, which siggy had to mend.
- **Not taken**: the timeline as one text buffer (iamb), since Kyubi
  selects messages, and a cursor inside a picture or a poll means
  nothing; replying by entering Insert on a message (iamb, off there by
  default), which makes a reply nobody asked for; one mode for the whole
  window (siggy, vimgram), which several composers rule out.

## The status bar

**Decided** ([D420](architecture.md#decision-records)); the timings, the
count of accounts and what is said when are **proposed** there. Drawn by
`kyubi-ui`'s `workspace/status_bar.rs`; its rules are
`kyubi_core::status_bar`
([verification.md §109](verification.md#109-the-status-bar)).

The bar is the strip at the window's foot. "The status line" in these
documents is the message in it, the text an action leaves.

| Part | Shows | A click | Key |
|---|---|---|---|
| View | the focused view's name in the accent | opens the panel's menu | `context_menu::Open` |
| Place | the room and the account that acts in it | shows the room in the room list | `navigator::RevealFocused` |
| Message, in the place's and the keys' stead | what the last action said, with an icon when it was refused or failed | dismisses it | `status_bar::Dismiss`, in the palette |
| Keys | up to three keys that lead on from where the keyboard is, and the word for each | does what the key does | the key |
| A message to several rooms, while it is sent or when rooms were not reached | how far it is, or the rooms ([Sending to several rooms](#sending-to-several-rooms)) | its buttons: stop, try again, dismiss | `broadcast::Stop`, `RetryFailed`, `DismissFailed` |
| Privacy, while a finding of high severity is open | how many are | opens [the privacy dashboard](#the-privacy-dashboard) | `privacy::OpenDashboard` |
| Do not disturb | that it is on | ends it | `notifications::DoNotDisturb` |
| Log | a scroll, and how many warnings and errors nobody has seen yet ([D814](architecture.md#decision-records)), in the danger colour behind an exclamation mark with an error among them | shows the [log viewer](#logviewer), or hides its dock while it is shown | `workspace::ToggleLog` |
| Tasks | how many go on, and a warning sign once one ended with a part not done, until the view was on screen | shows the [tasks](#tasks), or hides their dock while they are shown | `tasks::Toggle` |
| Inbox | how many rooms and invitations wait in [the inbox](#the-inbox), in the mention colour where one mentions the user | shows the inbox, or hides its dock while it is shown | `notifications::ToggleInbox` |
| Accounts | each account's avatar; its route once one account's is not direct; its state while it does not sync | opens the account's menu | `workspace::OpenAccountManager` |

- **How long a message stays.** 60 ms for each character, at least 6 s
  and at most 20 s. The time runs while the window is active and starts
  again when it becomes active. A failure has no time limit, and neither
  has any message with `interface.status_bar.keep_messages`. A message
  that leaves uncovers the notice it stood before, whose own time then
  starts. The next action that succeeds still clears it at once, as
  before.
- **A refusal's words.** The warning sign says that something was not
  done, so the text beside it is the reason alone, as a sentence: "Write
  the message first", not "Refused: write the message first" (since
  2026-12-23). A screen reader and automation still get "Refused:",
  because they do not see the sign.
- **Which keys.** Those of the place the keyboard is in: `write` and
  `reply` (with a message selected) on a timeline's rows, `send` and
  `messages` in a composer, `open` and `filter` in the navigator, `open`
  in a list of threads (with one selected), `write` in a thread, and
  `hints` everywhere. An action no key reaches there is left out.
- **The view's name** is the list's while a room's members or threads
  have the keys.
- **An account's words.** Connecting, waiting for Tor and paused are
  muted. Offline, sync error, locked, unsupported server, sign in again,
  signed out and stopped are in the warning colour. Nobody needs a
  colour to tell: a syncing account has no word but its route.
- **The inbox's and the log's buttons** show a view and put it away
  again ([D436](architecture.md#decision-records)). Where the bottom
  dock is hidden or shows something else, a press brings the view to the
  front and gives it the keyboard. Where the view is on screen in a
  dock, the button has a ground of its own, and a press hides that dock;
  one that hides itself is left instead. In the centre a press only goes
  to the view. The tooltip has the key that does the same: the toggle's,
  or while the view is not shown the one that opens it (D813).
- **The log's count** goes on from the start of the run and ends when a
  log panel is on screen, in any window. The button's name and tooltip
  say it in words: "Log, 2 errors and 3 warnings not seen yet".
- **A right click** on the bar offers to hide the keys, the log's
  button, the accounts or the bar, and to keep messages until they are
  dismissed. The same are palette entries (`status_bar::Toggle`) and
  settings
  (`appearance.status_bar.{shown,keys,log,accounts,keep_messages}`).
- **In a narrow window** the keys go first, whole ones at a time, then
  the user ID is cut, then the room's name. The view, "Do not disturb",
  the log, the tasks, the inbox and the accounts stay.
- **The tasks' button** shows and hides its view as those of the inbox
  and the log do. A right click on the bar offers to hide it too
  (`interface.status_bar.tasks`).

## Themes and appearance

R3: light and dark themes, following the system by default.

### Appearance setting

`mode` is read when a window opens and after every settings write. It
says which of the theme's schemes is drawn; `theme` says which theme
([configuration.md](configuration.md)):

```toml
[appearance.colours]
mode = "system"          # "system" | "light" | "dark"; default "system"
theme = "kyubi"          # a bundled theme or a folder of <config>/themes
```

The default is `system`, so R3 holds with no configuration.
gpui-component's `Theme` is an app-wide `Global` with
`ThemeMode::{Light, Dark}` and no system variant (gpui-component 0.11.0
`src/theme/mod.rs`). `appearance.colours.mode` has max scope `profile`
([D145](architecture.md#decision-records)), and a window applies its own
profile's. kyubi's own colours are each window's, but the components
follow the window that applied its mode last, until
[Q424](open-questions.md#settled-by-a-test-or-prototype)'s test says how
two windows of different modes are drawn.

### Following the OS

The decision is a `kyubi-core` function over two enums (D15): the
setting `system | light | dark` and the OS appearance `light | dark` in,
the theme mode out. `kyubi-ui` converts GPUI's `WindowAppearance`
(`Light`, `VibrantLight`, `Dark`, `VibrantDark`) into the core's enum,
mapping the vibrant variants as gpui-component's
`From<WindowAppearance> for ThemeMode` does (gpui-component 0.11.0
`src/theme/mod.rs`).

The `Workspace` entity of every window subscribes with
`cx.observe_window_appearance(window, …)`. The callback does one thing:
it calls a workspace method, `on_os_appearance(os, window, cx)`, with
`window.appearance()`. The method asks the core for the mode and applies
it to gpui-component's global `Theme`. The callback reads the window's
appearance rather than the app-level value because of a Linux bug
(gpui-kit issue #104, cited in the gpui-component 0.11.0 source, where
`Theme::sync_system_appearance(Some(window), cx)` does the same). All
windows write the same global, so the last callback wins. A window
opened later reads `window.appearance()` once at creation.
gpui-component does not subscribe to appearance changes itself
([research/gpui.md](research/gpui.md) §5), so without this code kyubi
would keep its startup theme.

How GPUI learns of the change on each platform:

| Platform | Mechanism | Evidence |
|---|---|---|
| Windows | Handles `WM_SETTINGCHANGE` whose parameter is `"ImmersiveColorSet"`, re-reads the system appearance, fires the appearance callback, and calls `configure_dwm_dark_mode` for the native title bar | read in `gpui-pre-windows` 0.3.14 `src/events.rs`, `src/util.rs` |
| Linux | Reads `ColorScheme` from the XDG Settings portal through `ashpd` and receives change events | [research/gpui.md](research/gpui.md) §5 (Zed main) |
| macOS | GPUI's macOS backend reports the window's effective appearance | not read for this document; covered by the appearance test below |

### Forcing light or dark, and the Windows title bar

`App::set_window_appearance(Option<WindowAppearance>)` forces the native
chrome. In `gpui-pre` 0.3.14 the platform trait's default implementation
is empty, and the documentation says it is a no-op except on macOS,
where it sets `NSApplication.appearance` and windows stop tracking the
system until `None` is passed (`src/app.rs`, `src/platform.rs`).

On Windows, GPUI calls `configure_dwm_dark_mode(hwnd, appearance)` at
window creation and on every system change, always with the *system*
appearance (`gpui-pre-windows` 0.3.14 `src/window.rs`, `src/events.rs`).
A user who forces `dark` on a light Windows desktop would get a dark
window under a light native title bar.

**Proposed:**

- On macOS, `mode = light|dark` calls `set_window_appearance(Some(…))`,
  and `mode = system` calls it with `None`.
- On Windows and macOS, kyubi draws its own title bar: windows open with
  `TitlebarOptions { appears_transparent: true, .. }`, and
  gpui-component's `TitleBar` draws the caption in theme colours. The
  native caption's colour then no longer matters. Since 2026-12-22 kyubi
  draws the minimize, maximize and close buttons in it itself
  (`workspace/window_buttons.rs`), so that they follow the interface
  zoom; macOS draws its own, at one size.
- On Linux, every window of kyubi's asks for client-side decorations
  (`WindowDecorations::Client`, built 2027-01-01, B1581; GPUI asks for
  the system's where a window says nothing). Kyubi then draws the bar,
  its buttons, the shadow and the edges that resize the window. GPUI
  keeps the system's frame on an X11 desktop without a compositor, or
  whose window manager doesn't know `_GTK_FRAME_EXTENTS`: there the
  system's title bar stays above kyubi's bar, which has no window
  buttons then.

### Interface zoom

*Built 2026-12-21* ([D170](architecture.md#decision-records)).
`appearance.size.zoom` is a percentage from 50 to 300. The window's text
size is 16 logical pixels times it, and text, icons, avatars, spacing,
rows, docks, the frame and the window's own buttons in it are measured
in that text size, so they grow and shrink together. One-pixel lines
stay one pixel. The display's own scale factor applies on top, and so
does the
[system's text size](#what-the-system-asks-for).

- `secondary-+` (or `secondary-=`) goes to the next larger of 50, 60,
  70, 80, 90, 100, 110, 125, 150, 175, 200, 250 and 300, `secondary--`
  to the next smaller. The status line names the new zoom, or says that
  it is the largest or smallest already.
- Scrolling with `secondary` held does the same, a step for each notch
  of the wheel, wherever the pointer is, over an open image too
  (*built 2026-12-23*, [D862](architecture.md#decision-records)).
  `controls.mouse.wheel_zoom` turns that off.
- A press changes the zoom where it is set (*built 2027-01-01*,
  [D1311](architecture.md#decision-records)): in the application's
  settings, so that every profile follows, or in the profile that has
  its own, which the status line then says. `secondary-0` takes a
  profile's own zoom away, so that it follows again, and where none has
  one it makes the application's 100. A profile gets its own in the
  settings. While a policy, a command line flag or the session holds the
  zoom, a press changes and writes nothing, and the status line says
  what holds it.
- Pictures are resized for the exact device pixels they cover at each
  zoom, window size and display scale (D143), so they stay smooth.
- The timeline keeps its place: its rows are measured again at the new
  size.

### What the system asks for

*Built 2027-01-01* ([D1220](architecture.md#decision-records)). A
system's settings have wishes that hold for every program. Kyubi follows
each of them, and `appearance.accessibility` can refuse or force each
([configuration.md](configuration.md#initial-registry-outline)). An open
window changes at once on Linux, and on Windows and macOS when it comes
forward again, which it does after a visit to the settings.

| Wish | Windows | macOS | GNOME, KDE and others |
|---|---|---|---|
| Less motion | Animation effects | Reduce motion | the portal's `reduced-motion`, GNOME's `enable-animations`, KDE's `AnimationDurationFactor` |
| Less transparency | Transparency effects | Reduce transparency | no such setting |
| Text size | Text size, 100 to 225 percent | none for every program | GNOME's `text-scaling-factor`; KDE scales the display |
| Scroll bars | Always show scrollbars | Show scroll bars | as GPUI reads it |
| More than colour | none for every program | Differentiate without colour | GNOME's `show-status-shapes` |
| Contrast | Contrast themes | Increase contrast | the portal's `contrast`; see [High contrast](#high-contrast) |

- **Less motion**: the wheel and jumps don't glide, the network map
  stands still, and animated pictures wait for a press.
- **Less transparency**: a theme's effect, see-through menus and grain
  give way. An effect or an opacity of the user's own still counts, but
  not against `reduce_transparency = on`, which leaves nothing that
  shows through and no picture.
- **Text size** multiplies the [zoom](#interface-zoom), so everything
  grows and not the text alone. The zoom keys still change the zoom.
- **`system` as a font** (`appearance.fonts.interface`, `.code`) is the
  one the desktop uses itself: what GNOME's or KDE's settings name, or
  Segoe UI and Cascadia Mono on Windows, San Francisco and SF Mono or
  Menlo on macOS. Where none is installed, Kyubi's own is drawn.

**Messages can have a font of their own**, `appearance.fonts.messages`,
which also draws the field they are written in. It is the interface's
until one is named. What stands on a line with a name, as the quote
above a reply and the previews in lists do, keeps the interface's font
([D1212](architecture.md#decision-records)).

### Theme files and tokens

*Built 2026-12-25 for colours, and 2026-12-26 for shape, icons, fonts
and the window*
([D880 to D888, D1000 to D1009](architecture.md#decision-records)), as
planned in [plans/runtime-theming.md](plans/runtime-theming.md).

A theme is a folder with a `theme.toml`, `theme.jsonc` or `theme.yaml`:
Kyubi's own are in `crates/kyubi-ui/assets/themes/`, the user's in
`<config>/themes/<id>/`. The folder's name is the theme's ID, up to 32
lowercase letters, digits, `-` and `_`. A user's folder with the ID of a
bundled theme is used in its place. The file has:

| Part | What it holds |
|---|---|
| `name`, `description`, `author`, `licence` | What the pickers show |
| `extends` | The theme that gives every value this one leaves out; Kyubi's own where it names none |
| `[palette]` | Colours by name, which the schemes may use |
| `[light]`, `[dark]`, `[light_high_contrast]`, `[dark_high_contrast]` | The tokens below for each scheme, and `identity`, 1 to 24 colours for people, rooms and spaces |
| `[identity]` | How the identity colours grow into more: `grow`, `lightness_band`, `chroma_band`, `gap`, in OKLab |
| `[shape]` | `corners`, `panel_corners`, `round_people`, `spacing`, `gaps`, `message_cards`, `message_gaps`, `lines`, `focus_line`, `shadows`, `panel_shadows`, `raised`, `focus_mark`, as the settings `appearance.shape.*` and `interface.panels.focus_mark` have them |
| `[from]` | `light_colours`, `dark_colours`, `shape`, `fonts`, `icons`, `window`, each the ID of a theme that gives what this one leaves out of that part, before the theme it extends does; `""` takes the part from nobody, whatever that one says ([D1210](architecture.md#decision-records)) |
| `[fonts]` | `interface`, `messages` and `code`, each the name of a folder in the theme's `fonts/`, or of a font on the system; `messages` is `interface`, the interface's own, where it is left out |
| `[icons]` | `lines`, the thickness of the icons in percent, and `emoji`, the emoji style |
| `[window]` | `effect`, `opacity`, `navigator_opacity`, `messages_opacity`, `cards_opacity`, `overlays_opacity`, `keep_readable`, `in_high_contrast`, `grain`, `picture`, `picture_fit`, `controls_style`, `controls_placement`, `header_merge`, `show_app_name`, as the settings `appearance.window.*` have them |
| `[platform.windows]`, `.macos`, `.gnome`, `.kde`, `.linux` | What is different on one system: another `extends`, and any of the schemes and parts above, as `[platform.kde.dark]` or `[platform.macos.window]` |
| `icons/<name>.svg`, beside the file | Icons in the place of Kyubi's own, by the names of the files in `crates/kyubi-ui/assets/icons` |
| `fonts/<name>/`, beside the file | One font: a file for each weight and slant, each `.ttf`, `.otf`, `.woff` or `.woff2` |
| `images/`, beside the file | The picture that `window.picture` names: PNG, JPEG, WebP or GIF, up to 32 MiB |

A colour is `"#rrggbb"`, `"#rgb"`, `"oklch(L C H)"` or a name from the
palette. An OKLCH colour a screen cannot show loses chroma until it can.
Since 2027-01-01 it can also be made from others when it is drawn
([D1221](architecture.md#decision-records)):

- `"system(accent, #0a64bd)"` is a colour of the system's, and the one
  after the comma where the system has none. Without that one the next
  theme's colour is taken.
- `"mix(accent, #ffffff, 16%)"` is the second colour with 16% of the
  first laid over it.
- Each can stand in the other and in the palette, up to eight deep.

| Of the system's | Windows | macOS | GNOME | KDE |
|---|---|---|---|---|
| `accent` | yes | yes | yes | yes |
| `accent-light-1` to `-3`, `accent-dark-1` to `-3` | yes | `accent` | `accent` | `accent` |
| `text`, `text-muted`, `text-disabled`, `link`, `window`, `surface`, `border`, `divider`, `highlight`, `on-highlight`, `button`, `on-button`, `danger`, `warning`, `success`, `sidebar`, `header`, `header-inactive` | with a contrast theme, as far as Windows has them | as far as macOS has them | no | as far as the colour scheme has them |

A `no` in the table, and a colour that one system lacks, is the theme's
own after the comma. All of them are made readable where they are drawn,
but for those of a Windows contrast theme, which the user chose to be
able to read. `appearance.colours.system` turns them off, or gives every
theme the accent colour. In high contrast only a contrast theme's count,
unless `in_high_contrast` is on.

**What differs between systems (D1221).** A table under `[platform]`
comes before the rest of the theme on its system. `linux` is for every
desktop of Linux and FreeBSD, and `gnome` and `kde` come before it. The
theme editor writes a colour where the theme has it, which can be such a
table.

**Edges, tabs and the window's buttons (D1223).** What a theme can shape
since 2027-01-01, each also a setting of the user's. Kyubi's own theme
has the first value of each.

In a theme's file `[shape]` takes, beside those named above,
`panel_borders`, `card_borders`, `card_padding`, `navigator_style`,
`selection_style`, `focus_line_double`, `window_bar_line`, `tab_style`,
`tab_close_side`, `dim_style`, `dim_strength` and `dialog_shade`.

| Setting | Values | What it does |
|---|---|---|
| `shape.panel_borders`, `shape.card_borders` | `hairline`, `none`, `solid` | The line round a panel that has a gap round it, and round a message's card. The frame that marks the focus stays. In high contrast a theme's `none` is a faint line, and the user's own is none |
| `shape.navigator_style` | `panel`, `embedded`, `floating` | The navigator alone beside the centre: as other panels, on the window itself, or on a card of its own |
| `shape.selection_style` | `fill`, `bar`, `pill`, `outline` | How the chosen row of a list is marked. Every one keeps the fill |
| `shape.tab_style` | `kyubi`, `fluent`, `macos`, `adwaita`, `breeze` | The look of tabs. The last four are drawn after Windows 11, macOS, GNOME and KDE |
| `shape.tab_close_side` | `auto`, `left`, `right` | Where a tab's button to close it is; `auto` is where its look has it, at the left for `macos` |
| `shape.dim_style`, `shape.dim_strength` | `fade`, `shade`; 0 to 80 | How `focus_mark = "dim"` dims: towards the panel's colour, or with black |
| `shape.dialog_shade` | 0 to 80 | Black behind a dialog, in percent |
| `window.controls_style` | `theme`, `system`, `fluent`, `macos`, `adwaita`, `breeze` | The look of the window's buttons; `system` is that of the system Kyubi runs on |
| `window.controls_placement` | `system`, `left`, `right`, `none` | Where they are. With `none` the window closes by its keys, by the menu of Kyubi's mark and by the system's own ways |
| `window.header_merge` | `separate`, `unified` | With `unified` the header of a room that is alone in the centre stands in the window's bar, where that has room |
| `window.frame` | `integrated`, `system` | The user's alone, no theme's: `system` has a title bar of the system's above Kyubi's own. On Windows and macOS it counts from the next start |

On macOS the system's own three lights stay, unless another look or the
right end is asked for.

| Token group | Tokens |
|---|---|
| Surfaces | `background`, `surface`, `surface_raised`, `overlay`, `border`, `divider` |
| Text | `text`, `text_muted`, `text_disabled`, `link`, `code_background` |
| State | `accent`, `on_accent` (text on `accent` and `highlight_badge`; D91), `focus_ring`, `selection`, `hover`, `danger`, `warning`, `success` |
| Matrix | `mention_highlight`, `unread_badge`, `highlight_badge`, `own_message`, `spoiler` |
| Hints | `hint_label_background`, `hint_label_text` |

**Which value wins.** For each token: the user's own colour
(`appearance.custom.<scheme>.<token>`), then the theme the part is taken
from (`appearance.from.light_colours` or `.dark_colours`, where set)
with what that extends, then the chosen theme
(`appearance.colours.theme`) with what that extends, then Kyubi's own.
So the light colours of one theme go with the dark ones of another. What
a theme gives of shape, fonts and icons takes the place of a setting's
default, so the user's own setting wins over it, and
`appearance.from.shape`, `.fonts`, `.icons` and `.window` take each from
another theme (D886). A theme says the same for itself in `[from]`, and
takes along what the other theme takes (D1210).

**A see-through window (D884, D1000, D1008, D1222).** `effect` is
`solid`, a material by its maker's name, `blur`, or `clear`, which
leaves what is behind as it is. The materials are `mica`, `mica-alt`
(the wallpaper's colours, more strongly tinted in the second) and
`acrylic` (a blur) of Windows 11, and `vibrancy` and `liquid-glass` of
macOS. Each is drawn as the nearest thing the system has: a blur stands
in for Mica outside Windows 11, and Mica for Apple's two on it. Liquid
Glass is what vibrancy is until Kyubi can draw it. The settings editor
says so beside the setting, as it says what else keeps an effect away.
Each part has an opacity in percent: `opacity` is that of the window bar
and the status bar, and `navigator_opacity`, `messages_opacity` (every
other panel) and `cards_opacity` (fields, cards, code and marked rows)
are numbers of their own or `auto`. By default the bars and the
navigator let something through, and messages and cards are solid. Gaps
between panels change none of that, and are as see-through as the bars.
Kyubi covers more than the opacity says where text could not be read
over what is behind, until the theme or the user turns `keep_readable`
off.

What decides whether anything shows through:

- In high contrast nothing does, unless the theme or the user sets
  `in_high_contrast`. Text then has 7:1.

- Where the system's own transparency is off, a theme's effect gives way
  and one the user chose stays. Windows itself then draws one colour for
  Mica and Acrylic; `clear` is drawn.

- `blur` needs a system that can: not X11, nor a Wayland compositor
  without `ext-background-effect-v1` or KDE's older protocol. `clear`
  needs a compositor on X11, and nothing elsewhere.

- Text is drawn without subpixel smoothing in such a window, which
  `gpui` 0.3.0 decides.

**Menus over the messages (D1133).** `overlays_opacity` is that of
menus, dialogs, tooltips and a dock that lies over the centre. They are
solid until the theme or the user gives a number, and then something
shows through them in a solid window too: Kyubi's own messages. GPUI
can't blur those, so text under a menu stays sharp. A theme's number
gives way to high contrast and to the system's setting as its effect
does, and `keep_readable` covers more where text needs it.

**Without outlines (D1133).** `lines = 0` draws no outlines and no lines
between panels. The field that has the keys keeps an outline of at least
one pixel until `focus_line` is 0 as well; then its caret alone tells. A
tick box and the mark of the chosen one of several always have a line.

**A picture behind the window (D1004).** `picture` lies behind
everything, the messages too, and the window is solid with it. Kyubi
covers it by the `opacity`, and by more where text or a name would not
be read on the darkest or the lightest shade the picture has: a faint
pattern near the theme's own surface stays as it was made, and a photo
is toned down. Fields, cards, code and marked rows are solid until
`cards_opacity` says otherwise, and all that opens over the window until
`overlays_opacity` does. In high contrast there is a picture only with
`in_high_contrast`. In the gaps between panels it is bare. Only the
locked-down process looks into the file (D850), and the status bar says
why one can't be shown. The theme editor chooses the picture in the
system's dialog, and saving copies it into the theme as
`images/background`, uncleaned, which the editor says. On Windows a
picture on another computer (`\\host\share`) is refused, and a theme
with a link to one is not listed (D1007).

**Fonts that a theme brings (D1006).** `interface = "house"` is the
folder `fonts/house/` of the theme the fonts are taken from, and only
then a font of that name on the system. It holds up to 16 files and 64
MiB, one file for each weight and slant; a licence beside them is passed
over, and a collection (`.ttc`) isn't taken. Kyubi asks before it uses
them, in a strip above the status bar that takes the keys from nobody
and is gone once it is answered: "Use the theme's"
(`appearance::UseThemeFonts`) or "Keep Kyubi's own"
(`appearance::KeepOwnFonts`), with the mouse, by a hint or in the
palette. Until then, and after a no, Kyubi's own fonts are drawn. The
answer is for those very files: others in the same folder are asked
about again. Both actions also work later and take the other answer
back. After a yes the locked-down process cleans each file (D1005), and
one that can't be cleaned leaves the whole font out, which the status
bar says. The window that asks for the passphrase is drawn in Kyubi's
own fonts.

**A mistake costs one value.** A colour that cannot be read, a token
that does not exist or a cycle of `extends` is told in the status bar
when the theme is chosen or read again, the first one with its line and
the number of the others, and the next value in the line above is used.
A file that cannot be parsed after an edit leaves its last good version
in use until Kyubi closes. A saved file is read at once, a picture, an
icon and a font of the theme as well as its `theme.toml`
([Watching files](configuration.md#watching-files)). The picture before
stays until the new one is decoded, and also if that is none. A font
whose files changed is asked about again. A picture that the user chose
from elsewhere is not watched; "Read your themes again"
(`appearance::ReloadThemes`) reads that one too. A file has at most 256
KiB, and at most 256 of the user's themes are read.

**No theme can hide a warning (D885).** The marks for encryption and
verification are in Kyubi's own colours whatever the theme. The core
(`kyubi_core::theme_lookup`, component 156 of
[verification.md](verification.md))
moves each lighter or darker until it has 4.5:1 on what it is drawn on,
7:1 in high contrast. Where a mark is drawn on several surfaces and no
colour serves all of them, it gets a small ground of its own. The lock,
the shield and the key are Kyubi's own drawings too (D887). Matrix IDs,
addresses, keys and times are drawn in the code font, which a theme or
the user may change (D1009): take it from `theme::fonts::code()`.

**Cards that float (D1008).** With `gaps` each panel is a card, whose
corners `panel_corners` rounds (`auto`: a little more than buttons) and
under which `panel_shadows` lays a shadow. `message_cards` puts each
message on a card too, `message_gaps` apart. The bundled Floating Cards
has all of it and nothing else, so its few lines are a start for a theme
with other colours.

**Shape for new views.** Take corners from `RADIUS_CONTROL`,
`RADIUS_PANEL` (a panel, a tab, a card in one), `RADIUS_OVERLAY`,
`RADIUS_SMALL`, `PILL` or `Corner::Small(n)`, outlines from `OUTLINE`,
or from `FOCUS` for the field or row that has the keys, and from `MARK`
for a line that has to be there, as a tick box's, the padding above and
below a row's text from `spaced(n)`, the shadow of what lies over the
window from `.floats()`, a button's raised edge from
`.stands_out(false)`, and the sunken one of what is typed in from
`.sinks_in()` (`a11y::field_border` has it), all in `kyubi_ui::theme`. A
number of pixels in a view stays as it is in every theme. A ground that
something may show through is `Tokens::through(place, colour)`, with the
`Place` that it is part of. What has a ground of its own at a corner of
a panel is `.in_corner(self.corners_of(panel))`, or for a low bar
`.bar_ground(colour, corners)`, since GPUI clips a panel to a rectangle,
and a coloured bar down the left edge of anything round is
`account_edge`, which takes the corners of what it is the edge of.

**Contrast.** The bundled themes are held to it by tests: text has 4.5:1
on every surface it is drawn on, `accent`, `focus_ring` and `border` 3:1
(WCAG 2.2 SC 1.4.3 and 1.4.11), and every identity colour, grown or not,
4.5:1 on each background a message can have. In high contrast text and
identity colours have 7:1. `text_disabled` is exempt, as in WCAG. A
user's theme loads whatever its contrast, and the status bar names the
first pair that has too little and how many more there are. The check
([verification.md, component 37](verification.md#37-theme-contrast))
uses an integer table and no floating point. Whether it holds a user's
theme to the right pairs of tokens is
[Q177](open-questions.md#for-the-user). The theme editor shows each
finding beside its colour.

**A high-contrast scheme that a theme leaves out** is made from its
ordinary one of the same brightness
([D1003](architecture.md#decision-records)), with 7:1 for everything
that is read, `text_disabled` at 4.5:1 and the theme's hues. So a theme
needs no more than `[light]` and `[dark]`.

**Bundled:**

| Theme | What it is |
|---|---|
| Kyubi | The default |
| Catppuccin (Latte and Mocha), Dracula (with Alucard), Gruvbox, Nord, Rosé Pine (with Dawn), Solarized, Tokyo Night | Ports of editor themes |
| Iron 98 | Grey and square, with raised buttons, sunken fields and square pictures, as desktops were in 1998 |
| Terminal | Green phosphor, square, dense, in one width of letters |
| Fluent | As Windows 11 apps look: Mica, rounded sheets, a short bar at what is chosen |
| macOS | As Mac apps look: glass behind a floating sidebar, filled rows, round window buttons at the left |
| Adwaita | As GNOME apps look: flat greys without lines, round buttons, the room's header in the window bar |
| Breeze | As KDE Plasma apps look: thin lines around everything, and the accent around what has the keys |
| System | The one of these four that is at home on your system; on another Linux desktop, Adwaita |
| Washi | Warm paper with its grain |
| Clear Sight | 7:1 in the ordinary schemes too, thick lines, more room, and blue for what went well with orange-red for what failed |
| Dusk | Low glare, without white or black |
| Floating Cards | Kyubi's own colours, with panels and messages on cards of their own and a soft shadow |
| Aizome | Indigo and persimmon, opposite hues |
| Tideline | Neighbouring hues, from moss to deep water |
| Trine | Three hues a third of the circle apart, on grey |
| Sumi | Greys |

The four take their colours from the system where it gives them, and
each can be chosen on any system: what a system cannot draw is drawn as
the nearest thing it has, as the settings say
([D1224](architecture.md#decision-records)).

A port uses its original's colours where they have the contrast above,
and otherwise the same hue, lighter or darker: Nord and Solarized set
most of their text below 4.5:1.

| Do this | With |
|---|---|
| Choose a theme | "Theme: …" in the palette, or `appearance.colours.theme` in the settings, which lists every theme found |
| Go back to Kyubi's | "Use Kyubi's own theme"; own colours stay |
| Drop own colours | "Remove your own colours" |
| Change one and see it at once | "Edit the theme" ([The theme editor](#the-theme-editor)) |
| Make or change one by hand | "Open the folder of your themes", which also writes `schemas/theme.schema.json` for completion in an editor |
| See an edit | Save the file; "Read your themes again" where the system cannot tell of saved files |

At load the tokens are mapped onto gpui-component's `Theme`, so its
widgets and Kyubi's own elements share one palette. gpui-component's
JSON `ThemeRegistry` is not exposed: it accepts only JSON, and a theme
may be in any of R7's three formats.

### High contrast

*Built (2026-12-22, [D400 and D401](architecture.md#decision-records)):*
`appearance.colours.contrast` is `system`, `normal` or `high`. `system`,
the default, follows the operating system: a contrast theme on Windows,
"Increase contrast" on macOS, the settings portal's `contrast` on Linux.
None of `gpui` 0.3.0, its platform crates, `gpui-component` 1.0.0 and
`gpui-base` 1.0.0 reads that setting (a search of all of them on
2026-12-22 found nothing), so kyubi asks for it: on Linux the portal
tells of each change, and elsewhere kyubi asks again when a window
becomes active or turns light or dark. The settings offer all three, and
the palette the contrast that is not in use and the system's
(`appearance::SetContrast`). `appearance.colours.mode` still chooses
light or dark. Under a high-contrast theme:

- text has 7:1 or more against what it is on, and a control's outline
  4.5:1;
- people, rooms and spaces keep their identity colours, all of which
  have 7:1 ([Hashed colours](#hashed-colours));
- nothing is drawn fainter than its token: the composer's hint, an
  account that is not syncing, the scroll bars and the focused panel's
  frame, which is mixed into the border otherwise (D141); a superscript
  or a subscript takes the muted colour instead;
- message colours from `data-mx-color` are ignored;
- a masked spoiler is a block that says "Spoiler", in place of its text,
  so neither the text nor its length shows.

Reduced motion is followed already: `gpui-base` 0.11.0's `init` reads
the platform's reduced-motion preference into `App::reduce_motion` on
macOS, Windows and Linux (`src/reduce_motion.rs`). kyubi's own
transitions read that flag too, and with it
[scrolling](#smooth-scrolling) does not glide.

Pictures that people send may flash. By default none plays before the
pointer or the selection rests on it, and with reduced motion none plays
until it is pressed ([Animated pictures](#animated-pictures)), so what
flashes can be left alone, and `never` keeps every message still (WCAG
2.2 SC 2.2.2 and 2.3.1). kyubi does not look for flashes in a file.

### Account identity markers

**Proposed**, and the name decided
([D96](architecture.md#decision-records)). The marker is designed in
[accounts-and-crypto.md](accounts-and-crypto.md#account-markers); this
section says how `kyubi-ui` draws it. Each account's marker has four
parts:

1. **The name**: the account's user ID, drawn in the composer header,
   the switcher and wherever else the account is named. In accessible
   labels and the snapshot, and while the user ID is not known, it is
   the `label` from the account registry, "Account N"
   ([architecture.md](architecture.md#on-disk-layout)).
2. **The colour**: the identity colour of the account's user ID where
   the element's switch in `appearance.identity_colours` is on and the
   ID is known, and neutral otherwise (D116, D127, D140;
   [Hashed colours](#hashed-colours)). Nothing takes a colour from the
   account's place in the list: `accounts.marker_color`, its `auto`
   choice by position and the theme tokens `account_1` … `account_8`
   were removed on 2026-12-21.
3. **The tag**: the account-scope setting `accounts.names.tag`, a text
   of up to three characters, empty by default. Tabs, room-list entries
   and chips show the tag where one is set and the name otherwise.
4. **The avatar**, fetched through that account's own HTTP client
   ([Q73](open-questions.md#settled-by-a-test-or-prototype)).

Colour is never the only signal (WCAG 2.2 SC 1.4.1,
<https://www.w3.org/TR/WCAG22/#use-of-color>): wherever the colour is
drawn, the tag or the name is drawn beside it as text.

The markers are local presentation only. They are never sent to a server
or written into a device name
([privacy-and-security.md](privacy-and-security.md)).

*As built (M3, 2026-12-01; colour since 2026-12-21, D140):* `kyubi-ui`
reads `accounts.names.tag` through the settings store for each account's
own context, after the account starts and after every settings write. A
marker is a swatch beside its text, in the account's identity colour
(`account_marker`) or the muted text colour: the tag or the label on the
rail and on entries, the label in timeline and composer headers. The
semantic snapshot's rail carries each account's `tag`; its `colour`, a
palette place, went with automation protocol 33.

*Built (2026-12-13):* the marker's encryption states. On the rail, in a
timeline's header and in its composer's header the marker is followed by
a shield (words until 2026-12-17, which left a narrow header no room)
whose tooltip says "unverified device", "recovery not set up" or
"recovery incomplete" while the account's own device or recovery is in
that state
([accounts-and-crypto.md](accounts-and-crypto.md#cross-signing-bootstrap)),
and the rail entry's and the header's accessible labels end with the
same words. The snapshot's account carries them as `marks`
(`unverified_device`, `recovery_not_set_up`, `recovery_incomplete`;
automation protocol 20). Since 2026-12-25 "identity replaced"
(`replaced_identity`) comes before them while the account's own identity
was replaced elsewhere (D872).

*Built (2026-12-16, D91):* the avatar. On the rail an account is its own
avatar, or its tag or initials on its marker's colour where there is no
image, with the colour as the ring of the browsed one; its label is in
the tooltip and the accessible name. Since 2026-12-17
([D92](architecture.md#decision-records)) a timeline's header shows the
room's avatar, and the account as its colour down the edge, with the
account's user ID in the tooltip and its label in the accessible name;
its composer shows the account's avatar and, until D104 (2026-12-18)
drops it, its user ID.

*Built (2026-12-17, [D96](architecture.md#decision-records)):* the
window draws the user ID where it drew the label until now, and the
label stays in the accessible names and the snapshot.

### Avatars

*Built (2026-12-16).* Accounts, spaces, senders and members are drawn
with their avatars. People are round, rooms and spaces rounded squares,
and accounts squares rounded a little more. A direct chat with one other
person is drawn as that person
([below](#a-direct-chat-looks-like-a-person)). Where there is no image
the name's initials stand in its place, on the person's, room's or
space's [hashed colour](#hashed-colours) (rooms and spaces since
2026-12-18, D106).

- **Where it comes from.** The view knows an avatar by an interned key.
  Each frame tells the actor of the account that shows them which ones
  it draws and has no image of, where that changed since the frame
  before; the actor asks the core's `media_loads` whether each may load
  ([privacy-and-security.md](privacy-and-security.md#matrix-leak-controls)),
  fetches a thumbnail through the account's own client from the
  authenticated endpoints alone, a few at a time, and answers with a PNG
  that `kyubi-media` decoded, scaled down and wrote itself. No bytes
  from the server reach GPUI.
- **Between accounts** nothing is shared: images are kept by the account
  that fetched them, and dropped with it. One the account has in its
  media cache comes at once. A request first waits for up to a second, a
  time drawn for each, so two accounts that show one room do not ask for
  its avatars together or in one order
  ([D11](architecture.md#decision-records), proposed).
- **What is on the screen comes first** (since 2027-01-01,
  [D1155](architecture.md#decision-records)). What the last frame named
  goes before what an earlier one did, so after a quick scroll the faces
  in view don't wait for those that passed by. At most 256 wait for each
  account. Those drawn longest ago are put off beyond that, and are
  asked for again when they are drawn.
- **Just before a request goes out** the core is asked again: a setting
  or the membership may have changed while it waited. Requests that wait
  or run end when the account stops, before its data is deleted.
- **What did not come** is asked for again when a setting changes or the
  account itself syncs again, and not before. An image that came stays,
  also when a setting would hold it back by then. A window keeps 1,024
  of them (D1155): beyond that the one drawn longest ago goes, never one
  that is on the screen. It comes back from the account's own store when
  it is drawn, if the account runs and may still load it.
- **Limits.** A thumbnail over 8 MiB is neither kept nor decoded, and
  decoding stops at 4096 pixels a side and 64 MiB. The SDK reads an
  answer's whole body into memory before kyubi can measure it, for media
  as for everything else a homeserver answers.
- **Nothing is said of it** in a snapshot or an accessible label. The
  log has `account.avatar` with the outcome alone.
- **A sender's avatar spans the two lines every message has** (since
  2026-12-21, the owner's request): beside a message it is the head's
  line, the gap below it and one line of the body high (18 + 3 + 13.5 ×
  1.48, about 41 design pixels, `timeline_view::SENDER_AVATAR`), its top
  on the head's top and its bottom on the first body line's, so a
  one-line message's row is no taller than it was with the 28-pixel
  avatar before.
- **Drawn one pixel to one device pixel** (since 2026-12-21,
  [D143](architecture.md#decision-records)). The 96-pixel PNG is decoded
  once and, at each size it is drawn at, resized on the CPU to exactly
  the device pixels it covers, in premultiplied alpha, so GPUI, which
  samples once per screen pixel without mipmaps, draws each pixel once
  and edges stay smooth (B92). A module's thumbnail is drawn the same
  way.

#### A direct chat looks like a person

*Built (2027-01-02, [D1380](architecture.md#decision-records)).* A
direct chat with one other person has a person's outline wherever a room
is drawn: in the navigator, tabs, headers, the switcher, the inbox and
every list to choose rooms from. So it is round while
`appearance.shape.round_people` is on. A room without a picture of its
own shows that person's, also where the chat has a name.

A direct chat with more people, one that is marked as direct with
several, and one with a picture that isn't the person's look like every
other room. A bridge's bot that the room declares as a helper does not
count as a person. Initials, tabs and borders keep the room's colour,
and the account's badge and the unread marks stand where they stand on a
room.

An invitation to a new chat looks like a room until it is accepted,
because only then does the account's own list say with whom the chat is.
A chat with a name that the account was removed from looks like a room
in the inbox.

### Hashed colours

<a id="user-colours"></a>*Built (2026-12-16)* as below: the seed is a
whole degree from a `blake3` digest of the Matrix ID
(`kyubi_matrix::account::avatars`), and the core's
`kyubi_core::theme::user_colour` picks the palette entry whose hue is
nearest. Under the high-contrast themes every colour has 7:1, so names
keep theirs. Each Matrix sender gets a deterministic colour chosen from
the active theme's `hashed_colors` list and used for both their display
name and their fallback avatar (initials when no avatar is set or
`privacy.media.autoload` holds it back) in the timeline and member list.

*Decided (2026-12-20, [D116](architecture.md#decision-records),
[D117](architecture.md#decision-records)):* every element that names an
account, room or space takes its identity colour from its ID, each on
its own setting; a seed is a hue plus a relative lightness and chroma,
matched to the nearest palette colour; and a theme carries a few anchors
that the palette can be expanded from. Because the account rail then
takes an account's colour from its user ID, the rule below that kept
`hashed_colors` apart from `account_1` … `account_8` applied only where
those settings were off; since 2026-12-21 there are no account colours
to keep apart (D140).

*Built (2026-12-20)* of that, in `kyubi-ui`'s `workspace/identity.rs`:
each element of D116 has its switch,
`appearance.identity_colours.<element>`
([configuration.md](configuration.md#initial-registry-outline)), all on
but the composer hint's user ID and room address, which keep the hint's
grey. With a switch on, the element takes the colour the core picks for
its seed (`user_colour`, as below): an account's elements by its user ID
once the ID is known from its stored session or its own profile (until
then, and with the switch off, neutral: a plain tile or the muted grey,
D127); a space's, a subspace's and a room's by the room ID; a person's
name, fallback avatar and @-mention pill (its text and its wash) by
their user ID; a room link's pill by the room ID too, or by the address
of a room the account doesn't have (D707), and a user ID or a name in a
tooltip by the user ID (D706). With it off, a name keeps the theme's
text colour, a bar or a ring its accent or link colour, an account's
mark, swatch or bar the muted text colour, and a fallback avatar its
initials in muted ink on a plain raised tile; no element takes a colour
from an account's place (D140), and the room title bar's accent off is
the muted text colour too. The member list's avatars, no element of
D116, have obeyed D499's switch since. The names in the lines of a
room's changes have a setting of three values, not a switch (D1407). The
head of the room tree shows the space's avatar. Since 2026-12-21 (D127)
neither rail rings its chosen account or space; the dot of an account
that has a panel open takes its identity colour too, and the account's
tooltip says what the dot means, and a space's unread dot its space's
(D128); since 2026-12-22 a room's dot in the room list follows the same
rule (D451), and since 2026-12-23 mentions are a number in the highlight
colour on the rail too, no larger dot (D501), and a room's tab has the
marks of its row, by the same switch (D505). While the centre is split,
the focused group's frame, one solid pixel (D141), takes the colour of
the room its active tab shows, or the accent where it shows none
(`interface.panels.focus_mark`, `room` by default; `accent` or a neutral
grey instead, D117; or no frame, with `dim`, `tab-only` or `off`, D493,
D414, D1223), mixed 40% into the theme's `border` (D141). Round avatars,
a person's, carry no ring. The semantic snapshot lists the switches that
are on (`identity_colours`) and `focus_mark`.

Since 2026-12-23 one switch, `avatars`, stands for every fallback
avatar, a person's, room's, space's or account's, wherever it is drawn,
the member list's included (D499).

*Built (2026-12-20, the core's part)*, by
[D116, D117 and D120](architecture.md#decision-records), verified
([verification.md §42](verification.md#42-user-colours) UC-7 to UC-13
and [§47](verification.md#47-palette-expansion) PX-1 to PX-8): the seed
is D106's whole degree plus 360 times the digest's ninth byte, whose two
halves are levels of relative lightness and chroma
(`kyubi_matrix::account::avatars::seed`). A built-in theme carries eight
anchors, every third of its former 24 `hashed_colors`, and bounds its
palette's growth (`kyubi_ui::theme::EXPANSION`: lightness within 0.07
and chroma within 0.05 of the anchors' at a colour's hue, 0.04 apart in
OKLab); `kyubi_core::palette::expand_palette` grows it once per theme
and switch, to 76 colours in `kyubi-light`, 80 in `kyubi-dark` and 57
and 64 in the high-contrast light and dark themes, where
`appearance.identity_colours.expand_palette` is on (the default); off,
the anchors are the palette. A theme file gives the anchors as
`identity` and the bounds as `[identity]`.
`kyubi_core::identity::identity_colour` picks a seed's colour: the
nearest point, hue counting most, in a grown palette, and the nearest
hue in the anchors alone. The core also decides whether an element takes
its colour (`element_paint`) and the focused group's frame
(`focus_frame`), which the shell draws. Own accounts keep their identity
colour in the account rail; no account is assigned one (D120).

Since 2026-12-18 ([D106](architecture.md#decision-records)) the list is
`hashed_colors`, named for what it is, where it was `user_colors`, and
the same choice colours the fallback avatars of rooms and spaces, by a
seed made the same way from the room ID, in the navigator, the space
rail and a room's panel. The profile switcher takes its colour from it
too, by a seed made from the profile's name
([Profiles in the window](#profiles-in-the-window)).

- **Stable input without leaking MXIDs to views.** Hash the sender's
  MXID (`@localpart:server`), not their mutable display name, so a
  display-name edit or collision never changes a person's colour. The
  account actor computes a deterministic digest (such as truncated
  `blake3`, already locked at `1.8.7`, never random-seeded
  `DefaultHasher`) and attaches an opaque target seed (`UserColorSeed`,
  for example an integer hue angle or target RGB triple) to
  `TimelineRow` and `Member`, so no MXID is needed in `kyubi-ui` for it,
  and none is in `kyubi-core`, `accessibility_id`s or snapshots. (Since
  D92 `Member` also holds the user ID, as text to draw.)
- **Mapping to the nearest colour in the theme's list.** Convert the
  hash deterministically to a target point on the colour wheel (a hue
  angle in `[0, 360)` or target RGB/chroma point) and pick the
  **nearest** entry in the theme's `hashed_colors` list in
  `kyubi-core::theme` using integer distance (circular hue distance or
  weighted integer RGB distance, matching `theme.rs`'s no-float Verus
  convention). Unlike `hash % len`, nearest-colour mapping keeps most
  senders on the same or an adjacent hue when a user switches themes or
  adds one swatch to a theme. Trade-off: an unbalanced theme palette
  (for example five blues and one green) gives narrower slices to
  clustered colours; themes should spread hues evenly, and an optional
  `modulo` mode can be offered if uniform bucket counts are preferred
  over cross-theme stability.
- **Contrast and accessibility.** Every colour in `hashed_colors` is
  checked by a test, with the core's `meets` (BC-1), for 4.5:1 text
  contrast against each background a message can have (WCAG 2.2 SC
  1.4.3). Fallback avatar initials are drawn in `background`. Under
  high-contrast themes every entry of the bundled ones meets 7:1, grown
  or not (tested, 2026-12-22, for all bundled themes since 2026-12-25).
  Names in a user's theme do not fall back to `text` yet (`TODO.md`).
  Colour is never the only identity cue (WCAG 2.2 SC 1.4.1). (The advice
  to keep `hashed_colors` apart from `account_1` … `account_8` went with
  those tokens, D140.)

## Accessibility

**State of GPUI.** AccessKit support is present in the pinned GPUI:
`gpui-pre` 0.3.14 depends on `accesskit` 0.24 and offers `.role(Role)`,
`aria_label`, `aria_description`, `aria_keyshortcuts`, `aria_selected`,
`aria_expanded`, `aria_level`, `aria_position_in_set`,
`aria_size_of_set`, `aria_row_index`, `aria_row_count`,
`aria_active_descendant`, `on_a11y_action`, `a11y_synthetic_children`
and `accessibility_id` on elements (`src/elements/div.rs`), and the
`Element` hooks `a11y_role` and `write_a11y_info` (`src/element.rs`).
`accessibility_id` sets AccessKit's author ID. Its documentation says
that, unlike the GPUI element ID, the value is visible outside the
process, and that AccessKit maps it to UIA's `AutomationId` on Windows,
`AXIdentifier` on macOS, and AT-SPI `AccessibleId` "on Linux stacks
whose deployed adapter exposes it" (read 2026-11-29). `.on_click()`
registers an `AccessibleAction::Click` handler by itself
(`src/_accessibility.rs`). `Application::new_inaccessible` exists to opt
out; kyubi does not use it. The official `gpui` 0.2.2 on crates.io has
none of this ([research/gpui.md](research/gpui.md) §1.1, §9).

**Stable element IDs.** Only elements with both an ID and a role are
exported, and the AccessKit node ID derives from the `GlobalElementId`.
Duplicate IDs in one frame silently drop nodes in release builds
(`gpui-pre` 0.3.14 `src/_accessibility.rs`). kyubi's rules
(**proposed**):

- IDs come from stable keys: `NodeId` and `PanelId` for workspace
  elements, the `TimelineRow` stable ID for events, and a per-process
  interned integer for (account, room) entries. The interning keeps room
  IDs and MXIDs out of element IDs, which appear in GPUI's inspector and
  logs.
- **The `text!` footgun.** `text!(x)` derives its ID from the macro's
  call site, so `.map(|m| text!(m))` gives every item the same ID.
  `kyubi-ui` forbids `gpui::text!` through clippy's `disallowed_macros`
  and provides a `label(id, text)` helper whose ID argument is required.

**Roles** (**proposed**; screen-reader behaviour is
[Q11](open-questions.md#settled-by-a-test-or-prototype)'s, tested with
NVDA and Orca and not yet with VoiceOver):

| Element | Role and properties |
|---|---|
| Window body | `Main` for the centre; each shown dock a `Group` labelled "Left dock", "Right dock" or "Bottom dock"; every navigation panel `Navigation` |
| Split | `Group`; each divider `Splitter` with `aria_numeric_value` (the weight as a percentage), increment and decrement actions mapped to `resize` |
| Tab group | `TabList` of `Tab`s (`aria_selected` on the active one), the content `TabPanel`; a preview tab's label ends in "preview" and a pinned tab's in "pinned"; tabs out of view stay in the list, and the button beside it is a `Button` that says how many they are and what is unread in them; a collapsed group is its `TabList` with `aria_expanded` false while it is drawn as a strip |
| Room list | `ListBox` of `ListBoxOption`s with `aria_selected`, `aria_position_in_set` and `aria_size_of_set`; the label includes the account label and unread count; each item is a room-list entry |
| Timeline | `Feed` of `Article`s. Each loaded event carries `aria_position_in_set` (its index among loaded events) and `aria_size_of_set` (the loaded count); the label is "sender, time, text". ARIA defines a feed as a list of articles "where scrolling may cause articles to be added to or removed from either end" ([WAI-ARIA 1.2](https://www.w3.org/TR/wai-aria-1.2/#feed)), which is what virtualization produces. |
| Composer | `MultilineTextInput`, labelled "Message to <room> as <account>". `gpui-component`'s styled `Textarea` defaults to that role (`src/input/input.rs`, `accessibility_role`); `gpui-base`'s unstyled one takes its role from `InputAccessibility`, so kyubi sets it there explicitly, together with the `accessibility_id` |
| Overlays | `Dialog`; hint labels expose their label text so a reader can speak them |
| Bound elements | `aria_keyshortcuts` with the binding in force for the element's action, from `Window::highest_precedence_binding_for_action_in` and the element's panel (`kyubi_ui::a11y::shortcut`); never `keystroke_text_for`, which names an unbound action |

`aria_size_of_set` takes a `usize`, so kyubi cannot say "unknown" for a
timeline whose history is not fully loaded; it reports the loaded count.
Rows outside the list's overdraw are not in the tree at all, so a screen
reader's own virtual cursor cannot reach them. kyubi's `j`/`k`, which
move real focus, are the supported way to read history. How NVDA, Orca
and VoiceOver handle this is
[Q11](open-questions.md#settled-by-a-test-or-prototype).

**What the tree must give tests and automation** (**proposed**). The OS
accessibility tree is also a test and automation channel, which
`kyubi-ctl a11y` drives (D19, kept by D25;
[testing-and-automation.md](testing-and-automation.md#the-os-accessibility-channel)),
so `kyubi-ui` holds it to these rules as well as the ones above:

- **`accessibility_id` on every structural control**, from a dotted
  scheme that is a public test contract and unique within a window:
  `kyubi.region.centre`, `kyubi.dock.left`, `kyubi.dock.right`,
  `kyubi.dock.bottom`, `kyubi.group.<i>.<g>`, `kyubi.panel.<view>.<p>`
  (for example `kyubi.panel.timeline.<p>`), the composer of a panel as
  `kyubi.panel.<view>.<p>.composer`, and
  `kyubi.palette.item.<action-name>`, with `.<j>` appended for the `j`th
  entry offered of an action that takes arguments ("Show or hide the
  left dock"), counted from 0. `<i>` and `<g>` are a tab group's
  `NodeId` index and generation, so a reused slot never repeats an ID,
  and `<p>` is the raw `PanelId`. The composer ID is scoped to its
  panel, rather than being one window-wide ID, because a window holds a
  composer per timeline and thread panel. Room-list entries append the
  per-process interned integer their element IDs already use
  (`.entry.<k>`). In the navigator (built M3, 2026-12-01) `<k>` is the
  interned (account, room) context, so the same room through two
  accounts gets two IDs; its rail markers are
  `kyubi.panel.navigator.<p>.account.<n>`, with `<n>` the account's
  place on the rail, and its tabs
  `kyubi.panel.navigator.<p>.tab.outside`, `.tab.direct` and `.tab.<k>`,
  with `<k>` the space's interned key. The buttons of its tree's head
  are `.sort` and `.rows`, and the dialog that creates or joins is
  `.create_join`, with `.open` (the `+`), `.page.room`, `.page.space`
  and `.page.address`, its fields `.name` and `.address`, and
  `.encrypted`, `.submit`, `.cancel`, `.sending` and `.problem`
  (2026-12-21). The space browser (built M6, 2026-12-03) is
  `kyubi.panel.space_browser.<p>`; its children are `.entry.<k>`, with
  `<k>` the interned (account, room) context as in the navigator, its
  join question `.confirm` and its paging state `.paging`; since
  2026-12-04 a child's summary `.preview`, the leave question `.leave`
  and each room it lists `.leave.<k>`, a check box with the same `<k>`;
  since 2026-12-05 a row shown in place under an expanded subspace is
  `.entry.<k>.<n>`, with `<n>` the number that subspace's expansion
  pages under, which stays while rows above it change. The settings
  editor (built M3, 2026-12-01) names its rows
  `kyubi.panel.settings.<p>.setting.<key>`, with `<key>` the setting's
  registered key, which is a public name and no identifier; its scope
  tabs `.target.application`, `.target.profile` and
  `.target.account.<n>`, with `<n>` the account's place on the rail; and
  its value field, YAML notice and message `.value`, `.notice` and
  `.message`. Timeline rows append a per-process interned integer too
  (`.row.<k>`), not the `TimelineRow` stable ID their element IDs use,
  because the in-process element ID never leaves the process and this
  one does. The accessibility pass (M6, 2026-12-03) added `kyubi.status`
  for the status line, which since 2026-12-22 is the message or the
  place in the status bar (D420), whose buttons are `kyubi.status.view`,
  `.place`, `.dismiss`, `.quiet`, `.key.<word>`, `.account.<n>` and
  `.more`, `kyubi.palette` for the palette, `kyubi.palette.query` for
  its query field, and `kyubi.which_key` for the which-key overlay.
  Since 2026-12-05 the live-region announcer is `kyubi.announcer`, and
  hint mode's overlay is `kyubi.hint_mode`, each of its labels
  `kyubi.hint.<label>`, with `<label>` the letters the label shows,
  which are unique among the labels on screen (KT-4). A timeline panel's
  pinned-events list is `.pinned`, its entries `.pinned.entry.<k>`, its
  report dialog `.report` and the dialog's reason field `.report.reason`
  (M6, 2026-12-03), and the navigator's report dialog has the same
  suffixes (2026-12-06). Since 2026-12-07 a timeline panel's sync state
  is `.sync`, the navigator's, for the account it browses, `.sync` too,
  and a pending or failed row's send state `.row.<k>.send` (a thread
  panel's rows too, since 2026-12-13). Since 2026-12-21 a row with a
  shield has it as a `Status` `.row.<k>.shield`, before its time
  ([D135](architecture.md#decision-records)). Since D138 (2026-12-21)
  every note of a row is an icon, since D703 (2026-12-23) at the place
  of what it is about: the shield, `.row.<k>.edited`, `.row.<k>.pinned`,
  the key pool's `.row.<k>.badge`, a file's `.row.<k>.exposes` (D582)
  and the send state `.row.<k>.send`, each a `Status` labelled with its
  kind and no identifier, its whole text in its tooltip. Since
  2026-12-07 (M6 R11-C) the divider after child `<c>` (from 0) of a
  split is `kyubi.split.<i>.<g>.divider.<c>`, with `<i>` and `<g>` the
  split's `NodeId` index and generation, as the snapshot names the
  split. The start panel's accounts button is
  `kyubi.panel.start.<p>.accounts` (2026-12-07). Since 2026-12-16 the
  window bar has `kyubi.bar.palette` and `kyubi.bar.dock.<region>` and,
  since 2026-12-21, `kyubi.bar.settings`; since 2026-12-22 the switcher
  field is `kyubi.bar.switcher` (D370) and the window's own buttons,
  where kyubi draws them, are `kyubi.bar.minimize`, `kyubi.bar.maximize`
  and `kyubi.bar.close`. There are a tab's close button
  `kyubi.tab.<p>.close`, the navigator's filter
  `kyubi.panel.navigator.<p>.filter` and buttons `.accounts` and
  `.reveal`, and a room that stands under a subspace
  `.entry.<k>.under.<s>`, with `<s>` the subspace's key, since it may
  have a row elsewhere too. A timeline's header and composer buttons are
  `.encryption`, `.threads`, `.members`, `.split_right`, `.split_down`,
  `.more`, `.close`, `.attach` and `.send`, the selected row's `.reply`,
  `.react`, `.open_thread` and `.source` under its `.row.<k>`, a
  reaction `.row.<k>.reaction.<n>`, and the member sidebar `.members`
  with the members view's suffixes. A new-tab panel (D112, 2026-12-18)
  has its filter `kyubi.panel.new_tab.<p>.filter`, its list `.entries`,
  and each entry `.item.room.<n>.<k>`, with `<n>` the account's position
  and `<k>` the room's key, or `.item.view.<view>`; its snapshot
  (automation protocol 30) lists the same, with the filter's text and
  the selected entry. The composer's and the settings value field's IDs
  sit on the input itself, not on a group around it, so `SetValue`
  reaches the control that holds them. The value leaves the process, so
  no Matrix identifier, `acct-id` or message text ever appears in it. A
  change to the scheme is a change to the tests that select on it.
- **One accessibility action for every user-facing action.** Each
  palette entry and menu item is an option or menu item with a `Click`
  action that dispatches the same GPUI action as its key; each panel has
  `Focus`; each divider has `Increment` and `Decrement`; and every
  element bound to an action carries `aria_keyshortcuts` with the
  binding in force. Because the R2 rule routes every mouse handler
  through a registered action, the `Click` that `.on_click()` registers
  reaches the same action as the key.
- **Truthful focus and state.** Panels use `track_focus`, so the tree's
  focus is the workspace's focused panel and the element inside it. Hint
  mode, a pending key sequence, sync and send state are `Status` nodes.
  Room-list entries and timeline rows carry their selected state, and
  collapsible items (subspaces in the navigator's tree and those shown
  in place in a space browser, a collapsed group's `TabList`) their
  expanded state.
- **No cached elements for anything a test must see.** At the pinned
  GPUI commit, a view rendered through `.cached(..)` drops its nodes
  from the tree on frames where it is reused (zed issue #66690), so
  `kyubi-ui` does not cache any view that tests or assistive technology
  must see until that is fixed. Elements clipped out of a scroll
  container are still reported visible (#66730), so tests assert
  visibility from bounds. Neither issue's status after the pinned commit
  was checked. In the non-test code of `gpui-base` 0.11.0 and
  `gpui-component` 0.11.0, only the dock's `TabPanel` caches views
  (`gpui-component` `src/dock/tab_panel.rs`; every other `.cached(..)`
  call is inside a `#[cfg(test)]` module, read 2026-11-29), and kyubi
  does not use the dock widgets.
- **Masked inputs publish no value.** Password, passphrase and
  recovery-key fields are masked and set
  `InputAccessibility::with_value_exposed(false)`, which `gpui-base`
  0.11.0 documents as suppressing the value "even when the mask is
  revealed".
- **A gate in CI.** The in-process accessibility contract test checks
  every view ([Testing](#testing)), and an out-of-process smoke test
  reads the live OS tree and checks that the expected AutomationIds, or
  role and label pairs on Linux, are present. The smoke test runs
  nightly over AT-SPI and, until a Windows desktop runner exists, by
  hand over UIA
  ([testing-and-automation.md](testing-and-automation.md#ci-matrix)).

*Built, 2026-12-03 (M6).* Every view in `kyubi-ui` follows the rules
above, with the gaps listed below. The roles in use:

- The workspace is an `Application`, the centre `Main` and each dock a
  labelled `Group`. A tab group is a `Group` with its `TabList`
  (expanded state, collapsed as a strip) of `Tab`s with selected state,
  place and size, and the active panel is a `TabPanel` with
  `track_focus`, so it has `Focus`.
- The navigator's content is `Navigation`, and an empty view's lines are
  a `Heading` and `Paragraph`s.
- The timeline is a `Feed` of `Article`s labelled "sender, text", plus
  the shared-key badge and "sending" or "not sent" with the reason
  (2026-12-06), such as "this device is not verified".
- The palette is a `Dialog` with a `ListBox` of `ListBoxOption`s, each
  with its selected state, its binding as `aria_keyshortcuts`, its
  documentation as description, and a Click handler that runs it.
- Which-key is a `Status` of hints, each labelled "key: action", and the
  status line is a `Status` labelled with its text.
- Sync and send state are `Status` nodes (2026-12-07): each timeline
  panel's heading line has one labelled "<account>: <state>", as the
  navigator has for the account it browses, and a pending or failed row
  has one saying "sending" or "not sent: <reason>". The labels that
  carried the state before keep it.
- Every element with a selected state has an accessibility Click handler
  (2026-12-07; `kyubi_ui::a11y::select_handler`), which UIA
  `SelectionItem.Select` and AT-SPI's `click` reach: a group's tabs, the
  navigator's rail markers, space tabs and room entries, timeline rows,
  and the settings editor's rows and scope tabs. It dispatches
  `tab_group::ActivatePanel { panel }`, which focuses the panel's group
  and makes it the active tab, and then the action that selects the
  element: `navigator::BrowseAccount`, `navigator::ShowTab { tab }`
  (`outside`, `direct` or the space's key),
  `navigator::Select { entry }`, `timeline::SelectRow { row }`,
  `settings_editor::Select { key }` or
  `settings_editor::SetTarget { scope, account }`. Their arguments are
  the keys the elements' IDs carry. The new ones have no default
  binding, as `settings_editor::Select` has none; `kyubi-ctl do` and the
  OS tree reach them. A timeline row is an `Article`, on which UIA
  offers neither SelectionItem nor Invoke, so on Windows the OS tree
  cannot select one; AT-SPI's `click` can
  ([Q165](open-questions.md#for-the-user)). Selecting an element inside
  a panel that is already its group's active tab only focuses the group.
  Since 2026-12-13 (M6 task 8A) the other elements with a selected state
  have one too, each with an absolute select of no default binding: a
  members view's members (`members::Select { member }`), a timeline
  panel's pinned-events entries (`timeline::SelectPinned { entry }`), a
  space browser's rows (`space_browser::Select { entry, list }`, `list`
  the expansion number of a row shown in place) and the rooms of its
  leave question (`space_browser::SelectLeaveRoom { room }`), a thread
  panel's rows (`thread::SelectRow { row }`), a thread list's entries
  (`thread_list::Select { thread }`) and an event panel's rows
  (`event::SelectRow { row }`). The spaces and threads modules' actions
  carry no arguments, so the selects of their views are the host's. Each
  selects what its view lists, as `j` and `k` move the selection, and
  refuses in the status line what it does not list (since 2026-12-23 a
  timeline or thread panel then has no message selected, so that what
  follows never acts on the one selected before); a space browser's row
  is not selected while the leave question waits. The drift test's
  exception lines name the relative moves the keyboard reaches the same
  selection through for the members view, the pinned list and the event
  panel (`event::SelectNextRow` and `SelectPrevRow`, since 2026-12-13):
  the spaces and threads modules' moves are not linked into its test
  binary. A leave-question room's check box is selected, not chosen, by
  its Click: UIA's Toggle reaches the same Click (`accesskit_windows`
  0.34 `Toggle` calls `click`), so through the OS tree a room is chosen
  with `spaces::ToggleLeaveRoom` once selected. The event panel selects
  the focused event until another row is selected; its snapshot keeps
  the event as `target` and adds `selected`, which the automation
  protocol does not carry yet. A thread panel's pending or failed row
  has the send-state `Status` a timeline row has, `.row.<k>.send`.
- A bound element carries the binding in force for its action as
  `aria_keyshortcuts` (2026-12-07; `kyubi_ui::a11y::shortcut`), read
  from the element's panel in the last frame: the rail markers (`1` to
  `9`), the copy-source button, the start panel's accounts button and
  palette entries. Not from `Window::keystroke_text_for`, which answers
  an unbound action's name and reads the frame's end context, where no
  context-bound binding matched; palette entries had shown action names
  that way.
- Each divider between two children of a split is a `Splitter`
  (2026-12-07, M6 R11-C; `kyubi-ui` `workspace/dividers.rs`), labelled
  "Divider between columns 1 and 2" (rows for a stacked split), with its
  orientation, the weight of the child before it as a percentage
  (`aria_numeric_value`, from 0 to 100, step 5), and Increment,
  Decrement and SetValue. Each dispatches
  `tab_group::ResizeSplit { split, child, delta }`, which names the
  split by its `index.generation` and the child before the divider, and
  whose handler makes one core `resize` edit; Increment and Decrement
  move one keyboard step (500 basis points), SetValue the difference
  between the requested percentage and the published one, and the core
  clamps. The action has no default binding, as `ActivatePanel` has
  none; `ctrl-w <`, `>`, `-` and `+` resize the focused group's nearest
  split. UI Automation gives a `Splitter` only RangeValue, so on Windows
  an increment arrives as SetValue of the value plus its step. AccessKit
  reports the RangeValue read-only, because it allows writing only to a
  fixed list of roles (`accesskit_consumer` 0.38
  `is_read_only_supported`), and UI Automation then refuses SetValue
  before it reaches kyubi (CI run 49297622598,
  [Q314](open-questions.md#waiting-on-upstream)), so on Windows a
  divider moves only through the keyboard and the mouse. What the mouse
  drags is a handle laid over the line, with no role of its own
  (2026-12-21, D161).
- An open context menu is a `Menu`, `kyubi.menu`, labelled with what it
  is of ("Message", "Room"), and its entries are `MenuItem`s,
  `kyubi.menu.item.<id>`, with their place, their selected state, their
  key and a Click (2026-12-21, D161). A dock's hide button is
  `kyubi.dock.<region>.hide.<p>`, with `<p>` the panel it is drawn with.
- The start panel has an "Open accounts" `Button` (2026-12-07, M6 R11-C)
  that dispatches `workspace::OpenAccountManager`, as `space o a` does.
  It is the first control invocable in AccessKit's sense (clickable,
  with no selected, toggled or expanded state), so UIA gives it
  InvokePattern, and it has only an `on_click`, no accessibility Click
  handler, so Invoke reaches it through GPUI's synthesized click
  ([Q88](open-questions.md#settled-by-a-test-or-prototype), answered
  2026-12-14).

The selected entry, row or setting is the focused panel's active
descendant (`aria_active_descendant`), because `j` and `k` move the
selection while focus stays on the panel. Every list whose selection
keys move takes it from `a11y::Pressable::keys_on` (2026-12-22, B341):
the navigator, a timeline, a thread and the event panel, the thread
list, the members, the log's records and fields, the accounts, the
verification flows, the space browser and its leave question, the
settings, and an open context menu. At most one element of a frame may
claim it, and GPUI heeds the claim only inside the element that has the
focus, so three kinds of list are spoken by a live region instead
(`live_region::selection`: "name, 3 of 40", assertive, not drawn): those
steered from a text field, which stand beside it (the command palette
`kyubi.palette.selection`, the list of layouts
`kyubi.layouts.selection`, the room picker
`kyubi.room_picker.selection`, a new tab
`kyubi.panel.new_tab.selection`, and the navigator while its filter has
the keys, `kyubi.panel.navigator.selection`); a setting's open list of
values, which is drawn over everything and is no part of the panel in
the tree (`kyubi.panel.settings.choice`); and the pinned events, which
`]` and `[` go through while the focus stays on the messages
(`kyubi.panel.timeline.pinned.selection`). A new list with a selection
takes one of the two. The checks are in
[testing-and-automation.md](testing-and-automation.md#the-os-accessibility-channel).

*Built (2026-12-13, M6 task 11B):* a timeline row's label reads "sender,
time, text", the time being the event's `origin_server_ts` in this
machine's zone as `YYYY-MM-DD HH:MM`, left out when it is outside what a
calendar holds (the sender's server sets it). Reading the OS zone is
display only, at the one site `clippy.toml` sanctions
(`kyubi_ui::workspace::labels::row_head`). A room entry's label reads
"name, 3 unread, 1 mention, as account" (a count of none is left out:
"name, unread, as account", since 2026-12-22), or "name, nothing unread,
as account", the core's `room_badge` (TH-6, TH-7) over the room list's
own counts without threads, as the owner ruled on 2026-12-06. The
snapshot (protocol 21) gives each row its `time` in milliseconds and
each room entry `unread`, `count` and `mentions`; `kyubi-ctl view` shows
the entry's `unread` and `mentions`. Protocol 24 (2026-12-16) adds each
entry's `depth`, `space` and `open`, the navigator's `filter`, and a
timeline's `members`, the model of its member sidebar while it is shown;
protocol 62 (2026-12-23) its `threads`, the thread list's model, and an
entry's `open`. Protocol 63 (2026-12-23) adds the level each entry has
and what the navigator's tabs show, `unread` and `mentions`; an entry's
`unread` and `mentions` are what its row shows by that level (D501), and
its label says the same. Protocol 64 (2026-12-23) gives each panel the
same two for its tab (D505). The wording is pinned by unit tests and the
data by view tests; no tier reads the labels from the OS tree yet.

Not built yet (TODO.md, Accessibility):

- the `Splitter` dividers, whose Increment and Decrement need a named
  resize action for one divider;
- masked inputs other than the recovery-key field: the verification
  panel's (2026-12-07) is masked and sets `with_value_exposed(false)`,
  and the contract test checks that a field labelled "Recovery key"
  publishes no value and writes no text runs; since 2026-12-13 the GUI
  tier opens it in a live window with text typed into it (not yet run).
  Login still takes its password as action arguments;
- a run of the GUI tier's contract checks with each view open that has
  selectable elements (built 2026-12-13): the thread panel, the thread
  list, the space browser and its leave question, the members view and
  the pinned-events list and the event panel `g p` opens from it.

**Live regions.** GPUI has no live-region API (0.3.0;
[Q66](open-questions.md#waiting-on-upstream)), so `kyubi-ui` carries its
own element, `live_region::LiveRegion`, on GPUI's two hooks `a11y_role`
and `write_a11y_info`: role `Status`, `live` polite or assertive, the
text as both label and value. The platforms' adapters speak a live
region only when its text changes, so an announcement in the same words
as the one before it ends in a no-break space, turn about: "Message not
sent" twice in a row was spoken once (B340, 2026-12-22). Announcement
policy:

- New messages are announced politely only for the focused panel's room,
  coalesced ("3 new messages from Alice"), at most once every 2 seconds.
- Send failures and Tor connection loss for the focused panel's account
  are assertive. A message is heard when it fails to send and not again
  while it stays failed ([Q317](open-questions.md#for-the-user), AN-10),
  a lost Tor connection once an outage
  ([Q315](open-questions.md#for-the-user), AN-11); both are built on a
  reading of an open question (2026-12-22).
- Typing notices are not announced by default.

Which events are announced, how they are coalesced and rate-limited, and
at which politeness, is a `kyubi-core` decision over the focused panel's
events and the clock (D15). The element only writes what the core
returns. The decision is built and verified (2026-12-05):
`kyubi_core::announce::Announcer` is a step the element feeds each event
and the time, which answers what to say and when to ask again
([verification.md §34](verification.md#34-announcements), AN-1 to AN-8).
The element is built (2026-12-05, `kyubi-ui`'s
`workspace/announcer.rs`): two `Status` nodes beside the status bar, so
that they are there while the bar is hidden, where they take no room and
draw nothing (D420). `kyubi.announcer` is polite and says messages;
`kyubi.announcer.failures` is assertive and says failures. They are two
since 2026-12-23, because a message heard in the same frame as a failure
took its place in the one there was before a screen reader was told of
it (B680). They are stepped on each new message from someone else in a
loaded timeline, on every focus move and at the wake time the core
names.

## Testing

**Proposed**, building on [research/gpui.md](research/gpui.md) §10 and
the test boundary in
[architecture.md](architecture.md#runtimes-and-threads).

- **Core decisions.** Verus proofs per
  [verification.md](verification.md) for the layout tree and every other
  decision in [What kyubi-core decides](#what-kyubi-core-decides), plus
  ordinary unit and property tests of the executable code (for the
  workspace, random edit sequences across all regions keep it
  well-formed, keep the panel multiset as specified, leave docks
  untouched by centre-wide edits, and leave no link dangling).
- **Workspace and keyboard.** `#[gpui::test]` tests open the workspace
  with `TestAppContext::add_window_view` and drive it through
  `VisualTestContext`: `simulate_keystrokes("ctrl-w v ctrl-w l")` with
  focus on a timeline event (from the composer, `ctrl-w` deletes a
  word), `dispatch_action`, `simulate_input`, `run_until_parked`. They
  assert the core workspace and the focused `PanelId`. Scenario tests
  cover D17's behaviour end to end: from the `classic` preset,
  `ctrl-w =`, `ctrl-w shift-o` and `ctrl-w h/j/k/l` in the centre leave
  the left dock as it was; `enter` in the docked room list opens in the
  last focused centre group; opening an open room focuses it; `p` then
  `p` on another entry leaves one preview and sends no receipt to the
  fake account; `p` on a room already open in a background tab leaves
  focus in the room list and sends no receipt; moving the room list to
  the centre with `space m c` keeps its links and puts it beside the
  conversation, not over it; `ctrl-w h` from the leftmost centre group
  focuses the left dock; focusing a collapsed group draws it in full;
  with the centre unsplit, `q` in a thread panel and then `t` on another
  event makes a new split rather than a tab over the timeline; with two
  rooms side by side `t` makes none (D615); and in the composer,
  `ctrl-w` followed by typing "quick" deletes a word and types "quick",
  closing nothing. A session file with one bad weight loads every other
  region, and is renamed to `windows.enc.rejected-1` before the next
  save. The 1 s timeout is tested by advancing the deterministic clock
  past it with `BackgroundExecutor::advance_clock`. All of these exist
  in `gpui-pre` 0.3.14 (`src/app/test_context.rs`, `src/executor.rs`).
- **The AccountHandle fake.** GPUI's test dispatcher does not run tokio
  tasks, so views never see a real `matrix_sdk::Client`. A `FakeAccount`
  implements `AccountHandle` with scripted streams: room-list diffs,
  `Vec<VectorDiff<TimelineRow>>` batches, send results, pagination
  responses and status values. It records every command the UI sends.
  Tests assert, for example, that a `Set` diff keeps the selected row's
  focus, that `Reset` re-selects by stable ID, and that with two fake
  accounts only the focused panel's account receives typing and receipt
  commands (D11).
- **Appearance.** `TestWindow::simulate_appearance_change` exists in
  `gpui-pre` 0.3.14 but cannot be reached from kyubi: `TestWindow` is
  re-exported only `pub(crate)` (`src/platform/test.rs`), and
  `TestAppContext::test_window` is `pub(crate)`
  (`src/app/test_context.rs`). The test seam is therefore the split in
  [Following the OS](#following-the-os). The core's mode function is
  proved and unit-tested. A `#[gpui::test]` calls the workspace's
  `on_os_appearance` directly with `WindowAppearance::Dark` and asserts
  the global `Theme`'s mode for `mode = system` (follows) and
  `mode = light` (ignores). The one line of glue from the
  `observe_window_appearance` callback to that method is left to a
  manual check on each OS or an upstream change
  ([Q58](open-questions.md#settled-by-a-test-or-prototype)).
- **Keymap.** The conflict checker test over defaults and every module;
  a snapshot of the generated keymap schema; round trips of user keymap
  edits in JSONC and TOML, and in YAML under D40's weaker guarantee
  ([Q8](open-questions.md#settled-by-a-test-or-prototype)); a test that
  the snapshot of component bindings survives a reload
  ([Q60](open-questions.md#settled-by-a-test-or-prototype)).
- **Accessibility.** The accessibility contract is held in process
  (2026-12-22, `kyubi-ui`'s `workspace/contract_tests.rs`;
  [testing-and-automation.md](testing-and-automation.md#4-gpui-view-tests)):
  every view test's window has a screen reader connected, and every
  frame it draws is judged by the tree GPUI made for the reader. One of
  its rules is that no dialog stands twice in a panel (2027-01-02). The
  dump of that tree holds no `accessibility_id`, so the
  `accessibility_id` scheme ([Accessibility](#accessibility)) is checked
  only out of process. The out-of-process smoke test over the live OS
  tree is the second half of the CI gate and catches what the helpers
  miss. Screen-reader behaviour is tested outside the gate
  ([Q11](open-questions.md#settled-by-a-test-or-prototype)): NVDA in a
  local session, Orca in the `orca-linux` workflow (2026-12-14).
  *Built differently, 2026-12-03 (M6):* the contract test runs on the
  live window, not `test_support`. It is the `a11y` tier of `just e2e`.
  It opens each view, reads GPUI's own AccessKit tree through
  `kyubi-ctl a11y dump`, and fails on any node whose role a reader
  announces and which has no name: a label, or for a `Label` its value,
  which AccessKit's Windows and AT-SPI adapters announce as its name
  (`label_comes_from_value`). GPUI's `InteractiveText`, which draws a
  message's rich text, writes its text there and has no label (checked
  2026-12-13 in `gpui-pre` 0.3.14, `accesskit_windows` 0.34.0 and
  `accesskit_atspi_common` 0.19.1). On Windows it also reads the OS tree
  and fails on any `accessibility_id` outside the scheme or used twice.
  GPUI's dump records no author ID, so the scheme can only be read from
  the OS tree. The live tree is what assistive technology reads, actions
  and key shortcuts included. The `test_support` layer is not built
  (TODO.md, Accessibility).
- **Rich text.** Proofs of the core sanitizer, fuzzing of the HTML
  parsing in `kyubi-ui`, and golden tests of representative
  `formatted_body` samples.

## Open items

Questions this document depends on, all held in
[open-questions.md](open-questions.md):

- [Q8](open-questions.md#settled-by-a-test-or-prototype): lossless YAML
  editing, for the keymap editor and named layouts in YAML. Answered
  2026-12-01: not losslessly; YAML is editable under D40 anyway.
- [Q11](open-questions.md#settled-by-a-test-or-prototype): screen
  readers and the virtualized timeline; its VoiceOver part is
  [Q127](open-questions.md#settled-by-a-test-or-prototype).
- [Q12](open-questions.md#settled-by-a-test-or-prototype): whether a
  device name an OAuth authorization server derived can be cleared, for
  the account manager's device names.
- [Q43](open-questions.md#settled-by-a-test-or-prototype):
  `ctrl-letter` and `key_char` on macOS and Linux, and `escape` during a
  pending sequence.
- [Q44](open-questions.md#settled-by-a-test-or-prototype): the
  composer's `Composer > Input` overrides, parenthesized predicates and
  IME composition (partly answered 2026-12-14: they parse and win; a
  real IME is untested).
- [Q45](open-questions.md#settled-by-a-test-or-prototype):
  layout-dependent keys and `alt-digit` on macOS.
- [Q48](open-questions.md#settled-by-a-test-or-prototype): raw JSON of
  encrypted rows for feature renderers (answered 2026-12-06: the
  decrypted event).
- [Q58](open-questions.md#settled-by-a-test-or-prototype): testing the
  appearance glue.
- [Q59](open-questions.md#settled-by-a-test-or-prototype): freeing
  decrypted images when a panel closes.
- [Q60](open-questions.md#settled-by-a-test-or-prototype): restoring
  gpui-component's default bindings after `clear_key_bindings`.
- [Q62](open-questions.md#waiting-on-upstream): OS high-contrast
  detection.
- [Q66](open-questions.md#waiting-on-upstream): `LiveRegion` in a pinned
  gpui-component.
- [Q108](open-questions.md#settled-by-a-test-or-prototype): one draft
  shared between two composers without losing IME state.
- [Q109](open-questions.md#settled-by-a-test-or-prototype): whether an
  unmatched pending sequence is typed into a focused text input
  (answered 2026-12-14: yes, unless bound on its own or focus moved).

## Sources

Crate sources were read from the published crates on 2026-11-28. Paths
in the text are relative to each crate's root.

| Source | Version | Where |
|---|---|---|
| `gpui-pre` (snapshot of `zed@f126950`) | 0.3.14 (`accessibility_id` in `src/elements/div.rs` and `src/_accessibility.rs` read 2026-11-29) | <https://crates.io/crates/gpui-pre/0.3.14>; upstream <https://github.com/zed-industries/zed/tree/main/crates/gpui> |
| `gpui-pre-windows` | 0.3.14 | <https://crates.io/crates/gpui-pre-windows/0.3.14>; upstream <https://github.com/zed-industries/zed/tree/main/crates/gpui_windows> |
| `gpui-component` | 0.11.0 (`src/input/textarea.rs`, `src/input/input.rs` and the `.cached(..)` calls read 2026-11-29) | <https://crates.io/crates/gpui-component/0.11.0>; upstream <https://github.com/longbridge/gpui-kit> |
| `gpui-base` | 0.11.0 (`src/input/base/state.rs` read again 2026-11-29 for `input::DeleteToPreviousWordStart`; `src/input/textarea/mod.rs`, `src/input/base/inline_tokens.rs`, `InputAccessibility` and `src/test_support.rs` read 2026-11-29) | <https://crates.io/crates/gpui-base/0.11.0> |
| gpui-kit `LiveRegion` (main only) | `main` at `1c59d661` | <https://github.com/longbridge/gpui-kit/blob/main/crates/component/src/live_region.rs> |
| `accesskit` | 0.24.0 | <https://crates.io/crates/accesskit/0.24.0> |
| `matrix-sdk-ui` | 0.20.0 | <https://github.com/matrix-org/matrix-rust-sdk/tree/matrix-sdk-ui-0.20.0/crates/matrix-sdk-ui> |
| `eyeball-im` | 0.9.1 | <https://crates.io/crates/eyeball-im/0.9.1> |
| Matrix Client-Server API | v1.19 | <https://spec.matrix.org/v1.19/client-server-api/> |
| WCAG | 2.2 | <https://www.w3.org/TR/WCAG22/> |
| WAI-ARIA | 1.2 | <https://www.w3.org/TR/wai-aria-1.2/> |
| Vim help: `windows.txt` (`:only`, `CTRL-W =`; read again 2026-11-29 for `CTRL-W CTRL-H` and `CTRL-W x`), `insert.txt` (`i_CTRL-W`, read 2026-11-29), `options.txt` (`'winfixbuf'`), `version9.txt` (patch 9.1.0147) | `master` at `6cdf6bd0`, read 2026-11-28 | <https://github.com/vim/vim/tree/6cdf6bd07e806306d1961c3e0cc40e3282c023e8/runtime/doc> |
| NERDTree `lib/nerdtree/creator.vim` (`setlocal winfixwidth`) | `master` at `690d061b`, read 2026-11-28 | <https://github.com/preservim/nerdtree/blob/690d061b591525890f1471c6675bcb5bdc8cdff9/lib/nerdtree/creator.vim> |
| VS Code documentation, "User interface" (side bars, panel, preview mode) | live page, read 2026-11-28 | <https://code.visualstudio.com/docs/editing/getting-started/userinterface> |
