# Profile network map: 2D graph physics, GPUI 0.3 rendering, and local Matrix data

Researched on **2026-12-28** to inform
[plans/network-map.md](../plans/network-map.md). Kyubi's workspace was
inspected at commit `6f85cbb35` against pinned crates.io `gpui 0.3.0`,
`gpui-base 1.0.0`, `gpui-component 1.0.0`, `matrix-sdk 0.20.1`,
`matrix-sdk-ui 0.20.1`, `tiny-skia 0.12.0`, and `wgpu 31.0.1`
(`Cargo.lock`). External Rust crates and upstream issues were checked
against the crates.io API and GitHub on **2026-12-28**; every versioned
claim is dated and linked below.

## Contents

- [1. Scope and scale: why 2D fits a personal Matrix client](#1-scope-and-scale-why-2d-fits-a-personal-matrix-client)
- [2. Rendering interactive graphs inside stock GPUI 0.3.0](#2-rendering-interactive-graphs-inside-stock-gpui-030)
  - [2.1 The external GPU compositing boundary](#21-the-external-gpu-compositing-boundary)
  - [2.2 Comparing the three cross-platform rendering paths](#22-comparing-the-three-cross-platform-rendering-paths)
- [3. Rust force-directed layout and graph crates](#3-rust-force-directed-layout-and-graph-crates)
  - [3.1 Crate survey](#31-crate-survey)
  - [3.2 Adapting gpui-graph vs. a bespoke solver](#32-adapting-gpui-graph-vs-a-bespoke-solver)
- [4. Local Matrix data in Kyubi with zero extra network requests](#4-local-matrix-data-in-kyubi-with-zero-extra-network-requests)
  - [4.1 Profile isolation and opaque cross-account unification](#41-profile-isolation-and-opaque-cross-account-unification)
  - [4.2 Directed space hierarchy: canonical parents vs. listings](#42-directed-space-hierarchy-canonical-parents-vs-listings)
  - [4.3 Membership counts and the sliding-sync lazy-loading trap](#43-membership-counts-and-the-sliding-sync-lazy-loading-trap)
  - [4.4 Room activity rates and time-window filtering](#44-room-activity-rates-and-time-window-filtering)
  - [4.5 Live message signals](#45-live-message-signals)
- [5. Visual encoding across five simultaneous constraints](#5-visual-encoding-across-five-simultaneous-constraints)
- [6. Privacy, accessibility, and Verus boundaries](#6-privacy-accessibility-and-verus-boundaries)
- [7. Sources](#7-sources)

## 1. Scope and scale: why 2D fits a personal Matrix client

A network map in Kyubi visualizes what the **active profile's** accounts
already know locally: joined spaces, joined rooms, active people, and
the profile's own accounts. That workload has a very different size
profile from a federation crawler:

| Workload | Typical active profile | Heavy multi-account profile |
|---|---|---|
| Own accounts in profile | 1–4 | 5–12 |
| Joined spaces | 2–20 | 30–80 |
| Joined rooms (including DMs) | 20–250 | 300–1,500 |
| Locally observed active people (windowed or top-K per room) | 30–300 | 300–2,000 |
| Visible nodes after filters / people cap | 60–400 | 400–2,500 |
| Visible edges (hierarchy + active memberships) | 80–1,000 | 1,000–6,000 |

At 60–2,500 visible nodes, **2D** beats 3D on every practical axis for a
daily chat client:

- **Legibility of labels and directed arcs.** Curved arrowheads, solid
  vs. dashed hierarchy strokes, dual room sizing (outer footprint vs.
  inner core), and screen-space labels read cleanly without perspective
  foreshortening or depth occlusion.
- **Direct manipulation and keyboard parity (D200).** Dragging a node to
  pin it, panning, scrolling to zoom around the cursor, and stepping
  between neighbouring nodes with arrow keys work without 3D orbit
  controls or depth-picking ambiguity.
- **Dependency and GPU cost.** A 2D graph renders on stock `gpui 0.3.0`
  without introducing a cross-platform `wgpu` dependency into Windows
  and macOS builds (§2.2).

A 3D mode (instanced ray-cast spheres + `LineList` edges via headless
`wgpu` readback, or direct texture compositing once
[zed-industries/gpui#14](https://github.com/zed-industries/gpui/issues/14)
lands) remains viable later if a user ever wants a 10,000+ node view,
because the data model and `kyubi-core` graph projection do not depend
on the dimensionality of the physics engine.

## 2. Rendering interactive graphs inside stock GPUI 0.3.0

### 2.1 The external GPU compositing boundary

Kyubi pins official crates.io `gpui = "=0.3.0"` and bans forks such as
`gpui-pre`, `gpui-unofficial`, `gpui-fast`, and `gpui-ce` in `deny.toml`
([D137](../architecture.md#decision-records);
[implementation/gpui.md](../implementation/gpui.md#pins-and-the-one-gpui)).
Inspected on **2026-12-28**, stock `gpui 0.3.0` offers no cross-platform
zero-copy GPU texture import:

- `Window::paint_surface` / `Surface` accepts only macOS/iOS
  `CVPixelBuffer`.
- `NativeView` wraps macOS `NSView` only and is unsupported on Windows
  and Linux.
- Upstream issue
  [zed-industries/gpui#14](https://github.com/zed-industries/gpui/issues/14)
  ("Support compositing externally-rendered GPU content into a gpui
  window", opened 2026-12-08, last updated 2026-12-20) is **open** on
  2026-12-28.

Any cross-platform graph renderer in Kyubi today must therefore paint
through GPUI's own `canvas` primitives or upload an offscreen pixel
buffer as `Arc<gpui::RenderImage>` via `Window::paint_image` (the path
`crates/kyubi-ui/src/picture.rs:301` already uses).

### 2.2 Comparing the three cross-platform rendering paths

| Path | How it draws | New crates in `Cargo.lock` | Strengths | Bottlenecks and limits |
|---|---|---|---|---|
| **A. GPUI `canvas` primitives** (`window.paint_quad`, `PathBuilder` + `window.paint_path`, `text_system().shape_line`) | Directly inside GPUI's scene graph on D3D11 / Metal / wgpu | **0** | Crisp vector at any DPI; zero CPU readback or texture upload; matches `crates/kyubi-ui/src/workspace/keys_mark.rs` and `gpui-graph`'s `view/paint.rs` | Calling `paint_path` once per edge stalls tessellation past ~1–2k edges; batching edges into a few `PathBuilder` / `TriangleBatch` draws avoids that, though soft radial gradients and dashed quadratic Beziers take extra geometry |
| **B. Offscreen CPU raster (`tiny-skia 0.12.0`) -> `RenderImage` -> `window.paint_image`** | Rasterizes edges, hulls, halos, and node shapes into a `Pixmap` (premultiplied RGBA -> BGRA `Frame`), with GPUI painting crisp labels, tooltips, and inspector overlays on top | **0** (`tiny-skia 0.12.0`, BSD-3-Clause, is already in `Cargo.lock` and already used by `kyubi-ui` in `crates/kyubi-ui/src/taskbar/picture.rs`, D832) | Exact dashed quadratic Beziers, radial activity halos, translucent space hulls, anti-aliased hexagons; constant draw-call count regardless of edge density; easy to cap raster scale to 1× while dragging/animating and sharpen to full DPI when idle | Per-frame pixel upload to GPUI's image atlas (a `1200 × 800` BGRA frame is ~3.8 MiB); redraws at 60 fps while physics or live comets run must stay under ~8 ms on CPU |
| **C. Offscreen headless `wgpu` -> readback -> `RenderImage`** | Custom WGSL pipelines rendering to a `Bgra8UnormSrgb` texture, mapped back to CPU RAM for `RenderImage` | Adds direct `wgpu` to Windows and macOS (`gpui_renderer_wgpu` is Linux-only in `Cargo.lock`, using `wgpu 31.0.1`; Windows uses `gpui_renderer_d3d11`, macOS uses Metal) | Sub-millisecond rasterization at 20,000+ nodes and edges; trivial upgrade to zero-copy once `zed-industries/gpui#14` lands | Pulls `wgpu`, `naga`, and `ash` into Windows and macOS targets; synchronous GPU readback stalls if unpipelined; unnecessary complexity for 2D user-profile graphs |

Two other Linebender crates checked on **2026-12-28** do not improve on
Path A or Path B:

- **`vello 0.12.1`** (2026-12-07, Apache-2.0 OR MIT, MSRV 1.89) depends
  on `wgpu ^30.0.0`, which conflicts with `gpui_renderer_wgpu`'s locked
  `wgpu 31.0.1` and would duplicate `wgpu` in the graph.
- **`vello_cpu 0.5.0`** (2026-12-07, Apache-2.0 OR MIT, MSRV 1.89) is a
  pure-CPU SIMD rasterizer with no `wgpu` dependency, but adds ~10 new
  crates (`fearless_simd`, `vello_common`, `glifo`, `rayon`) when
  `tiny-skia 0.12.0` is already locked and in use.

**Recommended rendering strategy:** start with **Path A** (GPUI `canvas`
with batched `PathBuilder` edge strokes, `paint_quad` for rounded-square
room footprints and cores, `PathBuilder` for hexagons and hulls, and
GPUI `shape_line` for screen-space labels), and benchmark at 500 and
2,500 nodes in Phase 3. If soft radial halos or dense dashed edge fields
drop below 60 fps on Path A, rasterize the edge/hull/halo backdrop layer
with already-locked **`tiny-skia 0.12.0`** (Path B) while keeping nodes
or labels on GPUI. Both paths add **zero** new crates to `Cargo.lock`
([D842](../architecture.md#decision-records)).

## 3. Rust force-directed layout and graph crates

### 3.1 Crate survey

Checked against `https://crates.io/api/v1/crates/<name>` and upstream
repositories on **2026-12-28**:

| Crate | Latest | Date | Licence | MSRV | Downloads | Dimensions | Algorithm & normal deps | Assessment for Kyubi |
|---|---|---|---|---|---|---|---|---|
| **[gpui-graph](https://crates.io/crates/gpui-graph)** | `0.4.0` | 2026-12-02 | Apache-2.0 | — | 269 | 2D | Velocity Verlet + Barnes–Hut quadtree (`theta = 0.9`), link, collide, centering, group centroid pull; batched GPUI `paint_quad`/`paint_path` + `shape_line`; community hulls, keyboard nav, reduced motion. Deps: `gpui-base =0.12.0`, `gpui-pre =0.3.15` | **Cannot depend on directly**: pins `gpui-pre =0.3.15` (banned by `deny.toml` / D137) and `gpui-base =0.12.0` (Kyubi pins `1.0.0`). Strong prior art (~3.8k LOC across 9 files); Apache-2.0 allows adapting specific geometry helpers under D21 with notice kept |
| **[gpui-d3-graph](https://crates.io/crates/gpui-d3-graph)** | `0.6.0` | 2026-12-27 | MIT | — | 1 | 2D | Minimal `d3-force` view with pan/zoom and label fade. Deps: `gpui-pre =0.3.9`, `uuid ^1` | **Reject**: banned `gpui-pre`, minimal feature set, 1 download (D842) |
| **[kosmeo](https://crates.io/crates/kosmeo)** | `0.4.1` | 2026-12-21 | Apache-2.0 | 1.99.1 | 47 | 2D, 2.5D, 3D | Deterministic steppable Barnes–Hut multilevel engine, incremental `place: "new"`, drag pinning, overlap clearing. Deps: `kosmeo-{core,energy,layered,multilevel}` | **Defer / do not adopt yet**: promising API, but 47 downloads and unaudited under D842; Kyubi needs only a 2D solver with custom canonical-parent vs. listing spring strengths |
| **[networky-layout](https://crates.io/crates/networky-layout)** | `0.1.0` | 2026-12-25 | Apache-2.0 | 1.88 | 4 | 2D, 3D | Deterministic ForceAtlas2 and Fruchterman–Reingold with reused Barnes–Hut buffers. Deps: `networky-rs ^0.1.0`, `rayon ^1.12` | **Reject**: 4 downloads, initial `0.1.0`, pulls `rayon` (D842) |
| **[forceatlas2](https://crates.io/crates/forceatlas2)** | `0.8.0` | 2025-10-12 | **AGPL-3.0-only** | — | 18,541 | n-D | Barnes–Hut ForceAtlas2. Deps: `bumpalo`, `num-traits`, `parking_lot`, `rayon`, `rand 0.8` | **Reject**: `AGPL-3.0-only` imposes AGPLv3 §13 terms on Kyubi (`GPL-3.0-or-later`) for a few hundred lines of math |
| **[fdg-sim](https://crates.io/crates/fdg-sim)** | `0.9.1` | 2022-12-17 | MIT | — | 48,130 | 2D, 3D | O(N²) force simulation. Deps: `petgraph ^0.6`, `glam ^0.21`, `quad-rand`, `regex`, `serde` | **Reject**: unmaintained since Dec 2022, O(N²) stalls above ~1k nodes, stale transitive deps |
| **[petgraph](https://crates.io/crates/petgraph)** | `0.8.3` | 2025-09-30 | MIT OR Apache-2.0 | 1.64 | 714M | N/A (data structure) | General graph algorithms, no force layout | **Unneeded**: Kyubi's graph model is flat indexed arrays (`Vec<Node>`, `Vec<Edge>`) so it crosses `kyubi-core` (`vstd`-only) cleanly |

### 3.2 Adapting gpui-graph vs. a bespoke solver

`JetSquirrel/gpui-graph` (inspected at `HEAD` on **2026-12-28**, ~144 KB
across 9 files under `crates/gpui-graph/src/`) proves that a full
`d3-force`-style Barnes–Hut Verlet solver plus batched GPUI canvas
rendering fits comfortably in pure Rust with zero math dependencies:

- `layout.rs` (20 KB) implements link, many-body Barnes–Hut quadtree
  (`theta = 0.9`, `charge_distance_max = 2000`), collision, centering,
  and group-centroid pull forces, tested in `tests/perf.rs` on a
  1,781-node / 9,735-edge hub-heavy graph.
- `geometry.rs` (13 KB) implements `TriangleBatch` edge batching, smooth
  closed community hulls (`circles_hull`, `smooth_closed`), and
  self-loop curves.
- `view/paint.rs` (35 KB) renders via `window.paint_quad`,
  `PathBuilder` + `window.paint_path`, and
  `window.text_system().shape_line`.

However, Kyubi's Network Map differs substantially from a generic graph
widget:

1. **Custom entity silhouettes and dual-encoded rooms**: flat-top
   double-framed hexagons for spaces, outer-footprint + inner-core +
   radial-halo rounded squares for rooms, circles for people,
   double-ringed chips for own accounts, and multi-account corner pips.
2. **Directed hierarchy grammar**: curved solid arcs for canonical
   parents (`m.space.parent` with `canonical: true`), curved dashed arcs
   for non-canonical `m.space.child` listings, and symmetric opposite
   curvature for mutual/cyclic links.
3. **Live signal comets and arrival ripples** along `Person -> Room`
   edges.
4. **D15 / Verus boundary**: graph deduplication, canonical-edge
   classification, filtering, dual-metric binning, and keyboard focus
   navigation live in `kyubi-core` (`vstd` only), leaving only
   floating-point physics and rendering (`EX-1`) in `kyubi-ui`.

Under [D842](../architecture.md#decision-records) ("a small crate that
is little used, inactive or unaudited is likely better as kyubi's own
code"), writing a
**bespoke ~400-line 2D Barnes–Hut velocity Verlet solver** directly in
`kyubi-ui` gives exact control over per-edge-kind spring stiffness,
variable collision radii, warm-start insertion on filter changes, and
Kani bounds checks, with **zero new dependencies**. If any specific
geometry helper (such as `circles_hull` or `TriangleBatch`) is adapted
from `gpui-graph`, it must retain `gpui-graph`'s Apache-2.0 notice and
record origin (`crate`, commit, path) per
[D21](../architecture.md#decision-records).

## 4. Local Matrix data in Kyubi with zero extra network requests

A core invariant of the Network Map is that opening, filtering, or
leaving the panel open generates **zero Matrix HTTP requests**
(upholding
[D11](../architecture.md#decision-records),
[D16](../architecture.md#decision-records), and
[D23](../architecture.md#decision-records)). Every required datum
already exists in local synced state across `kyubi-matrix`:

### 4.1 Profile isolation and opaque cross-account unification

- **One profile at a time (D37, D134).** Only the active profile's
  running account actors supply data to the map. Inactive profiles stay
  closed and never contribute nodes or edges.
- **Opaque cross-account handles (D22, D92).** `kyubi-matrix` already
  defines `SpaceRef(OwnedRoomId)` in
  `crates/kyubi-matrix/src/account/spaces.rs:64-97` — an opaque,
  `Eq + Hash` handle whose `Debug` prints `SpaceRef(..)` so two accounts
  in the same profile can recognize a shared room or space without
  exposing the raw room ID to `kyubi-ui`, `kyubi-core`, snapshots, or
  logs. A matching opaque `PersonRef(OwnedUserId)` (with redacted
  `Debug` and deterministic identity-colour seed derived inside
  `kyubi-matrix`) unifies people seen across multiple accounts of the
  same profile in the same way.
- **Interned numeric IDs for `kyubi-core`.** Before calling
  `kyubi-core::network_map`, a profile-level coordinator maps each
  unique `SpaceRef`, `PersonRef`, and `AccountId` to compact `u32` node
  IDs, keeping raw identifiers entirely inside `kyubi-matrix`.

### 4.2 Directed space hierarchy: canonical parents vs. listings

Matrix Spaces (MSC1772, Matrix Client-Server spec v1.2+) define two
independent state events:

- **`m.space.child`** (in the parent space, `state_key` = child room ID,
  non-empty `via`): declares that the space lists that room or subspace.
  *Any* space administrator can list *any* room without the room's
  consent.
- **`m.space.parent`** (in the child room, `state_key` = parent space
  ID, non-empty `via`, optional `canonical: true`): declares that the
  child recognizes the space as a parent (and when `canonical: true`, as
  its canonical parent). Per the spec, a parent event is valid only if
  its sender has sufficient power level in the parent space to send
  `m.space.child` (or the parent space also lists the child).

Kyubi already reads **both** locally with zero network calls:

- `crates/kyubi-matrix/src/account/space_children.rs:28-72` reads
  `SpaceService::joined_parent_ids_of_child` and local
  `SpaceChildEventContent` events from each joined space's store.
- `crates/kyubi-matrix/src/account/room_settings.rs:884-1068` reads
  local `SpaceChildEventContent` (`!ev.content.via.is_empty()`),
  `SpaceParentEventContent` (`canonical` flag + sender power level in
  the parent space), and passes them to the verified
  `kyubi-core::settings::chain` validator.

Because any space can list any room or another space without becoming
its canonical parent, **multi-parent rooms and mutual or cyclic space
listings are ordinary directed graph structures**, not error states. The
visual grammar should therefore distinguish **canonical parent** edges
(stronger spring tension, solid curved arc, included in the space's
optional hull) from **non-canonical space listings** (lighter spring
tension, dashed curved arc, excluded from hulls), and symmetrically
curve opposing directed edges apart so both arrowheads remain legible
without warning chrome.

### 4.3 Membership counts and the sliding-sync lazy-loading trap

- **Total membership count (safe, local):**
  `Room::joined_members_count()` (already read in
  `crates/kyubi-matrix/src/account/room_info.rs:270`,
  `account/look.rs:793`, and `account/membership.rs:385`) comes from the
  synced room summary and issues no HTTP request. This drives the
  **outer square footprint** of every room node accurately even for
  10,000-member public rooms.
- **Individual people nodes (critical caveat under D13):** Under
  simplified sliding sync (MSC4186, D13), homeservers lazy-load room
  members. Calling `Room::members()` triggers
  `GET /_matrix/client/v3/rooms/{roomId}/members` for every room whose
  full member list has not been fetched — which for 200 rooms would fire
  200 simultaneous HTTP requests, violating both zero-network-traffic
  and D11 timing isolation.
- **Required implementation rule:** The Network Map collector must call
  **only** `Room::members_no_sync(RoomMemberships::JOIN)` (as
  `crates/kyubi-matrix/src/account/members.rs:28,714` already documents)
  combined with active senders observed in local message history (§4.4).
  The inspector and legend state clearly that displayed people are
  *locally observed / active* members rather than a complete room
  roster.

### 4.4 Room activity rates and time-window filtering

The mockup sizes each room's inner thermal core by **messages per day**
and filters activity across `24h`, `7d`, `30d`, and `All` windows.
Kyubi's local encrypted message search index
(`crates/kyubi-matrix/src/account/message_index/table.rs`,
[D890](../architecture.md#decision-records)) already maintains an
encrypted per-account SQLite database (`messages.sqlite3`) with:

```sql
CREATE TABLE message (
    id INTEGER PRIMARY KEY,
    room INTEGER NOT NULL,
    time INTEGER NOT NULL,
    sender INTEGER NOT NULL,
    ...
) STRICT;
CREATE INDEX message_room ON message (room, time, sender);
```

Because `message_room` is a covering index over `(room, time, sender)`,
computing per-room message counts and top-K active senders per room for
any cutoff timestamp `time >= cutoff_ms` is a single index-only SQLite
scan per active account — zero network requests, no message body reads,
and no plaintext written to disk.

When an account's `MessageIndex` has not finished initial backfill
(`room.whole == 0`) or is turned off by the user, two graceful fallbacks
exist:

1. Count recent events from the SDK's local event cache / live sync
   session and tag the room's activity metric as `Partial` in the
   inspector (so the user knows the rate covers only cached events).
2. Normalize `msgs_per_day` over the actual observed span
   `max(1 day, min(window_days, observed_span_days))` so a brand-new
   session does not overstate or zero out rates.

### 4.5 Live message signals

Each active account actor already receives synced timeline events via
`SyncService` and its `MessageIndex::Watched` store wrapper
(`crates/kyubi-matrix/src/account/message_index.rs:19`). Emitting a
lightweight
`NetworkPulse { account, room: SpaceRef, sender: PersonRef }` event on
an unbounded/bounded lossy channel (dropping excess pulses during
catch-up bursts so initial sync never floods the canvas) drives
sender-coloured edge comets and room arrival ripples with zero extra
server traffic. Pulses are suppressed when `cx.reduce_motion()` is true
or when the user pauses live signals.

## 5. Visual encoding across five simultaneous constraints

Prototyped and visually reviewed in dark, light, high-contrast, and
dense modes inside
[docs/design/mockups/workspace.html?scene=network](../design/mockups/workspace.html?scene=network)
([overview PNG](../design/mockups/workspace-network-dark.png),
[inspector PNG](../design/mockups/workspace-network-inspector-dark.png)),
all five design constraints stay legible when each owns a separate
visual channel:

| Constraint | Visual channel | Encoding |
|---|---|---|
| **Kyubi identity colours (D106, D116)** | **Hue** | Every space, room, person, and account hashes to its theme's `hashed_colors` slot (`kyubi-core::theme`), matching the room list and timeline |
| **Distinguish spaces, rooms, people, and own accounts** | **Silhouette** (extending Kyubi's avatar shapes) | **Spaces**: double-framed flat-top hexagons with centred monogram; **Rooms**: rounded squares; **People**: circles; **Own profile accounts**: double-ringed rounded-square chips (dashed outer ring when paused) |
| **Both room memberships and activity (msgs/day)** | **Outer footprint + inner thermal core** | Outer square side length scales logarithmically with `joined_members_count`; inner square fill ratio, border weight, and soft radial halo (disabled in high-contrast themes) scale logarithmically with `msgs/day`. Large quiet rooms read as wide hollow squares; small busy rooms read as compact saturated squares. A toolbar mode (`Dual` / `Members` / `Activity`) lets users isolate either axis |
| **Directed space hierarchy (nested, multi-parent, cyclic)** | **Curved directed arcs + optional canonical hulls** | Solid parent-coloured curved arcs with arrowheads for validated `m.space.parent` (`canonical: true`); lighter dashed curved arcs for non-canonical `m.space.child` listings. Mutual/opposing directed edges curve symmetrically apart. Soft optional hulls wrap only each space's canonical children so hulls stay compact |
| **Live message flow** | **Edge comets + arrival ripples** | Membership edges stay quiet hairlines until a message arrives; a sender-coloured comet streaks from `Person` (or own `Account`) to `Room` and triggers a brief rounded-square ripple on arrival |

Rooms or spaces visible to two or more accounts in the active profile
carry a small corner pip in the theme's link colour, and clicking any
node opens a right-hand inspector showing which profile accounts see it.

## 6. Privacy, accessibility, and Verus boundaries

- **Zero egress (D16, D20, D23).** No network code lives in the Network
  Map; every data path reads local synced stores or `messages.sqlite3`.
  Opening a room from the map delegates to the existing workspace open
  flow.
- **No Matrix identifiers in UI metadata (D22, D92).** Neither
  `accessibility_id`, `Snapshot` keys, nor log outlines may contain
  MXIDs, room IDs, or homeserver names. Nodes carry interned numeric
  handles in snapshots and display names only in visible labels.
- **Cross-account safety (D11, D134).** The map merges only accounts of
  one active profile. Opening a room visible to multiple accounts never
  silently acts as an unexpected account: when filtered to one account,
  it opens as that account; when viewing `All accounts` and a room is
  shared by 2+ accounts, the inspector and context menu let the user
  pick the account explicitly (or prompt if opened via double-click /
  `Enter`).
- **Accessibility and reduced motion (D25, D200).**
  - Every mouse interaction (zoom, fit, re-settle, select node, step to
    neighbour, filter account, switch sizing mode, change time window,
    toggle layer, pause signals, pin/unpin, open room) ships as a named
    GPUI action with key bindings and `kyubi-ctl do` support.
  - When reduced motion is active (`App::reduce_motion`), live comets
    and animated physics ticks are disabled; the layout runs its fixed
    settling iterations synchronously off the main thread and presents a
    static converged graph.
  - In high-contrast schemes (`light_high_contrast`,
    `dark_high_contrast`), translucent radial halos and soft hulls are
    turned off in favour of crisp high-contrast outlines and distinct
    dash patterns.
- **Verus core vs. `EX-1` shell (D15, D109).**
  - `kyubi-core::network_map` (pure, `vstd`-only, verified):
    multi-account deduplication within one profile, canonical vs. listed
    space-edge classification (reusing `kyubi-core::settings::chain`
    validity), opposing-pair detection, account/window/layer/top-K
    filtering, monotone integer normalization for dual room metrics,
    multi-account open-target decision, and deterministic keyboard
    focus-step selection.
  - `kyubi-ui::network_map` (`EX-1` floating-point pixel geometry,
    [verification.md](../verification.md#where-verification-stops)): 2D
    Barnes–Hut velocity Verlet solver, camera pan/zoom projection, hit
    testing, Bezier arc control points, label collision placement, and
    comet interpolation. Quadtree subdivision bounds and Bezier math get
    Kani bounded model checks (D109) to rule out panics, infinite
    subdivision on coincident coordinates, and non-finite coordinates.

## 7. Sources

All external endpoints, repositories, and Kyubi files checked on
**2026-12-28**:

- **GPUI & rendering:**
  - Stock `gpui 0.3.0`, `gpui-base 1.0.0`, `gpui-component 1.0.0`,
    `gpui_renderer_wgpu 0.3.0`, `tiny-skia 0.12.0`, `wgpu 31.0.1`
    (`Cargo.lock`, [dependencies.md](../dependencies.md))
  - [zed-industries/gpui#14](https://github.com/zed-industries/gpui/issues/14)
    (open as of 2026-12-28: external GPU content compositing)
  - [`tiny-skia 0.12.0`](https://crates.io/crates/tiny-skia),
    [`vello 0.12.1`](https://crates.io/crates/vello),
    [`vello_cpu 0.5.0`](https://crates.io/crates/vello_cpu),
    [`kurbo 0.13.2`](https://crates.io/crates/kurbo) (crates.io API)
- **Force-directed graph crates:**
  - [`gpui-graph 0.4.0`](https://crates.io/crates/gpui-graph) and
    [JetSquirrel/gpui-graph](https://github.com/JetSquirrel/gpui-graph)
    (`crates/gpui-graph/src/{layout.rs,geometry.rs,view/paint.rs}`,
    `tests/perf.rs`)
  - [`gpui-d3-graph 0.6.0`](https://crates.io/crates/gpui-d3-graph)
  - [`kosmeo 0.4.1`](https://crates.io/crates/kosmeo) and
    [GrafeoDB/kosmeo](https://github.com/GrafeoDB/kosmeo)
  - [`networky-layout 0.1.0`](https://crates.io/crates/networky-layout)
  - [`forceatlas2 0.8.0`](https://crates.io/crates/forceatlas2)
  - [`fdg-sim 0.9.1`](https://crates.io/crates/fdg-sim)
  - [`petgraph 0.8.3`](https://crates.io/crates/petgraph)
- **Matrix specification and Kyubi codebase:**
  - [Matrix Client-Server Specification — Spaces (MSC1772)](https://spec.matrix.org/latest/client-server-api/#spaces)
  - `crates/kyubi-matrix/src/account/spaces.rs` (`SpaceRef`),
    `space_children.rs`, `room_settings.rs` (`m.space.parent` canonical
    flag and power-level reader), `members.rs` (`members_no_sync`),
    `message_index/table.rs` (`message_room` index, D890)
  - `crates/kyubi-core/src/settings/chain.rs` (verified `ParentEvent`
    validity), `crates/kyubi-core/src/theme.rs` (hashed identity
    colours)
  - `crates/kyubi-ui/src/picture.rs` (`RenderImage` / `paint_image`),
    `crates/kyubi-ui/src/taskbar/picture.rs` (`tiny-skia 0.12.0`),
    `crates/kyubi-ui/src/workspace/keys_mark.rs` (`PathBuilder`)
  - Interactive mockup:
    [docs/design/mockups/workspace.html?scene=network](../design/mockups/workspace.html?scene=network)
