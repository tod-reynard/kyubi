# LaTeX math, `merman` as a WASM plugin, and no-JIT plugin sandboxing

Researched on **2026-12-29** to inform
[plans/latex-math.md](../plans/latex-math.md),
[plans/merman-plugin.md](../plans/merman-plugin.md), and the 2026-12-29
revision of [plans/plugin-system.md](../plans/plugin-system.md). Kyubi's
workspace was inspected at commit `5fe575087` against `Cargo.lock`
(`gpui 0.3.0`, `resvg 0.49.0`, `usvg 0.49.0`, `tiny-skia 0.12.0`,
`skrifa 0.40.0`/`0.44.0`, `ttf-parser 0.25.1`, `comrak 1.4.0`),
`deny.toml`, `crates/kyubi-decoder`,
`crates/kyubi-core/src/rich_text.rs`, and
`crates/kyubi-ui/src/workspace/{rich_rows.rs,text_select.rs}`. External
crates, advisories, and Matrix specification sections were checked on
**2026-12-29** against crates.io, GitHub, RustSec, and
`spec.matrix.org`.

This record extends (and does not edit) the frozen
[2026-12-25-svg-and-mermaid.md](2026-12-25-svg-and-mermaid.md)
measurements.

## Contents

- [1. Matrix `data-mx-maths` specification (v1.11 / MSC2191)](#1-matrix-data-mx-maths-specification-v111--msc2191)
- [2. Pure-Rust LaTeX math renderers (no TeX compiler, no JS)](#2-pure-rust-latex-math-renderers-no-tex-compiler-no-js)
  - [2.1 Crate survey (2026-12-29)](#21-crate-survey-2026-12-29)
  - [2.2 Security, DoS, and licence findings](#22-security-dos-and-licence-findings)
- [3. Outgoing HTML fallback approximations](#3-outgoing-html-fallback-approximations)
- [4. Text selection of rendered math in GPUI (`kyubi-ui`)](#4-text-selection-of-rendered-math-in-gpui-kyubi-ui)
- [5. `merman` as a WASM plugin: size, latency, and no-JIT hardening](#5-merman-as-a-wasm-plugin-size-latency-and-no-jit-hardening)
  - [5.1 Upstream WASM size and latency measurements](#51-upstream-wasm-size-and-latency-measurements)
  - [5.2 JIT vs. zero-JIT interpreter in `kyubi-plugin-host`](#52-jit-vs-zero-jit-interpreter-in-kyubi-plugin-host)
  - [5.3 Per-`(plugin, active profile)` workers under D134](#53-per-plugin-active-profile-workers-under-d134)
- [6. Dividing line: built-in vs. plugin](#6-dividing-line-built-in-vs-plugin)
- [7. Sources](#7-sources)

## 1. Matrix `data-mx-maths` specification (v1.11 / MSC2191)

Standardized in Matrix **v1.11** (released 2024-06-20, from
[MSC2191](https://github.com/matrix-org/matrix-spec-proposals/pull/2191),
PR #1816) and unchanged in the latest Client-Server API
([Mathematical messages](https://spec.matrix.org/latest/client-server-api/#mathematical-messages),
checked 2026-12-29):

- **Transport.** Carried inside `formatted_body`
  (`format: "org.matrix.custom.html"`), valid on any `msgtype` that
  supports `org.matrix.custom.html` (`m.text`, `m.emote`, `m.notice`,
  and media captions).
- **Carrier elements.** Only `<span data-mx-maths="...">` (inline math)
  and `<div data-mx-maths="...">` (block / display math).
- **Attribute value.** Raw LaTeX math-mode source **without** outer `$`,
  `$$`, `\(...\)`, or `\[...\]` delimiters; normal HTML attribute
  escaping applies (`&lt;`, `&amp;`, `&quot;` decode to `<`, `&`, `"`).
- **Fallback content.** The element's inner HTML is the fallback for
  clients that do not render math or fail on unsupported commands
  (commonly `<code>...</code>`, an HTML approximation such as
  `sin(<i>x</i>)=<sup><i>a</i></sup>/<sub><i>b</i></sub>`, raw text, or
  an `mxc://` `<img>`). Plain-text `body` should include a textual
  representation.
- **Command subset and security guidance.** The spec deliberately avoids
  fixing a closed grammar: clients **SHOULD** aim to support basic
  LaTeX2e and TeX math commands (excluding security-risky ones such as
  macro definitions), **SHOULD** fall back to the tag contents on syntax
  they cannot render, should prefer an allowlist of known-good commands
  over a denylist, should bound recursion, and should never invoke an
  unsandboxed TeX compiler.

Kyubi's design allowlist in
[ui-and-keyboard.md](../ui-and-keyboard.md#rich-text-formatted_body-to-kyubis-span-model)
already lists `data-mx-maths` on `span` and `div`, while the verified
sanitizer (`kyubi_core::rich_text::sanitize`, component 16) currently
drops the attribute and keeps the fallback content
([verification.md](../verification.md#16-rich-text-sanitizer)).

## 2. Pure-Rust LaTeX math renderers (no TeX compiler, no JS)

A TeX distribution (`pdflatex`, `tectonic`) brings a Turing-complete
macro engine with filesystem primitives and a large texmf tree; MathJax
and KaTeX bring a JS engine and browser DOM/CSS surface. A pure-Rust
math-mode layout engine parses only math grammar, reads OpenType `MATH`
or KaTeX font metrics, and outputs a display list, SVG, or raster pixels
with zero filesystem, network, subprocess, or script surface.

### 2.1 Crate survey (2026-12-29)

All versions, dates, licences, and dependencies below were checked
against crates.io / docs.rs / GitHub on **2026-12-29**; none of these
crates has been compiled, benchmarked, or fuzzed inside Kyubi yet.

| Crate / family | Version & date | Declared licence (notice caveats) | Output | Dependencies & MSRV | Suitability for Kyubi |
|---|---|---|---|---|---|
| **[RaTeX](https://github.com/erweixin/RaTeX)** (`ratex-parser`, `ratex-layout`, `ratex-render`, `ratex-svg`, `ratex-katex-fonts`) | `0.1.16` (2026-11-16); ~743k total dl on `ratex-parser`, 56 dependents | `MIT` (bundles KaTeX TTF fonts when `embed-fonts` is enabled) | `DisplayList`, PNG (`tiny-skia`), SVG, PDF | `default` enables `mhchem` (`regex`, `fancy-regex`); disabling `mhchem` drops both. `ratex-render` uses `ab_glyph`, `tiny-skia ^0.11`, `ttf-parser ^0.25` | **Leading candidate** for a fuzz/size spike: >99.5% KaTeX syntax coverage, explicit untrusted-input resource limits, MIT licence, renderer-agnostic `DisplayList` |
| **[latex-rust](https://github.com/jscarr64/latex-rust)** | `4.0.2` (2026-12-27); ~84k total dl, 12 dependents | `MIT OR Apache-2.0` in Cargo manifest, **but** `NOTICE` embeds STIX Two Math 2.13 (`OFL-1.1`) and `data/dvipsnames.tsv` (**`LPPL-1.3c` or later**) | SVG, PNG (`tiny-skia`), `egui` shapes | Minimal deps (`skrifa =0.39.0`; optional `tiny-skia ^0.11`); dropped `ttf-parser` over `RUSTSEC-2026-0192`. MSRV `1.99` | Strong architecture (exact-rational `Dim` layout, tiny dep tree), **blocked on D21/D27 licence check** until `LPPL-1.3c` `dvipsnames.tsv` is confirmed removable/feature-gated upstream; also rapid major-version churn (`1.x` -> `4.x` in 4 months) |
| **`math-core`** / **`pulldown-latex`** | `0.9.1` (2026-12-09) / `0.8.0` (2026-07-28); ~123k dl each | `MIT` | MathML Core XML | Pure Rust | Great zero-JS option in browsers, not usable in GPUI without a MathML layout engine |
| **`mitex`** + **`typst`** | `typst 0.15.1` (2026-07-17) | `Apache-2.0` | Typst frames, SVG, PNG | Full Typst document compiler and scripting runtime | Too heavy and exposes a general scripting language; violates the math-only attack-surface goal |
| **`mathrax`** / **`mathwright`** | `0.1.0` (2026-12-09) / `0.3.0` (2026-12-21); <20 dl | `MIT` / `MIT OR Apache-2.0` | OpenType `MATH` display list / SVG | `ttf-parser` / early-stage | Too immature for D842 |

### 2.2 Security, DoS, and licence findings

1. **Remaining attack surface is DoS, stack overflow, and rasterizer
   panics.**
   - Deep nesting in a recursive parser or layout engine aborts a Rust
     process past `catch_unwind`. `latex-rust < 1.0.5` suffered this
     (`RUSTSEC-2026-0311`, 2026-09-28; fixed by capping nesting at 32
     levels, requiring ~512 KiB stack in release and up to ~4 MiB in
     debug). `latex-rust 4.0.2` (2026-12-27) also fixed quadratic macro
     expansion introduced in `4.0.0`.
   - `ratex-parser 0.1.16` enforces explicit limits in `stack_safety.rs`
     (`MAX_INPUT_DEPTH = 32`, `MAX_LAYOUT_WORK = 65_536`), validates
     expanded work for `\pmb`, `\edef`/`\xdef`, padded `Array`/`CD`
     cells, and rules, and provides `ratex_layout::validate_layout`
     before building a `DisplayList`. `ratex-render 0.1.15+` bounds
     dashed-line work and rejects oversized PNG dimensions.
   - Both raster paths use `tiny-skia`, which can panic or double-panic
     on hostile paths
     ([2026-12-25-svg-and-mermaid.md](2026-12-25-svg-and-mermaid.md)).
     Running math layout and rasterization inside Kyubi's confined
     `kyubi-decoder` process
     ([D841, D850](../architecture.md#decision-records)) with a short
     timeout and pixel cap contains stack overflows, OOMs, and
     `tiny-skia` aborts to a disposable worker, falling back to the
     message's HTML fallback.
   - **Never feed generated SVG into GPUI's in-process SVG loader**,
     which keeps `usvg`'s default filesystem image resolver
     ([2026-12-25-svg-and-mermaid.md](2026-12-25-svg-and-mermaid.md)).
     Either rasterize to RGBA pixels inside `kyubi-decoder` or paint a
     validated flat `DisplayList` directly.
2. **Licence catches (`D21`, `D27`).**
   - `latex-rust`'s `NOTICE` states that `data/dvipsnames.tsv` remains
     under **LPPL-1.3c or later** (derived from `drivers.dtx`). FSF
     classifies LPPL-1.3c as free software **incompatible with the GPL**
     due to its filename-change restriction on modified files. Because
     `latex-rust`'s `Cargo.toml` declares only `MIT OR Apache-2.0`,
     `cargo-deny` would not flag this automatically. Do not adopt
     `latex-rust` for a GPL-3.0-or-later binary unless upstream removes
     or feature-gates `dvipsnames.tsv` (or a clean-room table replaces
     it).
   - `latex-rust` also embeds STIX Two Math 2.13 (`OFL-1.1`), and
     `ratex-katex-fonts` embeds the KaTeX fonts (OFL-1.1 / MIT; exact
     per-font notices must be audited in `ratex-katex-fonts` before
     bundling).
3. **`ttf-parser` advisory (`RUSTSEC-2026-0192`).**
   - Issued 2026-06-28 as informational `unmaintained` (recommending
     `skrifa`). `Cargo.lock` already carries `ttf-parser 0.25.1` via
     `usvg 0.49.0`, so `ratex-render` using `ttf-parser ^0.25` does not
     introduce a new vulnerability, though it adds another consumer of
     an unmaintained crate. Using `ratex-parser` + `ratex-layout` +
     `ratex-svg` (rasterized by `kyubi-decoder`'s `resvg`) or checking
     whether `RaTeX` migrates to `skrifa` avoids extra `ttf-parser`
     coupling.
   - `ratex-render` also pins `tiny-skia ^0.11`, while `Cargo.lock`
     currently locks `tiny-skia 0.12.0` (a duplicate minor version
     warning under `deny.toml`).

## 3. Outgoing HTML fallback approximations

Under [D180](../architecture.md#decision-records), Kyubi builds every
outgoing `formatted_body` exclusively from what
`kyubi_core::rich_text::sanitize` keeps, within a 44 KiB JSON budget and
4,096 spans.

Walking a parsed LaTeX math AST (from the bundled parser or a small
verified subset in `kyubi-core`) can produce readable Matrix-safe HTML
fallbacks using only allowed tags (`<i>`, `<b>`, `<sup>`, `<sub>`,
`<code>`) and Unicode math characters:

- **Translates cleanly:** Greek letters (`α`, `π`), operators and
  relations (`≤`, `≠`, `∈`, `∑`, `∫`, `∞`, `→`, `×`, `·`), math
  alphabets (`ℝ`), upright named operators (`\sin`, `\lim`) vs.
  italicized variables (`<i>x</i>`), scripts (`<i>x</i><sup>2</sup>`,
  `∑<sub><i>i</i>=0</sub><sup><i>n</i></sup>`), flat fractions
  (`<sup><i>a</i></sup>⁄<sub><i>b</i></sub>` or `/`), and simple roots
  (`√(<i>x</i> + 1)`, `<sup>3</sup>√<i>x</i>`).
- **Degrades badly and should fall back to `<code>raw latex</code>`
  (inline) or `<pre><code>raw latex</code></pre>` (block):** nested
  fractions, multi-column `matrix`/`align`/`cases` environments,
  combining overlines/underbraces, and unknown commands. A garbled
  `<sup>`/`<sub>` approximation is worse for a non-math client than raw
  LaTeX.
- **Wire-fingerprint tradeoff (`D23`).** Element Web, Element Android,
  and Cinny emit `<code>...</code>` (or raw text) as their fallback.
  HTML approximations use standard spec tags (and match the spec's own
  example), so they do not name Kyubi, but they are a stylistic tell
  compared to Element's output. This should be a conscious choice (or a
  setting, defaulting either to `<code>` for Element parity or two-tier
  HTML approximation).

## 4. Text selection of rendered math in GPUI (`kyubi-ui`)

Inspected in
[crates/kyubi-ui/src/workspace/text_select.rs](../../crates/kyubi-ui/src/workspace/text_select.rs)
and
[crates/kyubi-ui/src/workspace/rich_rows.rs](../../crates/kyubi-ui/src/workspace/rich_rows.rs):

- **How selection works today.** Every text block registers a
  `gpui_base::TextSelectionHandle` in reading order (`document_order`)
  with a `Said` closure (`Fn(&Range<usize>) -> String`) that maps
  selected byte ranges to the copied string. Custom emoji
  (`InlinePicture`) occupy a `PLACE` sentinel in `StyledText` and copy
  as `:name:`; masked spoilers copy as `(spoiler)`. Keyboard users
  select arbitrary substrings in `timeline::SelectText`
  (`text_dialog.rs`).
- **Whole-formula atomic selection is straightforward.**
  - Block math (`<div data-mx-maths>`) registers a `TextSelectionHandle`
    in `document_order` over its painted bounds whose `copy_with`
    returns the LaTeX source (and draws a selection wash when picked).
  - Inline math (`<span data-mx-maths>`) participates in drag selection
    either by reserving space in `StyledText` with a `Said` mapping (as
    `InlinePicture` does) or by splitting inline paragraphs into ordered
    text chunks + inline formula elements sharing `document_order`.
    Either copies surrounding prose with the LaTeX source intact.
- **Sub-formula selection is high cost and low value.** Raster pixels
  from `kyubi-decoder` have no glyphs to hit-test, and even a painted
  vector `DisplayList` does not fit `TextSelectionRun`'s 1D `TextLayout`
  model. Building 2D hit-testing and AST-to-text slicing for fractions,
  matrices, and stacked limits is complex and prone to garbled partial
  copies (even MathJax/KaTeX struggle with it). Atomic whole-formula
  selection plus a "Copy LaTeX" / "Show source" action and
  `timeline::SelectText` covers the practical need cleanly.

## 5. `merman` as a WASM plugin: size, latency, and no-JIT hardening

On 2026-12-25,
[2026-12-25-svg-and-mermaid.md](2026-12-25-svg-and-mermaid.md) tested
`merman 0.13.1` natively and [D930](../architecture.md#decision-records)
kept Mermaid out of the core binary because `merman` added **27–41 MB**
to a release test binary, had ~1M lines (with tests) maintained by one
author (`Latias94`, weekly releases), forked `usvg`/`resvg`, and
panicked 5 times in `tiny-skia` across 50,000 fuzzed inputs (though all
14 hostile diagrams completed or errored within 1.8 s and 6 ordinary
diagrams drew in 7–11 ms).

`merman 0.14.0` was published on **2026-12-25** (`MIT OR Apache-2.0` on
default features since `0.13.0`; EPL-2.0 ELK layout is opt-in only via
`layout-elk` / `layout-mermaid-legacy`).

### 5.1 Upstream WASM size and latency measurements

Checked on **2026-12-29** in upstream `merman` benchmarks
([PR #621](https://github.com/Latias94/merman/pull/621),
[PR #622](https://github.com/Latias94/merman/pull/622),
[PR #631](https://github.com/Latias94/merman/pull/631), and
[`SCENARIO_TIERS.md`](https://github.com/Latias94/merman/blob/v0.12.1/docs/integrations/SCENARIO_TIERS.md);
measured by upstream, not yet reproduced in Kyubi):

- **Artifact size (WASM):** full stripped WASM (`T5c`, all families) is
  **22.1 MiB** stripped (**6.2 MiB** Brotli); `typst-wasm` stripped is
  **13.8 MiB** (`PR #631`); single-family slim WASM builds are
  **2.86 MiB** stripped for flowchart and **1.78 MiB** for sequence.
- **Native vs. WASM (JIT, V8/Node):**
  - `flowchart-128` (`DrawListBin`): **1.66 ms** native N-API vs.
    **4.22 ms** Node-WASM (~2.5×).
  - `sequence-128` (`DrawListBin`): **1.34 ms** native N-API vs.
    **2.67 ms** Node-WASM (~2.0×).
  - `flowchart-20` (SVG): **0.12–0.23 ms** native warm vs.
    **0.57–2.27 ms** WASM warm.
  - Cold-starting the full 22 MiB WASM module in a fresh process took
    **156–179 ms** (vs. **5–7 ms** native).
- **SVG layout vs. PNG rasterization split:** Native `T3b` (`auto-svg`)
  took **0.145 ms** (`flowchart-20`), **0.189 ms** (`sequence-50`), and
  **1.090 ms** (`flowchart-200`), whereas native `T4` (`direct-png`) for
  `flowchart-20` took **8.664 ms**. Most of the 7–11 ms observed on
  2026-12-25 was PNG rasterization, not Mermaid parsing and layout.

**Implication:** If a `merman` WASM plugin emits **SVG only** (no
`merman-resvg`, no bundled fonts) and hands that SVG to Kyubi's existing
native `kyubi-decoder` `resvg` worker (D930: 2 s timeout, refusing image
resolver, Kyubi's fonts, host pixel caps), the WASM plugin runs only the
0.15–1.1 ms layout step. Even under a
**10–40× slower zero-JIT interpreter**, typical 20–50-node diagrams land
around **3–10 ms** and 200-node diagrams around **20–50 ms**—with no JIT
compilation stall on startup.

### 5.2 JIT vs. zero-JIT interpreter in `kyubi-plugin-host`

Hardened browsers (Vanadium, Tor Browser on "Safer") disable JIT
compilers because optimizing JITs add compiler-bug exploit primitives
and require runtime `PROT_EXEC` transitions that defeat OS dynamic-code
protections.

- **How Kyubi's threat model differs from a browser:** Matrix messages
  are *data* passed to a SHA-256-pinned `.wasm` module the user
  installed, not remote attacker-supplied bytecode fetched from a web
  page.
- **Where the JIT risk still applies in Kyubi:**
  1. A malicious or compromised third-party plugin *does* supply
     attacker-controlled Wasm bytecode to the compiler.
  2. Any runtime JIT requires dynamic executable memory, forcing
     `kyubi-plugin-host` to give up
     **Windows Arbitrary Code Guard (ACG)**
     (`ProcessDynamicCodePolicy`), Linux `seccomp` blocking `PROT_EXEC`,
     and macOS hardened-runtime no-JIT on a process that handles
     decrypted room content.

Checked on **2026-12-29** for the two Rust Wasm runtimes:

| Runtime | Version & date | Execution model | Component Model / WIT | `PROT_EXEC` / ACG | Binary & licence cost |
|---|---|---|---|---|---|
| **`wasmi`** | `2.0.5` (2026-12-02; `2.0` released 2026-09-01, ~2.2× faster than `1.0`) | Pure-Rust register interpreter, deterministic fuel | Core Wasm (no full Wasmtime Component Model stack) | **Zero `PROT_EXEC`**, full ACG | Small, pure Rust, `MIT OR Apache-2.0` |
| **`wasmtime` (Pulley default)** | `52.0.0` (2026-12-20; `pulley` feature explicit since `52.0.0`) | Switch-threaded bytecode interpreter (~5–15× slower than native, ~10× typical) | **Full** Component Model + WIT (`map<K, V>`, etc.) | **Zero `PROT_EXEC`** at runtime, full ACG. *Note:* Pulley bytecode is still compiled via Cranelift unless AOT-precompiled at install time | Pulls Cranelift (~10–20 MB in helper binary) unless runtime helper is AOT-only; `Apache-2.0 WITH LLVM-exception` (needs `deny.toml` / D27 entry) |
| **`wasmtime` (Cranelift JIT, opt-in)** | `52.0.0` | Native machine code (~1.5–3× native) | Same WIT host | **Requires `PROT_EXEC`** (breaks ACG in that worker) | Same binary as Pulley if both enabled; only useful as a per-plugin opt-in in a separate non-ACG worker |

Supporting **no-JIT by default + optional per-plugin JIT opt-in** is
cheap in code if the host uses `wasmtime` (same WIT ABI, toggling
`Config::target("pulley64")` vs. native host target, spawning separate
worker processes so JIT opt-in never relaxes ACG for interpreted
plugins), and expensive if mixing `wasmi` and `wasmtime` (two engines,
two ABIs, doubled test matrix).

### 5.3 Per-`(plugin, active profile)` workers under D134

[plans/plugin-system.md](../plans/plugin-system.md) was originally
written on **2026-12-08**, two weeks before
[D134](../architecture.md#decision-records) (2026-12-22) established
**profiles** as the hard anti-linkage boundary (accounts that must not
be linked live in separate profiles; accounts in one profile already
share the workspace, `ProfileIds`, search index, and `KeyPoolPermit`).

Running **one worker process per `(plugin, active profile)`** (spawned
lazily on first use and exited after idle timeout):

- isolates plugins from each other (one plugin's OOM, panic, or VM bug
  cannot read another plugin's memory or storage);
- isolates profiles strictly at the OS process boundary (D134);
- applies exact OS lockdown per plugin (e.g., ACG / no-`PROT_EXEC` on
  every no-JIT plugin, separate worker if a plugin ever opts into JIT);
- avoids `accounts × plugins` process multiplication while still
  enforcing per-account and per-room capability grants and per-account
  `kyubi-net` / Tor routing inside `kyubi-core::plugin`;
- resets the Wasm `Store` between calls for stateless transform plugins
  like `merman` so no state leaks between rooms or accounts in the same
  profile.

## 6. Dividing line: built-in vs. plugin

| Feature | In Matrix spec? | Extra binary / dep cost | Inline text flow / composer coupling? | Recommended home |
|---|---|---|---|---|
| **SVG attachments** | Standard `m.image` | Already paid (`D930`, 5.4 MB in `kyubi-decoder`) | No | **Built-in** (`kyubi-decoder`, D930) |
| **` ```svg ` code blocks** | No (Markdown) | **0** (reuses `D930` `kyubi-decoder` path) | No (click-to-preview on code block header) | **Built-in** (on-demand preview; keeps source readable by default) |
| **LaTeX math (`data-mx-maths`)** | **Yes** (v1.11 / MSC2191) | Small (a few MB + math font, pending fuzz/size check) | **Yes** (inline `<span>` baseline flow, selection, composer `D180`) | **Built-in** (`kyubi-decoder`, after fuzz + licence gate) |
| **Mermaid (` ```mermaid `)** | No (Markdown) | **27–41 MB** native / ~14–22 MiB WASM, ~1M LOC, single author | No (block only) | **Plugin** (WASM emitting SVG -> `kyubi-decoder`) |

## 7. Sources

Checked **2026-12-29**:

- Matrix Client-Server API — Mathematical messages (v1.11+):
  <https://spec.matrix.org/latest/client-server-api/#mathematical-messages>
- MSC2191: Markup for mathematical messages:
  <https://github.com/matrix-org/matrix-spec-proposals/pull/2191>
- RaTeX (`ratex-parser`, `ratex-layout`, `ratex-render`, `ratex-svg`,
  `ratex-katex-fonts` `0.1.16`): <https://github.com/erweixin/RaTeX>,
  <https://crates.io/crates/ratex-parser>,
  <https://docs.rs/crate/ratex-parser/latest/source/src/stack_safety.rs>,
  <https://github.com/erweixin/RaTeX/blob/main/CHANGELOG.md>
- `latex-rust` `4.0.2`, `NOTICE` (OFL-1.1 + LPPL-1.3c), and
  `RUSTSEC-2026-0311`: <https://crates.io/crates/latex-rust>,
  <https://github.com/jscarr64/latex-rust>,
  <https://docs.rs/crate/latex-rust/latest/source/NOTICE>,
  <https://rustsec.org/advisories/RUSTSEC-2026-0311.html>
- `ttf-parser` unmaintained advisory `RUSTSEC-2026-0192`:
  <https://rustsec.org/advisories/RUSTSEC-2026-0192.html>
- `math-core` `0.9.1`, `pulldown-latex` `0.8.0`, `mathrax` `0.1.0`,
  `mathwright` `0.3.0`, `mitex`, `typst` `0.15.1`:
  <https://crates.io/crates/math-core>,
  <https://crates.io/crates/pulldown-latex>,
  <https://crates.io/crates/mathrax>,
  <https://crates.io/crates/mathwright>,
  <https://github.com/mitex-rs/mitex>,
  <https://github.com/typst/typst/releases>
- `merman` `0.14.0`, threat model, rendering security, and WASM
  benchmarks: <https://crates.io/crates/merman>,
  <https://github.com/Latias94/merman/blob/main/docs/security/THREAT_MODEL.md>,
  <https://github.com/Latias94/merman/blob/main/docs/security/RENDERING_SECURITY.md>,
  <https://github.com/Latias94/merman/blob/v0.12.1/docs/integrations/SCENARIO_TIERS.md>,
  <https://github.com/Latias94/merman/pull/621>,
  <https://github.com/Latias94/merman/pull/622>,
  <https://github.com/Latias94/merman/pull/631>
- `wasmtime` `52.0.0`, Pulley portable interpreter, and `wasmi` `2.0`:
  <https://github.com/bytecodealliance/wasmtime/releases>,
  <https://docs.wasmtime.dev/examples-pulley.html>,
  <https://docs.wasmtime.dev/stability-platform-support.html>,
  <https://wasmi-labs.github.io/blog/posts/wasmi-v2.0/>
- Local workspace & prior research:
  [2026-12-25-svg-and-mermaid.md](2026-12-25-svg-and-mermaid.md),
  [architecture.md](../architecture.md) (D15, D21, D23, D25, D27, D134,
  D180, D200, D207, D841, D842, D850, D930),
  [ui-and-keyboard.md](../ui-and-keyboard.md),
  [verification.md](../verification.md).
