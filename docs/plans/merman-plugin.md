# Plan: Mermaid diagrams (`merman`) as a WASM plugin

Status: **proposed / exploratory** (researched **2026-12-29** in
[2026-12-29-latex-math-and-merman-plugin.md](../research/2026-12-29-latex-math-and-merman-plugin.md)).
Depends on [plugin-system.md](plugin-system.md) (Stages 1–2) and keeps
[D930](../architecture.md#decision-records) intact for the core Kyubi
binary. No code depends on this plan yet, and candidate questions do not
yet have `Q`-numbers. Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans).

## Problem and why Mermaid belongs in a plugin

On 2026-12-25,
[2026-12-25-svg-and-mermaid.md](../research/2026-12-25-svg-and-mermaid.md)
measured `merman 0.13.1` (a pure-Rust Mermaid implementation, no JS) and
[D930](../architecture.md#decision-records) decided to keep
` ```mermaid ` blocks as plain code in core Kyubi because `merman` added
**27–41 MB** to a release binary, carried ~1M lines (with tests) under
one maintainer with weekly releases, forked `usvg`/`resvg`, and panicked
5 times in `tiny-skia` across 50,000 fuzzed inputs.

Packaging `merman` (`0.14.0`, `MIT OR Apache-2.0` under default
features, EPL-2.0 ELK layout disabled) as an **opt-in WASM plugin**
reverses every reason D930 rejected it:

- **Zero cost in core Kyubi:** Users who do not install the plugin pay 0
  MB of binary size and Kyubi takes on zero `D842` dependency churn.
- **Pure, zero-egress transform:** Mermaid rendering needs only the
  fenced code block's text, theme palette tokens, and target width—no
  network, no filesystem, no Matrix send capability, no `storage.local`,
  and no `read.room_messages`. Under
  [plugin-system.md](plugin-system.md), it has no confined-deputy
  exfiltration channel.
- **Contained failures:** Any panic, memory bomb, or infinite loop in
  `merman` hits the Wasm `StoreLimits` / fuel cap inside the plugin's
  confined worker and falls back cleanly to the readable ` ```mermaid `
  code block.

## Rendering pipeline: WASM SVG -> `kyubi-decoder` (`D930`)

Instead of bundling `merman-resvg`, `tiny-skia`, and fonts inside the
`.wasm` component:

1. **Plugin (`merman` in WASM) emits SVG only.**
   - Built with default `MIT OR Apache-2.0` features (`layout-shoal`,
     compact/resvg-safe SVG; `layout-elk` / `layout-mermaid-legacy`
     disabled; no `merman-resvg` or font blobs).
   - Receives
     `{ language: "mermaid", source: string, width_px: u32, theme: ThemeTokens }`
     through the `ui.render_code_block("mermaid")` WIT hook defined in
     [plugin-system.md](plugin-system.md).
   - Returns `{ svg: bytes }` (or a structured error / unsupported
     status).
2. **Kyubi rasterizes the SVG in `kyubi-decoder` (`D850`, `D930`).**
   - Returned SVG bytes never reach GPUI's in-process SVG loader.
   - Kyubi checks the byte cap (e.g. 1 MiB) and hands the SVG to the
     existing `D930` `kyubi-decoder` `resvg` process: refusing image
     resolver (blocking external paths and inline `data:` image decode
     bombs), Kyubi's own fonts, host-chosen pixel dimensions, and a
     2-second hard timeout.
   - The resulting RGBA pixels are cached in memory by
     `(blake3(source), width_bucket, theme_digest)`.

This split brings three concrete wins:

- **Much smaller `.wasm` artifact** (no rasterizer or fonts inside the
  plugin; slim family builds are ~1.8–2.9 MiB stripped, full all-family
  SVG WASM is ~14–22 MiB stripped / ~6.2 MiB Brotli).
- **Fast enough without JIT.** In `merman`'s upstream benchmarks, native
  SVG parse + layout is only **0.15–0.19 ms** for 20–50-node diagrams
  and **1.09 ms** for 200-node flowcharts (most of the 7–11 ms native
  PNG time was rasterization). Running only the SVG step in a zero-JIT
  interpreter (`wasmi 2.0` or `wasmtime` Pulley) lands around
  **3–10 ms** for ordinary diagrams and **20–50 ms** for 200-node
  diagrams, while keeping pixel rasterization native in `kyubi-decoder`
  and avoiding a ~150 ms JIT compile stall.
- **Defence in depth:** Even if a bug in `merman` produces malformed or
  hostile SVG, `kyubi-decoder` (`D850`, `D930`) is already hardened for
  hostile untrusted SVGs.

## Sandbox and resource limits

Following the updated [plugin-system.md](plugin-system.md):

- **Worker scope (`D134`).** One lazy-spawned, idle-exiting worker
  process per `(merman plugin, active profile)`. Two profiles never
  share a worker or Wasm memory.
- **No-JIT by default.** The `merman` worker runs with OS dynamic-code
  protections enabled (Windows ACG, Linux `seccomp` blocking
  `PROT_EXEC`, macOS no-JIT) and OS network denial.
- **Stateless calls.** Reset the Wasm `Store` between renders (or cap
  instance reuse to one room) so diagram text from Room A never lingers
  in linear memory while rendering Room B.
- **Async budgets.** Off the UI thread, never blocking a frame:
  - Input cap: **64 KiB** of Mermaid source (enforced in `kyubi-core`
    before IPC).
  - Wasm `StoreLimits`: **64–128 MiB** linear memory cap.
  - Fuel / wall timeout: **1.5 s** inside WASM + **2 s** in
    `kyubi-decoder` (`D930`), tried **once** per diagram (no automatic
    retry on crash or timeout).
- **Strict `merman` config.** The plugin locks `merman` to strict
  sanitization defaults: message text cannot set `themeCSS`, override
  the `secure` directive list, or switch to `securityLevel = loose`.
  Only Kyubi's own theme colour tokens are passed into `themeVariables`.

## User experience (`D25`, `D200`)

- **Default display & toggle.** A ` ```mermaid ` code block renders with
  a header bar offering **"Diagram" / "Code"** toggle (named action
  `code_block::TogglePreview`, shared with ` ```svg ` blocks) plus
  **"Copy source"** and **"Open larger"** (in the media viewer).
- **Failure fallback.** If the plugin is disabled, missing, times out,
  or rejects the syntax, the block stays a normal syntax-highlighted
  code block with a subtle status note (no popup, no retry loop).
- **Selection & accessibility.** Dragging across the message copies the
  original Mermaid source (atomic block selection via
  `TextSelectionHandle`, matching [latex-math.md](latex-math.md)).
  `Snapshot` and `accessibility_id` carry no Matrix identifiers.
- **Safe mode.** Launching `kyubi --no-plugins` skips loading the plugin
  and leaves all ` ```mermaid ` blocks as plain code.

## Phased delivery (after `plugin-system.md` Stages 1–2)

1. **Step 1 — Validate `ui.render_code_block` + SVG handoff.** Add the
   code-block renderer WIT interface and `kyubi-decoder` SVG handoff in
   `plugin-system.md` Stage 1–2 using a tiny test plugin first.
2. **Step 2 — Build `kyubi-plugin-merman` (separate repo or optional
   contrib crate).** Compile `merman` (`default-features = false`,
   compact/resvg-safe SVG, no ELK, no `merman-resvg`) to `wasm32-wasip2`
   / core Wasm, pin its SHA-256 in `plugin.toml`, and measure actual
   latency and memory under `wasmi 2.0` vs. `wasmtime` Pulley on the
   2026-12-25 ordinary + hostile diagram corpus.
3. **Step 3 — Fuzz the end-to-end WASM -> `kyubi-decoder` pipeline.**
   Run 50,000 fuzzed Mermaid inputs through the actual plugin host +
   `kyubi-decoder` to verify zero UI freezes, bounded memory, and clean
   fallback to source code.

## Candidate open questions

1. **Full vs. slim `merman` plugin bundle:** Should the plugin ship all
   core diagram families (~14–22 MiB stripped / ~6.2 MiB Brotli) or
   start with a slim bundle (e.g. flowchart, sequence, state, class, and
   ER) to keep install size and memory footprint lower?
2. **Auto-render vs. click-to-render:** When the `merman` plugin is
   installed, should ` ```mermaid ` blocks render automatically in the
   viewport (with a "Code" toggle) or stay as code until clicked (like
   the proposed ` ```svg ` code-block preview)?
3. **Optional per-plugin JIT opt-in:** Should the `merman` plugin stay
   strictly no-JIT unless real-world 500-node diagrams prove too slow
   under Pulley / `wasmi 2.0`?
