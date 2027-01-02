# Plan: local machine translation inside Kyubi

Status: **proposed / exploratory** (researched **2026-12-25**). No code
depends on this plan yet, no accepted decision record in
[architecture.md](../architecture.md#decision-records) has been amended,
and candidate questions have not yet been assigned `Q`-numbers in
[open-questions.md](../open-questions.md). Builds on
[research/ai-integration.md](../research/ai-integration.md),
[plans/ai-agent.md](ai-agent.md),
[plans/settings-scopes.md](settings-scopes.md),
[plans/background-tasks-view.md](background-tasks-view.md) and
[plans/i18n-and-l10n.md](i18n-and-l10n.md). Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans) and
illustrated in
[design/mockups/workspace.html](../design/mockups/workspace.html)
(`?scene=translate`).

## Contents

- [Goals and privacy boundary](#goals-and-privacy-boundary)
- [Language detection without Java](#language-detection-without-java)
- [Bergamot bindings, translation quality and local engines](#bergamot-bindings-translation-quality-and-local-engines)
- [System architecture, viewport deferral and encrypted caching](#system-architecture-viewport-deferral-and-encrypted-caching)
- [Incoming auto mode, outgoing composer translation and manual controls](#incoming-auto-mode-outgoing-composer-translation-and-manual-controls)
- [Optional LLM translation from the AI agent stack](#optional-llm-translation-from-the-ai-agent-stack)
- [Per-profile, per-account, per-space and per-room configuration](#per-profile-per-account-per-space-and-per-room-configuration)
- [Verified core obligations and egress review](#verified-core-obligations-and-egress-review)
- [Phased implementation plan](#phased-implementation-plan)
- [Candidate open questions](#candidate-open-questions)
- [Sources](#sources)

## Goals and privacy boundary

Reading or writing in multilingual Matrix rooms today forces users to
copy decrypted messages into browser translators or third-party cloud
APIs. This plan adds local-first machine translation inside Kyubi under
five rules:

1. **Local by default, off until opted in.** Live language detection and
   translation run on-device inside a zero-network helper process with
   no Java runtime and no background network calls.
2. **No sender-triggered cloud egress.** Under Kyubi's third-party
   egress review (item 9 in
   [privacy-and-security.md](../privacy-and-security.md#third-party-egress-review)),
   a remote message arriving in a room must never silently trigger an
   outbound third-party HTTP request. Auto mode therefore stays strictly
   local unless the user explicitly enables a separate, high-friction
   override for an external LLM provider on named rooms.
3. **Nothing on the wire names Kyubi (D23).** Outgoing translated
   messages go out as ordinary Matrix messages with no Kyubi metadata,
   custom event fields or `"Translated by Kyubi"` footers.
4. **No plaintext translation cache on disk (D32, D630).** Caching
   translations speeds up scrolling and saves CPU/GPU work, but cached
   translations are decrypted message content and must live only in
   memory or inside the account's page-encrypted SQLite store.
5. **Model downloads are explicit egress (D16).** Fetching a single
   `ja→en` model file from a CDN reveals which languages the user reads.
   Downloads are always user-triggered, SHA-256-pinned, routed through
   `kyubi-net` (isolated Tor slot for Tor accounts), and support
   multi-language packs to reduce per-language fingerprinting.

## Language detection without Java

[research/ai-integration.md](../research/ai-integration.md) cited
`lingua` without noting its packaging trade-offs, and the name is also
shared with the original Java/Kotlin library (`pemistahl/lingua`). Kyubi
will **never** bundle a JVM. The author of `lingua` maintains an
official pure-Rust port (`pemistahl/lingua-rs`, crates.io crate `lingua`
`1.8.0`), and several other pure-Rust and C/C++ options exist.

### Candidate comparison (checked via crates.io & upstream, 2026-12-25)

| Option | Runtime & deps | Languages | Binary / disk footprint | Short-text chat accuracy | Speed (1 thread) | Licence | Fit for Kyubi |
|---|---|---|---|---|---|---|---|
| **`fasttext-pure-rs` `0.1.0`** (or **`fasttext` `0.8.1`**) + **GlotLID v4-small `.ftz`** | **Pure Rust**, zero C++, zero JVM (`fasttext-pure-rs`: `thiserror` only, `load_from_reader` zero I/O; `fasttext` 0.8.1: `rayon` + `thiserror`, pure Rust) | **200+** (2,060 labels in GlotLID v4-small; filterable to supported languages) | **0 MB in binary**; 35 MB `.ftz` on disk (downloaded on opt-in, SHA-256 pinned) | High on sentences (~99.3% Tatoeba); drops on <=19 chars (~71% unconstrained) — mitigated by label restriction + room prior | ~43,000 lines/s (~23 us/msg) | Crate: `MIT`; GlotLID weights: `Apache-2.0` (OpenLID: `GPL-3.0`) | **Recommended primary detector** |
| **`lingua` `1.8.0`** (`pemistahl/lingua-rs`) | **Pure Rust** (zero JVM; pulls `fst`, `regex`, `rayon`, `wasm-bindgen`) | **75** | **~100–300 MB compiled into crate/binary** via `include_dir` (all 75 langs); tens of MB RAM via FSTs | **Strongest out-of-the-box short text** (1–5-grams + alphabet rules; ~97.7% Tatoeba) | ~1.6 ms/sentence (75 langs); ~0.32 ms (16 langs) | `Apache-2.0` | Strongest accuracy, but compile-time binary bloat rules it out of the main `kyubi` binary; viable only in a fixed-subset helper if runtime model download is avoided |
| **`langidentify` `0.1.0`** (`jlpka/langidentify`) | **Pure Rust** (`cjclassifier`, `flate2`) | **84** | ~17 MB embedded (`lite-a` + `lite-b` via `include_bytes!`); ~16–66 MB RAM | Strong on short text (n-grams + topwords) and built-in **per-language boosts** (`detect_with_boosts`) | ~312 ns/word (~3.2M words/s, 10 langs) | `Apache-2.0` | Promising pure-Rust alternative; very new (0.1.0, ~4k dl) and embeds weights at compile time |
| **`whatlang` `0.18.0`** (`greyblake/whatlang-rs`) | **Pure Rust** (`hashbrown` only) | **~69** | **~3.5 MB** in binary, zero external files | Weak on short chat (78.7% on <=20 chars; 55–58% on short EN/ES) | ~16 us/short msg | `MIT` | Good zero-download fallback for coarse script/language hints before GlotLID is fetched |
| **`whichlang` `0.1.1`** (`quickwit-oss/whichlang`) | **Pure Rust**, 0 deps | **16 only** | Tiny (~1 MB) | Good on <=20 chars (**92.1%**) within its 16 languages | ~0.26 us/short msg | `MIT` | Too few languages (misses Polish, Ukrainian, Czech, Finnish, Greek, Hebrew, etc. — covers <1/3 of Bergamot) |
| **`cld3` `0.1.1`** / **`cld2` `1.0.2`** | C++ via `cxx-build` / `cld2-sys` | ~107 / ~80 | ~1 MB model / ~5 MB tables | Moderate; weaker than `lingua` on short text | ~12 us/msg (`cld2`) | `Apache-2.0` / `Unlicense` | Reject: unmaintained Rust crates (`cld2` 2017, `cld3` 2023) plus C++ build friction. (Firefox uses C++ CLD2 only because Gecko already carried it) |
| `fastText` **`lid.176.ftz`** weights | Any fastText reader | 176 | 917 KB `.ftz` | Moderate (~84% on <=19 chars) | Very fast | **`CC-BY-SA-3.0`** | **Do not bundle** (CC-BY-SA-3.0 is not GPL-3.0-compatible; use Apache-2.0 GlotLID v4-small or GPL-3.0 OpenLID instead) |

### Recommended detection pipeline

1. **Pre-cleaning in `kyubi-core::translate` (pure verified Rust)**:
   before touching any detector, strip fenced code blocks, inline code,
   URLs, `mxc://` URIs, Matrix IDs (`@user:server`, `#room:server`),
   emoji and numbers. Leave spoiler spans masked (never detect or
   translate unrevealed `data-mx-spoiler` text).
2. **Minimum-length and known-language skip (`TR-2`)**: messages with
   fewer than `min_chars` meaningful characters (default `12`, skipping
   `"ok"`, `"lol"`, `"thx"`, `"brb"`) are never auto-translated. Users
   maintain a **`known_languages`** list (e.g. `["en", "de"]`) alongside
   their single **`preferred_language`** (`"en"`) so bilingual users do
   not get translations of languages they already read.
3. **Pure-Rust fastText (`fasttext-pure-rs` `0.1.0`) + GlotLID v4-small
   `.ftz`** inside `kyubi-ai-host`:
   - Zero Java, zero C++, zero binary bloat in `kyubi`.
   - Restrict candidate labels to languages that either appear in
     `known_languages` or have a configured translation path, avoiding
     confusion with rare dialects (e.g. Luxembourgish vs German, Malay
     vs Indonesian, Bokmal vs Nynorsk).
   - Apply a **per-room rolling language prior + confidence gap** (boost
     the room's dominant non-preferred language slightly when top-1 vs
     top-2 margin is tight; require `confidence >= 0.65` and
     `margin >= 0.20` for short texts under 40 chars).
   - Optional zero-download script fallback (pure Unicode script check
     in `kyubi-core` + optional `whatlang` `0.18.0`) can flag obvious
     non-Latin scripts (`ja`, `ko`, `zh`, `ar`, `he`, `el`, `th`, `ru`)
     even before GlotLID is downloaded.

## Bergamot bindings, translation quality and local engines

### Are there Rust bindings for Bergamot?

The upstream C++ library `browsermt/bergamot-translator` (MPL-2.0, a
Marian NMT wrapper targeting Emscripten WASM for Firefox) has
**no maintained C++ FFI crate** (upstream's last commit was 2024-05-12;
`marek_translate_locally` `1.0.1` is an AGPL-3.0-or-later CLI wrapper
from 2022).

However, there is a stronger Rust option: **`fxtranslate` `0.5.1`**
(released **2026-12-14**, **MPL-2.0** — GPL-3.0-compatible as a
secondary licence — authored by Greg Tatum, Mozilla's Firefox
Translations lead, at `github.com/gregtatum/translations`).

Key properties verified from crates.io and `docs.rs/fxtranslate/0.5.1`
on **2026-12-25**:

- **Pure-Rust engine with native SIMD kernels**: reimplements the
  Firefox/Marian Transformer encoder + SSRU decoder + SentencePiece
  tokenizer + lexical shortlist in Rust, validated opcode-by-opcode
  against Mozilla's C++ `translator-cli` oracle. Default `fast` feature
  links Mozilla's `gemmology` int8 SIMD kernels (x86_64 AVX2, aarch64
  i8mm) via `cc`; `portable` uses a pure-Rust scalar path with zero C++
  toolchain.
- **Faster and half the RAM of native Marian**: on Mozilla's 28.4 MiB
  `en→ru` `base` model (*Frankenstein* 9,513-word benchmark, 1 thread,
  Apple Silicon), `fxtranslate` reached **1,267 words/s** (0.96x native
  C++ Marian at 1,323 words/s; **3.0x** Firefox's shipping WASM at 419
  words/s) with **149 MiB settled / 164 MiB peak RSS** — half of native
  Marian's 298 MiB and 58% below Firefox's 355 MiB WASM process.
  `Engine::load_mmapped` trims resident memory further.
- **No rogue network stack**: keeping `net` disabled and enabling only
  `fast`, `icu-segmenter`, and optionally `download` (implementing
  `fxtranslate::fetch::Fetch` over `kyubi-net`) pulls
  **zero HTTP/TLS dependencies** (`ureq` is strictly behind `net`).
- **Built-in features needed for chat**:
  - `Engine::translate_long` with `icu-segmenter` (UAX #29 sentence
    splitting including CJK) prevents silent context-window truncation.
  - `Engine::translate_aligned` emits token-level `SoftAlignment` maps
    for preserving inline formatting tags and links.
  - `route` orchestrates two-leg pivot translations (`src → en → trg`).
  - Optional `threads` (data-parallel batch) and `gemm-threads`
    (intra-op single-sentence speedup ~1.68x) stay bit-identical to
    single-threaded output.
- **Engineering caveats to plan around**:
  1. `Engine` is `!Send` (holds raw pointers into mmapped/packed
     weights), so each loaded pair lives pinned inside a dedicated
     worker thread in `kyubi-ai-host`, keeping a bounded LRU of loaded
     models (e.g. 2–3 hot pairs = ~300–450 MiB max).
  2. `fxtranslate` is young (`0.5.1`, ~6.3k downloads, AI-assisted
     oracle-validated rewrite). Isolate it inside `kyubi-ai-host` so any
     panic or bug never affects the GUI or Matrix stores.
  3. **Model hosting (critical operational rule)**: `fxtranslate`'s own
     README explicitly asks downstream apps **not to point production
     traffic at Firefox's Remote Settings / CDN**. Kyubi must ship an
     embedded SHA-256 manifest pointing to a Kyubi-controlled mirror (or
     user-configured mirror URL / local directory import) hosting the
     unmodified MPL-2.0 model files.
  4. **Contingency fallbacks**: if `fxtranslate` ever regresses or
     breaks on a new Mozilla model format, Kyubi can run Mozilla's
     compiled `bergamot-translator.wasm` in `wasmtime`/`wasmi` (3x
     slower, ~355 MiB) or switch to `ct2rs` `0.12.0` (MIT, CTranslate2
     bindings) for Marian/OPUS-MT/MADLAD models.

### How good are Bergamot translations?

Mozilla's shipping gate
(`mozilla.github.io/translations/firefox-models/`) promotes a Bergamot
model to Firefox Release once it lands within
**~1–5% COMET-22 of Google Translate** across FLORES-200+ and WMT
benchmarks.

#### Bergamot vs cloud and classical open NMT (Mozilla COMET-22 averages, 0–100 scale)

Checked from `mozilla/firefox-translations-models`
(`evaluation/comet-results.md`) and Mozilla's 2025 MT Marathon report:

| Pair | Bergamot (`base-memory` / `tiny`) | Google Translate | Microsoft Translator | NLLB-200 600M | OPUS-MT | Notes |
|---|---|---|---|---|---|---|
| `fr → en` | **84.73** | 85.56 (+0.98%) | 86.02 (+1.53%) | — | — | Virtually indistinguishable from cloud NMT on clear text |
| `es → en` | **83.35** | 84.27 (+1.10%) | 84.76 (+1.69%) | — | — | Within ~1.1% of Google Translate |
| `en → es` | **84.36** | 85.38 (+1.22%) | 85.59 (+1.46%) | — | — | Clean everyday Spanish |
| `de → en` | **84.59** | 85.64 (+1.25%) | 86.30 (+2.02%) | — | — | Within ~1.3% of Google Translate |
| `en → fr` | **83.58** | 84.99 (+1.69%) | 85.51 (+2.32%) | — | — | Slight formality stiffness in chat |
| `en → de` | **84.37** | 86.51 (+2.54%) | 86.76 (+2.83%) | — | — | Solid comprehension; occasional compound-noun slips |
| `en → ja` | **88.31** | 90.67 (+2.66%) | 89.58 (+1.43%) | 85.18 (-3.5%) | — | Clearly beats NLLB-600M and Argos (~75) |
| `zh → en` | **81.68** | 84.31 (+3.22%) | 83.87 (+2.69%) | — | — | Noticeable gap on idioms and web slang |
| `uk → en` (`tiny`) | **84.62** | 87.65 (+3.58%) | 87.27 (+3.13%) | 83.40 (-1.44%) | 81.55 (-3.63%) | Beats both NLLB-600M and OPUS-MT at 17 MB |
| `en → ko` | **85.50** | 88.97 (+4.06%) | 88.76 (+3.82%) | — | — | Noticeable register/honorific stiffness |
| `ja → en` | **81.03** | 85.27 (+5.24%) | 83.89 (+3.53%) | — | — | Weakest major direction for Bergamot |

**Where Bergamot falls short (honest user expectations):**

- **Non-English pivots (`de → fr`, `ja → ko`, `pl → uk`)**: every
  Firefox model is English-centric (108 Release pairs across 58
  non-English languages as of 2026-12-04). Translating `de → fr` runs
  `de → en` then `en → fr`, compounding errors, losing grammatical
  gender and `du`/`Sie` vs `tu`/`vous` register, and requiring two
  loaded models (~300 MiB RAM).
- **Informal chat, slang and short context-dependent replies**: as a
  17–44 MB sentence-level encoder-decoder trained largely on web/news
  corpora, Bergamot handles clear sentences well enough to follow any
  room effortlessly, but stumbles on internet slang, abbreviations,
  omitted subjects (common in Japanese/Korean/Chinese chat), and
  regional varieties (`zh-Hant` vs `zh-Hans`, `pt-BR` vs `pt-PT`).
- **Language coverage**: misses languages outside Mozilla's 58-language
  Release set (e.g. Cantonese, many African and Southeast Asian
  languages).

#### How local small translation LLMs close the gap (checked Dec 2026)

An independent December 2026 benchmark (Pang,
*Can a home computer translate as well as the cloud?*, 1,000 segments
from WMT24++ news, **social media**, YouTube speech and fiction +
NTREX-128, scored with `wmt22-comet-da` on a single consumer GPU):

| Model (engine / quant) | Params / file | Overall COMET-22 | `zh-Hant` Simplified slips (of 200) | Speed (consumer GPU) | Licence |
|---|---|---|---|---|---|
| Google Translate (cloud NMT) | — | **0.875** | 0 | network | Proprietary |
| GPT-6.1 Terra (cloud) | — | 0.874 | 0 | network | Proprietary |
| Claude Opus 5.5 (cloud) | — | 0.872 | 2 | network | Proprietary |
| **Hy-MT2 7B** (`llama.cpp` Q4_K_M) | 7B (~4.5 GB) | **0.872** | 2 | 0.5–2.6 s/seg | Check per-version terms |
| **Hy-MT3 7B** (`llama.cpp` Q4_K_M) | 7B (~4.5 GB) | **0.867** | **0** | 0.5–2.6 s/seg | **Apache-2.0** |
| TranslateGemma 12B (Q4_K_M) | 12B (~7.5 GB) | 0.865 | 5 | ~2–3 s/seg | Gemma Terms (gated) |
| **Hy-MT3 1.8B** (`llama.cpp` Q4_K_M) | **1.8B (1.35 GB)** | **0.859** | **1** | **0.2–0.8 s/seg** (~2 s Iris Xe) | **Apache-2.0** (102 langs) |
| Claude Haiku 5.5 (cloud) | — | 0.854 | 6 | network | Proprietary |
| TranslateGemma 4B (Q4_K_M) | 4B (~2.6 GB) | 0.854 | 0 | ~0.8 s/seg (~4 s Iris Xe) | Gemma Terms (gated) |
| Qwen4-35B-A3B (general, IQ3_S) | 35B / 3B active | 0.849 | 28 | — | Apache-2.0 |
| NLLB-200 600M (`ct2` int8 CPU) | 600M (0.58 GB) | 0.772 | 20 | CPU | **CC-BY-NC-4.0** (non-free) |
| OPUS-MT (`en→es` / `zh→en`) | ~300 MB | 0.694–0.804 | — | CPU | CC-BY-4.0 / Apache-2.0 |

Two findings shape Kyubi's engine design directly:

1. **Dedicated translation models beat much larger general models**:
   `Hy-MT3-1.8B` (1.35 GB Q4, Apache-2.0, 102 languages, direct
   any-to-any without English pivoting) beats both `Qwen4-35B-A3B` and
   `Claude Haiku 5.5` on translation quality, while `Hy-MT3-7B`
   (Apache-2.0) sits within 0.005–0.008 COMET of `Claude Opus 5.5` and
   `Google Translate` with zero Simplified-Chinese leakage.
2. **Bergamot and local translation LLMs complement each other cleanly**:
   - **Default Tier A — Bergamot (`fxtranslate`)**: 17–44 MB/pair, ~150
     MiB RAM, ~10–30 ms per chat message on any 4-core CPU with zero
     GPU. Ideal for **live auto-translate** across scrolling timelines
     and live composer typing previews.
   - **High-Quality Local Tier B — Local translation LLM (`Hy-MT3-1.8B`
     or `Hy-MT3-7B` in `kyubi-ai-host`)**: 102 languages, direct
     non-English pairs (no English pivot), strong social-media/slang
     handling, regional variety control (`zh-Hant`, `es-MX`, `pt-BR`),
     still **Tier 0 local offline**. Ideal for users with an iGPU/dGPU
     or for manual "Retranslate higher quality" on nuanced messages.
   - **Optional Tier C — Configured AI Agent LLM** (from
     [plans/ai-agent.md](ai-agent.md)): supports any local, self-hosted,
     attested TEE (Tinfoil / NanoGPT Private Mode), ZDR cloud or
     external ACP model when hardware is too weak for local LLMs or a
     language is missing locally — gated behind strict explicit opt-in.

## System architecture, viewport deferral and encrypted caching

```mermaid
flowchart TB
    subgraph ui["kyubi process (GPUI + kyubi-core)"]
        tl["Timeline / Thread / Event panel<br/>visible_range +/- lookahead"]
        comp["Composer<br/>/translate · live outgoing preview"]
        ctx["Message menu & keys<br/>g o toggle · g shift-o picker · right-click"]
        core["kyubi-core::translate (Verus)<br/>TR-1..TR-16 policy · pre-clean · known_langs<br/>remote opt-in gates · URL-injection guard"]
        sched["TranslationScheduler (sans-IO)<br/>priority queue · scroll cancel · batching"]
        cache["Encrypted Cache<br/>L1 RAM LRU + L2 account SQLite (D630)"]
        tasks["Tasks dock<br/>model downloads · multi-select batches"]
        tl --> sched
        comp --> sched
        ctx --> sched
        sched --> core
        sched --> cache
        sched --> tasks
    end

    subgraph local["kyubi-ai-host (OS-confined, zero network, ai/ workspace)"]
        lid["Language detector<br/>fasttext-pure-rs + GlotLID v4-small .ftz"]
        berg["Bergamot worker pool<br/>fxtranslate 0.5.1 (!Send thread-pinned LRU)"]
        locllm["Optional Local LLM<br/>llama.cpp (Hy-MT3-1.8B / 7B)"]
    end

    subgraph remote["Opt-in remote path (kyubi-net, EgressPermit)"]
        dl["Model downloader<br/>SHA-256 pinned · isolated Tor slot"]
        llm["AI Agent Provider (Tier 1-5)<br/>explicit opt-in · tools=[] · bare text only"]
    end

    sched -- "stdin/stdout (zero network)" --> lid
    sched -- "stdin/stdout (zero network)" --> berg
    sched -- "stdin/stdout (zero network)" --> locllm
    tasks -- "user-triggered download" --> dl
    sched -- "explicit opt-in only" --> llm
```

### Viewport-deferred execution (zero wasted work)

Never translate entire synced room histories in the background:

1. **Lazy viewport trigger**: when Auto mode is active in a room, the
   timeline notifies `TranslationScheduler` with the currently rendered
   event slice plus a small lookahead margin (`visible_range` ± 8 rows).
2. **Bottom-up priority order**:
   1. `ManualUser` (explicit click, `g o`, right-click, `/translate`)
   2. `ComposerOutgoing` (live outgoing draft preview, debounced 250 ms
      for Bergamot; 600 ms or explicit preview key for slower LLMs)
   3. `ViewportVisible` (newest on-screen message upward, matching how
      users read chat)
   4. `ViewportLookahead` (next 8 rows above/below viewport)
3. **Scroll cancellation**: queued jobs whose events have scrolled out
   of `visible_range ± 24` are evicted before hitting inference so fast
   scrolling through 500 messages never builds a backlog.
4. **Model residency LRU**: `kyubi-ai-host` keeps at most `N` Bergamot
   `Engine` instances mmapped at once (default `3`, configurable),
   evicting least-recently-used pairs cleanly when switching rooms.

### Encrypted caching

Cached translations are decrypted Matrix content and follow
[on-device-data-security.md](on-device-data-security.md) and D630:

- **L1 in-memory LRU**: per active profile (default 2,000 entries, ~4
  MiB), wiped immediately on profile deactivation, app lock or quit.
- **L2 optional on-disk encrypted cache**: stored as a table inside the
  account's existing **page-encrypted SQLite database** (D630
  `SQLite3MultipleCiphers`, keyed by the account store key — **never** a
  separate plaintext file in `<cache>`). Can be disabled (`memory_only`)
  per profile or account.
- **Deterministic cache key**:
  `blake3(acct_salt || room_id || event_id || body_blake3 || target_lang || engine_id || model_rev || pivot_chain)`.
  - Because `body_blake3` is part of the key, Matrix message edits
    (`m.replace`) automatically invalidate stale cached translations
    without storing original text alongside the key.
  - Because `engine_id` and `model_rev` are included, switching a room
    from Bergamot to `Hy-MT3-1.8B` or upgrading a model refreshes
    cleanly while keeping both outputs if needed.
- **Bounds and teardown**: configurable per-account cap (default 32 MiB)
  and TTL (default 30 days) with LRU eviction; purged completely when
  forgetting a room or removing an account (ST-13..ST-17).

### Preserving Matrix formatting safely

Before passing a message to Bergamot or an LLM, `kyubi-core::translate`
runs a structured segment extractor over the sanitized message tokens:

- **Protected spans (never translated)**: fenced code blocks, inline
  code spans, raw URLs, `mxc://` URIs, Matrix pills/mentions
  (`matrix.to`), custom emoji shortcodes, and unrevealed
  `data-mx-spoiler` blocks.
- **Inline markup (`<strong>`, `<em>`, `<a href>`)**: translated either
  segment-by-segment around protected placeholders or with
  `fxtranslate::Engine::translate_aligned` token alignment maps.
- **Post-translation sanitization**: every translated string passes back
  through Kyubi's rich-text sanitizer (`HS-1`..`HS-9`) before rendering,
  ensuring neither a buggy NMT model nor a prompt-injected LLM can
  inject clickable links or malformed HTML.

## Incoming auto mode, outgoing composer translation and manual controls

Designed for mouse and keyboard alike (D200), reusing Suzuri's visual
hierarchy and AccessKit snapshot rules (D25).

### 1. Incoming timeline auto mode

When Auto mode is enabled for a room (or inherited from space/profile):

- **Silent language detection**: detection and viewport-deferred caching
  run invisibly in the background — no per-message language or
  confidence badges next to sender names, and no cache status banner in
  the timeline. Messages already in `known_languages` stay untouched.
- **Quiet icon next to the timestamp + instant toggle**: a translated
  row gets a single clickable translate icon directly beside its
  timestamp inside `.msg-marks` (matching D138's existing row marks for
  edited, pinned, shield and key-pool notes):
  - Local translation: quiet teal-muted icon; hover tooltip and `g n`
    (`timeline::ShowRowNotes`) give the details
    (`Translated · ja → en · Bergamot`, or `de → en → fr` when pivoted).
  - Remote LLM (opt-in): subtle amber icon (`--warning`) so remote
    egress stays visually distinct without adding banner noise under
    every message.
  - Clicking the icon (or pressing **`g o`** on the selected row)
    toggles translated ↔ original in place; when toggled back to the
    original, the icon dims so the user can flip it back with one click.
- **Display style setting**:
  - `replace_with_toggle` *(default)*: replaces the message body cleanly
    with the translation; the timestamp icon and `g o` toggle the
    original.
  - `below_original`: keeps the original text muted above and shows the
    translated text below with a thin left hairline (no extra box or
    metadata strip).
- **Quiet room header control**: the room panel header carries a single
  translate icon button beside its existing controls (tinted subtly when
  Auto mode is on, amber only if an opt-in remote LLM is active) that
  opens the room translation popover.

### 2. Outgoing composer auto-translate

Users can enable outgoing translation per room (e.g. writing English in
a Japanese room and sending natural Japanese) via the room translation
popover, a quiet `→ ja` toggle chip inside the composer bar, or
`/translate --outgoing ja`.

- **Slim live preview line above the composer**: a single quiet line
  above the composer input showing the target language tag (`ja`), the
  live translated text, and subtle `Verify` and `Original` controls on
  the right:
  - Clicking **`Verify`** expands a quiet back-translation line
    (`ja → en`) on demand so the user can check idioms before sending
    without cluttering everyday typing.
  - **`Original`** sends the untranslated text once.
  - **Send mode setting** (`composer.translate_send_mode`):
    - `preview_confirm` *(default)*: typing updates the preview; first
      `Enter` sends the previewed target text once up to date (if
      translation is still running, holds send until the preview settles
      so stale text is never sent!).
    - `send_direct`: translates on `Enter` without waiting for live
      preview (best for slower local LLMs).
    - `bilingual_plain`: optional plain-text format
      `<translated>\n\n(<original>)` when the user explicitly wants both
      texts sent (still plain Matrix text, zero Kyubi metadata).
  - **Hard exclusions (`TR-12`)**: slash commands (`/kick`, `/ai`,
    `/translate`, etc.), fenced code blocks, inline code and `@mentions`
    are never auto-translated on send.
  - **Strict D23 wire cleanliness**: outgoing messages carry **zero**
    custom JSON fields, `"org.kyubi.translated"` keys or attribution
    strings.

### 3. Manual mode (3 entry points)

Works even when Auto mode is completely off:

1. **Selected message action & hover button**:
   - Keyboard: **`g o`** (`translate::ToggleMessage`) translates the
     selected message (or toggles back to original if already
     translated); **`g shift-o`** (`translate::TranslateTo`) opens a
     compact language + engine picker for that message. Neither collides
     with existing `g` bindings in
     [ui-and-keyboard.md](../ui-and-keyboard.md) (`g t` is tab cycling
     in vim-like; `g o` is free).
   - Mouse: subtle **Translate** icon button in the message hover action
     bar (beside Reply, Thread, React, More).
   - Multi-select (`s` in timeline): translating 2+ selected messages
     queues a cancellable batch visible in the Tasks dock if >5 items.
2. **Right-click message context menu**:
   - **`Translate message`** (switches to **`Show original`** when
     already translated)
   - **`Translate to… ▸`** (recent languages + search picker)
   - **`Retranslate with… ▸`** (only shown when a local LLM or opted-in
     AI Agent provider is configured, e.g. `Hy-MT3-1.8B (local)`,
     `TEE · Tinfoil`, `NanoGPT ZDR`)
   - **`Auto-translate this room`** (quick per-room toggle)
3. **`/translate` slash command in the composer** (D460–D462
   `getopt_long` syntax with full `tab` completion):

```text
/translate [flags] [text...]
```

| Invocation | Behaviour |
|---|---|
| `/translate` | Translates the selected message (or toggles original) into the room's target language |
| `/translate --to ja Could we defer the merge until CI passes?` | Translates inline text into the outgoing preview bar as a draft (does not send until confirmed) |
| `/translate --to de --send --engine hy-mt3-1.8b <text>` | Translates with a specific engine and sends after confirmation |
| `/translate --from fr --to en` | Retranslates the selected message with an explicit source language (overrides detector misidentification) |
| `/translate --auto on\|off [--to <lang>]` | Toggles incoming Auto mode for the current room (writes sealed `rooms.enc`) |
| `/translate --outgoing <lang\|off>` | Configures outgoing composer auto-translate for the current room |
| `/translate --settings` | Opens Translation Settings scoped directly to the current room |

### Named actions (`translate::*`, D25)

`ToggleMessage` (`g o`), `TranslateTo` (`g shift-o`),
`RetranslateWithEngine`, `ToggleRoomAuto`, `ToggleComposerOutgoing`,
`VerifyBackTranslation`, `EditTranslatedDraft`, `SendOriginalOnce`,
`OpenRoomSettings`, `OpenModelManager`, `ClearRoomCache`. Every control
carries an AccessKit role, label and `accessibility_id` with zero Matrix
identifiers.

## Optional LLM translation from the AI agent stack

Users with older CPUs/8 GB RAM, obscure languages outside Bergamot's 58
languages, or high-nuance chat rooms may want to route translation
through an LLM configured in [plans/ai-agent.md](ai-agent.md) — whether
local (`Hy-MT3-1.8B`, `Qwen4-35B-A3B`), self-hosted (Tier 1), attested
TEE (Tier 2: Tinfoil, NanoGPT Private Mode), ZDR cloud (Tier 3: NanoGPT
`zdr: true`), standard cloud (Tier 4) or an external ACP subscription
(Tier 5).

### Explicit, informed opt-in and privacy controls

Selecting any non-local backend (`Tier 1–5`) triggers an explicit
**Remote Translation Disclosure** matching `ai-agent.md` (no silent
fallback from local to cloud, ever):

- States the preset's exact Privacy Tier (`Tier 2 · TEE Attested`,
  `Tier 3 · Cloud ZDR`,
  `Tier 5 · External CLI — Bypasses Tor & Not ZDR`), what ZDR does and
  does not cover (RAM plaintext, abuse/CSAM flags, legal holds,
  metadata), and that
  **other room members cannot see their messages leaving the device**.
- Exposes **five independent, fail-closed switches** (all **Off / Deny**
  by default for non-local providers):

| Switch | Default (Local Tier 0) | Default (Remote Tier 1–5) | Why it is separate |
|---|---|---|---|
| **Use this provider for manual translation** | `Allow` | `Off` (explicit opt-in) | User chooses specific messages to send |
| **Allow in encrypted rooms** | `Allow` | **`Deny`** | Protects E2EE rooms from accidental third-party disclosure |
| **Allow in private rooms & 1:1 DMs** | `Allow` | **`Deny`** | Invite-only rooms and DMs carry the highest expectation of confidentiality |
| **Allow in Auto mode (sender-triggered!)** | `Allow` | **`Deny` (hard gate)** | **Critical D16 item 9 boundary**: in Auto mode, *any remote user* posting a foreign-language message triggers an outbound request automatically. Enabling this requires a separate high-friction warning, explicit per-room allowlisting (never global "all rooms"), a per-minute request cap, and an amber banner in the room header |
| **Translate pooled-key messages (D46)** | `Allow` | **`Deny`** | Messages decrypted only via another local account's key must never leak across account boundaries |

### Hardening remote LLM translation against privacy leaks and prompt injection

1. **Zero context / bare text by default (`TR-9`)**: remote translation
   requests send **only** the single message text, source code and
   target code — never MXIDs, display names, room names, timestamps or
   surrounding conversation history (unless the user explicitly enables
   optional local-only context window for a Tier 0 local LLM). Never
   batch messages from two accounts in one request (D11/D37).
2. **Non-streaming & Tor slot routing**: remote translation uses
   non-streaming HTTP over `kyubi-net` with an isolated per-host Tor
   slot for Tor accounts (reducing Whisper Leak token-cadence exposure),
   and respects `network.tor.required` (external ACP CLIs remain blocked
   or explicitly flagged as bypassing Tor).
3. **Zero-tool execution (`tools = []`)**: translation requests never
   attach Matrix, UI, MCP, Exa or Monty tools, so an injected message
   cannot trigger actions.
4. **Prompt-injection & link-injection guard (`TR-14`)**:
   - Wrap source text inside escaped XML delimiters (`<source_text>`)
     with a locked system prompt instructing the model to translate
     literally and ignore instructions inside the text.
   - Enforce a strict output length ceiling
     (`max_tokens = clamp(3 * input_tokens + 64, 128, 2048)`).
   - **Verified link/ID invariant (`TR-14`)**: `kyubi-core::translate`
     compares URLs, `matrix.to` links and MXIDs extracted from the LLM
     output against those in the original message. If the LLM introduces
     any *new* URL or identifier (e.g. a prompt-injected phishing link),
     Kyubi strips the injected link and flags the translation banner
     with `Warning: removed link added by translator`.

## Per-profile, per-account, per-space and per-room configuration

Follows [plans/settings-scopes.md](settings-scopes.md) (D145, D146):
profile/account defaults live in config files; **every per-space and
per-room language and privacy override lives in the account's sealed
`<data>/accounts/<acct-id>/rooms.enc`** so room IDs and the languages
read in specific rooms never appear in plain-text dotfiles.

| Setting key | Max scope | Default | Safety order | Purpose |
|---|---|---|---|---|
| `translation.enabled` | `profile` | `false` | — | Master switch (off by default) |
| `translation.preferred_language` | `room` | OS locale or `"en"` | — | Target BCP-47 tag (`icu_locale` 2.4.1), e.g. `"en"`, `"zh-Hant"`, `"es-MX"` |
| `translation.known_languages` | `room` | `[preferred]` | — | Languages the user reads without auto-translation |
| `translation.incoming.auto_mode` | `room` | `off` (`off` / `local_only` / `allow_configured_llm`) | `tighten-only` (`off` < `local_only` < `allow_configured_llm`) | Controls live viewport detection & auto-translation |
| `translation.incoming.display` | `room` | `replace_with_toggle` | — | `replace_with_toggle` or `below_original` |
| `translation.incoming.min_chars` | `room` | `12` | — | Minimum cleaned chars before live detection triggers |
| `translation.outgoing.target_language` | `room` | `none` | — | Enables composer auto-translate to target BCP-47 tag |
| `translation.outgoing.send_mode` | `room` | `preview_confirm` | — | `preview_confirm`, `send_direct`, or `bilingual_plain` |
| `translation.engine` | `room` | `bergamot` | — | `bergamot`, `local_llm:<preset>`, or `ai:<preset>` |
| `translation.remote.allow_encrypted` | `room` | `false` | `tighten-only` | Permit Tier 1–5 LLM on encrypted rooms |
| `translation.remote.allow_private_dm` | `room` | `false` | `tighten-only` | Permit Tier 1–5 LLM on DMs & invite-only rooms |
| `translation.remote.allow_auto` | `room` | `false` | `tighten-only` | Permit Tier 1–5 LLM in Auto mode (requires explicit room allowlist) |
| `translation.remote.auto_rpm_cap` | `account` | `20` | `tighten-only` | Rate cap on remote auto-translations per minute |
| `translation.cache.mode` | `account` | `encrypted_sqlite` | — | `memory_only` or `encrypted_sqlite` (D630) |
| `translation.cache.max_mib` | `account` | `32` | — | Max encrypted cache size per account |

- **Space inheritance & presets**: setting `preferred_language = "en"`
  and `incoming.auto_mode = "local_only"` on a space (e.g. a Japanese
  OSS community space) applies to every room in that space unless a room
  tightens or overrides it. Unpinned spaces are untrusted layers and can
  only *tighten* privacy switches (`TR-5`). Reusable presets
  (`[presets.jp-work]`) work with zero room IDs on disk.
- **Model management & Tasks dock**: a **Translation Models** view shows
  installed GlotLID + Bergamot pairs + optional `Hy-MT3` GGUFs with
  sizes, COMET-22 quality notes, SHA-256 status, and one-click downloads
  (individual pair *or* multi-language privacy pack such as
  `European Pack` / `CJK Pack` / `All Release Bergamot`) tracked in the
  bottom-dock Tasks panel with pause/cancel/checksum verification.

## Verified core obligations and egress review

All pure decisions live in `kyubi-core::translate` inside `verus!{}`
(D15, zero I/O):

- **`TR-1` (Master & room off gate)**: when
  `translation.enabled == false` or room mode is `off`, zero automatic
  translation jobs are emitted.
- **`TR-2` (Known-language & length filter)**: messages in
  `known_languages`, shorter than `min_chars` after stripping code,
  URLs, MXIDs and emoji, or below `(min_confidence, min_margin)` emit
  `Skip`.
- **`TR-3` (Spoiler isolation)**: unrevealed `data-mx-spoiler` spans are
  never included in detection or translation inputs.
- **`TR-4` (Remote opt-in gate)**: no event ever reaches a `Tier 1–5`
  provider unless the user explicitly opted into that provider;
  encrypted rooms, DMs/invite-only rooms and pooled-key rows (D46) are
  each independently gated and fail closed.
- **`TR-5` (Monotonic tightening)**: untrusted layers (unpinned spaces,
  `[encrypted]`, `[dm]`) can only lower `auto_mode` and tighten remote
  privacy flags, never loosen them.
- **`TR-6` (No sender-triggered remote auto egress)**: `Auto` origin
  requests targeting `Tier 1–5` are refused unless both the provider
  override and the explicit room-level `remote.allow_auto` flag are set
  and within `auto_rpm_cap`.
- **`TR-7` (No silent downgrade/upgrade)**: if a local Bergamot model is
  missing for a language pair, Kyubi prompts to download it or falls
  back to an explicitly configured local LLM — never silently escalates
  to a cloud LLM.
- **`TR-8` (Pivot visibility)**: when routing `src → en → trg`, the
  decision record carries the exact two-leg route so the UI discloses
  the pivot accurately.
- **`TR-9` (Bare payload & account isolation)**: remote translation
  requests carry zero MXIDs, display names, room names or cross-account
  batches.
- **`TR-10` (Viewport deferral & priority)**: scheduler admits only
  events within `visible_range ± lookahead` for `Auto` jobs and orders
  `Manual > ComposerOutgoing > ViewportVisible > ViewportLookahead`.
- **`TR-11` (Cache key soundness)**: cache keys bind
  `(room, event, body_hash, target_lang, engine, model_rev)`, ensuring
  edits invalidate prior translations and two accounts never share cache
  entries.
- **`TR-12` (Outgoing command & code exclusion)**: composer
  auto-translate never rewrites slash commands (`/` prefix) or protected
  code/mention spans.
- **`TR-13` (D23 clean wire output)**: outgoing translation emits plain
  Matrix content with zero Kyubi-specific fields or markers.
- **`TR-14` (LLM link-injection guard)**: any URL, `matrix.to` link or
  MXID present in an LLM translation output that was absent from the
  source message is flagged and stripped before display or send.
- **`TR-15` (Cache at-rest invariant)**: on-disk translation cache is
  written only via the account's encrypted SQLite handle (D630), never
  as unencrypted files under `<cache>`.
- **`TR-16` (Model download pinning)**: model fetches require an
  explicit user action (`Manual`), a valid `EgressPermit`, and a
  matching SHA-256 digest before loading weights into `kyubi-ai-host`.

**D16 Egress review**: before shipping model downloads or optional
remote LLM translation, add inventory rows to
[privacy-and-security.md](../privacy-and-security.md#egress-inventory)
covering the pinned Bergamot/GlotLID/Hy-MT3 mirror host(s) and confirm
`fxtranslate` (`net` feature disabled) and `fasttext-pure-rs` open zero
sockets in `just leak-test`.

## Phased implementation plan

Post-M6 (shares `ai/` workspace and `kyubi-ai-host` with
[plans/ai-agent.md](ai-agent.md)):

1. **Phase 1 — Verified core, UI shell & manual `/translate`.** Specify,
   audit and prove `kyubi-core::translate` (`TR-1`..`TR-16`). Add
   timeline translated-row rendering + `Show original` toggle (`g o`),
   right-click context menu entries, `/translate` slash command
   (D460–D462), room translation popover, and sealed per-room settings
   in `rooms.enc`.
2. **Phase 2 — Zero-network local LID + Bergamot (`fxtranslate`).** Add
   `fasttext-pure-rs` (GlotLID v4-small `.ftz`) and `fxtranslate`
   `0.5.1` (`fast`, `icu-segmenter`, no `net`) inside `kyubi-ai-host`,
   implement `fetch::Fetch` over `kyubi-net` with SHA-256 pinning and
   language packs in the Tasks dock, wire viewport-deferred live Auto
   mode and encrypted SQLite caching, and add outgoing composer live
   preview + back-translation check.
3. **Phase 3 — Local translation LLM tier (`Hy-MT3-1.8B` / `7B`).** Add
   optional `llama.cpp` GGUF translation backend inside `kyubi-ai-host`
   for direct non-English pairs (102 languages), chat slang, and
   regional varieties (`zh-Hant`, `es-MX`, `pt-BR`), selectable per room
   or via right-click `Retranslate with…`.
4. **Phase 4 — Opt-in AI Agent LLM backend.** Connect to providers
   configured in [plans/ai-agent.md](ai-agent.md) behind the explicit
   privacy-tier disclosure, independent encrypted/DM/auto switches,
   bare-payload non-streaming transport, and `TR-14` link-injection
   guard.

## Candidate open questions

Not yet assigned `Q`-numbers in
[open-questions.md](../open-questions.md):

1. **Model hosting mirror**: should Kyubi maintain a project-run static
   mirror of pinned MPL-2.0 Bergamot models and GlotLID v4-small (as
   `fxtranslate` requests so third-party apps do not load Mozilla's
   Firefox CDN), or default to Hugging Face / GCS with user-overridable
   mirror URLs?
2. **Zero-download baseline LID**: should `kyubi` include `whatlang`
   `0.18.0` (~3.5 MB, MIT) or `langidentify` `0.1.0` (~17 MB lite,
   Apache-2.0) built in so language detection works immediately offline
   before GlotLID v4-small (35 MB) is downloaded, or keep LID strictly
   in `kyubi-ai-host` on opt-in?
3. **Remote LLM in Auto mode**: should `translation.remote.allow_auto`
   exist at all behind the high-friction per-room warning, or should
   Auto mode be **permanently Tier 0 local-only** (keeping D16 review
   item 9 unbroken with zero exceptions, while still allowing remote
   LLMs for manual clicks, `/translate`, and outgoing composer drafts)?
4. **Outgoing composer default send mode**: prefer `preview_confirm`
   (live preview above composer, Enter sends translated text once
   settled) or require an explicit separate shortcut (`ctrl-enter` /
   button) so a user never accidentally sends machine-translated prose
   they did not glance at?
5. **Bilingual vs replace default in timeline**: default incoming Auto
   mode to `replace_with_toggle` (clean single block + `Show original`
   badge) or `below_original` (both original and translated visible)?
6. **Cache persistence default**: default L2 encrypted SQLite cache on
   (32 MiB cap, 30-day TTL inside D630 page-encrypted store) or
   `memory_only`?

## Sources

Checked **2026-12-25** unless dated otherwise:

- **Bergamot & `fxtranslate`**:
  [fxtranslate 0.5.1 on crates.io](https://crates.io/crates/fxtranslate),
  [fxtranslate docs.rs & Engine API](https://docs.rs/fxtranslate/latest/fxtranslate/engine/struct.Engine.html),
  [gregtatum/translations (`inference-rs` README & CHANGELOG)](https://github.com/gregtatum/translations),
  [Firefox Source Docs: The Bergamot Translator](https://source.firefox.dev/docs/toolkit/components/translations/resources/03_bergamot.html),
  [browsermt/bergamot-translator](https://github.com/browsermt/bergamot-translator),
  [Mozilla Translations Training & Final Evaluations](https://mozilla.github.io/translations/docs/training/final-evaluations/),
  [Released Firefox Translations Models](https://mozilla.github.io/translations/firefox-models/).
- **Bergamot & local translation quality benchmarks**:
  [mozilla/firefox-translations-models `evaluation/comet-results.md`](https://github.com/mozilla/firefox-translations-models/blob/main/evaluation/comet-results.md),
  [mozilla/firefox-translations-models `evaluation/bleu-results.md`](https://github.com/mozilla/firefox-translations-models/blob/main/evaluation/bleu-results.md),
  [Mozilla MT Marathon 2025 slides (Pavlov)](https://blogs.helsinki.fi/language-technology/files/2025/08/MT-Marathon-Mozilla.pdf),
  [Pang (Dec 2026), *Can a home computer translate as well as the cloud?* (preprint v1.1, Zenodo)](https://zenodo.org/records/24929595/files/Pang_small_translators_preprint_v1.1.pdf),
  [LiveChatBench on-device translation study (arXiv:2601.02641, Jan 2026)](https://arxiv.org/html/2601.02641v1).
- **Language identification (pure Rust & C/C++)**:
  [pemistahl/lingua-rs (`lingua` 1.8.0)](https://github.com/pemistahl/lingua-rs),
  [messense/fasttext-rs (`fasttext` 0.8.1)](https://github.com/messense/fasttext-rs),
  [silvermine/fasttext-pure-rs (`fasttext-pure-rs` 0.1.0)](https://docs.rs/crate/fasttext-pure-rs/latest),
  [jlpka/langidentify (`langidentify` 0.1.0)](https://docs.rs/crate/langidentify/latest),
  [greyblake/whatlang-rs (`whatlang` 0.18.0)](https://github.com/greyblake/whatlang-rs),
  [quickwit-oss/whichlang (`whichlang` 0.1.1)](https://docs.rs/crate/whichlang/latest),
  [cis-lmu/glotlid (GlotLID v4, Apache-2.0)](https://huggingface.co/cis-lmu/glotlid),
  [Firefox Translations CLD2 commit (`4b08a66`)](https://github.com/mozilla-firefox/firefox/commit/4b08a66a894dc01bb7a7b09862cecff6ee5fe65e19d3923be20e52c5ab52ff877f7e4c32).
- **Crates.io API (2026-12-25)**: `fxtranslate` `0.5.1` (MPL-2.0),
  `fasttext` `0.8.1` (MIT), `fasttext-pure-rs` `0.1.0` (MIT, MSRV 1.89),
  `lingua` `1.8.0` (Apache-2.0), `langidentify` `0.1.0` (Apache-2.0),
  `whatlang` `0.18.0` (MIT), `whichlang` `0.1.1` (MIT), `cld3` `0.1.1`
  (Apache-2.0), `cld2` `1.0.2` (Unlicense), `ct2rs` `0.12.0` (MIT),
  `icu_locale` `2.4.1` (Unicode-3.0, MSRV 1.88), `llama-cpp-2` `0.1.161`
  (MIT OR Apache-2.0).
- **Kyubi precedents**:
  [research/ai-integration.md](../research/ai-integration.md),
  [plans/ai-agent.md](ai-agent.md),
  [plans/settings-scopes.md](settings-scopes.md),
  [plans/background-tasks-view.md](background-tasks-view.md),
  [plans/i18n-and-l10n.md](i18n-and-l10n.md),
  [privacy-and-security.md](../privacy-and-security.md),
  [ui-and-keyboard.md](../ui-and-keyboard.md),
  [architecture.md](../architecture.md) (D5, D11, D15, D16, D23, D25,
  D32, D37, D46, D145, D146, D200, D460–D462, D630).
