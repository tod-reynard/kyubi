# Profile network map

A design plan for an interactive 2D force-directed **Network Map** panel
showing the active profile's locally synced Matrix topology — spaces,
rooms sized by both membership count and message activity, active
people, own profile accounts, directed canonical vs. non-canonical space
relationships, and live message signals — with zero network requests and
zero new third-party crates. Written on **2026-12-28** from the research
in [2026-12-28-network-map.md](../research/2026-12-28-network-map.md).

Status: **accepted as [D1070](../architecture.md#decision-records)** on
**2026-12-28** (being built; its candidate defaults are adopted as
proposed in D1070). Interactive mockup:
[workspace.html?scene=network](../design/mockups/workspace.html?scene=network)
([overview](../design/mockups/workspace-network-dark.png),
[room inspector](../design/mockups/workspace-network-inspector-dark.png)).

## Contents

- [1. Goals and invariants](#1-goals-and-invariants)
- [2. User experience and visual grammar](#2-user-experience-and-visual-grammar)
  - [2.1 Panel placement and navigation](#21-panel-placement-and-navigation)
  - [2.2 Visual encoding channels](#22-visual-encoding-channels)
  - [2.3 Toolbar, canvas HUD, and node inspector](#23-toolbar-canvas-hud-and-node-inspector)
  - [2.4 Mouse, keyboard, accessibility, and reduced motion](#24-mouse-keyboard-accessibility-and-reduced-motion)
- [3. Local data pipeline (zero network requests)](#3-local-data-pipeline-zero-network-requests)
  - [3.1 Per-account snapshot collector](#31-per-account-snapshot-collector)
  - [3.2 Profile-level unification and opaque handles](#32-profile-level-unification-and-opaque-handles)
  - [3.3 Live message signal feed](#33-live-message-signal-feed)
- [4. Architecture: Verus core vs. GPUI shell](#4-architecture-verus-core-vs-gpui-shell)
  - [4.1 kyubi-core::network_map (Verus-verified decisions)](#41-kyubi-corenetwork_map-verus-verified-decisions)
  - [4.2 kyubi-ui::network_map (EX-1 physics and rendering)](#42-kyubi-uinetwork_map-ex-1-physics-and-rendering)
  - [4.3 Speed and memory](#43-speed-and-memory)
- [5. Named actions, keybindings, settings, and kyubi-ctl](#5-named-actions-keybindings-settings-and-kyubi-ctl)
- [6. Phased roadmap and verification](#6-phased-roadmap-and-verification)
- [7. Candidate open questions](#7-candidate-open-questions)

## 1. Goals and invariants

- **One-glance map of the active profile.** Answer questions a room tree
  hides: which spaces and rooms overlap across accounts, which large
  rooms are quiet vs. which small rooms are active right now, who
  bridges multiple communities, and how nested or cross-listed spaces
  connect.
- **Zero extra network traffic (D11, D16, D23).** Opening, filtering, or
  keeping the Network Map open triggers **no** Matrix HTTP requests —
  never `GET /rooms/{roomId}/members`, never `/hierarchy`, never
  per-room history fetches. All data comes from local synced state and
  each account's encrypted local `MessageIndex` (D890).
- **Strict profile isolation (D37, D134).** Only accounts running in the
  window's active profile appear. Inactive profiles and other profiles'
  accounts are never read or merged.
- **No raw Matrix identifiers outside `kyubi-matrix` (D22, D92).**
  `kyubi-ui`, `kyubi-core`, `accessibility_id`s, `kyubi-ctl` snapshots,
  and logs never see raw room IDs, MXIDs, or homeserver names.
- **Logic in the verified core (D15).** Graph unification, canonical vs.
  listed space-edge classification, filtering, integer metric
  normalization, multi-account open checks, and keyboard focus steps
  live in `kyubi-core` inside `verus!`. Only floating-point physics and
  canvas projection stay in `kyubi-ui` under `EX-1`, backed by Kani
  bounds checks (D109).
- **Mouse and keyboard alike (D25, D200).** Every interaction is a named
  GPUI action with keyboard bindings, palette entries, and `kyubi-ctl`
  support.
- **Zero new third-party crates (D842, D137).** Runs on stock
  `gpui 0.3.0` with a bespoke ~400-line 2D Barnes–Hut Verlet solver and
  GPUI `canvas` rendering (with already-locked `tiny-skia 0.12.0` as an
  optional backdrop rasterizer if dense-graph benchmarks need it).

## 2. User experience and visual grammar

### 2.1 Panel placement and navigation

Add `ViewKind::NetworkMap` in `crates/kyubi-ui/src/views.rs` alongside
`PrivacyDashboard`, `Notifications`, `Tasks`, and `ThemeEditor`:

- Opens in the centre region (or any split/tab group) from the command
  palette (`Network map`), the new-tab panel (`ViewKind::OFFERED`), or
  an optional titlebar / navigator button.
- Integrates with workspace target links (D17): opening a room from the
  map (double-click, `Enter`, or the inspector's **Open room** button)
  opens its timeline in the panel's target tab group without replacing
  the map itself when placed in a split.
- If the selected room is visible to only one account in the active
  profile (or the account filter is narrowed to one account), it opens
  directly as that account. If the map is in `All accounts` mode and two
  or more accounts see the room, Kyubi asks which account to open it
  with (or lets the user pick directly in the inspector's **Seen by**
  chips), upholding D11 and the wrong-account guard (component 102).

### 2.2 Visual encoding channels

Each visual property carries one meaning so identity colours, entity
kinds, room metrics, space hierarchy, and live traffic never compete:

| Channel | Encodes | Rule |
|---|---|---|
| **Hue** | Identity (`kyubi-core::theme`, D106/D116) | Deterministic `hashed_colors` slot from the node's opaque identity seed, consistent across dark, light, high-contrast, and custom themes |
| **Silhouette** | Entity kind | **Space**: double-framed flat-top hexagon with centred monogram; **Room**: rounded square; **Person**: filled circle; **Your account**: double-ringed rounded-square chip (dashed outer ring when paused) |
| **Outer square side (rooms)** | Total memberships (`joined_members_count`) | Log-scaled width so 10-member and 1,000-member rooms both fit comfortably |
| **Inner core fill, border weight & radial halo (rooms)** | Activity (`msgs/day` in active window) | Log-scaled inner rounded square + opacity + soft radial glow (glow omitted in high-contrast schemes). Large quiet rooms appear as wide hollow squares; small busy rooms appear as tight saturated squares |
| **Multi-account pip** | Shared visibility within profile | Small corner dot in the theme's `link` colour on any room or space seen by 2+ accounts of the active profile |
| **Solid curved directed arc** | Canonical parent (`m.space.parent`, `canonical: true`, validated) | Parent-coloured curved arc with arrowhead; drives stronger layout clustering and holds rooms close to their space |
| **Dashed curved directed arc** | Non-canonical listing (`m.space.child` without canonical parent) | Lighter dashed curved arc with arrowhead; gentler spring tension |
| **Outline of a space** | What is in the space, at any depth | A Venn diagram: two outlines overlap only around what is in both spaces (D1292) |
| **Line between two people** | A direct chat, or replies and mentions | Wider for more messages, fainter without a direct chat (D1291, D1295) |
| **Size of people and spaces** | Messages in the active window; members | Log-scaled. A space counts its rooms' members too where the user wants that (D1294) |
| **Symmetric opposite arcs** | Mutual or cyclic space listings | Opposing directed arcs curve apart symmetrically with clear arrowheads; treated as normal directed Matrix state without warning chrome |
| **Hairline edge + moving comet + arrival ripple** | Membership + live message | Quiet hairline between person (or own account) and room; incoming synced messages launch a sender-coloured comet along the edge that triggers a brief room flash and rounded-square ripple on arrival |

### 2.3 Toolbar, canvas HUD, and node inspector

Matching the mockup in
[workspace.html?scene=network](../design/mockups/workspace.html?scene=network):

- **Panel header:** title (`Network map`), active profile summary
  (`local synced state · zero network requests`), and **Live / Paused**
  signals toggle (`Space`).
- **Filter toolbar:**
  - **Account filter chips:** `All accounts` plus one chip per running
    account in the active profile (with each account's avatar/marker).
  - **Room sizing mode:** `Dual: Members + Activity` (default),
    `Members` (outer size only), or `Activity` (size by msgs/day only).
  - **Activity window:** `24h`, `7d` (default), `30d`, `All`.
  - **Layer toggles:** `Hierarchy`, `Hulls`, `People`, and
    `Labels: auto | all | none`.
- **Canvas HUD overlays:**
  - Top-left compact count pill (`S spaces · R rooms · P people`, plus a
    muted `partial activity` indicator if `MessageIndex` backfill is
    still running).
  - Bottom-left collapsible **Visual key** legend.
  - Bottom-right zoom strip (`−`, zoom `%`, `+`, `Fit`, `Re-settle`).
  - Screen-space collision-avoided labels (priority: hovered > selected
    > spaces & accounts > prominent rooms > people at high zoom) and a
lightweight hover tooltip.
- **Right-hand inspector (shown when a node is selected):**
  - Entity badge, name, kind, and quick actions (**Open room** /
    **Open as…**, **Pin / Unpin**).
  - For rooms: dual progress meters for **Memberships** and
    **Activity (msgs/day)** plus encryption status and activity coverage
    note.
  - **Seen by profile accounts:** chips for every account in the active
    profile that knows the node.
  - **Spaces:** parent spaces ordered with `canonical` first, then
    `listed`; clicking any entry focuses and pans to that node.
  - **Child rooms & subspaces:** ordered canonically, with member and
    activity summary.
  - **Active members shown** (for rooms) or **Connected rooms** (for
    people/accounts), capped with keyboard-navigable rows.

### 2.4 Mouse, keyboard, accessibility, and reduced motion

- **Mouse alone (D200):**
  - Click a node to select it and open the inspector; click background
    to clear selection.
  - Drag a node to pin it while surrounding nodes re-settle live;
    double-click a pinned node to unpin it.
  - Double-click an unpinned room to open its timeline.
  - Drag empty background to pan; scroll wheel zooms around the pointer;
    double-click empty background to fit the whole graph.
  - Right-click any node for a context menu: *Open room* (or
    *Open as…*), *Focus neighbourhood*, *Pin / Unpin*,
    *Toggle inspector*.
- **Keyboard alone (D200):**
  - Key context `NetworkMap` when the canvas is focused.
  - `Tab` / `Shift-Tab` cycles spaces and prominent rooms; arrow keys /
    `h j k l` step to the nearest visible node in that direction (or `n`
    / `p` across connected neighbours of the selected node).
  - `/` opens an in-panel node filter/jump prompt that matches visible
    node names and pans to the selection.
  - `Enter` opens the selected room (or focuses a space's
    neighbourhood); `i` toggles the inspector; `x` pins/unpins the
    selected node; `+` / `-` / `0` zoom in, out, and fit; `r` re-settles
    the layout; `Space` pauses/resumes live signals; `Escape` clears
    selection.
- **Accessibility & reduced motion:**
  - Every toolbar button, legend toggle, inspector row, and canvas
    controls strip carries a role, accessible label, and stable
    `accessibility_id` free of Matrix identifiers (D25).
  - The canvas exposes a `Graph` / `List` summary semantics node plus
    announced selection changes (`kyubi-core::announce`) when moving
    selection by keyboard.
  - When `cx.reduce_motion()` is true: live comets, ripples, and
    continuous animation frames stay off; the force simulation runs its
    settling iterations to completion on a background task and displays
    the static converged layout at once.
  - High-contrast themes disable translucent radial halos and soft space
    hulls, drawing solid borders and distinct dash patterns instead.

## 3. Local data pipeline (zero network requests)

```mermaid
flowchart LR
    subgraph matrix["kyubi-matrix (per active-profile account)"]
        rooms["Room summaries<br/>joined_members_count, is_space"]
        spaces["Local state events<br/>m.space.child, m.space.parent + power levels"]
        members["Local store only<br/>Room::members_no_sync(JOIN)"]
        idx["MessageIndex SQLite (D890)<br/>GROUP BY room / sender WHERE time >= cutoff"]
        live["Synced event hook<br/>MessageIndex::Watched"]
    end

    subgraph coord["Profile coordinator (kyubi-matrix)"]
        unify["Unify by SpaceRef / PersonRef<br/>Assign opaque u32 node IDs"]
    end

    subgraph core["kyubi-core::network_map (Verus)"]
        build["Deduplicate, validate canonical parents,<br/>filter, top-K people cap, integer metrics"]
    end

    subgraph ui["kyubi-ui::network_map (EX-1)"]
        sim["2D Barnes-Hut Verlet<br/>warm-start, pin, settle"]
        paint["GPUI canvas / tiny-skia<br/>arcs, dual rooms, comets, labels"]
    end

    rooms --> unify
    spaces --> unify
    members --> unify
    idx --> unify
    unify --> build
    build --> sim
    sim --> paint
    live -. "bounded lossy pulse channel" .-> paint
```

### 3.1 Per-account snapshot collector

Add `crates/kyubi-matrix/src/account/network_map.rs` behind the account
actor's `AccountHandle` interface:

1. **Joined rooms and spaces:** iterate `client.rooms()` filtered to
   `RoomState::Joined`, collecting `SpaceRef::to(room.room_id())`,
   display name, identity-colour seed, `is_space()`,
   `joined_members_count()`, `encryption_state().is_encrypted()`, and
   `is_direct()`.
2. **Space hierarchy edges:** reuse the local readers in
   `account/room_settings.rs` (`SpaceChildEventContent` with non-empty
   `via`, `SpaceParentEventContent` with `canonical` flag and sender
   power level in the parent space, and each space's required
   `m.space.child` power level). Zero network calls.
3. **Activity aggregates:** run two index-only SQLite queries against
   the account's encrypted `messages.sqlite3` (`message_room` index on
   `(room, time, sender)`):
   - per-room message count and earliest/latest timestamp within the
     selected window (`24h` / `7d` / `30d` / `All`) plus `room.whole`
     coverage flag;
   - per-room top-K active senders (`sender`, message count) within the
     window. If `MessageIndex` is unavailable, read counts from the
     SDK's in-memory event cache only and mark coverage `Partial`.
4. **Local members:** read each room's joined members from the state
   store only (never `room.members()`), once while the map is open and
   after that only the people who changed (D1282). Each person is told
   once, and each membership as three numbers.

Collection runs on the account's own tokio runtime only while a
`NetworkMap` panel is open for its profile, and refreshes on room-list
or space-state diffs (debounced, e.g. 500 ms). When the map closes the
account forgets the members (`Command::LeaveNetworkMap`).

### 3.2 Profile-level unification and opaque handles

Add `PersonRef(OwnedUserId)` alongside `SpaceRef(OwnedRoomId)` in
`kyubi-matrix` with `Eq + Hash`, private inner ID, redacted `Debug`
(`PersonRef(..)`), and a deterministic colour seed computed inside
`kyubi-matrix`. A profile-scoped coordinator merges observations from
all running accounts of the active profile:

- Two accounts observing the same `SpaceRef` merge into one room or
  space node with `seen_by: Vec<AccountKey>`, taking the maximum
  `joined_members_count` and merging deduplicated/maxed per-room
  activity rates (note: since two accounts in the same room observe the
  same room timeline, the merged room activity rate takes the **max** of
  their local counts rather than summing them, avoiding double-counting
  shared rooms).
- Two accounts observing the same `PersonRef` merge into one person node
  with `seen_by` listing the observing accounts; own accounts' own
  `PersonRef`s map to their `Account` node so a user's own account does
  not appear twice as both an account chip and a separate person circle.
- Every node receives a compact opaque `NodeId(u32)` before crossing to
  `kyubi-core` and `kyubi-ui`.

### 3.3 Live message signal feed

When a `NetworkMap` panel is open and signals are unpaused (and
`reduce_motion` is false), each active-profile account actor forwards a
`NetworkPulse { account: AccountKey, room: SpaceRef, sender: PersonRef }`
when a newly synced message arrives (skipping historical backfill
batches). What the map itself shows follows the rooms with or without
signals ([D1272](../architecture.md#decision-records)). A bounded
channel (capacity 64, `try_send` dropping overflow) guarantees that a
reconnect burst never stalls sync or floods the UI.

## 4. Architecture: Verus core vs. GPUI shell

### 4.1 `kyubi-core::network_map` (Verus-verified decisions)

Pure, `vstd`-only module following D15 (no floats, no I/O, no raw Matrix
IDs). Every input is plain integers and enums; every output is
deterministic regardless of account or map iteration order.

Proposed properties (`NM-1`..`NM-12`, unchecked sketches until frozen
and audited under D71/D89):

- **NM-1 (Profile boundary):** Every node and edge in the output graph
  references only accounts present in the requested active profile's
  account set; accounts outside that set never contribute nodes, edges,
  or `seen_by` entries.
- **NM-2 (Deterministic canonical classification):** A directed
  `Space -> Child` edge is classified as `SpaceEdgeKind::Canonical` if
  and only if the child has a valid `m.space.parent` naming that space
  with `canonical == true` under the same power-level rule as
  `kyubi-core::settings::chain`; otherwise it is
  `SpaceEdgeKind::Listed`.
- **NM-3 (Symmetric opposing-arc detection):** For every pair of
  directed hierarchy edges `(u -> v)` and `(v -> u)` present in the
  filtered graph, both are marked `has_opposite == true`; otherwise
  `has_opposite == false`. Cycles of any length never loop or panic.
- **NM-4 (No self-loops and no duplicate edges):** The normalized graph
  contains at most one hierarchy edge per ordered `(source, target)`
  pair, at most one membership edge per `(person_or_account, room)`
  pair, and no `u == v` self-edge.
- **NM-5 (Shared-room activity does not double-count):** Merging two
  accounts' observations of one room produces `members = max(m_a, m_b)`
  and `msgs_in_window = max(c_a, c_b)` (never the sum).
- **NM-6 (Account filter completeness):** When filtered to a single
  account `A`, every emitted node has `A` in `seen_by`, and every
  emitted edge connects two emitted nodes.
- **NM-7 (Edge endpoint integrity):** After every combination of account
  filter, activity window, layer toggles (`hierarchy`, `people`), and
  top-K people cap, every emitted edge's `source` and `target` exist in
  the emitted node set.
- **NM-8 (People cap bound):** With cap `(max_per_room, max_total)`, no
  room has more than `max_total` emitted person edges and total emitted
  person nodes never exceed `max_total`. Within a room the people with
  the most messages there come first, over the map those with the most
  messages in all its rooms together, and the selected person before all
  ([D1071 and D1273](../architecture.md#decision-records)).
- **NM-9 (Monotone integer dual metrics):** Integer log-buckets
  `member_score: u16` (`0..=1000`) and `activity_score: u16`
  (`0..=1000`) are bounded in `0..=1000`, non-decreasing with `members`
  and `msgs_per_day_tenths`, and independent of node order.
- **NM-10 (Safe multi-account open decision):** `open_room_decision`
  returns `OpenAs(acct)` only when `acct` is in the active profile and
  in the room's `seen_by` (either sole observer or the active single-
  account filter); when 2+ accounts observe the room under
  `All accounts`, it returns `ChooseAccount(seen_by)` so the shell never
  silently picks an account.
- **NM-11 (Hull membership; without a caller since D1292, whose outlines
  hold all that is below a space):** Optional hull inputs for a space
  `S` contain only `S` and its direct `Canonical` children (never
  `Listed` children or non-adjacent nodes).
- **NM-12 (Deterministic keyboard step):** `step_selection` always
  returns either `None` (only when the filtered node list is empty) or a
  valid `NodeId` present in the filtered graph.

### 4.2 `kyubi-ui::network_map` (`EX-1` physics and rendering)

Lives in `crates/kyubi-ui/src/workspace/network_map/`, apart from
`kyubi-core`:

- **Places and warmth (`sim.rs`).** Where each node is drawn, which are
  pinned, the camera, the curves, and how warm the map is. Widening the
  window or showing people keeps the nodes there are where they are. New
  ones appear beside what they are tied to, and the map warms up by the
  part of it that is new.
- **Steps (`layout.rs`).** Repulsion (Barnes–Hut, `theta` 0.9), springs,
  a pull to the middle and a pass that parts overlaps. Each kind of line
  has its own length and strength.
- **Outlines (`regions.rs`).** A grid of points, each with the room it
  is nearest to, and the borders followed through it (D1292).
- **Drawing (`draw.rs`, `draw/ink.rs`).** One function for each kind of
  thing in the map. Lines and people are sprites, arcs and outlines are
  paths, everything else is quads.
- **The canvas (`paint.rs`).** What the mouse does.
- **Kani (D109):** the camera's zoom and the curves stay finite. The
  layout's tree has unit tests instead
  ([testing-and-automation.md §9](../testing-and-automation.md#9-bounded-model-checking-with-kani)).

### 4.3 Speed and memory

Since 2027-01-01 (D1280 to D1282). The map was measured on a made-up
profile of 2 accounts, 350 rooms, 25 spaces and 60,000 people, of whom
each account knows some 138,000 memberships, built for release on a
machine with 4 cores and no graphics card
(`view_tests/network_map/scale.rs` has the profile and the command). The
default limits show 1,877 nodes and 14,156 lines. The highest limits on
people show 20,377 nodes and 156,505 lines, of which 20,000 are drawn
now, the default of `interface.network_map.max_lines`; before, all were.

| | Default, before | Default, after | Highest, before | Highest, after |
|---|---|---|---|---|
| The interface is held by a moving frame | 74 ms | 13 to 18 ms | 602 ms | 24 ms |
| The layout's steps for it, on another thread | in the above | 3 to 4 ms | in the above | 46 ms |
| Opening, to the first frame | 404 ms | 346 ms | 1,170 ms | 790 ms |
| Memory of the process, before opening | 97 MB | 83 MB | 97 MB | 85 MB |
| The same, while open | 196 MB | 107 MB | 853 MB | 171 MB |
| The same, after closing | 196 MB | 98 MB | 853 MB | 140 to 163 MB |

What the drawing costs on a graphics card isn't in these numbers.

With the outlines of D1292 a moving frame on the default limits held the
interface for 22 ms, half of it for the outlines (2027-01-02, built with
eight codegen units where the table had one). Since they are made with
the layout's steps, with fewer points, it is 16 ms, and 9 ms of steps on
the other thread. With a picture on every room and on 600 of 1,500
people it is 21 ms. Resizing those pictures happens on other threads.

Of what is left after closing, 21 MB is in use on the default limits and
43 MB on the highest. All but 5 MB of that goes with the window: GPUI
keeps its lists of what to draw as long as they ever were. The rest is
memory that is free and that the allocator of Linux hasn't given back.

An account with 350 rooms and 135,000 memberships reads them for the map
in 0.72 s the first time, and in 0.06 s after that, whether nothing or
one person changed. Before, each change of a room had it read all of
them anew, in 2.2 s (`a_large_account` in
`crates/kyubi-matrix/tests/network_map.rs`).

**What was slow.** The steps of the layout ran on the interface's
thread. The map never came to rest: a spring pulled both its ends alike,
so a room of a thousand people was pulled a thousand times at once and
shook at the highest speed allowed. Every line was part of a filled
path, which GPUI 0.3 takes apart on the processor in every frame. And
each person's colour was computed anew in every frame.

**What other programs do**, and what of it is used here:

- [d3-force](https://d3js.org/d3-force/link) divides a spring's pull by
  the lines of its ends, so that the one with fewer moves more, and
  [cools down](https://d3js.org/d3-force/simulation) over some 300
  steps. The first is used; the second was there.
- [*It Pays to Be Lazy*](https://ceur-ws.org/Vol-2299/paper6.pdf)
  (Gove, 2018) keeps the tree's forces for some steps, and
  [*A Random Sampling O(n) Force-calculation Algorithm*](https://diglib.eg.org/handle/10.1111/cgf13724)
  (Gove, 2019) takes the repulsion of a random part of the nodes.
  Neither is used: with the tree in the order it is walked a step is
  short enough, and both make the forces less exact.
- [*ForceAtlas2*](https://doi.org/10.1371/journal.pone.0098679)
  (Jacomy and others, 2014) gives each node a speed of its own by how
  much it swings. Once the springs were shared no node did.
- Layouts on the graphics card need a pipeline of their own, which GPUI
  0.3 doesn't offer
  ([zed-industries/gpui#14](https://github.com/zed-industries/gpui/issues/14)).

**While the map is hot, steps aren't drawn.** Up to 40 are computed
before the next frame, since nobody can follow the nodes then. As it
cools a small map takes up to 12 steps a frame, and the last glide is 2
a frame.

## 5. Named actions, keybindings, settings, and `kyubi-ctl`

**Named GPUI actions (D25)** under namespace `network_map::` (all
registered in the command palette and usable via `kyubi-ctl do`):

| Action | Default key (`NetworkMap`) | Effect |
|---|---|---|
| `network_map::Open` / `network_map::Toggle` | palette / global binding | Open or focus the active profile's Network Map panel |
| `network_map::SelectNode` | click / `/` jump | Select a node by opaque index and open inspector |
| `network_map::StepTowards` | arrows, `j`/`k` | Select the nearest node that way (D1296) |
| `network_map::StepNext` / `StepPrev` | `n`, `p` | Step through all nodes |
| `network_map::OpenSelected` | `Enter` | Open selected room in target group (or prompt account when shared) |
| `network_map::TogglePin` | `x` | Pin or unpin selected node |
| `network_map::SetAccountFilter` | toolbar / palette | Filter to `all` or one active-profile account |
| `network_map::SetSizeMode` | toolbar / palette | Switch `dual`, `members`, or `activity` |
| `network_map::SetWindow` | toolbar / palette | Switch `24h`, `7d`, `30d`, or `all` |
| `network_map::ToggleLayer` (`hierarchy`/`hulls`/`people`/`labels`) | toolbar / palette | Toggle visibility layer or cycle label mode |
| `network_map::ToggleSignals` | `Space` | Pause or resume live message comets |
| `network_map::ZoomIn` / `ZoomOut` / `Fit` / `Reseed` | `+`, `-`, `0`, `r` | Adjust camera or re-settle physics |
| `network_map::ToggleInspector` / `ClearSelection` | `i`, `Escape` | Show/hide inspector or clear selection |

**Settings (`interface.network_map.*`, application and profile
scopes):**

- `interface.network_map.size_mode`: `"dual"` (default) | `"members"` |
  `"activity"`
- `interface.network_map.window`: `"24h"` | `"7d"` (default) | `"30d"` |
  `"all"`
- `interface.network_map.show_hierarchy`: `true` (default)
- `interface.network_map.show_hulls`: `true` (default)
- `interface.network_map.show_people`: `true` (default)
- `interface.network_map.direct_chats`: `"lines"` (default) |
  `"rooms"` | `"hidden"` (D1291)
- `interface.network_map.talk_lines`: `true` (default; D1295)
- `interface.network_map.node_shape`: `"type"` (default) | `"circle"`
  (D1294)
- `interface.network_map.node_colour`: `"own"` (default) | `"type"`
- `interface.network_map.pictures`: `true` (default)
- `interface.network_map.count_space_rooms`: `false` (default)
- `interface.network_map.labels`: `"auto"` (default) | `"all"` |
  `"none"`
- `interface.network_map.live_signals`: `true` (default; overridden to
  off when reduced motion is active); moving signals alone, the map
  follows the rooms all the same
- `interface.network_map.max_people_per_room`: integer, default `50`
  (`0..=5000`)
- `interface.network_map.max_people_total`: integer, default `1500`
  (`0..=20000`)
- `interface.network_map.max_lines`: integer, default `20000`
  (`0..=200000`): the lines between people and rooms drawn at once. The
  HUD says so when there are more (D1281).

**`kyubi-ctl` semantic snapshot (`ModelSnap::NetworkMap`):** exposes
counts (`spaces`, `rooms`, `people`, `accounts`, `canonical_edges`,
`listed_edges`), active filters, zoom percentage, signals state, and
selected node summary (opaque handle, kind, display label, member count,
activity bucket, `seen_by` account labels, canonical vs. listed space
counts). Asserted in tests to contain zero MXIDs, room IDs, or
homeserver strings.

## 6. Phased roadmap and verification

Each phase lands as coherent commits (Verus specs frozen first under
D71, audited under D89, verified and tested on CI under D93):

- **Phase 1 — Verified core (`kyubi-core::network_map`).** Freeze,
  audit, and prove `NM-1`..`NM-12` (deduplication, canonical vs. listed
  classification reusing `settings::chain`, opposing-arc flags,
  filtering, people cap, integer dual metrics, multi-account open
  decision, and keyboard step). Add property tests and mutation checks.
- **Phase 2 — Zero-egress local collector (`kyubi-matrix`).** Add
  `PersonRef`, `account/network_map.rs` (local room summaries, local
  space events, `members_no_sync` only, `MessageIndex` aggregate
  queries), and the profile coordinator. Add a `MatrixMockServer` test
  asserting **zero HTTP requests** are issued while collecting,
  filtering, and switching time windows.
- **Phase 3 — 2D physics, Kani checks, and rendering benchmark
  (`kyubi-ui`).** Implement `sim.rs` (Barnes–Hut Verlet with warm-start
  and pinning) with Kani harnesses (D109) on quadtree/Bezier math, plus
  `paint.rs` on GPUI `canvas`. Benchmark 400-node and 2,500-node
  synthetic graphs on CI to decide whether dense backdrops stay pure
  GPUI `canvas` or use already-locked `tiny-skia 0.12.0`.
- **Phase 4 — Interactive panel, inspector, keyboard parity, and
  accessibility.** Wire `ViewKind::NetworkMap`, toolbar, HUD, inspector,
  context menus, named actions, `ModelSnap::NetworkMap`, reduced-motion
  synchronous settle, and high-contrast rendering. Add `#[gpui::test]`
  and `kyubi-ctl` automation tests covering mouse-only, keyboard-only,
  and snapshot PII-absence checks.
- **Phase 5 — Live signals and multi-account open UX.** Connect the
  bounded lossy `NetworkPulse` feed from synced account events to edge
  comets and arrival ripples, and wire the multi-account picker when
  opening a shared room from `All accounts` view.

## 6a. Second round, from 2027-01-01

The owner used the map for some days and asked for the following. What
is built names its record; the rest is planned in this order.

1. *Built:* controls that can be typed, dragged, held and put back,
   panning that grabs no node, and "Show in network map" from the menus
   and info of rooms, spaces and people (D1293).
2. *Built:* filters for rooms, spaces and people, with what they are
   connected to (D1290), where the limits leave out nobody who is chosen
   (D1298), and direct chats as a line between two people, as rooms, or
   left out (D1291). Replies and mentions are lines between people
   (D1295).
3. *Built:* pictures on the nodes, people sized by activity, spaces by
   members, with those of their rooms if chosen, and circles for
   everything or a colour for the kind of node as other looks (D1294).
4. *Built:* outlines of spaces as a Venn diagram, no node over another,
   and people closer to the rooms they write in more (D1292).
5. *Built*, from the audit of 2027-01-01: the inspector lists the most
   active people and rooms first, and the arrow keys go to the nearest
   node in their direction (D1296). `/` finds a node by its name
   (D1297).

## 7. Candidate open questions

Not yet assigned `Q`-numbers in
[open-questions.md](../open-questions.md):

1. **Activity metric when `MessageIndex` is off or partial:** When the
   local message search index (D890) is disabled or still backfilling a
   room, should room activity fall back to the SDK's in-memory event
   cache with a `partial` badge in the inspector, or switch the default
   sizing mode to `Members` until indexed data exists?
2. **Default people cap and visibility:** Should `People` be on by
   default with a cap (proposed: top 12 active senders per room within
   the selected window, 400 people total) so live message comets are
   immediately visible, or off by default until toggled on or zoomed in?
3. **Opening a room seen by multiple accounts:** When the map is in
   `All accounts` mode and the user double-clicks or presses `Enter` on
   a room visible to 2+ accounts in the active profile, should Kyubi
   always ask which account to open it with (proposed, matching D11 /
   wrong-account safety), or remember the last account used for that
   room and offer "Open as…" in the inspector and context menu?
4. **1-on-1 DM representation** (answered by D1291: a line, unless the
   user wants rooms): Should direct-message rooms appear as ordinary
   rounded-square room nodes between your account chip and the other
   person (consistent with Matrix's room model and dual sizing), or
   collapse into a direct edge between your account and the person with
   an option to expand?
5. **Persisting pinned positions:** Should manually pinned node
   coordinates save per profile inside sealed `session/windows.enc`
   (D32, never writing room IDs in plain text), or stay session-only and
   reset on restart?
6. **Read-only vs. space editing from the map:** Keep the Network Map
   strictly read-only navigation in its first version (preserving the
   zero-network-traffic guarantee), or allow dragging a room onto a
   space to invoke `spaces::AddChild` after confirmation?
