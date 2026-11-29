# Kyubi design record

Read [architecture.md](architecture.md) first. It holds the
requirements, the crate map, the runtimes, the glossary that every other
document's terms come from, and the decision records (D1, D2, ...). Open
questions are numbered Q1, Q2, ... in
[open-questions.md](open-questions.md).

| Document | Covers |
|---|---|
| [architecture.md](architecture.md) | Requirements R1–R7, system shape, crate map, runtimes, data flow, on-disk layout, glossary, decision records |
| [accounts-and-crypto.md](accounts-and-crypto.md) | R4: several live accounts in one window, per-account encryption, sharing room keys between own accounts |
| [privacy-and-security.md](privacy-and-security.md) | R5: threat model, Tor, Matrix leak controls and defaults, protection at rest |
| [ui-and-keyboard.md](ui-and-keyboard.md) | R2, R3: the tiling workspace and layout tree, views, the keyboard model and default keymap, themes and appearance, accessibility |
| [configuration.md](configuration.md) | R7: scopes, profiles, condition blocks, the setting registry, the three file formats and lossless editing, validation, the settings UI |
| [features-and-mscs.md](features-and-mscs.md) | R6: the feature-module system, gates, threads, spaces, the MSC roadmap |
| [verification.md](verification.md) | R1: what Verus proves, about which components, and how proofs are kept healthy |
| [verification-ledger.md](verification-ledger.md) | R8: the record of every verification attempt, its cost and where it stopped |
| [testing-and-automation.md](testing-and-automation.md) | How agents test and drive kyubi: assurance layers for the unverified shell, end-to-end Matrix tests against a throwaway homeserver, the leak harness, and live automation of the running app through a dev-only MCP endpoint (D19) |
| [dependencies.md](dependencies.md) | Toolchain, every planned dependency with version and date, rejected crates, supply-chain policy |
| [open-questions.md](open-questions.md) | Every open question, with who can answer it |
| [research/](research/) | The research records of 2026-11-28: [gpui](research/gpui.md), [verus](research/verus.md), [matrix-sdk](research/matrix-sdk.md), [tor-privacy](research/tor-privacy.md), [config](research/config.md), [prior-art](research/prior-art.md) |

Status words used throughout:

- **decided**: backed by an accepted decision record.
- **proposed**: the recommendation, not yet depended on.
- **open**: has a Q-number.
- **verified**: proved by Verus.
- **tested**: covered by tests.

Versions and spec states were checked on 2026-11-28 unless a document
gives another date.
