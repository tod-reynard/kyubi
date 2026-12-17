# Plan: reconciling the navigator with free split panels

Status: **partly adopted** (researched 2026-12-08). Its navigator was
built on 2026-12-16 ([D91, D94](../architecture.md#decision-records)),
its preview tabs and its drag and drop on 2026-12-17 (D99, D100). The
rest is **proposed** and no code depends on it. Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans).

Terminology follows the glossary in
[architecture.md](../architecture.md#glossary): **panel** (a leaf view
instance, not "pane"), **tab group**, **region** (**centre** and left,
right and bottom **docks**), **navigator** (**account rail**,
**space tabs** and **room tree**), **target link** and **profile**.

## Problem

Two core decisions in Kyubi pull against each other visually and in
daily use:

- **[D38](../architecture.md#decision-records) (hierarchical
  navigator):** an account rail selects one account, space tabs select
  one space, and a room tree shows that space's rooms and subspaces.
  That keeps dozens of spaces and rooms across several accounts
  organized and makes the acting account unmistakable.
- **[D17](../architecture.md#decision-records) (free tiling centre):**
  the centre holds arbitrary split tab groups, and any panel can display
  any `(account, room)` or thread at once — for example Account A's
  `Release Ops` beside Account B's `Home Kitchen` beside Account A's
  thread from a third space.

That creates three distinct sources of friction:

1. **The containment illusion.** In Discord, Slack and Arc, clicking an
   account or workspace tab treats the sidebar as a *container*: the
   entire viewport switches to that account/space. In a split client, if
   changing the account rail replaces the centre, multi-account splits
   break. If it *does not* replace the centre, a visually connected
   frame (like a space tab bar spanning above the centre) lies about
   what is on screen: the top bar says `Work › Engineering` while the
   focused panel shows `Personal › Home`.
2. **Opaque split setup and landing target.** When the user clicks a
   room in the room tree, it is ambiguous *when* a split gets created
   versus *which* existing tab group gets replaced or receives a new
   tab.
3. **Disjoint navigation after splitting.** With three open splits
   across two accounts, users lose track of (a) which rooms/accounts are
   currently open on screen and (b) how to quickly jump the room tree to
   the focused split's sibling rooms without re-drilling through account
   and space tabs.

Note on the existing Kurogane design proposal
([kurogane/README.md](../design/proposals/kurogane/README.md),
2026-12-08): Kurogane already introduced strong behavioural ideas
(navigator-not-container, two-tier presence pips, explicit sync button),
**but** two parts differ from this plan: (1) its L-frame extends the top
space tab bar across the full window above the centre stage, triggering
the containment illusion unless moved inside the left dock; and (2) its
single focus-following right members dock is replaced here by an
independent member list inside each room panel.

## Options evaluated

| Model | Prior art | Multi-account side by side (R4)? | Visual honesty (no mismatch) | Screen width efficiency (at 1440 px) | Keyboard ergonomics |
|---|---|---|---|---|---|
| **A. Account/space as container** (switching replaces centre) | Discord, Slack, Arc Spaces, tmux sessions | **No** (breaks R4) | High | High | Simple |
| **B. Per-panel embedded navigator** (every split has its own space tabs + room tree) | Multiple side-by-side browser windows | Yes | High | **Poor** (two ~28 em trees consume ~720 px, leaving ~340 px per timeline) | Repetitive focus hops |
| **C. Multi-select rail & space tabs** (Ctrl-click shows several accounts/spaces in one tree) | Multi-select filters in dashboards | Yes | Medium | High | High load **if flat/primary**; clean as an **opt-in grouped modifier** on top of D |
| **D. Decoupled browser + "On screen" list + target beacon + split-first open** (recommended) | VS Code Explorer + *Open Editors*, Zed Project Panel, Obsidian *Reveal active file*, IntelliJ *Select Opened File*, Emacs `ace-window` | **Yes** | **High** (once navigator chrome does not wrap the centre!) | **High** | Strong; works identically at 1 or 6 panels |
| **E. Named layout perspectives** (switch whole multi-split arrangements) | Obsidian Workspaces, Emacs `tabspaces`, Vivaldi Sessions | Yes (within a perspective) | High | High | Strong complement to D |

Why **Model B** fails as the default yet remains valuable: on a 1440 px
laptop, duplicating the room tree per split starves every timeline below
comfortable 60–72 ch reading width. On a 3440 px ultrawide, however, two
independent navigators are genuinely useful — and D17
**already supports** opening a second `Navigator` panel and pointing its
`Link::Target` at the right split (`space l t`). Keep Model B as an
opt-in layout preset (`dual-navigator`), never the default.

Why **Model C** fails as the *primary* mechanism, yet works well as an
**optional modifier** over Model D: flattening multiple spaces into one
shuffled list forces the user to track hidden toggles and destroys
spatial muscle memory, and fuzzy search (`secondary-k`) is still faster
for quick one-off splits. However, keeping plain clicks
**single-select** while letting `ctrl-click` (and keyboard toggle
actions) **additively select a subset of accounts or spaces rendered as
distinct grouped sections** gives power users multi-space monitoring
(and unifies single-account, subset, and D38's "all accounts" into one
non-empty-set model) without cluttering normal browsing.

## Recommended design: Model D + Model E (+ optional Model C multi-select)

Make the navigator unambiguously a **catalogue/browser** (like a file
tree in Zed or VS Code), make the centre unambiguously a
**stage of independent room panels**, and bridge the two with seven
concrete rules.

### 1. Break the containment illusion in physical geometry

The space selector must visually belong to the **room tree**, never wrap
over the **centre**. Compare the physical layouts for the navigator's
three parts (revising the earlier draft after owner feedback on
**2026-12-08** favouring
**horizontal account chips over a single vertical space rail**):

| Geometry | Description | Max visible spaces before scroll | Readable text space labels? | Width cost | Containment illusion? |
|---|---|---|---|---|---|
| **G1. D38 single column** (current M6) | Account rail + horizontal space tabs inside 28 em left dock | 2–3 (clipped in the README's screenshot of 2026-12-08) | Only 2–3 | ~28 em | None |
| **G2. Horizontal account strip + single vertical space rail** (**preferred, 2026-12-08**) | Compact top avatar row (`~40 px`, 2–9 accounts as profile pictures or initials on MXID-hashed colours, no 3-letter tags, plus `+` and sync) across the left dock, above `[Space rail 44–48 px \| Room tree 220–250 px]`. Optional toggle widens the space rail to icon+label (`~168 px`) | **12–20 vertically**, plus pinned icons (All, DMs, Unspaced) | Icon/monogram when narrow; **full text** when widened (~408 px) | **~275–300 px** narrow (~408 px expanded; collapsible / auto-hide) | **None** — everything stays strictly inside the left dock |
| **G3. Horizontal account strip + stacked text space list** | Same top account chip row over a resizable vertical split: scrollable text space list above room tree (zero icon rails) | 6–12 depending on split height | **Yes** | ~270 px | None |
| **G4. Single accordion rail** | One vertical far-left rail; only the browsed account expands downward to show its space icons joined by a coloured line | 10–18 | Icon/monogram | ~280 px | None (switching accounts shifts icon positions vertically) |
| **G5. Account strip + searchable space popover** (compact fallback) | Top account chip row + active space dropdown pill (`space s`) and pinned All/DM/Unspaced icons above room tree | Unlimited inside popover | **Yes** (inside popover) | ~260 px | None |
| **G6. Dual vertical rails** *(rejected)* | `[Account rail 44 px \| Space rail 44 px \| Room tree 240 px]` | 12–20 | Icon/monogram | ~328 px | None, **but** two adjacent stacks of small icons with unread dots look cluttered (Rambox/Ferdium "wrapper" look) and leave ~80% of the account rail empty for 2–6 accounts |
| **G7. Kurogane full-width top space bar** | Vertical left account rail + horizontal space tabs spanning above the centre | 8–12 | **Yes** | ~284 px + `42 px` top | **Yes** — bar runs across panels from other spaces/accounts (cutting it at the dock divider collapses it back to G1's 2–3 tabs) |

**Selected candidate (`G2`, 2026-12-08):** horizontal account chips over
**one** vertical space rail inside the left dock, with
**`G5` (space switcher popover)** as the automatic fallback when the
left dock narrows below ~20 em:

```text
+----------------------------------+------------------------------+
| (K) (FX) (M) (SG) [+]     [sync] | Centre splits                |
+------+---------------------------+                              |
| All  | v On screen (if >= 2)     | (K) Rust & Verus | (FX) Field|
| DM   |   1: (K) Rust & Verus     |                  |  Notes    |
| ---- |   2: (FX) Field Notes     |                  |           |
| MC   | v Matrix Core             |                  |           |
| OP   |   Rust & Verus            |                  |           |
| SC   |   > Verification          |                  |           |
| RG   |   GPUI Dev                |                  |           |
+------+---------------------------+------------------------------+
```

Why `G2` fits best:

- **Matches real cardinality.** Most users have 2–6 accounts (and up to
  8–9 fit cleanly as compact profile-picture avatars — or deterministic
  initials on an MXID-hashed colour when no avatar is set, with no
  3-letter tag — across a ~296 px dock; 10+ wrap onto a second row or
  scroll horizontally) and 5–25 spaces per account (which need vertical
  space, not horizontal tabs).
- **One vertical rail, not two.** Avoids `G6`'s competing adjacent icon
  columns while keeping the familiar Element/Discord single-rail shape.
- **Strictly inside the left dock.** Leaves the top of the centre clear
  for each tab group's own tab strip and breadcrumb
  (`(avatar) Matrix Core › Rust & Verus`), so browsing state never looks
  like it owns unrelated split panels.
- **Handles iconless spaces.** Because Matrix spaces often lack
  distinctive avatars (and avatars wait on Q73), a single toggle widens
  the space rail to ~168 px icon+label rows (or opens `space s` fuzzy
  search), and every narrow entry carries a colour tint, monogram,
  tooltip, accessible label and keyboard hint.
- **Preserves D17's single-panel dock model.** Hiding or auto-hiding the
  left dock collapses the whole browser in one keystroke (`space d h`),
  and opening a second target-linked navigator on an ultrawide stays
  clean.

*Note on the earlier draft:* a "segmented top bar" cut off at the
left-dock divider was removed because it cannot hold more than 2–3
horizontal text tabs inside ~280 px without becoming `G5`'s dropdown.

### 2. Separate "browsing" from "showing", with optional additive multi-select

- **Plain click / bare shortcut is always single-select:** clicking an
  account chip across the top of the dock (`navigator::BrowseAccount`)
  or a space on the vertical space rail (`navigator::ShowTab`) replaces
  the current browse selection and updates **only** what the room tree
  lists. Every open centre panel stays untouched.
- **Optional additive multi-select (Model C modifier, noted
  2026-12-08):** `ctrl-click` — or named actions
  `navigator::ToggleAccount` and `navigator::ToggleSpace` (D25) — adds
  or removes an account chip or space entry from the current browse set:
  - **One unified model:** single-account (`|accounts| == 1`), custom
    subset (`1 < |accounts| < N`), and D38's proposed *"all accounts"*
    view (`|accounts| == N`, via an explicit `All` toggle chip/action)
    all share the same non-empty selection set inside `kyubi-core`
    (always scoped to one profile, D37).
  - **Sectioned, never flat-shuffled:** when more than one account or
    space is selected, the room tree renders
    **one collapsible section header per selected `(account, space)`**
    in stable rail order (e.g. `v (K) Matrix Core`, then
    `v (K) Release Ops`, then `v (FX) Field Notes`). Toggling a second
    space on appends its section without reshuffling rows inside the
    first! Every room row stays one `(account, room)` entry with its
    account avatar (profile picture or deterministic initials on an
    MXID-hashed colour, never merged across accounts, preserving D38 /
    Q16); a room in two selected spaces appears under each section.
  - **Per-account space scoping (preserves D59):** selected spaces are
    keyed by `(AcctRef, SpaceTab)`, never filtering one account's rooms
    by another account's space. Toggling an account *off* drops its
    spaces from the active space set; if none remain, selection falls
    back cleanly to the first surviving account's pinned/default tab.
    Toggling off the *last* selected account or space is a no-op (the
    selection set is always non-empty).
  - **Zero sticky-filter surprise:** whenever more than one account or
    space is active, a compact clear pill appears at the top of the tree
    (`2 accts · 2 spaces ×`). Pressing `escape` (or plain-clicking any
    single chip/space) snaps straight back to single-select.
- **Two-tier presence marks** on the account strip and space rail answer
  two questions at once:
  1. *What am I browsing?* — full primary edge bar / bottom underline +
     filled highlight on each selected account chip and selected space
     entry.
  2. *What is live on screen right now?* — small secondary pip(s) in the
     account's colour on every account chip and space that owns at least
     one *visible* centre panel (and a dimmer hollow pip for background
     tabs). Unread/mention badges sit on the opposite corner so presence
     and unreads never collide.

### 3. Add a collapsible "On screen" section at the top of the room tree

Modelled directly on VS Code's **OPEN EDITORS** list:

- **Hidden when only one panel is open** (zero clutter in simple use).
- **Shown automatically once ≥ 2 panels exist** (collapsible, setting
  `navigator.show_open_panels = "auto" | "always" | "never"`).
- Lists every open centre panel grouped by tab group (`Group 1`,
  `Group 2`), showing each panel's account avatar (profile picture or
  initials on its MXID-hashed colour), room/thread name, unread dot and
  a close button (`x`).
- Clicking/pressing `enter` focuses that panel; dragging or pressing
  move keys reorders tabs across groups; clicking the group header sets
  the navigator's **target link** (`Link::Target`) to that group!
- Solves cross-account split awareness without merging room trees: you
  can browse Account C's unspaced rooms while still seeing both Account
  A and Account B's live panels pinned at the top.

### 4. Make split creation and target landing effortless and obvious

A user should never guess where the next room click lands, or memorize
an obscure chord just to put two rooms side by side:

1. **Live target beacon.** When the centre holds ≥ 2 tab groups and the
   navigator is focused (or hovered over a room entry), highlight the
   destination tab group's frame with `focus_ring` (distinct from the
   focused group or labelled `← Opens here`). With 1 tab group, draw no
   extra indicator.
2. **Self-sufficient empty-split creation (`+ Split`).** Splitting a
   room with `ctrl-w v` / `ctrl-w s` creates a duplicate of the current
   room today; add `workspace::NewSplitRight` / `NewSplitDown` (plus a
   quiet split icon in the centre tab bar) that opens a **new group
   showing the start panel with an inline fuzzy room picker across all
   profile accounts**! Opening a cross-account split then takes: *click
   `+ Split` (or press `space w v`), type 3 letters, press `Enter`* —
   the navigator does not even need to move.
3. **VS Code-style preview tabs and direct split actions (preferred
   default, 2026-12-08):**
   - **Single-click** (or `navigator::OpenPreview`: `p` keeping focus in
     the navigator for a no-receipt glance under D11, `enter` opening
     and focusing) opens the room as the target group's **preview tab**,
     replacing that navigation panel's existing preview tab. Moving the
     highlight with `j`/`k` still never opens a room or starts a room
     subscription.
   - **Double-click** (or `navigator::OpenTab`, `shift-enter`; also
     double-clicking the tab itself or running `panel::KeepOpen`,
     `shift-p`) opens the room as a **kept (non-preview) tab** — or
     promotes the existing preview tab in place.
   - **Promotion rule refinement vs `ui-and-keyboard.md`:** the earlier
     draft in [ui-and-keyboard.md](../ui-and-keyboard.md#preview-panels)
     ends a preview the moment focus enters it. Under that rule,
     clicking Room A to scroll and then Room B would pile up tabs. To
     keep single-room chat browsing clean,
     **scrolling or focusing a preview does *not* promote it**; only
     double-clicking, running `panel::KeepOpen`, moving the panel,
     changing the navigator's target link, or typing a non-empty draft
     (or sending a message) promotes it — matching VS Code's
     edit-to-keep convention. Setting `navigator.click_action` defaults
     to `"preview"` (with `"new_tab"` and `"replace_active"` as
     alternatives). Open-existing (D17 rule 1) still runs first:
     single-clicking a room already open in a kept tab focuses/reveals
     that tab instead of opening a second preview.
   - **`v` / `s`** (or `alt-click`, middle-click, subtle hover split
     button on the row, or `ctrl-v` / `ctrl-s` in the quick switcher):
     open **directly in a new vertical/horizontal split** beside the
     target group.
   - **Open-into-group (`o` + hint label, or `1..9` chord)**: labels
     every visible centre tab group with `a`, `b`, `c` (reusing
     `kyubi-core` hint labels!) and drops the selected room straight
     into that group (Emacs `ace-window` pattern).
   - **Drag-and-drop drop zones (mouse convenience, mapped to the same
     actions, D25)**: dragging a room entry from the tree, an
     `On screen` item, a tab, or a single-panel header (when its tab bar
     is auto-hidden) over any centre group lights up 5 zones (top/bottom
     edge = horizontal split; left/right edge = vertical split; centre
     or tab bar = open as tab / reorder). Dropping onto an empty split
     fills it directly.
4. **Hide the tab bar on single-panel groups (default `"auto"`).** A tab
   group displaying **only 1 panel** hides its tab bar entirely — both
   when unsplit *and* inside each side of a split view
   (`tabs.visibility = "auto" | "always"`, default `"auto"`). Combined
   with preview tabs, default single-room and two-room layouts look like
   a standard Matrix client with zero tab chrome; the moment a group
   holds ≥ 2 panels (for example, after double-clicking a room to keep
   it and single-clicking a second room as a preview),
   *only that group's* tab bar appears (with the preview tab
   italicized). Even with its tab bar hidden, every panel's own
   **room header** keeps all identity and target cues: account colour
   edge notch + avatar, room name + subtle space breadcrumb when split
   (`Matrix Core › Rust & Verus`), encryption lock, incoming link chip
   (`← Nav` / `← threads`), a quiet pin/keep button showing whether the
   sole panel is a replaceable preview or kept, the member-list toggle,
   and the single-line composer's explicit account MXID, encryption
   state and full `#alias:host` (or room name when the room has no
   canonical alias).

### 5. Explicit navigator sync (`navigator.sync`), not jarring jumps

Moving focus between `[Acct A: #ops | Acct B: #alerts]` to compare two
messages must not yank the room tree back and forth by default.

- **`navigator.sync = "manual"` (default):** focusing a centre panel
  leaves the navigator alone. Whenever the focused panel differs from
  the navigator's browsed `(account, space)`, a subtle crosshair button
  in the navigator header (`navigator::RevealFocused`, `space n s`)
  lights up (tooltip: *"Locate focused room in navigator"*). Triggering
  it switches the account rail, selects the room's primary/inherited
  space (or *Unspaced* / *DMs*), expands parent subspaces and scrolls
  the room row into view.
- **`navigator.sync = "follow_focus"` (opt-in):** automatically runs
  `RevealFocused` whenever focus settles on a different room or thread
  panel. (Never fires on preview glances.)
- For rooms belonging to *multiple* spaces (allowed in Matrix), if the
  navigator is already showing one of those spaces for that account,
  `RevealFocused` keeps the current space instead of jumping away;
  otherwise it picks the room's primary settings-inheritance space
  (`SR-6` / canonical parent, decided deterministically in
  `kyubi-core`).

### 6. Per-panel inline member sidebar (not a focus-following right dock or overlay)

Owner preference (**2026-12-08**, refined **2026-12-09**): the member
list belongs **inside each room panel as an inline right sidebar**
(`timeline::ToggleMembers`), **not** as a single shared right-dock
sidebar that swaps contents whenever focus moves between splits
(replacing Kurogane's focus-following right dock proposal), and **not**
as a floating overlay covering timeline messages.

- **In a split view, each room panel owns its own inline member
  sidebar.** Viewing two rooms side by side can show both member lists
  simultaneously — no jarring jump on focus change, direct side-by-side
  comparison of room membership and verification shields, no occluded
  messages, and zero ambiguity about which account/room a member list
  represents ([D11](../architecture.md#decision-records)).
- **Independent toggle & narrow-width handling.** Each `Timeline` panel
  stores its own `members_open: bool` flag (persisted with the layout).
  Opening the member sidebar narrows that panel's timeline inline
  (`~180–200 px`); if a split feels too narrow on a laptop screen, the
  user collapses that panel's member sidebar (`timeline::ToggleMembers`)
  or hides the left navigator dock (`space d h`) rather than letting a
  floating drawer cover message text. On `1920 px+` / ultrawide monitors
  (or single-room views), member sidebars sit comfortably inline beside
  their timelines.
- **Standalone `Members` view stays available.** Under D17, a user can
  still open a dedicated `ViewKind::Members` panel manually in a dock or
  split bound to a fixed `(account, room)` context if wanted; it just is
  not the default focus-following sidebar.

### 7. Named layout perspectives (Model E) as the workspace-switching layer

Users who *want* Discord/Arc-style one-click context switches ("switch
my whole window from one multi-split arrangement to another") can use
**perspectives** (building directly on Kyubi's already-planned named
saved layouts, `space w o` / `space w s`, `TODO.md` line 269):

- Each perspective stores a full centre tree (with contexts, sealed
  under D32 in session state) plus dock visibility.
- Keyboard and palette driven (`space w o` / `space w s`) by default;
  compact titlebar perspective pills stay **off by default** (opt-in
  once the user saves layouts) so they do not clutter the window bar or
  look like `D37` profile switchers.
- Switching perspectives swaps the *entire* stage atomically, keeping
  drafts and sync streams alive without tearing down accounts, and a
  single perspective freely mixes accounts and spaces.

## Impact on `kyubi-core` and existing decisions

- **D17 (accepted):** completely preserved — four regions, verified
  arena, `Link::Target`, open-existing, previews and thread places stay
  intact.
- **D38 (accepted in part):** refined to flip axes inside the left dock
  (**G2**: horizontal account chip strip above a single vertical space
  rail, instead of vertical account rail + clipped horizontal space tabs
  in `G1`) and add the `On screen` section and
  `navigator::RevealFocused`.
- **D59 (accepted):** preserved — each selected space entry is keyed by
  `(AcctRef, SpaceTab)`, so multi-select never filters one account's
  rooms by a space another account joined (no cross-account `SpaceList`
  panel needed).
- **New verified core functions (`kyubi-core::layout` /
  `kyubi-core::room_list`):**
  - `BrowseSelection` (non-empty `accounts: Vec<AcctRef>` and
    `spaces: Vec<(AcctRef, SpaceTab)>`) with `select_single`,
    `toggle_account`, `toggle_space` and `select_all_accounts` — proved
    always non-empty, duplicate-free, profile-scoped, and pruning
    dropped accounts' spaces with a safe fallback (`RL-16` style).
  - `open_in_group(layout, group_id, context, mode)` (for `o` + hint
    target and drag-and-drop zones, preserving `WF-1..WF-17` and
    open-existing).
  - `open_empty_split(layout, group_id, axis)` (adds a new sibling tab
    group containing a `Start` panel with inline picker — preserves
    `WF-9` start-panel invariant).
  - `reveal_space(current_space, room_spaces, canonical_parent)` (keeps
    current space when valid, else picks deterministic target tab).
  - `rail_presence(layout, browsed_acct, browsed_space)` (computes the
    two-tier browsing / visible / background-tab flags per account and
    space without exposing identifiers).
  - `preview_promote` rule updated so focusing/scrolling a preview keeps
    it replaceable (`Preview`), while explicit keep (`KeepOpen`),
    double-click/`OpenTab`, move, link change, or a non-empty draft
    promotes it; tab-bar visibility (`panels.len() >= 2` when
    `tabs.visibility == Auto`); and per-panel `members_open` inline
    sidebar persistence (no floating overlay).

## Phased implementation plan

1. **Phase 1 — Interactive mockup check.** Prototype
   **G2 (horizontal account avatars over a single vertical space rail)**
   — testing both narrow icon/monogram mode (`44–48 px`) and expanded
   icon+label mode (`~168 px`), plus `2`, `4` and `9` accounts — at
   `1440 × 900` and `1024 × 720`, with 1, 2 and 3 cross-account splits,
   the `On screen` section and the live target beacon. Single-select G2
   navigator, auto-hidden single-panel tab bars, and inline member
   sidebars are confirmed by D91, D94 and D98 (living spec in
   [docs/design/README.md](../design/README.md)); multi-select and
   drag-and-drop split targeting remain proposed.
2. **Phase 2 — Core layout edits & presence model.** Add
   `open_in_group`, `open_empty_split`, `reveal_space`, `rail_presence`
   and pinned-tab protection in `kyubi-core` with Verus proofs.
3. **Phase 3 — Navigator ergonomics in `kyubi-ui`.**
   - *3a (core single-select):* ship `G2` rail geometry, VS Code-style
     single-click preview / double-click kept tabs (with single-panel
     tab-bar hiding under `tabs.visibility = "auto"`), per-panel inline
     member sidebars (`timeline::ToggleMembers`), two-tier presence
     pips, collapsible `On screen` list, live target beacon,
     `navigator::RevealFocused` (`space n s`), `navigator.sync`, inline
     picker on new empty splits, `v`/`s` row hover buttons, and
     drag-and-drop split zones (all backed by named actions +
     `kyubi-ctl` E2E tests).
   - *3b (additive multi-select):* wire `ctrl-click` /
     `navigator::ToggleAccount` / `navigator::ToggleSpace`, grouped
     `(avatar) Space` section headers in the room tree, the active
     multi-select clear pill and `escape` reset on top of the verified
     `BrowseSelection` set.
4. **Phase 4 — Named perspectives.** Build on the existing named-layout
   TODO item (`space w o` / `space w s` / `space w r`) with optional
   (off-by-default) titlebar perspective pills sealed under D32.

## Candidate open questions

1. Should **G2**'s horizontal account avatar strip *scroll* or *wrap*
   onto a second row when a profile has more accounts than fit across
   the left dock (e.g. > 8)? And should the vertical space rail support
   a quick toggle between `44–48 px` icons/monograms and `~168 px`
   icon+label rows (recommended: yes)? (Owner expressed preference for
   **G2** on 2026-12-08; formally record in a D38 update once mocked
   up.)
2. For **VS Code-style preview tabs** (owner preference, 2026-12-08):
   should **typing a draft / sending** in a preview tab automatically
   promote it to a kept tab (like editing a preview file in VS Code), or
   should only explicit double-click / `shift-enter` / `panel::KeepOpen`
   promote it? And should single-clicking a room in the tree keep focus
   in the navigator (no automatic read receipt under D11 until
   clicking/entering the room) or move focus straight into the room?
3. **Per-panel inline member sidebar (owner preference, 2026-12-09):**
   keep the member list strictly as an
   **inline sidebar inside each panel** (no floating overlay covering
   messages), collapsed per panel by the user when a split is narrow.
4. Should the `On screen` section in the room tree appear automatically
   when ≥ 2 centre panels exist (`"auto"`), or stay opt-in?
5. When drag-and-drop splits a room onto a centre edge, should a room
   already open in another group *move* into that new split instead of
   just focusing its old spot? (Recommended: yes on drag; `v`/`s`
   focuses or moves explicitly.)
6. When two accounts are multi-selected and both have joined the *same*
   Matrix space, should the vertical space rail show
   **two tagged entries** (one per `(account, space)`, simpler and
   strict under D59) or **one shared entry** whose room tree lists each
   account's rooms in separate sub-sections? (Same question noted in D59
   / Q16.)

## Sources

- Local design records: [architecture.md](../architecture.md) (D8, D17,
  D37, D38, D59),
  [ui-and-keyboard.md](../ui-and-keyboard.md#the-workspace-model),
  [design-language.md](../design-language.md),
  [kurogane/README.md](../design/proposals/kurogane/README.md).
- VS Code editor groups, preview mode & Open Editors pattern:
  <https://code.visualstudio.com/docs/editing/getting-started/userinterface>
- Sidebar navigation patterns & Slack dual-column teardown (checked
  2026-12-08):
  <https://www.setproduct.com/blog/sidebar-navigation-ui-design>
