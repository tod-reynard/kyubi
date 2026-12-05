# Research: Rust UI toolkits (2026-12-05)

> Research record made on 2026-12-05 by research agents. It is kept as
> evidence and is not maintained: where it and the design docs disagree,
> the design docs decide. R2 names GPUI as the owner's requirement, and
> D2 (proposed) records the current choice: gpui-pre 0.3.14 (Zed
> f126950) with gpui-component 0.11.0. This record informs D2. It does
> not override R2. Adopting another toolkit would need the owner to
> change R2 and supersede D2.

## Evidence labels

- **[V]**: read in source, in official docs, or in official metadata
  (the crates.io API, the GitHub API, a repository or crate at a named
  version or commit).
- **[S]**: a search snippet or a third-party write-up only.
- **[I]**: inferred.

Versions, issue and pull request states, star counts and download counts
are as read on 2026-12-05 unless another date is given. GitHub
code-search totals are the search API's approximate estimates. They
drift between runs and include forks, so they are rounded here and show
orders of magnitude only.

## Method

Both passes ran on 2026-12-05.

**Pass 1** found and documented the candidates.

1. Three discovery sweeps returned 562 raw entries. The registry sweep
   covered crates.io. The web sweep covered search engines, awesome
   lists and forums. The apps sweep covered shipped desktop apps and
   their manifests. Queries were meant to name only toolkits and generic
   features; the one exception is recorded under Verification limits.
2. Triage sorted the entries into 19 deep dossiers, 25 brief notes and
   32 excluded entries or groups. A completeness critic checked for
   toolkits placed in no tier or in the wrong tier.
3. Each deep toolkit got one dossier, written from crates.io metadata,
   from source at a named commit or crate tarball, and from official
   docs. A separate verifier re-checked each dossier's decisive claims
   adversarially and marked each one confirmed, corrected, refuted or
   unverifiable.

**Pass 2** added six criteria the owner raised:

- fit to kyubi's UI shape;
- agent drivability;
- correctness guarantees;
- security and leaks;
- AI design authoring;
- drawing kyubi's RichText model.

Each criterion was researched and then adversarially verified for every
deep toolkit, and the results were condensed into one evidence card per
toolkit. Three judges scored every card from 0 to 5 per criterion, each
with a different lens:

- **Judge 1** is a pragmatic maintainer who must ship and keep shipping
  on Windows, Linux and macOS over several years.
- **Judge 2** is a security and correctness reviewer. It weighs what
  source, tests and track record prove above what is documented, and
  treats any path from untrusted content to code execution or network
  egress as severe.
- **Judge 3** is a skeptic of hype and novelty. It discounts claims that
  rest on [S] or [I] evidence, young projects, and benchmarks by
  interested parties.

A criterion's score is the mean of the three judges' scores. The total
is the weighted sum of those means, scaled to 100. Pass 1 used other
weights and pass/fail gates. This record supersedes pass 1's scores and
replaces its draft. It reuses pass-1 detail where pass 2 did not
contradict it. The brief notes and the exclusion list are carried over
from pass 1 and were not re-checked in pass 2.

Scale: 5 means the toolkit fully meets kyubi's need today, with
evidence; 3 means workable with notable effort or risk; 1 means largely
missing; 0 means absent or blocked.

| Criterion | Weight | Covers |
|---|---|---|
| agent drivability | 14 | headless rendering, tree dumps, scripted input, in-process tests, remote automation, and the OS accessibility tree as an automation channel |
| keyboard, actions, focus | 10 | named actions, keymaps, key contexts, multi-stroke sequences, focus control |
| security and privacy | 10 | attack surface for untrusted content, script engines and IPC, C/C++ components and their CVE path, egress, telemetry |
| rich text and IME | 9 | drawing the RichText model with selection, the multi-line composer, IME, spellcheck |
| maturity and supply chain | 9 | releases, cadence, API stability, maintainers, bus factor, git or patch needs, toolchain fit |
| correctness guarantees | 9 | state-model guarantees, how missed updates fail, panics, unsafe and C/C++ footprint, CI testing, fit with a verified plain-data core |
| AI design authoring | 8 | how well AI models can produce polished designs with it |
| UI shape fit | 7 | paned, tiling, keyboard-driven UI; docks, splits, tabs; multiple windows |
| virtualized lists | 7 | variable height, bottom anchoring, tail follow, stable selection over splices |
| screen-reader accessibility | 5 | real screen-reader support on three desktops |
| state model and async | 5 | rendering from an external plain-data core; tokio coexistence; waking from channels |
| performance at scale | 5 | sparse updates in large live trees, many panels |
| theming | 2 | light and dark following the system, user themes |

The owner set these weights on 2026-12-05. The same day the owner
decided that the OS accessibility tree matters first as an automation
channel: kyubi-ctl and xa11y read it by stable accessibility IDs (R9,
D25). Serving screen-reader users is a nice-to-have, not a driver.

There were no pass/fail gates. A licence that GPL-3.0-or-later cannot
use would have been reported as a dealbreaker, and none was found. Qt
can be used through its LGPL-3.0-only or GPL-3.0-only options and Slint
through its GPL-3.0-only option. Either choice makes the shipped binary
effectively GPL-3.0-only under D27 [V licence texts; I consequence].

## Summary

Ranking by weighted total out of 100:

1. GPUI: 72.5
2. Rune: 61.1
3. zgx: 58.9
4. Slint: 58.3
5. egui / eframe: 57.4
6. Teksilo: 56.2
7. Tauri 2: 54.8
8. Qt via CXX-Qt: 54.1
9. Makepad: 52.4
10. Iced: 51.4
11. zgui: 51.1
12. gtk4-rs + libadwaita + Relm4: 47.6
13. zng: 47.2
14. Xilem / Masonry: 46.0
15. Freya: 45.9
16. Dioxus: 45.6
17. Floem: 35.4
18. KAS: 32.3
19. Vizia: 31.5

**GPUI leads by 11.4 points, on the criteria kyubi's shape depends on.**

- **Keyboard (4.67).** GPUI is the only toolkit with all three of: a
  named-action registry with build-by-name, nested key-context
  predicates, and multi-stroke sequences with a pausable pending-input
  timeout. zgx has nested context predicates and sequences of up to four
  strokes, but a fixed 1 s timeout and no public action names or
  registry [V].
- **Lists (4.5).** `ListState` already has tail-follow, bottom alignment
  and focus-preserving splices [V].
- **UI shape (4.67).** Zed is a shipped, keyboard-driven tiling editor
  built on GPUI. Its GPL-3.0-or-later workspace, vim, which-key and
  palette crates can be adapted under D21 [V].
- **AI authoring (4.0, behind only Tauri).** It has a large public
  corpus and shipped agent skills [V estimate].
- **Weak points.** Correctness scores 2.5: the App is a runtime-checked
  `RefCell<App>` that panics on re-entrancy, Windows crash issues #67152
  and #65799 are open, and a forgotten `cx.notify()` fails silently.
  Performance at scale scores 2.83: without `.cached()`, every notify
  re-renders every view, and cached views drop accessibility nodes while
  zed#66690 stays open [V].

**No alternative is both capable and mature.** Places 2 to 9 lie within
9 points of each other.

- **Capable but young: Rune, zgx, Teksilo.** They score well on agent
  tooling, rich text and chat-shaped lists, but only 1 to 1.5 on
  maturity. Each is weeks or months old with one or two human
  maintainers. Rune needs a git dependency and a nine-crate
  `[patch.crates-io]` block; zgx is on crates.io, but its accessibility
  fixes live in seven repository-only patches that kyubi would probably
  carry by git rev; Teksilo breaks its API every few days. Rune has no
  keymap or action layer at all [V].
- **Mature but missing kyubi's core pieces.**
  - Slint and egui have among the best supply chains (4.33 and 4.0), but
    score 1 to 1.83 on keyboard, rich text and lists [V].
  - Qt has the strongest OS accessibility tree, but the weakest defaults
    for untrusted content and a binding whose memory safety rests on
    convention (security 1.5, correctness 1.5) [V].
  - Tauri draws text best, but puts untrusted content in a script engine
    that can reach Rust over IPC, and wry/tauri leave WebView2's
    required diagnostic data and crash-dump upload on, mitigable only in
    part (security 1.0) [V docs; I mitigation].

Compared with pass 1, the new criteria moved Qt from 2nd to 8th and
moved Rune, Slint, egui and Iced up.

**For kyubi and D2, the evidence supports keeping GPUI and investing
inside it [I].** The work the cards identify:

- **Bump the pins** to gpui-pre 0.3.15 and gpui-component/gpui-base
  0.12.0. That brings `LiveRegion`, AccessKit 0.25 password masking and
  `text_scale_factor`.
  - The next snapshot brings async window creation (#66285, merged
    2026-12-04) and taffy 0.16 [V].
  - The GIF atlas fix (#67659) and AccessKit in view tests (Zed
    80d66a3b03) are merged on Zed main and should arrive in a later
    snapshot [V merged; I arrival].
- **Fence link opening.** `App::open_url` is an unchecked
  `ShellExecuteW` on Windows and has no scheme allowlist on Linux.
  kyubi-core should decide on a scheme allowlist and a confirmation step
  [V].
- **Fence SVG.** usvg's default resolver reads any local file named in
  `<image href>`. That path is reachable through `Image::from_bytes` and
  through a pasted `image/svg+xml` clipboard item on Windows. Sniff
  formats, and refuse SVG from the network and from paste [V].
- **Prove the run conversion in kyubi-core.** `StyledText::with_runs`
  panics in release builds when runs do not tile the text on char
  boundaries, so the RichText-to-runs conversion must be proved correct
  [V panic; I remedy].
- **Fix `aria_position_in_set` at the kyubi-ui call sites** (10 when the
  survey counted them; 13 uses by the time this record was written).
  kyubi passes 1-based positions and a set size on each item. The UIA
  and AT-SPI adapters add 1 to the position and read the set size from
  the container [V call sites and adapters; I consequence, not heard
  live].
- **Wire selection across blocks** through gpui-base's
  `TextSelectionHandle`. A hand-built `BlockNode` tree is selectable
  only inside a source-built `TextView` [V].

**What would make a switch worth its cost.** Any move rewrites the view
layer and the GPUI-typed kyubi-feature-api. kyubi-ui is about 13,900 to
15,000 lines; the count varied because the tree was being edited during
the survey. Per candidate this means several person-weeks to several
person-months [I].

A candidate would have to:

- match GPUI on the action and key-context layer and on the timeline
  list;
- beat GPUI where it is weak: a single update path, sparse updates with
  accessibility intact, and stable automation IDs on three desktops;
- have a crates.io release line with more than one maintainer.

None does today. Watch:

- **Rune:** a crates.io release without its patch block, and an action
  layer.
- **zgx:** `View::id` forwarded to `author_id`, its seven patches
  upstreamed, and a second maintainer.
- **Teksilo:** its January 2027 API freeze and multi-stroke keys.
- **GPUI itself:** a fix for zed#66690, or the retained view tree
  landing.

## Scores

Criterion means over the three judges; the total is computed from the
means.

| # | Toolkit | Total | Drv | Keys | Sec | Text | Mat | Corr | AI | Shape | Lists | SR | State | Perf | Theme |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | GPUI | 72.5 | 3.5 | 4.67 | 3.5 | 3 | 3.33 | 2.5 | 4 | 4.67 | 4.5 | 3 | 3.83 | 2.83 | 3.83 |
| 2 | Rune | 61.1 | 3.67 | 1.67 | 3.5 | 3.83 | 1 | 2.5 | 2.67 | 3.5 | 4.33 | 3 | 4.5 | 2.83 | 4.33 |
| 3 | zgx | 58.9 | 2.67 | 3.5 | 4 | 3.67 | 1.33 | 2 | 1.67 | 3 | 3.83 | 2.5 | 3.67 | 3.5 | 4.83 |
| 4 | Slint | 58.3 | 3.5 | 1.5 | 3.83 | 1.33 | 4.33 | 3.5 | 3.5 | 2 | 1.83 | 2.67 | 3.83 | 2.5 | 3.5 |
| 5 | egui / eframe | 57.4 | 3.33 | 1 | 4.33 | 1.67 | 4 | 3.33 | 3 | 3.17 | 1.5 | 2.17 | 4 | 2.5 | 3 |
| 6 | Teksilo | 56.2 | 3.5 | 2.5 | 3.17 | 3.17 | 1.5 | 2.5 | 2 | 2.5 | 3 | 3 | 3.33 | 3.17 | 4.5 |
| 7 | Tauri 2 | 54.8 | 2.33 | 1.17 | 1 | 4 | 4 | 1.33 | 4.33 | 3.33 | 3 | 3.5 | 3 | 3.17 | 4.17 |
| 8 | Qt via CXX-Qt | 54.1 | 3.17 | 2 | 1.5 | 3 | 2.67 | 1.5 | 3.17 | 2.67 | 3 | 3.83 | 3 | 3.83 | 4 |
| 9 | Makepad | 52.4 | 3.5 | 2.5 | 2.17 | 3.33 | 1 | 1.5 | 2.17 | 3.5 | 3.83 | 2.5 | 2.5 | 3 | 2.5 |
| 10 | Iced | 51.4 | 2.33 | 0.83 | 4 | 1.67 | 2.5 | 4 | 2.67 | 3.5 | 1.5 | 0.33 | 4.5 | 3 | 3.5 |
| 11 | zgui | 51.1 | 2.67 | 1.5 | 4.17 | 2 | 1.33 | 2.83 | 2.5 | 3 | 1.17 | 2.5 | 3.5 | 3.67 | 4.33 |
| 12 | gtk4-rs + libadwaita + Relm4 | 47.6 | 1.33 | 2 | 2.33 | 3 | 3.17 | 2.17 | 2.17 | 2.5 | 2.17 | 2 | 3.17 | 3.67 | 3.5 |
| 13 | zng | 47.2 | 2.17 | 3 | 3 | 2 | 2 | 2.5 | 1.5 | 2.5 | 1 | 2.33 | 3.17 | 3.33 | 3.17 |
| 14 | Xilem / Masonry | 46.0 | 2.5 | 1 | 3.83 | 1.5 | 2.17 | 3.5 | 1.5 | 1.5 | 2 | 2 | 3.83 | 2.67 | 1.67 |
| 15 | Freya | 45.9 | 2.67 | 1.17 | 2.5 | 1.67 | 2 | 2.17 | 2.83 | 3 | 1.33 | 2.17 | 3.5 | 2.67 | 4 |
| 16 | Dioxus | 45.6 | 1.83 | 1 | 3 | 3 | 2.17 | 2.33 | 3.17 | 2.33 | 1.17 | 1.67 | 3.5 | 2.33 | 3.83 |
| 17 | Floem | 35.4 | 1.17 | 1.5 | 3.83 | 1 | 0.83 | 2.17 | 1.5 | 2.5 | 1 | 0 | 3.5 | 2.17 | 3.33 |
| 18 | KAS | 32.3 | 0.67 | 1.33 | 3.83 | 1 | 1.5 | 2.5 | 1 | 1.5 | 1 | 0.17 | 2.67 | 2.33 | 2 |
| 19 | Vizia | 31.5 | 1 | 1 | 2.17 | 1.17 | 1.5 | 1.5 | 1.67 | 2 | 1 | 1.17 | 3 | 2.17 | 4 |

Key, with weights:

- **Drv**: agent drivability (14)
- **Keys**: keyboard, actions, focus (10)
- **Sec**: security and privacy (10)
- **Text**: rich text and IME (9)
- **Mat**: maturity and supply chain (9)
- **Corr**: correctness guarantees (9)
- **AI**: AI design authoring (8)
- **Shape**: UI shape fit (7)
- **Lists**: virtualized lists (7)
- **SR**: screen-reader accessibility (5)
- **State**: state model and async (5)
- **Perf**: performance at scale (5)
- **Theme**: theming (2)

Versions scored:

| Toolkit | Version scored |
|---|---|
| GPUI | the D2 pin |
| Rune | git `dev` 31ee2a1 |
| zgx | 0.2.0 / main 72f9bd2, with its patches |
| Slint | 1.19.1 |
| egui | 0.38.0 |
| Teksilo | 0.31.0 |
| Tauri | 2.13.0 |
| Qt | cxx-qt 0.10.0 over Qt 6.12.1 |
| Makepad | git main 15cf31c |
| Iced | 0.14.0 |
| zgui | main b985e19 |
| gtk4-rs | gtk4 0.11.5 / libadwaita 0.9.2 / relm4 0.11.0 |
| zng | 0.26.1 |
| Xilem | 0.5.0 |
| Freya | 0.5.4 |
| Dioxus | both routes: desktop webview (dioxus 0.7.10 / 0.8.0-alpha.4 over wry 0.57) and Native (dioxus-native 0.8.0-alpha.4 over Blitz 0.3.0-beta.6) |
| Floem | main 1351ffb |
| KAS | 0.17.0 |
| Vizia | 0.4.0 |

**Judge disagreements.** No criterion of any toolkit has a spread of 2
or more between the highest and lowest judge. The largest spread is 1.5,
and seven more criteria differ by 1.0. The scoring records no per-judge
reasons, so the reasons below are inferred from the judges' lenses and
the evidence cards [I]:

- **zgui, performance (3 to 4.5).** The only strong evidence is the
  author's own benchmark on an unpublished harness [S].
- **zgx, performance (3 to 4).** The only benchmark was run by the
  vendor on one Mac, against gpui 0.2.2 [V].
- **Slint, performance (2 to 3).** A competitor's harness measured 172
  ms per label edit at 3,000 rows [S].
- **Teksilo, agent drivability (3 to 4).** The tooling is strong in
  source, but none of it was run [V/I].
- **Teksilo, theming (4 to 5).** The WCAG-in-CI claim comes from the
  docs site only [S].
- **Makepad, agent drivability (3 to 4).** It has the richest automation
  endpoint in the survey, but the endpoint is five weeks old and
  unvalidated [V].
- **Dioxus, security and rich text (2.5 to 3.5 each).** The webview and
  Native routes differ sharply on both.

The judges agreed closely. That may reflect shared evidence cards more
than independent judgment, so small differences between neighbouring
totals mean little [I].

## Deep toolkits

The sections below follow the ranking. Criterion lines condense each
toolkit's evidence card and keep its labels. "Corrections" lists the
pass-2 verifier's changes.

### 1. GPUI (gpui-pre + gpui-component/gpui-base): 72.5

**Snapshot.**

- D2 pins gpui-pre 0.3.14 (2026-11-23, Zed f126950) with
  gpui-component/gpui-base 0.11.0.
- The latest releases are gpui-pre 0.3.15 (2026-11-30) and
  gpui-component/gpui-base 0.12.0 (2026-11-30).
- Licence Apache-2.0. Backed by Zed Industries and, for GPUI Kit,
  Longbridge. Both crates are published by one crates.io owner.
- The crates.io `gpui` 0.2.2 (2025-10-22) is stale [V].

**By criterion:**

- **Agent drivability (3.5).** `TestAppContext` simulates keystrokes,
  input and clicks, dispatches actions, and runs to idle on a seeded
  scheduler with a test clock [V]. There is no headless renderer on
  Windows (it exists on macOS and Linux). `render_to_image` works only
  on live DirectX and macOS windows [V]. `author_id` maps to the UIA
  AutomationId, the AT-SPI id and the macOS identifier; Q88 confirmed
  this on Windows, including a minimized window (2026-12-03) [V]. View
  tests do not activate AccessKit at either pin; Zed main fixed that in
  80d66a3b03 [V]. There is no remote protocol; kyubi-ctl supplies one.
- **Keyboard, actions, focus (4.67).** Typed actions with JSON schemas,
  `build_action` and `all_action_names` [V]. Nested context predicates.
  Multi-stroke sequences with a pausable timeout and the hooks a
  which-key overlay needs [V]. Unhandled actions are silently ignored
  [V].
- **Security and privacy (3.5).** Text is drawn as native glyph runs. No
  webview, script engine, HTTP or TLS appears in the dependency trees,
  and the default HTTP client is `NullHttpClient` [V crate-name scan].
  Hazards: unchecked `open_url`; the usvg local-file read; GIF atlas
  growth until GPU memory runs out (present at both pins; fixed on Zed
  main by #67659, merged 2026-12-01); notices that ttf-parser and
  rustybuzz are unmaintained [V].
- **Rich text and IME (3).** `StyledText` and `InteractiveText` cover
  styled runs and link ranges, but runs have no baseline shift for
  sup/sub [V/I]. gpui-base's `BlockNode` tree covers paragraphs,
  headings, quotes, lists, code, rules and tables; details/summary,
  maths and spoilers need custom elements [V/I]. Selection must be
  hand-wired [V]. Windows IME uses IMM32 only, and there is no platform
  spellchecker [V].
- **Maturity and supply chain (3.33).** Weekly breaking snapshots from a
  single publisher [V]. Everything comes from crates.io under Apache or
  MIT [V]. Upstream is very active [V].
- **Correctness guarantees (2.5).** Mutation is scattered and needs an
  explicit `cx.notify()` [V/I]. The `RefCell<App>` panics on
  re-entrancy; #67152 and #65799 are open, and fix PR #67341 is unmerged
  [V]. Unsafe line counts: gpui-pre 52, gpui-pre-windows 453,
  gpui-pre-macos 323, gpui-component 78 [V]. Zed CI runs Miri only on
  the scheduler crate [V].
- **AI design authoring (4).** Tailwind-like builder styling. About 217k
  public Rust files use `gpui::`, most likely largely Zed copies
  (unmeasured) [V estimate; I]. Shipped agent skills [V]. The weekly API
  churn makes what models remember go stale [V].
- **UI shape fit (4.67).** Zed is the reference app [V]. gpui-base's
  dock keeps a pure-data `PaneTree`, kyubi's own pattern [V]. kyubi-ui
  already renders the kyubi-core layout tree directly [V].
- **Virtualized lists (4.5).** `ListState` has `FollowMode::Tail`,
  `ListAlignment::Bottom`, `splice_focusable` and `remeasure_items` [V].
  Re-read `list.rs` at each bump (#67843) [V].
- **Screen-reader accessibility (3).** A real AccessKit bridge. No live
  region in core; gpui-component 0.12.0 adds one, and #67481 is open
  [V]. Linux window bounds are never sent [V]. No live screen-reader
  test.
- **State model and async (3.83).** Entities with notify-driven
  invalidation; `#[must_use]` tasks; `gpui_tokio` [V].
- **Performance at scale (2.83).** Without caching, every view
  re-renders. A third-party measurement gave 92 ms per label change at
  3,000 uncached rows [S]. Zed's own plan reports 9 to 17% less draw CPU
  from layout caching [V].
- **Theming (3.83).** Follows the system appearance; gpui-component
  provides JSON theme tokens [V].

**Strengths:**

- the exact shape, proven in Zed;
- D25-ready actions and key contexts;
- a chat-capable `ListState`;
- no webview and no egress by default;
- automation IDs confirmed by a live test on Windows;
- a deterministic test harness;
- shipped agent skills and design guides (AI authoring 4.0, second only
  to Tauri) [V].

**Weaknesses:**

- no headless pixels on Windows;
- cached views drop accessibility nodes;
- re-entrancy panics and two open Windows crash paths;
- silently stale views;
- the `with_runs` panic;
- link and SVG hazards;
- gaps in rich text;
- weekly churn [V].

**Dealbreakers:** none.

**Notable apps:**

- Zed (96.4k stars) [V];
- the Discord rewrite, not shipped [S];
- theGrid, a Matrix client [V];
- Longbridge Pro [V];
- awesome-gpui entries [S].

**Migration cost:** none; this is the incumbent.

**Corrections:**

- On Linux, `open_url` runs xdg-open or the portal, again with no
  allowlist; gpui-base `TextView` falls back to it.
- The SVG read is also reachable through paste.
- The code-search totals are estimates [V].

### 2. Rune (anomalyco/rune with rune-kit): 61.1

**Snapshot.**

- No crates.io release and no tags. Read at git `dev` 31ee2a1
  (2026-12-05).
- Licence MIT. Pins toolchain 1.99.1.
- Backed by Anomaly. Pull requests are not accepted. First commit
  2026-10-22 [V].

**By criterion:**

- **Agent drivability (3.67).** Headless `--snap` (screenshots),
  `--tree` (element and AccessKit dumps) and `--script` (JSON input) on
  a virtual clock; it still needs a wgpu adapter [V]. In process,
  `headless_runtime` has drained `AppHandle::update` only since
  2026-12-05 [V]. There is no remote protocol [V]. `.key` and link ids
  become `author_id` on all three OSes [V source; I untested].
- **Keyboard, actions, focus (1.67).** No registry, contexts, sequences,
  keymap loader or palette [V]. It does have focus groups, directional
  focus and modal scopes [V].
- **Security and privacy (3.5).** No webview, JS engine or HTTP client
  in the lockfile [V]. Behaviours to turn off or contain: the default
  Open Link menu, HTML written to the clipboard, media URLs handed to OS
  stacks, and about 80 `RUNE_*` environment variables read in release
  builds. Nine vendored crates are patched [V].
- **Rich text and IME (3.83).** Built-in spans, baseline offset, links
  as Tab stops, pills, inline images and grid tables [V]. Selection
  crosses blocks, including rows that are not mounted [V]. No spoiler,
  and maths only inside Markdown source [V]. Windows IME uses IMM32 [V].
- **Maturity and supply chain (1).** Git-only, with a mandatory
  nine-crate patch block. Six weeks old, with 100 to 200 commits a day.
  Tests run on a schedule and do not gate merges [V].
- **Correctness guarantees (2.5).** State is borrow-checked `&mut S`.
  Handlers are type-erased, so a wrong state type compiles and then
  panics or is silently dropped [V]. About 2,600 unsafe blocks; no
  fuzzing or Miri [V].
- **AI design authoring (2.67).** The best agent feedback loop in the
  survey (snapshots, trees, playground, hot reload). Models barely know
  it; public code is about 2% of GPUI's [V/I].
- **UI shape fit (3.5).** `SplitPane` leaves the split tree and its
  ratios to the app; `tab_strip`; no dock framework [V].
- **Virtualized lists (4.33).** `virtual_rows` with measured heights and
  prepend anchoring, `stick_bottom`, `on_visible_rows`, and
  `virtual_document_copy` [V].
- **Screen-reader accessibility (3).** Patched AccessKit adapters and an
  announcer. Rows that are not mounted are absent from the tree, and the
  WCAG audit (#111) is open [V].
- **State model and async (4.5).** `view(&S)`; `AppHandle` is Send; no
  tokio of its own [V].
- **Performance at scale (2.83).** Every commit re-runs the whole view
  unless memoized; all on one thread [V].
- **Theming (4.33).** System dark mode and JSON themes [V].

**Strengths:**

- the best agent loop in the survey;
- cross-OS automation IDs;
- no webview or egress;
- rich-text primitives;
- layout owned by the app;
- a chat-shaped list [V].

**Weaknesses:**

- git-only with a patch block;
- no action layer;
- type-erased handlers;
- large unsafe count and non-gating tests;
- no live endpoint [V].

**Dealbreakers:** none.

**Notable apps:** opencode-rune; Freenet River desktop 0.1.5 (a group
chat client); bjarneo/editor; Moonframe [V].

**Migration cost:** a full UI rewrite, plus 1.5k to 3k lines for an
action layer, plus a git-dependency D-record and the patch block.
Several weeks [I].

**Corrections:**

- Link ids, which Rune's docs set to URLs, also become automation IDs,
  so both keys and link ids must be opaque.
- `Tx::live_only` and `update_if(false)` can leave the UI stale.
- CI failures were mostly runner shutdowns and single failing tests, not
  a broken suite.
- A revealed `secure` text still cannot be copied, so it is a poor
  spoiler [V].

### 3. zgx: 58.9

**Snapshot.**

- zgx 0.2.0 (2026-11-26), read at main 72f9bd2.
- Licence MIT. rust-version 1.95.
- One human maintainer plus a bot. The repository is ten weeks old [V].

**By criterion:**

- **Agent drivability (2.67).** A headless `Ui` and driver with a
  virtual clock [V]. Offscreen readback is exercised in Windows CI [V].
  Live screenshots on macOS only [V]. Remote automation and MCP drive
  only views written in Luau [V]. `View::id` never becomes the
  AutomationId [V].
- **Keyboard, actions, focus (3.5).** A GPUI-like engine with
  predicates, sequences of up to four strokes and physical keys. No
  public action names, keymap-file parser or binding enumeration [V].
- **Security and privacy (4).** No HTML engine, script engine or HTTP in
  the default build. Rust decoders. The only compiled C on Windows is a
  small shim from stacker and psm [V]. `open_url` accepts any scheme
  [V].
- **Rich text and IME (3.67).** Styled spans, chips and links; selection
  crosses blocks and virtual rows [V]. No sup/sub, inline raster images,
  maths or spoiler [V]. Uses TSF on Windows; IME panics are fixed only
  in the open PR #2563 [V].
- **Maturity and supply chain (1.33).** 13 versions in 32 days. Seven
  patches live in the repository only. 0.3.0 is declared breaking.
  main's latest CI run was cancelled and the one before (2026-11-27)
  failed [V].
- **Correctness guarantees (2).** Signals are Rc/RefCell: reads can go
  stale silently and re-entrant access panics. Four production panics
  are open [V]. 806 unsafe blocks in zgx-desktop [V].
- **AI design authoring (1.67).** Expressive builders, but five
  independent repositories in total [S gh code search 2026-12-05].
- **UI shape fit (3).** Split, and rich tabs with tear-off. No dock.
  Split and tab widgets write their own state [V].
- **Virtualized lists (3.83).** Measured keyed lists, `anchor_end` and
  an `on_start` hook [V].
- **Screen-reader accessibility (2.5).** Reader fixes exist only in
  vendored patches; NVDA unchecked [V].
- **State model and async (3.67).** Fine-grained signals; cross-thread
  wakers without tokio [V].
- **Performance at scale (3.5).** Damage-only repaint. The only
  benchmark is the vendor's own [V].
- **Theming (4.83).** JSON and VS Code themes; follows system settings
  [V].

**Strengths:** little native code and no egress; rich text with
selection; a chat-shaped list; a GPUI-like keymap engine; theming [V].

**Weaknesses:** youth and a bus factor of one; panics; no named actions;
gaps in rich text; patches; almost no public code [V].

**Dealbreakers:** the live OS tree has no stable automation IDs. The fix
is a small patch, but it would be a fork [V; I size].

**Notable apps:** Zeron's desktop app (first-party, Luau UI) [V].

**Migration cost:** a view-layer rewrite, plus named actions, a keymap
parser, screenshots, kyubi-ctl and the ID patch, with seven git
D-records. Several person-weeks [I].

**Corrections:**

- stacker and psm do compile C on Windows.
- The 0.3.0 break targets zgx-script [V].

### 4. Slint: 58.3

**Snapshot.**

- 1.19.1 (2026-11-24).
- Licence: GPL-3.0-only, or the royalty-free or commercial options.
- MSRV 1.95. Backed by SixtyFPS GmbH [V].

**By criterion:**

- **Agent drivability (3.5).** An optional MCP server with 18 tools on
  loopback and no token. Event recording, but no replay or idle
  detection [V]. The testing backend has a mock clock, but needs an `=`
  pin and debug-info builds [V]. `accessible-id` maps to native IDs [V].
- **Keyboard, actions, focus (1.5).** Single-shortcut `KeyBinding`.
  Ambiguous bindings are "undefined". No registry or contexts [V].
- **Security and privacy (3.83).** No script engine or HTTP. Untrusted
  text can only reach the renderer as markdown, and the parser rejects
  HTML [V]. The usvg file read applies [V].
- **Rich text and IME (1.33).** `StyledText` has seven inline styles. No
  blocks, pills, images or sup/sub. Selection is limited to one element
  [V]. IMM32 on Windows, with bug #10861 [V].
- **Maturity and supply chain (4.33).** Stable 1.x with regular cadence
  [V]. GPL-3.0-only makes the binary GPLv3-only [I].
- **Correctness guarantees (3.5).** Bindings are checked for purity;
  setting a property always propagates [V]. A Model that forgets to
  notify goes stale silently; past RefCell panics are now fixed [V].
- **AI design authoring (3.5).** A DSL, plus first-party AI plugins, a
  preview MCP and hot reload [V].
- **UI shape fit (2).** No splitter or dock widget, and no recursive
  components. meatshell shows the flat layout pattern [V].
- **Virtualized lists (1.83).** No bottom-anchored mode; PR #15072 is
  open [V].
- **Screen-reader accessibility (2.67).** AccessKit on by default, but
  no menu or table roles [V].
- **State model and async (3.83).** Model traits;
  `invoke_from_event_loop`; no tokio in the graph [V].
- **Performance at scale (2.5).** 172 ms per label change at 3,000 rows
  [S].
- **Theming (3.5).** Follows the system palette [V].

**Strengths:** agent tooling; no egress; compile-time checks; maturity
[V].

**Weaknesses:** rich text, the keyboard layer, tiling and lists [V].

**Dealbreakers:** conditional on rich text. The released API cannot draw
RichText faithfully; doing so would need patches to i-slint-core [V/I].

**Notable apps:** meatshell (patched); u2dm-client and echelon (Matrix
clients); Krokiet [V].

**Migration cost:** months of work, about 20k lines [I].

**Corrections:**

- The MCP server has 18 tools.
- The headless MCP backend is already in 1.19.1.
- The `in`-property guarantee holds only at the root boundary.
- The text-height fix shipped in 1.19.1 [V].

### 5. egui / eframe: 57.4

**Snapshot.**

- 0.38.0 (2026-12-01). Licence MIT OR Apache-2.0. MSRV 1.95.
- Funded by Rerun. Breaking releases every 6 to 13 weeks [V].

**By criterion:**

- **Agent drivability (3.33).** kittest: a virtual clock, AccessKit
  queries and CPU snapshots; WARP crashes under concurrency (#8918) [V].
  egui_inspection serves over TCP with no authentication [V]. No
  `author_id`, Ids that shift between frames, and no tree for minimized
  windows (#8671) [V].
- **Keyboard, actions, focus (1).** One key per poll; no focus scopes
  [V].
- **Security and privacy (4.33).** No HTML or script engine. The `links`
  feature opens any scheme, so drop it [V].
- **Rich text and IME (1.67).** No real bold. Galleys hold no links or
  images. Selection is plain text bounded by the viewport [V].
- **Maturity and supply chain (4).** crates.io only, funded, 1,512
  reverse dependencies [V].
- **Correctness guarantees (3.33).** State is plain `&mut`. A missed
  repaint goes stale. Core crates have no unsafe. CI tests on macOS only
  [V].
- **AI design authoring (3).** The largest corpus, but APIs churn and go
  stale [V].
- **UI shape fit (3.17).** Child `Ui`s can render the core tree directly
  with nothing to reconcile [V/I].
- **Virtualized lists (1.5).** Built in: fixed-height `show_rows`,
  `show_viewport` and `stick_to_bottom`; variable heights only through
  egui_virtual_list 0.13.0, which requires egui ^0.37 [V].
- **Screen-reader accessibility (2.17).** Full tree rebuilt every pass;
  no live regions (#2647) [V].
- **State model and async (4).** `request_repaint` from any thread [V].
- **Performance at scale (2.5).** Reruns everything every pass [V]; 32
  ms per edit at 3,000 rows [S].
- **Theming (3).** No system theme on Linux [V].

**Strengths:** fits a plain-data core; a strong in-process harness;
small attack surface; maturity [V].

**Weaknesses:** no keyboard layer; selection; rich text; the OS tree for
automation; churn [V].

**Dealbreakers:** conditional. AccessKit is absent for minimized windows
and child viewports [V].

**Notable apps:** Rerun Viewer; Ruffle; small terminals; gnobbi [V/S].

**Migration cost:** rewrite 70 to 90% of kyubi-ui. Several person-months
[I].

**Corrections:**

- `serve(ctx, addr)` takes an explicit address.
- PR #8119 was closed.
- PRIMARY selection writes happen on Linux only.
- APIs were removed in 0.35.0.
- astrum uses ratatui, not egui [V].

### 6. Teksilo: 56.2

**Snapshot.**

- 0.31.0 (2026-12-04), published from a commit that is not public.
- Licence MPL-2.0 (no Exhibit B). One author. 22 breaking minor releases
  since 2026-09 [V].

**By criterion:**

- **Agent drivability (3.5).** A public headless `WidgetTree` with an
  AccessKit snapshot; 36 MCP tools in debug builds only, with no
  dispatch by name and no stable ids [V].
- **Keyboard, actions, focus (2.5).** A named Intent pipeline with a
  palette. No sequences or contexts [V].
- **Security and privacy (3.17).** No C, script engine or network [V].
  Unsound im and sized-chunks with no fix [V]. With
  `TEKSILO_TEXT_INPUT_TRACE` set, prints typed IME text to stderr, even
  in release builds [V].
- **Rich text and IME (3.17).** A document model with selection across
  blocks inside one document. No pills, rules, details or maths. Own TSF
  implementation [V].
- **Maturity and supply chain (1.5).** Bus factor 1; extreme churn [V].
- **Correctness guarantees (2.5).** RefCell panics; feedback loops
  overflow the stack in release builds; proptest and loom in CI [V].
- **AI design authoring (2).** No public code outside the author's own
  [V].
- **UI shape fit (2.5).** No tiling root; the docking layout owns its
  state [V].
- **Virtualized lists (3).** Keeps position on insert. No tail-follow
  [V].
- **Screen-reader accessibility (3).** Orca only: 262 of 494 findings
  open or partly fixed; nothing measured on NVDA, Narrator or VoiceOver
  [V].
- **State model and async (3.33).** Signals and `AppEventPoster` [V].
- **Performance at scale (3.17).** Dirty flags [V docs].
- **Theming (4.5).** Native and system themes [V].

**Strengths:** headless harness; no C or egress; intents; list anchoring
[V].

**Weaknesses:** bus factor; no multi-stroke keys; unsound dependencies;
debug-only automation [V].

**Dealbreakers:** none.

**Notable apps:** Skribisto 3.6.1 (moved from Qt6); Qleany [V].

**Migration cost:** a rewrite. One to three months [I].

**Corrections:**

- NodeRefs are arena keys.
- settle uses wall-clock time.
- The list start number can be set through a fragment [V].

### 7. Tauri 2: 54.8

**Snapshot.**

- tauri 2.13.0 (2026-11-28) with wry 0.58.2. Licence Apache-2.0 OR MIT.
  MSRV 1.92.
- v3 is in alpha [V].

**By criterion:**

- **Agent drivability (2.33).** No headless render [V]. In-process CDP
  on Windows only [V]. HTML ids become AutomationIds on Windows only
  [V/I].
- **Keyboard, actions, focus (1.17).** None; browser accelerator keys
  can be turned off on Windows only [V].
- **Security and privacy (1).** Untrusted DOM is driven by JS with IPC
  reach; no CSP by default; CVE-2026-42184 [V]. Unsandboxed WebKitGTK
  [V]. WebView2 telemetry and argument injection [V].
- **Rich text and IME (4).** The DOM covers all of RichText and MathML
  [I/V]. IME bugs are open on three OSes [V].
- **Maturity and supply chain (4).** Mature; audited [V].
- **Correctness guarantees (1.33).** Stringly typed IPC; the logic lives
  in JS [V/I].
- **AI design authoring (4.33).** HTML and CSS [I].
- **UI shape fit (3.33).** IDE-like apps exist; layouts are held in JS
  [V].
- **Virtualized lists (3).** JavaScript libraries [V].
- **Screen-reader accessibility (3.5).** The engines' own bridges [V].
- **State model and async (3).** IPC boundary; adopts kyubi's tokio
  runtime [V].
- **Performance at scale (3.17).** Cost of IPC traffic [I].
- **Theming (4.17).** CSS [I].

**Strengths:** text; AI authoring; maturity [V/I].

**Weaknesses:** security; correctness; keyboard [V].

**Dealbreakers:** WebView2 egress and argument injection conflict with
D16 and D20 [V/I].

**Notable apps:** Cinny desktop (Matrix); GitButler; Yaak; openidea [V].

**Migration cost:** a full rewrite plus JS and a process boundary [I].

**Corrections:** the MCP bridge rejects requests that carry an Origin
header; the unsandboxed WebKitGTK process is now [V].

### 8. Qt via CXX-Qt: 54.1

**Snapshot.**

- cxx-qt 0.10.0 (2026-08-24) over Qt 6.12.1 (tag 2026-11-16). Licence
  MIT OR Apache for cxx-qt; Qt as above. MSRV 1.85.
- One KDAB maintainer merges every pull request [V].

**By criterion:**

- **Agent drivability (3.17).** Qt Quick Test runs headless [V].
  Animation steps can be fixed, but there is no virtual clock [V].
  Remote driving goes only through debug services [V]. The strongest
  native IDs and UIA patterns in the survey [V].
- **Keyboard, actions, focus (2).** Window and application shortcut
  contexts only; pending-sequence state is private; nothing in cxx-qt
  binds the key APIs [V].
- **Security and privacy (1.5).** A JIT JavaScript engine. "Network
  transparent" QML. AutoText fetches remote `<img>`. System proxies are
  on by default. Qt's CVE stream [V].
- **Rich text and IME (3).** `QTextDocument` via a C++ shim; no details,
  pills, maths or cross-message selection; IMM32 [V/I].
- **Maturity and supply chain (2.67).** One maintainer; soundness
  bugs #1514 and #1515; CI does not test Qt 6.12 [V].
- **Correctness guarantees (1.5).** `rust_mut()` can skip NOTIFY;
  locking was removed ("upholding Rusts Safety guarantees"); a panic
  aborts; 904 unsafe [V].
- **AI design authoring (3.17).** QML is everywhere; cxx-qt is thin [V].
- **UI shape fit (2.67).** SplitView; tiling apps exist only in Widgets
  [V/I].
- **Virtualized lists (3).** `BottomToTop` ListView; NeoChat and Nheko
  use it, with workarounds [V].
- **Screen-reader accessibility (3.83).** Native bridges with
  `announce()` [V].
- **State model and async (3).** `CxxQtThread` [V].
- **Performance at scale (3.83).** A retained scene graph with sparse
  binding updates [I].
- **Theming (4).** Nine styles; system scheme [V].

**Strengths:** the best OS tree; test harness; proven chat timelines in
C++ [V].

**Weaknesses:** unsafe by convention; three languages; dangerous
defaults [V].

**Dealbreakers:** none. The binary becomes v3-only.

**Notable apps:** NeoChat; Nheko; Telegram Desktop; Qt Creator [V].

**Migration cost:** 3 to 5 engineer-months, plus permanent
three-language upkeep [I].

**Corrections:**

- `QSG_FIXED_ANIMATION_STEP` works in both render loops.
- The aliasing hazard is narrower than claimed and stays [I].
- The agent-skills licence is Commercial OR BSD-3-Clause [V].

### 9. Makepad: 52.4

**Snapshot.**

- 2.0 on git main 15cf31c (2026-12-02). crates.io has only the obsolete
  1.0.0.
- Licence MIT OR Apache-2.0. Arrives in agent-written code drops [V].

**By criterion:**

- **Agent drivability (3.5).** A built-in remote endpoint: tree, act,
  settled, virtual clock, grab, record and replay, and MCP [V]. No
  headless raster; Windows proofs unpublished [V].
- **Keyboard, actions, focus (2.5).** A Hotkeys registry with a palette;
  single chords only [V].
- **Security and privacy (2.17).** The remote endpoint cannot be
  compiled out; ungated `--hot`; the Splash VM has every grant [V].
- **Rich text and IME (3.33).** TextFlow covers RichText's blocks and
  inlines, including tables, pills, images from bytes and maths, except
  spoilers and details/summary; selection and copy cross spans, cells
  and PortalList rows (source only); IMM32 on Windows [V].
- **Maturity and supply chain (1).** Git-only monorepo with a lineage
  that strands downstream pins [V].
- **Correctness guarantees (1.5).** RefCell widgets; ids fail as silent
  no-ops; untyped actions [V].
- **AI design authoring (2.17).** Bespoke DSL with strong agent docs
  [V].
- **UI shape fit (3.5).** Dock layout is plain data [V].
- **Virtualized lists (3.83).** PortalList: tail follow, `splice_items`
  [V].
- **Screen-reader accessibility (2.5).** Its own accessibility stack,
  five weeks old [V].
- **State model and async (2.5).** `post_action` silently drops actions
  in some cases [V].
- **Performance at scale (3).** Partial repaint only on Vulkan and GLES
  [V].
- **Theming (2.5).** No system theme on Windows [V].

**Strengths:** the automation endpoint; TextFlow; Dock; PortalList [V].

**Weaknesses:** git-only; the remote endpoint; RefCell model [V].

**Dealbreakers:** no crates.io release with the needed features, and the
remote, hot-reload and Studio paths must be patched out (D16 and D20)
[V].

**Notable apps:** Robrix (Matrix client, on a fork); Moly; first-party
apps [V].

**Migration cost:** on the order of the original kyubi-ui effort [I].

**Corrections:**

- Typed borrows panic on re-entrancy.
- The 17,242 unsafe-line total was not reproduced.
- The main VM has every grant.
- The corpus spans 85 repositories.
- kyubi-ctl already has `replay` [V].

### 10. Iced: 51.4

**Snapshot.**

- 0.14.0 (2025-12-07, MIT). Master has 790 more commits and three git
  dependencies.
- Bus factor about 1 [V].

**By criterion:**

- **Agent drivability (2.33).** Simulator and Emulator render headless
  in CI [V]. `.ice` scripts take keys without modifiers [V]. No OS tree
  upstream [V].
- **Keyboard, actions, focus (0.83).** Nothing; buttons cannot take
  focus (#489) [V].
- **Security and privacy (4).** No HTTP or TLS crate on any target, and
  no compiled C on Windows or macOS; Linux uses cc and pkg-config for
  wayland/x11 (cargo tree at master 0abe808). `debug` and `hot` must
  stay off. usvg read [V].
- **Rich text and IME (1.67).** Spans only; selection only on master
  [V].
- **Maturity and supply chain (2.5).** No release in 12 months [V].
- **Correctness guarantees (4).** A single MVU update path; little
  unsafe [V].
- **AI design authoring (2.67).** About 68k files, with churn [V].
- **UI shape fit (3.5).** `pane_grid`; Halloy and COSMIC show tiling
  apps [V].
- **Virtualized lists (1.5).** No list widget [V].
- **Screen-reader accessibility (0.33).** Available only in forks [V].
- **State model and async (4.5).** Task and Subscription [V].
- **Performance at scale (3).** `lazy` [V]; 7.3 ms per label at 3,000
  rows [S].
- **Theming (3.5).** System theme [V].

**Strengths:** fits D15 and D18; security; headless tests [V].

**Weaknesses:** keyboard; lists; accessibility; releases [V].

**Dealbreakers:**

- Conditional: there is no OS tree, so no xa11y channel [V].
- Selection exists only on master [V].

**Notable apps:** Halloy; COSMIC; Kraken Desktop [S]; Sniffnet [V].

**Migration cost:** several months [I].

**Corrections:** only referenced SVG files are drawn; `Opaque` keeps its
`From` conversion [V].

### 11. zgui: 51.1

**Snapshot.**

- 0.1.0 (2026-10-15); main b985e19 (2026-11-29) is 470 commits ahead.
- Licence Apache-2.0 plus MPL. Python is needed at build time. About one
  maintainer [V].

**By criterion:**

- **Agent drivability (2.67).** A deterministic `Harness`; no remote
  endpoint; no `author_id` [V].
- **Keyboard, actions, focus (1.5).** Single chords [V].
- **Security and privacy (4.17).** No egress or script engine; a `src`
  string falls through to a file read [V].
- **Rich text and IME (2).** Static text cannot be selected [V].
- **Maturity and supply chain (1.33).** One stale crates.io release
  (0.1.0, 2026-10-15) 470 commits behind main, so a git dependency is
  needed; CI runs on Linux only, with a cross-target cargo check for
  Windows and macOS [V].
- **Correctness guarantees (2.83).** Signal panics in release, but Miri,
  TSan and loom in CI [V].
- **AI design authoring (2.5).** Real CSS and llms.txt [V].
- **UI shape fit (3).** zdt keeps layout as plain data [V].
- **Virtualized lists (1.17).** Fixed height only [V].
- **Screen-reader accessibility (2.5).** AccessKit, Linux-tested only
  [V].
- **State model and async (3.5).** Run-once components [V].
- **Performance at scale (3.67).** Incremental; 0.69 ms per label
  against GPUI's 8.4 ms [S].
- **Theming (4.33).** CSS [V].

**Strengths:** security; disciplined unsafe; sparse updates [V/S].

**Weaknesses:** no IDs; lists; selection; never run on Windows [V].

**Dealbreakers:** none absolute; the ID patch is untested [I].

**Notable apps:** zdt; GanDesktop/gds (migrated from GPUI, on a fork)
[V].

**Migration cost:** a rewrite plus 4k to 8k lines [I].

**Corrections:** Up/Down and multi-click selection do exist; the
code-search corpus is inflated [V].

### 12. gtk4-rs + libadwaita + Relm4: 47.6

**Snapshot.**

- gtk4 0.11.5 (2026-09-20), libadwaita 0.9.2 (2026-07-07), relm4 0.11.0
  (2026-04-08) over GTK 4.24.2 (2026-11-22).
- Licences: MIT and Apache bindings over LGPL C [V].

**By criterion:**

- **Agent drivability (1.33).** No AccessKit in stock Windows or macOS
  builds and no exported id; no synthetic input; display needed [V].
- **Keyboard, actions, focus (2).** GActions; no sequences; GTK moves
  focus on its own [V].
- **Security and privacy (2.33).** Unsafe texture decoding; content
  leaks into logs; Inspector on by default [V].
- **Rich text and IME (3).** Every primitive is bound; one TextView per
  message [V].
- **Maturity and supply chain (3.17).** A C runtime to bundle; Relm4 bus
  factor about 1 [V].
- **Correctness guarantees (2.17).** RefCell aborts in trampolines; ASan
  in GTK's CI [V].
- **AI design authoring (2.17).** A CSS dialect [V].
- **UI shape fit (2.5).** Binary Paned [V].
- **Virtualized lists (2.17).** No bottom anchoring [V].
- **Screen-reader accessibility (2).** Linux only [V].
- **State model and async (3.17).** Fractal shows the pattern with
  matrix-sdk 0.20 [V].
- **Performance at scale (3.67).** Render-node caching [V per pass 1,
  not rechecked].
- **Theming (3.5).** libadwaita [V].

**Strengths:** no script engine; rich-text primitives; Fractal as prior
art [V].

**Weaknesses:** automation; C runtime; keyboard [V].

**Dealbreakers:** the xa11y channel does not work on Windows or macOS
with any stock GTK [V].

**Notable apps:** Fractal; GNOME Builder; Czkawka; Space Acres [V].

**Migration cost:** a 20k to 25k-line rewrite plus a patched GTK [I].

**Corrections:** a painted, shown window is needed; the test suite runs
under ASan and UBSan in CI [V].

### 13. zng: 47.2

**Snapshot.** 0.26.1 (2026-12-01). Licence Apache OR MIT, with an MPL
renderer. One maintainer; 0 reverse dependencies [V].

**By criterion:**

- **Agent drivability (2.17).** Headless PNG on three OSes; a manual
  clock; no automation ID [V].
- **Keyboard, actions, focus (3).** Commands; chords of two strokes at
  most; strong focus scopes [V].
- **Security and privacy (3).** Bundles FreeType 2.13.2 on Linux and
  Android (CVE-2026-23865 [S]), Little CMS 2.20 with any image feature,
  and swgl C++ [V].
- **Rich text and IME (2).** Read-only rich text; plain copy [V].
- **Maturity and supply chain (2).** Bus factor one [V].
- **Correctness guarantees (2.5).** Locks rather than RefCell; possible
  silent staleness [V/I].
- **AI design authoring (1.5).** No public code [V].
- **UI shape fit (2.5).** Building blocks only [V].
- **Virtualized lists (1).** None [V].
- **Screen-reader accessibility (2.33).** Editable text is opaque [V].
- **State model and async (3.17).** Vars [V].
- **Performance at scale (3.33).** Display-list reuse [V per pass 1].
- **Theming (3.17).** GNOME-only system theme on Linux [V].

**Strengths:** security; focus model; headless capture [V].

**Weaknesses:** IDs; lists; bus factor [V].

**Dealbreakers:** no stable accessibility IDs on any platform [V].

**Notable apps:** none [V].

**Migration cost:** 3 to 6 person-months [I].

**Corrections:**

- Unsafe recounted at 274 lines.
- The audit waives one advisory.
- 24 examples.
- sup/sub is solved by size and translation [V].

### 14. Xilem / Masonry: 46.0

**Snapshot.** 0.5.0 (2026-12-03). Licence Apache-2.0. MSRV 1.100.
Pre-alpha [V].

**By criterion:**

- **Agent drivability (2.5).** Masonry `TestHarness` with CPU snapshots
  and a virtual clock; no live channel or IDs [V].
- **Keyboard, actions, focus (1).** Nothing; hard-coded keys [V].
- **Security and privacy (3.83).** No C on Windows; no egress [V].
- **Rich text and IME (1.5).** Single-style text [V].
- **Maturity and supply chain (2.17).** Churn [V].
- **Correctness guarantees (3.5).** Plain `&mut`; no toolkit unsafe in a
  default Windows build (2 opt-in tree_arena blocks, 1 macOS-only) [V].
- **AI design authoring (1.5).** Thin corpus [V].
- **UI shape fit (1.5).** Widgets that own private state [V].
- **Virtualized lists (2).** VirtualScroll is described as "minimum
  viable" [V].
- **Screen-reader accessibility (2).** No labels [V].
- **State model and async (3.83).** Built-in tokio [V].
- **Performance at scale (2.67).** No damage tracking [V].
- **Theming (1.67).** Dark only [V].

**Strengths:** safety; footprint [V].

**Weaknesses:** nearly everything kyubi-specific is missing [V].

**Dealbreakers:** none strict [I].

**Notable apps:** placehero; Runebender [V].

**Migration cost:** several person-months [I].

**Corrections:** the Ctrl+V interception can be bypassed; the reason for
the Windows snapshot skip is stale [V].

### 15. Freya: 45.9

**Snapshot.** 0.5.4 (2026-11-22). Licence MIT; Skia fork BSD-3. One
maintainer [V].

**By criterion:**

- **Agent drivability (2.67).** GPU-free PNG plus tree; no virtual clock
  [V].
- **Keyboard, actions, focus (1.17).** Nothing [V].
- **Security and privacy (2.5).** Forked Skia m153 against upstream
  m158.4; 2026 Skia CVEs [V].
- **Rich text and IME (1.67).** One-paragraph selection [V].
- **Maturity and supply chain (2).** Bus factor 1 [V].
- **Correctness guarantees (2.17).** Unsafe code judged unsound [V/I].
- **AI design authoring (2.83).** Builder styling [V].
- **UI shape fit (3).** Docking over an app-owned model [V].
- **Virtualized lists (1.33).** No measurement or anchoring [V].
- **Screen-reader accessibility (2.17).** Input text exposed only as a
  label [V].
- **State model and async (3.5).** Writes always notify [V].
- **Performance at scale (2.67).** Repaints the whole window [V].
- **Theming (4).** System theme via mundy [V].

**Strengths:** test runner; notifying state [V].

**Weaknesses:** Skia supply chain; lists; keyboard [V].

**Dealbreakers:** none beyond what app code can build; the composer
comes closest [I].

**Notable apps:** OneLauncher; Valin [V].

**Migration cost:** several person-months [I].

**Corrections:** GPUI also renders to images; devtools streams the
composer draft; the CVE records are confirmed [V].

### 16. Dioxus: 45.6

**Snapshot.** 0.7.10 stable (2026-07-30) and 0.8.0-alpha.4 (2026-11-27);
Blitz 0.3.0-beta.6 (2026-11-27). Licence MIT OR Apache plus MPL. Joined
Cognition [V].

**By criterion:**

- **Agent drivability (1.83).** Native has no `author_id`, actions or
  Linux adapter [V].
- **Keyboard, actions, focus (1).** Nothing [V].
- **Security and privacy (3).** Webview hazards; the Native `net`
  feature reads environment proxies [V].
- **Rich text and IME (3).** Native draws most of RichText [V].
- **Maturity and supply chain (2.17).** Beta; pinned pre-releases [V].
- **Correctness guarantees (2.33).** Borrow panics [V].
- **AI design authoring (3.17).** rsx! and CSS [V].
- **UI shape fit (2.33).** No widgets for it [V].
- **Virtualized lists (1.17).** None working [V].
- **Screen-reader accessibility (1.67).** Weak [V].
- **State model and async (3.5).** Signals [V].
- **Performance at scale (2.33).** Full repaint [V/I].
- **Theming (3.83).** CSS [V/I].

**Strengths:** mindshare; Rust rendering stack [V].

**Weaknesses:** automation; lists; keyboard [V].

**Dealbreakers:** webview egress; on Native, an OS tree unusable for
automation [V].

**Notable apps:** Ebou [S]; no shipped dioxus-native app [V/I].

**Migration cost:** 3 to 6 person-months [I].

**Corrections:** an unkeyed `__events` endpoint; links reach the OS
opener; WebView2 arguments drop SmartScreen and the proxy setting [V].

### 17. Floem: 35.4

**Snapshot.** 0.2.0 (2024-11-14, MIT); main 1351ffb (last merge
2026-09-24) needs three git forks [V].

**By criterion:**

- **Agent drivability (1.17).** No tree at all [V].
- **Keyboard, actions, focus (1.5).** Tab and directional focus only
  [V].
- **Security and privacy (3.83).** No egress [V].
- **Rich text and IME (1).** Thin [V].
- **Maturity and supply chain (0.83).** Stalled [V].
- **Correctness guarantees (2.17).** Borrow panics [V].
- **AI design authoring (1.5).** Small corpus [V].
- **UI shape fit (2.5).** Lapce builds tiling in app code [V].
- **Virtualized lists (1).** Broken for variable heights [V].
- **Screen-reader accessibility (0).** None [V].
- **State model and async (3.5).** Signals [V].
- **Performance at scale (2.17).** Repaints the whole tree [V].
- **Theming (3.33).** OS theme [V].

**Strengths:** nothing in the toolkit can execute content; no network
code; 36 unsafe lines and no bundled C or C++; signals with cross-thread
bridges; `HeadlessHarness` [V].

**Weaknesses:** no accessibility tree; no agent tooling; no action or
keymap layer; thin rich text; a broken variable-height list; whole-tree
repaint; a stalled, git-only supply chain [V].

**Dealbreakers:** no OS accessibility tree; a stalled, git-only supply
chain [V].

**Notable apps:** Lapce (on a diverged branch) [V].

**Migration cost:** 20k to 30k lines [I].

**Corrections:** the 512 MiB image limit is confirmed; vger draws only
two-stop gradients [V].

### 18. KAS: 32.3

**Snapshot.** 0.17.0 (2026-01-27). Licence Apache-2.0. Every release
exact-pins a winit pre-release (master: =0.31.0-beta.4). One maintainer
[V].

**By criterion:**

- **Agent drivability (0.67).** AccessKit is `todo!()`; no harness [V].
- **Keyboard, actions, focus (1.33).** A closed Command enum [V].
- **Security and privacy (3.83).** No C or egress [V].
- **Rich text and IME (1).** Thin [V].
- **Maturity and supply chain (1.5).** No release in 10 months [V].
- **Correctness guarantees (2.5).** Type-erased messages [V].
- **AI design authoring (1).** About 84 public files [V].
- **UI shape fit (1.5).** Splitter state is private [V].
- **Virtualized lists (1).** Uniform size only [V].
- **Screen-reader accessibility (0.17).** `todo!()` [V].
- **State model and async (2.67).** Blocking proxy [V].
- **Performance at scale (2.33).** No benchmarks [V].
- **Theming (2).** No system detection [V].

**Strengths:** no network or script crate and no compiled C; a
borrow-checked widget tree; strong built-in keyboard navigation; a role
tree [V].

**Weaknesses:** no automation tooling; type-erased messages; rich text
drops colours on selection; private `Splitter` state; thin tests; bus
factor 1 [V].

**Dealbreakers:** no OS tree or automation; no variable-height list; no
action system [V].

**Notable apps:** none [V].

**Migration cost:** a near-total rewrite [I].

**Corrections:** the tab commands are bound but unconsumed [V].

### 19. Vizia: 31.5

**Snapshot.** 0.4.0 (2026-04-23). Licence MIT. Prebuilt Skia. One
maintainer [V].

**By criterion:**

- **Agent drivability (1).** No tooling; empty AutomationId; no Invoke
  [V].
- **Keyboard, actions, focus (1).** Single chords; F5 hard-coded [V].
- **Security and privacy (2.17).** Markdown panics; 117 Skia CVEs in
  2026 [V/I].
- **Rich text and IME (1.17).** UTF-8/UTF-16 offset mismatch [V].
- **Maturity and supply chain (1.5).** Yearly releases [V].
- **Correctness guarantees (1.5).** `dyn Any` messages [V].
- **AI design authoring (1.67).** CSS with gaps [V].
- **UI shape fit (2).** Controlled widgets [V].
- **Virtualized lists (1).** Fixed height [V].
- **Screen-reader accessibility (1.17).** First window only [V].
- **State model and async (3).** Proxy [V].
- **Performance at scale (2.17).** 46 ms per edit [S].
- **Theming (4).** CSS themes [V].

**Strengths:** no webview or HTTP by default; real CSS themes;
controlled `Resizable` and `TabView`; `ContextProxy` wake-up [V].

**Weaknesses:** no agent tooling; an empty AutomationId and no Invoke; a
single-chord keymap; fixed-height lists; prebuilt Skia m145 against 2026
Skia CVEs; one maintainer; OpenGL only [V].

**Dealbreakers:** no multi-stroke key system or action registry; no
variable list; AccessKit defects [V].

**Notable apps:** nih-plug plugins; audia [V].

**Migration cost:** several person-months [I].

**Corrections:** Toggle routes to Click; Linux uses the system FreeType;
Skia takes UTF-16 indices [V].

## Secondary toolkits and excluded candidates

### Secondary toolkits (brief notes)

These are carried over from pass 1 and were not re-checked in pass 2.

- **FerroUI** (0.6.0): an Avalonia port with its own UIA, AT-SPI and AX
  adapters. Two months old, with a heavy C++ build [V/I].
- **CPUI** (0.1.3): CPU-only, with AccessKit [V].
- **Cranpose** (0.31.0): a Compose port. Its benchmark dashboard
  includes GPUI but was not read [V].
- **Blinc** (0.6.0): AccessKit only on main [V].
- **Tessera** (4.0.0): forks winit [V].
- **Pax** (0.39.2): Windows and Linux in alpha [V].
- **Azul**: "NOT usable yet" [V].
- **Ribir**: no accessibility [V].
- **libcosmic**: git-only, an iced fork [V].
- **BUI** (0.6.0): Windows-only accessibility [V].
- **Kael** (0.4.1): a quiet GPUI descendant [V].
- **parallax-gpui**: 187 patches, including live regions; does not
  fix #66690 [V].
- **fluent-gpui**: drops macOS [V/I].
- **guic-gpui** (0.7.0): an independent API line [V/I].
- **mhr-gpui** (0.2.1): replays cached-view accessibility nodes, the
  best source for a #66690 fix [V].
- **sonorahq/gpui**: has replay commits [V titles; I].
- **wgpui**: includes CC-BY-SA parts [V].
- **Zed's GPL UI crates**: code to adapt, not dependencies [V/I].
- **warpui**: announcements only [V].
- **modalkit**: a modal key machine; a reference for D25 [V].
- **A custom winit + wgpu stack**: a yardstick for what GPUI provides
  [I].
- **wxDragon**, **fltk-rs**, **rui** [V].
- **xa11y** (0.16.2): kyubi's OS-tree driver, not a toolkit [V].

### Excluded

- GPUI republications and app forks; GPUI platform ports; GPUI component
  libraries. Same engine, no verified advantage.
- Script or JS layers over GPUI.
- Druid and Cushy: stale.
- Stale or dead toolkits, including Conrod, OrbTk, tuix and imgui-rs.
- lemon (yanked); llimphi and frus (no auditable source).
- Game engines and game UI.
- Canvas, embedded and terminal UIs.
- Web-only frameworks, webview wrappers, Sciter, Ultralight and Servo.
- Single-platform toolkits and native-widget abstraction layers.
- GTK 3 wrappers and small Qt wrappers.
- Dear ImGui bindings; foxtk-rs.
- Flutter, JVM, .NET and Electron bridges.
- Iced forks and layers.
- Young early-stage independent toolkits.
- Audio-plugin GUI frameworks.
- Accessibility tools that are not toolkits.

## What would change the ranking

- **zed#66690** (open, 2026-12-05). A fix, or a port of mhr-gpui's or
  sonorahq's replay, would lift GPUI's performance and accessibility
  scores. <https://github.com/zed-industries/zed/issues/66690>
- **GPUI's incremental view tree.** The retained extraction plan (branch
  `gpui-retained-plan`, 2026-12-02) builds on the layout caching already
  in 0.3.15. The earlier draft, #63800, was closed.
  <https://github.com/zed-industries/zed/pull/63800>
- **Next snapshots:** 80d66a3b03, #66285, #67659, #67843; the Windows
  crashes #67152 and #65799 and fix #67341; live regions in #67481.
- **Young toolkits:**
  - Rune: a crates.io release and an action layer.
  - zgx: `author_id`, upstreamed patches, 0.3.0, and #2563 merged.
  - Teksilo: the January 2027 freeze.
  - Makepad: a crates.io 2.0 release with a remote switch.
  - zgui: a release and Windows CI.
- **Others:**
  - Slint #15072.
  - egui #8810 and #8671.
  - Iced 0.15 and #552.
  - cxx-qt key, network and accessibility bindings.
  - A stock GTK with AccessKit.
  - Blitz #1516 and #1498.
  - Xilem #1874.
  - KAS: AccessKit #656 or a stable winit 0.31.
  - Floem #973.
  - Freya #2360.
- **Independent benchmarks:** none was run.

## Verification limits

- No toolkit was built or run.
- No screen reader, CJK IME or xa11y session was used against any
  candidate. The only live OS-tree evidence is kyubi's own Q88 test
  (GPUI on Windows).
- No benchmark was run. The zortax harness is unpublished, its author
  builds zgui, and it ran only on Linux.
- Unsafe counts are rg counts over first-party code.
- Advisory and CVE checks were partial.
- Code-search totals are approximate.
- kyubi-ui's line count varied between about 13,900 and 15,000 because
  the tree changed during the survey.
- Per-toolkit limits:
  - GPUI: RichText end to end in a list, paste of SVG, and
    `render_to_image` on occluded windows.
  - Rune: whether it builds on 1.100, and xa11y against its IDs.
  - zgx: no Windows build.
  - Slint: the MCP server was not run.
  - egui: minimized inspection.
  - Teksilo: the source is non-public, so docs were read at 0.30.3.
  - Tauri and Dioxus: WebView2 traffic beyond HTTP(S).
  - Qt: no install.
  - Makepad: the unsafe total and the quality of its UIA tree.
  - gtk4-rs: minimized render nodes.
- Process:
  - One pass-1 egui search named a chat protocol, against the query
    rule; it did not name kyubi or its owner and was not repeated.
  - Pass 1 ran a cargo command inside Rune's clone, against the survey's
    no-build rule; pass 2 ran none there.

## Sources

Principal URLs, by toolkit.

GPUI:

- <https://crates.io/api/v1/crates/gpui-pre>
- <https://docs.rs/crate/gpui-pre/0.3.14/source/src/elements/list.rs>
- <https://docs.rs/crate/gpui-pre/0.3.14/source/src/window.rs>
- <https://docs.rs/crate/gpui-pre/0.3.14/source/src/app.rs>
- <https://docs.rs/crate/gpui-pre/0.3.14/source/src/svg_renderer.rs>
- <https://docs.rs/crate/gpui-pre-windows/0.3.14/source/src/platform.rs>
- <https://docs.rs/crate/gpui-pre-windows/0.3.14/source/src/clipboard.rs>
- <https://docs.rs/crate/usvg/0.46.0/source/src/parser/image.rs>
- <https://docs.rs/crate/gpui-base/0.11.0/source/src/text_selection.rs>
- <https://docs.rs/crate/gpui-component/0.12.0/source/src/live_region.rs>
- <https://github.com/zed-industries/zed/issues/67152>
- <https://github.com/zed-industries/zed/pull/67341>
- <https://github.com/zed-industries/zed/pull/67659>
- <https://github.com/zed-industries/zed/pull/66285>
- <https://github.com/zed-industries/zed/commit/80d66a3b035207e37ec72aed8c86143bcddfd366>
- <https://github.com/zed-industries/zed/blob/gpui-retained-plan/crates/gpui/docs/retained_extraction_plan.md>
- <https://blog.zortax.de/posts/a-critique-of-gpui>
- <https://www.infoq.com/news/2026/11/discord-rust-rewrite-gpui-zed/>
- <https://github.com/zed-industries/awesome-gpui>
- <https://github.com/theCheeseboard/theGrid>

Rune:

- <https://github.com/anomalyco/rune/blob/31ee2a129bfd5110c0d70294b9dc602f3b506458/README.md>
- <https://github.com/anomalyco/rune/blob/31ee2a129bfd5110c0d70294b9dc602f3b506458/Cargo.toml>
- <https://github.com/anomalyco/rune/blob/31ee2a129bfd5110c0d70294b9dc602f3b506458/crates/rune/src/states.rs>
- <https://github.com/anomalyco/rune/commit/ea0e54c0e870aa3d0997ad399862512bda9ea404>
- <https://github.com/anomalyco/rune/issues/111>
- <https://github.com/anomalyco/opencode-rune>
- <https://github.com/freenet/river/releases/tag/river-desktop-v0.1.5>

zgx:

- <https://crates.io/api/v1/crates/zgx>
- <https://github.com/zeronsh/zgx/blob/72f9bd2da2dafdc87b7e2b8b355f7c15701c04e6/crates/zgx-desktop/src/accessibility.rs>
- <https://github.com/zeronsh/zgx/pull/2563>
- <https://github.com/zeronsh/zgx/pull/2537>
- <https://docs.rs/crate/stacker/0.1.25/source/build.rs>

Slint:

- <https://crates.io/api/v1/crates/slint>
- <https://github.com/slint-ui/slint/blob/5d235f5fbf237c74d18c1c6af4dd1821fe46acd0/internal/backends/testing/mcp_server.rs>
- <https://github.com/slint-ui/slint/blob/5d235f5fbf237c74d18c1c6af4dd1821fe46acd0/internal/common/styled_text.rs>
- <https://github.com/slint-ui/slint/pull/15072>
- <https://github.com/yituorou/meatshell/blob/45584e38ca28053d0cd98abef01bd8cd6bea8b60/Cargo.toml>

egui:

- <https://crates.io/api/v1/crates/eframe>
- <https://github.com/emilk/egui/blob/41b4e10d14ab9f0ca6cf19c0074a9c1f13813f9e/crates/egui_inspection/src/plugin.rs>
- <https://github.com/emilk/egui/issues/8671>
- <https://github.com/emilk/egui/pull/8810>
- <https://github.com/emilk/egui/issues/8918>

Teksilo:

- <https://crates.io/api/v1/crates/teksilo>
- <https://docs.rs/crate/teksilo-core/0.31.0/source/src/widget_tree/test_api.rs>
- <https://rustsec.org/advisories/RUSTSEC-2026-0255>
- <https://github.com/FernTech-EU/teksilo/blob/6351f746c692c8134a7c442b7d27af021c05795f/docs/a11y/reader-findings.md>

Tauri:

- <https://crates.io/api/v1/crates/tauri>
- <https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/data-privacy>
- <https://github.com/advisories/GHSA-7gmj-67g7-phm9>
- <https://webkitgtk.org/security/WSA-2026-0007.html>
- <https://github.com/cinnyapp/cinny-desktop>

Qt via CXX-Qt:

- <https://crates.io/api/v1/crates/cxx-qt>
- <https://github.com/qt/qtdeclarative/blob/v6.12.1/src/quick/items/qquicktext.cpp>
- <https://raw.githubusercontent.com/qt/qtbase/v6.12.1/src/plugins/platforms/windows/uiautomation/qwindowsuiamainprovider.cpp>
- <https://github.com/KDAB/cxx-qt/issues/1514>
- <https://github.com/KDE/neochat/blob/d30584bfdbe6ca5b5187713609f07d8da5f1b587/src/timeline/TimelineView.qml>
- <https://github.com/Nheko-Reborn/nheko/blob/b15dcd137e5384e0aabfd35583b5a6eba5f71ed9/resources/qml/MessageView.qml>
- <https://github.com/telegramdesktop/tdesktop>

Makepad:

- <https://crates.io/api/v1/crates/makepad-widgets>
- <https://github.com/makepad/makepad/blob/15cf31c/platform/src/remote_core.rs>
- <https://github.com/makepad/makepad/blob/15cf31c/widgets/core/src/portal_list.rs>
- <https://github.com/project-robius/robrix>

Iced:

- <https://crates.io/api/v1/crates/iced>
- <https://github.com/iced-rs/iced/issues/552>
- <https://github.com/iced-rs/iced/pull/3497>
- <https://github.com/squidowl/halloy/blob/main/Cargo.toml>

zgui:

- <https://crates.io/api/v1/crates/zgui>
- <https://github.com/zortax/zgui/blob/b985e19296b625f6f9ee1b66d6a5ff09d9de7ff6/crates/zgui-ui/src/virtualize/mod.rs>
- <https://github.com/GanDesktop/gds/blob/HEAD/docs/apps/files/zgui-performance-regressions.md>

gtk4-rs:

- <https://crates.io/api/v1/crates/gtk4>
- <https://github.com/GNOME/gtk/blob/53ba86605225b1c6df611a8ab19106c27c69fd69/gtk/a11y/gtkaccesskitcontext.c>
- <https://github.com/msys2/MINGW-packages/blob/master/mingw-w64-gtk4/PKGBUILD>
- <https://gitlab.gnome.org/World/fractal/-/raw/main/Cargo.toml>

zng:

- <https://crates.io/api/v1/crates/zng>
- <https://github.com/zng-ui/zng/blob/f78641ffcc35dec1e46fd6d0e24f9895bbfb675b/crates/zng-view-api/src/access.rs>
- <https://vulnerability.circl.lu/search?vendor=freetype&product=freetype>

Xilem:

- <https://crates.io/api/v1/crates/xilem>
- <https://github.com/linebender/xilem/blob/07621435189ae95f8cb0513066d745ef700b1774/masonry/src/widgets/virtual_scroll.rs>
- <https://linebender.org/blog/xilem-masonry-050/>

Freya:

- <https://crates.io/api/v1/crates/freya>
- <https://github.com/freya-rs/freya/blob/adc1138/crates/freya-testing/src/lib.rs>
- <https://cveawg.mitre.org/api/cve/CVE-2026-126912>

Dioxus:

- <https://crates.io/api/v1/crates/dioxus>
- <https://github.com/DioxusLabs/blitz/pull/1516>
- <https://github.com/DioxusLabs/blitz/issues/1498>
- <https://dioxuslabs.com/blog/joining-cognition/>

Floem:

- <https://crates.io/api/v1/crates/floem>
- <https://github.com/lapce/floem/pull/973>
- <https://github.com/lapce/floem/issues/8>

KAS:

- <https://crates.io/api/v1/crates/kas>
- <https://github.com/AccessKit/accesskit/pull/656>

Vizia:

- <https://crates.io/api/v1/crates/vizia>
- <https://github.com/vizia/vizia/issues/129>
- <https://github.com/google/skia/blob/chrome/m157/modules/skparagraph/src/ParagraphImpl.cpp>

Secondary:

- <https://crates.io/api/v1/crates/mhr-gpui>
- <https://crates.io/api/v1/crates/parallax-gpui>
- <https://crates.io/api/v1/crates/xa11y>
- <https://crates.io/api/v1/crates/ferroui-desktop>
- <https://crates.io/api/v1/crates/cranpose>
