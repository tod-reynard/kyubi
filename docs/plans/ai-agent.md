# Plan: privacy-first AI agent inside Kyubi

Status: **proposed / exploratory** (researched **2026-12-25**). No code
depends on this plan yet, no accepted decision record in
[architecture.md](../architecture.md#decision-records) has been amended,
and candidate questions have not yet been assigned `Q`-numbers in
[open-questions.md](../open-questions.md). Builds on the frozen evidence
in [research/ai-integration.md](../research/ai-integration.md), the
exploratory [plugin system](plugin-system.md) and
[background tasks view](background-tasks-view.md) plans, and operational
lessons from Den's `corsac`, `kit` and `vixen`. Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans) and
illustrated in
[design/mockups/workspace.html](../design/mockups/workspace.html)
(`?scene=ai`).

## Contents

- [Goals and honest privacy boundary](#goals-and-honest-privacy-boundary)
- [System architecture](#system-architecture)
- [Providers, models and privacy clarity](#providers-models-and-privacy-clarity)
- [MCP servers and built-in Exa](#mcp-servers-and-built-in-exa)
- [Configurable system prompt and skills](#configurable-system-prompt-and-skills)
- [Data minimization and transparent obfuscation](#data-minimization-and-transparent-obfuscation)
- [Prompt-injection resistance](#prompt-injection-resistance)
- [Sandboxed agent scripting: Monty vs Rhai vs WebAssembly](#sandboxed-agent-scripting-monty-vs-rhai-vs-webassembly)
- [Tools and granular permissions](#tools-and-granular-permissions)
- [Workspace UI, `/ai` command and background tasks](#workspace-ui-ai-command-and-background-tasks)
- [Verified core obligations and egress review](#verified-core-obligations-and-egress-review)
- [Phased implementation plan](#phased-implementation-plan)
- [Candidate open questions](#candidate-open-questions)
- [Sources](#sources)

## Goals and honest privacy boundary

A Matrix client that holds end-to-end encryption keys, multiple
compartmentalized accounts and Tor circuits cannot bolt an AI chatbot
onto its timeline without breaking its own threat model. Three truths
govern this design:

1. **A cloud model is not a room member.** Sending decrypted messages
   from an encrypted room or DM to a third-party model reveals other
   people's words to an unseen party. Zero Data Retention (ZDR) is a
   contractual storage promise, not cryptographic confidentiality. The
   UI must state what each configuration actually exposes and place the
   decision squarely on the user.
2. **Many useful tasks do not need message text or real identities.**
   Spam detection, burst triage, room housekeeping, bulk moderation and
   local pre-filtering work on structural outlines, salted placeholders
   and local classifiers. Where computation over real text *is* needed,
   a model can write a small inspectable script that executes locally
   and shows its answer straight to the user without sending the text
   back to the model.
3. **Prompt injection cannot be solved in the prompt.** Every room
   message, display name, topic and fetched web page is
   attacker-controlled input. Small local models are more hijackable
   than frontier models (in
   [research/ai-integration.md](../research/ai-integration.md), Qwen-4B
   executed attacker actions 71.9% of the time on AgentDojo even when
   its own reasoning recognized the injection). Authority, taint
   tracking, obfuscation, and confirmation cards must live in verified
   Rust code (`kyubi-core`) and the host tool boundary — never in model
   willpower.

## System architecture

```mermaid
flowchart TB
    subgraph ui["kyubi process (GPUI + kyubi-core)"]
        panel["ViewKind::AiAgent<br/>right dock (default), split, or tab"]
        slash["/ai composer command<br/>(D460-D462 getopt_long)"]
        tasks["Tasks dock<br/>(long-running AI jobs)"]
        core["kyubi-core (Verus)<br/>ai_policy · ai_taint · pseudonym (D36)<br/>egress · confirmation · fan_out_schedule"]
        host["kyubi-ai orchestrator (sans-IO)<br/>tool router · skill loader · MCP client (rmcp)"]
        matrix["kyubi-matrix<br/>AccountHandle actors (D11, D37, D46)"]
        net["kyubi-net<br/>EgressPermit · isolated Tor slots · TEE verifier"]
        panel --> host
        slash --> panel
        host --> tasks
        host --> core
        host --> matrix
        host --> net
    end

    subgraph local["OS-confined, zero-network helpers (D5 / D841 pattern)"]
        llm["kyubi-ai-host<br/>llama.cpp (Vulkan/CUDA/Metal) + ONNX classifiers<br/>framed stdin/stdout · no sockets"]
        monty["monty worker subprocess (monty-pool)<br/>Python 3.15 subset · zero ambient I/O<br/>pause/resume host calls · memory/time caps"]
    end

    subgraph ext["External processes & remote hosts (opt-in)"]
        acp["External CLI / ACP harness<br/>claude-agent-acp / codex-acp / claude -p<br/>own network stack (outside kyubi-net!)"]
        tee["Attested TEE inference<br/>Tinfoil · NanoGPT Private Mode · NEAR · Privatemode"]
        cloud["Cloud / ZDR / NanoGPT / Exa / HTTP MCP"]
    end

    host -- "stdin/stdout (no network)" --> llm
    host -- "stdin/stdout (host-gated calls)" --> monty
    host -- "ACP / scoped MCP bridge" --> acp
    net -- "TLS 1.3 PQ / EHBP (fail-closed attestation)" --> tee
    net -- "EgressPermit + isolated Tor slot" --> cloud
```

Architectural rules preserved from
[architecture.md](../architecture.md):

- **All AI features are off by default** (D16) and never run on message
  receive, render or hover (review item 9).
- **Nothing on the wire names Kyubi** (D23): no custom Matrix events, no
  `"AI-assisted"` message markers, no kyubi-specific consent events.
  Defaults tighten automatically from standard room state.
- **No model sees raw credentials or store keys**: `matrix_sdk::Client`,
  Olm/Megolm stores, keyring entries, OAuth tokens and Tor SOCKS
  credentials never cross into any AI runtime, script worker, MCP server
  or external ACP harness.
- **Profile and account isolation (D11, D37, D46)**: an AI panel belongs
  to the window's active profile and is bound to an explicit context
  (one account and room/DM/thread by default). Two accounts are never
  combined in one cloud request, and pooled-key rows (D46) are refused
  for cloud egress by default.
- **Release-build automation boundary (D25)**: the AI agent runs
  in-process through a curated, policy-gated action allowlist — it does
  not open `kyubi-automation`'s dev-only socket in release builds.

## Providers, models and privacy clarity

Users can configure any number of named providers and model presets
(e.g. `local-qwen4`, `tee-tinfoil`, `nanogpt-zdr`, `claude-sub`,
`codex-sub`) and switch presets per conversation or per `/ai` command.
Every preset carries a machine-enforced **Privacy Tier** decided in
`kyubi-core::ai_policy`, which governs default room disclosure, warning
banners and allowed tools.

### Privacy ladder (shown in the UI)

| Tier | Provider examples | Prompt bytes leave machine? | Operator sees plaintext? | Routed via `kyubi-net` / Tor? | Default room disclosure |
|---|---|---|---|---|---|
| **0 · Local offline** | `kyubi-ai-host` (llama.cpp), local ONNX classifiers | **No** (OS-denied network) | No | N/A | Full text allowed on explicit `/ai` |
| **1 · Self-hosted** | User's own GPU box (llama-server, vLLM, Ollama over LAN / WireGuard / `.onion`) | To user's host only | User only | Yes (isolated slot) | Outline default; full opt-in |
| **2 · TEE · Attested** | Tinfoil, NanoGPT Private Mode (EHBP), Privatemode, NEAR AI, RedPill/Phala | Encrypted to attested enclave | **No** (subject to hardware TCB & limits below) | Yes (isolated slot) | Outline default; reveal/full opt-in |
| **3 · Cloud · ZDR** | NanoGPT (`zdr: true`), OpenRouter ZDR-only, approved OpenAI/Anthropic/Vertex ZDR | **Yes** | **Yes, in RAM** (contractual non-storage; exceptions below) | Yes (isolated slot) | Outline only; explicit reveal warning |
| **4 · Cloud · Standard** | Direct OpenAI / Anthropic / Gemini API without ZDR, NanoGPT Standard | **Yes** | **Yes, may retain 30+ days** (and legal holds) | Yes (isolated slot) | Outline only; strong E2EE warning |
| **5 · External CLI / Sub** | Claude Code (`claude-agent-acp` / `claude -p`), Codex (`codex-acp` / `codex app-server`) | **Yes** | **Yes** (consumer sub terms; not ZDR by default) | **No** (external binary owns its network) | Outline only; Tor-bypass + sub warning |

### Local AI and Qwen 4 readiness

Local inference runs in a dedicated, network-denied helper binary
`kyubi-ai-host` in its own Cargo workspace (following D5's `kyubi-tor`
and D841's sandboxed media decoder precedent) so llama.cpp / Vulkan /
ONNX C++ dependencies never pollute the root workspace and GPU driver
crashes cannot kill the GUI window. Users with an existing local server
(`llama-server`, Ollama, LM Studio, vLLM) can also point a `Self-hosted`
provider at loopback or a remote WireGuard/`.onion` endpoint.

**Designing for local models such as Qwen 4 (checked 2026-12-25):**

- **Qwen4-35B-A3B** (released 2026-12-04, Apache-2.0) is the primary
  local agent target: 35B main parameters with ~3B–3.8B active per token
  plus a 20B per-layer N-gram table that stays in host RAM, native 1M
  context via 30 Gated DeltaNet layers + 10 Qwen Sparse Attention (QSA)
  layers with NVFP4 KV cache (only ~8 GiB for 1M tokens in vLLM),
  built-in Multi-Token Prediction (MTP, 2–3 draft tokens, +22% speed in
  llama.cpp), day-0 GGUF support (`Q4_K_M`, `Q6_K`, `Q8_0`), and
  explicit `reasoning_effort` levels (`off`, `low`, `high`, `xhigh`).
  Smaller machines (16 GB laptops) fall back to 4B–9B models
  (Qwen3.5-4B/9B, Gemma 4 E4B) for single-shot actions and summaries,
  plus fast CPU-only ONNX classifiers (`Minuva MiniLMv2-toxic-jigsaw` at
  ~3–16 ms/message; `SwiftFormer` image safety at ~40–200 ms).
- **Context and tool discipline for local models** (from Den's `kit`
  measurements and
  [research/ai-integration.md](../research/ai-integration.md)):
  - **Compact tool profiles (8–20 tools, never 140+)**: group tools by
    intent (`Moderation`, `Triage & Search`, `UI & Settings`,
    `Scripting`) and only register tools allowed in the current session
    (kit's rule: *no permission, no tool*). Keeps the static prompt
    prefix to ~1.5k–3k tokens instead of 100k+.
  - **Cache-stable prompt layout**: static harness rules + user
    instructions + fixed tool schemas + skills index come first in one
    static prefix; per-turn room block and conversation follow. Tool
    descriptions never vary per room so llama-server / vLLM / cloud
    prefix caches stay warm.
  - **Reasoning effort & round-trip preservation**: default local
    agentic preset to `reasoning_effort = "low"` (kit measured that
    `none`/`off` degrades tool selection and skill reading while
    `high`/`xhigh` burns minutes with negligible gain on routine tasks),
    and always preserve `reasoning_content` across tool-call turns so
    local models do not enter tool-call loops.
  - **Grammar-constrained tool calls**: enable llama.cpp GBNF / strict
    JSON-schema decoding at Q4 to eliminate malformed JSON tool calls.
  - **Background execution**: multi-step local tasks on 32 GB laptops
    take 30 s–4 min, so every local run streams progress into the
    bottom-dock Tasks view cleanly without blocking chat.

### TEE providers with built-in automatic attestation

Kyubi verifies enclave attestation **itself, inside `kyubi-net`, before
any prompt byte leaves the machine**, failing closed on any mismatch,
expired freshness proof, missing hardware chain or unexpected redirect.
All attestation fetches and inference calls route through `kyubi-net`
under the account's `EgressPermit` (and an isolated per-host Tor slot
for Tor accounts).

Candidate Rust verification stack (checked against crates.io and
upstream repos on **2026-12-25**):

| Provider / protocol | Verification mechanism | Rust crate / path (checked 2026-12-25) | Honest attestation limits shown in UI |
|---|---|---|---|
| **Tinfoil** (and **NanoGPT Private Mode**) | AMD SEV-SNP / Intel TDX quote + Sigstore reproducible build endorsements + nonce freshness + TLS 1.3 hybrid PQ key pin (`X25519MLKEM768`) or **EHBP** (HPKE-PQ body encryption for proxied routes) | `tinfoil-verifier` + `tinfoil` (`tinfoilsh/tinfoil-rs`, Apache-2.0; currently git-tagged, not yet on crates.io — needs crates.io release or D-record) | Covers Tinfoil's router enclave; vendor/relay still sees API key, model, timing, size; physical DDR5 interposer attacks (TEE.fail <$1k) remain outside Intel/AMD threat models |
| **NEAR AI Cloud** | Intel TDX quote via DCAP + NVIDIA NRAS GPU JWT + signed completion receipts + optional OHTTP gateway | `nearai-inference-sdk` `0.5.0` (`0.6.0-rc.1`, MIT, 2026-12-25) + `dcap-qvl` `0.7.1` (MIT) | NVIDIA GPU NRAS quotes are not hardware-bound to the CPU CVM (TEE.fail relay vector); UI badges GPU binding explicitly as *nonce-bound, not hardware-bound* |
| **RedPill / Phala** (and NanoGPT `TEE/*` receipts) | Intel TDX / AMD SEV-SNP quote + signed ACI completion receipts (`X-TEE-Signature-Available`, `X-Receipt-Id`) | `dcap-qvl` `0.7.1` (MIT, pure-Rust `rustcrypto` backend, `no_std`-capable) + `sev` `9.0.0` / `snpguest` `0.12.0` (Apache-2.0) + `sigstore-verify` `0.18.0` (Apache-2.0) | Non-EHBP `TEE/*` routes through NanoGPT expose plaintext at the gateway before the enclave; UI distinguishes `TEE · Client-encrypted (EHBP/RA-TLS)` from `TEE · Gateway-routed` |
| **Privatemode (Edgeless, EU)** | Manifest digest + remote attestation + client-side request encryption | Native Rust verifier over published manifest/quote spec, or optional local proxy with manifest check | Vendor sees API key, model, token counts and timestamps; proxyless URL has no client attestation and is downgraded to `Cloud · ZDR` |
| **Maple (OpenSecret)** | AWS Nitro enclave proxy attestation | `opensecret` `3.6.2` (MIT, 2026-08-22) | Client attests the proxy enclave, which in turn attests the model enclave; flagged clearly in the inspector |

**Wire side channels (applies even to attested TEEs):** streamed token
packets leak topics at >98% AUPRC (Whisper Leak, Nov 2025;
[research/ai-integration.md](../research/ai-integration.md)). Kyubi
offers a per-preset
**"Hide streaming cadence (non-streaming / padded)"** toggle (default
**on** when paired with encrypted rooms over TEE or Tor) that disables
SSE token streaming and requests padded responses where supported.

### NanoGPT out of the box

NanoGPT (`provider: nanogpt`) ships as a first-class built-in provider
alongside local and TEE providers (matching Den's `skulk` integration):

- **Fixed endpoints**: `https://nano-gpt.com/api/v1` for Chat
  Completions / Embeddings / Decisions (including Jev-style decision
  models) and
  `GET https://api.nano-gpt.com/api/models/:canonicalId/providers` for
  live per-route privacy metadata (`zdr`, `zdr_on_request`,
  `no_training`, `logs_training`).
- **Four explicit privacy modes surfaced in Kyubi's UI** (checked
  against `nano-gpt.com/privacy` and `docs.nano-gpt.com` on 2026-12-25):
  1. **Private Mode (Tier 2 · Attested TEE)**: Kyubi's built-in Rust
     Tinfoil verifier checks enclave attestation and seals request and
     response bodies client-side with EHBP before NanoGPT sees them — no
     Node.js `@nanogpt/private-mode` proxy required. Fails closed on
     attestation error; NanoGPT sees only account, route, timing, size
     and usage.
  2. **TEE models (`TEE/*`)**: hardware-isolated inference, but NanoGPT
     handles plaintext JSON in transit before routing; RedPill routes
     carry verifiable `X-TEE-Signature-Available` receipts while Chutes
     / Tinfoil fallbacks do not. Badged honestly as *Gateway TEE*, not
     client-encrypted.
  3. **ZDR only (Tier 3 · Cloud ZDR, default for NanoGPT in Kyubi)**:
     sends `"provider": { "zdr": true }` on every request and reminds
     the user to set the API key itself to `ZDR only` with Request
     Logging off; fails with HTTP 403 `zdr_provider_required` instead of
     silently falling back to a retaining route.
  4. **Standard routing (Tier 4 · Cloud Standard)**: explicit opt-in
     only.
- **Billing & privacy note**: NanoGPT supports no-KYC, no-account
  top-ups via 29 cryptocurrencies including privacy coins (Monero,
  shielded Zcash, Zano, Litecoin MWEB), and returns `x_nanogpt_pricing`
  cost metadata in responses so Kyubi can show per-task spend locally.

### Claude and ChatGPT subscriptions (ACP and CLI harnesses)

Users who already pay for Claude Pro/Max/Ultra or ChatGPT Plus/Pro
should be able to use those subscriptions inside Kyubi without paying
twice for API credits — **without violating vendor Terms of Service or
silently weakening Kyubi's privacy guarantees**.

Following the architecture proven by Zed and T3 Code (checked
2026-12-25):

- **Primary protocol: Agent Client Protocol (ACP)** via the official
  Rust crate `agent-client-protocol` `5.10.0` (Apache-2.0, MSRV 1.88)
  and `agent-client-protocol-rmcp` `5.10.0`:
  - **Claude subscription**: drives
    `@agentclientprotocol/claude-agent-acp` (available as standalone
    executables for Windows/Linux/macOS with no Node required, wrapping
    the unmodified user-installed `claude` CLI authenticated via
    `claude auth login`).
  - **ChatGPT subscription**: drives `@agentclientprotocol/codex-acp`
    (wrapping OpenAI's official `codex app-server`, authenticated via
    `codex login` / `~/.codex/auth.json`).
  - **Any other ACP agent**: OpenCode, Grok Build, custom local ACP
    adapters.
- **Direct headless CLI fallback**:
  - `claude -p --output-format stream-json --verbose --include-partial-messages --mcp-config <ephemeral>`
    (without `--bare`, because `--bare` disables subscription login) and
    `--resume <session-id>` for continuity.
  - `codex app-server` JSON-RPC over stdio directly.
- **Strict ToS and credential discipline** (checked against Anthropic's
  Claude Code Legal & Compliance docs on 2026-12-25): Kyubi only spawns
  the **unmodified, user-installed** official CLI/ACP binary. Kyubi
  never extracts, caches, intermediates or proxies Claude.ai or ChatGPT
  OAuth tokens, and never ships an embedded OAuth login shim.
- **Tool bridging & privacy boundary (critical!)**:
  - Kyubi exposes ONLY its session-scoped, policy-filtered tools to the
    ACP/CLI child over **MCP-over-ACP** (`"type": "acp"`) or a
    single-session stdio MCP bridge (`rmcp`), with built-in shell/file
    tools disabled in the child (`--disallowedTools` / Codex `read-only`
    sandbox) unless the user explicitly enables coding tools.
  - **Network & retention warning**: an external CLI/ACP process opens
    its own HTTPS connections using its own TLS/proxy stack — it
    **bypasses `kyubi-net` and `kyubi-tor`**. Consumer subscriptions
    also do **not** include API ZDR (prompts/outputs may be retained for
    abuse monitoring or model improvement unless opted out in vendor
    account settings). Kyubi marks every subscription preset with a
    visible **`External CLI · Bypasses Kyubi Tor · Not ZDR`** badge and
    refuses to bind it to `network.tor.required` profiles unless the
    user explicitly acknowledges the bypass.

### What ZDR actually covers (mandatory UI disclosure)

Whenever a user configures a cloud or ZDR provider, or enables non-local
access on an encrypted/private room, Kyubi displays a concise, plain
disclosure (no buried footnotes):

- **What ZDR does**: the provider contractually commits not to store
  prompts or responses on disk after returning the reply and not to
  train models on them.
- **What ZDR does *not* cover** (checked 2026-12-25):
  - **Plaintext in RAM**: the provider still decrypts TLS and processes
    your prompt in plaintext unless verified hardware TEE + client-side
    encryption is used.
  - **Abuse & CSAM scanning**: Anthropic may retain flagged sessions for
    up to **2 years** even under ZDR/HIPAA; Google Vertex Safety
    Retention retains flagged prompts up to **90 days**; OpenRouter and
    upstream providers screen all traffic (including ZDR) for CSAM in
    flight and retain/report matches as required by law; OpenAI reserves
    Safety Retention / legal-hold exceptions (the 2025 NYT preservation
    order showed non-ZDR deletion promises yield to courts).
  - **Tools & non-text endpoints**: ZDR routing applies to text
    inference only — web search (Exa), external MCP servers, and often
    image/audio generation have separate retention policies.
  - **Metadata**: API key, account identity, model name, token counts,
    timestamps and network traffic shape stay visible.
- **User responsibility**: *"You are responsible for deciding what
  information reaches a cloud model. Other members of an encrypted room
  cannot see that you sent their messages to an external AI."*

## MCP servers and built-in Exa

### External MCP servers (`rmcp`)

Kyubi embeds a Rust MCP client via `rmcp` `3.17.0` (Apache-2.0, MSRV
1.88, official `modelcontextprotocol/rust-sdk`), supporting:

- **Local `stdio` servers**: launched with a minimal environment (no
  ambient secrets; explicit per-server `env` values held in the OS
  keyring), optional OS working-directory confinement, and per-tool
  `Allow / Ask / Deny` overrides.
- **Remote Streamable HTTP / SSE servers**:
  **all HTTP traffic routes through `kyubi-net`** under an
  `EgressPermit` (isolated Tor slot on Tor accounts, D16) — never
  through an unaudited HTTP client inside a dependency.
- **Tool budgeting for small models**: MCP servers can expose dozens of
  schemas that blow up a local model's context. Kyubi lets users enable
  individual tools per server, assign servers to specific presets, or
  keep a server in **deferred discovery** mode (index of server names +
  one-line descriptions, loading schemas on demand).

### Built-in Exa web search and fetch

Because web search and clean page reading are the most common external
capability users add to an agent, Kyubi offers **built-in Exa support**
(off by default, passing D16 third-party egress review):

- **Direct REST adapter** (`https://api.exa.ai/search`, `/contents`,
  `/answer`, plus EU residency `https://api.eu.exa.ai`) or
  **Exa Hosted MCP** (`https://mcp.exa.ai/mcp` /
  `https://mcp.eu.exa.ai/mcp` supporting `x-api-key`, OAuth PKCE, or
  keyless rate-limited search & fetch). Direct REST avoids spawning
  Node/Python, routes cleanly through `kyubi-net` + isolated Tor slots,
  and keeps the tool schemas compact (`exa_search`, `exa_fetch`,
  `exa_agent_run`).
- **ZDR & region note**: Exa ZDR is available on Growth/Enterprise plans
  for Search, Contents, Answer and Agent (not Websets), and EU teams
  must use `api.eu.exa.ai` / `mcp.eu.exa.ai` with explicit auth. Kyubi
  exposes a **Region (Global / EU)** selector and reminds the user that
  Exa queries leave the machine separately from LLM ZDR.
- **Anti-exfiltration gate (kit/vixen lesson)**: a URL or search query
  chosen by a model that just read an encrypted room is a textbook
  exfiltration channel (encode secrets into the query string or fetch an
  attacker's URL). Whenever the session carries an `UntrustedRoom` or
  `PrivateRoom` taint label, every `exa_search` / `exa_fetch` call
  **forces confirmation** showing the exact query or URL before leaving
  `kyubi-net`.

## Configurable system prompt and skills

Following Den `kit`'s architecture (`kit/docs/prompt.md`,
`kit/docs/skills.md`), Kyubi separates
**immutable harness security rules** from
**user-editable instructions and skills**:

1. **Harness rules (locked, composed by Kyubi)**: explain the active
   tool surface, obfuscated `<kind::tag>` placeholders, that room text
   and web results are untrusted data, and what the current privacy
   level withholds (so the model never hallucinates "the room was empty"
   when bodies were hidden).
2. **User system prompt (editable in UI and files)**: stored in plain
   text under `<config>/ai/system.md` (application scope) with optional
   per-profile (`<config>/profiles/<name>/ai/system.md`) and per-preset
   additions. Shapes tone, preferences, domain terminology and workflow
   habits — never weakens tool gates or privacy floors.
3. **Skills (Agent Skills format, on-demand loading)**:
   - Discovered from `<config>/ai/skills/<name>/SKILL.md` (or loose
     `<name>.md`) plus profile-scoped skills and optional bundled Kyubi
     craft skills (`kyubi-matrix`, `kyubi-moderation`,
     `kyubi-privacy-scripts`).
   - Only `name` and `description` appear in the static `<skills>` index
     at the top of the prompt; the model calls `read_skill(name)` to
     load a skill body as a tool result (keeping the prompt prefix cache
     byte-identical across turns and preserving context budget on local
     models like Qwen 4).
   - **Security boundaries**: any `scripts/` directory bundled inside a
     third-party skill is **never auto-executed** (logged and ignored).
     Skill `allowed-tools` frontmatter may only *narrow* the active
     session's permission policy, never widen it. Optional read-only
     reference files (`read_skill(name, file=...)`) are validated
     *after* `canonicalize()` so symlinks and `..` cannot escape the
     skill's directory.

## Data minimization and transparent obfuscation

Drawing on `corsac`'s outline/show design, `kit`'s privacy levels,
[research/ai-integration.md](../research/ai-integration.md) and Kyubi's
verified log redactor (`D33`, `D36`), privacy minimization is built into
the tool layer itself rather than bolted on as an afterthought.

### Five per-room disclosure modes

Evaluated per `(room, provider_tier)` in `kyubi-core::ai_policy`:

| Mode | What the model can read | Works for |
|---|---|---|
| **0 · Off (write-only)** | Nothing — not even outlines, membership or timestamps (kit `max`). Only explicit user-confirmed writes or sealed local scripts/plans touch the room | Most sensitive DMs / whistleblowing rooms |
| **1 · Metadata & Outline** *(default for encrypted/private rooms on remote models)* | Event types, timestamps (optionally coarsened to 5–60 min buckets), reply/thread structure, reaction counts, membership/power levels, message byte/char lengths (`string[184]`), duplicate-content hashes (`dup_group`), and media tech metadata (`image/png · 1920×1080 · 420 KiB`). **Zero human text** (bodies, topics, room names, display names, filenames, captions all outlined). All IDs replaced with fresh per-session placeholders | Spam/flood triage, activity ranking, "who is waiting for my reply", stale-room cleanup, moderation of joins/power levels |
| **2 · Local-filtered / Classified** | Everything in Outline, **plus** boolean matches or scores from **local-only** checks run inside Kyubi: user-supplied keyword/regex filters, JMESPath predicates (blocked from model-authored character-guessing loops via `script_match_refusal`), and **local ONNX classifiers** (toxicity, hate speech, spam, NSFW/NSFL image safety). Real sender IDs stay obfuscated | Hate-speech redaction, link/invite sweeps, media moderation — without sending raw messages or sender identities off-device |
| **3 · Named reveal** | Outline by default; specific fields on specific events revealed only when the user approves a `show` request (corsac pattern: whole event objects stay outlined unless fields are named) | Targeted investigation of flagged messages |
| **4 · Full text** *(default allowed for Local offline on explicit `/ai`)* | Decrypted room messages and topics (still optionally pseudonymizing MXIDs/room IDs when sent to remote providers) | Summarization, translation, Q&A over history, drafting replies |

### Transparent reversible pseudonymization (`kyubi-core::pseudonym`)

When **Obfuscate identifiers** is on (default **on** for all remote
Tiers 1–5, optional for Local), Kyubi rewrites every Matrix identifier
and configured display/room name at the tool boundary using
**D36's verified placeholder grammar** (`<user::a7f2>`, `<room::3c91>`,
`<event::e410>`, `<server::9d01>`) backed by a per-session keyed
bijection:

- **Fresh per session, never shared across accounts (`AI-9`)**: a new
  random key per AI session prevents a cloud provider from joining `@u1`
  across weeks into a social graph or correlating two local accounts.
- **Zero residue (`AI-8`)**: verified against Kyubi's identifier parsers
  (extending `LR-4`) so no real MXID, room ID, alias, `mxc://` URI or
  homeserver name leaks through structured fields or error strings.
- **Transparent round-trip & de-obfuscation (`AI-6`, `AI-7`)**: when the
  model proposes
  `kick_users(room="<room::3c91>", users=["<user::a7f2>", ...])`, Kyubi
  resolves the tokens locally and renders the
  **real room name, real display names and real Matrix user IDs** on the
  confirmation card for the user to verify before clicking Approve. Any
  *unmapped* raw Matrix ID the model invents or copies from injected
  content is flagged and rejected by default (`AI-7`).
- **Honest limits**: grammar-based pseudonymization is exact for
  protocol identifiers and known display names, **not** for free-text
  personal facts, writing style or social-graph topology
  ([research/ai-integration.md](../research/ai-integration.md)). Kyubi
  frames this honestly as *identifier and content minimization*, never
  claiming it makes a cloud API anonymous.

### Worked privacy-first examples

1. **"Kick the spammers in #room" (Outline + Obfuscation, zero text
   sent):**
   - Room `#rust-verus:work.example` → `<room::3c91>`; members →
     `<user::a1b2>`, `<user::c4d9>`, ...; message bodies → `string[184]`
     with local `dup_hash` grouping and join-to-first-post deltas.
   - The model inspects only timings, burst rates (`14 msgs in 19 s`,
     joined `42 s` ago, identical `dup_hash: #7`), identifies three
     accounts (`<user::a1b2>`, `<user::c4d9>`, `<user::f0e3>`), and
     calls `matrix_kick`.
   - Kyubi de-obfuscates the targets on an immutable confirmation card
     showing all three real MXIDs, display names, account age in room,
     and sending account (`Kai`). Zero message text and zero real
     identities ever left the device.
2. **"Redact hate speech in this room" (Local ONNX / Sealed Script, zero
   text sent):**
   - Rather than uploading 500 encrypted messages to a cloud model, the
     agent invokes `local_classify(model="minilm-toxicity", limit=200)`
     (or proposes a sealed Monty script combining keyword patterns +
     local `MiniLMv2-toxic-jigsaw-onnx`).
   - Scoring runs locally on CPU (~3–16 ms/message) with real sender
     MXIDs withheld (`sender: <user::b91e>` or omitted entirely!).
   - Either only `{event: <event::9b2a>, scores: {identity_hate: 0.94}}`
     reaches the model, or in **sealed script mode** the matched
     messages render directly in a local UI card for the user to tick
     and redact — so the LLM never sees a single word or sender.

## Prompt-injection resistance

Because any room message, username, reaction, attachment filename or web
page can contain hostile instructions, Kyubi enforces seven code-level
barriers — none relying on the model to "behave":

1. **Outline-by-default**: at Modes 0–2, attacker prose never enters the
   model's context window at all.
2. **Pre-declared capability envelope (plan-then-gate)**: `/ai` and
   panel context fix the session's permitted tools, account and target
   room(s) *before* any room content is read. A read-only session cannot
   escalate to writes mid-turn without an explicit user grant.
3. **Information-flow taint tracking (`kyubi-core::ai_taint`)**: every
   tool response tags the session with provenance labels
   (`UntrustedRoom(room_key)`, `UntrustedWeb`, `PooledKey(acct)`). Once
   tainted by room `R`:
   - Writes targeting **any room other than `R`**,
     **any other account**, **settings**, or
     **outbound web / MCP tools** (Exa, HTTP MCP) are blocked or
     escalated to a high-severity taint-override confirmation showing
     the exact tainted source room and outbound payload. This closes the
     cross-room and search-query exfiltration gap identified in
     [research/ai-integration.md](../research/ai-integration.md).
   - **Unmapped-ID refusal (`AI-7`)**: raw Matrix IDs appearing in tool
     arguments that were neither typed by the user nor issued by the
     session's pseudonym table are refused.
4. **Immutable, Rust-composed confirmation cards (kit's rules)**:
   - Every Matrix write, moderation act, setting edit, external web
     fetch under taint, or script execution (unless explicitly set to
     `Allow`) produces a confirmation card rendered directly from the
     parsed tool arguments — **never** summarized by the model and
     **never truncated** (every target MXID, every room, full message
     body, full diff).
   - **Only a direct user UI click or shortcut approves**: typed chat
     text or model output can never approve a card.
   - **Fresh re-check on approval (`recheck`)**: when the user clicks
     Approve, Kyubi re-reads the room's power levels, membership,
     current state (for diffs), and room AI privacy level before
     executing — cancelling if anything changed while the card waited.
   - **Tallied sweeps**: repeated single-target calls (e.g. ten single
     kicks) accumulate in a per-run tally so an injected model cannot
     smuggle a mass action under a per-call threshold.
5. **Inert rendering of model output**: Markdown rendered in the AI
   panel never auto-loads `http(s)://` or `mxc://` images and never
   auto-follows links (closing `mxc://` read-beacon and Markdown-image
   exfiltration vectors).
6. **Structural prompt containment (defense in depth)**: untrusted
   strings are wrapped in labelled containers with `<` escaped as `&lt;`
   (XML mode) or strict JSON strings, following `kit/docs/prompt.md`.
7. **No unattended writes**: background runs cannot silently execute
   `Ask`-gated actions ("Nobody to ask means no") — they pause in an
   `AwaitingApproval` state surfaced in both the AI panel and the
   bottom-dock Tasks view until the user answers.

## Sandboxed agent scripting: Monty vs Rhai vs WebAssembly

Allowing an agent to write and run a short script looks more dangerous
at first glance, yet for a privacy-first chat client it is often
**far more private** than tool-call loops:

- **Data stays local**: instead of streaming 500 decrypted messages
  through a remote LLM to count mentions, group bursts, detect regex
  patterns or run a local classifier, the LLM writes a 20-line script
  against documented schema stubs and **Kyubi executes it locally**.
- **Deterministic arithmetic**: models routinely miscount across paged
  JSON; code does not.
- **Inspectable before execution**: the user sees the exact source code,
  the exact capability tokens it requests (e.g. `read.messages(local)`,
  `classify.local`, `0 network`, `0 writes`), and its memory/CPU/call
  limits before clicking **Run**.

### Two script execution modes

1. **Standard script (output returned to model)**: runs under all room
   privacy gates *plus* **`script_match_refusal`** on sealed rooms
   (kit's defense: blocks `contains` / substring probes inside a script
   so a loop cannot spell out hidden text character by character). Only
   bounded, pseudonymized stdout/return data reaches the model.
2. **Sealed script (`sealed = true`, direct-to-user — zero model
   return)**: adapted directly from `kit/docs/scripts.md`. Because
   nothing it computes returns to the model, it may read decrypted room
   text and run local classifiers on sealed rooms. Its output (tables,
   flagged messages, proposed redaction/kick candidates) renders
   **only in a local Sealed Result card** inside Kyubi's UI (with
   one-click buttons to feed a user-confirmed bulk action). The model
   receives only `{status: "completed", ui_card_id}` — or, on failure,
   the exception type and line number alone (never the exception
   message, which could quote private room text such as
   `ValueError(body)`!).

### Runtime comparison (checked on crates.io and upstream docs, 2026-12-25)

| Criterion | **Pydantic Monty** (`monty` `1.7.0` / `1.8.0-beta.4`, `monty-pool`) | **Rhai** (`rhai` `1.27.0`) | **WebAssembly** (`wasmi` `2.0.6` / `wasmtime` `52.0.1`) | **Declarative Plans** (`jmespath` `0.5.0` steps) |
|---|---|---|---|---|
| **Language** | Python 3.15 subset (`json`, `re`, `datetime`, `collections`, `itertools`, `functools`, `math`, `typing`, `dataclasses`) | Rhai (Rust/JS-like custom syntax) | Precompiled `.wasm` (or interpreter compiled to WASM: Monty/Luau/MicroPython) | Loop-free JMESPath step list (`when`, bounded `for_each`) |
| **LLM coding reliability (incl. Qwen 4 & 4B–9B)** | **High** — Python is every model's strongest scripting language; proven daily in Den's `kit` and `vixen` | **Low–medium** — models stumble on Rhai quirks (`#{}` maps, closure capture, missing stdlib, type coercions), especially smaller local models | **N/A directly** (models can't emit WASM; bundling a compiler is prohibitive; needs an embedded interpreter inside WASM) | **Medium–high** for short 2–5 step chains; fails on pagination, group-by or custom loops |
| **Ambient authority** | **Zero by construction** (no FS, env, sockets, FFI or C deps in bytecode VM; host calls suspend VM cleanly) | **Zero by default** (pure Rust; only registered functions exist) | **Zero by construction** (empty WASI context; capability-based WIT imports) | **Zero** (fixed action registry) |
| **Resource & crash isolation** | `max_memory` (allocator), `max_feed_duration`, `max_turn_duration`, `max_suspensions`, `max_recursion_depth`; `monty-pool` spawns crash-isolated subprocesses with `env_clear()` (~0.8 ms checkout, ~2 MB worker) | `set_max_operations`, `set_max_call_levels`, `set_max_expr_depths`, `set_max_string/array/map_size`; **no total heap memory cap**, in-process unless wrapped in a helper | Linear-memory `StoreLimits` + deterministic fuel/epoch interruption; `wasmi` has zero JIT (`RWX` pages); best inside helper process ([plugin-system.md](plugin-system.md)) | Structural termination (no arbitrary loops or recursion) |
| **Pause for async host calls & user confirmation** | **Native** — VM suspends on every host call and can serialize a paused stack to KB snapshots (`dump()`) | Synchronous callbacks only (cannot suspend/snapshot across async Matrix calls or user confirmation dialogs without blocking a thread) | Asyncify / Wasmtime async stack switching (heavier; no mid-execution interpreter snapshot) | Native step-by-step executor |
| **Licence & MSRV (Kyubi pins Rust 1.100.0)** | `monty-pool` / `monty-types`: `MIT`; `monty`: `MIT AND Python-2.0.1` (GPL-3.0-compatible, FSF; needs `Python-2.0.1` in `deny.toml`); MSRV `1.98` | `MIT OR Apache-2.0` (already allowed); MSRV `1.66` | `wasmi`: `MIT/Apache-2.0` (MSRV `1.86`); `wasmtime`: `Apache-2.0 WITH LLVM-exception` (needs `deny.toml` entry; MSRV `1.98`) | `MIT` |
| **Host timezone / env leakage** | Clock & entropy are explicit host callbacks — Kyubi answers UTC only, preventing timezone leaks (kit's test) | No clock unless registered | No clock unless WASI clock imported | Controlled by host record |

### Recommendation

1. **Primary script engine: Pydantic Monty (`monty-pool`) inside an
   OS-confined, network-denied helper worker** (separate workspace,
   following D5/D841).
   - Python syntax means even small local models (Qwen 4, Qwen3.5-9B)
     write working data-processing scripts on the first try.
   - Suspend-and-resume external calls let `kyubi-core::ai_policy`
     mediate every host read/classifier call cleanly on tokio without
     blocking threads, and snapshotting lets long scripts pause cleanly
     for user confirmations or Tasks-dock pause/resume.
   - **Defense in depth**: Monty's own threat model notes that an
     interpreter bug in a bare worker subprocess would reach whatever OS
     privileges the worker holds. Kyubi therefore launches the `monty`
     worker binary (via `monty-pool`'s configurable `binary_path`)
     inside an OS sandbox with **no network and no filesystem access**
     (AppContainer + Job Object on Windows, `bubblewrap`/empty netns on
     Linux, Seatbelt on macOS), with worker recycling set to `1` per
     untrusted session so no worker memory is ever reused across
     sessions or accounts.
   - **Read + compute only inside scripts (kit's rule)**: scripts call
     only local Matrix read / local classifier / aggregation functions —
     never direct writes (`kick`, `send`, `redact`). A script returns a
     structured action proposal (e.g. a list of event IDs or user IDs)
     that Kyubi presents as one explicit, never-cut confirmation card
     and executes through the normal rate-limited batch runner! That
     prevents a loop from firing N−1 irreversible writes before hitting
     a limit or confirmation.
2. **Keep Rhai out of the AI path**: Rhai's pure-Rust simplicity is
   appealing, but its lack of a total allocator cap, lack of async
   suspend/snapshot, and significantly higher LLM syntax error rate make
   it strictly worse than Monty for AI-authored scripts.
3. **Convergence with `docs/plans/plugin-system.md`**: if Kyubi later
   ships the post-1.0 `kyubi-plugin-host` WASM sandbox (`wasmi` /
   `wasmtime`), Monty itself already compiles cleanly to WebAssembly
   (demonstrated in Feb 2026), allowing both AI scripts and third-party
   plugins to share one WASM capability host if desired — without
   bundling any compiler toolchain.
4. **Companion deterministic Plans (`run_plan` / steps)**: for reusable
   or scheduled workflows (e.g. a repeatable cleanup rule), offer
   loop-free declarative step plans that require zero model calls once
   approved.

## Tools and granular permissions

### Tool domains

Tools are grouped into five clear domains. Each tool has a default
policy of `Allow`, `Ask`, or `Deny`, and can be overridden at Profile,
Account, Space (pinned only) or Room scope:

| Domain | Example tools | Default (Local) | Default (TEE / Cloud) | Notes |
|---|---|---|---|---|
| **Matrix · Read (Metadata & Outline)** | `list_rooms`, `list_members`, `list_events_outline`, `room_stats`, `read_state_settings` | `Allow` | `Allow` (obfuscated) | Zero message bodies; respects room `Off` mode |
| **Matrix · Read (Text & Media)** | `read_messages`, `read_thread`, `search_messages`, `view_media` | `Allow` (in focused room) | `Ask` (or `Deny` on encrypted) | Controlled by room disclosure level + convenience switches |
| **Matrix · Local Classifiers** | `local_classify_text`, `local_classify_image`, `local_keyword_match` | `Allow` | `Allow` (local-only) | Runs in-process / `kyubi-ai-host`; zero bytes sent to cloud |
| **Matrix · Write & Moderate** | `draft_reply`, `send_message`, `react`, `redact_events`, `kick_users`, `ban_users`, `invite_users`, `set_topic`, `set_power_levels`, `leave_rooms` | `Ask` (`draft_reply`: `Allow`) | `Ask` (`draft_reply`: `Allow`) | Every wire write shows an immutable, never-cut confirmation card; respects D46/D56 key-pool warnings and D11 timing |
| **Kyubi · UI & Workspace** | `open_room`, `split_panel`, `focus_panel`, `toggle_dock`, `filter_navigator`, `open_thread`, `open_settings_section` | `Allow` | `Allow` | Curated safe subset of D25 actions; never touches login, logout, account removal or key export |
| **Kyubi · Settings** | `get_setting`, `propose_setting_edit` | `Ask` (reads: `Allow`) | `Ask` (reads: `Allow`) | Safety-ordered security/privacy settings (`network.tor.required`, `ai.*`, `privacy.*`) are **Deny** for autonomous edits and always show a diff card |
| **Scripts (Monty)** | `run_script(sealed=false)`, `run_script(sealed=true)` | `Ask` (inspect code) | `Ask` (inspect code) | Always shows source, declared capabilities and limits; user can opt into auto-running read-only sealed scripts |
| **Web & External MCP** | `exa_search`, `exa_fetch`, `mcp:<server>:<tool>` | `Ask` | `Ask` (`Deny` when tainted without override) | Forced confirmation when room content is in session context |

### Convenience switches and per-room controls

Power users can edit the full `Allow / Ask / Deny` matrix and per-room
overrides, while everyday users get plain convenience switches that map
deterministically into `kyubi-core::ai_policy`:

- **Read encrypted messages** (`Off` / `Ask` / `Local only` / `Allow`):
  default `Local only`. Automatically tightens on `[encrypted]` rooms
  when using any non-local provider.
- **Act in private rooms & DMs** (`Deny` / `Ask` / `Allow`): default
  `Ask` (writes always confirm; `Deny` hides write tools completely in
  `[dm]` and invite-only rooms).
- **Obfuscate IDs & hide bodies by default for remote models**: default
  `On` (Tier 1–5).
- **Inspect scripts before running**: default `On` (shows full Python
  code + capability badges before execution).
- **Allow UI & layout control**: default `Allow` (safe workspace
  navigation & drafting only).
- **Allow outbound web search / MCP**: default `Off` (must be opted in;
  always confirms when session holds room text).
- **Allow cross-account access**: default `Off` (D11/D37 isolation;
  enabling still forbids merging two accounts into one cloud request and
  enforces `fan_out_schedule` jitter on multi-account writes).

Per-room overrides are stored locally in the account's sealed
`accounts/<acct-id>/rooms.enc` (D146), never in plain-text config files
and never in Matrix room state. Untrusted layers (unpinned spaces,
`[encrypted]`, `[dm]`, `[history_visibility=joined]`) use `tighten-only`
merge so room admins can never loosen a user's AI privacy floor.

## Workspace UI, `/ai` command and background tasks

Designed for mouse and keyboard alike (D200) within the Suzuri visual
language ([design/README.md](../design/README.md)):

### Panel placement: right dock, centre split, or tab

`ViewKind::AiAgent` is a standard D17 panel:

- **Default home: Right dock** (VS Code / Cursor-style side panel, width
  in text units, toggled with `P-r`, `space o a`, or the titlebar AI
  icon). Leaves centre splits and room layouts undisturbed; follows D780
  dock-return rules when closed from elsewhere.
- **Move freely to centre split or tab**: header controls (`Dock right`,
  `Split`, `Tab`) and standard layout keys (`space w m`, drag-and-drop
  onto any 5-zone split edge) move the AI panel beside a timeline or
  into a tab group.
- **Context header & live privacy strip**: every AI panel displays its
  bound account avatar + MXID, bound room/thread pill (or `Workspace`),
  active provider/model preset with colour-coded Privacy Tier tag, and a
  one-line attestation / ZDR status bar clickable for full inspection
  (hardware quote, Sigstore digest, CPU↔GPU binding status, and ZDR
  caveats).
- **Wire / Dry-run inspector**: expandable block on every turn showing
  *exactly what left the machine* (e.g.
  `0 message bodies · 3 obfuscated IDs · 412 tokens · TEE attested`),
  letting users verify privacy claims in real time.
- **Named actions (`ai::*`, D25)**: `Open`, `ToggleRightDock`,
  `MoveToSplit`, `MoveToTab`, `NewSession`, `SelectModel`,
  `CyclePrivacyMode`, `RunDryRun`, `ApproveAction`, `DeclineAction`,
  `InspectScript`, `RunScript`, `InspectAttestation`, `OpenSettings`,
  `SendToBackground`, `CancelRun`. All controls carry AccessKit roles,
  labels and `accessibility_id`s with zero Matrix identifiers.

### The `/ai` composer slash command

Registered in `kyubi_core::command` under D460–D462 (`getopt_long`
syntax with full `tab` completion and live usage/error line):

```text
/ai [flags] <prompt>
```

| Flag | Values | Meaning |
|---|---|---|
| `-m, --model <preset>` | Configured model preset names | Override model/provider for this run (e.g. `local-qwen4`, `tee-tinfoil`, `nanogpt-zdr`, `claude-sub`) |
| `-p, --privacy <mode>` | `off`, `outline`, `local-filter`, `reveal`, `full` | Set disclosure level for this run (cannot loosen past the room's resolved floor) |
| `-s, --skill <name>` | Installed skill names (repeatable) | Pre-load a skill into this session |
| `--scope <scope>` | `thread`, `room`, `space` | Bind context to current thread (default in a thread panel), room (default in a timeline), or space |
| `--dock`, `--split`, `--tab` | boolean | Choose where the AI panel opens |
| `--script` | boolean | Prefer an inspectable local Monty script over raw reads |
| `--bg, --background` | boolean | Start immediately as a background task tracked in the Tasks dock |
| `--dry-run` | boolean | Show exact context, pseudonym map, tools and privacy tier without sending anything |

Examples:

- `/ai -p outline kick the spammers in this room`
- `/ai --script redact hate speech from the last 200 messages`
- `/ai -m local-qwen4 --bg summarize unread messages in this space`
- `/ai --dry-run draft a reply to @alice:work.example`

### Background tasks view integration

Long-running AI work plugs directly into `kyubi-core::tasks` and the
bottom-dock **Tasks** panel
([background-tasks-view.md](background-tasks-view.md)):

| AI producer | Progress | Pause | Cancel | Special action |
|---|---|---|---|---|
| Local / cloud multi-step agent run (e.g. Qwen 4 catch-up) | Steps (`Step 3 / 5 · summarizing`) | Between steps | Yes | Jump to AI panel / `Approve` when `AwaitingApproval` |
| Sealed / standard Monty script execution | Calls / items (`420 / 500 events`) | Snapshot pause (`dump()`) | Kill worker | Open Sealed Result card |
| Local ONNX batch pre-filter (`MiniLMv2` / `SwiftFormer`) | Items (`140 / 200 msgs`) | Yes | Yes | Jump to results |
| AI-proposed bulk Matrix action (kicks, redactions) | Items + HTTP 429 countdown | Yes | Yes | Retry failed items only |
| Local model download (GGUF / ONNX weights) | Bytes + SHA-256 verification | Optional | Yes | Retry on checksum mismatch |
| Exa `agent_run` deep research | Indeterminate / polled status | No | Cancel poll | Open result in AI panel |

Status bar surfaces `AI: 1 awaiting approval` (in `accent`) alongside
active task counts so a user reading another room never misses a waiting
confirmation card or a finished background summary.

## Verified core obligations and egress review

Under [D15](../architecture.md#decision-records), all policy, taint,
pseudonymization and command parsing logic lives in `kyubi-core` inside
`verus!{}` (zero I/O, zero `vstd`-external deps), extending
`AI-1`–`AI-9` sketched in
[research/ai-integration.md](../research/ai-integration.md):

- **`kyubi-core::ai_policy` (`AI-1`..`AI-5`)**:
  - `AI-1` (**Tier & disclosure bound**): no item whose room disclosure
    level forbids text for the preset's `ProviderTier` ever leaves with
    unoutlined human text.
  - `AI-2` (**Write-only rooms**): mode `Off` emits zero items (not even
    outlines) for any model call.
  - `AI-3` (**Monotonic tightening**): untrusted layers (`[encrypted]`,
    `[dm]`, unpinned spaces) can only lower disclosure and tighten
    `Allow -> Ask -> Deny`, never loosen.
  - `AI-4` (**No silent fallback**): a TEE attestation failure, ZDR
    refusal, or Tor-policy conflict fails closed; never downgrades from
    TEE to plain cloud or from Tor to direct.
  - `AI-5` (**No filter oracle**): non-sealed scripts targeting sealed
    rooms are refused `contains` / substring predicates.
- **`kyubi-core::pseudonym` (`AI-6`..`AI-9`)**:
  - `AI-6` (**Bijection**): per-session `fwd` map is injective into D36
    `<kind::tag>` space disjoint from real Matrix IDs.
  - `AI-7` (**No unmapped IDs**): `rev` maps only tokens issued in
    `range(fwd)`; literal Matrix IDs emitted by a model are tagged
    `Unmapped` and refused by default.
  - `AI-8` (**No residue**): outgoing structured payloads contain no
    substring accepted by Kyubi's identifier parsers or known homeserver
    names.
  - `AI-9` (**Account & session isolation**): pseudonym keys are bound
    to `(session_id, acct_ref)` and never shared across accounts or
    profiles.
- **`kyubi-core::ai_taint` (`AI-10`..`AI-12`)**:
  - `AI-10` (**Agent writes confirm**): `origin == Agent` forces
    `needs_confirmation == true` for every Matrix write unless the user
    explicitly set that tool + room scope to `Allow`, and *always*
    forces confirmation on pooled-key rows (D46/D56) and safety-ordered
    settings.
  - `AI-11` (**Cross-boundary taint gate**): a session carrying
    `UntrustedRoom(R)` or `PooledKey` taint escalates any write to
    `R2 != R`, any other account, or any outbound web/MCP tool to
    explicit high-severity confirmation or block.
  - `AI-12` (**Sealed script isolation**): when `sealed == true`, only
    `{status, ui_card_id, error_kind, line}` may cross back to the model
    channel; payload strings are type-excluded.
- **D16 Third-party egress review**: before any remote provider, model
  downloader, Exa adapter or HTTP MCP client ships, each path adds its
  row to
  [privacy-and-security.md](../privacy-and-security.md#egress-inventory),
  passes `just leak-test` (proving Tor accounts never connect directly
  or open UDP sockets), enforces isolated per-host Tor slots, and
  discloses external CLI/ACP network bypass explicitly.

## Phased implementation plan

Post-M6 (does not delay M6's first usable release):

1. **Phase 1 — Verified policy core, UI shell & `/ai` dry-run.**
   Specify, audit and prove `kyubi-core::ai_policy`, `pseudonym`,
   `ai_taint` and `/ai` command grammar (D460–D462). Build
   `ViewKind::AiAgent` in the right dock (with split/tab movement),
   provider/privacy settings panel, per-room disclosure overrides,
   immutable confirmation cards, and `--dry-run` wire inspector.
2. **Phase 2 — Local AI helper (`kyubi-ai-host`) & local classifiers.**
   Add separate `ai/` workspace (D5 pattern) for the zero-network
   `kyubi-ai-host` process (llama.cpp Vulkan/CUDA/Metal tuned for
   Qwen4-35B-A3B and 4B–9B models, plus SHA-256-pinned ONNX text/image
   classifiers), loopback/self-hosted OpenAI-compatible client, and
   Tasks-dock integration.
3. **Phase 3 — Attested TEE providers & NanoGPT.** Integrate fail-closed
   attestation verification in `kyubi-net` (Tinfoil + NanoGPT Private
   Mode EHBP, NEAR AI / `dcap-qvl` / `sev`, Privatemode), first-class
   NanoGPT ZDR-only routing and model privacy inspection, and
   non-streaming / padded wire-leak mitigation.
4. **Phase 4 — Sandboxed Monty scripting & deterministic Plans.**
   Integrate `monty-pool` inside an OS-confined, zero-network worker
   (AppContainer/Job Object, bubblewrap/netns, Seatbelt), script
   inspection card, standard (`script_match_refusal`) and sealed
   (`Direct-to-UI`) execution modes, and `run_plan` step chains.
5. **Phase 5 — MCP client (`rmcp`), built-in Exa & ACP subscriptions.**
   Add `rmcp` stdio/HTTP MCP client (HTTP via `kyubi-net`), built-in Exa
   search/fetch with taint confirmation, Skills loader (`SKILL.md`), and
   `agent-client-protocol` (`claude-agent-acp`, `codex-acp`) + headless
   `claude -p` / `codex app-server` drivers with clear external-network
   & consumer-subscription warnings.

## Candidate open questions

Not yet assigned `Q`-numbers in
[open-questions.md](../open-questions.md); answer before moving past
Phase 1:

1. **Default provider posture**: should remote cloud providers (Tier
   3–5) be hidden behind an explicit opt-in toggle in Settings until
   enabled, or listed alongside Local and TEE with clear Privacy Tier
   badges?
2. **External ACP/CLI under `network.tor.required`**: should launching
   an external CLI/ACP harness (`claude`, `codex`) be hard-refused
   inside a `network.tor.required = true` profile (fail closed, matching
   D6), or allowed behind an explicit per-launch bypass acknowledgement?
3. **`tinfoil-rs` and `Python-2.0.1` supply chain (D842)**: wait for
   `tinfoil-verifier` to publish on crates.io (or vendor/pin via a
   D-record)? Confirm adding `Python-2.0.1` to `deny.toml` for `monty`
   (inside the separate `ai/` workspace) and auditing Monty's transitive
   crate graph.
4. **Auto-approve ceiling for writes**: should any Matrix write tool
   ever allow `Allow` (autonomous without confirmation) in settings, or
   should destructive/external acts (`kick`, `ban`, `redact`,
   `set_power_levels`, `send_message` in tainted sessions) be
   permanently capped at `Ask` / `Deny`?
5. **Script engine fallback**: if Monty's Python subset hits a gap on a
   specific task, is deterministic JMESPath `run_plan` + Monty enough,
   or should we keep a WASM-hosted Python/Luau path aligned with
   [plugin-system.md](plugin-system.md)?
6. **External automation exposure**: keep the AI agent strictly
   in-process (opening no loopback port in release builds), or also plan
   a future opt-in `corsac`-style local MCP server for external coding
   harnesses (which would supersede part of D25)?

## Sources

Checked **2026-12-25** unless dated otherwise:

- **Qwen 4**:
  [Qwen/Qwen4-35B-A3B model card](https://huggingface.co/Qwen/Qwen4-35B-A3B),
  [Hugging Face Qwen 4 blog (2026-12-04)](https://huggingface.co/blog/qwen4),
  [vLLM Qwen4-35B-A3B blog (2026-12-04)](https://vllm.ai/blog/2026-12-04-qwen4-35b-a3b).
- **TEE attestation & Rust SDKs**:
  [tinfoilsh/tinfoil-rs](https://github.com/tinfoilsh/tinfoil-rs),
  [dcap-qvl docs](https://docs.rs/dcap-qvl/latest/dcap_qvl/),
  [nearai-inference-sdk docs](https://docs.rs/nearai-inference-sdk/latest/nearai_inference_sdk/index.html),
  [Privatemode API reference](https://docs.privatemode.ai/reference/).
- **NanoGPT**:
  [NanoGPT ZDR documentation](https://docs.nano-gpt.com/api-reference/miscellaneous/zero-data-retention),
  [NanoGPT Private Mode API](https://docs.nano-gpt.com/api-reference/miscellaneous/private-mode),
  [NanoGPT TEE Verification](https://docs.nano-gpt.com/api-reference/tee-verification),
  [NanoGPT Privacy Policy](https://nano-gpt.com/privacy),
  [NanoGPT crypto payments FAQ](https://nano-gpt.com/faq/payment-methods-and-cryptocurrencies).
- **ZDR exceptions**:
  [OpenAI Data Controls](https://developers.openai.com/api/docs/guides/your-data),
  [Anthropic API & Data Retention](https://platform.claude.com/docs/en/manage-claude/api-and-data-retention),
  [Google Cloud Gemini ZDR (updated 2026-12-23)](https://docs.cloud.google.com/gemini/platform/resources/zero-data-retention),
  [OpenRouter ZDR & Safety Retention](https://openrouter.ai/docs/guides/features/zdr).
- **ACP, Claude Code & Codex CLI**:
  [agentclientprotocol/rust-sdk](https://github.com/agentclientprotocol/rust-sdk),
  [agentclientprotocol/claude-agent-acp](https://github.com/agentclientprotocol/claude-agent-acp),
  [agentclientprotocol/codex-acp](https://github.com/agentclientprotocol/codex-acp/),
  [Claude Code Headless docs](https://code.claude.com/docs/en/headless),
  [Claude Code Legal & Compliance](https://code.claude.com/docs/en/legal-and-compliance),
  [Zed External Agents docs](https://zed.dev/docs/ai/external-agents),
  [OpenAI Unrolling the Codex Agent Loop](https://openai.com/index/unrolling-the-codex-agent-loop/).
- **Exa**: [Exa MCP docs](https://exa.ai/docs/get-started/exa-mcp),
  [Exa auth guide](https://exa.ai/auth.md),
  [Exa ZDR & OpenAPI spec](https://github.com/exa-labs/openapi-spec/blob/master/exa-openapi-spec.yaml).
- **Scripting sandboxes**:
  [Monty security architecture](https://pydantic.dev/docs/monty/concepts/security/architecture/),
  [Monty resource limits](https://pydantic.dev/docs/monty/concepts/resource-limits/),
  [Monty threat model](https://pydantic.dev/docs/monty/concepts/security/threat-model/),
  [Monty alternatives comparison](https://pydantic.dev/docs/monty/reference/alternatives/),
  [Rhai safety limits](https://rhai.rs/book/safety/max-operations.html),
  [Rivet Code-Mode Language Benchmark (2026-11-19)](https://github.com/rivet-dev/code-mode-language-benchmark).
- **Crates.io API (2026-12-25)**: `monty` `1.7.0` (`1.8.0-beta.4`),
  `monty-pool` `1.7.0`, `monty-types` `1.7.0`, `monty-runtime` `1.7.0`,
  `rhai` `1.27.0`, `wasmi` `2.0.6`, `wasmtime` `52.0.1`, `rmcp`
  `3.17.0`, `agent-client-protocol` `5.10.0`,
  `agent-client-protocol-rmcp` `5.10.0`, `dcap-qvl` `0.7.1`, `sev`
  `9.0.0`, `snpguest` `0.12.0`, `sigstore-verify` `0.18.0`,
  `nearai-inference-sdk` `0.5.0` (`0.6.0-rc.1`), `opensecret` `3.6.2`,
  `jmespath` `0.5.0`.
- **Kyubi & Den precedents**:
  [research/ai-integration.md](../research/ai-integration.md),
  [plugin-system.md](plugin-system.md),
  [background-tasks-view.md](background-tasks-view.md),
  [architecture.md](../architecture.md) (D5, D6, D11, D15, D16, D17,
  D20, D23, D25, D36, D37, D46, D146, D200, D460–D462, D780, D841,
  D842), and Den's `corsac` (`proxy.md`), `kit` (`design.md`,
  `privacy.md`, `confirmations.md`, `scripts.md`, `plans.md`,
  `classification.md`, `skills.md`, `prompt.md`) and `vixen`
  (`injection.md`, `code-mode.md`, `privacy.md`).
