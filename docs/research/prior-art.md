# Research: prior-art (2026-11-28)

> Research record made on 2026-11-28 by a research agent, before the
> design docs were written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Scope and evidence

All findings were checked on 2026-11-28. **Verified** means I read the
primary source: spec pages and changelogs, MSC markdown, crates.io API,
docs.rs, upstream source or README. **Metadata** means matrix.org's
client index (`/ecosystem/clients/`, the `feature-*` CSS classes on each
card). Projects self-report that data, so it can be stale. **Secondary**
means third-party aggregators (matrixdocs.github.io, linuxlinks,
whatsnew.fyi, rustutils): search snippets only, never the sole support
for a claim. **Inferred** means my reasoning. The per-client matrix.org
detail pages show the same feature list for every client, so they are
template text and I cite none of them.

## Part 1: Clients

| Client | Stack | Latest seen | Multiple accounts online | Keyboard / tiling | Threads / spaces | Config | Privacy notes |
|---|---|---|---|---|---|---|---|
| Element Web/Desktop | TS, matrix-js-sdk | web v1.12.36 (2026-11-24) | No. Desktop `--profile Work` runs a separate instance (verified, README) | Conventional; Ctrl-K search | Yes / yes (metadata) | `config.json` plus a SettingsStore with levels `device > room-device > room-account > account > room > config > default` (verified, docs/settings.md); `feature_*` labs flags | Default device name leaks host/path + browser + OS (web, via UAParser) or "brand Desktop: platform" (desktop) (verified, source). `default_device_display_name` overrides it, with no templating |
| Element X (Android/iOS) | Kotlin/Swift on matrix-rust-sdk | Android v26.11.1, iOS 26.11.3 | Android: experimental v25.10.0, announced v26.10.0; account switcher showing other accounts' unread counts; multi-account verification. iOS: feature flag and coordinator rework in 26.10/26.11 (verified, CHANGES.md) | Mobile | Thread list ~v26.04 (Android); spaces flags removed (verified changelog) | n/a | Requires Simplified Sliding Sync |
| Fractal | Rust, GTK4, matrix-rust-sdk | 14.3 (2026-10-26) | Yes (metadata) | Fractal 14: Enter in the room filter opens the first result | No threads: issue #1240 "Support threads" is open; metadata lists neither threads nor spaces | GSettings (inferred) | Secret Service keyring (secondary) |
| Nheko | C++20/Qt, mtxclient | v0.12.1 (2025-08-11) | Separate profiles via `-p name`, CLI only, one per instance (verified README) | Ctrl-K room switcher | "Crude" threads since 2022; spaces yes (metadata) | INI (not checked) | D-Bus plugin API (Linux) |
| gomuks | Go, mautrix-go; backend plus web/terminal frontends | v26.11.1 (2026-11-18) | One account per backend. The Electron wrapper runs several backends with an in-app switcher (verified FAQ) | Terminal frontend experimental, needs a separate backend (verified README) | Yes / yes (metadata) | Backend config file; can run as a remote "bouncer" | Backend holds keys; basic-auth web UI |
| iamb | Rust, matrix-sdk | 0.13.1 (2026-10-21, MSRV 1.96) | One profile per process (`-P admin`); profiles declared in `config.toml` | Vim modes; `:split/:vsplit/:only/:resize`; tabs `:tab/:tabedit/:tabnext`; startup `layout` with restore (verified iamb.1/iamb.5) | Yes / yes (`:spaces`, `:space child set`) | TOML; per-profile `aliases, dirs, layout, macros, settings, theme` merged over global (verified) | `settings.proxy.url` takes SOCKS or HTTP(S). **Default device name is `"iamb on {hostname}"`** (verified src/worker.rs), which leaks PII |
| Cinny | TS/React, matrix-js-sdk | v4.12.8 (2026-10-25) | No. Issue #66, open since 2021; maintainer put it on hold over OIDC, then said "planned in next release" (2026-07) | Discord-like | Threads not in metadata; spaces yes | n/a | |
| Commet | Flutter | v0.5.2 (2026-11-07) | "Multiple Accounts" (verified README); presentation not verified | | Threads, spaces, encrypted room search (README) | | |
| FluffyChat | Flutter, Matrix Dart SDK | v2.11.6 | Yes (metadata) | | Threads (since v2.3.0, secondary); spaces | | |
| NeoChat | Qt/Kirigami, libQuotient | 26.08.3 (2026-11-05) | Yes, switcher; notifications from all accounts (23.01); account labels (22.02) (KDE apps page) | Multiple rooms at once (KDE page) | KDE description still says threads are unsupported; spaces yes | KConfig | Has a proxy setting, but it can't be set before login (KDE Discuss): an anti-pattern for Tor users |
| Robrix | Rust, Makepad, matrix-sdk | v1.0.0-beta.7 (2026-11-14) | Not verified | Signature "dockable tabs" showing several rooms or threads at once (verified README) | Thread list, pinned list, spaces view (README) | | SSS-only |
| Thunderbird | Chat Core (JS) | 153 ESR | TB account model (metadata says multi-account) | | Weak; Mozilla FAQ (2024) says text-only with no dynamic back-scroll | | Weak evidence row |
| weechat-matrix / -rs | Python matrix-nio (old); Rust matrix-sdk plugin (new) | rs is "work in progress" | Multiple `/matrix server add` entries online at once (verified README) | WeeChat buffers/windows | rs: `/matrix threads list`, spaces exposed as buffer local vars (verified) | WeeChat `/set` options | WeeChat proxy (inferred) |
| **SchildiChat Revenge** | Kotlin/Compose on matrix-rust-sdk | v26.11.22 | **Native multi-account: merged inbox plus per-account filter, cross-account space merging** (verified README) | Fully keyboard-controllable, command mode, keybinding sections `global, appMessage, inbox, room, conversation, event, navigation, navigationItem, focus, list`, multi-window, CLI commands to a running instance | Threads, hierarchical spaces | | Closest prior art |
| Mirage (Qt/QML + matrix-nio, alpha) | | | Multiple accounts in one client; "sessions for accounts within the same client automatically verify each others" (verified README) | Customizable shortcuts for everything | | Themes with expressions | HTTP and SOCKS5 proxies including Tor |
| GPUI Matrix clients | Rust + GPUI | | theGrid: multi-account done, threads not done; Huddle: threads, calls; Rivet: early, AGPL | | | | Proof that matrix-sdk + GPUI works |

### Lessons

1. Multi-account is now table stakes, but most clients bolt it on as a
   switcher: Element X, NeoChat, gomuks's Electron backend manager.
   Separate instances (Element `--profile`, Nheko `-p`, iamb `-P`,
   gomuks) are the weakest form. SchildiChat Revenge is the model:
   per-account sessions under one merged inbox, filterable by account,
   with spaces of the same ID merged across accounts. Every row and
   composer needs an account identity marker so the user never sends
   from the wrong account.
2. Keyboard-first means a context-scoped keymap plus a command mode.
   iamb (vim windows, splits, tabs, saved layout) and SchildiChat
   Revenge (context sections, command palette, CLI-to-instance commands)
   are the references. GPUI's `key_context` and action dispatch map onto
   this directly.
3. Scoped config has precedent. Element's SettingsStore levels and their
   rule that "room administrators cannot force account-only settings",
   and iamb's per-profile overrides merged over global, are the closest
   Matrix analogues of VS Code scopes.
4. Privacy anti-patterns: default device names containing hostname, OS
   or browser (iamb, Element); proxy settings reachable only after login
   (NeoChat); single-process designs where the backend holds keys behind
   basic auth (gomuks).
5. SSS-only clients (Element X, Robrix) are fine for matrix.org and
   Synapse, but they break on servers without MSC4186. Keep a fallback
   to `/v3/sync`, or document the requirement.

## Part 2: Spec and MSC landscape

**Spec versions (verified changelogs).** Current is
**v1.19 (2026-07-08)**: mutual rooms (MSC2666), `m.key_backup` account
data (MSC4287), **image packs (MSC2545)**,
**encrypted history sharing (MSC4268)**, server-defined room directory
order (MSC4423).

- v1.18 (2026-03-25): OAuth account management (MSC4191), OAuth-aware
  clients (MSC3824), Device Authorization Grant (MSC4341), invite
  blocking (MSC4380), the MSC4153 recommendation to exclude
  non-cross-signed devices, the Policy Servers module (MSC4284),
  `m.recent_emoji` (MSC4356), the `is_animated` flag (MSC4230), report
  endpoint harmonization (MSC4277), redaction via `/send` (MSC4169),
  auto-forget (MSC4267).
- v1.17 (2025-12-18): `m.oauth` UIA type (MSC4312), legacy mentions
  removed (MSC4210), appservice device management (MSC4190/4326).
- v1.16 (2025-09-17): **room version 12** (MSC4289 creators get infinite
  power level and `additional_creators`; MSC4291 room IDs are the
  create-event hash with no domain; MSC4297 state res 2.1; MSC4304, now
  the default version), MSC4133 extended profiles, MSC4175 `m.tz`,
  MSC4222 `state_after`, MSC4311.
- v1.15 (2025-06-26):
  **OAuth 2.0 API (MSC3861 + MSC2964/2965/2966/2967)**, room summary
  (MSC3266), rich topics (MSC3765).
- Earlier: v1.13 reporting rooms (MSC4151) and reply fallbacks removed
  (MSC2781); v1.12 marked unread (MSC2867); v1.11 authenticated media
  (MSC3916); v1.7 reactions (MSC2677); v1.4 threads and edits; v1.2
  spaces.

**Unreleased, on spec main (verified newsfragments).** MSC4140 delayed
events with the `m.delayed_events` capability; MSC4354 sticky events;
MSC4278 media preview config; MSC3784 `m.policy` room type; MSC4452
`m.preview_url` capability; MSC4402 clients must follow 30x from
`.well-known`. Access tokens in the query string are no longer
supported.

**Status vocabulary** (spec.matrix.org/proposals). "Merged" means
accepted and spec PR merged, but not necessarily released. "Spec PR
Missing" and "Spec PR In Review" mean FCP passed but the text is not yet
in the spec. A grep of the v1.19 CS API spec finds no `m.poll.start`,
`m.beacon`, `m.rtc.member`, sliding sync or thread subscriptions.

| MSC | Topic | State (2026-11-28) | In spec | Stable identifiers | Unstable identifiers / `/versions` flag |
|---|---|---|---|---|---|
| 3440 (+3816, 3856) | Threads, thread list API | Merged | v1.4 | `m.thread`, `GET /v1/rooms/{id}/threads` | `io.element.thread`; flag `org.matrix.msc3440.stable` |
| 3771 / 3773 | Threaded receipts / notifications | Merged | v1.4 | `thread_id`, `unread_thread_notifications` | `org.matrix.msc3771`, `org.matrix.msc3773` |
| 4306 (+4308 SSS ext) | Thread subscriptions | In review | no | — | `/_matrix/client/unstable/io.element.msc4306/rooms/{roomId}/thread/{eventId}/subscription`; flag `org.matrix.msc4306`; push rules `.io.element.msc4306.rule.(un)subscribed_thread` |
| 1772 / 2946 | Spaces / hierarchy | Merged | v1.2 | `m.space.child/parent`, `/v1/rooms/{id}/hierarchy` | — |
| 4186 | Simplified Sliding Sync | FCP done, spec PR missing | no | — | `/_matrix/client/unstable/org.matrix.simplified_msc3575/sync`; flag `org.matrix.simplified_msc3575` (+`.stable`). Extensions split into MSC4508/4538/4543/4548/4551 (FCP done), MSC4480 sticky (proposed FCP), MSC4360 threads (in review) |
| 3861 family | OAuth 2.0 auth | Merged | v1.15, v1.17, v1.18 | `/v1/auth_metadata`, `m.oauth` | — |
| 4108 (+4388) | QR login + E2EE setup | 4108 proposed FCP; 4388 spec PR in review | no | `/v1/rendezvous` | `/_matrix/client/unstable/io.element.msc4388/rendezvous`, QR prefix `IO_ELEMENT_MSC4388`. The 2024 variant used `org.matrix.msc4108` |
| 3916 | Authenticated media | Merged | v1.11 | `/_matrix/client/v1/media/*` | `org.matrix.msc3916` |
| 1767 | Extensible events | FCP done, spec PR missing; sub-MSCs in review | no | `m.text` blocks etc. | prefix `org.matrix.msc1767`; room version `org.matrix.msc1767.10` |
| 3381 | Polls | FCP done, spec PR missing | no | `m.poll.start/response/end` | `org.matrix.msc3381.poll.*` with `org.matrix.msc1767.text` |
| 2545 | Image packs | Merged | v1.19 | `m.room.image_pack`, `m.image_pack.rooms` | `im.ponies.room_emotes`, `im.ponies.emote_rooms` |
| 3489 (+3488) | Live location | In review | no | `m.beacon_info`, `m.beacon` | `org.matrix.msc3672.beacon_info`, `org.matrix.msc3672.beacon`, `org.matrix.msc3488.location/ts/asset` |
| 4140 | Delayed events | Merged | unreleased (main) | `PUT /v3/rooms/{roomId}/delayed_event/{type}/{txnId}`, `/v1/delayed_events/{id}[/restart|/send|/cancel]`, `m.delayed_events` cap | `org.matrix.msc4140` (+`.stable`) |
| 4143 / 4195 / 4075 | MatrixRTC / LiveKit / RTC notifications | 4143 spec PR in review; 4195 FCP done; 4075 in review; 3401 obsolete | no | `m.rtc.slot`, `m.rtc.member`, `m.rtc.encryption_key`, `/v1/rtc/transports` | `org.matrix.msc4143.rtc.*`, `io.element.call.encryption_keys`; flags `org.matrix.msc4143(.stable)`, `org.matrix.msc4195.stable` |
| 4354 | Sticky events (used by RTC) | Merged | unreleased | `sticky_duration_ms` | `org.matrix.msc4354` |
| 4133 | Extended profiles | Merged | v1.16 | `m.profile_fields` cap | `uk.tcpip.msc4133` |
| 2867 | Marked unread | Merged | v1.12 | `m.marked_unread` | `com.famedly.marked_unread` |
| 4153 | Invisible crypto | Merged | v1.18 (recommendation) | none | none |
| 4268 | History sharing on invite | Merged | v1.19 | `m.room_key_bundle`, `shared_history` | `io.element.msc4268.room_key_bundle`, `org.matrix.msc3061.shared_history` |
| 4289 / 4291 | v12 creators, hashed room IDs | Merged | v1.16 | room version `12` | `org.matrix.hydra.11` |
| 4284 | Policy servers | Merged | v1.18 | `m.room.policy` | `org.matrix.msc4284.policy` |
| 4151 / 4260 / 4277 | Report room / user / harmonize | Merged | v1.13 / v1.14 / v1.18 | `/v3/rooms/{id}/report`, `/v3/users/{id}/report` | — |
| 2676 / 2677 / 2781 / 4142 | Edits / reactions / reply-fallback removal / mentions | Merged | v1.4 / v1.7 / v1.13 / v1.16 | `m.replace`, `m.annotation` | — |
| 4380 | Invite blocking | Merged | v1.18 | `m.invite_permission_config` | `org.matrix.msc4380` |

**Pinned events.** MSC3088 is "Room subtyping" (WIP), not pinned events.
`m.room.pinned_events` is a state event in the current CS spec, and the
proposals table has no pinned-events MSC; I did not find its origin.
Related: MSC4238 (pinned events read marker, in review) and MSC4463
(obsolete).

**Also on the radar:** MSC3480 private device names (in review; device
names visible only to their owner); MSC4405 deprecating emoji SAS and
MSC4161 crypto terminology (both proposed FCP); MSC3814 dehydrated
devices (WIP); MSC4362 encrypted state (WIP); MSC4155 invite filtering
(in review).

**Client-relevant v12 consequences:** never derive a server name from a
room ID (use `via`); compute creator power from `m.room.create` sender
plus `additional_creators`, not from `m.room.power_levels`.

## Part 3: Extensibility architecture

### Prior art

- **Feature negotiation.** The spec says `unstable_features` "should
  only be used to advertise support for a feature which has not yet
  landed in the spec", that "servers can choose to enable some features
  only for some users, so clients should include authentication", and
  that clients should avoid unstable features in stable releases
  (verified, CS API `/versions`). MSC texts consistently use three
  tiers: spec version in `versions`, then the
  `org.matrix.mscNNNN.stable` flag, then the unstable flag with unstable
  identifiers. `/capabilities` covers server toggles on the stable side
  (`m.profile_fields`, `m.delayed_events`, `m.preview_url`).
- **ruma** 0.18.0 (2026-11-16, MSRV 1.89).
  `ruma::api::SupportedVersions { versions: BTreeSet<MatrixVersion>, features: BTreeSet<FeatureFlag> }`
  with `from_parts(&[String], &BTreeMap(source: String,bool))`.
  `FeatureFlag` is `#[non_exhaustive]`, implements `From<T: AsRef<str>>`
  and has `as_str()`. It has variants such as `Msc4186`
  (`org.matrix.simplified_msc3575`), `Msc4140`, `Msc4143Stable`, but
  **no MSC4306 variant**, so use
  `FeatureFlag::from("org.matrix.msc4306")` (source: docs.rs through a
  summarizer; some rows looked inconsistent). Compile-time
  `unstable-mscNNNN` cargo features exist for about 100 MSCs.
  `#[derive(EventContent)] #[ruma_event(type = "...", kind = MessageLike|State|..., alias = "...")]`:
  `alias` is "used during deserialization ... both its stable and
  unstable prefix", and the `.*` suffix plus `type_fragment` handle
  dynamic account-data types (verified docs).
- **matrix-sdk 0.20.0** (2026-11-25). `Client::supported_versions()`,
  `supported_versions_cached()`,
  `unstable_features() -> BTreeSet<FeatureFlag>`, `server_versions()`,
  `homeserver_capabilities()`, `available_sliding_sync_versions()`,
  `enabled_thread_subscriptions()`,
  `observe_events`/`add_event_handler`,
  `subscribe_to_custom_to_device_messages`. ClientBuilder offers
  `with_threading_support`, `with_enable_share_history_on_invite`
  (MSC4268, now default on) and `proxy()`, which supports
  **HTTP proxies only**. For SOCKS/Tor, pass
  `http_client(reqwest::Client)`, which is mutually exclusive with
  `proxy()` and `user_agent()`.
- **matrix-sdk-ui timeline.**
  `TimelineItemContent::{MsgLike, MembershipChange, ProfileChange, OtherState, FailedToParse*, CallInvite, RtcNotification}`,
  `MsgLikeKind::{Message, Sticker, Poll, Redacted, UnableToDecrypt, Other, LiveLocation}`,
  `OtherMessageLike::event_type()`,
  `EventTimelineItem::original_json()/latest_json()`.
  **Pitfall (verified source at tag matrix-sdk-ui-0.20.0):**
  `default_event_filter` returns `false` for unknown message-like types
  (`_ => false`) and for unknown `msgtype`s, while state events pass. A
  module registry must therefore install
  `TimelineBuilder::event_filter(|ev, rules| default_event_filter(ev, rules) || registry.accepts(ev))`.
  The docs add that types without a timeline-item representation "are
  not added no matter what the filter returns". I infer that custom
  types surface as `MsgLikeKind::Other`; this needs a test.
- **Element Web Module API** (`@element-hq/element-web-module-api`
  2.6.0). Modules declare `moduleApiVersion` semver and `load()`.
  `customComponents.registerMessageRenderer(eventTypeOrFilter, renderer, hints)`
  uses the first match and falls back to the original component. Modules
  register typed settings with a `Level`.
- **Zed/GPUI.** `actions!(ns, [A, B])` or
  `#[derive(Action)] #[action(namespace = ..., deprecated_aliases = [...])]`
  (needs serde `Deserialize` + `schemars::JsonSchema` unless `no_json`).
  `KeyBinding::new("cmd-k left", Action, Some("Context"))` supports
  chords. `.key_context("RoomView").on_action(cx.listener(..))`;
  dispatch bubbles from the focused node up. Settings use
  `trait Settings { fn from_settings(&SettingsContent) -> Self; fn register(cx); fn get(Option<SettingsLocation>, cx) }`,
  precedence Project > Server > User > Global > Default,
  `SettingsStore::json_schema`, and link-time registration via
  `inventory::collect!(RegisteredSetting)` (inventory 0.3.25).
- **VS Code** contribution points: `contributes.configuration` with
  `scope` = application | machine | machine-overridable | window |
  resource | language-overridable, plus `markdownDescription`,
  `enumDescriptions` and `deprecationMessage`.

### Proposed feature-module design (inferred recommendation)

```rust
pub trait FeatureModule: Send + Sync + 'static {
    fn id(&self) -> &'static str;                  // "msc3381.polls"
    fn gate(&self) -> Gate;                        // see below
    fn event_types(&self) -> &[EventTypeSpec];     // stable + unstable aliases, kind
    fn timeline_filter(&self, ev: &Raw<AnySyncTimelineEvent>) -> bool;
    fn renderers(&self, r: &mut RendererRegistry); // keyed by event type / msgtype / state type
    fn actions(&self, a: &mut ActionRegistry);     // gpui actions + palette entries + `when` ctx
    fn keybindings(&self) -> Vec<KeyBindingSpec>;  // default keymap fragment, per key_context
    fn settings(&self) -> SettingsContribution;    // schemars schema + defaults + allowed scopes
    fn composer_commands(&self) -> Vec<SlashCommand>;
    fn on_account_ready(&self, acct: &AccountHandle, cx: &mut App) {}
}
inventory::collect!(&'static dyn FeatureModule);
```

- `Gate = { build: cfg!(feature = "msc3381"), user_flag: setting "features.msc3381" (default per maturity), server: Any[SpecVersion(V1_x), UnstableFlag("org.matrix.msc3381.stable"), UnstableFlag("org.matrix.msc3381")], capability: Option<&str>, room_version: Option<pred> }`.
  Evaluate it **per account** (each account is its own
  `matrix_sdk::Client` with its own `/versions`) and, where needed,
  **per room** (room-version features such as extensible events or v12
  semantics). Re-evaluate when `supported_versions_cached` refreshes.
  The resolved tier also selects the identifier set (stable or unstable)
  the module sends with.
- Ruma's `unstable-msc*` features are compile-time. Build with the
  needed ones on and put the runtime gate above them; this is the
  iamb/Element pattern of labs flags over compiled support.
- Renderer registry: chain into `TimelineBuilder::event_filter`, match
  on `TimelineItemContent` first, then fall back to `original_json()`
  deserialized into the module's ruma `EventContent` type. Always
  provide a generic fallback that shows the `body`/`m.text` text, as
  extensible events intend.
- Settings scopes, merging Element levels with VS Code `scope`.
  Precedence:
  `default < profile(config file) < user < account < space < room`, with
  a separate local-vs-synced axis (account data versus local file). Each
  setting declares its allowed scopes and whether a room or space admin
  may set it (Element's rule). Expose the JSON Schema for
  JSONC/YAML/TOML validation.
- Keybindings: modules contribute default keymap fragments per
  `key_context` (`Workspace`, `RoomList`, `Timeline`, `TimelineEvent`,
  `Composer`, `ThreadPanel`), following SchildiChat Revenge's sections.
  A command palette lists all module actions.

### Own-account key sharing (design input)

- Spec route (verified): MSC4268 in v1.19. The inviter builds a
  `RoomKeyBundle`, uploads it as an encrypted file and sends
  `m.room_key_bundle` to-device, but
  **only for sessions flagged `shared_history`** and
  **only to devices correctly cross-signed by their owner**. The crypto
  store exposes `build_room_key_bundle`, `receive_room_key_bundle`,
  `export_room_keys_stream`, `import_exported_room_keys`; Client exposes
  `get_pending_key_bundle_details_for_room`.
- Prior art: Mirage auto-verified accounts in the same client.
  User-signing keys and their signatures are "only visible to the user
  that it belongs to" (spec), so cross-verifying your own accounts
  reveals the link only to the signer's homeserver (inferred from that
  text).
- Local store-to-store copy of inbound group sessions is my inference.
  It works technically because Megolm sessions are not bound to a
  recipient, but it bypasses MSC4268's `shared_history` and
  sender-consent expectations, and imported keys may carry weaker
  authenticity shields. Make it opt-in, honor history visibility, and
  test the trust labelling.

## Pitfalls

1. **MSRV.** matrix-sdk 0.19.0+ and iamb 0.13.1 declare
   `rust_version = 1.96`; 0.18 needs 1.93;
   **0.16.1 is the newest that builds on Rust 1.90**. Upgrade the
   toolchain. How the Verus-pinned toolchain interacts with this is an
   open question.
2. The gpui crate on crates.io is 0.2.2 (2025-10-22), far behind Zed
   main, so expect a git dependency. gpui-component is 0.11.0
   (2026-11-23).
3. `ClientBuilder::proxy` is HTTP-only, so Tor needs a custom reqwest
   client. Set a neutral User-Agent yourself, because `http_client()`
   disables `user_agent()`. arti-client is at 0.48.0.
4. Device names: never default to hostname or OS. Ship a neutral
   `initial_device_display_name` (for example "kyubi") and let the user
   rename it.
5. Don't ship unstable identifiers without a stable migration path
   (MSC2867 explicitly asks clients to migrate
   `com.famedly.marked_unread`).

## Name check: "kyubi"

- crates.io: `kyubi`, `kyuubi`, `kyubi-core` and `kyubi-app` don't
  exist, and searches return 0 (verified API).
- The matrix.org clients index has no hit, and GitHub search for "kyubi
  matrix" returns 0.
- **Material collision:** kyubi.dev is a commercial Windows 10/11
  desktop app named "Kyubi" (on-device AI screen assistant, v0.0.6 early
  access, uses 九尾 branding). Same platform, same kind of product
  (desktop app), so there is real confusion and trademark risk.
- Near-homograph: apache/kyuubi (2.4k stars, distributed SQL gateway).
- Other GitHub uses: shiblisec/Kyubi (132 stars, Nginx alias traversal
  tool), RobThePCGuy/Kyubi (Magisk distribution for PC emulators),
  obynio/kyubi (Go yubikey-val).

## Key facts

- Latest Matrix spec is v1.19, released 2026-07-08; it added image packs
  (MSC2545), encrypted history sharing (MSC4268), mutual rooms
  (MSC2666), m.key_backup (MSC4287) (read-source-or-docs)
  <https://spec.matrix.org/v1.19/changelog/v1.19/>
- v1.18 (2026-03-25) added OAuth account management (MSC4191), Device
  Authorization Grant (MSC4341), invite blocking (MSC4380), MSC4153
  recommendation, Policy Servers (MSC4284) (read-source-or-docs)
  <https://spec.matrix.org/v1.19/changelog/v1.18/>
- v1.16 (2025-09-17) added room version 12: infinite creator power level
  (MSC4289), domainless room IDs (MSC4291), state res 2.1 (MSC4297);
  default room version 12 (read-source-or-docs)
  <https://spec.matrix.org/v1.19/changelog/v1.16/>
- v1.15 (2025-06-26) added the OAuth 2.0 authentication API per MSC3861
  and sub-proposals (read-source-or-docs)
  <https://spec.matrix.org/v1.19/changelog/v1.15/>
- Unreleased spec main contains MSC4140 delayed events endpoints and
  m.delayed_events capability, and MSC4354 sticky events
  (read-source-or-docs)
  <https://github.com/matrix-org/matrix-spec/tree/main/changelogs/client_server/newsfragments>
- MSC4186 Simplified Sliding Sync: FCP done, spec PR missing; unstable
  endpoint /_matrix/client/unstable/org.matrix.simplified_msc3575/sync,
  flag org.matrix.simplified_msc3575 (read-source-or-docs)
  <https://github.com/matrix-org/matrix-spec-proposals/blob/main/proposals/4186-simplified-sliding-sync.md>
- MSC4306 thread subscriptions is in review; unstable endpoint
  /_matrix/client/unstable/io.element.msc4306/rooms/{roomId}/thread/{eventId}/subscription,
  feature org.matrix.msc4306 (read-source-or-docs)
  <https://github.com/matrix-org/matrix-spec-proposals/pull/4306>
- MSC4108 QR login is in proposed FCP and relies on MSC4388 unstable
  names: /_matrix/client/unstable/io.element.msc4388/rendezvous, QR
  prefix IO_ELEMENT_MSC4388 (read-source-or-docs)
  <https://github.com/matrix-org/matrix-spec-proposals/blob/main/proposals/4388-secure-qr-channel.md>
- MSC4143 MatrixRTC stable ids m.rtc.slot, m.rtc.member,
  m.rtc.encryption_key; unstable org.matrix.msc4143.rtc.*,
  io.element.call.encryption_keys; status Spec PR In Review
  (read-source-or-docs)
  <https://github.com/matrix-org/matrix-spec-proposals/blob/main/proposals/4143-matrix-rtc.md>
- MSC2545 stable m.room.image_pack and m.image_pack.rooms; unstable
  im.ponies.room_emotes and im.ponies.emote_rooms (read-source-or-docs)
  <https://github.com/matrix-org/matrix-spec-proposals/blob/main/proposals/2545-emotes.md>
- MSC3489 live location unstable org.matrix.msc3672.beacon_info /
  org.matrix.msc3672.beacon; still in review (read-source-or-docs)
  <https://github.com/matrix-org/matrix-spec-proposals/pull/3489>
- MSC4268 key bundles are sent only for shared_history sessions and only
  to devices correctly cross-signed by their owner; unstable
  io.element.msc4268.room_key_bundle (read-source-or-docs)
  <https://spec.matrix.org/v1.19/client-server-api/>
- m.room.pinned_events is in the CS spec; MSC3088 is 'Room subtyping'
  (WIP), not pinned events (read-source-or-docs)
  <https://spec.matrix.org/proposals/>
- Spec /versions: unstable_features advertise not-yet-specced features,
  may be per-user so clients should authenticate, and clients should
  avoid unstable features in stable releases (read-source-or-docs)
  <https://spec.matrix.org/v1.19/client-server-api/#get_matrixclientversions>
- matrix-sdk 0.20.0 released 2026-11-25 with rust_version 1.96; 0.19.x
  also 1.96; 0.18.0 1.93; 0.16.1 is the last with 1.88
  (read-source-or-docs)
  <https://crates.io/api/v1/crates/matrix-sdk/versions>
- ruma 0.18.0 released 2026-11-16, rust_version 1.89, with ~100
  unstable-mscNNNN cargo features (read-source-or-docs)
  <https://crates.io/api/v1/crates/ruma>
- ruma_common::api::SupportedVersions { versions:
  BTreeSet<MatrixVersion>, features: BTreeSet<FeatureFlag> } with
  from_parts; FeatureFlag is non_exhaustive and convertible from
  arbitrary strings (read-source-or-docs)
  <https://docs.rs/ruma-common/0.21.0/ruma_common/api/struct.SupportedVersions.html>
- ruma EventContent derive supports #[ruma_event(type, kind, alias)]
  where alias deserializes both stable and unstable type names
  (read-source-or-docs)
  <https://docs.rs/ruma-events/0.36.0/ruma_events/macros/derive.EventContent.html>
- matrix-sdk Client exposes supported_versions(),
  supported_versions_cached(), unstable_features(),
  homeserver_capabilities(), enabled_thread_subscriptions(),
  get_pending_key_bundle_details_for_room() (read-source-or-docs)
  <https://docs.rs/matrix-sdk/0.20.0/matrix_sdk/struct.Client.html>
- ClientBuilder::proxy supports only HTTP proxies; http_client() is
  mutually exclusive with proxy() and user_agent();
  with_enable_share_history_on_invite (MSC4268) is on by default
  (read-source-or-docs)
  <https://docs.rs/matrix-sdk/0.20.0/matrix_sdk/struct.ClientBuilder.html>
- matrix-sdk-ui default_event_filter drops unknown message-like event
  types and unknown msgtypes (_ => false); state events pass; custom
  filters should chain it (read-source-or-docs)
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-ui-0.20.0/crates/matrix-sdk-ui/src/timeline/controller/mod.rs>
- matrix-sdk-ui MsgLikeKind has Message, Sticker, Poll, Redacted,
  UnableToDecrypt, Other (custom), LiveLocation; EventTimelineItem has
  original_json()/latest_json() (read-source-or-docs)
  <https://docs.rs/matrix-sdk-ui/0.20.0/matrix_sdk_ui/timeline/enum.MsgLikeKind.html>
- Element Web settings levels in priority order: device, room-device,
  room-account, account, room, config, default (read-source-or-docs)
  <https://github.com/element-hq/element-web/blob/develop/docs/settings.md>
- Element Web Module API
  customComponents.registerMessageRenderer(eventTypeOrFilter, renderer,
  hints): first match wins, falls back to original component; package
  version 2.6.0 (read-source-or-docs)
  <https://github.com/element-hq/element-web/tree/develop/packages/module-api>
- Element Web default device name is built from host/path plus browser
  and OS (UAParser); Desktop uses brand + platform name; config
  default_device_display_name overrides it (read-source-or-docs)
  <https://github.com/element-hq/element-web/blob/develop/src/vector/platform/WebPlatform.ts>
- iamb default device display name is 'iamb on {hostname}'
  (read-source-or-docs)
  <https://github.com/ulyssa/iamb/blob/main/src/worker.rs>
- iamb has vim window commands :split/:vsplit/:only/:resize, tab
  commands, startup layout, per-profile config overrides, and
  settings.proxy supporting SOCKS or HTTP(S) (read-source-or-docs)
  <https://github.com/ulyssa/iamb/blob/main/docs/iamb.5>
- Element X Android: multi-account experimental in v25.10.0, announced
  in v26.10.0, with unread counts of other accounts shown
  (read-source-or-docs)
  <https://github.com/element-hq/element-x-android/blob/develop/CHANGES.md>
- SchildiChat Revenge (Kotlin/Compose on matrix-rust-sdk) targets full
  keyboard control, native multi-account with merged inbox and
  per-account filtering, cross-account space merging, multi-window,
  context-sectioned keybindings (read-source-or-docs)
  <https://github.com/SchildiChat/schildi-revenge>
- Mirage supports multiple accounts in one client, automatic
  verification between same-client accounts, and HTTP/SOCKS5 proxies
  including Tor (read-source-or-docs)
  <https://github.com/mirukana/mirage>
- gomuks supports one account per backend; Electron wrapper can run
  multiple backends with an in-app switcher (read-source-or-docs)
  <https://docs.mau.fi/gomuks/faq.html>
- Robrix uses Makepad + matrix-sdk with 'dockable tabs' for multiple
  rooms/threads and requires native sliding sync (read-source-or-docs)
  <https://github.com/project-robius/robrix>
- Cinny multi-account issue #66 open since 2021; maintainer cited OIDC
  as blocker, later said planned for next release (search-snippet-only)
  <https://github.com/cinnyapp/cinny/issues/66>
- Fractal threads support is an open issue (#1240); Fractal 14.3
  released 2026-10-26 (search-snippet-only)
  <https://gitlab.gnome.org/World/fractal/-/issues/1240>
- Existing GPUI Matrix clients: theGrid (multi-account, threads not
  done), Huddle, Rivet (search-snippet-only)
  <https://github.com/theCheeseboard/theGrid>
- GPUI key dispatch: actions! macro, KeyBinding::new(keystrokes, action,
  context) with chord sequences, .key_context() and .on_action();
  bindings bubble from focused node (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/gpui/src/key_dispatch.rs>
- Zed Settings trait: from_settings(&SettingsContent), register(cx),
  get(Option<SettingsLocation>); precedence Project > Server > User >
  Global > Default; registered via inventory::collect!
  (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/settings/src/settings_store.rs>
- VS Code configuration scopes: application, machine,
  machine-overridable, window, resource, language-overridable; default
  window (read-source-or-docs)
  <https://code.visualstudio.com/api/references/contribution-points>
- gpui on crates.io is 0.2.2 (2025-10-22); gpui-component 0.11.0
  (2026-11-23) (read-source-or-docs)
  <https://crates.io/api/v1/crates/gpui>
- crate names kyubi, kyuubi, kyubi-core, kyubi-app do not exist on
  crates.io; search returns 0 (read-source-or-docs)
  <https://crates.io/api/v1/crates/kyubi>
- kyubi.dev is a commercial Windows desktop app named Kyubi (AI screen
  assistant, v0.0.6 early access) (search-snippet-only)
  <https://www.kyubi.dev/>
- User-signing key and its signatures are only visible to the owning
  user (read-source-or-docs)
  <https://spec.matrix.org/v1.19/client-server-api/#cross-signing>
- MSC3480 'Make device names private' is in review (device names visible
  only to owner) (read-source-or-docs)
  <https://github.com/matrix-org/matrix-spec-proposals/pull/3480>

## Open questions

- Which Rust toolchain does the chosen Verus release pin, and can it
  coexist with matrix-sdk 0.19+/0.20 requiring Rust 1.96 (e.g., verified
  crates built separately with Verus's toolchain while the app uses
  stable >=1.96)?
- Do custom (unknown) message-like event types reach the matrix-sdk-ui
  timeline as MsgLikeKind::Other once a custom event_filter admits them,
  or are some dropped regardless (docs say types without a TimelineItem
  representation are never added)? Needs a test.
- Does locally copying inbound Megolm sessions between the user's own
  account stores produce acceptable authenticity/trust shields in
  matrix-sdk-crypto, and should it be restricted to shared_history
  sessions to match MSC4268 semantics?
- How do Fractal, Commet, FluffyChat and NeoChat present simultaneous
  accounts in the UI (unified list vs switcher)? Only SchildiChat
  Revenge (merged inbox) and Element X (switcher) were verified.
- Origin of m.room.pinned_events in the spec was not found in the
  proposals table.
- Exact stable identifier for user-level (personal) image packs in v1.19
  was not confirmed.
- Whether Synapse/MAS derive device display names from OAuth client
  metadata or User-Agent under MSC3861 (privacy impact for device
  naming) was not checked.
- Best way to embed Tor (arti-client 0.48.0) with matrix-sdk given
  ClientBuilder::proxy is HTTP-only: in-process SOCKS listener vs custom
  reqwest connector.
