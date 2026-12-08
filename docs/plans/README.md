# Exploratory plans

Research-backed design plans for features beyond the current M6 scope,
written on **2026-12-08** and **2026-12-09**. Everything in this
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

## Index

| Plan | Scope | Core / Verus impact | Touches existing decisions |
|---|---|---|---|
| [Image redaction editor](image-redaction-editor.md) | Pre-send pixel censoring (boxes, blur, crop), local face/OCR detection, optional grounding VLM or Jev integration | `kyubi-core::redact` region model, clamps, mask-digest `RedactionPermit`, forced re-encode | Extends attachment pipeline (D16, D51, D52) |
| [Background tasks view](background-tasks-view.md) | Unified bottom-dock view and status indicator for long-running transfers, crypto jobs, transcodes and rate-limited batches | `kyubi-core::tasks` lifecycle state machine, capability flags, per-account isolation & backoff pacing | Complements D11, D17, D25, D46 |
| [Navigator and splits](navigator-and-splits.md) | Resolving the mismatch between the hierarchical navigator (rail, space tabs, room tree) and free cross-account tiling splits | `kyubi-core::layout` target hints, direct group open, navigator sync mode, saved perspectives | Refines D38, complements D17 and Kurogane proposal |
| [Discord-grade threads](discord-grade-threads.md) | Per-thread notification overrides, sidebar thread sub-items, cross-room thread inbox and optional thread names | `kyubi-core::thread_rules` 4-level policy; sidebar cap/auto-collapse rules | **Supersedes D53** if local subscriptions notify without MSC4306; extends D49, D58, D60, D61 |
| [i18n and l10n](i18n-and-l10n.md) | Context-safe, grammatically sound Rust localisation (Project Fluent + ICU4X) with compile-time checking | `kyubi-core` emits typed enums only (replaces hardcoded `"New message"` in `notify.rs`) | Preserves D23 / AT-5 fixed-English wire text |
| [Runtime theming](runtime-theming.md) | Safe declarative TOML/JSONC/YAML themes controlling palette *and* widget geometry, radii, bevels, shadows, gradients and density | `kyubi-core::theme` bounds clamping, inheritance cycle check, extended gradient-aware contrast checks | Extends Q117 / §37 theme contrast (`BC-1..BC-5`) |
| [Plugin system (maybe)](plugin-system.md) | Exploratory evaluation of native dylibs, WASM Component Model (WIT), embedded scripting and out-of-process RPC | `kyubi-core::plugin` capability & taint/non-interference gate (if adopted) | Must uphold D6, D11, D16, D20, D23, D37; deferred behind declarative options |
| [Privacy dashboard](privacy-dashboard.md) | Unified audit panel for public device display names, `m.tz` timezone, 3PIDs, per-account IP/country checks, cross-account linkage and same-homeserver `paused`/`on_demand` startup controls | `kyubi-core::privacy_audit` pure ID-based findings, exclusive-group state invariant, D11-paced refresh | Reuses `device_name` (`DN-1`..`DN-8`); upholds D6, D11, D16, D22, D23, D25, D37, D46 |
| [Per-account VPN proxies](per-account-vpn-proxies.md) | Evaluation of Mullvad Browser random SOCKS5 mode and five other privacy VPNs, plus a provider-agnostic sticky disjoint `proxy-pool` on top of `Route::UserProxy` | `kyubi-core::egress` disjoint pool assignment, CIDR validation and fail-closed checks (`PP-1`..`PP-4`) | Confirms D6 Tor isolation; stays inside `NetworkPolicy::Proxy` (`EG-6`, D16, D20, D48) |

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
- Every open tracking entry lives in
  [TODO.md](../../TODO.md#planned-features-and-exploratory-plans).
