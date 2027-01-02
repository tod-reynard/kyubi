# Exploratory plans

Research-backed design plans for features beyond the current M6 scope,
written between **2026-12-08** and **2026-12-10**. Everything in this
directory is **proposed**: no code depends on these documents yet, no
accepted decision record in
[architecture.md](../architecture.md#decision-records) has been amended,
and candidate questions have not yet been assigned `Q`-numbers in
[open-questions.md](../open-questions.md). Promote a plan by recording
the user's choices in `open-questions.md` and adding or superseding the
relevant `D`-records before implementing.

Status words follow [docs/README.md](../README.md): *decided* means an
accepted `D`-record, *proposed* means a recommendation, *open* means an
open question, *verified* means proved by Verus, and *tested* means
covered by tests. External crate versions, dates, MSRVs and licences
were checked against the crates.io API on **2026-12-08** unless noted
otherwise; SDK and GPUI facts were inspected in the locked registry
sources (`gpui-pre` 0.3.14, `gpui-component` 0.11.0, `matrix-sdk`
0.20.0, `ruma-common` 0.21.0, `image` 0.25.10).

The media, profile switcher, log viewer and terminology plans were
written on **2026-12-18** for the owner's notes of that day. Unlike the
earlier plans, their questions have `Q`-numbers (Q346, Q347 and Q349 to
Q362), and their facts were checked on that date. The plan for sending
to several rooms was written on **2026-12-21** and accepted the same day
as D132, with its questions Q402 to Q410 answered. The AI agent and
local machine translation plans were written on **2026-12-25**, with
external crate versions, provider documentation and benchmarks checked
on that date. So was the plan for playing videos, whose library the
owner chose the same day (D851).

The plan for SVG avatars is of **2026-12-25** too. Its question is
Q1200. The plans for confining `kyubi-tor`, native platform looks and
system accessibility, and the profile network map were written on
**2026-12-28** and are **proposed**, with candidate questions not yet
assigned `Q`-numbers. The plans for LaTeX math (`data-mx-maths` and
on-demand ` ```svg ` code-block preview) and for `merman` as a WASM
plugin — together with the 2026-12-29 update to the plugin system plan —
were written on **2026-12-29** and are **proposed**, with candidate
questions not yet assigned `Q`-numbers. The plan for post-quantum
sessions between Kyubi devices is of **2027-01-02** and was accepted the
same day as D1420, to be built in steps.

## Index

| Plan | Scope | Core / Verus impact | Touches existing decisions |
|---|---|---|---|
| [Compromises, and which are options](compromises.md) | Every trade-off the decision records make, and what became of it: an option, a candidate for one, or fixed and why; kept up to date, no plan to promote (D1200) | none of its own | Lists D1201 to D1204 and the records they amend |
| [LaTeX math and `svg` code-block preview](latex-math.md) | Matrix v1.11 (`data-mx-maths`) inline/block LaTeX math rendered in confined `kyubi-decoder` (pure-Rust math engine, no TeX/JS), atomic whole-formula text selection, `$...$`/`$$...$$` composer sending with two-tier HTML approximation or `<code>` fallback, plus zero-dep click-to-preview for ` ```svg ` code blocks reusing D930 | `kyubi-core::rich_text` extending HS-1..HS-9 for `data-mx-maths`, byte/formula caps, spoiler precedence, and pure AST-to-HTML fallback walker | Extends D15, D25, D180, D200, D207, D841, D842, D850, D930; respects D21/D23/D27; builds on [2026-12-29-latex-math-and-merman-plugin.md](../research/2026-12-29-latex-math-and-merman-plugin.md) |
| [Mermaid (`merman`) as a WASM plugin](merman-plugin.md) | Optional pure-Rust `merman` WASM plugin emitting SVG into Kyubi's existing `kyubi-decoder` `resvg` worker (D930), running no-JIT in a per-`(plugin, active profile)` worker with zero core binary bloat | Relies on `kyubi-core::plugin` (`ui.render_code_block`, input/memory caps, D134 profile boundary) | Keeps D930 intact in core Kyubi; depends on [plugin-system.md](plugin-system.md) Stages 1–2; builds on [2026-12-25-svg-and-mermaid.md](../research/2026-12-25-svg-and-mermaid.md) and [2026-12-29-latex-math-and-merman-plugin.md](../research/2026-12-29-latex-math-and-merman-plugin.md) |
| [Profile network map](network-map.md) | 2D force-directed graph of the active profile's locally synced spaces, dual-encoded rooms (memberships + msgs/day), active people, own accounts, canonical vs. non-canonical space arcs, and live message comets — zero network requests and zero new crates; accepted as D1070 on 2026-12-28 | `kyubi-core::network_map` (component 183, `NM-1`..`NM-12`): profile boundary, canonical vs. listed edge classification, opposing-arc detection, filtering, people cap, monotone integer dual metrics, multi-account open check, keyboard focus step | Accepted as D1070; builds on D11, D15, D16, D17, D22, D23, D25, D37, D92, D106, D109, D134, D137, D200, D842, D890; builds on [2026-12-28-network-map.md](../research/2026-12-28-network-map.md); mockup [workspace.html?scene=network](../design/mockups/workspace.html?scene=network) |
| [Native platform looks](native-platform-looks.md) | Native Windows 11 (Fluent 2 / Mica / Mica Alt / Acrylic / Smoke), macOS (Tahoe Liquid Glass via `NativeView` / Sequoia vibrancy), GNOME (Libadwaita), KDE Plasma (Breeze / `org.kde.kdeglobals.*` portal), and portable Linux/Flatpak themes, `system(...)` colour tokens, `[platform.*]` overrides, native window controls, tab/split styles, and OS accessibility defaults with opt-outs | `kyubi-core::theme_lookup` platform precedence & `system(...)` resolution; `see_through` explicit material fallback & alpha/Smoke proofs; `appearance` accessibility tri-states & text-scale clamp; `window_chrome` layout/style resolver; `identity` `Dim` scrim / `TabOnly` focus | Extends D880–D889, D1000–D1008, D400–D401, D200; keeps D15, D23, D25, D137, D842, D885; builds on [2026-12-28-native-platform-design.md](../research/2026-12-28-native-platform-design.md) |
| [Confining `kyubi-tor`](tor-confinement.md) | OS confinement of the embedded Tor helper (`arti-client 0.49.0`): Linux Landlock (ABI v1–v6+) + targeted `seccomp`, Windows LPAC + Named-Pipe SOCKS bridge, macOS Seatbelt, runtime self-probe and pluggable-transport mode | `kyubi-core` confinement verdict permit and restart-on-PT-change rule | Builds on D5, D6, D15, D20, D35, D632 and D850; no new third-party crates (D842) |
| [Image redaction editor](image-redaction-editor.md) | Pre-send pixel censoring (boxes, blur, crop), local face/OCR detection, optional grounding VLM or Jev integration | `kyubi-core::redact` region model, clamps, mask-digest `RedactionPermit`, forced re-encode | Extends attachment pipeline (D16, D51, D52) |
| [Everything slow runs through Tasks](tasks-system.md) | Tasks as the system that starts, steers and lists all slow work: a line of requests for each account with ranks, one way to run a job, settings for what is listed, checks that nothing goes past it; accepted in outline 2027-01-01 | `kyubi-core::task_line` (component 229), `kyubi-core::tasks` (component 138, amended) | D1360 to D1363; builds on D680 to D684, D134 |
| [Background tasks view](background-tasks-view.md) | Unified bottom-dock view and status indicator for long-running transfers, crypto jobs, transcodes and rate-limited batches | `kyubi-core::tasks` lifecycle state machine, capability flags, per-account isolation & backoff pacing | Complements D11, D17, D25, D46 |
| [Navigator and splits](navigator-and-splits.md) | Resolving the mismatch between the hierarchical navigator (rail, space tabs, room tree) and free cross-account tiling splits | `kyubi-core::layout` target hints, direct group open, navigator sync mode, saved perspectives | Refines D38, complements D17 and Kurogane proposal |
| [Discord-grade threads](discord-grade-threads.md) | Per-thread notification overrides, sidebar thread sub-items, cross-room thread inbox and optional thread names | `kyubi-core::thread_rules` 4-level policy; sidebar cap/auto-collapse rules | **Supersedes D53** if local subscriptions notify without MSC4306; extends D49, D58, D60, D61 |
| [i18n and l10n](i18n-and-l10n.md) | Context-safe, grammatically sound Rust localisation (Project Fluent + ICU4X) with compile-time checking | `kyubi-core` emits typed enums only (replaces hardcoded `"New message"` in `notify.rs`) | Preserves D23 / AT-5 fixed-English wire text |
| [Themes](runtime-theming.md) | Theme directories with four colour schemes, a theme editor, see-through windows; decided 2026-12-25 (D880 to D884), being built | `kyubi-core::theme_lookup`: which themes give a value, and making a colour readable (component 156) | Extends Q117 / §37 theme contrast (`BC-1..BC-5`) |
| [Plugin system (maybe)](plugin-system.md) | Exploratory evaluation of native dylibs, no-JIT WASM (`wasmi 2.0` / `wasmtime 52.0` Pulley default, optional per-plugin JIT in a separate worker), embedded scripting, per-`(plugin, active profile)` workers (D134), and `ui.render_code_block` SVG -> `kyubi-decoder` handoff | `kyubi-core::plugin` capability & taint/non-interference gate (if adopted) | Must uphold D6, D11, D16, D20, D23, D37, D134, D850, D930; deferred behind declarative options |
| [Privacy dashboard](privacy-dashboard.md) | Unified audit panel for public device display names, `m.tz` timezone, 3PIDs, per-account IP/country checks, cross-account linkage and same-homeserver `paused`/`on_demand` startup controls | `kyubi-core::privacy_audit` pure ID-based findings, exclusive-group state invariant, D11-paced refresh | Reuses `device_name` (`DN-1`..`DN-8`); upholds D6, D11, D16, D22, D23, D25, D37, D46 |
| [Per-account VPN proxies](per-account-vpn-proxies.md) | Evaluation of Mullvad Browser random SOCKS5 mode and five other privacy VPNs, plus a provider-agnostic sticky disjoint `proxy-pool` on top of `Route::UserProxy`; built 2027-01-02 as VPN exits (D1390, D1391) | `kyubi-core::vpn_exits` (component 234, VX-1 to VX-10) | Confirms D6 Tor isolation; stays inside `NetworkPolicy::Proxy` (`EG-6`, D16, D20, D48) |
| [Performance and responsiveness](performance-and-responsiveness.md) | Scale plan for thousands of rooms, millions of users and hundreds of events/sec, DWIM non-blocking input composition, and deterministic CI benchmarks (`gungraun` + `divan`) | Replace O(N^2) `member_order` and `keys::rank` with verified O(N log N); `kyubi-core::input_queue` (`IQ-1`..`IQ-4`) | Preserves D13 sliding sync, D15 core purity and D18 sans-IO boundaries |
| [Keybindings and actions](keybindings-and-actions.md) | Fully remappable scoped keybindings (per room via opaque `keymap_scope`), inline palette rebinding, VS Code-style `when` clauses, Zed-style orthogonal `keymap.base` (`Kyubi`, `VSCode`, `Chat`, `Emacs`, `Tmux`, `i3`, `None`) + `keymap.modal` (`Off` / full `Vim` / `Helix` composer) | `kyubi-core::settings` trusted-scope gate; `kyubi-core::keys` conflict checks (`KT-12`..`KT-18`); `kyubi-core::modal` (`MD-1`..`MD-5`) | **Supersedes D28** (and refines D50) if `Kyubi` becomes default base with orthogonal full `Vim`/`Helix` modal layer; extends D9, D25 |
| [Configuration ergonomics](configuration-ergonomics.md) | Cross-platform XDG directories, granular CLI path flags, TOML default format, complete JSON Schemas and standalone `kyubi config check <file>` with Vim `:make` output | `kyubi-core::dirs` precedence rules (`DR-1`..`DR-6`) | Keeps D9/D40 three-format parity and D20 no-env-network rule; changes default `new_file_format` to `toml` |
| [On-device data security](on-device-data-security.md) | Stronger per-platform OS keyrings (macOS Data Protection Keychain, Linux `oo7` Secret Portal, Windows optional TPM wrap), first-class passphrase mode (`keys.enc`), optional auto-lock, per-platform memory hardening, full SQLite page encryption (`SQLite3MultipleCiphers`), and encrypted opt-in logs (`KYL1`) + hardened in-memory logs | `kyubi-core::lock` state machine & `UnlockedPermit` (`LK-1`..`LK-8`); `kyubi-core::storage` KDF bounds, migration, SQLite path & log framing gates (`ST-18`..`ST-23`) | Implements D74; extends D14, D22, D25, D32, D35; preserves D5 two-workspace split |
| [Media](media.md) | Image and video previews, saving, blur and spoilers as a scoped setting (MSC4193, MSC3725), galleries for runs of uploads and MSC4274, the media viewer, a per-room media browser; Q349 to Q355 | `kyubi_core::media::gallery` layout and a spoiler-mark reader; every fetch through `media_loads` (EG-24, EG-27) | Extends D16 (no new destination), D25; reads `m.media_preview_config` (released in v1.20) |
| [Playing videos](video-playback.md) | Videos and sounds inside kyubi: FFmpeg's libraries in a confined `kyubi-player`, loading while playing, the hash, sound and the clock, the player's keys; Q1140 to Q1142 | which bytes may be answered, no use before the hash was compared, which picture is shown when | Library accepted as D851; builds on D841 and D850; keeps D23 |
| [Profile switcher](profile-switcher.md) | The title bar's profile switcher and the profile as the boundary between accounts that must not be linked; accepted as D134 on 2026-12-22, built as D240 and D241 propose | the profile that is active and not shown keeps running until it is disconnected; delays between accounts of one profile off by default | Narrows D11 and D73; supersedes the switch of D118; Q347, Q356, Q412 to Q416 |
| [Log viewer](log-viewer.md) | The `LogViewer` panel over the redacted in-memory ring: outline rows, values revealed by field name, a Logcat-like filter, "copy selected as JSONL", a session log filter; Q358 to Q361 answered 2026-12-18 (D108). Its rows, revealed values and copies were replaced by a sortable table of unredacted records on 2026-12-21 (D155) | `kyubi_core::log_filter` query parser and matcher reading no value | Accepted as D108; follows D22, D33, D36, D74, D25; works without Q113 |
| [Terminology](terminology.md) | How Vim, Neovim, Emacs, VS Code, Zed, Helix, tmux, i3 and others name windows, splits, tabs and docks, and the user-visible words recommended for kyubi; for Q346, and Q362 | none | Glossary unchanged until Q346 is answered |
| [Sending to several rooms](multi-room-send.md) | `/broadcast`: a picker over the window's relations (tab group, shown, open) and each account's spaces, rooms and open threads, with checkboxes; `--group`, `--shown` and `--open` flags; a confirmation before sending through more than one account; accepted as D132, Q402 to Q410 answered 2026-12-21 | `kyubi-core::broadcast` relations, selection, plan and run (`BR-1`..`BR-13`) | Sets D11's delays aside for a broadcast; extends D70; keeps D23, D37, D38 |
| [Settings per profile, account and room](settings-scopes.md) | Which scope each setting gets, "All profiles" beneath the profiles, one room's values in a sealed file per account, and presets as a later step; accepted in outline as D145 and D146, Q420 and Q421 answered 2026-12-21 | the safe end for an unreadable file; a preset layer source; safety order of `privacy.attachments.review` | Supersedes D32 for room and space tables; narrows D9; extends D54; relates to Q347 |
| [Bots](bots.md) | Bots' commands in the `/` menu (MSC4391), buttons under their messages with a form for values (MSC4604), a "Bot" tag, a mark for AI-generated text and the typing line; written 2026-12-25, being built as D920 | `kyubi-core::bot_command` (`BO-1`..`BO-15`) | Extends D460 to D462; keeps D11, D16, D23, D350 |
| [Moving to matrix-sdk 0.21](matrix-sdk-0.21.md) | What the bump breaks, what a homeserver would see of it, and which workarounds can go; written 2026-12-23 from the sources, done 2027-01-01 | None beyond how `Ok(false)` of an identity reset counts (IR-4) | D1170 to D1172; applies D23; moves the patched SQLite of D630 |
| [AI agent](ai-agent.md) | Privacy-first in-app AI agent: local Qwen 4, attested TEE/Tinfoil, NanoGPT Private Mode and ZDR, ACP/CLI subscriptions, built-in Exa and stdio MCP, system prompt and skills, right-side dock/split/tab UI, `/ai`, data-minimised obfuscated tools, prompt-injection taint guards, inspectable sealed Monty scripts, fine-grained `Allow`/`Ask`/`Deny` and per-room controls | `kyubi-core::ai_policy`, `kyubi-core::ai_taint`, `kyubi-core::ai_handle`, `kyubi-core::ai_script` (`AI-1`..`AI-22`) | Separate `ai/` workspace (parallels D5); extends D16, D17, D20, D23, D25, D36, D46, D134, D146, D462 |
| [Search over all past messages](message-search-index.md) | Fetching every room's history in the background, an encrypted full-text index per account, one search across the accounts of the profile, limits on age and disk space, and later finding by meaning on this computer; accepted in outline as D890 on 2026-12-25 | `kyubi-core::message_index` (component 157): index steps in any order, lookups that hide nothing, coverage, fetch order, deletion | Supersedes part of D360; keeps D361; uses D630, D680, D146; upholds D11, D134, D16 |
| [Protocols as inner apps](protocol-apps.md) | Each protocol as an app of its own inside the window, without a chat model in common; IRC first, a second protocol later; written 2026-12-26 for after the first release; Q1320 to Q1326 | New components for the IRC parser, login, channel state and history; `egress` names the account's own server instead of a homeserver | D1140 and D1141 (proposed); extends D10, D16; keeps D6, D20, D23, D46, D134 |
| [Local machine translation](machine-translation.md) | Offline-first live language detection (pure-Rust `fasttext-pure-rs` + GlotLID v4-small, zero Java) and local translation (`fxtranslate` Bergamot CPU + optional `Hy-MT3-1.8B/7B`), auto timeline mode with `Show original`, outgoing composer auto-translate + back-check, manual action/menu/`/translate`, viewport-deferred encrypted caching, per-space/room overrides, and explicit opt-in AI Agent LLM backend | `kyubi-core::translate` (`TR-1`..`TR-16`): pre-clean, known-language skip, spoiler isolation, remote/auto opt-in gates, URL-injection guard | Shares `ai/` workspace (`kyubi-ai-host`); enforces D16 item 9 (no sender-triggered cloud egress), D23 clean wire, D146 `rooms.enc`, D462, D630 |
| [Encrypted room state](encrypted-state.md) | Names, topics and other state encrypted (MSC4362): reading always, sending in rooms that have it, turning it on at creation and in Manage, and how new members get it; accepted on 2026-12-26 as D1090 to D1094 | `kyubi-core::encrypted_state` (component 185, `ST-1`..`ST-9`) | Extends D651, D362, D470; keeps D23, D46 |
| [Post-quantum sessions between Kyubi devices](post-quantum-sessions.md) | Adding an ML-KEM secret to an Olm session from inside it, with nothing published: what it protects against, downgrades, the key backup and other ways to a room key, the vendored crate, ML-KEM crates, alternatives, steps with places to stop; the exact exchange is in [post-quantum-sessions-protocol.md](post-quantum-sessions-protocol.md) and its [formal model](../models/post-quantum-sessions/README.md) beside it; accepted 2027-01-02, nothing built | `kyubi-core`: the steps of an upgrade and the route of keys (c240), what the interface may claim (c241) | D1420; will extend D444; uses D651; keeps D23, D46, D720; Q1611, Q1612 |
| [SVG avatars](svg-avatars.md) | An optional second picture in `m.room.avatar`: an SVG that clients may fill with the theme's colours, for which a Matrix proposal is drafted; drawing the ones Sable's users have set; setting one with its PNG for all other clients | which picture is shown, and the limits of the SVG profile (component 159) | Uses the decoding process of D850, and a stricter profile than D930; step 4 touches D16 and D23; Q1200 |
| [Several rooms at once](several-rooms-at-once.md) | Selecting rooms and spaces in the navigator, leaving them, and one page that changes their Matrix state or Kyubi's settings together, with a list of every change (room, old value, new value) before anything is saved; written 2026-12-26, Q1280 to Q1282 | `kyubi_core::ticks` (component 174) for selecting; `kyubi_core::several_rooms` (component 175): only what was edited, shown and still has its old value is written | Extends D471; one account per act (D11, D134); runs in the background tasks view |
| [Notifications and the inbox](notifications-and-inbox.md) | What was left after D1145: numbers checked against each other, how far back Kyubi has looked said once, tabs for messages and removals, notifications for invitations and requests, and a message read in one account read in all of the profile; written 2026-12-31, built 2027-01-02 as D1240 to D1249 | `kyubi-core::inbox` and `kyubi-core::notify` extended; a new step for reading in several accounts | Follows D1145; extends D433, D434, D437, D742, D522; keeps D11, D134 |
| [A second check on encryption trust](trust-check.md) | The core decides again, from keys and signatures, who is verified, who gets a room key and who sent a message; where the SDK decides, what a check from outside reaches, two hooks in the patched copy, and the four flaws fixed in matrix-sdk-crypto 0.20.1 as its test; with a [draft specification](trust-check-draft.rs), not proved; written 2027-01-02, Q1604 to Q1606 | Two new components, 238 (the own master key) and 239 (who may be given keys, and who sent a message) | D1414 to D1416 (accepted); builds on D15, D444, D870 to D873, D1300; keeps D22, D23 |

## Reading order and connections

- **Navigator and splits** and **Discord-grade threads** both touch the
  left dock's room tree; decide the navigator geometry before adding
  expandable thread children to room entries.
- **Image redaction editor** feeds optional model downloads and batch
  transcodes into the **Background tasks view**, and keeps generated
  captions and filenames fixed English under **i18n and l10n**.
- **Runtime theming** covers visual customization without executing
  third-party code, removing one of the main reasons applications reach
  for a **Plugin system**.
- **Privacy dashboard** surfaces per-account route health and exit
  collisions from **Per-account VPN proxies**, queues batch device
  renames through the **Background tasks view**, and audits relaxed
  settings from the attachment pipeline (including proposed hashed
  filenames in
  [privacy-and-security.md](../privacy-and-security.md#file-names-bodies-and-generated-text)).
- **Keybindings and actions** depends on **Configuration ergonomics**
  for TOML defaults, scoped settings resolution, and
  `keymap.schema.json` validation, and pairs with
  **Performance and responsiveness** for DWIM input composition under
  load; batch delete on multi-selected messages (`s`, `x`) queues
  through the **Background tasks view**.
- **Runtime theming** carries the theme's `hashed_colors` list used for
  hashed sender display names and the fallback avatars of people, rooms
  and spaces
  ([ui-and-keyboard.md](../ui-and-keyboard.md#hashed-colours)).
- **On-device data security** complements the **Privacy dashboard**
  (which can surface key-storage mode, lock strength and full-DB
  encryption status) and depends on **Performance and responsiveness**
  benchmarks before evaluating any hardened global allocator.
- **AI agent** routes long-running inference and script scans into the
  **Background tasks view**, evaluates **Pydantic Monty**, Rhai and
  WebAssembly against the **Plugin system** sandbox model, and extends
  [research/ai-integration.md](../research/ai-integration.md).
- **Local machine translation** shares `kyubi-ai-host` and optional
  provider tiers with the **AI agent** plan, stores per-space and
  per-room overrides in sealed `rooms.enc`
  (**Settings per profile, account and room**), tracks model pack
  downloads in the **Background tasks view**, and keeps on-disk caches
  inside the D630 encrypted SQLite store (**On-device data security**).
- **Protocols as inner apps** is about protocols compiled into kyubi,
  the **Plugin system** about code by others. Its split of the shell
  touches nearly every view, so it comes when few other plans are being
  built.
- **Search over all past messages** runs its fetching in the
  **Background tasks view** and would run its language model in the
  helper process of the **AI agent** plan.
- **Profile network map** reads room activity rates from the encrypted
  per-account `MessageIndex` (**Search over all past messages**), stays
  within one active profile (**Profile switcher**, D134), and takes
  every node's hue from the theme's `hashed_colors`
  (**Runtime theming**).
- **SVG avatars** take their colours from the theme
  (**Runtime theming**).
- **LaTeX math** extends `kyubi-decoder` (D850) and reuses D930's
  `resvg` path for on-demand ` ```svg ` code-block preview, keeping
  heavy non-spec block renderers like **Mermaid (`merman`)** out of core
  Kyubi as an optional **Plugin system** extension.
- **Mermaid (`merman`) as a WASM plugin** is the flagship pure-transform
  motivation for the **Plugin system**, exercising its no-JIT
  per-`(plugin, active profile)` worker and `ui.render_code_block` SVG
  -> `kyubi-decoder` handoff.
- Every open tracking entry lives in
  [TODO.md](../../TODO.md#planned-features-and-exploratory-plans).
