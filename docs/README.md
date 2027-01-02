# Kyubi design record

Read [architecture.md](architecture.md) first. It holds the
requirements, the crate map, the runtimes, the glossary that every other
document's terms come from, and the decision records (D1, D2, ...). Open
questions are numbered Q1, Q2, ... in
[open-questions.md](open-questions.md).

| Document | Covers |
|---|---|
| [architecture.md](architecture.md) | Requirements R1–R11, system shape, crate map, runtimes, data flow, on-disk layout, glossary, decision records |
| [accounts-and-crypto.md](accounts-and-crypto.md) | R4: several live accounts in one window, per-account encryption, sharing room keys between own accounts |
| [privacy-and-security.md](privacy-and-security.md) | R5, R10: threat model, Tor, Matrix leak controls and defaults, the egress inventory and third-party egress review, real-address leaks (WebRTC, IPv6, DNS), fingerprinting, metadata in content, protection at rest, logs |
| [ui-and-keyboard.md](ui-and-keyboard.md) | R2, R3, R11: regions (docks and the free centre), the layout tree, links and previews, views, designing for mouse and keyboard alike (D200), the keyboard model and default keymap, themes and appearance, accessibility |
| [design/](design/README.md) | R3: living visual specification, brand marks (`brand/`), sketches of themes (`themes/`), token showcase (`index.html`), and interactive offline workspace mockup (`mockups/workspace.html`), edited in place |
| [design-language.md](design-language.md) | R3: how `crates/kyubi-ui` implements Suzuri (D91, D92), what remains unimplemented from [design/](design/README.md), and the frozen historical proposals in [design/proposals/](design/proposals/) |
| [configuration.md](configuration.md) | R7: scopes, profiles, condition blocks, the setting registry, the three file formats and lossless editing, validation, the settings UI |
| [features-and-mscs.md](features-and-mscs.md) | R6: the feature-module system, gates, threads, spaces, the MSC roadmap |
| [for-bot-authors.md](for-bot-authors.md) | For people who write bots: how to send a diagram that kyubi draws, with Mermaid as the example (D932, D933) |
| [verification.md](verification.md) | R1, R8: what Verus proves about which components, verified islands, sans-IO shells, the map of where verification stops, and how proofs are kept healthy |
| [verification-ledger.md](verification-ledger.md) | R8: the record of every verification attempt, its cost and where it stopped |
| [check-ledger.md](check-ledger.md) | Every check (test, property test, fuzzer, type check, lint, CI job) that failed when expected to pass, and what it caught (D105) |
| [bug-ledger.md](bug-ledger.md) | Every bug found, how, and the check that would have found it first (D105) |
| [testing-and-automation.md](testing-and-automation.md) | How agents test and drive kyubi: assurance layers for the unverified shell, end-to-end Matrix tests against a throwaway homeserver, the leak harness, and live automation of the running app from the shell with `kyubi-ctl` (D25, D26) |
| [development.md](development.md) | Operational reference moved out of [AGENTS.md](../AGENTS.md) to keep it within its byte cap: repository map, `just` recipe catalogue, local-only checks, skill-companion table and installed toolchain inventory |
| [implementation/rust.md](implementation/rust.md) | Kyubi's conventions on top of the `rust` skill: pinned stack, crate placement, lint and `clippy.toml` entries and sanctioned sites, the two workspaces, commands |
| [implementation/verus.md](implementation/verus.md) | Kyubi's conventions on top of the `verus` skill: the verified crates, pins, module shape, commands, limits, the ledger in practice, review |
| [implementation/gpui.md](implementation/gpui.md) | Kyubi's conventions on top of the `gpui` skill: pins and the one GPUI, crate placement, panels and `AccountHandle`, actions and keymaps, focus, timeline, composer, accessibility, tests |
| [implementation/matrix-sdk.md](implementation/matrix-sdk.md) | Kyubi's conventions on top of the `matrix-sdk` skill: versions and features, crates and names, paths, building a `Client`, privacy defaults, transport and Tor, tests |
| [dependencies.md](dependencies.md) | Toolchain, every planned dependency with version and date, rejected crates, supply-chain policy |
| [milestones.md](milestones.md) | The order of implementation: milestones M0 to M6, what each delivers, the questions each needs answered, where each stands with dates and evidence (M0 to M5 done, M6 under way, 2026-12-18), and M6's `/goal`-ready exit condition |
| [open-questions.md](open-questions.md) | Every open question, with who can answer it |
| [plans/](plans/README.md) | Proposed, research-backed plans for post-M6 features (image redaction editor, background tasks view, navigator and splits, Discord-grade threads, i18n and l10n, runtime theming, exploratory plugin system); none depended on by code yet |
| [models/](models/post-quantum-sessions/README.md) | Formal models of protocols that Kyubi designs itself, for tools other than Verus: the post-quantum upgrade of a session, for ProVerif |
| [research/](research/) | Dated research records the design cites. Core stack: [gpui](research/gpui.md), [Rust UI toolkits](research/rust-ui-toolkits.md), [verus](research/verus.md), [matrix-sdk](research/matrix-sdk.md), [tor-privacy](research/tor-privacy.md), [config](research/config.md), [prior-art](research/prior-art.md), [gpl-zed-crates](research/gpl-zed-crates.md). Privacy: [fingerprinting](research/privacy-fingerprinting.md), [content metadata](research/privacy-content-metadata.md), [third-party egress](research/privacy-third-party-egress.md), [privacy and security MSCs](research/privacy-mscs.md), [Matrix post-quantum](research/matrix-post-quantum.md). Rust: [formatting and style](research/rust-formatting-style.md), [lints](research/rust-lints.md), [language](research/rust-language.md), [libraries](research/rust-libraries.md), [tooling and testing](research/rust-tooling-testing.md), [practice](research/rust-practice.md), [agent failures](research/rust-agent-failures.md). Testing: [GPUI internals](research/testing-gpui-internals.md), [in-app automation](research/testing-in-app-automation.md), [accessibility automation](research/testing-a11y-automation.md), [Matrix end-to-end](research/testing-matrix-e2e.md). Correctness: [correctness frontiers](research/correctness-frontiers.md), [Rust verifiers](research/rust-verifiers.md), [Rattle](research/2026-12-19-rattle.md), [verified and post-quantum cryptography](research/2027-01-02-verified-and-post-quantum-crypto.md), [proofs for other crates](research/2027-01-02-proofs-for-other-crates.md). AI: [local and private AI](research/ai-integration.md). Features: [new ideas](research/2026-12-22-new-ideas.md), [SVG and Mermaid](research/2026-12-25-svg-and-mermaid.md), [other protocols](research/2026-12-26-other-protocols.md), [LaTeX math and Merman plugin](research/2026-12-29-latex-math-and-merman-plugin.md) |
| [audits/](audits/) | Dated audits of the design's tools and methods, kept as records like the research. [Verus, 2026-12-06](audits/2026-12-06-verus.md): what the proofs catch and miss, measured with seeded bugs; where defects were found; recommendations. [Spec audits, 2026-12-16](audits/2026-12-16-spec-audits.md): whether an audit catches a wrong specification, on known flaws. [Core specs, 2026-12-16](audits/2026-12-16-core-specs.md): the one-time audit of every specification proved before D89, with each finding and where it went |

Status words used throughout:

- **decided**: backed by an accepted decision record.
- **proposed**: the recommendation, not yet depended on.
- **open**: has a Q-number.
- **verified**: proved by Verus.
- **tested**: covered by tests.

Versions and spec states were checked on 2026-11-28 unless a document
gives another date.
