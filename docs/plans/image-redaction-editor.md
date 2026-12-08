# Plan: pre-send image redaction editor

Status: **proposed** (researched 2026-12-08). No code depends on this
plan yet. Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans).

## Problem and goals

Kyubi's attachment pipeline strips file-level metadata (EXIF, XMP, ICC,
PNG text chunks, JPEG trailing bytes, orientation tags and original
filenames) in `kyubi-media` behind `kyubi-core`'s verified
`AttachmentPermit`
([privacy-and-security.md](../privacy-and-security.md#images), `AT-1` to
`AT-19`), and `kyubi-ui/src/workspace/attachment_review.rs` gates every
send behind a review dialog. None of that removes secrets visible
*inside the pixels*: passwords, API keys, email addresses, local
usernames in terminal prompts, browser tabs, taskbar clocks exposing
timezone, or bystanders' faces in photos.

Goals:

1. Let users crop and censor parts of an image directly inside the
   pre-send review flow (pasted screenshots and attached files alike),
   with full mouse *and* keyboard control
   ([D25](../architecture.md#decision-records)).
2. Default to cryptographically irreversible pixel removal (solid opaque
   fill) for text and identifiers, while offering blur/mosaic for photos
   with an honest risk label.
3. Optionally propose bounding boxes automatically — first with tiny,
   free-licensed local models and deterministic PII rules, and
   optionally with a local grounding VLM or a user-configured remote
   model such as TypeSafe Jev — presented as a checkable list where the
   user enables, skips or edits individual detections.
4. Keep every step aligned with D6 (Tor fails closed), D15 (verified
   core decisions), D16 (egress review and explicit user trigger) and
   D22 (no extracted PII text or images in logs).

## Research findings

### Blur and pixelation are not safe for text redaction

Peer-reviewed attacks and public tools recover text hidden behind both
Gaussian blur and pixelation (mosaicing):

- **Hill, Zhou, Saul & Shacham (PoPETs 2016)** used hidden Markov models
  to recover short and arbitrary-length redacted text across fonts,
  sizes, grid offsets and noise levels, concluding that mosaicing and
  blurring are not viable for text redaction.
- **McPherson, Shokri & Shmatikov (arXiv 2016)** trained neural networks
  to identify faces, objects and handwritten digits obscured by
  pixelation, YouTube-style blur and P3 privacy masks.
- **Depix** (`spipm`) and **Unredacter** (Dan Petro, Bishop Fox, Feb
  2022) recover plaintext from pixelated screenshots when the UI font
  and block alignment can be matched — exactly the case for
  terminal output, API keys, account numbers and email addresses
  (summary read 2026-12-08:
  <https://blurr.ing/blog/can-blurred-text-be-unblurred/>).

Consequence for Kyubi:

| Primitive | Original detail kept? | Default role |
|---|---|---|
| Solid opaque box (flattened) | None (only box dimensions remain) | **Default for screenshots, OCR spans, tokens, emails, timestamps** |
| Solid box with bucketed/padded width | None; masks exact character length too | Opt-in toggle for short identifiers/codes |
| Crop | None (removes area and length cues) | Removing taskbars, title bars, unrelated monitors |
| Heavy blur or coarse mosaic (flattened) | Reduced, **not** erased | Optional for faces in casual photos; UI warns it does not prevent re-identification |
| Separate annotation layer | Full original underneath | **Never emitted**; output is always raster-flattened and re-encoded |

`image` 0.25.10 (already locked in `Cargo.toml`) includes
`image::imageops::fast_blur` and `DynamicImage::fast_blur` (inspected in
the locked registry source, 2026-12-08). Phase 1 manual redaction needs
**zero new crate dependencies**.

### Local face detection and OCR models

Checked against upstream repositories and the crates.io API on
2026-12-08:

| Component | Candidate | Size / speed | Licence | Notes |
|---|---|---|---|---|
| Face detector | **OpenCV YuNet** (`face_detection_yunet_2026may.onnx`, dynamic H/W) | 0.083M params, ~228 KB ONNX; WIDER FACE AP 0.884 easy / 0.866 med / 0.750 hard | **MIT** | Re-exported with dynamic shapes in May 2026. **Gotcha:** expects raw `0..255` **BGR** input and scores via `sqrt(cls * obj)`; passing RGB silently lowers recall (checked in PhotoPrism face pipeline docs & `opencv_zoo`) |
| Face detector (rejected for bundling) | InsightFace SCRFD (`det_500m.onnx`) | ~2.5 MB ONNX | **Non-free / non-commercial** | Incompatible with GPL-3.0 distribution ([D21, D27](../architecture.md#decision-records)); never bundle or auto-fetch |
| OCR engine (pure Rust) | **`ocrs` 0.14.0** (on `rten` 0.28.0, 2026-11-08, 532k recent dl) | Text detection + recognition models; CPU-only, word/line bounding boxes | **MIT OR Apache-2.0** | Pure Rust (`rten` MSRV 1.94.0 fits Kyubi's 1.100.0); strong on Latin screenshots; must compile `rten*` at `opt-level = 3` in dev builds like `taffy` and `resvg` |
| OCR engine (multilingual) | `paddle-ocr-rs` 0.6.1 via `ort` (2025-08-31, 9.7k recent dl) | ~60 MB models, supports CJK | Check per model | Requires ONNX Runtime; secondary option if CJK screenshot OCR is prioritized |
| ONNX runtime (pure Rust) | `rten` 0.28.0 (2026-11-08, MSRV 1.94.0, 1.39M recent dl) or `tract-onnx` 0.23.11 (2026-11-27, MSRV 1.91, 2.03M recent dl) | CPU only, no C++ library | **MIT OR Apache-2.0** | No build-time binary download; preferred over `ort` if YuNet's ONNX opset runs cleanly |
| ONNX runtime (C++) | `ort` 2.0.0-rc.15 (2026-10-19, MSRV 1.92, 11.9M recent dl) | Fast CPU/GPU | **MIT OR Apache-2.0** | Default features include `download-binaries` (build-time network fetch — must be disabled); C++ dependency best placed in a helper workspace per D5 |
| Face wrapper (rejected) | `rust-faces` 1.0.0 (2023-08-11) | Wraps `ort` 1.15 | MIT | Unmaintained, pulls `reqwest` 0.11 and `image` 0.24 (conflicts with architecture boundary 3) |
| Drawing helper (optional) | `imageproc` 0.27.0 (2026-06-02, MSRV 1.87, 3.4M recent dl) | Shapes, filled ovals | MIT | Only needed if hand-writing filled-ellipse/mosaic loops in ~40 lines is undesirable |

### Local small grounding VLMs

For arbitrary natural-language targets without cloud egress ("licence
plates", "sticky notes", "company logo", "shipping label"):

- **Moondream 2B** (`moondream/moondream-2b-2025-04-14-4bit`,
  **Apache-2.0**, ~1 GB at 4-bit) provides native object-detection
  bounding boxes `(x, y, x2, y2)` rather than fragile chat prompting.
- **Gemma 4 E2B / E4B** (**Apache-2.0**, ungated, ~2.4 GB at Q4) and
  small **Qwen3-VL** / **Qwen2.5-VL** GGUF quantisations run under
  `llama.cpp`'s Vulkan backend on baseline 16 GB Iris Xe laptops (see
  [research/ai-integration.md](../research/ai-integration.md) for
  baseline hardware notes and helper-process design).

Because vision-language inference carries heavy C++/GPU dependencies and
driver crash risk, it belongs in a separate, network-denied helper
process speaking line-delimited JSON over stdin/stdout (following the D5
`kyubi-tor` precedent and `ai-integration.md`'s proposal).

### TypeSafe Jev (`jev-1.14`) and remote detection

Checked against primary documentation on **2026-12-08**
(<https://docs.typesafe.ai/primitives/box>,
<https://docs.nano-gpt.com/api-reference/endpoint/decisions>,
<https://nano-gpt.com/models/decisions/typesafe/jev-1.14>):

1. **Jev 1.14 (`jev-1.14.0`, released 2026-10-14)** adds three
   experimental ("Dreamer-ready") features enabled by the header
   `TypeSafe-Danger-Zone-Images: true`: image inputs, a **`box`**
   question type returning `{ top, bottom, left, right }` as `0..1`
   fractions plus `confidence`, and a 262K context window. TypeSafe
   explicitly marks images and `box` as **not production-ready**;
   formats and limits may change.
2. **Provider route differences.** On NanoGPT's `typesafe/jev-1.14`
   catalog page (checked 2026-12-08),
   **Box localization is not enabled** — only `noul`, `choice` and
   `score` are exposed (with ZDR supported). Direct
   `api.typesafe.ai/v1/systemone` and Cloudflare Workers AI expose beta
   `box`. On NanoGPT's Decisions API, `baselabs/bison-1`,
   `baselabs/groundhog-1` and `inception/mercury-decide` reject
   `provider.zdr: true` with HTTP 400 `zdr_not_supported`, so a
   privacy-aware integration must check model capabilities and never
   silently drop the ZDR requirement.
3. **Single-box semantics and no "not found".** In TypeSafe's `box`
   primitive, *every* question always returns one rectangle even when
   the target is absent. TypeSafe instructs callers to:
   - pair every `box` question with a companion `noul` ("Is X visible?")
     and discard the box on a low `noul` score;
   - handle *multiple* instances (e.g. five emails on one screenshot) by
     adding a `choice` (`none` / `one` / `several`) and tiling/cropping
     the image recursively;
   - crop large images first so small targets (a few dozen pixels wide)
     are not missed.
4. **The hybrid OCR + Jev pattern works better for screenshot PII.**
   Running local `ocrs` first extracts *every* text span and its exact
   tight pixel box locally. If the user explicitly asks Jev to audit the
   screenshot, Kyubi can send the candidate text spans (numbered, with
   surrounding line labels — optionally *without* uploading raw pixels
   at all!) and ask `noul` / `choice` questions ("Does span 14 reveal a
   personal email, timezone, city, employer, or real name?"). This
   solves arbitrary counts of items, achieves pixel-tight redaction
   boxes, works over NanoGPT's ZDR route today, and avoids `box`'s
   experimental status. Direct `box` queries remain useful for non-text
   visual targets ("the ID badge lanyard", "the face in the mirror")
   when a direct TypeSafe endpoint is configured.

### Privacy paradox of cloud-assisted redaction

Sending an *unredacted* screenshot containing secrets to a remote AI
*in order to hide those secrets* exposes the secrets to that third
party. To respect [D16](../architecture.md#decision-records) and
`EG-11`:

- Remote detection is **off by default** and never runs automatically on
  paste or attach. It requires an explicit per-image action ("Scan with
  `<provider>`") plus a confirmation noting the host, whether ZDR is
  enforced, and that unredacted image/text data leaves the machine.
- **Pre-mask before scanning.** Because manual boxes exist in the same
  editor, the user can black out high-value secrets (passwords, recovery
  keys) *first*; the remote scan receives a
  **metadata-stripped, pre-masked copy** whose manually covered pixels
  are already solid black (and whose OCR spans inside manual boxes are
  omitted).
- All HTTP calls go strictly through `kyubi-net` under the sending
  account's `EgressPermit` (`DestinationClass::ThirdParty`), with a
  dedicated per-destination Tor isolation token on `tor` /
  `tor-external` accounts (or disallowed on Tor accounts until
  double-confirmed).
- Remote providers report recall < 100% (for reference, text PII
  detectors cited in `research/ai-integration.md` missed 3–36% of
  entities). The UI presents auto-detected items as
  **suggestions to review**, never a safety guarantee.

## Recommended design

### Pipeline placement

Redaction runs *inside* `kyubi-media` right after orientation + sRGB
conversion and **before** downscaling, thumbnailing, blurhash, encoding
and the independent `kamadak-exif` re-parse:

```text
bytes -> sniff -> decode (Limits) -> apply_orientation -> ICC->sRGB
      -> [optional pre-send redaction editor: crop + destructive masks]
      -> downscale (max_dimension) -> encode (JPEG/PNG)
      -> kamadak-exif re-parse -> AttachmentPermit -> upload
```

- When any redaction mask is enabled or a crop is applied, `kyubi-core`
  **forbids** the `original_quality` segment-splicing path: pixel edits
  always re-encode cleanly and recompute the thumbnail and blurhash from
  the *redacted* pixels so the original cannot survive in a thumbnail or
  cached preview.
- Animated images (GIF, APNG, animated WebP): Phase 1 warns that
  in-place editing flattens to the first static frame (explicit user
  choice) or sends unedited after normal metadata review. Per-frame
  tracking is out of scope initially.

### Verified core (`kyubi-core::redact`)

Under [D15](../architecture.md#decision-records), all plain-data editor
and mask decisions live inside `verus!{}` in `kyubi-core::redact`:

- `Rect { x: u32, y: u32, w: u32, h: u32 }` in integer source-image
  pixels (`x + w <= img_w`, `y + h <= img_h`, `w > 0`, `h > 0`).
- `MaskStyle`: `Solid { bucket_width: Option<u32> }`, `Blur`,
  `Pixelate`.
- `MaskShape`: `Rectangle`, `Ellipse`.
- `FindingSource`: `Manual`, `LocalFace`, `LocalOcrRule(RuleKind)`,
  `LocalVlm`, `RemoteDecision`, `RemoteBox`.
- `MaskRegion { id, rect, pad, style, shape, source, confidence_bp: u16, enabled: bool }`
  (`confidence_bp` in `0..=10_000` avoids floating point inside Verus).
- `RedactionState`: image dimensions, optional `crop: Option<Rect>`,
  ordered `Vec<MaskRegion>`, selection index, bounded undo/redo stack,
  per-category default threshold and toggle overrides.
- Key properties to prove:
  - Every edit (`add`, `move`, `resize`, `set_pad`, `set_crop`,
    `toggle`, `delete`, `undo`, `redo`, `apply_threshold`) preserves
    valid in-bounds integer geometry with zero overflow.
  - A manual toggle (`enabled` overridden by user) is **sticky**: moving
    the global confidence threshold slider never silently unchecks a box
    the user pinned on, and never silently re-enables a box the user
    explicitly excluded.
  - `requires_reencode(state)` is `true` whenever `crop.is_some()` or
    any region has `enabled == true`.
  - `export_plan(state)` emits the exact list of padded, clamped,
    crop-adjusted active masks in deterministic order;
    `AttachmentPermit` for an edited image checks that the shell's
    flattened output was produced with that plan's hash/count (no
    accidental send of the unredacted buffer when the user confirmed
    redactions!).
  - Remote-scan gating helper: checks `DestinationClass::ThirdParty`
    setting, explicit per-image click flag, and whether manual pre-masks
    were applied first.

### Deterministic local PII rules over OCR output

Reuse `kyubi-core::redact` (the existing verified log redactor, `LR-1`
to `LR-8`, [D36](../architecture.md#decision-records)) on each OCR line:

- Matrix user IDs, room IDs, room aliases, event IDs, `mxc://` URIs,
  `Authorization` / `access_token=` values and the user's known
  homeserver names.
- Extend with opt-in screenshot PII rule categories (in `kyubi-core`):
  - email addresses;
  - IPv4/IPv6 literals and local ports;
  - common secret/token prefixes (`ghp_`, `syt_`, `sk-`, `AKIA`, PEM
    headers);
  - phone numbers and Luhn-valid payment-card digit runs;
  - OS user-directory paths (`C:\Users\<x>\`, `/home/<x>/`,
    `/Users/<x>/`);
  - timezone and local clock indicators (`UTC±`, `GMT±`,
    `CET`/`PST`/etc., ISO-8601 offsets, and 12/24-hour clocks near
    screen corners).

OCR text spans live only in memory for the open editor dialog, are
zeroised/dropped when the dialog closes, and are **never** written to
logs, snapshots or crash telemetry
([D22](../architecture.md#decision-records)).

### UI and keyboard model (`kyubi-ui`)

Launched from `attachment_review` (`attachment_review::EditRedactions`,
e.g. `e` in the review dialog, or a setting
`privacy.attachments.open_redaction_editor = "never" | "screenshots" | "always"`).

- **Left/centre**: zoomable, pannable image viewport painted via GPUI
  `canvas` (`paint_image` from raw decoded bytes — `NullHttpClient`
  stays untouched — plus `paint_quad` / `paint_path` overlays). Solid
  boxes preview solid; blur/mosaic previews on the background executor
  over a display-resolution copy so drags stay smooth.
- **Right sidebar (collapsible)**:
  - Category checkboxes (`Faces`, `Tokens & Matrix IDs`,
    `Emails & phones`, `Paths`, `Timestamps & timezone`,
    `Custom prompt`, `Manual`) with counts and an overall confidence
    threshold slider.
  - Individual finding rows: checkbox (toggle exception), category +
    source badge (`YuNet`, `OCR`, `VLM`, `Jev 91%`, `Manual`), redaction
    style picker (`Solid` / `Blur` / `Mosaic`), pixel size summary (no
    raw secret text in the a11y tree or `Snapshot`!).
  - Action buttons for optional scans: *Detect faces (local)*,
    *Scan text (local OCR)*, *Prompt local model…*,
    *Prompt remote (`<host>`)…* (showing an explicit cloud icon and
    egress tooltip).
  - Security notice banner when `Blur` or `Pixelate` is selected on a
    text/OCR finding: *"Blur does not erase text reliably. Use Solid for
    passwords, tokens and identifiers."*
- **Named GPUI actions (`redact::*`, D25)**:
  - `AddBox` (`b`), `StartCrop` (`c`), `NextRegion` (`tab`),
    `PrevRegion` (`shift-tab`), `ToggleRegion` (`space`), `DeleteRegion`
    (`d`/`x`), `MoveRegion` (`h/j/k/l`; `shift` = 16 px, `alt` = 1 px),
    `ResizeRegion` (`ctrl-h/j/k/l` or resize mode `r`), `CycleStyle`
    (`m`), `CycleShape` (`o`), `ExpandPadding` (`+`/`-`), `Undo` (`u`),
    `Redo` (`ctrl-r`), `TogglePreviewOriginal` (`hold`/`p`),
    `RunLocalFaces`, `RunLocalOcr`, `RunPromptScan`, `Apply` (`enter`),
    `Cancel` (`escape`).
- **Model downloads**: Opt-in per model (`privacy.redaction.models.*`),
  pinned by SHA-256 checksum, routed through `kyubi-net` as an explicit
  user-triggered `ThirdParty` download, displayed with progress & cancel
  in the [background tasks view](background-tasks-view.md).

## Phased implementation plan

1. **Phase 1 — Manual editor (zero new crates).** `kyubi-core::redact`
   spec & proofs, `kyubi-media` destructive rasterizer (`solid`,
   `fast_blur`, mosaic, `crop`), GPUI editor overlay in `kyubi-ui`, full
   keyboard bindings, `Snapshot` + AccessKit contract tests, golden
   tests proving redacted regions match uniform target bytes and that
   thumbnails & blurhashes reflect the redacted image.
2. **Phase 2 — Local face detection & screenshot OCR.** Prototype spike
   verifying YuNet (`face_detection_yunet_2026may.onnx`) under `rten`
   0.28.0 vs `tract-onnx` 0.23.11; integrate `ocrs` 0.14.0 +
   `kyubi-core` OCR PII rules; model downloader with pinned SHA-256 and
   egress inventory row; checkable findings sidebar with sticky user
   exceptions.
3. **Phase 3 — Arbitrary prompt detection (local VLM + optional Jev).**
   - Plug-in detector trait in a helper/shell boundary returning
     normalized candidate boxes + confidence + label.
   - Local adapter: small grounding VLM (Moondream 2B / Gemma 4 E2B) in
     a no-network helper process (`ai-integration.md` pattern).
   - Remote adapter: Jev 1.14 via hybrid OCR-span `noul`/`choice` (with
     required ZDR) and optional TypeSafe System One `box` + companion
     `noul` + tile splitting, plus OpenAI-compatible vision fallback.
     Enforces pre-masking, metadata stripping, per-image confirmation
     and D16 egress inventory entry.

## Candidate open questions

1. Should the pre-send editor support a global blur-faces-by-default
   shortcut, or stay strictly per-image triggered?
2. Should remote detection (Jev / cloud VLM) be **disabled completely**
   for `tor` and `tor-external` accounts (like calls under D48), or
   allowed behind an isolated Tor circuit and double confirmation?
3. Does `rten` 0.28.0 run `face_detection_yunet_2026may.onnx` natively
   without pulling `ort` and a C++ runtime? (Test spike.)
4. Should model weights (YuNet ~228 KB, MIT) be bundled directly in the
   release artifact (zero download egress, ~228 KB cost), while larger
   OCR (~20 MB) and VLM (~1–2.5 GB) weights remain opt-in downloads?
5. Should fixed/bucketed box width for short tokens be on by default for
   OCR secret rules?

## Sources

Checked **2026-12-08**:

- TypeSafe System One `box` primitive:
  <https://docs.typesafe.ai/primitives/box>
- TypeSafe System One primitives overview:
  <https://docs.typesafe.ai/primitives>
- NanoGPT Decisions API reference:
  <https://docs.nano-gpt.com/api-reference/endpoint/decisions>
- NanoGPT Jev 1.14 model page:
  <https://nano-gpt.com/models/decisions/typesafe/jev-1.14>
- Jev 1.14 release summary:
  <https://www.marktechpost.com/2026/10/14/typesafe-ai-jev-1-14-images-box-long-context/>
- Blur/pixelation recovery summary (citing Hill et al. PoPETs 2016,
  McPherson et al. arXiv 2016, Depix and Unredacter):
  <https://blurr.ing/blog/can-blurred-text-be-unblurred/>
- OpenCV Zoo YuNet (MIT, `face_detection_yunet_2026may.onnx`):
  <https://github.com/opencv/opencv_zoo/tree/main/models/face_detection_yunet>
- PhotoPrism face detection guidelines (YuNet BGR/score contract, SCRFD
  non-free licence):
  <https://github.com/photoprism/photoprism/blob/develop/internal/ai/face/README.md>
- Moondream 2B 4-bit (Apache-2.0):
  <https://huggingface.co/moondream/moondream-2b-2025-04-14-4bit>
- Crates.io API: `ocrs` 0.14.0, `rten` 0.28.0, `ort` 2.0.0-rc.15,
  `tract-onnx` 0.23.11, `imageproc` 0.27.0, `rust-faces` 1.0.0.
- Locked source: `image` 0.25.10 (`src/imageops/fast_blur.rs`).
- Local research record:
  [research/ai-integration.md](../research/ai-integration.md).
