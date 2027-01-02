# Plan: LaTeX math (`data-mx-maths`) and on-demand `svg` code-block preview

Status: **proposed** (researched **2026-12-29** in
[2026-12-29-latex-math-and-merman-plugin.md](../research/2026-12-29-latex-math-and-merman-plugin.md)).
No code depends on this plan yet, no accepted decision record in
[architecture.md](../architecture.md#decision-records) has been amended,
and candidate questions do not yet have `Q`-numbers. Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans).

## Problem and goals

Matrix standardized mathematical messages in **v1.11** (MSC2191) via
`<span data-mx-maths="...">` (inline) and `<div data-mx-maths="...">`
(block) inside `formatted_body`. Kyubi's design allowlist already names
`data-mx-maths`, but the verified sanitizer currently drops the
attribute and shows only the fallback text.

Goals:

1. **Render received `data-mx-maths` safely without TeX or JavaScript.**
   Use a pure-Rust math-only renderer inside the confined
   `kyubi-decoder` process
   ([D841, D850](../architecture.md#decision-records)); never bundle a
   TeX engine, JS runtime, or WebView, and never pass generated SVG to
   GPUI's in-process SVG loader.
2. **Send spec-compliant `data-mx-maths` from the Markdown composer
   (`D180`)**, with a readable fallback (two-tier HTML approximation or
   `<code>` fallback) and composer syntax highlighting.
3. **Make rendered math selectable as text in the timeline (`D207`)**
   and usable with mouse or keyboard alone (`D25`, `D200`), with no
   Matrix identifiers in snapshots or accessibility attributes.
4. **Reuse `D930`'s `resvg` worker for on-demand ` ```svg ` code-block
   previews** at zero extra dependency cost, without hiding source code
   by default.

## Why built-in instead of a plugin

- **Core Matrix spec feature:** `data-mx-maths` is part of Matrix v1.11
  `org.matrix.custom.html`, not an informal chat convention.
- **Inline text flow and composer integration:** `<span data-mx-maths>`
  sits mid-sentence (baseline alignment, font size, theme colour, inline
  drag selection) and sending ties directly into `D180`'s composer and
  `kyubi_core::rich_text::sanitize`.
- **Small footprint:** Pure-Rust math engines are a few megabytes, not
  27–41 MB like `merman` (which belongs in a plugin:
  [merman-plugin.md](merman-plugin.md)).
- **` ```svg ` blocks add zero dependencies:** `kyubi-decoder` already
  renders SVGs under [D930](../architecture.md#decision-records).

## Verified core (`kyubi-core`)

Under [D15](../architecture.md#decision-records), all parsing/policy
decisions over plain data stay in `kyubi-core` inside `verus!`:

1. **Extend `kyubi_core::rich_text::sanitize` (component 16,
   HS-1..HS-9):**
   - Preserve `data-mx-maths` on `span` (inline) and `div` (block) as a
     typed `RichToken::Math { inline: bool, source: Range<usize> }`
     wrapping the sanitized fallback tokens (still bounded by the
     existing nesting depth, span count, and byte limits).
   - Enforce a dedicated per-formula byte cap (proposed: **4 KiB**) and
     a per-message formula count cap (proposed: **64** formulas per
     message). Formulas past either cap are dropped to their sanitized
     fallback without calling `kyubi-decoder`.
   - Spoilers (`HS-9`) take precedence: a `data-mx-maths` inside a
     masked spoiler is **never** sent to `kyubi-decoder` until the user
     reveals the spoiler (and its fallback stays masked).
   - Reject control characters (other than `\t`, `\n`, `\r`) and empty
     expressions in `data-mx-maths`.
2. **Outgoing two-tier HTML fallback walker (proposed):**
   - A pure core function (or verified subset table over plain AST
     nodes) maps clean math constructs—Greek/Unicode symbols, upright
     standard operators (`\sin`, `\lim`), italic variables, scripts
     (`<sup>`/`<sub>`), flat fractions (`<sup>a</sup>⁄<sub>b</sub>` or
     `/`), and simple roots—into Matrix-safe HTML tokens that pass
     straight through `kyubi_core::rich_text::sanitize` (`D180`).
   - Any expression containing nested fractions, multi-column
     environments (`matrix`, `align`, `cases`), combining overlines, or
     unknown commands falls back cleanly to `<code>raw latex</code>`
     (inline) or `<pre><code>raw latex</code></pre>` (block), avoiding
     garbled markup.
   - `body` stays the typed draft (matching `D180` and other Matrix
     clients), unless a spoiler wraps the formula (in which case
     `D180`'s `[Spoiler]` rule still hides it).

## Renderer selection and pre-bundling gate (`D842`)

No math crate is locked yet. Before writing production code, run a Linux
CI measurement and fuzz spike (matching
[2026-12-25-svg-and-mermaid.md](../research/2026-12-25-svg-and-mermaid.md))
recorded as a new dated file in `docs/research/`:

1. **Primary candidate: `RaTeX` (`ratex-parser` + `ratex-layout` +
   `ratex-svg` / `ratex-render`, `0.1.16`, `MIT`).**
   - Disable default `mhchem` feature to drop `regex`/`fancy-regex`.
   - Verify KaTeX font notices in `ratex-katex-fonts` against `D21`/
     `D27`.
   - Compare two raster paths inside `kyubi-decoder`:
     - *Path A:* `ratex-svg` (outline paths) -> `kyubi-decoder`'s
       existing `resvg 0.49.0` (avoids pulling a duplicate
       `tiny-skia 0.11` and `ttf-parser` consumer from `ratex-render`).
     - *Path B:* `ratex-render` directly (if `tiny-skia` version aligns
       with `0.12.0`).
2. **Secondary candidate: `latex-rust` (`4.0.2`, `MIT OR Apache-2.0`
   Rust code, `skrifa`, STIX Two Math `OFL-1.1`).**
   - Cleanest dependency tree and exact-rational layout,
     **but blocked under `D21`/`D27`** while `data/dvipsnames.tsv`
     carries `LPPL-1.3c` (GPL-incompatible). Re-evaluate only if
     upstream removes or feature-gates `dvipsnames.tsv`.
3. **Mandatory spike measurements (gate for promoting to a D-record):**
   - Binary size delta on `kyubi-decoder` (release build).
   - Timing on a corpus of ~100 ordinary inline and display formulas
     (median, p99, slowest, peak RSS).
   - Hostile corpus: deeply nested `\frac`/`\sqrt`/`matrix`, `\def`/
     `\edef`/`\newcommand` bombs, nested `\pmb`, huge sparse arrays,
     oversized `\rule`/`\kern`, invalid UTF-8 / control chars.
   - At least 50,000 fuzzed inputs (checking panics, aborts, hangs, and
     memory growth).

## Confined rendering in `kyubi-decoder` (`D841`, `D850`)

- **Worker boundary.** Every formula render runs inside `kyubi-decoder`,
  never in `kyubi` or `kyubi-ui`.
- **Protocol.** Request carries:
  `{ tex: String, display: bool, font_size_px: f32, scale: f32, fg_rgba: [u8; 4], max_width_px: u32, max_height_px: u32 }`.
  Response carries:
  `{ width: u32, height: u32, baseline_px: f32, rgba: Vec<u8> }` (or a
  typed failure reason code with zero formula text for outline logging,
  `D22`).
- **Limits.**
  - Timeout: **1 second, once** per formula (no automatic retry on
    timeout or worker crash).
  - Hard dimension cap (e.g. `max_width_px <= 2048`,
    `max_height_px <= 1024`) chosen by Kyubi, never by the formula.
  - Content-addressed in-memory cache keyed by
    `(blake3(tex), display, font_size_q, scale_q, fg_rgba)` so theme or
    zoom changes re-render cleanly while scrolling hits RAM cache.
- **Fallback on error.** If parsing fails, times out, hits a resource
  limit, or the worker exits without an answer, Kyubi displays the
  message's sanitized HTML fallback (per Matrix v1.11) and logs only the
  failure category (`D22`).

## Timeline UI, selection, and accessibility (`D25`, `D200`, `D207`)

- **Visual integration.**
  - Inline `<span data-mx-maths>` aligns to the surrounding line's
    baseline using `baseline_px` from `kyubi-decoder` and uses the
    active theme's text colour (high-contrast compliant).
  - Block `<div data-mx-maths>` renders centered or indented on its own
    block with horizontal scroll if wider than the column, never
    overflowing the timeline.
- **Atomic whole-formula text selection (`D207`).**
  - Block math registers a `TextSelectionHandle` in `document_order`
    ([text_select.rs](../../crates/kyubi-ui/src/workspace/text_select.rs))
    over its bounds; dragging across surrounding paragraphs selects the
    equation with a selection wash and copies its raw LaTeX source
    (wrapped as `$$...$$` or plain TeX—see Candidate Questions).
  - Inline math participates in `StyledText` / `document_order`
    selection via `Said`, copying the LaTeX source in place (extending
    `InlinePicture`'s pattern in
    [rich_rows.rs](../../crates/kyubi-ui/src/workspace/rich_rows.rs)).
  - Sub-formula 2D glyph selection is **out of scope**.
- **Named actions (`D25`, `D200`).**
  - `math::CopySource` (copy raw LaTeX of focused/clicked formula).
  - `math::ToggleSource` (toggle a formula between rendered view and raw
    LaTeX source inline, with hover button + context menu + keyboard
    shortcut + command palette).
  - `timeline::SelectText` (`text_dialog.rs`) exposes the raw LaTeX
    source so keyboard users can select any substring of a large
    equation.
- **Accessibility & snapshots.** Rendered formula elements expose
  `role = "math"` (or equivalent label), a readable fallback/source
  label, a stable `accessibility_id`, and a `Snapshot` representation
  carrying no Matrix identifiers (`D22`, `D25`).
- **Settings (room scope, D146).** `messages.render_math` (boolean, on
  by default once shipped; turning it off shows the sanitized HTML
  fallback immediately without calling `kyubi-decoder`).

## Composer and sending (`D180`)

- **Input syntax.** Recognize `$...$` (inline, single-line,
  non-whitespace inside delimiters so `$5 and $10` stays plain prose)
  and `$$...$$` (block, single- or multi-line) inside
  `kyubi_matrix::markdown`, respecting `writing.composer.markdown` and
  skipping code spans / fenced code blocks.
- **Live highlighting.** Colour valid math spans in the composer from
  the same parse that sends them (`D180`), and optionally offer a live
  preview popover on demand.
- **Wire output.** Emit `<span data-mx-maths="...">fallback</span>` or
  `<div data-mx-maths="...">fallback</div>`, sanitized through
  `kyubi_core::rich_text::sanitize` within `D180`'s 44 KiB / 4,096-span
  limits.
- **Fallback mode setting (proposed, `D23`).** `composer.math_fallback`
  (`code` vs. `html`, see Candidate Questions): `code` matches Element
  Web/Android/Cinny on the wire (`D23`), while `html` emits the two-tier
  Unicode/`<i>`/`<sup>`/`<sub>` approximation for simple formulas and
  `<code>` for complex ones.

## On-demand ` ```svg ` code-block preview (reusing `D930`)

Because `kyubi-decoder` already draws SVGs under
[D930](../architecture.md#decision-records) (2 s timeout, refusing image
resolver, Kyubi's fonts, host-chosen dimensions), supporting ` ```svg `
code blocks adds **zero new dependencies**:

- Keep ` ```svg ` blocks as normal syntax-highlighted source code by
  default so pasted snippets stay readable and plain text messages
  cannot trigger unsolicited background rasterization.
- Add a **"Preview" / "Show code" toggle** on the code block header,
  backed by a named action `code_block::TogglePreview` (`D25`), which
  sends the block's UTF-8 bytes to `D930`'s existing `kyubi-decoder` SVG
  path (with the same 1 MiB / 2 s / once limits) and renders the
  returned pixels in place.
- Optional setting `messages.auto_preview_svg_blocks` (off by default).

## Phased implementation steps

1. **Step 0 — Research spike & fuzz gate.** Measure `RaTeX 0.1.16`
   (`mhchem` off, `ratex-svg` + `resvg` vs. `ratex-render`) on Linux CI:
   binary size delta, 100-formula corpus timings, hostile inputs, 50,000
   fuzzed inputs, and font-licence audit. Record results in
   `docs/research/` and promote decisions to a `D`-record.
2. **Step 1 — Core sanitizer & `kyubi-decoder` math endpoint.** Extend
   `kyubi_core::rich_text::sanitize` (Verus proofs + `formatted_body`
   fuzzer seeds), add the confined math request/response to
   `kyubi-decoder`, and add unit + hostile-input tests.
3. **Step 2 — Timeline rendering, selection, and ` ```svg ` preview.**
   Render inline/block math in `rich_rows.rs`, wire atomic selection in
   `text_select.rs`, add `math::CopySource`, `math::ToggleSource`,
   `code_block::TogglePreview`, accessibility/snapshots, and
   `messages.render_math`.
4. **Step 3 — Composer sending & fallback serializer.** Add `$...$` /
   `$$...$$` parsing and composer colouring to `kyubi_matrix::markdown`,
   implement the two-tier HTML fallback walker + `code` mode, and add
   property tests verifying every outgoing message survives `sanitize`
   within `D180`'s budget.

## Candidate open questions

1. **Default outgoing fallback (`D23` vs. readability):** Should
   `composer.math_fallback` default to `code` (matches Element Web /
   Android / Cinny on the wire) or `html` (two-tier HTML approximation
   matching the Matrix spec example, with `<code>` for complex
   expressions)?
2. **Inline math delimiter in the composer:** Should inline math use
   single `$...$` (common Markdown/LaTeX, with currency guards like
   `$5 and $10`) or Element Web's legacy `$$...$$` / `$$$...$$$`?
3. **Copied LaTeX delimiters on drag selection:** When dragging across a
   sentence containing `<span data-mx-maths="x^2">`, should copying emit
   `$x^2$` (round-trips into the composer) or bare `x^2`?
4. **Single `kyubi-decoder` worker vs. per-formula process for math:** A
   single message can hold 20 tiny inline formulas (`x`, `n`, `k`).
   Should `kyubi-decoder` batch all formulas of one message inside one
   disposable confined process (still zero state across messages) so
   process spawn overhead doesn't stall a math-heavy room?
