# Proposal: Suzuri

One of the competing design-language proposals listed in
[design-language.md](../../../design-language.md); none has been chosen
([Q117](../../../open-questions.md#for-the-user)). *Suzuri* (硯,
Japanese inkstone) introduces a new mineral-basalt palette paired with
seal amber-copper and kingfisher teal, and updates Kyubi's full UI
architecture for all nine exploratory plans written on 2026-12-08 and
2026-12-09 under [docs/plans/](../../../plans/README.md), alongside
optional hashed and random attachment filenames in
[privacy-and-security.md](../../../privacy-and-security.md#file-names-bodies-and-generated-text)
and deterministic sender colours in
[ui-and-keyboard.md](../../../ui-and-keyboard.md#user-colours).

Status: **proposed**, 2026-12-09 (updated 2026-12-10). No code depends
on it, no accepted decision record has been amended, and no candidate
question from the exploratory plans has been assigned a `Q`-number yet.
The workspace still draws with the placeholder colours in
`crates/kyubi-ui/src/theme.rs`.

## Contents

- [Files](#files)
- [The idea](#the-idea)
- [How each new plan appears in the UI](#how-each-new-plan-appears-in-the-ui)
- [Mascot and marks](#mascot-and-marks)
- [Colour](#colour)
- [Type](#type)
- [Chrome rules](#chrome-rules)
- [Mockup and screenshots](#mockup-and-screenshots)
- [Who made what](#who-made-what)

## Files

| Path | What it is |
|---|---|
| [themes/kyubi-dark.toml](themes/kyubi-dark.toml) | Candidate `kyubi-dark` semantic tokens (WCAG 2.2 AA) |
| [themes/kyubi-light.toml](themes/kyubi-light.toml) | Candidate `kyubi-light` semantic tokens (WCAG 2.2 AA) |
| [themes/kyubi-high-contrast-dark.toml](themes/kyubi-high-contrast-dark.toml) | Candidate `kyubi-high-contrast-dark` semantic tokens (WCAG 2.2 AAA) |
| [themes/kyubi-high-contrast-light.toml](themes/kyubi-high-contrast-light.toml) | Candidate `kyubi-high-contrast-light` semantic tokens (WCAG 2.2 AAA) |
| [themes/suzuri-floating-cards.toml](themes/suzuri-floating-cards.toml) | Illustrative child theme overriding radii, panel gap and bubble messages via `inherits` ([runtime-theming.md](../../../plans/runtime-theming.md)) |
| [themes/iron-98.toml](themes/iron-98.toml) | Illustrative faux-3D bevel child theme using GPUI 0.3.14 `inset: true` shadows, folder tabs and a 2-stop gradient header |
| [mockups/workspace.html](mockups/workspace.html) | Self-contained, offline interactive HTML mockup covering all ten workspace and plan scenes, all four colour themes, four live runtime style recipes, live locale switching and keyboard overlays |
| [mockups/workspace-dark.png](mockups/workspace-dark.png) | Default single room, G2 navigator, auto-hidden tab bar, inline per-panel members (`kyubi-dark`, `1440 × 900`) |
| [mockups/workspace-light.png](mockups/workspace-light.png) | Default single room in `kyubi-light` (`1440 × 900`) |
| [mockups/workspace-hc-dark.png](mockups/workspace-hc-dark.png) | Default single room in `kyubi-high-contrast-dark` (`1440 × 900`) |
| [mockups/workspace-hc-light.png](mockups/workspace-hc-light.png) | Default single room in `kyubi-high-contrast-light` (`1440 × 900`) |
| [mockups/workspace-split-dark.png](mockups/workspace-split-dark.png) | Multi-account vertical split with `On screen` list, preview tab bar, hidden single-panel tab bar, target beacon and inline per-panel member sidebar |
| [mockups/workspace-split-nested.png](mockups/workspace-split-nested.png) | Nested vertical and horizontal split across three live accounts (`Kai` left, `Fox` top-right, `Mira` bottom-right), showing `On screen` grouping and per-panel composers |
| [mockups/workspace-split-multi.png](mockups/workspace-split-multi.png) | Widened `170 px` icon+label vertical space rail and additive `ctrl-click` multi-select (two accounts' spaces grouped as sections) |
| [mockups/workspace-threads-dark.png](mockups/workspace-threads-dark.png) | Sidebar thread branches, cross-room `ThreadInbox`, standalone `Thread` panel and open plain-English notification policy menu (`All replies`, `Quiet watch`, `Mentions only`, `Muted`, `Default`) |
| [mockups/workspace-redact-dark.png](mockups/workspace-redact-dark.png) | Pre-send image redaction editor (solid, blur, mosaic, crop, blur-on-text warning, local/remote scan actions) and outbound filename mode selector |
| [mockups/workspace-tasks-dark.png](mockups/workspace-tasks-dark.png) | Bottom-dock unified `Tasks` view with HTTP 429 countdown, expanded batch rows and honest capability controls |
| [mockups/workspace-privacy-dark.png](mockups/workspace-privacy-dark.png) | `PrivacyDashboard` with masked IPs/ASNs, offline residential-vs-hosting `IpClass` badges, same-homeserver controls and settings diff |
| [mockups/workspace-vpn-dark.png](mockups/workspace-vpn-dark.png) | Account network routing and sticky disjoint VPN SOCKS5 `proxy-pool` manager with fail-closed offline relay banner |
| [mockups/workspace-theming-cards.png](mockups/workspace-theming-cards.png) | Live `ThemeStudio` transforming the window into the `suzuri-floating-cards` recipe |
| [mockups/workspace-theming-iron98.png](mockups/workspace-theming-iron98.png) | Live `ThemeStudio` transforming the window into the `iron-98` bevel recipe, showing the gradient-endpoint contrast warning |
| [mockups/workspace-i18n-pl.png](mockups/workspace-i18n-pl.png) | Live Project Fluent + ICU4X localisation workbench switched to Polish (`pl`) with the fixed-English wire barrier |
| [mockups/workspace-plugins-dark.png](mockups/workspace-plugins-dark.png) | Exploratory post-1.0 WASM plugin manager, SHA-256 update pin, live toxic-combination taint warning and declarative `WidgetNode` preview |

The HTML mockup makes zero network requests and opens directly from
disk. All names, homeservers (`.example`), hashes, tokens and IP
addresses (RFC 5737 `TEST-NET-2` / `TEST-NET-3` and private tunnel
ranges) are synthetic.

## The idea

Earlier proposals explored cool blue-grey iron (Foxfire), warm soot and
cream washi (Kitsune & Iron), and neutral blue-slate graphite
(Kurogane). Suzuri shifts the neutral ground to
**mineral basalt inkstone** in dark mode (`#111415` / `#171B1D`) and
**cool stone-ash paper** in light mode (`#E7ECEC` / `#F7F9F9`), keeping
the undertone quiet enough that all eight account colours remain
distinct.

Rather than pairing orange with standard sky blue, Suzuri pairs
**seal amber-copper** (`#EA742E` dark, `#BA450B` light) for focus,
active rules and mentions with **kingfisher teal** (`#5BC7C5` dark,
`#0D6A6D` light) for links, references and keyboard selection (`#1B3336`
dark, `#D5ECEC` light). Cool selection stays visually separate from warm
`@mention` highlights (`#362216` dark, `#FBE7D6` light).

Structurally, Suzuri resolves the two layout points where
[navigator-and-splits.md](../../../plans/navigator-and-splits.md)
departs from [Kurogane](../kurogane/README.md):

1. It moves the entire navigator back **inside the left dock** using
   geometry **G2** (horizontal account avatar strip above a single
   vertical space rail beside the room tree), removing the full-width
   top space bar that created a containment illusion over cross-account
   splits.
2. It replaces the single focus-following right members dock with an
   **independent inline member sidebar inside each room panel**, toggled
   per panel (`timeline::ToggleMembers`) and collapsed when a split is
   narrow so it never floats over messages.

## How each new plan appears in the UI

### 1. Navigator and splits ([plan](../../../plans/navigator-and-splits.md))

- **Window bar (`36 px`, window-level only):** monochrome *kamon* mark,
  profile pill (`daily`), window-centered global quick-jump (`ctrl-k`),
  dock/view icon toggles and window controls. Named layout perspectives
  stay keyboard/palette-driven (`space w s`, `space w o`), keeping
  titlebar pills off by default so they are never confused with D37
  profiles. Zero space tabs cross above the centre.
- **G2 left dock (`296 px` narrow / `408 px` wide / `256 px` G5):**
  - *Top horizontal account avatar strip (`44 px`):* `32 × 32 px`
    rounded-square account avatars showing each account's Matrix profile
    picture (`avatar_url`) or, when unset, deterministic initials from
    the display name on a colour hashed from the MXID — with no 3-letter
    tag badges (`WRK`, `TOR`, `PRV`, `ALT`). Each tile carries a corner
    presence pip (solid for a visible centre panel, hollow for a
    background tab), a top-right unread/mention badge on the opposite
    corner, a `+` button to add an account, and a crosshair
    `navigator::RevealFocused` button (`space n s`) that lights up in
    copper when the focused panel differs from the browsed
    `(account, space)`.
  - *Single vertical space rail (`48 px` narrow, toggleable to `170 px`
    icon+label rows, or collapsed into the `G5` dropdown popover):*
    pinned shortcuts (All accounts, Direct messages, Thread inbox,
    Unspaced) above tinted space monograms with primary left edge bars
    for browsing and small presence pips for live panels.
  - *Optional additive multi-select (`ctrl-click`):* unifies single
    account, custom subset and all-accounts inside `BrowseSelection`.
    Selected spaces stay keyed by `(account, space)` (D59) and render as
    **distinct collapsible section headers** with a `Reset ×` pill
    (`Escape`), never flat-shuffled.
  - *Collapsible `On screen` section:* hidden when one panel is open;
    shown automatically at two or more panels, grouped by tab group
    (`Group 1`, `Group 2`) with one-click target assignment.
- **Real Matrix room names & explicit composer targets:** room trees,
  tabs and headers show plain Matrix room names (`m.room.name`, such as
  `Rust & Verus` or `Home Kitchen`) with a lock/globe/DM icon rather
  than IRC-style `#kebab-case` names. Every single-line composer
  placeholder states encryption state, full sender MXID and canonical
  alias with `:host` (for example,
  `Send encrypted as @kai:work.example to #rust-verus:work.example`),
  falling back to the room name when a room has no canonical alias.
- **Auto-hidden tab bars & VS Code-style preview tabs:** any tab group
  holding only one panel hides its tab bar (`tabs.visibility = "auto"`),
  even inside a split view. Multi-tab groups display a `32 px` tab strip
  with **preview tabs italicized**. Single-click previews; double-click,
  `KeepOpen` or typing a draft promotes in place. When two or more
  groups exist, a live `← Opens here` target beacon marks the landing
  group.
- **Per-panel inline member sidebar (`timeline::ToggleMembers`):** lives
  strictly inline on each room panel's right edge (never floating over
  message text), so two split rooms can show independent member lists at
  once without jumping on focus, and narrow panels collapse the sidebar
  individually. Member names and fallback avatars use each sender's
  MXID-hashed `user_colors` entry and show clean display names without
  `(you)` suffixes.
- **Arbitrary vertical, horizontal and nested splits + live
  drag-and-drop:** every panel header carries both **Split right**
  (`space w v`) and **Split below** (`space w s`) controls (and room
  rows expose `v` / `s` on hover), building a recursive layout tree of
  side-by-side and top/bottom splits with resizable dividers
  (double-click to equalize). Dragging any room row, `On screen` entry,
  tab or single-panel header over another panel lights up a live 5-zone
  drop preview (`Split top`, `Split bottom`, `Split left`,
  `Split right`, `Open in group`) and rearranges or splits the tree on
  drop; dragging into a tab bar reorders or moves tabs directly.

![Default single-room layout in kyubi-dark](mockups/workspace-dark.png)

![Multi-account split with preview tabs, target beacon and inline per-panel member sidebar](mockups/workspace-split-dark.png)

![Nested vertical and horizontal split across three live accounts](mockups/workspace-split-nested.png)

![Widened vertical space rail with additive multi-select sections](mockups/workspace-split-multi.png)

### 2. Discord-grade Matrix threads ([plan](../../../plans/discord-grade-threads.md))

- **Room-tree thread branches:** rooms with active visible threads grow
  subtle `├` / `└` sub-items capped by `threads.sidebar_max_per_room`,
  showing pinned/quiet icons, local nicknames, unread badges and a
  `N more threads…` link to the thread list.
- **Cross-room `ThreadInbox` (`space o h`):** `Following` (keeping read
  threads visible, with an `Unread only` `u` toggle), `Mentions`, and
  `Other` tabs, showing account avatars, local-only hints when a server
  lacks MSC4306, plain-English policy badges (`All replies` / `Quiet` /
  `Mentions` / `Muted` / `Default`), and single-key triage hints (`m`,
  `shift-p`, `shift-m`, `v`).
- **Standalone `Thread` panel & plain-English policy menu:** opens
  beside any room without requiring the parent room open; displays a
  breadcrumb (`Rust & Verus › WF-14 weight lemma`), `local name` badge
  (sealed in `Purpose::ThreadMemory`, zero wire event, D23),
  `Parent room` (`g p`) jump, an explicit encrypted/unencrypted thread
  composer with `:host`, and a policy popover using natural labels
  (`Default`, `All replies`, `Quiet watch`, `Mentions only`, `Muted`)
  rather than code identifiers. Note: local desktop notifications
  without MSC4306 would supersede D53 once approved.

![Cross-room thread inbox, standalone thread panel and policy popover](mockups/workspace-threads-dark.png)

### 3. Pre-send image redaction editor & hashed filenames ([plan](../../../plans/image-redaction-editor.md), [privacy-and-security.md](../../../privacy-and-security.md#file-names-bodies-and-generated-text))

- **Modal editor launched from `attachment_review` (`e`):** zoomable
  canvas painting raw decoded bytes (keeping GPUI's `NullHttpClient`)
  with interactive solid opaque boxes (default, optional bucketed width
  padding), photo blur/mosaic, ellipse/rectangle shapes, taskbar crop
  region, keyboard geometry hints (`b`, `c`, `m`, `o`, `h/j/k/l`), and a
  `Compare original` (`p`) toggle.
- **Checkable findings sidebar:** opt-in scan buttons (*Faces (YuNet)*,
  *Text (local OCR)*, *Prompt local VLM…*, and an explicitly marked
  cloud *Jev (ZDR)…* button noting that manual solid boxes are flattened
  first on a metadata-stripped copy), confidence threshold slider
  respecting **sticky user toggles** (`pinned`), per-finding style
  pickers, pixel sizes with zero raw secret text in AccessKit, and a
  high-visibility warning banner whenever `Blur` or `Mosaic` is chosen
  on a text/OCR finding.
- **Outbound filename mode footer:** interactive toggle across `neutral`
  (`image.png`), `hash` (`a4f9c281e0b37d16.png`, truncated BLAKE3 of
  *processed* output bytes with duplicate-send note), `random`
  (`7e21b804d5c9a3f0.png`), and `original` (flagged red), beside the
  metadata-clean and flattened-copy verification status.

![Pre-send image redaction editor and outbound filename bar](mockups/workspace-redact-dark.png)

### 4. Unified background tasks view ([plan](../../../plans/background-tasks-view.md))

- **Status-line pill (`kyubi.status.tasks`):** quiet amber summary
  (`3 tasks · 1 waiting (14s)`) opening the bottom dock (`space o t`).
- **Bottom-dock `Tasks` panel (`ViewKind::Tasks`):** `Active` / `Failed`
  / `Finished` / `All` and per-account filter chips; isolated
  per-account rows showing
  **only the controls backed by real `TaskCapabilities`**:
  - byte-progress attachment upload with Pause/Cancel (`SendQueue`);
  - expandable batch job (`Leaving 12 rooms`) with HTTP 429
    `M_LIMIT_EXCEEDED` countdown (`14 s`), per-room child outcomes and
    `Retry 1` (failed-only);
  - SDK key backup upload marked `observe-only` (no fake pause/cancel);
  - staggered multi-account rename showing D11 `TimingJitter` wait;
  - indeterminate `ffmpeg` HEIC decode (D52) with Cancel only.

![Bottom-dock background tasks view with HTTP 429 countdown](mockups/workspace-tasks-dark.png)

### 5. Privacy dashboard ([plan](../../../plans/privacy-dashboard.md))

- **Zero automatic third-party egress:** opens with homeserver-reported
  `last_seen_ip` and local settings checks, plus a `Reveal IPs` toggle
  (`privacy::ToggleRevealIps`) masking both IP addresses and ASN
  organisation names by default (auto-remasks on focus loss).
- **Five structured hairline-ruled sections:**
  1. *Per-account network route, IP and country:* `last_seen_ip` with
     `last_seen_ts`, offline country code,
     **offline `IpClass` heuristic badges** (`Likely residential/ISP`,
     `Known Tor exit`, `Known VPN`, `Masked / offline`) raising a `High`
     `PA-7` finding on Kai when `network.connections.expect_vpn = true`,
     `privacy.flagged_asns` notice, and explicit single-account
     `Check exit IP` buttons (noting Tor's separate `per_destination`
     circuit).
  2. *Cross-account linkage & same-homeserver controls:* `PA-1` same
     homeserver row pairing Mira (`Live`) and Sage (`Paused`) inside
     mutually exclusive group `hs-home-1` (`PA-4`, randomized `18 min`
     cooldown gap), `accounts.connection.start_mode` selector (`Paused`,
     `On demand (30m)`, `Auto-connect`), and D46 local key-pool note.
  3. *Devices & sessions:* MAS/OAuth browser display name flagged by
     `device_name::check_typed` with `Clear name` and `Batch` actions;
     stale 114-day unverified session.
  4. *Public profile & bound 3PIDs:* carry-over `m.tz` (`PA-3`) with
     one-click `Unset m.tz`; masked bound email with recovery warning.
  5. *Privacy posture:* relaxed room overrides (`m.read` on `Releases`)
     with `Restore safe default`, plus Windows Recall screen-capture
     status (D42) and hashed filename linkage note.

![Privacy dashboard showing masked IPs, offline IP class heuristic and exclusive group controls](mockups/workspace-privacy-dark.png)

### 6. Per-account VPN SOCKS5 proxy pools ([plan](../../../plans/per-account-vpn-proxies.md))

- **Policy selector & honest threat-model strip:** chooses between
  `tor`, `tor-external`, `proxy`, `proxy-pool` and `direct`, explicitly
  stating that one VPN provider still sees every account and the entry
  hop observes SNI/SOCKS5 targets unless combined with WireGuard
  multihop. Shows `Non-anonymous · calls disabled` and
  `socks5h:// remote DNS only`.
- **Fail-closed offline relay banner (`PP-3`):** shows when an assigned
  relay drops while the internal gateway (`10.1.0.1:1080`) still
  answers, refusing fallback to `direct` and offering an explicit
  `Re-roll offline relay` action.
- **Sticky disjoint assignments table (`PP-1`, `PP-2`):** rotation mode
  (`Manual (default)` vs `On restart`), `Prefer distinct countries`,
  country allowlist tags, masked numeric `socks5h://<ip>:1080` literals,
  subnet CIDR check badges (`10.124.0.0/16`, `10.1.0.0/16`), and per-row
  interactive `Re-roll`.
- **Pool sources:** Mullvad in-tunnel refresh (`10.64.0.1:1080`), IVPN
  in-tunnel refresh (`10.1.0.1:1080`), and zero-egress manual file
  import (`nym-socks5-client` / `wireproxy` loopback pools).

![Per-account VPN SOCKS5 proxy pool settings and fail-closed banner](mockups/workspace-vpn-dark.png)

### 7. Runtime declarative theming ([plan](../../../plans/runtime-theming.md))

- **Live `ThemeStudio` panel:** lets users pick any of the four built-in
  Layer-1 colour themes and switch
  **live across four Layer-2/Layer-3 structural recipes**
  (`Flush inkstone`, `Floating cards`, `Iron 98 faux-3D bevel`,
  `Compact IRC`) — repainting the entire mockup window immediately
  without writing code or shaders.
- **TOML source, `user_colors` strip & gradient-aware validator
  (`BC-1..BC-5`):** displays the active theme's 24-swatch `user_colors`
  ring (`15°` hue steps) and declarative TOML snippet alongside WCAG 2.2
  checks — including `user_colors` AA/AAA contrast floors and both
  endpoints of `iron-98`'s focused title-bar gradient (`#0A246A` at
  `14.25:1` AAA vs `#A6CAF0` at `1.70:1` non-blocking warning).
- **Anti-spoofing hard clamps & rescue:** documents minimum
  `alpha >= 0.85` on security/identity slots (`shield_warning`,
  `shield_error`, `focus_ring`, E2EE locks, key-pool badge, account
  markers) and offers a `Reset to built-in` (`theme::ResetToBuiltIn`)
  rescue button.

![Runtime ThemeStudio showcasing the Floating Cards recipe](mockups/workspace-theming-cards.png)

![Runtime ThemeStudio showcasing the Iron 98 bevel recipe and gradient contrast warning](mockups/workspace-theming-iron98.png)

### 8. Internationalisation and localisation ([plan](../../../plans/i18n-and-l10n.md))

- **Live locale switcher (`appearance.language`):** switches between
  English (`en`), German (`de`), Polish (`pl`), Japanese (`ja`) and the
  CI **pseudolocale (`qps-ploc`)** (`[!! ... ~~ !!]` with ~35% width
  expansion), repainting the real window bar, navigator placeholders and
  status bar live.
- **Semantic ID & CLDR plural workbench:** interactive `$count` slider
  exercising Polish `one` / `few` / `many` rules (`1 wiadomość`,
  `3 wiadomości`, `5 wiadomości`), alongside split homographs
  (`dialog-account-remove-cancel` vs `tasks-row-cancel-upload`).
- **Static UI vs wire barrier (`kyubi-matrix ↛ kyubi-i18n`):** table
  contrasting localised chrome and AccessKit labels against
  fixed-English wire output (`"The poll has ended."`, `image.png`),
  omitted `Accept-Language`, and stable ASCII action/log IDs.
- **SOV inline GPUI `(Element)` slots, bidi marks & RTL note:** shows
  natural `ja` word order around account avatars and room names without
  string slicing, a toggle revealing Unicode `U+2068` / `U+2069` isolate
  marks, and an explicit `spike pending` card for RTL layout on
  `gpui-pre 0.3.14`.

![Fluent and ICU4X localisation panel live-switched to Polish](mockups/workspace-i18n-pl.png)

### 9. Plugin system — exploratory ([plan](../../../plans/plugin-system.md))

- **Explicitly framed as deferred post-1.0:** header tag
  (`Exploratory · post-1.0`) and opening notice pointing to Stage 0
  declarative options (themes, keymaps, perspectives, slash templates,
  predicate filters, `kyubi-feature-*` modules) before running
  third-party code.
- **Sandboxed `kyubi-plugin-host` table:** RAM (`16 MiB` cap) and fuel
  (`50 ms` budget) meters, per-account sandbox instantiation count
  (D11), `--no-plugins` safe mode note, and manual local install only
  (zero marketplace egress).
- **SHA-256 update-pinning card:** shows a component auto-disabled when
  its `.wasm` digest changes on disk, surfacing newly requested hosts.
- **Interactive Capability & Taint Gate (`kyubi-core::plugin`):**
  default-deny toggles that raise a live red
  **confined-deputy toxic combination warning** whenever
  `read.room_messages` is paired with `net.http` or `write.send_event`.
- **Bounded `WidgetNode` AST preview:** custom event card painted by the
  host `WidgetKit` inside dashed row boundaries (`depth 3/8`,
  `nodes 7/64`), showing that plugins never hold raw GPUI handles or
  spoof encryption shields.

![Exploratory WASM plugin manager and live toxic-combination taint gate](mockups/workspace-plugins-dark.png)

## Mascot and marks

Suzuri reuses the repository's editable vector SVG marks rather than
adding raster-only assets
([design-language.md, Choosing](../../../design-language.md#choosing)):

- **Mascot:** Foxfire's seeded painterly SVG
  ([foxfire/brand/kyubi-mascot.svg](../foxfire/brand/kyubi-mascot.svg),
  generated by `kyubi-mascot.py`) for empty states and documentation.
- **App icon:** Foxfire's faceted nine-tail SVG
  ([foxfire/brand/kyubi-icon.svg](../foxfire/brand/kyubi-icon.svg)) at
  48 px to 1024 px, paired with Kitsune & Iron's monochrome coiled
  *kamon* SVG
  ([kitsune-iron/brand/kyubi-icon-mono.svg](../kitsune-iron/brand/kyubi-icon-mono.svg))
  at 16 px to 32 px for the window corner, tray icon and high-contrast
  surfaces (tinted via `currentColor` using `accent`).
- **Logotype:** Foxfire's vector wordmark
  ([foxfire/brand/kyubi-logotype.svg](../foxfire/brand/kyubi-logotype.svg)).

All marks stay local-only
([D23](../../../architecture.md#decision-records)).

## Colour

Suzuri provides all four built-in themes as TOML files under `themes/`,
filling the proposed `[users]` `user_colors` list from
[User colours](../../../ui-and-keyboard.md#user-colours) with 24
evenly-spaced hues (`15°` HSV steps, OKLCH-balanced) and adding three
extra tokens beyond the base table in
[ui-and-keyboard.md](../../../ui-and-keyboard.md#theme-files-and-tokens):

- `on_accent` (text painted over `accent` and `highlight_badge`,
  matching Foxfire and Kurogane);
- `bevel_light` and `bevel_dark` (optional Layer-1 defaults for paired
  0-blur inset `BoxShadow` bevels proposed in
  [runtime-theming.md](../../../plans/runtime-theming.md)).

| Token | `kyubi-dark` | `kyubi-light` | `kyubi-high-contrast-dark` | `kyubi-high-contrast-light` |
|---|---|---|---|---|
| `background` | `#111415` | `#E7ECEC` | `#07090A` | `#EBF0F0` |
| `surface` | `#171B1D` | `#F7F9F9` | `#0D1011` | `#FFFFFF` |
| `surface_raised` | `#1F2427` | `#FFFFFF` | `#151A1C` | `#FFFFFF` |
| `overlay` | `#252B2E` | `#FFFFFF` | `#1A2023` | `#FFFFFF` |
| `border` | `#717E84` | `#6F7C81` | `#9CAAB0` | `#4C585D` |
| `divider` | `#293034` | `#D3DCDC` | `#364045` | `#B0BDC2` |
| `bevel_light` | `#394348` | `#FFFFFF` | `#5A6970` | `#FFFFFF` |
| `bevel_dark` | `#0A0C0D` | `#8A969B` | `#000000` | `#4C585D` |
| `text` | `#EDF1F1` | `#151A1C` | `#FFFFFF` | `#080B0C` |
| `text_muted` | `#9CAAB0` | `#4B585E` | `#C9D6DB` | `#2F3B40` |
| `text_disabled` | `#5F6C72` | `#849297` | `#89989F` | `#57656B` |
| `link` | `#5BC7C5` | `#0D6A6D` | `#7CE8E6` | `#05474A` |
| `code_background` | `#131719` | `#EDF2F2` | `#0A0D0E` | `#E9EFEF` |
| `accent` | `#EA742E` | `#BA450B` | `#FF934A` | `#8F2F03` |
| `on_accent` | `#1A0B03` | `#FFFFFF` | `#07090A` | `#FFFFFF` |
| `focus_ring` | `#FF9552` | `#BA450B` | `#FFB378` | `#8F2F03` |
| `selection` | `#1B3336` | `#D5ECEC` | `#123438` | `#D3ECEC` |
| `hover` | `#21272B` | `#E6ECEC` | `#1A2225` | `#E2EAEA` |
| `danger` | `#FF7E85` | `#B81D2B` | `#FFA5AB` | `#870B18` |
| `warning` | `#E8B944` | `#805500` | `#FFD56B` | `#573700` |
| `success` | `#53CA8A` | `#176C40` | `#7CE8AE` | `#094A29` |
| `mention_highlight` | `#362216` | `#FBE7D6` | `#361D0B` | `#FDE6D2` |
| `unread_badge` | `#2D363A` | `#DCE4E5` | `#222C30` | `#DCE5E6` |
| `highlight_badge` | `#EA742E` | `#BA450B` | `#FF934A` | `#8F2F03` |
| `own_message` | `#1B2023` | `#F0F4F4` | `#121719` | `#F2F6F6` |
| `spoiler` | `#313B40` | `#C8D3D5` | `#2B363B` | `#B7C4C7` |
| `shield_warning` | `#E8B944` | `#805500` | `#FFD56B` | `#573700` |
| `shield_error` | `#FF7E85` | `#B81D2B` | `#FFA5AB` | `#870B18` |
| `account_1` | `#5BC7C5` | `#0D6A6D` | `#7CE8E6` | `#05474A` |
| `account_2` | `#69C982` | `#176C40` | `#86E89F` | `#094A29` |
| `account_3` | `#BA92F5` | `#7439AE` | `#D9B5FF` | `#521A87` |
| `account_4` | `#E6B543` | `#805500` | `#FFD56B` | `#573700` |
| `account_5` | `#6EB4F5` | `#195D9E` | `#9AD0FF` | `#0A3F73` |
| `account_6` | `#F280A8` | `#B22B64` | `#FFA8C8` | `#821244` |
| `account_7` | `#9FA6FF` | `#404DC2` | `#B9C0FF` | `#243096` |
| `account_8` | `#EB7B62` | `#A93B1F` | `#FF9D85` | `#7B210B` |
| `hint_label_background` | `#FDE6C4` | `#1D130D` | `#FFE8B8` | `#080B0C` |
| `hint_label_text` | `#1E120A` | `#FDE6C4` | `#07090A` | `#FFF0CE` |

### User colours (`[users].user_colors`)

Every built-in theme — plus the grey-chrome `iron-98.toml` child theme —
defines **24 evenly-spaced hues** placed at exact `15°` HSV intervals
(`0°`, `15°`, …, `345°`) and balanced in OKLCH lightness and chroma.
Even `15°` spacing ensures nearest-hue lookup in `kyubi-core::theme`
gives every swatch an equal `1/24` slice of the colour wheel with zero
bucket bias and keeps each sender on the same hue when switching between
dark, light, high-contrast and child themes. None of the 24 entries
duplicates `account_1` … `account_8` in any theme.

| Hue | Name | `kyubi-dark` | `kyubi-light` | `kyubi-high-contrast-dark` | `kyubi-high-contrast-light` | `iron-98` |
|---|---|---|---|---|---|---|
| `0°` | Carmine rose | `#ED8A8A` | `#9C3535` | `#FFB2B2` | `#751E1E` | `#781D1D` |
| `15°` | Vermilion coral | `#ED8D6D` | `#993B1C` | `#FFB69E` | `#752307` | `#752105` |
| `30°` | Terracotta | `#E3984D` | `#8F4700` | `#FFBA75` | `#663300` | `#663300` |
| `45°` | Amber ochre | `#C9A740` | `#755902` | `#E6C86E` | `#543F00` | `#543F00` |
| `60°` | Citrine gold | `#B2B24B` | `#636300` | `#D1D175` | `#454500` | `#454500` |
| `75°` | Olive chartreuse | `#A0B858` | `#4E6900` | `#C0D67C` | `#374A00` | `#374A00` |
| `90°` | Moss meadow | `#8FBA65` | `#3B6E09` | `#B2DB88` | `#284F00` | `#264C00` |
| `105°` | Leaf green | `#81BD6D` | `#2E6E18` | `#A5DE92` | `#144F00` | `#144F00` |
| `120°` | Fern green | `#77BF77` | `#227022` | `#9BDE9B` | `#0B520B` | `#024F02` |
| `135°` | Emerald pine | `#6DC282` | `#12702A` | `#90E0A4` | `#005214` | `#004F14` |
| `150°` | Jade sage | `#59C28D` | `#007038` | `#7FE3B1` | `#005229` | `#004F28` |
| `165°` | Mint viridian | `#3FC4A3` | `#006E52` | `#6DE3C5` | `#004F3B` | `#004C39` |
| `180°` | Seafoam teal | `#08C2C2` | `#006B6B` | `#5FE3E3` | `#004C4C` | `#004C4C` |
| `195°` | Glacier cyan | `#37BAE6` | `#00678A` | `#6BDAFF` | `#004961` | `#004961` |
| `210°` | Cerulean sky | `#68B0F7` | `#175EA6` | `#9ECFFF` | `#034180` | `#004182` |
| `225°` | Azure cobalt | `#8CA7FA` | `#3D58A8` | `#B8C9FF` | `#243C82` | `#223B85` |
| `240°` | Periwinkle | `#A0A0FA` | `#5151A8` | `#B8B8FF` | `#373782` | `#373782` |
| `255°` | Iris indigo | `#B19BF2` | `#614BA3` | `#C9B8FF` | `#45327D` | `#45327D` |
| `270°` | Amethyst violet | `#BE95E8` | `#704699` | `#DBB8FF` | `#512D75` | `#512B78` |
| `285°` | Wisteria purple | `#CC90E0` | `#7C428F` | `#E8B4FA` | `#5A296B` | `#5C276E` |
| `300°` | Orchid plum | `#D68DD6` | `#853D85` | `#F2AEF2` | `#632663` | `#632463` |
| `315°` | Magenta berry | `#DB8CC8` | `#8C3B78` | `#FCACE8` | `#692157` | `#6B2058` |
| `330°` | Camellia pink | `#E68AB8` | `#943565` | `#FFADD6` | `#701F48` | `#701D47` |
| `345°` | Crimson blush | `#EB88A1` | `#99344D` | `#FFB2C6` | `#751C32` | `#751A31` |

### Contrast

Computed on 2026-12-09 (with `user_colors` added and checked on
2026-12-10) using the WCAG 2.2 relative-luminance formula across all ten
surfaces for text tokens (`background`, `surface`, `surface_raised`,
`overlay`, `code_background`, `hover`, `selection`, `mention_highlight`,
`own_message`, `unread_badge`), all four base surfaces for UI and
account tokens (`background`, `surface`, `surface_raised`, `overlay`),
and both base (`background`, `surface`) and reading surfaces
(`own_message`, `hover`, `selection`, `mention_highlight`,
`surface_raised`, `overlay`) for all 24 `user_colors`. Computed, not
verified.

| Token | Standard target | Dark min | Light min | HC target | HC Dark min | HC Light min |
|---|---|---|---|---|---|---|
| `text` | 4.5:1 | 10.85 | 13.60 | 7.0:1 | 13.34 | 15.41 |
| `text_muted` | 4.5:1 | 5.17 | 5.70 | 7.0:1 | 8.97 | 9.01 |
| `link` | 4.5:1 | 6.13 | 4.93 | 7.0:1 | 9.24 | 8.17 |
| `danger` | 4.5:1 | 5.04 | 5.01 | 7.0:1 | 7.13 | 7.84 |
| `warning` | 4.5:1 | 6.74 | 5.06 | 7.0:1 | 9.52 | 8.40 |
| `success` | 4.5:1 | 5.99 | 5.00 | 7.0:1 | 8.90 | 8.10 |
| `border` | 3.0:1 | 3.43 | 3.61 | 4.5:1 | 6.90 | 6.38 |
| `accent` | 3.0:1 | 4.81 | 4.46 | 4.5:1 | 7.47 | 7.09 |
| `focus_ring` | 3.0:1 | 6.61 | 4.46 | 4.5:1 | 9.39 | 7.09 |
| `account_1` … `account_8` | 3.0:1 | 5.15 | 5.14 | 4.5:1 | 8.17 | 8.61 |
| `user_colors` (24 hues, on `background` / `surface`) | 4.5:1 | 7.08 | 5.15 | 7.0:1 | 10.31 | 8.15 |
| `user_colors` (24 hues, all reading surfaces) | 4.5:1 | 5.45 | 4.98 | 7.0:1 | 7.20 | 7.58 |
| `user_colors` fallback initials (`background` or `text`) | 4.5:1 | 7.55 | 5.15 | 7.0:1 | 10.77 | 8.15 |
| `on_accent` (on `accent`) | 4.5:1 | 6.44 | 5.32 | 7.0:1 | 9.05 | 8.15 |
| `hint_label_text` (on `hint_label_background`) | 4.5:1 | 15.09 | 15.02 | 7.0:1 | 16.61 | 17.50 |

Because every entry in `kyubi-high-contrast-dark` and
`kyubi-high-contrast-light` clears `7.0:1` (AAA) across every reading
surface, sender display names stay coloured under both high-contrast
themes instead of collapsing to plain `text`. For the illustrative
`iron-98.toml` child theme, all 24 `user_colors` score at least `4.77:1`
across its classic grey surfaces (`#B8B5AD` / `#D4D0C8` / `#DFDBD2` /
`#C7D8EE`) and fallback initials, while `#FFFFFF` text on the focused
header gradient `{ from = "#0A246A", to = "#A6CAF0" }` scores `14.25:1`
on the left stop and `1.70:1` on the right stop (non-blocking diagnostic
under `runtime-theming.md`).

## Type

Recommended bundled pair
([Q116](../../../open-questions.md#for-the-user)): **Source Sans 3**
(OFL-1.1) and **JetBrains Mono** (OFL-1.1), chosen for broad Latin
Extended, Cyrillic and Greek coverage supporting
[i18n-and-l10n.md](../../../plans/i18n-and-l10n.md) and unambiguous
glyphs in Matrix IDs, hashes and IP addresses. Both licence strings
should be checked against upstream release archives before bundling.
Offline mockups fall back to system fonts (`Segoe UI Variable Text`,
`SF Pro Text`, `Cascadia Mono`, `SF Mono`) with zero network fetches.

| Role | Family | Size | Weight | Line height |
|---|---|---|---|---|
| Panel title | Sans | 13.5 px | 650 | 1.35 |
| Message body | Sans | 13.5 px | 400 | 1.48 (`max-width: 760 px`) |
| Room tree entry | Sans | 12.6 px | 400 / 600 active | 1.35 |
| Thread sub-item | Sans | 11.7 px | 400 / 600 active | 1.30 |
| Tabs, member rows | Sans | 12 px | 500 / 600 active | 1.30 |
| Timestamps, MXIDs, hashes, IPs | Mono | 10.5–11.5 px | 400–600 | 1.35 (`tabular-nums`) |
| Keycaps, hint labels | Mono | 10–10.5 px | 600–800 | 1.0–1.3 |

## Chrome rules

- **Sentence case throughout.** Section headings, badges, filter tabs
  and table headers use sentence case rather than tracked all-caps
  labels.
- **Warm copper for focus, cool teal for selection.** When two or more
  tab groups are open, the focused group gets a `1 px` `accent` frame
  and a `2 px` `accent` active-tab top bar; the navigator's landing
  target adds a `focus_ring` inset beacon when hovered or pointed. Room
  tree selection and timeline row selection use cool `selection` +
  `link` edge rules so they stay distinct from warm `mention_highlight`
  rows.
- **Avatar-first account identity (no 3-letter tags).** Account identity
  relies on each account's Matrix profile picture (`avatar_url`),
  falling back to deterministic initials from the display name (or
  localpart) on a colour hashed from the MXID when unset. Colour is
  never the sole signal: avatars pair with full MXIDs in composers,
  status bar tooltips and detail tables instead of repeating 3-letter
  tag badges (`WRK`, `TOR`, `PRV`, `ALT`) across every tab and header.
  On light, high-contrast light and `iron-98` themes, fallback initials
  flip to `#FFFFFF` for legible contrast over dark saturated tiles.
- **Deterministic sender colours & clean member lists.** Following
  [User colours](../../../ui-and-keyboard.md#user-colours), each
  sender's MXID (`@localpart:server`) is hashed in the account actor
  into an opaque `UserColorSeed` (so no MXID crosses into `kyubi-ui`,
  `kyubi-core`, AccessKit or snapshots) and mapped to the nearest hue in
  the active theme's 24-swatch `user_colors` list. Both timeline sender
  display names (including quoted reply authors), member list display
  names and circular fallback avatars use that same swatch, picking
  whichever of `background` or `text` yields higher contrast for avatar
  initials. Member lists display plain names without `(you)` suffixes.
- **Shape distinguishes hierarchy.** Account avatars in the G2 strip and
  chrome use rounded squares (`7 px` radius in the strip, `4 px`
  inline); people in timelines and member sidebars use circles
  (`999 px`). Under runtime theming (`iron-98`, `cards`), the same
  semantic elements stay distinguished while adopting the active
  recipe's radii.
- **Plain-English chrome and authentic Matrix identifiers.** User-facing
  controls avoid leaked internal identifiers (for example,
  `All replies`, `Quiet watch` and `Mentions only` rather than
  `FollowAll`, `WatchQuiet`, `MentionsOnly`; no `PA-7`, `PP-3` or
  `Link::Target` codes in ordinary labels). Navigation shows real Matrix
  `m.room.name` values without fake `#kebab-case` prefixes, while
  composers show encryption status, sender MXID and canonical
  `#alias:host` (or room name when no alias exists).
- **Quiet structure inside data panels.** Privacy, VPN proxy pool,
  tasks, i18n and plugin panels rely on `1 px` `divider` rules, thin
  left severity bars and tabular columns rather than stacking shadowed
  cards around every row.
- **Anti-spoofing minimums.** Security indicators (`shield_warning`,
  `shield_error`, E2EE lock badges, D46 key-pool notices,
  sending-account rails) stay visible above `0.85` opacity across every
  runtime theme.

## Mockup and screenshots

Open [mockups/workspace.html](mockups/workspace.html) directly in any
modern browser:

- Switch across all **10 scenes** (`Default`, `Splits & Nav`, `Threads`,
  `Image Redact`, `Tasks`, `Privacy`, `VPN Pools`, `Theming`,
  `i18n / l10n`, `Plugins (maybe)`), **4 built-in colour themes**,
  **4 runtime style recipes**, and **4 keyboard overlays**
  (`Command palette`, `Quick switcher (t:)`, `Which-key`, `Hints`).
- Click account chips and vertical space tiles to browse;
  **`ctrl-click` (or `cmd-click`)** to additively multi-select accounts
  or spaces into grouped sections (`Escape` resets).
- Single-click a room to open an italicized **preview tab**;
  double-click the room or tab (or send a message in its single-line
  composer) to promote it to a kept tab. Drag rooms, tabs, `On screen`
  items or panel headers onto any panel's top, bottom, left, right or
  centre drop zone to build vertical, horizontal or nested splits, and
  drag split dividers to resize (double-click to equalize). Toggle
  independent inline per-panel member sidebars in any split.
- Cycle the G2 space rail between narrow (`48 px`), wide (`170 px`
  icon+label) and the `G5` dropdown popover.
- Toggle mask styles, threshold slider (preserving pinned sticky
  toggles), crop, `Compare original` and outbound filename mode inside
  `Image Redact`; toggle `Reveal IPs` and quick remediations inside
  `Privacy`; re-roll exits inside `VPN Pools`; switch live locales and
  move the CLDR plural slider inside `i18n / l10n`; toggle capabilities
  inside `Plugins (maybe)` to trigger or clear the toxic-combination
  taint warning.
- Query parameters pin any state deterministically for screenshots:
  `?scene=split&layout=nested&theme=dark&style=flush&rail=wide&multi=1&locale=en&overlay=none&frameless=1`.

Additional theme renders captured at `1440 × 900`:

- [kyubi-light](mockups/workspace-light.png)
- [kyubi-high-contrast-dark](mockups/workspace-hc-dark.png)
- [kyubi-high-contrast-light](mockups/workspace-hc-light.png)

## Who made what

Made on 2026-12-09 (updated 2026-12-10 for `user_colors` and clean
member lists) in one Antigravity session in T3 Code on `master`.

| Part | Made by | How |
|---|---|---|
| Palette, WCAG 2.2 AA/AAA contrast script, four built-in TOML themes and two child runtime-theme examples | Gemini 4 Neon (XHigh) | Computed every token pair (and `iron-98` gradient endpoints) with an ephemeral Python script via `uv run` |
| Interactive offline HTML mockup (`mockups/workspace.html`) covering all nine exploratory plans | Gemini 4 Neon (XHigh) | Hand-written self-contained HTML, CSS, JS and inline SVG icons/screenshot with zero remote fetches |
| Sixteen `1440 × 900` frameless PNG captures (`mockups/workspace-*.png`) | Gemini 4 Neon (XHigh) | Rendered deterministically via headless Chrome (`?frameless=1`) and inspected visually across all scenes |
| Mascot and marks | Reused from Foxfire and Kitsune & Iron | References existing editable vector SVGs in the repository; no new raster assets added |
| This README and `docs/design-language.md` updates | Gemini 4 Neon (XHigh) | Hand-written and checked with `just md-check`, `just skills-check` and `just reuse` |
