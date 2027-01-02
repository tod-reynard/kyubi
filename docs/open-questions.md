# Open questions

Every question the design leaves open, in one place. A design document
that depends on an answer links here by ID instead of restating the
question. When a question is answered, record the answer and its date
here, update the documents that depended on it, and turn the answer into
a decision record in [architecture.md](architecture.md#decision-records)
if code will depend on it. IDs are never reused; an answered question
keeps its number.

Each entry says who can answer it: **user** (a choice only the project's
owner makes), **test** (a prototype or measurement settles it), or
**upstream** (it depends on another project's release or answer). The
document in brackets at the end of an entry is the one that raised it.

## Contents

- [For the user](#for-the-user)
- [Settled by a test or prototype](#settled-by-a-test-or-prototype)
- [Waiting on upstream](#waiting-on-upstream)

## For the user

- **Q1. What "sharing session keys" means.**
  *Answered by the user, 2026-11-29:* yes. Sharing session keys means
  letting one local account decrypt with Megolm room keys another local
  account holds, for rooms both are in, as
  [accounts-and-crypto.md](accounts-and-crypto.md#sharing-room-keys-between-own-accounts)
  designs it.

- **Q2. Kyubi's licence.** *Answered by the user, 2026-11-29:* GPL is
  acceptable. Kyubi is GPL-3.0-or-later, Zed's GPL crates and the GPL
  GPUI Matrix clients may be reused, and AGPL code may be reused too.
  Recorded as D21, superseding D3.

- **Q3. Installing tools on the development machine.**
  *Answered by the user, 2026-11-29:* install them. Installed on
  2026-11-29: Rust 1.100.0 through rustup with rustfmt and clippy; the
  Verus release 0.2026.11.22.1ce6a59 (zip checked against the SHA-256 in
  [verification.md](verification.md)) under `%LOCALAPPDATA% erus`, on
  the user PATH, with a minimal proof verified; cargo-deny 0.22.2,
  cargo-nextest 0.9.152, cargo-vet 0.10.3 and verusfmt 0.7.4 as prebuilt
  binaries through cargo-binstall (from Scoop); and the Visual Studio
  2022 Build Tools with the C++ workload through winget.

- **Q5. Profiles per window or per account.** A window has one active
  profile in the current design. Should an account be able to name its
  own default profile when several accounts share a window?
  [configuration.md] *Answered by the user, 2026-12-01:* per window
  only; then superseded the same day by D37, under which each account
  belongs to one profile and a window shows only its profile's accounts,
  so an account's profile is the one it belongs to.

- **Q16. A room joined by two local accounts in the room list.** One
  merged row with a chip per account, opening through the account last
  used for it, or one row per (account, room) context?
  [accounts-and-crypto.md] *Answered by the user, 2026-12-01:* neither
  as such. Kyubi browses with a navigator (D38): an account rail, space
  tabs and a room tree. In an all-accounts view a room joined by two
  accounts is listed once per account, each entry marked with its
  account, and the acting account is always unmistakable.

- **Q17. The default keymap preset.** Ship the vim-like preset (bare
  keys such as `j`, `k`, `r`, `e`, `space`, `f` on non-text elements) as
  the default, or a chord-only "standard" preset, with the other opt-in?
  The design recommends the vim-like preset. [ui-and-keyboard.md]
  *Answered by the user, 2026-11-29:* the vim-like preset is the
  default; `standard` is opt-in. Recorded as D28. *Since then:* `kyubi`
  is the default (D101, 2026-12-17), and Vim keys over a preset replace
  `vim-like` (D560, 2026-12-23).

- **Q18. Namespace for kyubi's own Matrix identifiers.** The
  settings-sync account-data type and its secret-storage name need a
  reversed-domain namespace. The project has no domain, and `kyubi.dev`
  belongs to an unrelated product, so `dev.kyubi.*` should not be used.
  [configuration.md] *Answered by the user, 2026-12-01:* defer. Kyubi
  writes no account data and settings sync stays unbuilt until the
  project controls a domain. Recorded as D39. *Of the `client_uri` of an
  OAuth login the user decided on 2026-12-22:* a page on GitHub Pages,
  recorded as D311. The namespace stays deferred.

- **Q19. Calls on proxy accounts.** MatrixRTC media over WebRTC bypasses
  a user's HTTP proxy and reveals the real IP to the media server. The
  design disables calls for `tor` and `tor-external` and defaults them
  off with a warning for `proxy`. Is that right? [features-and-mscs.md]
  *Answered by the user, 2026-12-03:* no calls on `proxy` accounts. Once
  a calls module exists, it is offered only to `direct` accounts;
  `proxy`, `tor` and `tor-external` accounts never get calls, so D16
  holds for every proxied account. Recorded as D48.

- **Q20. Accepted-but-unreleased MSCs in stable releases.** Which
  modules for MSCs that passed FCP but are not in a released spec
  version (polls with unstable identifiers, for example) ship enabled by
  default, given the spec's advice that clients avoid unstable features
  in stable releases? [features-and-mscs.md]
  *Answered by the user, 2026-12-03, for the first release:* both
  first-release modules that need unstable identifiers ship on by
  default: polls (MSC3381, `org.matrix.msc3381.poll.*`) and thread
  subscriptions (MSC4306 and MSC4308), the latter used only when the
  server advertises them. Each stays a module the user can turn off.
  Later releases decide again. Recorded as D49.

- **Q21. The shape of a key-share opt-in.** Directional (A to B does not
  imply B to A) or symmetric? The exact Tor rule (proposed in
  accounts-and-crypto.md's rule 6: if either account uses `tor` or
  `tor-external`, share only after an explicit per-pair linkability
  acknowledgement)? Should a space-level opt-in cover a room only when
  the room's `m.space.parent` and the space's `m.space.child` agree, or
  only after the user confirms the binding locally, since a space admin
  can attach any room? [verification.md, accounts-and-crypto.md]
  *Answered by the user, 2026-12-02:* neither a directional nor a
  symmetric opt-in. Keys are never copied: the signed-in accounts of a
  profile pool their keys locally, two-way, with no per-pair or per-room
  opt-in, on by default and turned off by `security.key_pool.enabled`.
  The Tor acknowledgement and the space-binding rule are moot, because
  pooled decryption sends nothing. The one remaining link, replying to,
  quoting or reacting to a pooled message, asks for confirmation each
  time. Recorded as D46, superseding D12's local copy.

- **Q22. Identifiers at rest in plain text.** `accounts.json` names
  homeservers, account settings files key room and space tables by ID
  (pre-v12 room IDs contain server names), and `session/windows.json`
  names contexts. Encrypt them, key them by opaque IDs, or accept plain
  text, perhaps only outside the built-in "private" profile?
  [privacy-and-security.md, configuration.md, ui-and-keyboard.md]
  *Answered by the user, 2026-11-30:* encrypt the state kyubi writes.
  The registry and the session layouts become `accounts.enc` and
  `session/windows.enc`, sealed under an installation key in the
  keyring; the files the user edits stay plain text with owner-only
  permissions. Recorded as D32. The room and space tables are to be
  sealed too since 2026-12-21 (Q420, D146).

- **Q23. Account-wide settings across windows with different profiles.**
  Settings whose effect is per account (presence, notification delivery,
  notification content) skip the profile layer, so one account has one
  value. Should a profile such as "private" be able to tighten them
  process-wide, for example by taking the safest value across all open
  windows' profiles? [configuration.md]
  *Answered by the user, 2026-12-01:* it does not arise. The owner's
  model is that accounts live inside profiles (D37), so an account is
  never shown under two profiles.

- **Q24. A centre with no panels.** A centre tab group with nothing open
  shows a start panel (recent contexts and the main keys), so the
  workspace is never empty. Should an explicitly empty centre be allowed
  instead, which changes the layout invariants? [verification.md,
  ui-and-keyboard.md] *Answered by the user, 2026-11-29:* no. The centre
  is never empty; the start panel stays. Recorded as D29.

- **Q25. What the log redactor redacts.** Which categories (user IDs,
  room IDs, aliases, event IDs, `mxc` URIs, server names, bearer tokens,
  `access_token` query values, others), which placeholders, and is the
  no-residue property (redacted output contains no further match)
  required? [verification.md] *Answered by the user, 2026-11-30:* every
  proposed category with the `<kind:tag>` placeholder, LR-4 required,
  and also the server names kyubi knows (its accounts' homeservers),
  matched exactly, instead of every hostname-shaped token. Recorded as
  D33.

- **Q26. Formatting for core types.** The orphan rule stops a shell
  crate implementing `Display` or `Debug` for a `kyubi-core` type. May
  `kyubi-core` hold a small formatting module outside `verus!`, or must
  every core value be mapped into a shell type to be printed? [rust
  skill, verification.md] *Answered by the user, 2026-11-29:*
  `kyubi-core` may hold one formatting module, `fmt`, outside `verus!`,
  with `Debug` and `Display` impls only. Recorded as D30.

- **Q27. Where the tracing filter comes from.** A setting, `RUST_LOG`,
  or both, given that no filter may disable the redactor? [rust skill]
  *Answered by the user, 2026-11-30:* the `advanced.logs.filter`
  setting, a `--log-filter` launch flag over it in every build, and
  `RUST_LOG` only in development builds; launch flags that override
  settings in general follow with the settings work. Recorded as D34.

- **Q28. Windows platform calls.** Which binding crate (`windows` or
  `windows-sys`) wraps `WerAddExcludedApplication`,
  `SetWindowDisplayAffinity`, owner-only directory ACLs and clipboard
  formats for secrets, and which kyubi crate creates the data
  directories and carries the ACL code? [rust skill,
  privacy-and-security.md] *Answered by the user, 2026-11-30:* the
  `windows` crate if it gives more safety or correctness and costs
  little to compile, which the registry source showed it does, in a new
  `kyubi-platform` crate that holds the platform calls. Recorded as D35.

- **Q29. NASM for `aws-lc-sys` on Windows.** Install NASM (needs
  approval) or build with upstream's checked-in prebuilt NASM objects,
  which puts upstream-built binaries in the build? [dependencies.md]
  *Answered by the user, 2026-11-29:* install NASM through Scoop. NASM
  3.02 was installed that day (`scoop install nasm`, `main` bucket), so
  aws-lc-sys assembles its code from source and the `prebuilt-nasm`
  feature stays off.

- **Q30. Pluggable transports.** Which transport binaries
  (lyrebird/obfs4, snowflake) could kyubi bundle per platform, under
  which licences? The first release ships none and asks for paths.
  [privacy-and-security.md] *Answered by the user, 2026-12-01:* none;
  users supply paths. Recorded as D41.

- **Q31. The space order behind the primary-parent tie-break.** Kyubi's
  own local order per account, or a synced ordering such as MSC3230 (not
  yet checked)? [configuration.md] *Answered by the user, 2026-12-01:*
  neither. With no `settings_parent` pin and no joined canonical parent,
  a room inherits no space settings, and its settings view offers to
  pick one. Where a room is listed is separate: the room tree lists it
  under every space it is in (D38).

- **Q32. Verification conventions proposed by the verus skill.** Adopt
  as rules: `loop_isolation` left at its default; never
  `exec_allows_no_decreases_clause` or
  `deprecated_postcondition_mut_ref_style`; module order (spec model,
  exec types with `View` and type invariant, exec functions, property
  lemmas); public spec functions closed unless other modules must unfold
  them; no public traits with specs in verified crates (API-safety
  checking rejects them)? If so, they move into
  [verification.md](verification.md). [verus skill]
  *Answered by the user, 2026-11-29:* yes, all of them. Recorded as D31
  and as rules 12 to 17 of verification.md's Proof maintenance.

- **Q67. How far D15 reaches.** *Answered by the user, 2026-11-29:* as
  far as Verus can express. Kyubi is itself the experiment in how far
  AI-written, Verus-verified code reaches in a practical application, so
  D15 is never narrowed to save effort. Verification also pushes into
  verified islands in the shell, and every attempt is recorded in
  [verification-ledger.md](verification-ledger.md). Recorded as R8 and
  D18 in [architecture.md](architecture.md#decision-records).

- **Q68. Never publishing the timezone.** Make "`m.tz` is never
  published" a fixed rule with no setting, instead of a privacy setting
  whose default is off? [privacy-and-security.md]
  *Answered by the user, 2026-12-03:* keep the setting.
  `privacy.profile.publish_timezone` stays an opt-in, off by default,
  for users who want their timezone shown, and `m.tz` is written only
  when it is on, from a value the user entered. There is no fixed
  "never" rule and no `m.tz` write gate in the core beyond the setting.

- **Q69. Blend in or name ourselves.**
  *Answered by the user, 2026-11-29:* as unfingerprintable as possible;
  anything hinting at kyubi is highly fingerprintable. Recorded as D23,
  superseding D7.

- **Q70. What a failed history share does to an invite.** When MSC4268
  sharing fails and aborts an invite, does kyubi offer only a retry, or
  also an invite without history? From source (2026-11-29, untested):
  the history share runs before the invite is sent, and the
  share-on-invite switch is fixed when the client is built. [matrix-sdk
  skill] *Answered by the user, 2026-12-02:* kyubi shows the failure
  with two actions, retry, or send the invite without sharing history
  (the invitee may then be unable to read earlier encrypted messages),
  and does nothing without the user's choice. Recorded in D46. With
  matrix-sdk 0.20 an invite without history is the raw `/invite` request
  sent with `Client::send`, followed by `mark_members_missing`, as
  [accounts-and-crypto.md](accounts-and-crypto.md#when-the-history-share-fails-q70)
  records from source.
  *Built and tested, 2026-12-02 (M5), in the account actor:* a failed
  invite is kept as `AccountEvent::InviteFailed` until the user sends
  `Command::RetryInvite` or `Command::InviteWithoutHistory`. The T1a
  test `msc4268_failed_share_offers_retry_and_invite_without_history`
  makes the bundle upload fail and shows that both work. matrix-sdk 0.20
  returns one error for the share and the invite request, so a failure
  of either is kept the same way. The notice and its two named actions
  are not drawn yet (TODO.md).

- **Q81.** *Answered by the user, 2026-11-29:* a conduwuit-family
  server, tuwunel or continuwuity. Both publish Linux-only binaries, so
  on Windows the harness runs one in a dedicated WSL2 distribution (not
  an existing one used for other projects), and Linux CI runs it
  natively. tuwunel is the default because its built-in OAuth server
  also covers the device authorization grant (MSC4341); continuwuity
  runs as the second server. Neither needs Docker Desktop.

- **Q82.** *Answered by the user, 2026-11-29:* neither option: no MCP.
  Agents drive kyubi from the shell with a dev-only `kyubi-ctl` command
  over the local socket protocol, because an MCP server needs
  configuring per harness, costs context every session and cannot be
  used from CI scripts. Recorded as D25, superseding D19 on that point.

- **Q83.** *Answered by the user, 2026-11-29:* `--data-root <dir>` in
  every build, plus `KYUBI_DATA_ROOT` in development builds only;
  release builds show a visible indicator while it is in effect; the
  fixture credential store and harness homeservers stay dev-only.
  Recorded as D26.

- **Q84.** Adopt Kani as a Linux-only nightly job, given that its
  install guide lists no Windows build? [testing-and-automation.md]
  *Answered by the user, 2026-12-18:* yes, a Linux CI job, nightly or on
  demand, with nothing installed on the development machine (D105).

- **Q85.** Should live automation sessions that synthesize OS keystrokes
  run only in a separate Windows session (VM, Windows Sandbox or a
  second user), and is one available? [testing-and-automation.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): only on machines nobody is
  working at, which today are the CI runners. No automation types real
  keystrokes in the user's own session.

- **Q102. The chord-only keymap preset.** If the chord-only preset ships
  (Q17), which chords take the actions the vim-like preset gives to
  `space` sequences? [ui-and-keyboard.md]
  *Answered by the user, 2026-12-03:* single shifted chords. The
  `standard` preset gives the common `space` actions (focusing the
  docks, layouts, settings, the navigator) one
  `secondary-shift-<letter>` chord each, and leaves the rest to the
  palette. Recorded as D50; the chords are listed in
  [ui-and-keyboard.md](ui-and-keyboard.md#the-standard-preset).
  *Since 2026-12-23* the `space` sequences belong to the Vim keys
  (D560).

- **Q103. Hiding from screen capture by default on Windows.** Windows
  Recall snapshots the screen. Should `privacy.screen_capture.exclude`
  default to on for Windows, given that it also hides kyubi from
  deliberate screen sharing? [privacy-and-security.md]
  *Answered by the user, 2026-12-01:* on by default on Windows, with a
  notice. Recorded as D42.

- **Q104. IPv4-only binding behind IPv4-only VPNs.** Should `direct`
  clients bind to IPv4 when the user says their VPN tunnels only IPv4,
  so IPv6 traffic cannot bypass it? [privacy-and-security.md]
  *Answered by the user, 2026-12-01:* yes, as an opt-in setting, off by
  default. Recorded as D43.

- **Q105. Post-quantum key exchange.**
  *Answered by the user, 2026-11-29:* no. Kyubi keeps exactly the TLS
  behaviour of matrix-sdk's default feature set (D23).
  *Answered anew by the user, 2026-12-23:* yes, first by default, with a
  setting. Recorded as D720.

- **Q106. HEIC and AVIF attachments.** Which decoder, if any:
  `libheif-rs` (C, LGPL), dav1d through `image`'s `avif-native`, the
  platform codecs, or refusing them as images by default?
  [privacy-and-security.md] *Answered by the user, 2026-12-03:* none
  bundled. Kyubi converts HEIC and AVIF to JPEG through the user's own
  ffmpeg: the one `privacy.attachments.ffmpeg_path` names, or, when the
  key is unset, an `ffmpeg` found on `PATH` that the user approves once.
  ffmpeg decodes to PNG on a pipe and kyubi re-encodes; without ffmpeg,
  or for a `tor` or `tor-external` account while
  [Q107](#settled-by-a-test-or-prototype) is open, the image is offered
  as a plain file after the review panel. Recorded as D51.
  *Since 2026-12-26* kyubi runs no ffmpeg of the user's (D852), and the
  libraries it brings do this in a confined process (D856).

- **Q110. Which GPL and AGPL GPUI code to adopt.**
  *Answered by the user, 2026-11-29:* option A, staying on D2 and
  adapting selected Zed code. Recorded as D24.

- **Q111. Licence identifiers D21 admits.** Does `deny.toml` also allow
  `GPL-3.0-only`, `GPL-2.0-or-later` (usable as GPL-3.0) and the
  deprecated `AGPL-3.0` identifier, or only `GPL-3.0-or-later` and
  `AGPL-3.0-or-later` alongside the permissive licences?
  [dependencies.md] *Answered, 2026-11-29:* the user left it to the
  agent: admit what is legally permitted, as widely as possible. Every
  GNU form GPL-3.0 can absorb is admitted, `-only` forms and LGPL
  included, and GPL-2.0-only stays out. Recorded as D27.

- **Q112. The EXIF parser.** Which crate re-parses encoded images to
  confirm metadata was stripped: `kamadak-exif` or `nom-exif` (already
  in the graph for video)? [dependencies.md]
  *Answered by the user, 2026-12-03:* `kamadak-exif`. It is a parser
  independent of the one that reads video, so one parser's blind spot
  cannot hide the same leak twice. Recorded in D51.

- **Q114. How far a room or event ID span reaches in logs.** The
  redactor reads a room or event ID as its sigil plus any non-NUL bytes,
  as the spec's opaque IDs allow, up to 255 bytes. So every `!` or `$`
  in a log value swallows the text after it: `failed! retrying in 5s`
  becomes `failed<room::TAG>`. LR-4 needs only that each `!x` and `$x`
  starts a span. Should a span of an opaque ID end at the first space or
  control byte, which keeps LR-4 and keeps logs readable but redacts
  less of a malformed ID, or stay as the grammar reads?
  [verification.md, D36]

  *Answered by the user, 2026-12-12:* a span of an opaque room or event
  ID ends at the first space or control byte, so
  `failed! retrying in 5s` keeps its text; LR-4 still holds, as each
  `!x` and `$x` starts a span. A spec change of the redactor for the
  verus-specifier ([D78](architecture.md#decision-records)).

- **Q115. Device IDs and keys in logs.** matrix-sdk's `warn` events
  carry `device_id`, `curve25519_key` and `ed25519_key` fields. The
  redactor has no category for them
  ([D33](architecture.md#decision-records),
  [D36](architecture.md#decision-records)), so they are stored in the
  ring buffer in clear (seen in M2's live runs, 2026-11-30). A device ID
  and its keys identify a device to anyone who can query keys for the
  account. Add a redactor category (device IDs have no sigil, so it
  would match by field name or by key shape), drop those fields in the
  logging layer, or accept them? [verification.md, D22, D33]

  *Answered by the user, 2026-12-12:* the logging layer drops the
  `device_id`, `curve25519_key` and `ed25519_key` fields of the SDK's
  events before they reach the redactor or the ring buffer; no new
  redactor category ([D78](architecture.md#decision-records)).

- **Q116. The interface typeface.** Bundle a sans and a monospace face,
  or use each platform's system font? The design-language proposals name
  Atkinson Hyperlegible Next and Mono (Foxfire; Next is OFL-1.1, the
  Mono's licence not yet read) and IBM Plex Sans and Mono (Kitsune &
  Iron; OFL-1.1 with the Reserved Font Name "Plex"), both read
  2026-11-30. Bundling makes kyubi look the same everywhere and adds a
  font dependency. Part of Q117. [design-language.md]

  *Answered with Q117, 2026-12-16:* Suzuri's faces, Source Sans 3 and
  JetBrains Mono, both OFL-1.1, bundled in the binary
  ([D91](architecture.md#decision-records)). *Amended 2026-12-17:*
  Source Code Pro replaces JetBrains Mono
  ([D97](architecture.md#decision-records)).

- **Q117. The design language.** Which proposal in
  [design-language.md](design-language.md), or which mix of their parts:
  Foxfire, Kitsune & Iron, or another yet to be written? The answer
  fixes the mascot, the marks, the values of the four built-in themes
  and any tokens they add, and becomes a D-record. [design-language.md]

  *Answered by the user, 2026-12-16:* Suzuri, for its looks and its
  navigation first ([D91](architecture.md#decision-records)).
  *Completed 2026-12-17:* branding is based on Kitsune & Iron's coiled
  nine-tails icon (`kyubi-icon.png`) with a new nine-tails monochrome
  SVG mark, sentence-cased `Kyubi` in the window titlebar, space and
  room avatars, and a `+` create/join button directly after the spaces
  in the space rail, promoted to a living specification edited in place
  under [docs/design/](design/README.md)
  ([D98](architecture.md#decision-records)).

- **Q118. YAML after Q8.** YAML is read-only in the UI (Q8, 2026-12-01),
  so two choices follow. Does `yaml-edit` leave the manifest, the crate
  map and dependencies.md, now that nothing calls it, or stay for a
  later retry? And does `advanced.files.new_file_format` keep its `yaml`
  value, when a scope file kyubi creates in YAML could then never be
  edited from the UI? The options for the second are dropping `yaml`,
  keeping it with a warning in the settings UI, or keeping it as it is.
  [configuration.md] *Answered by the user, 2026-12-01:* keep both. YAML
  is editable from the UI, documented as preserving meaning and comments
  but not always style as fully as JSONC and TOML. `yaml-edit` stays and
  `advanced.files.new_file_format` keeps `yaml`. Recorded as D40, which
  supersedes D9's read-only fallback for YAML.

- **Q119. Redirect hops the rule leaves followed.** EG-16 to EG-20
  (2026-12-01) refuse an `https` to `http` hop off an onion host, a hop
  to another host on an isolated slot, and an eleventh hop. They follow:
  `http` on a `.onion` host to `http` on another host; a hop to a
  `.onion` host by a `direct` or `proxy` client, which then fails at
  resolution; and, under `tor-external`, a hop from `host` to `host.` on
  an isolated slot, because hosts compare without trailing dots as NP-1
  does. Should any of them be refused? The leak harness relies on an
  `http` to `http` hop to another host being followed.
  [privacy-and-security.md, verification.md]

  *Answered by the user, 2026-12-12:* refuse the first and the third: an
  `http` hop on a `.onion` host to `http` on another host, and a hop
  from `host` to `host.` on an isolated slot under `tor-external`. The
  hop to a `.onion` host by a `direct` or `proxy` client stays followed,
  since it fails at resolution anyway, and so does an `http` to `http`
  hop to another host off onion, which the leak harness relies on. A
  spec change of EG-16 to EG-20 for the verus-specifier
  ([D78](architecture.md#decision-records)).

- **Q120. Gate delays after a helper restart.** Each Tor account's gate
  waits `gate_open_delay` (TM-10, 2026-12-02), drawn independently per
  account, in whole seconds, up to
  `privacy.timing.startup_delay_max_secs` (proposed). At the default of
  30 s, two accounts share a second about one time in 31. Should the
  delay be in milliseconds, or come from one schedule for all Tor
  accounts, so that TM-3's separation holds as for other multi-account
  actions (TM-6)? And which accounts count for `helper_needed` (RS-9):
  only running `tor` accounts, or paused and disabled ones too?
  [privacy-and-security.md, verification.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the delays are drawn in
  milliseconds and come from one schedule for all Tor accounts, so that
  no two start together. Only running `tor` accounts count for
  `helper_needed`; a paused or disabled one keeps no helper alive.

- **Q121. The key request a pooled decryption can still queue.** D46
  says pooled decryption sends nothing. matrix-sdk's default feature
  `automatic-room-key-forwarding`, which kyubi's build leaves on, makes
  a decryption that fails with `MissingRoomKey` or `UnknownMessageIndex`
  queue an `m.room_key_request` from the decrypting account to its own
  devices, when it has a verified own device and has not asked for that
  session before (matrix-sdk-crypto 0.20.0 `machine/mod.rs` L2513–2525,
  `gossiping/machine.rs` L797–810, read 2026-12-02). The request leaves
  on that account's next sync, as the user reads as another account,
  with the room and session ID in clear. Kyubi calls `decrypt_event` on
  a candidate only after `Room::get_encryption_info` shows it holds the
  session, which closes `MissingRoomKey`; `UnknownMessageIndex` (the
  candidate holds the session only from a later index) stays open,
  because no public call reports the first known index. Build matrix-sdk
  without `automatic-room-key-forwarding`, which also stops every
  account sending and answering own-device key requests; accept the
  request and give it an inventory row; or something else?
  [accounts-and-crypto.md] *Answered by the user, 2026-12-02:* keep the
  feature, and accept the request. The pool asks only an account that
  holds the session, so one that was in the room when the session was
  shared; the request is the one that account's own client sends for
  that session the first time a decryption of it fails there, and the
  SDK sends at most one per session and only when the account has a
  verified own device (`gossiping/machine.rs` L797–816). Every account
  of a profile syncs, and matrix-sdk tries every timeline event a sync
  delivers as it arrives (matrix-sdk-base 0.20.0
  `response_processors/timeline.rs` L98, `e2ee/decrypt.rs`), queuing
  that request then; for those events the pool sends nothing new. It can
  make the request leave earlier only for events the decrypting account
  never received: older history it never paginated, or a gap in a
  limited sync, when the user scrolls there as the other account. That
  timing is accepted. Own-device key forwarding stays as matrix-sdk
  ships it.

- **Q128. Where a room-scope settings lookup runs.** `features.<id>` and
  `messages.timeline.unsupported_events` have max scope `room`, but
  `kyubi-ui` resolves them at account scope: a room-scope lookup
  (`Place::Room`) needs the room ID, its condition facts and the space
  graph, and no room ID crosses to the UI, which holds rooms as
  `RoomKey`s. Should the account actor, which holds the room ID, answer
  a room-scope lookup for a `RoomKey`; should the settings store take a
  resolver from `RoomKey` to the room's inputs; or something else? Until
  answered, a room's own value of a module flag changes nothing.
  [features-and-mscs.md, configuration.md]
  *Answered by the user, 2026-12-03:* the account actor answers. The UI
  asks the room's account actor, which gathers the room's inputs (its
  ID, condition facts and space graph) and has the core's resolver
  decide; the UI caches the answer by `RoomKey` and refreshes it when
  the room's facts change. No room ID crosses into `kyubi-ui`. Recorded
  as D54.

- **Q129. View source on rows a module or the fallback draws.** The
  core's `selectable` (KS-35) takes messages and undecryptable rows
  only, so the selection, and with it view source (`g s`), never reaches
  a module row or a generic-fallback row, which the design names as the
  first tool for telling the user what an unsupported event was. Should
  those rows be selectable, which is a change to KS-35 the verus-prover
  would make; should view source be reachable another way; or neither?
  [features-and-mscs.md, ui-and-keyboard.md]
  *Answered by the user, 2026-12-03:* make them selectable. Rows a
  module or the generic fallback draws become selectable, so view source
  and the other row actions reach them, each still gated by its own
  rule. KS-35 changes accordingly, a change for the verus-prover.
  Recorded as D55.

- **Q130. Pinning or reporting a row the key pool decrypted.** D46 asks
  the user first before replying to, quoting or reacting to a pooled
  row, and the core's `needs_confirmation` (KS-24) decides that over
  `RowAction`, which has no pin or report. Pinning sends the event's ID
  in a state event every member sees; reporting sends it, with the
  reason, to the account's homeserver. Until this is answered both are
  refused on a pooled row, a check in the actor that should be the
  core's. Should they ask first like a reply, go ahead like a read
  receipt, or stay refused? The answer becomes `RowAction` variants for
  the verus-prover. [features-and-mscs.md]
  *Answered by the user, 2026-12-03:* ask first, like a reply. Pinning
  or reporting a pooled row shows the same confirmation, naming the
  linkage, and goes ahead only on the user's choice. Pin and report
  become `RowAction` variants that `needs_confirmation` (KS-24) answers,
  a change for the verus-prover. Recorded as D56.

- **Q132. Do the navigator's space tabs replace the space list?** The
  spaces design still describes a space list view with
  `spaces::FilterBy`, `ClearFilter`, `NextSpace` and `PrevSpace`, which
  merges spaces across accounts and filters the merged room list that
  D38 replaced. [D59](architecture.md#decision-records) (proposed)
  recommends not building it: the tabs already choose and clear a space
  filter for the browsed account. If the answer is yes, the view, its
  four actions and its settings are dropped, and §14's RL-6 survives
  only for D38's "all accounts" item, if that is built. If no, the view
  needs two `kyubi-core` functions written first: the merge of each
  account's top-level spaces (property: each space once, naming exactly
  the accounts that joined it) and the union of each account's filtered
  room list (property: an entry for every (account, room) whose
  account's `SpaceFilter` for the space admits it, and no other).
  [features-and-mscs.md]

  *Answered by the user, 2026-12-04:* yes, the tabs replace it, with a
  note that navigation views may later become configurable, one of them
  resembling the original space list, so the code should leave room for
  that. D59 is accepted.

- **Q133. Does a thread opened as a tab replace the earlier thread
  tab?** With `messages.threads.open_in = "tab"` the thread is inserted
  as a tab of its timeline's group, and nothing marks it as that
  timeline's thread panel, so each thread opens another tab (checked
  2026-12-04). [ui-and-keyboard.md](ui-and-keyboard.md) ties replacement
  to the thread place, which tab mode never uses. If yes, the core needs
  a new layout edit that marks the inserted tab, for the verus-prover
  (inputs and property in TODO.md, "Threads: the rest of the module").
  If no, tab mode keeps opening one tab per thread and the docs say so.
  [features-and-mscs.md, ui-and-keyboard.md]

  *Answered by the user, 2026-12-04:* make it configurable. Recorded as
  [D60](architecture.md#decision-records):
  `messages.threads.tab_replaces`, default `true`. The default mode
  stays a split beside the timeline (D17).

- **Q134. Does a read-receipt permit name the thread?** verification.md
  §9 sketches `ReceiptPermit` as (account, room, kind). Automatic
  threaded receipts would come from a focused thread panel, whose
  context adds the thread root. Naming the root in the permit lets the
  core prove the receipt goes to the thread the user is reading, at the
  cost of a wider §9 spec. If no, the shell picks the thread and the
  permit covers only the room. [verification.md]

  *Answered by the user, 2026-12-04:* yes, the permit names the thread.
  Recorded as [D61](architecture.md#decision-records).

- **Q135. Does a receipt the user asks for by a command need a permit?**
  D61 says the shell sends a threaded receipt only for the thread its
  permit names. The core's `receipt_permit`
  ([verification.md §9](verification.md#9-sending-account-checks),
  verified 2026-12-04) issues a read-receipt permit only while the
  focused panel's timeline is at its tail and the window is active,
  which are the focus rules' conditions for *automatic* receipts. The
  focus rules exempt a deliberate command on one entry, and
  `threads::MarkRead` sends a threaded receipt on the user's command
  from a thread panel that need not be at its tail. Assumed until
  answered: only automatic receipts and typing notices need a permit,
  and a mark-read command stays as it is. If such a command should need
  one too, the core gains a third kind whose condition is the focused
  panel alone, and `threads::MarkRead` asks for it. [verification.md]

  *Answered by the user, 2026-12-12:* as assumed: only automatic
  receipts and typing notices need a permit; `threads::MarkRead`, a
  deliberate command, sends its receipt without one. No change.

- **Q136. What may a notification show for an encrypted room at
  `notifications.details.content = full`?** NT-2 leaves it to
  `content_allowed`, which
  [privacy-and-security.md](privacy-and-security.md#matrix-leak-controls)
  is said to own and does not define, and
  [accounts-and-crypto.md](accounts-and-crypto.md#notifications-and-unread-counts)
  says "no content for encrypted rooms". The core's notification
  decision
  ([verification.md §10](verification.md#10-notification-decision),
  verified 2026-12-04) takes the literal reading: the message text is
  shown only at `full` and never for an encrypted room, where a
  notification at `full` names the sender and says "New message". Should
  `full` show the decrypted text of an encrypted room, as a choice the
  user made for that room? If yes, `spec_shows_body` loses its
  encryption clause, a spec change for the verus-prover. The same answer
  should say whether `sender` and `full` may show anything beyond the
  sender and the text, such as the room's name, which no answer carries
  today, and confirm two readings made with it: a sender's image is
  carried only where the sender is named, and a notification that names
  two accounts is cut to the lower of their levels. [verification.md,
  privacy-and-security.md]

  *Answered by the user, 2026-12-12, in part:* both are settings.
  Whether `full` shows the decrypted text of an encrypted room is a
  room-scope setting (default: shown), and whether a notification names
  its room is another (default: not named), so each can be set globally,
  per profile, per account, per space or per room. `spec_shows_body`
  reads the first and the posted text reads the second: a spec change
  for the verus-specifier ([D78](architecture.md#decision-records)).
  Still open: the two readings this entry asks to confirm (a sender's
  image only where the sender is named; a notification naming two
  accounts cut to the lower of their levels).

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): both readings stand. A
  sender's image is shown only where the sender is named, and a
  notification that names two accounts is cut to the lower of their
  levels.

- **Q137. Do the navigator's tabs list rooms the account is invited
  to?** [ui-and-keyboard.md](ui-and-keyboard.md#navigator) says a tab
  lists the browsed account's *joined* rooms. The filter the account
  actor has built since M3 is the SDK's "not left", which also admits a
  room the account is invited to or has knocked on. The core's rule
  ([verification.md §14](verification.md#14-room-list), RL-11 and RL-12,
  verified 2026-12-04) keeps what is built: a tab lists a room unless
  the account has left it. If invites belong elsewhere (an invites
  view), `RoomFacts` takes the membership in place of `left` and the two
  properties say "joined", a spec change for the verus-prover.
  [verification.md, ui-and-keyboard.md]

  *Answered by the user, 2026-12-12:* as built: a tab lists every room
  the account has not left, invites and knocks included. To be revisited
  when the navigator redesign is built ([docs/plans/](plans/README.md)).

- **Q138. Do unpinning a pooled row, and reporting its sender, ask
  first?** [D56](architecture.md#decision-records) has pinning and
  reporting a row the key pool decrypted ask first, because each shows
  the room or the homeserver that this account read a message it held no
  key for. The core's `needs_confirmation`
  ([verification.md §3](verification.md#3-key-pool-policy), KS-24,
  verified 2026-12-04) also asks before `Unpin`, and its `Report` covers
  a report of the row's sender made from the row. Neither is in D56's
  text: an unpin sends the pinned list without the event's ID, and a
  report of the sender sends the sender's ID, which the event shows in
  the clear. The actor refused both before, and TODO.md's pins item
  listed the unpin, so both ask now. If they should not, `RowAction`
  loses `Unpin` and a sender is reported without a row, a spec change
  for the verus-prover. [verification.md]

  *Answered by the user, 2026-12-12:* both keep asking, and the asking
  is a setting: a room-scope `key_pool.confirm` (`ask` by default, or
  `allow`) decides whether acting on a pooled row asks first, for every
  action D46 and D56 name and for these two. Under `allow`
  `needs_confirmation` answers no and the action goes ahead under its
  permit as after a confirmation. A spec change of KS-24 for the
  verus-specifier ([D80](architecture.md#decision-records)).

- **Q139. Where does a thread tab open from a timeline in a dock?**
  [D60](architecture.md#decision-records)'s
  `messages.threads.tab_replaces` puts a thread in its timeline's own
  tab group. LT-16 (D17) keeps opened content out of a dock unless the
  opener's target link names it. The core's `open_thread_tab`
  ([verification.md §1](verification.md#1-workspace-and-layout-tree),
  LT-43, verified 2026-12-04) keeps LT-16: from a timeline in a dock the
  thread lands where `split` mode puts it, in the timeline's thread
  place or the centre, and `tab_replaces` then never replaces, because
  LT-30 replaces only in a thread place. The other reading keeps the
  thread in the docked timeline's group, which amends LT-16 for this one
  edit. With `tab_replaces` off the shell's `insert` already does that,
  since `insert` is not an open. Which is wanted? [verification.md,
  ui-and-keyboard.md]

  *Answered by the user, 2026-12-12:* as built: LT-16 stays, and a
  thread opened from a docked timeline lands where `split` mode puts it.
  To be revisited when the workspace redesign is built
  ([docs/plans/](plans/README.md)). *2026-12-22:* the shell's `insert`
  with `tab_replaces` off, named above, did not follow this. It is
  replaced by `open_thread_tab(.., false)`, which does
  ([D330](architecture.md#decision-records)).

- **Q140. Should a poll end's text be what Element X sends?** An end
  event's required text is kyubi's own constant, `The poll has ended.`,
  from the core's table of generated text
  ([verification.md §17](verification.md#17-attachment-decisions),
  AT-5). A new poll's text was matched on 2026-12-04 to what the clients
  on matrix-sdk's bindings send (D23), from `PollData::fallback_text` in
  the SDK's source. The end's text cannot be matched from there: the
  bindings take it from the application (`end_poll` in
  `bindings/matrix-sdk-ffi/src/timeline/mod.rs` at the tag
  `matrix-sdk-0.20.0`), so what Element X sends is in its own sources,
  which were not read. MSC3381's example is
  `The poll has ended. Top answer: …`, and ruma's helper writes
  `The poll has closed. Top answer: …`; both name the winning answer,
  which kyubi's constant does not. Should kyubi send the text of the
  largest matrix-rust-sdk client, name the top answer, or keep its
  constant? [privacy-and-security.md, verification.md]

  *Answered by the user, 2026-12-12:* kyubi sends what Element X sends
  for a poll's end, once someone has read Element X's source for that
  text and for whether it names the top answer; the constant stays until
  then. A change of AT-5's table for the verus-specifier
  ([D80](architecture.md#decision-records)).

  *Read on 2026-12-12 by the verus-specifier (plan task 4S2); AT-5 is
  not changed.* Element X's two clients send two texts. Both carry the
  poll start's event ID and neither names the top answer. Element X iOS,
  `ElementX/Sources/Services/Polls/PollInteractionHandler.swift`, line
  29, at commit `2ddef9ad2682154e42ea4d63fa4178905fadc82f` (the head of
  `element-hq/element-x-ios` on 2026-12-11; the file last changed in
  `30e4e63`, 2026-06-22), passes to `endPoll` the text
  `"The poll with event id: \(pollStartID) has ended"`, without a full
  stop. Element X Android,
  `features/poll/impl/src/main/kotlin/io/element/android/features/poll/impl/actions/DefaultEndPollAction.kt`,
  line 26, at commit `ecec98d33b7786b41c9bba420da893f431036f67` (the
  head of `element-hq/element-x-android` on 2026-12-11; the file last
  changed in `eb31505`, 2025-11-10), passes
  `"The poll with event id: $pollStartId has ended."`, with one;
  `EventId` there is a value class whose `toString()` is the ID. Both
  were read through GitHub's API. So "what Element X sends" is two
  texts, and either needs the event ID in the text, which the core's
  `Generated::PollEnd` does not carry. The constant stays, and which
  text kyubi sends is [Q298](#for-the-user).

- **Q141. May the user confirm an attachment whose re-parse failed?**
  AT-6 ([verification.md §17](verification.md#17-attachment-decisions))
  says a permit is issued exactly when the re-parse succeeded and the
  inventory is clean or confirmed, while that document's row of shell
  tests says no permit is issued "for an unclean or unparsable item
  without a confirmation", which reads as if a confirmation could admit
  an unparsable item. The core takes the first: a failed re-parse never
  gets a permit (`NotClean::ParseFailed`), under either value of
  `privacy.attachments.unstrippable`. So a file kyubi's parsers cannot
  read is not sent at all, unless `kyubi-media` reports it as a parsed
  item with a finding of kind `Unknown`, which the user can confirm
  under `ask`. Is that the intent, or should a failed re-parse be
  confirmable like a finding? [verification.md]

  *Answered by the user, 2026-12-12:* as built: a failed re-parse never
  gets a permit, and no confirmation admits it (AT-6 stands). Q186
  separates a type with no parser from this case
  ([D80](architecture.md#decision-records)).

- **Q142. Should a message's background colours be kept, and is the
  contrast rule the one wanted?** HS-7
  ([verification.md §16](verification.md#16-rich-text-sanitizer)) had no
  rule for "adjusted to at least 4.5:1", so the sanitizer's was written
  with its code on 2026-12-04: a `data-mx-color` that lacks the contrast
  against the theme's background is moved toward white or black, an
  eighth of the way at a time, until it has it. That loses the hue of a
  colour close to the background. And `data-mx-bg-color` is not kept at
  all: a text colour inside an element with its own background would be
  adjusted against the theme's background and drawn on another, which
  the rule cannot make readable without carrying the background down the
  nesting. Should background colours be kept, with the sanitizer
  tracking the background each text is drawn on, and should the
  adjustment keep more of the hue? [verification.md, ui-and-keyboard.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): background colours are
  dropped, since text on them could not be kept readable, and the
  contrast adjustment stays as built, at the price of some hue.

- **Q143. How does `spaces::AddChild` choose the room it adds?**
  [features-and-mscs.md](features-and-mscs.md#spaces) lists
  `spaces::AddChild` and `spaces::RemoveChild` in the space browser, and
  the core decides which accounts may make the edit (RL-7, RL-15,
  verified 2026-12-04). `RemoveChild` acts on the browser's selected
  child. Nothing says how the user names the room `AddChild` adds: a
  room picker over the editing account's joined rooms, the navigator's
  selected room, or a room ID or alias typed in a field. The SDK's
  `add_child_to_space` needs a room the editing account's client knows,
  and also writes the child's `m.space.parent` where that account may.
  The actor's edit under the permit is built (2026-12-05,
  `kyubi_matrix::account::space_edits`); the browser's side waits on
  this answer. [features-and-mscs.md, ui-and-keyboard.md]

  *Answered by the user, 2026-12-05:* a room picker over the editing
  account's joined rooms. Recorded as
  [D63](architecture.md#decision-records).

- **Q144. Should the core trust `from_utf8`, to hand out typed
  identifiers from a Matrix link?** `MatrixUri`
  ([verification.md §4](verification.md#4-matrix-identifier-and-uri-parsers),
  ID-9 and ID-12, 2026-12-05) holds the identifiers of a link as UTF-8
  bytes, proved to be what the identifier parser of their kind accepts.
  It cannot hold a `UserId` or its siblings, which keep a `String`: the
  bytes come from percent-decoding, and the core has no verified way to
  make a `String` of them, since vstd specifies neither a safe
  `from_utf8` nor `char::from_u32`. So the shell turns the bytes into
  text and calls `UserId::parse` itself, a conversion that no proof
  covers, though it cannot fail on bytes the core proved to be UTF-8.
  One trusted item in `kyubi-core`'s `trusted.rs`, whose expected
  content is nothing, would let the core return the typed identifiers:
  an `assume_specification` for `core::str::from_utf8` saying that it
  answers `Ok` exactly when `vstd::utf8::valid_utf8` holds of the bytes,
  and then with a `&str` of those bytes, and an
  `external_type_specification` for `Utf8Error`. Should it be added?
  [verification.md]

  *Answered by the user, 2026-12-12:* no. `kyubi-core` takes no trusted
  `from_utf8`, and the shell keeps turning the proved bytes into text
  and parsing them with ruma, which the SDK needs in any case. No
  change.

- **Q145. What is the reading order of hint targets?** Hint labels are
  assigned "in reading order"
  ([ui-and-keyboard.md](ui-and-keyboard.md#hint-mode)), which that
  document defines for tab groups only: by `y0`, then by `x0`. The core
  takes the same rule for hint targets (KT-5, 2026-12-05): by the top
  edge of a target's bounds in whole pixels, then by its left edge, and
  targets with one corner as the shell listed them. Two targets on one
  line of text whose tops differ by a pixel then stand apart from where
  a reader sees them. Should the order put targets into rows first, or
  read the centre of the bounds? [ui-and-keyboard.md, verification.md]

  *Answered by the user, 2026-12-12:* rows first. Hint targets are
  grouped into rows (targets whose vertical extents overlap read as one
  row), rows go top to bottom, and targets go left to right within a
  row. A spec change of KT-5 for the verus-specifier
  ([D79](architecture.md#decision-records)).

- **Q146. Does the child's `m.space.parent` need a check of its own?**
  `spaces::AddChild` and `spaces::RemoveChild` send their edit under the
  core's `SpaceEditPermit`, which names the account and the space
  (RL-15, built 2026-12-05). matrix-sdk-ui 0.20.0's `add_child_to_space`
  and `remove_child_from_space` (`spaces/mod.rs`) also write or clear
  the child room's `m.space.parent` where the account's power in the
  child allows it: a second state event, in another room, that the
  permit does not name and the user is not shown. Should the core decide
  it too (the account's level in the child against the level
  `m.space.parent` needs), should the edit send only `m.space.child`
  (the SDK offers no such call; the actor would send the state event
  itself), or is the SDK's behaviour acceptable as it is?
  [features-and-mscs.md, verification.md]

  *Answered by the user, 2026-12-12, in part:* adding a room to a space
  sends only `m.space.child`, unless the user ticks an option in the add
  dialog, worded for people rather than in protocol terms (along the
  lines of "Also show this space as the room's home space"), which also
  writes the child room's `m.space.parent` with `canonical: true`. The
  option is offered only where the account's level in the child room
  allows that event, and the core decides it: the permit names the
  second event and the child room, checked like the first. The actor
  sends both state events itself, since the SDK has no call that writes
  one without the other. Still open: whether removing a child offers to
  clear the room's `m.space.parent` too; until answered a removal sends
  only `m.space.child` ([D81](architecture.md#decision-records)).

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): yes. Removing a room from
  a space offers to clear the room's own link to that space, unticked
  and only where the account's level in the room allows it, as adding
  does. Unticked, only `m.space.child` is sent.

- **Q147. Which events of an account's backlog may notify?** An
  account's actor is handed every event its push rules flag, old ones
  included. NT-10 (2026-12-05) reports nothing that arrives before the
  session's first completed sync, which it reads off the room list's
  state. With sliding sync the room list fills over several responses
  (matrix-sdk-ui 0.20.0 switches it to growing mode after the first), so
  an old event of a room that first arrives in a later response is
  flagged and reported like a new one. Should that stay; should an event
  older than the session's start also be held back, which trusts the
  sending server's clock; or should the first events of a room on the
  connection be held back, which needs a fact matrix-sdk does not hand
  the notification handler? [accounts-and-crypto.md, verification.md]

  *Answered by the user, 2026-12-06:* also hold back any event whose
  timestamp is older than the session's start, accepting that this
  trusts the sending server's clock. Recorded as
  [D65](architecture.md#decision-records).

- **Q148. What is an account's mute?** accounts-and-crypto.md gives each
  account "its own mute and do-not-disturb, set at account scope", and
  the badge total leaves muted accounts out (NT-5). configuration.md
  defines do-not-disturb (the session toggle of
  `notifications.messages.enabled`) but names no setting or state for
  mute. Is it a new account-scope setting (such as
  `notifications.muted`), `notifications.messages.enabled` off at
  account scope, or the push rules' `notifications.messages.level` set
  to `mute` as the account's default? Until it is decided, kyubi passes
  `muted: false` for every account. [accounts-and-crypto.md,
  configuration.md]

  *Answered by the user, 2026-12-06:* a new account-scope setting,
  `notifications.muted` (default off): no notifications and no badge
  count for that account, push rules untouched. Recorded as
  [D66](architecture.md#decision-records). Since 2026-12-23 an account
  is muted by its level instead
  ([D504](architecture.md#decision-records)).

- **Q149. Are the readings of a poll toggle right?** Where MSC3381
  leaves the choice, `next_ballot` (PL-13 to PL-16, 2026-12-05) refuses
  a toggle at a full ballot and leaves the ballot as it is, and in a
  poll of one selection lets a new answer replace the old one, as a
  radio button does. The shell sends what it answers since 2026-12-06.
  Should a full ballot instead drop its oldest answer, and should a
  one-selection poll ask before it replaces? [verification.md,
  features-and-mscs.md]

  *Answered by the user, 2026-12-06:* keep both readings: a toggle at a
  full ballot is refused, and a one-selection poll replaces without
  asking. PL-13 to PL-16 stand.

- **Q150. Which ballot does a vote start from?** The actor reads the
  account's ballot from the poll's related events it holds (built
  2026-12-06). It refuses a vote until the poll's back-fill from
  `/relations` has ended, since an earlier answer may be missing, and
  its own response joins what it holds only when the server echoes it,
  so a second toggle sent before that echo starts from the old ballot
  and drops the first toggle's answer. Should the actor count its own
  queued response at once, and what should it do when the back-fill
  failed (now: it votes from the events it has)? [features-and-mscs.md,
  verification.md]

  *Answered by the user, 2026-12-06:* count the account's own queued
  response at once, and refuse to vote, with a reason in the status
  line, when the back-fill failed. Recorded as
  [D67](architecture.md#decision-records).

- **Q151. May reporting be turned off?** The roadmap calls the reporting
  module basic safety, yet `features.reporting` is an ordinary module
  flag: on by default, room scope, merge kind `replace`, so the user, a
  profile or a space layer can turn it off and every report action
  leaves the palette with it. Should the flag stay, should it be
  `restricted` so only the user's own layers may turn it off, or should
  reporting not be a flag at all? [features-and-mscs.md,
  configuration.md]

  *Answered by the user, 2026-12-06:* the flag stays an ordinary module
  flag, as built.

  *Answered anew by the user, 2026-12-26:* no feature that is finished
  has a switch, so reporting has none
  ([D651](architecture.md#decision-records)).

- **Q152. Where does an event that is not loaded open?** Jumping from a
  pinned-events list entry, or from an "in thread" link, to an event the
  panel's timeline has not loaded needs an event-focused timeline
  (matrix-sdk-ui's `TimelineFocus::Event`), built since 2026-12-06 only
  for events already loaded, which are selected in place. Should the
  event open in the same panel, its rows replaced until the user returns
  to the live tail, in a new panel or preview beside it by the layout
  core's open rules, or should the live timeline page back until it
  reaches the event? Each changes what the panel's context and its rows
  mean. [ui-and-keyboard.md, features-and-mscs.md]

  *Answered by the user, 2026-12-06:* in a new panel or preview beside
  the timeline, by the layout core's open rules; the original timeline
  keeps its live tail and context. Recorded as
  [D68](architecture.md#decision-records).

- **Q153. Should the session-start rule allow for clock differences?**
  D65 holds back an event whose `origin_server_ts` is older than the
  session's start (NT-16, built 2026-12-06). The start is this machine's
  clock and the timestamp is the sending server's. With no allowance, a
  new event from a server whose clock runs behind this machine's by more
  than the time since the session started is held back, and while this
  machine's clock runs ahead of the servers', every event of that span
  after the start is. Should the rule take a tolerance (how large), take
  the start from the homeserver's clock where one is known, or stay as
  it is? Two smaller readings are the owner's too: an event dated
  exactly at the start is reported, and one whose time cannot be read is
  not. [verification.md, accounts-and-crypto.md]

  *Answered by the user, 2026-12-06:* allow five minutes: an event is
  held back only when it is more than five minutes older than the
  session's start. Recorded as [D69](architecture.md#decision-records).
  The two smaller readings stand.

- **Q154. What becomes of a send that waits when another has to wait?**
  A panel holds one send behind the confirmation
  `writing.composer.confirm_send` asks for. When a second send has to
  wait while the first is not answered (a poll vote whose answer arrives
  while a reply waits), kyubi put the second in the first's place and
  dropped the first unsent, and a reply dropped so lost its target. The
  core's `hold_send` (SA-15, 2026-12-06) keeps the replacement and hands
  the replaced send back as cancelled, for the panel to treat as
  `send_as::Cancel` does; no shell code asks it yet. Should the second
  send be refused while one waits, or should both wait in turn?
  [verification.md, ui-and-keyboard.md]

  *Answered by the user, 2026-12-06:* refuse the second send while one
  waits, with a reason in the status line; the confirmation the user is
  looking at never changes under them. Recorded as
  [D70](architecture.md#decision-records). SA-15 changes accordingly,
  for the verus-specifier.

- **Q155. Is the parse of a `kyubi-ctl` ref the core's?**
  `wait focus <ref>` takes `group:<id>`, `panel:<view>#<id>`,
  `panel:#<id>` or a bare number. The core's `focus_matches` (CT-5,
  specified 2026-12-07) takes the ref already parsed and decides whether
  the view it names has to match; `kyubi-ctl` keeps the splitting and
  the reading of the number, which that specification placed under EX-5.
  EX-5 names file and wire formats that third-party parsers read. A ref
  is kyubi's own text, and its parser is a few lines over bytes, which
  the placement test would put in the core, as the Matrix identifier
  parsers are. Should the ref's grammar be specified in
  `kyubi-core::ctl`, or stay in the tool? Specifying it would also
  settle what today's parse does at its edges: the number is read after
  the last `#` and the view before the first, any text ending in
  `#<number>` counts as a panel's ref, and the standard library's number
  parser is the one that says what a number is. The same holds for the
  refs `do --panel` and `snapshot --panel` take. [verification.md,
  testing-and-automation.md]

  *Answered by the user, 2026-12-12:* the ref's parse stays in
  `kyubi-ctl` (EX-5), a development tool's own text; no core function.

- **Q156. Where does each worktree's `just quick` build?** Every git
  worktree's `just quick` built into the main checkout's `target/quick`,
  and in that shared directory one worktree's check was answered from
  another's build (TODO.md, Done, "`just quick` in the shared
  `target/quick`"). Should each worktree have its own directory, at the
  cost of a cold first build in each (about 25 minutes and 3.2 GB,
  measured 2026-12-06), and should a new one start from a copy of the
  main checkout's? [testing-and-automation.md, AGENTS.md]

  *Answered by the user, 2026-12-07:* one `target/quick` per worktree,
  seeded. When a worktree's directory does not exist yet, `just quick`
  first copies the main checkout's into it, so the registry dependencies
  are fresh and only kyubi's own crates are built; if seeding cannot
  make the dependencies fresh, the directory starts empty and the reason
  is recorded. Built that day: the seed copies the units of every crate
  that is not a workspace member and none of the members', whose copies
  would replay another worktree's build
  ([One target directory per worktree](testing-and-automation.md#one-target-directory-per-worktree),
  with the measurements).

- **Q157. Does a timeline that has focus always have a selected row?**
  ui-and-keyboard.md proposes that "one event row is always selected and
  holds focus" while the timeline has focus. As built, a timeline panel
  has no selection until `j` or `k` is pressed. The timeline list's
  specification (TL-10, 2026-12-07) never selects a row by itself: a
  change of the rows moves the selection only to a row the list held
  before, so a list that is cleared, or reset under new keys, is left
  without a selection, and the rows that arrive afterwards select
  nothing. Should a focused timeline without a selection take the newest
  row by itself, when it gains focus and again when rows arrive? If so,
  should a selection that rests on the newest row move on to a new
  message, so that the list keeps following its tail? The core can
  answer either way with what it has (`move_selection` with `Newest`);
  the rule for when the panel asks is what is open. [verification.md,
  ui-and-keyboard.md]

  *Answered by the user, 2026-12-12:* no to both. A focused timeline
  does not select a row by itself, and a selection on the newest row
  stays where it is when new messages arrive; TL-10 stands, and
  ui-and-keyboard.md no longer says a row is always selected
  ([D81](architecture.md#decision-records)).

- **Q158. Where does `j` go in a timeline with no selection?** Until
  2026-12-07 the timeline's `j` and `k` used the navigator's rule
  (NV-5): from no selection `j` selected the first row, which in a
  timeline is the oldest loaded one, and `k` the newest. Since then both
  go to the newest row, as the specification has it. The timeline list's
  specification (TL-6, 2026-12-07) sends both to the newest row: once
  the timeline scrolls, the oldest loaded row is far above the screen,
  and selecting it would jump there and ask for older rows. Confirm, or
  name another rule. [verification.md]

  *Answered by the user, 2026-12-12:* from no selection `j` selects the
  oldest row on screen (the top of the view) and `k` the newest row on
  screen (the bottom), so neither jumps away from what the user sees. A
  spec change of TL-6 for the verus-specifier: the panel passes the
  range of rows on screen ([D82](architecture.md#decision-records)).

- **Q165. Should a timeline row be selectable through UI Automation?** A
  row is an `Article` in a `Feed`, as the Roles table designs it, and
  since 2026-12-07 it has an accessibility Click handler that selects it
  (`timeline::SelectRow`). AT-SPI's `click` reaches that handler, but on
  Windows nothing does: `accesskit_windows` 0.34 offers SelectionItem
  only on list box options, list items, tabs, tree items and grid cells
  (`is_selection_item_pattern_supported`), and it offers Invoke only on
  a node with no selected state (`accesskit_consumer` 0.35
  `is_invocable`), so an `Article` with a selected state gets neither.
  Should rows take a role UIA can select (`ListItem` in a `List`, giving
  up the feed's semantics), drop the selected state in favour of Invoke,
  or stay articles that UIA reads but does not select, with `j` and `k`
  through the endpoint as the way to select one? Read from the source on
  2026-12-07; not checked against a screen reader. [ui-and-keyboard.md,
  testing-and-automation.md]

  *Answered by the user, 2026-12-12:* the third: rows stay articles in a
  feed, which UI Automation reads but does not select, and automation
  selects a row with `j` and `k` through the endpoint
  ([D81](architecture.md#decision-records)).

- **Q170. Should the timeline's paging watch step again when a page's
  answer comes after its rows?** The panel steps the watch after a
  scroll event, a move and a batch that changed the rows, never after an
  answer, so a failed page is not asked for again at once
  ([verification.md §36](verification.md#36-timeline-list), reading 10).
  A page's rows reach the panel as a batch on the account's event
  stream, and its answer on a reply channel of its own; nothing orders
  the two. When the rows come first, the batch's step finds the request
  still outstanding and asks nothing, and the answer that ends it steps
  nothing, so loading stops until the next move or scroll, even while
  the selected row stands among the first ten. The design's "`g g` goes
  on loading while the oldest row stays near the start" then holds only
  when the answer comes first. It matters when a page adds fewer than
  ten rows in front of the selection. Should a step follow an answer
  that loaded rows (a failure would still not ask again), should the
  actor send the answer on the event stream after the page's rows, or is
  stopping until the next move right? Seen by reading matrix-sdk-ui
  0.20.0 and the shell, 2026-12-07; not observed in a live session.
  [verification.md, ui-and-keyboard.md]

  *Answered by the user, 2026-12-12:* as recommended: the panel steps
  the watch again after an answer that loaded rows, so a page whose rows
  came first does not stop loading; a failed page is still not asked for
  again at once. A change of reading 10 of
  [verification.md §36](verification.md#36-timeline-list) for the
  verus-specifier ([D82](architecture.md#decision-records)).

- **Q159. Does the Unix directory check read the owner?**
  [privacy-and-security.md](privacy-and-security.md#file-permissions)
  has kyubi refuse to open a store whose directory is group- or
  world-accessible, by "a `kyubi-core` predicate over the integer", and
  the core's `mode_acceptable`
  ([verification.md §20](verification.md#20-storage-decisions), ST-11,
  specified 2026-12-07) reads the mode alone. A directory with mode
  `0700` that another user owns passes it, although that user reads and
  replaces everything in it. The Windows check names its trustees (ST-1:
  the current user, SYSTEM and Administrators), and arti's `fs-mistrust`
  refuses on Unix an owner who is neither root nor the user it trusts
  (`check_one` in `src/imp.rs` of fs-mistrust 0.16.1, read in the
  registry on 2026-12-07). Should the Unix check also take the
  directory's owner and the user kyubi runs as, and refuse when they
  differ, with root as the one exception or with none?
  [privacy-and-security.md, verification.md]

  *Widened 2026-12-19* by Fable's second look
  ([HS-20](audits/2026-12-19-fable-second-look/HS-20.md), HS20-4): the
  Windows check has the same gap and two of its own. ST-1 reads neither
  the directory's owner nor its entries' flags, so a directory another
  user owns passes with a correct DACL, and one whose three entries are
  not inheritable passes though the files made in it take the process's
  default DACL. And a directory's DACL does not keep others out of the
  files in it: Windows grants "Bypass traverse checking" to Everyone and
  Users by default, so a file inside that carries its own entry for
  Users (moved in on the same volume, or made before the ACL was set)
  can be opened by its path
  (<https://learn.microsoft.com/en-us/previous-versions/windows/it-pro/windows-10/security/threat-protection/security-policy-settings/bypass-traverse-checking>,
  read 2026-12-19). On Unix a `0700` directory does stop traversal, so
  the two checks are not counterparts. Should the Windows check also
  read the owner, require inheritable entries, and look at the files and
  subdirectories it is about to open? Nothing calls ST-1 and ST-2 yet,
  and a root kyubi set up itself is sound, since `set_owner_only`
  applies inheritance to what is already there.

  *Answered 2026-12-23*: the user said that the check refuses an owner
  who is neither the user kyubi runs as nor root
  ([D825](architecture.md#decision-records)), and the plan they accepted
  says the rest ([D633](architecture.md#decision-records)). A folder of
  another user is refused; the user's own side is the user, root or
  SYSTEM, and Administrators. On Windows the entries must pass on to new
  files too. What others may reach is first closed to them, and kyubi
  refuses only what stays writable for them. Files that carry entries of
  their own are not looked at one by one: closing the folder gives the
  files already in it the folder's entries.

- **Q160. Which media loads without a click outside a joined room, and
  from other servers?**
  [privacy-and-security.md](privacy-and-security.md#matrix-leak-controls)
  says of `privacy.media.autoload` that whether media from servers other
  than the account's own should load only on click, at least for Tor
  accounts, "needs a Q-number"; this is it. The core's `media_loads`
  ([verification.md §13](verification.md#previews-and-media), EG-24,
  specified 2026-12-07) reads the setting, the homeserver's
  `m.media_preview_config`, the account's membership of the item's room
  and the click, and not the server an item is hosted on: in a joined
  room, loading on render tells a remote item's server roughly when it
  was first read. Should the item's server be an input, with other
  servers' media waiting for a click under `joined`, for every account
  or for `tor` and `tor-external` ones? And a reading the owner should
  confirm with it: an item of no room has no membership, so under the
  default `joined` it waits for a click. The design says that of the
  room directory; the rule also covers a user's avatar shown outside any
  room and the account's own avatar in the account list. Should those
  load? [privacy-and-security.md, verification.md]

  *Answered by the user, 2026-12-12, in part:* whether media hosted on a
  server other than the account's own loads without a click is a
  room-scope setting (default: it loads, as the owner expects it rarely
  to matter: the homeserver fetches and caches remote media, and does
  not tell the other server who asked), settable globally, per profile,
  per account, per space or per room. `media_loads` takes whether the
  item's server is the account's own and the setting: a spec change for
  the verus-specifier ([D78](architecture.md#decision-records)). Still
  open: whether an item of no room (an avatar outside any room, the
  account's own avatar) waits for a click under `joined`.

  *What the shell does since 2026-12-16, until the owner answers:* the
  account's own avatar, which the navigator shows, is passed to
  `media_loads` as an item of a joined private room, so it loads under
  `joined` and `private` and is held back under `never`. No other avatar
  of no room is drawn. Nothing tells a held avatar apart from a missing
  one, and none has a click to load it.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the account's own avatar
  loads as an item of a joined private room does, so `never` still holds
  it back. No other avatar of no room is drawn; one that ever is waits
  for a click.

- **Q161. Are the attachment action's three readings right?**
  [privacy-and-security.md](privacy-and-security.md#core-and-shell)
  gives the core the decision "what to do with an attachment (strip,
  re-encode, ask, refuse)". The core's `attachment_action`
  ([verification.md §17](verification.md#17-attachment-decisions), AT-9
  and AT-10, specified 2026-12-07) had to read three things into it.
  First, a fifth answer, `AsIs`: an item kyubi does not process whose
  parse found nothing is uploaded without a question, since AT-6 gives a
  clean inventory its permit. Second, a video in which nothing was found
  is such an item, although the design says kyubi "sends a video
  unmodified only after the user confirms it in the review panel"; kyubi
  has no parser that sees everything a video can hold, so "found
  nothing" is weaker for a video than for a photo. Should a video always
  need a confirmation, which would have `kyubi-media` report a finding
  for every video or AT-6 read the item's type? Third, with
  `privacy.attachments.strip` off nothing is processed and the item's
  own inventory decides, so a photo with EXIF is asked about finding by
  finding, or refused under `privacy.attachments.unstrippable = refuse`.
  Is that what turning the setting off should mean?
  [privacy-and-security.md, verification.md]

  *Answered by the user, 2026-12-12:* the first and the third readings
  stand. A video always needs a confirmation, even when its parse found
  nothing, since none of kyubi's parsers sees everything a video can
  hold; whether `kyubi-media` reports a finding for every video or AT-6
  reads the item's type is the verus-specifier's choice
  ([D80](architecture.md#decision-records)).

- **Q162. Which file names does the save dialog treat as
  shell-interpreted, and does the core clean the rest of the name?**
  [privacy-and-security.md](privacy-and-security.md#saved-files) has a
  saved file "whose type the shell interprets (`.lnk`, `.url`,
  `.library-ms`, `.searchConnector-ms`, and, inferred, `.scf`,
  `.desktop` and the like)" saved with `.bin` appended. The core's
  `saved_name`
  ([verification.md §17](verification.md#17-attachment-decisions),
  AT-19, specified 2026-12-07) takes those six and no other. "And the
  like" needs a list: candidates are `.pif`, `.website`, `.theme`,
  `.search-ms`, `.appref-ms` and macOS's `.webloc` and `.inetloc`, none
  of them checked. Which belong on it? And the rule reads the extension
  alone. A path separator, a control character, a right-to-left
  override, a reserved device name and the name's length are left to the
  save dialog and the user. Should the core clean the offered name as
  well, and how? [privacy-and-security.md, verification.md]

  *Answered by the user, 2026-12-12:* `saved_name` adds `.pif`,
  `.website`, `.theme`, `.search-ms`, `.appref-ms`, `.webloc` and
  `.inetloc` to its six, and the core cleans the rest of the offered
  name: path separators and control characters are replaced,
  bidirectional override and isolate characters are removed, a reserved
  device name (`CON`, `NUL`, `COM1` and the like, with or without an
  extension) is changed so that it is no longer one, and the name is cut
  to a length the file systems allow, keeping its extension. The exact
  replacements are the verus-specifier's to state. A spec change of
  AT-19 ([D80](architecture.md#decision-records)).

- **Q186. Is a file kyubi has no parser for unparsable, or a finding?**
  `kyubi-media` (built 2026-12-07) has no parser for WebM video or for a
  type without an allow-list entry, so it cannot say what such a file
  holds. It reports one as an item whose parse failed
  (`parse_ok: false`), which AT-6 refuses under either value of
  `privacy.attachments.unstrippable`
  ([verification.md §17](verification.md#17-attachment-decisions)): a
  WebM clip or a `.tar` cannot be sent at all. The other reading Q141
  names would report it as parsed, with one finding of kind `Unknown`,
  which the user can confirm under `ask`; verification.md's table of
  verified islands also says "a parse failure becomes a finding". Which
  is wanted, and does the answer differ between a type with no parser
  and a parser that failed? [verification.md, privacy-and-security.md]

  *Answered by the user, 2026-12-12:* a file of a type kyubi has no
  parser for (a WebM clip, a `.tar`) is a parsed item with one finding
  of kind `Unknown`, which the user may confirm under `ask` and which
  `refuse` refuses. A parser that ran and failed is still a failed
  parse, refused under either value (Q141). A change in `kyubi-media`;
  AT-6 is unchanged ([D80](architecture.md#decision-records)). Built
  2027-01-02; until then such a file was refused.

- **Q187. Is every part a keep list drops a finding?** For a JPEG, PNG,
  WebP or GIF image, `kyubi-media` lists as a finding every part a strip
  would leave out: each part the core's keep list drops and the bytes
  after the end, beside the kinds of the EXIF fields that `kamadak-exif`
  reads. That is an allow-list reading of "what was found": a part
  nobody named is not taken as harmless. Two consequences. With
  `privacy.attachments.strip` off almost every JPEG is asked about,
  since its JFIF `APP0` segment is dropped. And a JPEG that `image`'s
  encoder writes carries a JFIF segment too, so a re-encoded JPEG would
  not pass the permit without a confirmation unless the step also drops
  that segment from its own output. Is the reading right, and should the
  re-encode run the JPEG keep list over what the encoder wrote? The
  inventory also lists each kind once, not each part or field; is that
  enough for the review panel? [privacy-and-security.md,
  verification.md]

  *Answered by the user, 2026-12-12, in part:* the allow-list reading
  stays, with two changes. The re-encode runs the JPEG keep list over
  what the encoder wrote, so kyubi's own output carries no dropped part.
  And a benign header, such as the JFIF `APP0` segment, is not a
  finding, so with stripping off a JPEG is not asked about for its JFIF
  segment alone; the list of benign parts, each with its reason, is the
  verus-specifier's ([D80](architecture.md#decision-records)). Still
  open: whether listing each kind once is enough for the review panel.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): listing each kind once is
  enough. The review panel is there to say what kinds of data leave with
  a file, and a list of every field would hide that.

- **Q175. What counts as a keymap conflict between two bindings?** The
  table under Conflict detection calls "two bindings for the same keys
  in the same stack from the same layer, different actions" an error in
  defaults and modules and a warning in the user's file. The
  specification of 2026-12-07 (KT-13) makes three choices in reading it.
  "The same layer" is the same column of the table: the defaults and all
  modules together, or the user's file. So a module that binds keys a
  default binds, or another module binds, in a predicate that matches
  the same panel, is an error, and the test of the shipped keymap fails
  on it; read as "the same source layer" it would be no finding at all,
  and the later binding would win unseen. Second, a clash holds only
  between two bindings that match at one depth of the stack: a deeper
  binding over a shallower one is the matcher's precedence, which the
  design uses (a thread panel holds a timeline, and both bind `g r`),
  and is no finding. Third, the component library's own bindings clash
  with nothing, and a binding of kyubi's that wins over one is silent,
  as the design's `Composer > Input` overrides are, while a binding of
  the user's that wins over one is reported as an override. Confirm, or
  name other rules. The design also names "a chord the OS reserves" by
  examples only; which chords those are on each system is not decided,
  and the specification leaves that table out. [verification.md,
  ui-and-keyboard.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the three readings of
  KT-13 stand. The chords an operating system reserves are answered
  under Q273.

- **Q176. In the composer, does `escape` cancel an edit before a reply,
  and where does text typed inside a mention go?** The Composer table
  says `escape` acts "in order: close the completion menu, cancel the
  pending reply or edit, leave the composer". The specification of
  2026-12-07 (SL-10) makes "the pending reply or edit" two steps when
  both are there, the edit first: cancelling an edit puts the earlier
  draft back, and that draft may have a reply target, which the next
  press clears. Should one press cancel both instead, or can the two
  never be pending together? For mentions (SL-7), the design says a
  mention is "deleted as a unit, kept in place by edits around it" and
  does not say what an edit that reaches into one does. As specified, a
  deletion or a replacement that reaches into a mention takes the whole
  mention with its text, and an insertion inside one is made directly
  behind it, which is what gpui-base 0.11.0's textarea does to its
  inline tokens. Confirm both, or name other rules. [verification.md,
  ui-and-keyboard.md] Built as specified on 2026-12-22
  ([D410](architecture.md#decision-records)): the edit first, then the
  reply, and a mention goes whole.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): as built: the first press
  cancels the edit and the next one the reply, and a mention goes as a
  whole.

- **Q177. Which pairs of theme tokens does the contrast check hold to
  which ratio?** The design says the validator "checks text tokens
  against their surfaces for 4.5:1 contrast and `focus_ring`, `border`,
  `accent` and the account colours for 3:1". The specification of
  2026-12-07 (BC-2) reads that as: `text`, `text_muted`, `text_disabled`
  and `link` on each of `background`, `surface`, `surface_raised` and
  `overlay` at 4.5:1; `focus_ring`, `border`, `accent` and each account
  colour beside each of those four at 3:1; and `hint_label_text` on
  `hint_label_background` at 4.5:1. Three things in it are choices.
  `text_disabled` is held to 4.5:1 because the sentence says "text
  tokens", although WCAG 2.2 SC 1.4.3 asks no contrast of inactive
  components, and a disabled colour that reaches 4.5:1 hardly reads as
  disabled: should it be exempt? Every checked token is held against all
  four surfaces, though a theme may never draw some of them on, say,
  `overlay`: should the pairs be fewer? And nothing is checked for
  `divider` (design-language.md has both proposals keep `border` for
  controls at 3:1 and `divider` for structure), `selection`, `hover`,
  `danger`, `warning`, `success`, the Matrix group, text on
  `code_background` or a token a design language adds (text on
  `accent`): should any of them be? ([Q117](#for-the-user) is now
  answered by D91 and D98, with canonical theme values in
  [Kyubi's theme file](../crates/kyubi-ui/assets/themes/kyubi/theme.toml),
  so this question now settles the validator's pair table on its own.)
  *Changed by D140, 2026-12-21:* a theme has no account colours, so the
  indicators held to 3:1 are `focus_ring`, `border` and `accent` alone.
  Since then nothing the validator runs at load holds a colour that
  marks an account: a theme's `hashed_colors` anchors are checked
  against the surfaces only for the built-in themes, by a test. Should
  the validator hold a theme file's anchors to a ratio on the four
  surfaces too? [verification.md, ui-and-keyboard.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the pairs and ratios stand
  as specified, `text_disabled` at 4.5:1 included, because a disabled
  control still has to be read. No more pairs are checked for now, and a
  theme file's `hashed_colors` anchors are not held to a ratio at load.

- **Q178. How does the members view order and filter a room's members?**
  The design says only that the view lists them and that creators are
  shown as "creator" (MSC4289). The specification of 2026-12-07 (MB-1 to
  MB-7) lists creators first, then the other members by power level from
  the highest, then by display name, with a member who has none last;
  members it does not tell apart keep the SDK's order. A creator's power
  level is not read, so creators stand by name among themselves. Names
  are compared by code point after case folding, with no collation by
  language. The filter keeps the members whose folded name contains its
  folded text; it reads no user ID, since none reaches the view, so a
  member without a display name is found only with no filter. Confirm,
  or name another order (by name alone, by role groups, by recent
  activity) or another match (a subsequence as in the palette, the user
  ID's local part matched in the actor). [verification.md,
  ui-and-keyboard.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the order and the filter
  stand as specified: creators, then by power level, then by name, with
  the filter reading names only.

- **Q179. When and how often is a poll's failed back-fill asked for
  again?** A vote is refused for a poll whose back-fill from
  `/relations` failed ([D67](architecture.md#decision-records)), and
  nothing asked again. The design names no rule. The specification of
  2026-12-07 (PL-20 to PL-24) has the account's actor ask again by
  itself at most five times, after waits of at least 30, 60, 120, 240
  and 480 seconds, each lengthened by up to as much again by a random
  seed so that two accounts in one room do not retry together (D11);
  after the fifth, or at any time before, a vote of the user's on the
  poll asks again at once, and that vote itself is still refused.
  Nothing else asks: not the account's sync coming back, and not the
  poll being drawn again. Confirm the rule and its numbers, or name
  others: no retry without the user, a retry when the account comes back
  online, a vote that is held and sent once the retry completes, or
  settings in place of the constants. [verification.md,
  features-and-mscs.md]

  *Answered by the user, 2026-12-12:* the rule and its numbers stand
  (five retries after at least 30, 60, 120, 240 and 480 seconds, each
  lengthened by the seed, and a vote asks at once), and the actor also
  asks again when the account's sync comes back after it was offline,
  with the same per-account jitter (D11). A spec change of PL-20 to
  PL-24 ([D80](architecture.md#decision-records)).

- **Q191. After a removal, does the marker colour follow a counted
  position, or is `order` renumbered?** (The milestone plan's U11.)
  While no account can be removed, an account's registry `order` is its
  position, and the `auto` marker colour is `order` modulo 8 (MK-1). A
  removal leaves a gap: orders 0 and 8 become neighbours with one
  colour. Either the colour comes from a core function of the account's
  position among the registry's orders and `order` is not renumbered, or
  removal renumbers the `order` of every later account.
  *Suggested: the position function*, which is what
  [verification.md §22](verification.md#22-account-markers-and-selection-moves)
  specifies as MK-2 and MK-3 (2026-12-07), in a commit of its own, so
  that the other answer replaces that commit alone (and the commit that
  proves it, which holds nothing else). The plan gave as its reason that
  renumbering changes the remaining accounts' colours. Worked through,
  it does not tell the two apart: with orders 0, 1 and 2 and the middle
  account removed, the last account goes from the third colour to the
  second under both, as
  [Account markers](accounts-and-crypto.md#account-markers) already says
  of a removal. What differs is the registry: renumbering rewrites the
  other accounts' entries at every removal and keeps the numbers dense;
  counting leaves them alone, and `next_order` (ST-7) goes on from the
  greatest number in use. A third reading would keep every remaining
  account's colour, `order` modulo 8 of the old numbers, and accept
  neighbours of one colour. And whose orders are counted: all of the
  registry's, or those of the window's profile (D37)?
  [accounts-and-crypto.md, verification.md] *Moot, 2026-12-21:* the user
  decided that nothing takes a colour from an account's place in the
  list ([D140](architecture.md#decision-records)). An account's colour
  is its identity colour or neutral, so a removal changes no account's
  colour; `auto`, `accounts.marker_color` and MK-1 to MK-3 are removed,
  and the registry's `order` is left as it is (no renumbering).

- **Q192. Are the readings of the account state's other edges right?**
  The States diagram of
  [accounts-and-crypto.md](accounts-and-crypto.md#states) draws the
  usual edges for unlocking, the Tor bridge, pausing and resuming, an
  unsupported server and signing in again, and the core now decides them
  for every state
  ([verification.md §18](verification.md#18-account-state), AS-9 to
  AS-15, specified 2026-12-07; the section lists every reading). Four of
  them are choices the design does not make. (1) A soft sign-out
  answered by a login that returns another device is refused and nothing
  is deleted; the alternative is to replace the store, as after a hard
  sign-out. Which? (2) A registry entry that is not `enabled` starts
  `Paused` without its keys being read, a pause is taken from every
  state but the signed-out two, and a pause followed by a resume is the
  one way to start a stopped or unsupported account again within a run.
  Is a restart action of its own wanted? (3) A ready bridge and a login
  lead to `Starting`, and `Syncing` is entered only when the sync
  service reports that it runs; the diagram draws both straight to
  `Syncing`. Should the diagram change? (4) A sync report still moves an
  account that waits for Tor, so the state can read `Offline` while the
  bridge is down; only the `tor` policy waits, not `tor-external`. Is
  that the wanted display? [accounts-and-crypto.md, verification.md]

  Since 2026-12-18 the first half of (4) is overtaken: no sync report
  moves `WaitingForTor` (AS-5), so the state no longer reads `Offline`
  while the bridge is down; its second half, `tor-external` not waiting,
  stands. (5) The bridge's `Down` moves only an account that syncs or
  sends, so a paused, locked, stopped or unsupported `tor` account does
  not read "waiting for Tor", where Restart step 1 of
  privacy-and-security.md marks "every Tor account". Should those show
  it? (added 2026-12-19, from the audit of AS-11's frozen spec)

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (1) a login that returns
  another device stays refused, and nothing is deleted. (2) No restart
  action of its own; pausing and resuming does it. (3) The diagram
  changes to what the core decides, by way of `Starting`. (4)
  `tor-external` does not wait. (5) An account that is paused, locked,
  stopped or unsupported keeps saying so while the bridge is down.

- **Q193. Are the readings of account removal right, and what does a
  start make of a removal the process died in?**
  [Removing an account](accounts-and-crypto.md#removing-an-account)
  lists eight steps, and the core now hands them out one at a time
  ([verification.md §20](verification.md#20-storage-decisions), ST-13 to
  ST-17, specified 2026-12-07; the section lists every reading). (1)
  Within step 5 the core deletes the keyring entries before the
  directories, so that nothing can run or be read once a later step
  fails; the list names the directories first. Is that order right? (2)
  The question of step 6, whether to keep the settings, is asked in the
  dialog before anything is done. (3) "One account per action" is read
  as one removal running at a time: a second is refused while one runs,
  and nothing delays a removal the user starts right after another.
  Should the core space them, as it spaces a fanned-out action? (4) A
  step that fails ends the run and keeps the registry entry; the user
  runs the removal again. (5) A process that dies after the secrets are
  gone leaves an entry the next start shows as a locked account, and one
  that dies earlier leaves an account that starts again. Should the
  registry record that a removal began, so that the next start finishes
  it? That would be a new registry field. [accounts-and-crypto.md,
  verification.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the readings stand. (3)
  Removals are not spaced, since each is a separate act of the user. (5)
  The registry records no removal that began; a run that died is started
  again by the user.

- **Q194. Are the readings of cross-verification right?**
  [Cross-verifying own accounts](accounts-and-crypto.md#cross-verifying-own-accounts-optional-off)
  gives the comparison of the two master keys and the pair's
  `security.encryption.cross_verify` entry to the core, which now
  decides them
  ([verification.md §25](verification.md#25-verification-actions), KV-9
  to KV-12, specified 2026-12-07; the section lists every reading). (1)
  An entry is read as an unordered pair that allows both directions.
  Should a direction be listed by itself? (2) "Pairs that include a Tor
  account" is read as `tor` or `tor-external`. (3) Two accounts of one
  user ID, logged in twice, are refused, as an account is for itself.
  (4) The setting is of the application scope, so a pair may be of two
  profiles, and the core does not ask for the profiles. Accounts kept in
  different profiles are kept apart on purpose (D37): should a pair
  across profiles be refused, or need the second confirmation?
  [accounts-and-crypto.md, verification.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (1) to (3) stand as
  specified. (4) A pair across two profiles is refused, since profiles
  keep accounts apart ([D134](architecture.md#decision-records)) and a
  cross-signature would tell both servers that they belong together.

- **Q195. Are the readings of "profiles hold accounts" in the layout
  right?** D37 asks that `open` and `transfer` never carry an account's
  panel into a window of another profile, and the core now has the two
  edits behind a check
  ([verification.md §1](verification.md#1-workspace-and-layout-tree),
  LT-44 to LT-46, specified 2026-12-07; the section lists every
  reading). (1) The window's profile and the registry's rows are
  arguments of each call. Should a workspace hold its window's profile
  itself, so that the shell cannot pass another? (2) A panel that spans
  all accounts, such as the navigator's all-accounts view, may move to a
  window of another profile, where it shows that profile's accounts.
  Should it be refused, or closed, instead? (3) An `open` of a context
  that is open already is refused too when its account is not at home,
  where plain `open` would focus the panel. (4) D37 names `open` and
  `transfer`. `insert`, `split`, `replace_context`, `open_thread_tab`
  and the layout loaders also take a panel's facts from the shell:
  should they get the same check, and should every edit be proved to
  keep a window to its profile? [architecture.md, verification.md]

  *Answered by the user, 2026-12-12:* the workspace holds its window's
  profile, so the shell cannot pass another, and a panel never moves
  between windows: there is no edit that carries a panel to another
  window, so the all-accounts panel's move (2) does not arise. Every
  edit that adds a panel (`open`, `insert`, `split`, `replace_context`,
  `open_thread_tab`, the loaders) is checked against the workspace's
  profile (4), and an `open` of an account not at home is refused (3). A
  spec change of LT-44 to LT-46 for the verus-specifier
  ([D79](architecture.md#decision-records)).

- **Q202. Which feature-module bindings does the `standard` preset
  keep?** The `standard` keymap preset (D28, D50) has no binding of the
  core's that starts with a bare printable key or `space` (built
  2026-12-07). A module's key binding fragment names no preset, and
  fragments are bound whatever the preset, so `standard` still has the
  modules' `space p p` (pins), `space v 1` (polls), `space r r`
  (reporting) and the threads list's `j`, `k`, `m` and `n`. Keep every
  fragment in both presets, as built? Leave out in `standard` a fragment
  whose first keystroke is a bare printable key or `space`, its action
  then reached from the palette (a rule over the keystrokes, so a
  `kyubi-core` function)? Or let a fragment name its presets, each
  module writing chords for `standard`? Since D119 (2026-12-20) the same
  holds for the `kyubi` preset, which has no `space` sequence of the
  core's either but still the modules'. [ui-and-keyboard.md,
  features-and-mscs.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): modules keep their
  bindings in every preset, as built. A module that wants chords for
  `standard` can add them.

  *Answered by the user, 2026-12-25*
  ([D564](architecture.md#decision-records)), which replaces that: the
  modules' `space` sequences belong to the Vim keys alone, and the
  actions that need a key without them get one. The modules' other bare
  keys stay in both presets. *Answered further, 2026-12-26*
  ([D568](architecture.md#decision-records)): `standard` has no bare key
  of a module either.

- **Q203. Do the `ctrl-w` window commands stay in the `standard`
  preset?** D50 gives `standard` no `space`-led sequences, because a
  leader chord would bring back multi-stroke sequences in a preset meant
  to avoid them. The `ctrl-w` sequences (`ctrl-w h`, `ctrl-w v`, ...)
  start with a chord but take two keystrokes, and the design keeps them
  as part of the chord layer that works outside text
  ([The keyboard model](ui-and-keyboard.md#the-keyboard-model)). As
  built on 2026-12-07 they are in both presets. Keep them, or leave them
  to the palette in `standard`, which reaches all of them, since none
  takes arguments? [ui-and-keyboard.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): they stay in both presets.
  *Answered by the user, 2026-12-26*
  ([D568](architecture.md#decision-records)): `ctrl-w` closes the tab in
  `standard`, as in a browser, and leads nothing there.

- **Q206. How does the members view show a room's other memberships?**
  The design names the view and its order (Q178), not how joined,
  invited, left and banned members share it. As built on 2026-12-07 the
  view shows one membership at a time, joined first, and `]`/`[` move
  through joined, invited, left and banned, each listed in §38's order;
  a single list in §38's order would put a banned former administrator
  among the joined members, since the core's order does not read the
  membership. Knocking members are not listed: approving a knock is not
  built. Confirm, or name another layout: one list in sections (joined,
  invited, left, banned), joined and invited together, left and banned
  hidden by default, or knocks as a fifth membership.
  [ui-and-keyboard.md, TODO.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): one membership at a time,
  joined first, as built. People who asked to join become a further list
  when knocking is built.

- **Q207. May the members view show a member's user ID?** The view names
  a member by display name alone, and a member without one as "A member
  without a display name"; no user ID reaches the view, its
  accessibility IDs or its snapshot (as built, 2026-12-07, the default
  on record). If the owner says yes, in pixels only, the actor would
  send each member's user ID for drawing alone, never into an
  accessibility label, ID or the snapshot (D25: neither carries a Matrix
  identifier), so the view would draw text that its automation channel
  cannot read. Two members without a display name and of one power level
  could then be told apart on screen; today they are not, and they may
  swap places between two reads, since §38 keeps the SDK's order for
  members it does not tell apart (Q178). Matching the filter against the
  ID's local part would further need §38's `MemberSeen` to carry it, a
  spec change. Say no, yes in pixels only, or the local part only.
  [ui-and-keyboard.md, verification.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): yes, in pixels only. The
  members view draws the user ID, and neither its accessibility labels
  and IDs nor its snapshot carries it, as D25 requires. The filter keeps
  reading names only.

- **Q210. What does "Remove account" do when it runs again after its
  sign-out succeeded?** A removal run that signed the device out and
  then failed at a later step keeps the registry entry
  ([verification.md §20](verification.md#20-storage-decisions), ST-15),
  and the user runs the removal again. Run again as "Remove account", it
  fails at once at the sign-out: the token is revoked, or the actor has
  stopped. Only "Forget locally" finishes it, and the account manager's
  dialog (built 2026-12-07) does not say so. Should a sign-out the
  server answers with an unknown token count as done, which is a change
  to the core's run, or should the dialog offer "Forget locally" after a
  failed run that had passed the sign-out? [accounts-and-crypto.md,
  verification.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): an answer of "unknown
  token" to the sign-out counts as signed out, so running "Remove
  account" again finishes the removal.

- **Q223. Which edit of a custom event applies?** matrix-sdk applies no
  edit to an event of a type it does not know, so a module's own
  aggregation asks the core
  ([verification.md §39](verification.md#39-custom-event-edits-and-reaction-rows),
  CE-1 to CE-6, specified 2026-12-07; the section lists every reading).
  (1) The core follows the Matrix specification (v1.19): of the valid
  edits the one with the latest `origin_server_ts`, and of those with
  one timestamp the larger event ID. matrix-sdk-ui 0.20.0 takes the edit
  that stands last in the timeline for an `m.room.message`, and does not
  try the valid edit before it when that one is invalid, where the core
  applies it. So the two can differ in one timeline when edits arrive
  out of the order of their timestamps. Follow the specification, or the
  SDK? (2) An edit of an event that arrived encrypted counts only if it
  arrived encrypted itself. The specification says "should"; without the
  rule a homeserver could replace what an encrypted message shows. (3)
  An edit that could not be decrypted is passed over until it can be,
  and nothing tells the user that a later edit is waiting. Should the
  row say so? (4) An edit of the account's own that is still on its way
  shows at once, the one queued last first, also over an edit another of
  the user's devices sent meanwhile, as
  [D67](architecture.md#decision-records) accepts for a poll response.
  [verification.md, features-and-mscs.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (1) the Matrix
  specification's rule. (2) and (4) stand. (3) The row does not say that
  an edit waits for its key; the edit appears when the key does.

- **Q224. How is a reaction row ordered, and what does it count?** `1` …
  `9` toggle the nth reaction of the selected event
  ([ui-and-keyboard.md](ui-and-keyboard.md#timelineevent)), so the order
  of a row decides what a key does. For the rows a module aggregates
  itself the core now decides it
  ([verification.md §39](verification.md#39-custom-event-edits-and-reaction-rows),
  CE-7 to CE-12, specified 2026-12-07; the section lists every reading).
  (1) The groups stand in the order of their earliest reactions, by
  timestamp and then event ID, and so do the users within a group. A
  reaction that is no earlier than those counted moves nothing, where an
  order by count (Element Web's, from recall and not read for this
  question) would move a group between the look and the key press. Is
  that the wanted order? (2) matrix-sdk-ui keeps keys in the order it
  applied them and moves the last key into the place of one that is
  removed; the rows of ordinary messages, which kyubi does not draw yet,
  would get that order unless they are put through the same rule. Should
  every reaction row use the core's order? (3) The row counts
  `m.reaction` events alone and groups by key alone; an event that is
  redacted has no row; a reaction of the account's own that is still on
  its way is counted, last. (4) An emoji with and without a variation
  selector are two keys, as the strings differ. [verification.md,
  ui-and-keyboard.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): by the earliest reaction,
  in every reaction row, so that `1` to `9` keep their meaning while
  others react. (3) and (4) stand.

- **Q227. What does a restored account show when its start fails?** At
  application start a restored account waits its delay, then its client
  is built and its session restored (D73). When the server answered
  without simplified sliding sync, the core's `after_server_check` makes
  it `Unsupported` (AS-13). Every other failure (a store that holds no
  `/versions` answer while the server cannot be reached, a policy the
  core refuses, a session the SDK does not restore, an actor that does
  not start) is taken as the actor's end: `after_stop` makes it
  `Stopped`, and nothing tries again in this run. Should such an account
  rather be `Offline` or `Error`, and try again after its own delay from
  the core? Only a new core decision can answer either way
  ([TODO.md](../TODO.md), timed delays). [accounts-and-crypto.md,
  verification.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): such an account is shown
  as `Offline`, with the reason where there is one to give, and tries
  again after a delay of its own from the core. A policy the core
  refuses and a session the SDK cannot restore are not tried again and
  show as `Error`.

- **Q235. How often does an account read its server facts again?** Each
  account's actor reads its server facts again on a timer of its own,
  whose phase `phase_in` computes from a seed drawn for that account and
  that timer (D11; built 2026-12-07 with the suggested period).
  Suggested: 24 h, the lifetime matrix-sdk gives its cached `/versions`
  answer (`TtlValue::STALE_THRESHOLD`, matrix-sdk-common 0.20.0
  `src/ttl.rs` L47, read 2026-12-07 in the locked registry source). What
  a reading sends: `/versions` comes from that cache, and a read of an
  expired value returns it and starts a fetch in the background
  (matrix-sdk 0.20.0, `client/mod.rs` L2777-L2818, read 2026-12-07), so
  the timer adds no `/versions` request of its own; `/capabilities` is
  not cached and is requested at each reading, but only when a module's
  gate names a capability, which none of this release's modules does. So
  with this release's modules a reading sends nothing. What changes at
  12 h: a module that names a capability makes two `/capabilities`
  requests a day per account instead of one, each at the account's own
  phase; a change in the server's versions or flags reaches the gate
  within about 24 h of cache plus one period, so about 36 h instead of
  48 h. That bound is inferred on the reading that the SDK's own
  requests refresh an expired cache soon after it expires (matrix-sdk
  0.20.0 `http_client/mod.rs` L380-L415 asks the cache for the requests
  whose path depends on the version; not traced request by request). The
  other triggers (account start, sync recovery, `M_UNRECOGNIZED`) are
  the same under either choice. The period is
  `kyubi_matrix::account::actor::SERVER_FACTS_PERIOD`.
  [features-and-mscs.md, accounts-and-crypto.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): every 24 hours.

- **Q239. May a Matrix link start a chat with another local account?** A
  Matrix link to a user the panel's account has no joined direct room
  with asks before it starts one, and `link::Confirm` creates the direct
  room through the SDK's `create_dm` (privacy-and-security.md, inventory
  row 47). When the user the link names is another account in this
  application, the room and its invite link the two accounts on their
  homeservers, which D11 otherwise avoids, and the invite is something
  sent between two local accounts over Matrix, which D46 forbids for
  keys. The core's `link_opens` does not know which users are local
  accounts. Should such a chat be refused, asked about a second time as
  cross-verification is (row 37), or allowed after the one question? A
  rule here is a new core decision over the local accounts' user IDs
  ([TODO.md](../TODO.md), Matrix links in the shell). [D11, D46,
  privacy-and-security.md]

  *Answered by the user, 2026-12-23*
  ([D821](architecture.md#decision-records)): asked about every time, by
  a question that names both accounts.

- **Q255. Should an MP3 stripped of its tags still sniff as MP3?** The
  `attachment` fuzz target found it on 2026-12-12 (in its first
  60-second run, on Windows): an MP3 whose ID3v2 tag is followed by two
  zero bytes before the first MPEG frame. `kyubi-media` sniffs it as
  MP3, since it starts with `ID3`. The strip under original quality
  removes the tag with `lofty`, which keeps the two bytes, so the
  stripped file starts `00 00 FF F3`. kyubi's MP3 signature (`ID3`, or a
  layer III frame sync at the first byte, in `sniff.rs`) no longer
  matches it, and it sniffs as no type at all. Nothing breaks today: the
  upload keeps the type sniffed from the original, and the permit reads
  the re-parse `lofty` makes of the stripped bytes as MP3. But a
  stripped file is not of the type kyubi itself would give it, and a
  receiving client that sniffs as strictly would not play it. Which is
  wanted: (1) the strip also drops the bytes before the first frame, so
  its output starts at a frame sync; (2) the MP3 signature looks past
  bytes before a frame sync; or (3) leave it, as a file malformed to
  begin with? The signatures are under review in [TODO.md](../TODO.md)
  ("Review `kyubi-media`'s first code"). [privacy-and-security.md,
  verification.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (1): the strip also drops
  the bytes between the tag and the first frame, so that a stripped file
  is still recognised as MP3.

- **Q250. What is selected in the members view when the selected member
  is no longer listed?** The design says the selection "is dropped"
  ([ui-and-keyboard.md](ui-and-keyboard.md#views)), the view selects
  nothing since 2026-12-07, and the core's `selection_after` specifies
  that
  ([verification.md §38](verification.md#38-member-order-and-filter),
  MB-8, specified 2026-12-12; the section lists every reading). (1)
  Nothing, as specified: the next `j` selects the first member and the
  next `k` the last (NV-5). Or the nearest member that was listed after
  it, else the nearest before, as the timeline list does for a row that
  is gone (TL-9)? Or the first member? The second answer makes the list
  drawn before the change an input, which is a change to the frozen
  contract. (2) A filter that hides the selected member drops the
  selection, and clearing the filter does not bring it back. Should the
  view remember the member while a filter hides it? [verification.md,
  ui-and-keyboard.md]

  *Answered by the user, 2026-12-12:* yes, both as specified. A selected
  member that is no longer listed leaves nothing selected, and a
  selection a filter dropped does not come back when the filter is
  cleared. No change: MB-8 stands as frozen, and was proved the same
  day.

- **Q251. Where does a panel go that the app opens without the user's
  action, and what may it change?** The design opens an account's
  verification panel when a request arrives, "in the background", and
  focus moves only on the user's action. The core's `open_background`
  now specifies such an open
  ([verification.md §1](verification.md#1-workspace-and-layout-tree),
  LT-47, specified 2026-12-12; the section lists every reading), and the
  shell's call waits for this answer. (1) A focused start panel refuses
  the open: a request that arrives while the user is on the start panel
  opens no panel and leaves its notice as it does today. Replacing the
  start panel there would hand the keyboard to a panel the user did not
  open. Should the panel take the start panel's place all the same, or
  open in a new group beside it? A start panel that is not focused is
  replaced, as in a new window, whose default layout focuses the room
  list in the left dock. (2) Elsewhere the panel becomes a tab of the
  centre's most recently focused group and is not activated, also when
  that group is not the focused one, so no group changes what it shows.
  Should it be shown at once in a group that is not focused? Should it
  land beside the account's other panels instead? (3) A context that is
  open already is left as it is, not revealed. (4) The open is an undo
  step: `undo` takes the panel away, and an arriving request empties the
  redo stack. Should it stay out of the undo history? (5) A new tab in a
  collapsed group, or behind a zoom, is out of sight; how the view draws
  attention to it is not designed. [verification.md, ui-and-keyboard.md,
  accounts-and-crypto.md]

  *Answered by the user, 2026-12-12, in part:* the specifier's readings
  stand ("sounds good"). The panel becomes a tab of the centre's most
  recently focused group and is not activated; it takes a start panel's
  place only when that start panel is not focused; on a focused start
  panel the open is refused and only the notice shows; a context that is
  open already is left as it is; and the open is an undo step. No
  change: LT-47 stands as frozen, and its proof and the shell's call no
  longer wait. Still open: (5), how the view draws attention to a new
  tab that is out of sight.

- **Q258. Which accounts does kyubi refuse to verify with: the
  profile's, or every account it holds?** The design says kyubi never
  runs interactive verification between its own accounts, because the DM
  room links the two on both homeservers
  ([accounts-and-crypto.md](accounts-and-crypto.md#cross-verifying-own-accounts-optional-off)).
  The core's `request_permit` and `party` compare the other user's ID
  with a list the shell gives them, and do not say which accounts are on
  it ([verification.md §25](verification.md#25-verification-actions),
  KV-13 to KV-16, specified 2026-12-12; the section lists every
  reading). (1) Is the list the accounts of the profile the account
  belongs to, as TODO.md's item says, or the accounts of every profile?
  With the profile's alone, kyubi makes the room between two of the
  user's accounts whenever they are in different profiles, and profiles
  are how the user keeps accounts apart
  ([D37](architecture.md#decision-records)). With every profile's, a
  refusal shows in one profile's window that another profile holds that
  user: anyone at the screen can try a user ID and see. Should a refusal
  then read like any other failure? (2) An account's user ID is in its
  session, so a locked account has none kyubi can read. As specified,
  the list then counts as not read, and no other account of the list
  verifies with another user until the account is unlocked or removed.
  Or is a locked account left out, which lets a request through to its
  user? (3) While the list cannot be read at all, every user but the
  account's own is refused, as KV-9 refuses under a setting that cannot
  be read. Confirm. (4) A user ID is compared byte for byte. Should an
  ID the user typed be brought to one spelling first, and which (the
  server name in lower case)? [verification.md, accounts-and-crypto.md]

  *Part (1) answered by the user, 2026-12-23*
  ([D821](architecture.md#decision-records)): every account kyubi holds,
  not only the profile's. Parts (2) to (4) stay open.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): for (2), kyubi refuses
  while the user ID of any account it holds cannot be read, and says
  that an account is locked. It reads the user ID of every account it
  can, started or not, so that only a locked one has this effect. For
  (3), confirmed. For (4), nothing sent is changed, since the
  [specification](https://spec.matrix.org/latest/appendices/#server-name)
  treats server names case-sensitively (read 2026-12-23), but this one
  comparison takes both server names in lower case, so that another
  spelling of an own account is refused as well.

- **Q259. What does kyubi do with a verification request that comes from
  another of the user's own accounts?** The room that carries it exists
  already, so both homeservers have seen the link. As specified, the
  request is shown like any other and takes `Cancel` alone, at every
  step and whichever side began the flow
  ([verification.md §25](verification.md#25-verification-actions),
  KV-15, specified 2026-12-12). `Cancel` sends a cancellation into that
  room (inferred from the spec's verification in a room; not traced in
  the SDK). (1) Keep `Cancel`, or let such a request take no action at
  all, so that kyubi sends nothing more into the room and the flow times
  out? The second answer changes KV-4, which says every flow that has
  not ended can be cancelled. (2) Is the request shown, and does it say
  why it cannot be accepted? Saying so names the other account as the
  user's own on screen. (3) A flow that began before the other account
  was added to kyubi stops at the user's next command. Should kyubi
  cancel it by itself when the account is added? [verification.md,
  accounts-and-crypto.md]

  *Widened 2026-12-19* by Fable's second look
  ([HS-25](audits/2026-12-19-fable-second-look/HS-25.md), HS25-1): (1)
  and (3) rest on a premise that matrix-sdk-crypto 0.20.0 does not keep.
  It cancels a request that is neither done nor cancelled with
  `m.timeout` ten minutes after it was made or received, and sends the
  cancellation into the room, so "no action at all" still sends. It also
  answers the other side's `accept` and `key` events at once, and
  finishes a SAS on the other side's `mac` or `done`, signing the other
  user's master key and uploading the signature, with no command. So a
  flow with user X confirmed on A, then X's account added to kyubi and
  the flow confirmed on X's other client, completes an interactive
  verification between two of the user's accounts and uploads the
  signature KV-9 allows only for a pair in
  `security.encryption.cross_verify`. The choices left: accept the
  timeout and the completion of what was already confirmed, and say so;
  have the core answer "cancel now" for a flow whose party has become
  `OwnAccount`, which reading 7 rules out today; or keep such a request
  away from the SDK's machine, which kyubi cannot do once the event is
  processed. verification.md §25's "Kyubi cancels nothing by itself" and
  "the SDK answers no request and moves no flow on without a command" do
  not hold of the SDK as pinned.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the request is shown, says
  that it comes from another of the user's own accounts, and takes
  `Cancel` alone. Its text says that a verification already confirmed on
  this side may still finish. *Still open for the user:* what to do
  about that last case, in which matrix-sdk completes the verification
  by itself and uploads a signature that KV-9 allows only for a listed
  pair.

- **Q260. The size and the format of a re-encoded image: are the
  rounding, the unread bound and the meaning of "has alpha" as wanted?**
  Steps 5 and 6 of the image pipeline
  ([privacy-and-security.md](privacy-and-security.md#images)) are
  specified in the core since 2026-12-12
  ([verification.md §17](verification.md#17-attachment-decisions), AT-20
  to AT-23; the section lists every reading). (1) A scaled image's long
  edge is `writing.images.max_dimension` exactly, and its short edge the
  nearest whole pixel, a half upwards and never less than 1. Confirm.
  (2) A bound that cannot be read, and a bound of 0, refuse the image,
  so it is not sent unless original quality is asked for. Neither is
  taken as "no limit", and the default of 2048 is not put in its place.
  Confirm, or say which is wanted. (3) "Has alpha" is read as the
  decoded image having an alpha channel, so an opaque image stored with
  one becomes PNG, which is larger than a JPEG. Should kyubi look at the
  pixels and write JPEG when none is transparent? That adds an input to
  the frozen contract. (4) Step 6 says lossy WebP input becomes JPEG. As
  specified, a WebP image with an alpha channel becomes PNG, lossy or
  not, since a JPEG would lose its transparency. Confirm. (5) No design
  document gives the JPEG quality, which `kyubi-media`'s encoder takes
  as a number, nor the bounds of `max_dimension`, which configuration.md
  calls "bounded". What are they? [verification.md,
  privacy-and-security.md, configuration.md]

  *Answered by the user, 2026-12-13
  ([D85](architecture.md#decision-records)):* (1) and (2) yes, as
  specified. (3) Yes: kyubi looks at the pixels and writes JPEG when no
  pixel is transparent. (4) An image with a transparent pixel is written
  as lossless WebP, not PNG (`image` 0.25.10 writes only lossless WebP;
  its documentation says it compresses better than PNG). (5) The JPEG
  quality is a setting, `writing.images.jpeg_quality`, default 85,
  bounds 1 to 100; `writing.images.max_dimension` keeps its default of
  2048, bounds 1 to 16384 (the decoder's limit). The owner asked for
  "configurable with sensible default"; the two defaults and the bounds
  were proposed by the orchestrator and accepted. AT-20 to AT-23 change
  for (3) and (4), through the verus-specifier and the verus-prover.
  Specified on 2026-12-13 as AT-32, which supersedes AT-22
  ([verification.md §17](verification.md#17-attachment-decisions));
  AT-20, AT-21 and AT-23 needed no change. What the answer leaves open
  is Q305 and Q306.

- **Q261. A typed device name: is a name of white space alone refused,
  and is 64 bytes the bound?** TODO.md's device-rename item left both to
  the specifier to propose. As specified since 2026-12-12
  ([verification.md §5](verification.md#5-device-name-generator), DN-9
  to DN-13; the section lists every reading): the empty name is never
  sent, which is D23's; (1) a name that holds white space and nothing
  else is never sent either, confirmed or not, white space being
  Unicode's `White_Space` property. A name of a zero-width space alone
  is not white space and is sent. Is that the wanted set, or should
  invisible characters outside the property be refused too, and which?
  (2) A name of more than 64 bytes of UTF-8 is never sent, the bound of
  a generated name (DN-3). Is a bound wanted at all, and is it 64 bytes?
  A name within it is within Synapse's limit of 100. (3) Nothing is
  trimmed: a name with spaces around it is sent as typed. Confirm. (4)
  The user's confirmation is for one name. A name changed after the
  warning is flagged again; a name flagged by another entry at the
  second ask is sent. Confirm. (5) No other character is refused: a
  control character, a line break between letters, a right-to-left
  override. Should any be? [verification.md, privacy-and-security.md]

  *Widened 2026-12-19* by Fable's second look
  ([HS-5](audits/2026-12-19-fable-second-look/HS-5.md), HS5-1): (6) A
  flagged name names the first entry it holds, and the avoid list puts
  the two public strings (the localpart, the server name) before the two
  private ones (the host name, the OS user name). A name that holds both
  a localpart and the host name it is part of (`sams-thinkpad` for
  `@sam` on the computer `sams-thinkpad`) is flagged for the user name
  alone, and the confirmation then sends the computer's name, which the
  warning never named. This is (4) with one ask and an unchanged list.
  Should the warning name every entry the name holds, and the
  confirmation cover only what it named?

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (1) to (5) stand as
  specified. (6) The warning names every entry of the avoid list that
  the name holds, and the confirmation covers only those.

- **Q268. What bounds `privacy.clipboard.secret_clear_secs`?** The
  design gives it as "seconds, bounded, default 45" without the bound.
  It was registered on 2026-12-12 as a `u32`, whose range is its only
  bound: `0` clears the clipboard as soon as the copy's timer runs, and
  a value of days leaves a copied recovery key on the clipboard until
  kyubi exits or something else is copied. Which minimum and maximum
  should the setting take (the registry declares them as `min` and
  `max`), and should `0` be refused or mean "clear at once"? The clear
  step itself is unchanged by the answer. [configuration.md,
  privacy-and-security.md]

- **Q278. Which CI caches should the 10 GB go to?** Since D83 the
  Windows lint, test and gui-windows jobs cache their target
  directories, 3.5 GiB together, which cut those jobs from 10 to 21
  minutes to 4 to 10 (measured 2026-12-12). GitHub gives the repository
  10 GB of caches and evicts the least recently used past that. Master's
  caches alone now come to about 9.2 GiB (the Linux e2e, gui-linux, lint
  and test jobs 5.3 GiB, the WSL distribution 0.4 GiB), so the caches of
  workflows that run less often, the nightly macOS jobs (about 2 GiB),
  a11y-linux (1.2 GiB) and release-check (0.5 GiB), are evicted and
  those runs build cold; the measurement evicted them once already. Keep
  it so; drop the gui-windows target cache (1.24 GiB, the job `gate`
  does not need) to leave room; or raise the repository's cache limit in
  its Actions settings, which since 2025-11-20 costs USD 0.07 per GB a
  month above the free 10 GB and, by GitHub's changelog, needs a paid
  Pro, Team or Enterprise account
  ([changelog](https://github.blog/changelog/2025-11-20-github-actions-cache-size-can-now-exceed-10-gb-per-repository/),
  [billing](https://docs.github.com/en/billing/concepts/product-billing/github-actions),
  read 2026-12-12)? Since D93 (2026-12-17) jobs share caches where they
  can, yet one full set still passed 10 GB, and the Linux lint cache,
  which every quick check reads, was evicted within minutes of being
  saved. Until this is answered the second choice stands: gui-windows
  and leak-os-windows read the Windows test cache and save none, and
  release-check saves none. [D83, D93, testing-and-automation.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the second choice stays,
  as built: the Windows UI jobs read the test job's cache and save none.
  Nothing is paid for.

- **Q263. Are hint rows read right?** The answer to Q145 groups hint
  targets into rows, "targets whose vertical extents overlap", and the
  core's rule for it is specified
  ([verification.md §15](verification.md#15-keyboard-tools), KT-19,
  2026-12-12; not proved yet). Five readings were made. (1) A chain
  makes one row: overlap is not transitive, so a tall target beside two
  short ones stacked puts all three in one row, read by their left
  edges. The other reading, a row as the targets one horizontal line
  crosses, gives no order there. Is the chain right, or should a tall
  target be split from the rows it bridges in some way? (2) Edges that
  touch do not overlap: a target whose top edge is another's bottom edge
  is in the row below. (3) A target of no height is in the row its top
  edge lies in, or in a row of its own. (4) In one row, targets with one
  left edge read from the higher one down, then as the shell listed
  them. (5) Only the left edge orders a row: a target's right edge and
  width are not read. [verification.md, ui-and-keyboard.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the five readings stand,
  the chain included.

- **Q264. Are the two refused hops and another server's media read
  right?** The answers to Q119 and Q160 are specified
  ([verification.md §13](verification.md#redirect-hops), EG-25 to EG-27,
  2026-12-12; not proved yet), and each left readings. Redirect hops:
  (1) "to `http` on another host" is read as written, so a plain hop
  from one onion host to another onion host is refused too, though Tor
  would encrypt it. Should only a hop to a host that does not end in
  `.onion` be refused? (2) The hop from `host` to `host.` is refused on
  every isolated slot, under `tor` as under `tor-external`, and letters
  still fold there. (3) EG-21 was not changed: a request to `host.`
  still takes the isolated slot of `host`. Should the slot count the dot
  as the redirect rule now does? (Under `tor` the helper pins the slot
  to the first spelling it is asked for, so a request to `host.` makes
  every later one to `host` fail until the view closes; audit of
  2026-12-16, [N-4](audits/2026-12-16-core-specs/N.md).) Media: (4) a
  read of `privacy.media.autoload_other_servers` that failed, or that
  had nothing to read, holds another server's media back, though the
  setting's default is to load. (5) The account's own server is the
  server name of its user ID, compared byte for byte with the server
  name of the item's `mxc://` URI, so a name in another case or with a
  port is another server. (6) The setting covers avatars as it covers
  the media of messages. [verification.md, privacy-and-security.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the readings stand. The
  stricter choice is kept where there was one: a plain `http` hop to
  another host is refused for onion hosts too, and a setting that could
  not be read holds another server's media back. The slot of `host.` is
  left as it is.

- **Q265. Are the two notification settings read right?** The answer to
  Q136 is specified
  ([verification.md §10](verification.md#10-notification-decision),
  NT-21 to NT-24, specified and proved 2026-12-12). Readings made with
  it: (1) a notification that names two accounts shows the text of an
  encrypted room, and the room's name, only where both accounts'
  settings allow it, the same cut Q136 still asks about for the content
  level. (2) The room is named at every content level, `generic`
  included, where its setting is on. (3) A merged notification carries
  the room's name as the account of the latest event holds it. (4) The
  name goes in the title, behind the account labels and a colon, or
  alone where no label is shown. (5) A room whose encryption state is
  not known shows its text at `full` under the default, as an encrypted
  room does. (6) With nothing to read, the defaults apply: an encrypted
  room's text is shown at `full`, and the room is not named.
  [verification.md, accounts-and-crypto.md]

  *Widened 2026-12-19* by Fable's second look
  ([HS-10](audits/2026-12-19-fable-second-look/HS-10.md), HS10-5): (7)
  matrix-sdk holds two names for a room: its `m.room.name` and a
  computed display name, which for a direct room without a name is the
  other member's display name and for a room with only an alias is the
  alias. If `room_name` is the computed name, a `generic` notification
  with `notifications.details.show_room` on names the sender, which
  `generic` exists to leave out, and a title can hold a room alias. Is
  `room_name` the `m.room.name` alone, so that a direct room is never
  named, or the name the room list shows? The window passes `""` today,
  so nothing rests on either reading; NT-22 should settle it before the
  actor reports a name.

  *Built 2026-12-23* ([D503](architecture.md#decision-records)): both
  settings are read, and (7) is read as the `m.room.name` alone, so a
  direct room without a name is not named. The seven readings are still
  the owner's to confirm.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the seven readings stay as
  built.

- **Q266. Should a room ID with a domain end at a space in logs too?**
  The answer to Q114 ends the span of an opaque room or event ID at the
  first space or control byte, and the redactor's rule for it is
  specified ([verification.md §6](verification.md#6-log-redactor), LR-9,
  2026-12-12; not proved yet). A room ID with a domain, `!`, a
  localpart, `:` and a server name, was left as it is: its localpart may
  hold spaces, as the specification allows, so
  `failed! retrying at 12:30` is still one span from the `!` to the
  `30`, and only a `!` with no such tail after it keeps its text. Should
  that localpart end at a space or control byte as well, which keeps
  more of a log readable and redacts less of a room ID that really holds
  a space? The same could be asked of a historical user ID and of a room
  alias, whose localparts may hold spaces too. Readings made with LR-9,
  to confirm: (1) a space is the byte `0x20` and a control byte is
  `0x00` to `0x1F` or `0x7F`, so bytes from `0x80` up, a no-break space
  in UTF-8 among them, belong to a span. (2) Punctuation does not end a
  span: `$HOME/bin` is one span. (3) An opaque ID that really holds a
  space is redacted only up to the space. [verification.md]

- **Q267. Should a layout loader refuse a session that holds a panel of
  an account not at home, or drop the panel?** The answer to Q195 is
  specified
  ([verification.md §1](verification.md#1-workspace-and-layout-tree),
  LT-48 to LT-51, 2026-12-12; not proved yet). Readings made with it:
  (1) a checked loader gives no workspace when the one it would make
  holds a panel of an account that is not at home in the window's
  profile: nothing is dropped or repaired. So a session saved before an
  account was removed, or moved to another profile, is refused whole and
  the window starts empty. Should such panels be dropped instead, as
  `prune` drops unavailable ones, or their region be replaced by the
  fallback's, as `restore_session` does for a region that is not well
  formed? (2) A loader asks about the workspace it makes, after its own
  refusals, so a pruned panel and an unused fallback are not asked
  about. (3) The registry's rows stay an argument of each checked call;
  only the profile is held. (4) The plain edits and loaders stay public
  beside the checked ones until `kyubi-ui` has moved over; should they
  then become private to the crate? (5) `replace_context_within` and
  `open_thread_tab_within` ask the profile first also when the context
  is open already. (6) The edits that take no facts (`undo`, `redo`,
  `reopen_closed`, `jump` and the rest) are not checked, and no lemma
  says of each that it keeps a workspace within its profile. (7)
  `shape_only` is not checked: it makes a workspace of this one's own
  panels. [verification.md, ui-and-keyboard.md]
  *Answered by the user, 2026-12-18:* drop those panels, and restore the
  rest of the layout ([D110](architecture.md#decision-records)).
  Readings (2) to (7) stand as specified.

- **Q271. What does `enter` do in the composer while a completion menu
  is open and no entry is selected?** The design has `enter` "accept the
  completion" while a menu is open and send otherwise, which assumes a
  selected entry. The specification of 2026-12-12
  ([verification.md §32](verification.md#32-the-composers-draft), SL-12
  and SL-13) sends in that case, as with no menu, and treats a selection
  the menu does not hold as none. The other reading is that such a press
  sends nothing: it does nothing, or closes the menu. It matters if the
  menu opens with nothing selected, which the design does not say.
  Confirm, or name the other. [verification.md, ui-and-keyboard.md]
  Since 2026-12-22 the menu always has a selected entry
  ([D410](architecture.md#decision-records)), so the case does not arise
  in kyubi today.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): it does nothing to decide
  any more. The menu always has a selected entry, and the core's rule
  for the other case stays as specified.

- **Q272. What do the timeline's paging keys do (`ctrl-d`, `ctrl-u`,
  `pagedown`, `pageup`)?** The design's whole text is the key table's
  row, "half a page / a page". The specification of 2026-12-12
  ([verification.md §36](verification.md#36-timeline-list), TL-15 to
  TL-17, readings 14 to 19) reads it so: the keys move the selection and
  the list follows, as with `j` and `k`, and do not scroll under a
  selection that stays; a page is as many rows as the selection may rest
  on among the rows on screen, and half a page is half of that, rounded
  down and at least one row; no key wraps; a list whose rows on screen
  are not known moves one row; and from no selection a paging key does
  what `j` or `k` does. Confirm, or say which differ.
  *Built on these readings, 2026-12-22,* in timelines and event panels,
  since the owner asked that day for reversible choices to be made
  without waiting. The question stays open until the owner has used the
  keys. [verification.md, ui-and-keyboard.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the paging keys move the
  selection by a page or half a page, as built.

- **Q273. Which chords does kyubi treat as reserved by the operating
  system?** The design's conflict table names five examples (`alt-f4`
  and `alt-space` on Windows, `cmd-space` and `cmd-tab` on macOS,
  `ctrl-space`) and no list. The specification of 2026-12-12
  ([verification.md §15](verification.md#15-keyboard-tools), KT-20 to
  KT-22) proposes a table for each system, from Microsoft's, Apple's and
  GNOME's own lists of shortcuts, with the rows that are inferred marked
  so: every chord with the Windows key or the Super key; `ctrl-space`
  everywhere; and a short list for each system, matched with its exact
  modifiers. It also reads a reserved keystroke anywhere in a sequence
  as the finding, and one table for every Linux desktop. Confirm the
  table, or say which rows to add or drop. The loader reports no
  reserved chord beyond the five examples until this is answered.
  [verification.md, ui-and-keyboard.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the table proposed in
  verification.md §15 is used for the three systems, and one table
  serves every Linux desktop.

- **Q274. Where do `j` and `k` go from no selection when the screen
  gives no row to select?** The owner's answer to Q158 (D82) sends `j`
  to the oldest row on screen and `k` to the newest. The specification
  of 2026-12-12
  ([verification.md §36](verification.md#36-timeline-list), TL-18,
  readings 20 and 21) adds two cases the answer does not name. While the
  panel does not know the rows on screen (a list not yet laid out) both
  keys select the newest row, the rule until now. When the screen holds
  no row the selection may rest on, `j` goes on downwards to the nearest
  such row and `k` upwards, and turns to the other side only where its
  own has none. Confirm, or name the other (the newest row of the list,
  or nothing). [verification.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the readings stand: the
  newest row while the rows on screen are not known, and otherwise the
  nearest row that can be selected.

- **Q275. May a loaded page ask for one page more than the panel
  needs?** The owner's answer to Q170 (D82) steps the watch after an
  answer that loaded rows. The specification of 2026-12-12
  ([verification.md §36](verification.md#36-timeline-list), TL-19,
  readings 22 and 23) steps after every loaded page that was waited for.
  When that answer arrives before its rows, the step reads the panel as
  it was before the page and, if it is still near the start, asks for
  the next page at once, though the page's own rows might have moved the
  panel away from the start. The cost is at most one page more for each
  loaded page, never two requests at once. The alternative is for the
  panel to tell the core whether the page's rows have arrived, and to
  step only then. Confirm the simpler rule, or ask for the other.
  [verification.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the simpler rule stays.
  One page too many now and then is accepted.

- **Q284. Is the pooled row's confirmation setting read right?** The
  answer to Q138 is specified
  ([verification.md §3](verification.md#3-key-pool-policy), KS-41,
  2026-12-12; proved the same day): `asks_first` answers no for every
  action on a pooled row exactly when the room's `key_pool.confirm` was
  read as `allow`. Readings made with it: (1) a read that failed, and a
  room nothing has been read for, ask as `ask` does. (2) A value that is
  neither `ask` nor `allow` counts as a failed read. (3) The setting is
  read for the action's room in the acting account's context (for a
  reply from a thread panel, the room of the thread's root), by the
  panel when it chooses whether to show the dialog and again by the
  account actor when the command arrives; the actor's read decides. (4)
  `allow` takes the dialog away and nothing else: the send-as check, the
  permits, `writing.composer.confirm_send` and the pooled row's marker
  are as before. [verification.md, accounts-and-crypto.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the readings stand. A
  setting that could not be read asks.

- **Q285. Is the add's permit for a space child's parent read right?**
  The answer to Q146 is specified
  ([verification.md §14](verification.md#14-room-list), RL-21 and RL-22,
  2026-12-12; proved the same day). Readings made with it: (1) an add
  that asks for the canonical parent where the account may not send
  `m.space.parent` in the child room (its level changed after the dialog
  offered the option) is refused whole, and is not sent as
  `m.space.child` alone. (2) The add has a permit type of its own,
  `SpaceAddPermit`, which names both rooms and whether it names the
  second event; `SpaceEditPermit` serves a removal alone and cannot name
  the parent. (3) A child room that gives no level for `m.space.parent`
  asks for the highest level, as RL-18 has it for a space; passing the
  room's `state_default` is the actor's. (4) Only the account that sends
  the edit is asked about the child room. (5) The core does not check
  whether the child room already has a canonical parent.
  [verification.md, features-and-mscs.md]

  *Answered 2026-12-22 ([D381](architecture.md#decision-records)):* the
  five readings hold; chosen under the owner's go-ahead of that day for
  choices that can be reversed, and the owner's to overturn. The shell
  asks for the permit since that day.

- **Q286. Is a poll's back-fill on the return of sync read right?** The
  answer to Q179 is specified
  ([verification.md §26](verification.md#26-poll-tally), PL-26 to PL-28,
  2026-12-12; proved the same day). Readings made with it: (1) "after it
  was offline" is sync running again after it stopped on a network
  error; a return after another error is not one. (2) "The same
  per-account jitter" is a seeded wait between none and 30 seconds,
  drawn for each poll and each return, with no least wait. (3) Every
  poll that is not complete gets the wait, one whose back-fill is
  running included; the wait asks only if the back-fill stands failed
  when it is over. (4) A back-fill a return asked for counts as a
  failure like any other, and a return does not reset the five retries.
  (5) A wait that is over while sync is not running is spent. (6) A room
  of many failed polls sends one request a poll within the 30 seconds;
  the core sets no cap. [verification.md, features-and-mscs.md]

  *Answered 2026-12-22 ([D381](architecture.md#decision-records)):* the
  six readings hold; chosen under the owner's go-ahead of that day for
  choices that can be reversed, and the owner's to overturn. The
  account's actor steps the watches on a return since that day.

- **Q295. Are the readings of "a video always needs a confirmation"
  right?** The owner's answer to Q161 (D80) leaves to the
  verus-specifier whether `kyubi-media` reports a finding for every
  video or AT-6 reads the item's type. The frozen spec of AT-30 and
  AT-31 (2026-12-13), held on its own branch until this is answered,
  takes both: the shell is to report a finding, since a confirmation is
  of a finding, and the permit refuses a video whose inventory lists
  nothing, so that the rule does not rest on the shell. Four
  consequences to confirm. Under
  `privacy.attachments.unstrippable = refuse` no video is sent at all,
  since a video always has something to confirm and `refuse` never asks.
  A video that ffmpeg stripped is asked about as well. A video is an
  item sent as one or of the types MP4, WebM and QuickTime; an M4A file,
  which is an MP4 container sent as audio, is not counted. And a video
  with nothing listed is refused with the reason of a failed re-parse
  (`ParseFailed`, "the file could not be read"), not with a reason of
  its own. Confirm each, or say which to change. [verification.md,
  privacy-and-security.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the four consequences are
  confirmed. A video always asks first, a stripped one too; under
  `refuse` none is sent; an M4A file is audio. A video whose inventory
  lists nothing is refused, with a message that says it could not be
  checked. Proved as AT-30 and AT-31 on 2027-01-01
  ([verification.md §17](verification.md#17-attachment-decisions)).

- **Q296. Are the replacements `saved_name` makes the ones wanted?** The
  owner's answer to Q162 (D80) has the core clean an offered file name
  and leaves the exact replacements to the verus-specifier. The
  specification of 2026-12-13
  ([verification.md §17](verification.md#17-attachment-decisions), AT-26
  to AT-29) makes these choices. A path separator, a colon and a control
  character each become `_`. The embeddings U+202A to U+202C are removed
  with the overrides and the isolates; the marks U+200E, U+200F and
  U+061C stay. The characters `< > " | ? *`, which Windows refuses in a
  name, stay for the save dialog to report. A reserved device name,
  judged before its first full stop as Microsoft's naming page has it,
  with `COM¹` to `COM³` and `LPT¹` to `LPT³` and without `COM0`, gets a
  `_` in front (`_NUL.txt`). A name of more than 240 bytes of UTF-8 is
  cut to 240, between two characters, keeping its last extension when
  that has at most 16 bytes, so that the saved name never exceeds 255
  bytes. And AT-18's "nothing is taken away from the offered name" now
  holds only of a name that needs none of this. Confirm, or name the
  replacement, the characters, the fix for a device name or the bound to
  change. [verification.md, privacy-and-security.md]

  *Since 2026-12-22 ([D300](architecture.md#decision-records)), not
  answered:* the six characters become `_` too, since the save dialog of
  Windows would refuse the name as a whole. Saving is built on the rest
  as it stands.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the replacements stand as
  built ([D300](architecture.md#decision-records)).

- **Q297. Is the JFIF header the only benign part, and are its other
  readings right?** The owner's answer to Q187 (D80) has "a benign
  header, such as the JFIF `APP0` segment" not be a finding and leaves
  the list of benign parts to the verus-specifier. The specification of
  2026-12-12
  ([verification.md §17](verification.md#17-attachment-decisions), AT-24
  and AT-25) names one: a JPEG's JFIF header without a thumbnail, of
  exactly 14 bytes, whatever its version and pixel density. Nothing in a
  PNG, a WebP or a GIF file is benign; a PNG's `pHYs`, which holds the
  same density, stays a finding because the design names it among what
  is dropped. Only the first such header of a file passes, and none
  after the end of the image. A strip and a re-encode still drop the
  header (AT-11 is unchanged). Confirm the list of one, or name the
  parts to add; and say whether the density, which tells 72, 96 and 300
  dots an inch apart and so hints at the program that wrote the file,
  may pass unasked. The answer also has the re-encode run the JPEG keep
  list over the encoder's output; whether a list is run over the
  re-encoder's other output as well (PNG as AT-22 stands, lossless WebP
  since D85) is left to `kyubi-media` and not built into the core.
  [verification.md, privacy-and-security.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the JFIF header without a
  thumbnail is the only benign part, and its pixel density may pass
  unasked, since nearly every program writes one of the same few values.

- **Q298. Which of Element X's two poll-end texts does kyubi send?** The
  owner's answer to Q140 has kyubi send what Element X sends for a
  poll's end. Read on 2026-12-12 (Q140 names the files and commits):
  Element X iOS sends
  `The poll with event id: <the poll start's event ID> has ended`, and
  Element X Android the same text with a full stop at its end. Neither
  names the top answer. Three things are the owner's. Which of the two
  kyubi sends: they differ by the full stop alone, so each choice makes
  kyubi's poll ends read like one client's and unlike the other's.
  Whether the event ID in the text is wanted: it repeats what the end
  event's relation already says, in a field every client shows as
  fallback text. And whether to follow a client when the two disagree,
  or to wait until they agree. The change is to AT-5's table
  ([verification.md §17](verification.md#17-attachment-decisions)) and
  to its contract: `Generated::PollEnd` would carry the poll start's
  event ID as text, and its one caller in `kyubi-matrix`
  (`account/polls.rs`) would pass it. Since that caller is live, a
  choice frozen in the core would become what kyubi sends once it is
  proved; it was not frozen on a guess, and the constant
  `The poll has ended.`, which matches neither client, stays until this
  is answered. [verification.md, privacy-and-security.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): Element X Android's text,
  with the full stop and the event ID. The answer to Q140 has kyubi send
  what Element X sends, and where its two versions differ by one full
  stop, either makes kyubi's poll ends read like a common client's.

- **Q300. Should ffmpeg read a video from a private temporary file, as
  it reads HEIC?** The design has ffmpeg strip MP4 and `QuickTime` video
  with the file on standard input under `-protocol_whitelist pipe`
  ([privacy-and-security.md](privacy-and-security.md#video-audio-documents-and-archives)).
  A test on 2026-12-12 with ffmpeg 9.1 (a gyan.dev full build) found two
  things. (1) An MP4 whose `moov` box comes after its media, as many
  cameras and phones write them, cannot be read from a pipe: a 1.8 MB
  file ffmpeg itself wrote that way failed ("Output file does not
  contain any stream"). The same file of 4 KB was read, because ffmpeg
  buffers its probe; the corpus's `clip.mp4` was read. (2) The MP4 and
  `mov` muxers refuse a pipe as output ("muxer does not support non
  seekable output") unless the output is fragmented
  (`-movflags frag_keyframe+empty_moov`), which `kyubi-media` now adds.
  The fix D52 made for HEIC would serve here too: write the bytes to a
  new file in the owner-only directory, read it under
  `-protocol_whitelist file` and `-format_whitelist mov` with
  `-enable_drefs 0`, and delete it afterwards. Should video take that
  route, and should the output then go to a second private file, which
  would keep it unfragmented, or stay on the pipe? A route without a
  named file was tried on 2026-12-13: ffmpeg 9.1's `fd:` protocol reads
  a descriptor it inherits, and when that descriptor is a regular file
  it seeks. On Windows, with standard input opened on a 1.1 MB MP4 whose
  `moov` box follows its media, `-i fd:` under `-protocol_whitelist fd`
  read all 200 packets and dropped the title, where `-i pipe:0` on the
  same handle, and `-i fd:` on a real pipe, failed as in (1). FFmpeg's
  source agrees (`libavformat/file.c` on the master branch, read
  2026-12-13: `fd_open` marks the input streamed only when `fstat` finds
  neither a regular file nor a block device, and seeks with `lseek`), so
  the same is expected on Linux, which was not run: the default WSL
  distribution used has no ffmpeg. Only descriptor 0 was tried, not
  `-fd N` for another N, and a tiled HEIC was not tried, for want of
  one. The same build also lists a `handle:` protocol (a Windows handle
  given by `-handle`), not tried. Such a descriptor needs a file behind
  it but not a name a second process can open; whether one can be kept
  off the disk (an anonymous `memfd` on Linux, for instance) was not
  tested. Until this is answered the account actor runs no ffmpeg, so a
  video is offered as it is after the review, as before.
  [privacy-and-security.md, architecture.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): no file. The user wants no
  part of a received picture or video on disk unencrypted, and what is
  sent should keep to the same rule. The media library that will come
  with kyubi (Q354) can read from memory and seek there, so a video's
  metadata is removed through it. Until that is built, a video is
  offered as it is after the review, as now. Whether HEIC and AVIF leave
  D52's temporary file the same way is for the record that chooses the
  library. *Since 2026-12-26* they do
  ([D856](architecture.md#decision-records)), and the user's ffmpeg is
  gone.

- **Q305. A transparent pixel of a re-encoded image: is "any alpha below
  the greatest, in the pixels as written" the meaning wanted, and should
  the colour under a pixel of alpha 0 be cleared?** D85 writes JPEG
  "when no pixel is transparent" and lossless WebP otherwise. As
  specified since 2026-12-13
  ([verification.md §17](verification.md#17-attachment-decisions),
  AT-32; the section lists every reading): (1) a partly transparent
  pixel counts, so one pixel of alpha 254 makes the image a WebP.
  Confirm. (2) The pixels judged are the eight-bit samples that are
  written, after the resize: an image whose transparency the scaling or
  the conversion from 16 bits rounds away is a JPEG. Confirm, or say
  that the decoded image decides. (3) A lossless WebP keeps the colour
  of every pixel, also where the alpha is 0 and nothing of it shows, so
  what an image editor left under an erased area is sent with the image
  (PNG did the same; the design's list of what an image carries does not
  name it). Should kyubi set the colour of a pixel of alpha 0 to one
  fixed value before it writes? It would be a new step of the image
  pipeline, between steps 5 and 6. Nothing is cleared until this is
  answered. [verification.md, privacy-and-security.md]

  *Answered 2026-12-22 by [D290](architecture.md#decision-records), for
  the owner to change:* (1) and (2) as specified. (3) Yes: a pixel of
  alpha 0 is written as transparent black.

- **Q306. The JPEG quality when its setting cannot be read: refuse the
  image, or write at 85?** `writing.images.jpeg_quality` (D85) is passed
  to the encoder by the shell and no core function decides it
  ([verification.md §17](verification.md#17-attachment-decisions), the
  readings of AT-32). A `writing.images.max_dimension` that cannot be
  read refuses the image (AT-23, confirmed under Q260 (2)), because an
  image sent at full size shows the sensor's dimensions. A quality has
  no such reason: the default would only change the file's size and its
  quantization tables. But a refusal is what the bound does, and an
  image with original quality asked for needs no bound and still needs a
  quality. If the answer is a refusal, it becomes an argument and a
  refusal of `image_encoding`, a change to the frozen contract. Until
  this is answered the shell writes no JPEG without a quality that was
  read. [verification.md, configuration.md]

  *Answered 2026-12-22 by [D290](architecture.md#decision-records), for
  the owner to change:* the attachment is not prepared, as for any other
  attachment setting that cannot be read. The shell stops before the
  core is asked, so `image_encoding` keeps its contract.

- **Q307. What does a save do with a preview, and with what it leaves
  empty?** [Persistence](ui-and-keyboard.md#persistence) says that
  previews are left out of every save and says no more.
  `Layout::describe` (LT-53 to LT-55, specified 2026-12-13, not proved,
  called by nothing) rests on these readings. (1) A preview is left out
  as `close` closes a panel: a group whose only panel it was is removed
  and its weight goes to its sibling, a dock left empty has no tree and
  is hidden, and the links are repaired; the previews go lowest
  `PanelId` first. The weights could instead be re-normalized over the
  split, as `prune` does for a preset, or the panel could be kept as an
  ordinary tab without its mark. (2) When every panel of the centre was
  a preview the save holds a start panel there, so a first run that has
  only clicked once in the room list restarts on the start panel. (3) A
  start panel that carries a preview mark is saved, without the mark,
  and a thread mark whose timeline was a preview is dropped. (4) A dock
  keeps its visibility, except that a dock the previews emptied is
  hidden and a hidden dock that focus fell into is shown. (5) The focus
  history is always written. (6) A save is refused (`Exhausted`) when
  the panel counter is spent, also when no start panel would be needed;
  the shell then keeps the file it has. (7) The shape-only form is
  `shape_only` and then the description, so a centre group that held
  only the preview of a room keeps its place with a start panel, where a
  save with contexts removes it. Until this is answered the shell does
  not call `describe`. [verification.md, ui-and-keyboard.md]
  *Answered by the user, 2026-12-18:* don't leave previews out. A save
  keeps what is on screen, previews as previews
  ([D110](architecture.md#decision-records)), so readings (1) to (3)
  fall away; (4) to (7) stand where no preview is involved.

- **Q308. When may an undecryptable row's key be fetched from the backup
  again?** Under
  `security.encryption.backup_download = once-and-per-message` the
  design gives the account's own undecryptable rows one fetch each, at
  the moment the row is shown, and never a pooled attempt
  (accounts-and-crypto.md, "Backups and their download"; D46). It does
  not say what follows a fetch that found nothing. As specified on
  2026-12-13 ([verification.md §3](verification.md#3-key-pool-policy),
  KS-42; the section lists twelve readings and the runs walked through
  them), proved on 2026-12-13: (1) a row fetches at its first sight in a
  run and at no later one, whatever its fetch gave, a failure in transit
  included. (2) Fetches are counted by room and session: one at a time,
  and none in the run once the backup returned a key. (3) After a fetch
  that found nothing the session is fetched again at the first sight of
  another of its rows, a later message or an older one paged to, with no
  limit and no wait; no timer ever fetches, so a single row whose fetch
  found nothing stays undecryptable until the next run. Confirm, or
  choose: once a session and run; or a back-off in time as the SDK's own
  task has (two minutes doubling to a day), which needs a clock in the
  core. (4) A restored backup resets nothing, because a newly enabled
  backup key downloads the whole backup (`OneShot`); when that download
  fails, which matrix-sdk only logs, a row seen before the recovery
  stays undecryptable until the next run; a new run starts clean, the
  record being kept in memory only. (5) Only a row with a missing
  session or an unknown message index fetches. (6) Nothing lets the user
  ask again, and the first fetch does not wait for the key to arrive, as
  the SDK's task does: a live message whose key another client writes to
  the backup a moment later loses that race. Should there be a named
  action to fetch a row's key again, or a delay before the first fetch?
  Since 2026-12-22 the shell does what is written here (D391), under the
  setting alone, which is off by default. [verification.md,
  accounts-and-crypto.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the rules stand as built
  ([D391](architecture.md#decision-records)). There is no delay before
  the first fetch.

  *Amended by recommendation, 2026-12-26, open to change*
  ([D773](architecture.md#decision-records)): (3) once the backup has
  answered that it has no key, the session is not asked for again for an
  hour, and then at the next sight of any of its rows; (6) a named
  action asks for a message's key by hand, under either value of the
  setting. The rest stands. KS-42 is specified again for it, with
  readings 13 to 18 of its section; the ones to look at: (13) when the
  one request after the hour fails, the next report of a message tries
  again, and (17) "shown" is what an open timeline reports, so after the
  hour a change of a message's row, such as another member's read
  receipt, can ask too, and so can another account of the profile that
  starts, which has the open timelines report their messages again.

- **Q310. An onion homeserver written with a trailing dot: refuse it,
  strip the dot, or refuse it under `tor-external` alone?** NP-1 and the
  hop rules EG-16 and EG-25 read `http://name.onion.` as an onion host,
  and the shell hands the name to Tor with its dot. Read from source on
  2026-12-13 (TODO.md, "Network decisions not yet made"; nothing built
  or connected): arti-client 0.48.0, behind `tor`, refuses the name
  before any circuit, so it fails closed; C tor 0.4.9.18, behind
  `tor-external`, reads it as an ordinary hostname, so by inference the
  request would go to an exit relay, which learns the onion name and,
  over `http`, sees the login. Choose: (a) NP-1 and the hop rules refuse
  an onion host written with trailing dots; (b) the dots are taken off
  before the name reaches matrix-sdk and the SOCKS request; (c) `tor`
  stays as it is and `tor-external` refuses the name. Each but (c)'s
  shell half changes component 13 and needs a D-record, a specification
  and a proof. [verification.md §13, TODO.md]

  *Answered by the user, 2026-12-23*
  ([D822](architecture.md#decision-records)): (a), refused, whichever
  Tor the account uses.

- **Q311. A harness file with an empty allowlist: close the gap in ST-3
  or in NP-1?** A development build under a data-root override whose
  `harness.json` lists no homeserver gets the fixture store (ST-3),
  while NP-1 accepts real homeservers, so a real account's secrets would
  be written to the fixture files as plain bytes. Proposed on 2026-12-13
  in [verification.md §20](verification.md#20-storage-decisions),
  "Proposed: an empty harness allowlist": Rule A, ST-3 also requires a
  non-empty allowlist (such a root still logs in to real servers, its
  secrets in the OS keyring); Rule B, recommended there, NP-1 admits no
  homeserver when a harness list is empty (no real account in such a
  root; `policy_check` must tell "no harness" from "empty harness"). Or
  change nothing. Either rule needs a D-record, a specification, a proof
  and a ledger entry. [verification.md §20, TODO.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): Rule B: a root whose
  harness file lists no homeserver admits no real account, so that no
  real secret reaches the fixture store.

- **Q312. Inviting another of the user's own accounts: warn, ask, or
  send?** An invite is public: the room's members and both homeservers
  see the inviter and the invitee, so an invite from one local account
  to another links them (D11 keeps accounts unlinked by timing; this
  links them by name). Since 2026-12-13 (M6 task 12B) the invite dialog
  (`invite::Open`, `space i u`) sends an invite to any user ID that
  parses, with no word when the invitee is another account kyubi holds.
  Choose: (a) send without a word, as now; (b) name the invitee as one
  of the user's accounts and send; (c) ask before sending; (d) refuse.
  Any of (b) to (d) needs a core answer over the account's user ID, the
  typed user ID and the user's other accounts, and which accounts count
  is [Q258](#for-the-user)'s question asked for verification. A line
  saying an invite is public, for every invitee, would need no decision.
  [TODO.md, "Encryption in the UI"; accounts-and-crypto.md]

  *Answered by the user, 2026-12-23*
  ([D821](architecture.md#decision-records)): (c), kyubi asks before
  sending.

- **Q313. The wait before a verification request in a new direct room:
  what ends it, and what a cancel does.** D47 has kyubi make the direct
  room, show that it waits for the other user's join and for `m.direct`
  to sync back, offer a cancel, and only then send the request. It does
  not say the rest, which the core is to decide (TODO.md, "The wait
  before a verification request in a new direct room"). Until it is
  specified the actor refuses a request when it shares no direct room
  with the user (2026-12-13, plan task 13B). Choose:
  1. What a cancel does to the new room: (a) leave it, which is a
     request to the homeserver egress row 42 would then name; (b) forget
     it in kyubi and leave it on the servers; (c) keep it, as KV-14's
     walk-through does when the last permit is refused.
  2. Whether the other user's leave, a ban, or a declined invite ends
     the wait, and what the panel then says; or the wait goes on.
  3. Whether the wait has a time limit, and how long (D47 names none).
  4. Whether a direct room that exists but the other user has only been
     invited to, such as one a cancelled wait left, counts as no direct
     room and is waited in; matrix-sdk sends into it at once today, and
     Q124's first finding applies to it alike.
  5. Whether a second request to the same user while a wait runs joins
     that wait, or is refused.
  6. Whether a wait outlives the actor's stop (a pause, a restart),
     which needs it written to disk, or ends with it.

  [TODO.md; accounts-and-crypto.md, Verification; verification.md §25]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (1) a cancel keeps the
  chat and sends nothing. (2) The other person's leave, a ban or a
  declined invitation ends the wait, and the panel says which. (3) There
  is no time limit; the wait says that it waits and can be cancelled.
  (4) A chat they were only invited to is waited in, and nothing is sent
  before they join. (5) A second request to the same person joins the
  wait. (6) The wait ends with the account's actor and is not written to
  disk.

- **Q315. When a Tor connection is lost, for the announcer.** The
  announcer is to say when a Tor account loses its connection, but no
  document says what counts as lost (2026-12-14, plan task 18B, which
  froze the failed-sends rule AN-10 and stopped here). For a `tor`
  account the actor publishes every state in order, so a rule over the
  policy and the states before and after can decide it without a new
  event; a `tor-external` account never enters `WaitingForTor`, so it
  may need a new source. (A running `tor` account hears of its bridge
  from its connect gate since 2026-12-22, D312.) Choose:
  1. For a `tor` account: is it the change into `WaitingForTor` from
     `Syncing` alone, or also from `Offline` or `Error`; only for an
     account that has synced since it started; and once per outage?
  2. Is a `tor-external` account's loss announced at all?
  3. Is a restored or resumed account that starts into `WaitingForTor`
     silent?
  4. Is anything said when the connection returns?

  *Built meanwhile, 2026-12-22, for the owner to change* (AN-11,
  specified and proved): (1) for a `tor` account, the change into
  `WaitingForTor` once it has synced, also through `Offline` or `Error`,
  and once per outage; a pause, a stop, a lock, a sign-out or a new
  start in between makes it silent. (2) No. (3) Yes. (4) No.

  The audit of that spec (2026-12-22) found it says this and nothing
  else, and three consequences to weigh with it:
  - "Has synced" is the state `Syncing`, which the actor enters when the
    sync starts and not when a first answer arrives. A helper that comes
    up and dies again before anything was fetched is heard, each time it
    does so, at most five times in ten minutes (RS-3).
  - A loss while another account's panel is focused is not said when the
    focus comes to the account later, as a message's is not.
  - A helper that keeps running while Tor itself loses its network is no
    loss: the account shows `Offline`, and nothing is said.

  [TODO.md, the announcer item; verification.md §34]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): as built (AN-11), with its
  three consequences.

- **Q316. An unpin of an event pinned twice.** The homeserver's
  `m.room.pinned_events` list can hold an event twice. PN-1 to PN-4
  (frozen 2026-12-14, plan task 18B) remove only the first entry, as
  matrix-sdk 0.20.0's `Room::unpin_event` does, so after "Unpinned" the
  event stays pinned until a second unpin. Should an unpin remove every
  entry of the event instead? Until answered, the shell's unpin call is
  held. *Answered 2026-12-22 ([D380](architecture.md#decision-records)),
  not by the user but under their go-ahead of that day for choices that
  can be reversed, and theirs to overturn:* yes, an unpin removes every
  entry of the event, and the other events' entries keep their order and
  their repeats. PN-3 is specified again so; the shell's unpin call is
  no longer held.

  [TODO.md, Pinned events; verification.md, component 40]

- **Q317. Two corners of the failed-sends announcement.** AN-10 (frozen
  2026-12-14, plan task 18B) hears a send that fails, is resent and
  fails again within one batch of updates once, and hears a row held as
  failed that one batch carries as sending and then failed. Both are the
  specifier's readings of the announcement policy. Keep both, or say
  what the announcer should do instead.
  *Built on both readings, 2026-12-22:* the window calls AN-10 as it is
  frozen, since either corner can be changed after the fact and an
  unheard failure helps nobody. Still open for the owner's word.

  [TODO.md, the failed-sends item; verification.md §34]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): both readings stand, as
  built.

- **Q318. What `writing.composer.send_key` changes.** configuration.md
  lists the room-scoped setting with the values `enter` (default) and
  `ctrl-enter`, but no document says what `ctrl-enter` does, and nothing
  reads the setting (2026-12-14, found by plan task 18D). The composer
  binds `enter` to send (accepting a completion while the menu is open),
  `secondary-enter` to send and `shift-enter` to a new line
  (ui-and-keyboard.md, Composer). Choose, for `ctrl-enter`:
  1. Does `enter` then insert a new line, or do nothing?
  2. Is the sending key `ctrl-enter` on every platform, or
     `secondary-enter` (`cmd-enter` on macOS), as the bindings name it?
  3. Or is the setting dropped until something needs it?

  *Decided by recommendation, 2027-01-02, open to change*
  ([D1193](architecture.md#decision-records)): with `ctrl-enter`,
  `enter` starts a new line, and `secondary-enter` sends as it always
  has, which is `cmd-enter` on macOS.

  [TODO.md, the composer's send key; configuration.md, composer]

- **Q319. A poll response the send queue may have cancelled.** After the
  send queue's update broadcast lags, a noted poll response whose
  transaction the queue no longer holds was either taken by the server
  or cancelled, and nothing tells the two apart before its echo
  (2026-12-14, plan task 19B, which found no rule that rests on no
  reading and specified nothing). What does the note stand for?
  1. Kept until an echo carries it: a vote may start from a cancelled
     response, and a cancelled note never settles.
  2. Dropped: a quick second toggle may lose a response the server took,
     the fault D67 was decided against.
  3. Kept, with votes on that poll refused until it settles: a refusal
     no document describes, and what settles a cancelled response is
     open too.

  Nothing cancels a queued poll response today, so nothing built rests
  on the answer.

  [TODO.md, the polls item; verification.md, polls]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): 1: the note is kept until
  the server's answer settles it. Dropping it could lose a vote the
  server took.

- **Q320. NextUnread's move that waits for the thread list.** Spec batch
  S2 (plan task 19B, 2026-12-14) froze TH-14 to TH-17
  (`thread_rules::wait`) with seven readings the design does not state
  (verification.md §27): a press while a move waits replaces it; a press
  once the first page has ended is answered from what the list holds,
  also after a failed later page; "the first page has ended" is a list
  fact set at the first page end the actor reports; drops are ordered
  left, no list, failed, draft, none unread, and the draft is read only
  once the page has ended; a look that finds no list drops the move
  silently; losing focus drops the move at the first look, and the shell
  looks after every focus change; one decision at a moment the layout
  can change replaces deciding on an event and checking again after the
  frame. The third, sixth and seventh differ from today's shell. Keep
  each, or say what to do instead? The shell's call of `UnreadWait` was
  held until this was answered.

  [TODO.md, NextUnread; verification.md §27]

  *Answered 2026-12-22 ([D381](architecture.md#decision-records)):* the
  seven readings hold; chosen under the owner's go-ahead of that day for
  choices that can be reversed, and the owner's to overturn. The shell
  calls `UnreadWait` since that day.

- **Q321. The event panel's newer rows and its reopening.** Spec batch
  S2 (plan task 19B, 2026-12-14) froze TL-20 to TL-25
  (`timeline_list::event_panel`) with nine readings (verification.md
  §36, readings 24 to 32): newer rows are asked for by the older rows'
  trigger read from the end (readings 8 to 12); no step follows an
  answer until [Q275](#for-the-user) is answered; "at most one request"
  is per direction; an empty list asks for nothing; the same event means
  the same account, room and target by kind and number, so a pinned
  entry and a thread root of one event are two panels; a panel asked for
  and not yet answered is not asked for again, even when its request
  could not be sent; a fresh number some panel already holds opens
  nothing, which alone differs from today's `open_focused`; of two
  panels holding one event the first listed is shown; and a panel asked
  for again keeps its number and watches until its rows arrive whole.
  Keep each, or say what to do instead? Until answered, the shell's
  calls of `NewerWatch` (new behaviour: nothing asks for newer rows
  today) and `open_event` are held; the proof is not.

  [TODO.md, the event panel; verification.md §36]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the nine readings stand,
  so the held calls can be made. With Q275 answered, no further step
  follows an answer than the one specified there.

- **Q322. The navigator's selection when its list reorders.** The
  navigator keeps its selection as a place in the list, so when a
  message in another room reorders the list between selecting a room and
  pressing `enter`, `navigator::Open` opens the room now at that place
  (2026-12-14, found by plan task 20C in the gui tier, run 49392378059;
  the test helper now checks the panel it opened). The members view
  keeps its selection on its member (MB-8). Should the navigator's
  selection follow its room when the list reorders, and what does it
  select when that room leaves the list? Once answered, the rule is a
  `kyubi-core` function for the verus-specifier.

  [TODO.md, the navigator's selection when its list reorders]

  *Answered by the user, 2026-12-23*
  ([D824](architecture.md#decision-records)): yes, and it moves to the
  nearest row when the room leaves the list.

- **Q323. Which module actions a space browser installs.** Spec batch S3
  (plan task 21C, 2026-12-15) froze GT-16 (`gate::browser_installs`) as
  M6 task 12A built it, with two readings the owner has not confirmed:
  the spaces module's own actions are installed on a browser whatever
  their `when` predicate says, where features-and-mscs.md has browsers
  take "only the spaces module's actions meant for them"; and another
  module's action whose handler wants a room is installed on a browser,
  which has an account and no room, by the module's account-level
  resolution. A "no" to the second needs an input marking such actions,
  which nothing has today. Keep each, or say what to do instead?

  [TODO.md, the three choices 12A left in the shell; verification.md §8]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): both stand, as built.

- **Q324. What a source panel shows when its row changes or goes.** S3
  froze RN-13 (`renderer::source_shown`) as 12A built it: once the
  timeline drops the row, the panel shows the source it took when it
  opened; while the account mirror holds the row, the mirror's source
  wins, so a later edit replaces what was taken, and a held row without
  a source shows nothing; after the account is removed the panel shows
  nothing. Keep each, or say what to do instead (for instance, nothing
  once the row is dropped, or the taken source until the panel closes)?

  [TODO.md, the three choices 12A left in the shell; verification.md
  §31]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): all three stand, as built:
  the panel keeps the source it opened with.

- **Q325. How the fallback shows a representation that is not
  `text/plain`.** S3 froze RN-12 (`renderer::formatted_text`) as 12A
  built it: every such representation of an unknown event's `m.text` is
  read as HTML whatever its `mimetype`, and while its parse is not in
  the row shows the placeholder "Formatted text", not the raw text or
  the event's `body`. Keep each, or say what to do instead (only
  `text/html` as HTML; `body` while pending)?

  [TODO.md, the three choices 12A left in the shell; verification.md
  §31]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): both stand. A
  representation is read as HTML, and the placeholder stands until its
  parse arrives.

- **Q326. Which rows take `timeline::ToggleSpoilers`.** S3 froze RN-14
  and RN-15 (`renderer::spoiler_text`, `toggle_taken`) with readings the
  design does not state: a row whose key a module's renderer holds takes
  no toggle, also when the fallback stands in after a failed parse, so
  its formatted representation stays masked; only a timeline panel
  reveals (the design says so of a thread panel alone, so the event
  panel and the pinned list do not either); and a text with no kept
  spoiler takes none, also a message whose spoiler markup the sanitizer
  dropped. Not decided by the spec: whether a reveal is forgotten when
  the row's text changes. Keep each, and say whether a spoiler shown in
  the clear only by a reveal (RN-12, RN-15) belongs on the high-stakes
  list of verification.md?

  [TODO.md, which rows take the spoiler toggle; verification.md §31]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the readings stand, as
  widened by [D382](architecture.md#decision-records). A reveal is
  forgotten when the row's text changes, since the new text was never
  shown on request. The rule is not added to the high-stakes list.

- **Q327. What the startup check of module key contexts reports and
  does.** S3 froze RG-13 to RG-16 (`registry::check_contexts`,
  `contexts_outcome`) with readings the design does not state: one
  module giving a name twice is reported like two modules; a fragment
  may not name a context only another module declares (it is reported
  unknown); a module's group prefix that the core also names is not a
  fault (the core's prefixes are no input); identifiers are compared as
  given; and a debug build refuses to start on any report while a
  release build starts with everything as given and writes a diagnostic.
  Keep each, or say what to do instead (for instance, drop the offending
  fragment or group in a release build)?

  [TODO.md, module key contexts and key groups in the startup check;
  verification.md §29]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the readings stand. A
  release build starts with everything as given and writes a diagnostic.

- **Q328. A marked message copy where marking is refused.**
  `privacy.clipboard.mark_messages` (room scope, default `false`) is to
  keep copied message text out of clipboard histories. Some platforms
  refuse a marked copy: a Wayland compositor without a data-control
  protocol (GNOME's is inferred to be one), or no display (2026-12-15,
  plan task 25B). With the setting on, is the copy then refused, as a
  secret's is, or made unmarked with the status line saying so? And
  which of the three plain copies count as message text: a message's
  source, its permalink, a link in it?

  [TODO.md, `privacy.clipboard.mark_messages`; privacy-and-security.md,
  Clipboard]

- **Q329. The name typed at login in the log.** matrix-sdk 0.20.0 writes
  an `info` record at each login whose `identifier` field holds what the
  user typed. The redactor replaces a whole user ID, but a localpart
  typed alone stays in clear, and D33 has no category for it
  (2026-12-15, plan task 25B). The default `advanced.logs.filter`
  (`warn,kyubi=info`) does not keep the record; a filter raised for
  matrix-sdk does. Proposed: the logging layer drops the field
  `identifier`, as it drops the device ID and key fields (D78). Drop it,
  or keep it? The homeserver's port stays in clear too, beside a
  redacted host: keep that?

  [TODO.md, the name typed at login; privacy-and-security.md, Logs and
  the verified redactor]

  *Answered by the user, 2026-12-23*
  ([D823](architecture.md#decision-records)): the field is dropped. The
  port was not asked about and stays.

- **Q330. A refused copy tried again.** `kyubi_ui::clipboard` tries a
  plain copy once and then says "not copied". On Windows another program
  that holds the clipboard open is expected to let go within
  milliseconds (inferred, not measured). Is a refused copy tried again
  before it is reported, and if so how often and for how long?

  [TODO.md, whether a plain copy the clipboard refused is tried again]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): yes, for half a second in
  all: a few tries some tens of milliseconds apart, and then "not
  copied".

- **Q331. What a `do` answers of an action that also moved something,
  and which status texts are refusals.** Both parts describe what
  `kyubi-ctl do` does today (2026-12-15, plan task 26S). (a) An action
  that makes an edit that succeeds, or moves the focus, and also leaves
  a refusal or a failure in the status line answers `dispatched`
  (AG-11). Keep that, or answer the refusal or failure? (b) A status
  text put as a bare string is a refusal exactly when it starts with
  `Refused`, so "Join failed" answers `dispatched`. Is the first word
  the rule, or does every place that puts a text say what it is, and is
  a text that says an action failed, without that word, an error for a
  `do`?

  [TODO.md, what a `do` answers; verification.md §19]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): every failure is an error
  for a `do`. (a) An action that did something and also failed at
  something answers the failure. (b) Each place that puts a text in the
  status line says whether it is a failure; the first word decides
  nothing.

- **Q332. Settings: cases the design leaves open or answers twice.**
  From the audit of 2026-12-16 ([S](audits/2026-12-16-core-specs/S.md),
  [P](audits/2026-12-16-core-specs/P.md)). (a) When it is not known
  whether a room is encrypted or a direct chat, does an `[encrypted]` or
  `[dm]` block that tightens a setting apply? Today it does not (S-6).
  (b) May `--set` loosen a `tighten-only` setting that no file sets? The
  design says both (S-7). (c) A media preview setting changed in kyubi
  is written to the unstable event while the stable one, if another
  client wrote it, is read first, so the change has no effect. Write
  both? (S-9) (d) Should a room's own leftover event count for an
  invite's avatar, where the Matrix specification says the global one
  alone? (S-10) (e) May a policy file set a setting that is stored on
  the homeserver? (S-12) (f) On a server with thread subscriptions,
  `messages.threads.notify = all` does the same as `subscribed`. Go past
  the push rules, hide the value there, or say so? (P-9) (g) Does
  "limited by" name a layer whose looser value was not used, or only one
  that changed the result? (S-5)

  [TODO.md, specifications that say the wrong thing]

  *Widened 2026-12-19* by Fable's second look
  ([HS-2-3-6](audits/2026-12-19-fable-second-look/HS-2-3-6.md), HS2-4
  and HS2-3): (e) covers more than the policy file: a session layer or a
  `--set` may set a setting stored on the homeserver too, since only the
  file scopes refuse it; no such setting has a session flag today. (h)
  An `m.space.parent` event counts when its sender's level in the parent
  space's power levels is enough to send `m.space.child`, whether or not
  the sender is still a member of that space, while the Matrix
  specification notes that a sender who left "can mean" the event is no
  longer valid. Such a hop is unpinned, so the space's layer can only
  tighten. Should the sender's membership be a fact of the hop?

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): an unclear case takes the
  stricter value. (a) A condition that is not known applies the blocks
  that tighten a setting, and none that loosen one. (b) `--set` may not
  loosen a `tighten-only` setting. (c) A change is written to the stable
  event, and to the unstable one as well where it exists. (d) The global
  event alone decides for an invitation. (e) Neither a policy file, a
  session layer nor `--set` may set what is stored on the homeserver;
  the file gets a diagnostic. (f) `messages.threads.notify` says beside
  the value that the server decides here. (g) is answered under Q368.
  (h) The sender must still be a member of the parent space.

- **Q333. Layout and navigator: cases the design does not settle.** From
  the audit of 2026-12-16 ([L1](audits/2026-12-16-core-specs/L1.md),
  [L2](audits/2026-12-16-core-specs/L2.md),
  [RL](audits/2026-12-16-core-specs/RL.md)). (a) Does `ctrl-w shift-c`
  expand a collapsed group, as its row reads? Today it only collapses
  (L1-18). (b) Which group does the quick switcher open a room in while
  a centre group is focused or zoomed? The core has no kind of open that
  does what the design says (L1-19). Built 2026-12-22 as the navigator's
  opens land, which needs no new kind
  ([D370](architecture.md#decision-records), proposed). (c) Going back
  from a panel outside the jump list skips the newest entry. Go to it
  instead? (L1-20) (d) Does `swap` leave the collapsed flag with the
  place or take it along with the group? Today it stays with the place
  (L1-21). (e) Once a timeline has a thread place, its member list,
  source and event views open there too. Is that wanted? (L1-22) (f) Is
  a saved layout refused when its focus history does not begin with the
  focused group, or mended? Today refused (L2-9). (g) Docks start at
  their minimum size, not the default in the table of sizes. Which is
  right? (L2-11) (h) Which tab shows a space the account is invited to?
  Today none (RL-4). (i) A room inside a subspace is on no tab until the
  tree is built. May it be? (RL-7) (j) May a space be added to itself?
  (RL-10; no since 2026-12-22, by the picker, under the go-ahead D381
  names) (k) Is "the centre's first group" of a saved layout the first
  in its node table, as today, or the first in reading order? (L2-12)

  *Proposed 2026-12-22* for (c), in D205 and specified (LT-35): yes,
  unless that entry is still in front in some tab group, and a closed
  room then takes the preview's place. To confirm with it: an entry in
  front in another split, a collapsed group, behind a zoom or in a
  hidden dock counts as in front, so back passes it over; a preview in a
  centre group that has never had focus is not replaced; and with two
  navigators a room may come back as the other one's preview.

  [TODO.md, the layout in the shell]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (a) the key toggles: it
  also expands a collapsed group. (b) As built. (c) As proposed in D205,
  with its three readings. (d) The flag stays with the place. (e) Yes,
  the views opened from a timeline share its thread place. (f) Mended,
  as Q373 has it for a session, and each repair is named. (g) A dock
  starts at the default in the table of sizes. (h) An invited space is a
  row of the strip's first tab, marked "Invited", as an invited room is.
  (i) Yes, until the room's own place is known. (j) No. (k) The first in
  reading order.

- **Q334. Logs and Matrix IDs.** From the audit of 2026-12-16
  ([R](audits/2026-12-16-core-specs/R.md)). (a) A known server name
  stays in a log line when a full stop follows it, when it is a
  subdomain, or inside escaped text, as D33's rule on the neighbouring
  bytes says. Widen the rule? (R-5) (b) A `matrix.to` link with one bad
  part, such as an empty `via`, is offered to the browser, whose page
  then sees the room. Drop the bad part, or refuse the link? (R-6) (c)
  One ID can get several tags in one log, since the span takes the
  punctuation after it. Accept that, or cut the span? (R-7) (d) Should a
  media ID in a request path be redacted, as it is in an `mxc://` URI?
  (R-8) (e) Is a user ID with a capital letter "non-compliant" for the
  warning? The Matrix specification calls it historical. (R-9)

  [TODO.md, specifications that say the wrong thing]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the log hides more where
  it is unclear. (a) The rule is widened: a known server name is hidden
  before a full stop, as part of a longer name and inside escaped text.
  (b) The bad part of a link is dropped and the rest opens in kyubi, so
  that a `matrix.to` link is not handed to the browser for one bad part.
  (c) Several tags for one ID are accepted. (d) Yes, a media ID in a
  request path is hidden. (e) No: an ID the Matrix specification calls
  historical gives no warning.

- **Q335. Attachments and saved files.** From the audit of 2026-12-16
  ([AT](audits/2026-12-16-core-specs/AT.md)). (a) `saved_name` keeps the
  sender's extension for a type it does not know, so a file offered as
  `photo.jpg.scr` keeps that name. Add `.bin`? (AT-5) (b) It adds a
  second extension to ordinary names: `photo.jpeg.jpg`,
  `report.docx.zip`, `notes.md.txt`. Accept further spellings for a
  type? (AT-9) (c) "Keep original name" keeps `.png` on a file that was
  re-encoded as JPEG. Replace the extension? (AT-7) (d) An animated AVIF
  or HEIC would be sent as one still frame without a word. Ask instead?
  (AT-8) (e) A kept "Adobe" segment or GIF loop extension may hold any
  bytes. Limit its length? (AT-10) (f) Is an image that could not be
  converted sent as an image or as a plain file? (AT-11)

  [TODO.md, attachment review, what the audit found]

  *Widened 2026-12-19* by Fable's second look
  ([HS-17](audits/2026-12-19-fable-second-look/HS-17.md), HS17-2): (a)
  reaches files that act without being opened. A file whose bytes are
  not clean UTF-8 (one stray byte in a comment) sniffs as no type, so an
  offered `.bashrc`, `.profile` or `.zshenv` is saved under that name,
  and run at the next login or shell if saved into the home directory.
  `desktop.ini` is kept the same way, and Explorer reads it when it
  shows the folder, so an icon path naming another machine discloses
  what `.url` and `.library-ms` are listed for (inventory row 27; only
  in a folder with the read-only or system attribute, not tested).
  Appending `.bin` to every name of a type without an entry covers both;
  adding extensions to the list does not. The rule may need to be over
  the type rather than over a list of endings.

  *(d) has an answer for now (2026-12-26,
  [D856](architecture.md#decision-records)), chosen without the owner:*
  it asks.

  *(a) and (b) have an answer for now (2026-12-22,
  [D300](architecture.md#decision-records)), chosen without the owner:*
  a name keeps an extension its sniffed type is known by, a type kyubi
  does not know keeps one from a list of data that opening does not run,
  a name that begins with a full stop never stays, and any other gets
  one more extension. What is left to confirm is in the readings at
  AT-36
  ([verification.md §17](verification.md#17-attachment-decisions)):
  which extensions are listed; that an unknown type keeps `.mp4` or
  `.docx`, so that a playlist with one bad byte passes for a film, which
  a stricter rule would stop at the price of `.bin` on every real file
  the sniffer does not know; and that a settings file whose name does
  not begin with a full stop (`config.toml`) stays. (c) to (f) are open.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (a) and (b) stand as built
  in [D300](architecture.md#decision-records). (c) The extension is
  replaced by that of the type the file was converted to. (d) Ask before
  an animation becomes a still. (e) The length of both kept parts is
  limited, and a longer one is dropped. (f) As a plain file.

- **Q336. Accounts, removal and verification.** From the audit of
  2026-12-16 ([V](audits/2026-12-16-core-specs/V.md),
  [D](audits/2026-12-16-core-specs/D.md),
  [M](audits/2026-12-16-core-specs/M.md)). (a) Must the other account
  have verified its own identity before kyubi cross-signs it? Without
  that, a server that serves both a false key is believed (V-5). (b) May
  a verification request invite a user back into a direct room they have
  left, which shares history first? (V-8) (c) What does an account show
  that the server's administrator has locked? Today an error (V-10). (d)
  Should "the emoji differ" tell the other side so, with the code the
  Matrix specification has for it? (V-11) (e) May the user start
  verifying their own other device from a members view? (V-12) (f) Are
  start delays in milliseconds, so that two accounts rarely start at the
  same instant? Among five accounts some pair now does in about 29% of
  launches with the default (M-7). (g) Should kyubi stop with an error
  when the keyring fails to open once on an installation that has its
  keys there, rather than fall back to a passphrase and an empty account
  list? (D-6) (h) Does removing an account wait for its last room keys
  to reach the backup, and does a dehydrated device count as another
  device? (D-8) (i) Does it delete the account's log file? (D-10)

  [verification.md §3, §18, §20 and §25]

  *Widened 2026-12-19* by Fable's second look
  ([HS-20](audits/2026-12-19-fable-second-look/HS-20.md), HS20-1 and
  HS20-5): (g)'s mechanism is live with the fixture store. A development
  build given a root that holds real accounts, with a harness file put
  there by hand, chooses the fixture store, finds no state key in it,
  sets the real registry aside and opens the endpoint over an empty
  account list (bug B65; `TODO.md`, "A harness file in a root with real
  accounts sets their registry aside"). (h) reaches more than a
  dehydrated device: matrix-sdk 0.20.0's `is_last_device` counts every
  device in the user's list, verified or not, used or long abandoned, so
  another device that never received this device's keys stops the
  warning while history is lost as on a last device. Should the fact be
  "another verified device that is not dehydrated exists", which the
  shell can read from the same list? That changes the shell's read and
  the field's meaning, not the core's rule.

  *(g), a working choice of 2026-12-22
  ([D392](architecture.md#decision-records)):* yes, kyubi stops, says so
  and changes nothing. The owner may still choose otherwise.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (a) yes, the other account
  must have verified its own identity. (b) Ask before a verification
  invites somebody back. (c) It says that the server's administrator has
  locked the account. (d) Yes, with the specification's code,
  `m.mismatched_sas`. (e) No; the account's own devices are verified
  from its settings, and the members view leads there. (f) Yes, as in
  Q120. (g) As built ([D392](architecture.md#decision-records)). (h)
  Yes, the removal waits for the last keys and can be told not to, and
  only another verified device that is not dehydrated counts. (i) Yes,
  the account's log file goes with it.

- **Q337. Network decisions with nothing to say yet.** From the audit of
  2026-12-16 ([N](audits/2026-12-16-core-specs/N.md)). Nothing calls
  these today. (a) Does a `tor` account that Tails or Whonix refuses
  start the helper? The core says yes (N-7). (b) What should a link's
  host decide? The design names it as an input, and the core does not
  read it (N-8). (c) Does the core say that a proxy or Tor endpoint off
  this machine is reached unencrypted, so that the warning can be shown?
  (N-9) (d) When an account's network policy changes, are its isolated
  slots for other hosts dropped? (N-10)

  [TODO.md, the `kyubi-tor` helper and its supervisor]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (a) no, an account the
  policy refuses starts no helper. (b) A link to an onion host, and a
  `matrix.to` link that kyubi cannot read, can only be copied: the
  system's browser would tell its resolver, or matrix.to, what the link
  names. (c) Yes, so that the warning can be shown. (d) Yes, the slots
  are dropped.

- **Q338. What a notification or an announcement says.** From the audit
  of 2026-12-16 ([M](audits/2026-12-16-core-specs/M.md),
  [P](audits/2026-12-16-core-specs/P.md)). (a) At `full`, an event with
  no message text, such as a sticker, notifies as "Ana: " and nothing
  more. Say "New message"? (M-5) (b) Is a message announced when its key
  arrives late, and are the messages that a lost connection held back?
  (P-10) (c) What does a focused thread panel announce: its own replies,
  the room's messages, or both? Today only the room's (P-11). (d) A
  mention in a thread shows nowhere in the room list or the window
  title, since the list's thread counts are not planned for the first
  release. Is that wanted for mentions too? (P-3)

  [TODO.md, review what the M6 F7 run wrote]

  *Widened 2026-12-19* by Fable's second look
  ([HS-10](audits/2026-12-19-fable-second-look/HS-10.md), HS10-8): (a)
  is worse in a merge, where the latest account's text replaces the text
  already shown. When A decrypted the event and showed `Ana: hi` and B
  could not, B's `body = ""` at `full` turns the merged notification
  into `Ana: `. An answer should cover the merge, whose text is "the
  event's own account's" on the assumption that every account holds the
  same text (the reading beside Q265 (3)).

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (a) yes, "New message",
  and a merge keeps the text it already shows where the new event has
  none. (b) No to both: neither is announced, and both still count as
  unread. (c) A focused thread panel announces its own replies. (d) A
  mention in a thread counts in the room list and the window title.

- **Q339. Composer and timeline.** From the audit of 2026-12-16
  ([C](audits/2026-12-16-core-specs/C.md),
  [RT](audits/2026-12-16-core-specs/RT.md),
  [G](audits/2026-12-16-core-specs/G.md),
  [P](audits/2026-12-16-core-specs/P.md)). (a) Does an undo, or a paste,
  bring a mention back? The draft model cannot say so (C-6). As built on
  2026-12-22 ([D410](architecture.md#decision-records)) the text field's
  undo does, and a paste is plain text. (b) While a message is edited,
  is text that begins with `/` a command? (C-7) No, since
  [D250](architecture.md#decision-records). (c) Who moves a mention when
  `//` loses its first slash on sending? (C-9) The shell's `slash.rs`,
  since 2026-12-22. (d) Does an event panel left open at the end of the
  timeline show messages sent later? (C-10) (e) Is a message's own
  colour held to the contrast rule against kyubi's fills for a selected
  row, code and a revealed spoiler too? (RT-3) (f) Does a list keep a
  negative `start`? (RT-7) (g) Does the core hide an edit of a module's
  event before the module is asked to draw it? Today the selection can
  rest on such a row unseen (G-5). (h) Does an invalid latest vote
  cancel a user's earlier one, as MSC3381 says? Today the earlier one
  counts (P-13).

  [TODO.md, specifications that say the wrong thing]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (a) as built. (b) and (c)
  are answered above. (d) Yes, a panel at the end of the timeline goes
  on showing what arrives. (e) Yes, on every fill the text is drawn on.
  (f) Yes. (g) Yes, the core hides it, so that the selection never rests
  on a row nobody sees. (h) Yes, as MSC3381 says.

- **Q340. Modules, automation and the device name.** From the audit of
  2026-12-16 ([G](audits/2026-12-16-core-specs/G.md),
  [KT](audits/2026-12-16-core-specs/KT.md),
  [K](audits/2026-12-16-core-specs/K.md)). (a) Is a module that names a
  server capability off when the capabilities could not be read? Today
  it is on (G-6). (b) Is a message-like type a module only reads drawn
  as unsupported, or hidden? (G-7) (c) Does a fetch by the operating
  system, or one from another homeserver, force a module's flag off by
  default? (G-9) (d) Does `kyubi-ctl` say that a dialog waits while the
  command palette is open? (KT-7) (e) Do `wait text` and `wait gone`
  match part of a text, as `find` does? Today `gone` can hold while the
  text is on screen (KT-8). (f) Is the computer's name checked without
  its domain too, so that a device name of `laptop` is flagged on
  `laptop.local`? (K-5)

  [TODO.md, smaller findings of the one-time audit]

  *Widened 2026-12-19* by Fable's second look
  ([HS-5](audits/2026-12-19-fable-second-look/HS-5.md), HS5-6): (f) has
  the same hole for the server name. Its entry is the server name with
  its port, so for `@sam:hs.example:8448` a name holding `hs.example` is
  not flagged, and likewise a bracketed IPv6 literal. Check the server
  name without its port too?

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (a) yes, a capability that
  could not be read counts as missing. (b) It is drawn as unsupported,
  so that nothing is hidden without a word. (c) Yes, both force the flag
  off by default. (d) Yes. (e) Yes, both match part of a text, as `find`
  does. (f) Yes to both: the computer's name is also checked without its
  domain, and the server name without its port.

- **Q341. Shared subspaces and "show this room" in the navigator.** In
  one tab a room shows under every unfolded space that holds it, as D38
  says. Four readings are left (2026-12-16), which the navigator follows
  until they are answered:
  - (a) Should a **subspace** held by two spaces also show under both?
    As specified it has one place, the first, since repeating it with
    its contents can grow exponentially on a hostile space graph.
    Showing it under both would need a limit on the rows. Which place
    that is follows the spaces' children lists, which each space's own
    moderators write: a space the account has joined can list another's
    subspace, and take its place where it is drawn first.
  - (b) When a room is in several tabs and the browsed one does not hold
    it, which tab shows it: the first in the strip, as specified, or the
    space whose settings the room inherits, as the navigator's plan
    proposes?
  - (c) Showing a room unfolds every space that holds it, even when the
    room is already visible. Is that right, or should folds change only
    when the room has no row?
  - (d) When the room then has several rows, showing it selects the
    first of them. Is that the one, or the one nearest the row selected
    before?

  [verification.md, component 41; D38; plans/navigator-and-splits.md;
  TODO.md, The navigator's room tree]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (a) a subspace keeps one
  place, the first. (b) The first tab in the strip. (c) As specified:
  every space that holds the room unfolds. (d) The first row.

- **Q342. Limits on an inviter's bundle of room keys.** On joining, the
  SDK downloads the bundle the inviter shared (MSC4268) from whichever
  media server it names. Kyubi gives up after 60 s (2026-12-17), since
  the account takes no other command meanwhile. Should it also refuse a
  bundle over some size, which is otherwise held in memory twice, and
  should `privacy.media.autoload_other_servers = false` hold back one on
  another server? Refusing costs the room's history before the join.
  Until answered, neither is done. [privacy-and-security.md, row 36;
  accounts-and-crypto.md, Route 1]

- **Q343. The focused preview when the layout is saved.** Previews are
  never saved. Since D99 (2026-12-17) a preview that has focus stays
  one, so a room being read in a preview is gone after a restart, and
  another tab has focus. Should a save keep the focused preview as an
  ordinary tab? Also to confirm: going back or forward to a preview
  leaves it a preview; going back to a room whose preview was replaced
  opens it as a tab that stays; undoing a layout change can make a tab
  kept since then a preview again; and reopening a closed panel that a
  preview shows keeps it. Until answered, no preview is saved.
  [ui-and-keyboard.md, Preview panels; verification.md, LT-20, LT-53]
  *Answered by the user, 2026-12-18:* keep every preview, as a preview:
  "restoring layout implies restoring what's on screen; magically
  turning them into ordinary tabs, or just discarding them, does not"
  ([D110](architecture.md#decision-records)). The other readings stand.

- **Q344. What the digit chords of D104 count, and where they hold.**
  D104 (2026-12-18) gives the `kyubi` preset `secondary-1..9` for space
  tabs, `alt-1..9` for rooms, `secondary-alt-1..9` for tabs and
  `secondary-shift-1..9` for tab groups. To settle before they are
  bound:
  - *Which list is counted.* Does the n-th space count the navigator's
    own tabs (home, direct messages) or joined spaces only? Is the n-th
    room the n-th row of the room tree as drawn (folded subspaces
    skipped, subspaces themselves counted or not), or the n-th room of
    the space's own children? Which navigator is meant when the focused
    panel is not one: the sidebar, browsing the focused panel's account?
  - *Does a room chord open or select?* Opening it as the navigator's
    preview (D99) would match a click.
  - *Text.* On Windows `ctrl-alt` is AltGr, which on many non-US layouts
    types `@`, `{`, `[`, `]`, `}`, `$` or `€` with a digit. Bound in the
    composer, `secondary-alt-1..9` would stop those characters being
    typed. Bound only outside text, it does not work while writing,
    where `secondary-w` does (D101). On macOS Option with a digit types
    a character too (Q45), which touches `alt-1..9`. GPUI may also
    report `secondary-shift-1` as the shifted character (`!` on a US
    layout, something else on others), as it does for
    `secondary-shift-\`. Until answered, none of the four is bound.

  *Answered in part by the user, 2026-12-18:* tabs take `alt-shift-1..9`
  instead of `secondary-alt-1..9` (D105). Still open: what is counted,
  and whether `alt-shift` with a digit and `secondary-shift` with a
  digit reach GPUI as written on non-US layouts and on macOS. Until
  answered, the build counts the space tabs as drawn, and the room
  tree's room rows as drawn (subspace rows and what folds hide skipped),
  in the navigator browsing the focused panel's account; a room chord
  opens the room as the navigator's preview (D99); and every chord holds
  in text too. [architecture.md, D104; ui-and-keyboard.md, The kyubi
  preset]

  *Read in the pinned GPUI source (`gpui-pre` 0.3.14), 2026-12-18, not
  tried on a keyboard:* on Linux and macOS a chord of `shift` and a
  digit reaches GPUI as the character the layout types for the shifted
  digit, with `shift` dropped (`ctrl-!` for `ctrl-shift-1` on a US
  layout), and a binding is matched as written, so `secondary-shift-1`
  never matches there. On Windows GPUI maps each binding's key through
  the keyboard layout when it loads, so a binding written
  `secondary-shift-1` matches whatever the layout's shifted `1` is; on a
  layout whose unshifted digit row types other characters (French
  AZERTY; inferred from the Windows calls GPUI makes, not read in
  Windows' documentation) `secondary-1` and `secondary-shift-1` then
  both need `shift` and name one keystroke. The build binds each shifted
  chord twice, as written and with the US layout's shifted character,
  which covers Windows on any layout and Linux and macOS on a US layout.
  Still open: Linux and macOS on other layouts, and AZERTY on Windows
  (gpui.md, Shifted digits). The room chord, from a panel of an account
  the navigator does not browse, browses that account's tab of rooms
  outside any space first, which is one more reading: D104's sentence
  read alone ("the n-th room of the space the navigator shows") would
  count the shown space instead. While the browsed tab's rooms are not
  here, as just after such a switch or a space chord, the room chord is
  refused and does not wait for them, so that nothing opens or takes
  focus after the user has moved on (the audit of NV-6 and NV-7,
  2026-12-18); with no navigator open it is refused too.

  *Answered by the user, 2026-12-18:* the chords act on what is on
  screen. `secondary` and a digit chooses among the spaces the
  navigator's strip shows, and `alt` and a digit among the rooms the
  navigator lists, as D104 says; the focused panel's account does not
  change either, so the room chord no longer browses another account
  first (changed 2026-12-19). Still open: the shifted chords on Linux
  and macOS with non-US layouts, and AZERTY on Windows.

  *Changed by the user, 2026-12-23:* `alt` and a digit chooses a tab,
  and rooms take `alt-shift` and a digit, on macOS `ctrl-alt`
  ([D860](architecture.md#decision-records)). What is still open now
  touches the rooms' chords on Linux and Windows, and no longer the
  tabs' nor macOS.

- **Q345. A subspace's chevron in the room tree.** The chevron (12 px
  and a 7 px gap) stands before a subspace's avatar, while each level of
  depth indents by 14 px, so a subspace's avatar sits 19 px right of a
  room's at the same depth and its children's avatars 5 px left of its
  own (`crates/kyubi-ui/src/workspace/navigator_view.rs`, read
  2026-12-18). The owner named two fixes on 2026-12-18: indent by more,
  or drop the chevron. A third is the usual tree: a chevron column on
  every row, empty for rooms, so every avatar of one depth lines up and
  each level indents by one step. Which one? Dropping the chevron leaves
  the fold shown only by `h`/`l` and the children's presence.
  *Answered by the user, 2026-12-18:* the chevron column on every row
  (D105). [design/README.md, Room avatars in the room list]

- **Q346. What the window calls a tab group, a panel and a view.** The
  glossary has *panel*, *tab group*, *view* and *region*; the owner says
  *tab*, *pane* and *view*, and asked on 2026-12-18 whether Vim's
  *buffer* fits a room shown in several places. What kyubi does
  (2026-12-18, read in the source): an account actor keeps one
  matrix-sdk-ui `Timeline` per room, however many panels show it; the
  window keeps one copy of its rows per (account, room); each panel has
  its own scroll position, selection, reply target and shown spoilers;
  one draft is shared per context (Q108); and when no panel claims the
  room the actor closes the timeline (`Command::CloseTimeline`), so
  nothing stays open that no panel shows. That is a buffer in Vim's
  sense without hidden buffers. Should the user-visible words (labels,
  palette entries, action names, documentation) say *pane* for a tab
  group, and should *buffer* name the shared state per (account, room)?
  The glossary would change first (AGENTS.md). [architecture.md,
  Glossary] *Researched 2026-12-18:* the survey of editors and tiling
  tools and a recommendation are in
  [plans/terminology.md](plans/terminology.md).

  *Answered by the user, 2026-12-23:* "tab group", not "pane".

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the rest of the plan's
  table. What the user acts on in a tab group is a "tab"; "panel" stays
  a word of the design documents. The shared state of a room gets no
  name on screen, so "buffer" is not used.

- **Q347. A profile switcher in the window.** The owner asked on
  2026-12-18 for a switcher in the title bar, between the app's name and
  the palette, showing the window's profile on a background colour drawn
  from its name (the way sender names get theirs), with unique profile
  names, and each profile's layout saved (perhaps with a switch to turn
  that off). Under D37 and D79 a window belongs to one profile and its
  workspace holds it. To settle:
  - Does switching replace the window's workspace with the other
    profile's saved layout, or open the other profile's window?
  - Does a profile that no window shows keep its accounts running
    (syncing, notifying), stop them, or follow a per-profile setting?
    Running ones keep D11's timing concerns; stopped ones miss
    notifications. *The owner's proposal, 2026-12-21:* profiles become
    the boundary between accounts that must not be linked. A profile's
    accounts connect only once it is activated, launch activates the
    most recently activated profile only, an activated profile keeps
    running in the background until the user unloads it, and random
    delays within a profile become an option. Drafted as D134 in
    [plans/profile-switcher.md](plans/profile-switcher.md), accepted by
    the owner on 2026-12-22 ([D134](architecture.md#decision-records));
    Q412 to Q416 follow from it.
  - Is the colour a background on the switcher only, or also on the
    window's edge, so that two windows of two profiles are told apart?
    [architecture.md, D37 and D79; configuration.md, profiles]
    *Researched 2026-12-18:* prior art, options and a recommendation are
    in [plans/profile-switcher.md](plans/profile-switcher.md).
    *Proposed 2026-12-22:* a switch replaces what the window shows
    ([D240](architecture.md#decision-records)); a second window on
    another profile and the window's edge in the profile's colour come
    later.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): what was left is settled
  by the switcher as built ([D240](architecture.md#decision-records)): a
  switch replaces what the window shows, an active profile keeps
  running, and the colour is on the switcher alone until windows on
  different profiles need telling apart.

- **Q348. What a split opens.** A split today puts a second view of the
  focused panel's room in the new group
  (`kyubi_core::layout::edit::split`), and a start panel cannot be
  split. The owner wrote on 2026-12-18 that a split should "probably"
  open the new-tab panel of D104 instead, as
  [plans/navigator-and-splits.md](plans/navigator-and-splits.md)'s
  `workspace::NewSplitRight` proposes. Should both keys open the new-tab
  panel, should one key do each, or should a split keep copying the
  room? [architecture.md, D104] *Answered by the user, 2026-12-18:* both
  split keys open the new-tab panel (D105).

- **Q349. Blurring and spoilers on media.** The media plan proposes a
  room-scope setting `media.spoilers`, ordered `blur` ⊑ `sender` ⊑
  `show`: `blur` blurs unmarked media and hides marked media until
  revealed; `sender` (proposed default) hides only what the sender
  marked; `show` shows everything, with the sender's reason as a
  caption. An untrusted layer may only move it toward `blur`. To settle:
  the values and the default; whether `blur` fetches the preview and
  blurs it locally (the plan's proposal) or fetches nothing until
  revealed; and whether a reveal is remembered across restarts (MSC4278,
  released in v1.20, says clients MUST remember a per-item choice,
  without saying for how long). [plans/media.md, Blur and spoilers]

- **Q350. Which spoiler marks kyubi reads and sends.** No media-spoiler
  field is in a released spec (2026-12-18). MSC4193 is open with no FCP;
  Cinny sends and honours its flat unstable keys
  `page.codeberg.everypizza.msc4193.spoiler` and `….spoiler.reason`,
  while its proposed stable form is an `m.spoiler` object. MSC3725
  (content warnings, `town.robin.msc3725.content_warning`, types
  spoiler, nsfw, graphic, medical) is open and rests on extensible
  events. Which marks hide media in kyubi? And does kyubi offer "Mark as
  spoiler" when sending, which puts an unstable identifier on the wire
  (D23 keeps those off by default; here the user asks per message), and
  with which key? [plans/media.md, Blur and spoilers]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): for reading only: kyubi
  hides media marked by MSC4193's flat unstable keys, by its proposed
  `m.spoiler` object or by MSC3725's content warning.
  *Still open for the user:* whether kyubi also offers to mark what is
  sent, since that puts an unstable identifier on the wire, which
  [D23](architecture.md#decision-records) rules out by default.

- **Q351. Which uploads form one gallery.** The plan lays out runs of
  consecutive uploads as one gallery with a verified layout that uses
  the panel's width and height. Which runs group: one sender, no other
  row between, each within how long of the one before, and does a
  caption end a run? Should kyubi also render MSC4274 galleries now
  (open MSC; ruma's `unstable-msc4274`, a dependency feature change),
  and send them later? [plans/media.md, Galleries and runs]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): one sender, no other row
  between, and each upload within five minutes of the one before. A
  caption ends the run. MSC4274 galleries wait until the proposal is
  accepted.

- **Q352. Where a room's media is browsed.** As its own view
  (`MediaBrowser`, placeable anywhere), in the timeline's sidebar in
  place of the member list, or both (the plan's proposal: one view the
  sidebar can hold, on a new key such as `g m`)? And in an encrypted
  room, where only a client-side filtered timeline finds media, how far
  back does the browser page by itself before it waits for the user?
  [plans/media.md, A per-room media browser]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): both, as the plan
  proposes: one view that opens anywhere and that the sidebar can hold.
  In an encrypted room it pages back by itself through at most 1,000
  events, then offers to look further.

- **Q353. Saving media.** A save dialog every time, or a default folder
  (a setting)? Should saved files carry the operating system's "from the
  internet" mark (Windows' `Zone.Identifier`, macOS' quarantine
  attribute)? How much of the sender's file name is kept, after the core
  removes path separators, control and bidirectional characters and
  device names? [plans/media.md, Downloads]

  *Built 2026-12-22 on these choices, not answered
  ([D300](architecture.md#decision-records)):* a dialog every time, in
  the folder last saved to, the downloads folder at first; the mark on
  Windows and macOS, without an address; the sender's name whole but for
  what the core replaces, with an extension the content allows.

- **Q354. Playing video.** Servers do not make posters of encrypted
  videos, and Synapse thumbnails no video at all (search snippet), so a
  poster is the sender's thumbnail or nothing. Should kyubi show the
  poster and open the video in an external player after a confirmation
  (the plan's first step), play it in-app through the user's own ffmpeg
  as D51 and D52 do for HEIC and AVIF, or play it through a media
  library such as GStreamer or libmpv? [plans/media.md, Video previews]

  *Answered by the user, 2026-12-23:* in kyubi itself, on every
  platform, through a media library that comes with kyubi, libmpv for
  example, so that nothing has to be installed beside it. It should also
  play rare codecs and damaged files. The video is streamed in memory,
  and no part of it is written to disk unencrypted. Seeking to any place
  without the whole download is wanted if it can be had. On 2026-12-25
  the user chose FFmpeg's libraries over libmpv
  ([D851](architecture.md#decision-records);
  [plan](plans/video-playback.md)).

- **Q355. Preview limits.** The largest encrypted file kyubi downloads
  whole to make a preview without a click (when the sender gave no
  thumbnail); the decode limits (`image::Limits`); the per-window budget
  for decoded images; and whether animated images play on hover or
  selection only, or always. [plans/media.md, Image previews; Memory and
  threads]

  *The part on animated images answered 2026-12-23
  ([D750, D751](architecture.md#decision-records)):* the owner chose
  that they play under the pointer by default, with a setting for always
  and never, and always in the media viewer. The limits are open still.
  They hold for the file of any image, sticker or custom emoji that is
  to play, encrypted or not, whose size the event may not say.

  *The sizes answered 2027-01-01
  ([D1202](architecture.md#decision-records)):* they are settings, with
  the values there were as defaults. The decode limits protect the
  process that reads a hostile file and stay fixed (D1200).

  *Proposed 2026-12-21, not answered:* the core's spec of image previews
  ([verification.md §82](verification.md#82-image-previews)) takes 8 MiB
  without a click and 64 MiB on one, for the encrypted image and for its
  sender's thumbnail alike, with the homeserver's thumbnail held to 8
  MiB always. Are these the values? kyubi also gives each fetch 60
  seconds, retries included, so 64 MiB arrives only at about 1.1 MiB a
  second and 8 MiB at about 140 KiB a second: on a slower route, as over
  Tor, such a preview fails each time, on a click too. Should a clicked
  one get longer? The sizes are the sender's statements, and matrix-sdk
  0.20.1 downloads a body whole before kyubi can measure it, so a sender
  who gives a false size, or none, can make kyubi download a file as
  large as the homeserver serves within those 60 seconds, without a
  click where `privacy.media.autoload` allows the preview. kyubi refuses
  such a body before it keeps or decodes it. Is that acceptable until a
  download can be stopped at the limit?

  *Also proposed 2026-12-21, after the spec's audit:* an encrypted image
  whose size the event does not declare is fetched without a click, as a
  thumbnail of undeclared size is, and waits for one only when its body
  proves larger than 8 MiB. The other choice, waiting for a click
  whenever the size is missing, holds back every image kyubi itself
  sends today, since its uploads declare no size, and stops no hostile
  sender, who can declare a false one.

  *Also proposed 2026-12-22
  ([D300, D301](architecture.md#decision-records)):* the media viewer
  fetches an image of up to 64 MiB whole and shows at most 4096 pixels a
  side of it; a file fetched to be saved has no limit of size and half
  an hour. Both are held in memory whole while they arrive.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the sizes stay, 8 MiB
  without a click and 64 MiB on one, and become settings with these
  defaults, as does the time a fetch may take. A clicked preview gets
  longer than 60 seconds. The rest stays as built and described above,
  until a download can be stopped at its limit.

- **Q356. Profile names and labels.** A profile's name is its file name
  under `<config>/profiles/` (`^[a-z0-9][a-z0-9_-]{0,31}$`), so names
  are unique and lower case. Should the switcher show that name only, or
  a free display label (`general.profile.label`) beside it? And do
  creating, renaming and deleting profiles belong in the switcher, with
  deletion refused while accounts belong to the profile?
  [plans/profile-switcher.md]
  *Proposed 2026-12-22 ([D241](architecture.md#decision-records)):* a
  free label, `general.profile.label`, from which the core derives the
  name; creating and renaming belong in the switcher.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): as proposed there: a free
  label from which the name is derived, with creating and renaming in
  the switcher ([D241](architecture.md#decision-records)). Deleting a
  profile is refused while accounts belong to it.

- **Q357. A hidden profile's notifications.** When no window shows a
  profile and its accounts keep running, are their notifications posted
  as today, narrowed by a per-profile setting (`profile.when_hidden`:
  `run`, `quiet`, `stop`, as the plan proposes), and does a click on one
  switch the current window to that profile or open the profile's own
  window? Does the switcher show the hidden profiles' unread counts?
  [plans/profile-switcher.md; Q347]
  *Narrowed 2026-12-21 by the owner's proposal under Q347:* an inactive
  profile has nothing running, so the question is about active profiles
  that no window shows. `stop` becomes the unload action, leaving `run`
  and `quiet`; the plan recommends notifications that name their
  profile, a click switching the focused window to it, and no unread
  count for an inactive profile.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): an active profile notifies
  whether or not a window shows it. Its notifications do not name the
  profile, as built. A click switches the focused window to it. An
  inactive profile runs nothing and shows no count. No setting for it
  until somebody asks.

- **Q358. Values in the log viewer.** Should the log viewer show only
  D22's outline (event names, field names and types), or let the user
  reveal the redacted values of named fields for the panel, as
  `kyubi logs --show` does (the plan's proposal)? A log on screen shows
  in screenshots and shared screens. *Answered by the user, 2026-12-18:*
  the outline, with the redacted value of a named field revealed on
  request, for that panel only (D108).
  *Changed by the user, 2026-12-21:* unredacted, always shown (D155).
  [plans/log-viewer.md]

- **Q359. Where the log viewer opens.** In the bottom dock by default
  (the plan's proposal, beside the work it explains), or in the centre?
  Either can be moved afterwards (D17).
  *Answered by the user, 2026-12-18:* the bottom dock (D108).
  [plans/log-viewer.md]

- **Q360. What "copy as JSONL" copies.** The plan proposes the outline
  lines `kyubi logs` prints, with values only of the revealed fields,
  and a clipboard marked like a secret (kept out of clipboard history
  and cloud sync) whenever a value goes with them. Or should a copy
  always be the full redacted records?
  *Answered by the user, 2026-12-18:* the outline lines, with values of
  the revealed fields, and a copy carrying any value is marked as a
  secret (D108). *Changed by the user, 2026-12-21:* unredacted, or
  redacted, as whole records (D155). [plans/log-viewer.md]

- **Q361. Changing the log level from the viewer.** Should the viewer
  set `advanced.logs.filter` for the running session (a session-scope
  write and a reloaded `tracing` filter), so `debug` records can be
  caught without a restart, or stay a reader of what the filter already
  keeps? *Answered by the user, 2026-12-18:* yes, at session scope,
  reloading the filter, gone on restart (D108). [plans/log-viewer.md;
  D34]

- **Q362. What the docks are called.** Where the user reads them, are
  the docks the "left dock", "right dock" and "bottom dock" (the
  terminology plan's proposal, Zed's word), "sidebars" and "the bottom
  panel" (VS Code's words, which collide with kyubi's *panel*), or
  something else? The navigator's sidebar (D94) and the timeline's
  member sidebar keep "sidebar" either way. [plans/terminology.md; Q346]

  *Answered by the user, 2026-12-23:* "left dock", "right dock" and
  "bottom dock".

- **Q363. The dependency acceptance rule.** Accept or adjust the rule
  proposed on 2026-12-18 in
  [dependencies.md](dependencies.md#acceptance-rule), written from the
  owner's leaning of the same day: accept a crate with unsafe or C
  beneath it when it is large, active and audited; replace a small or
  stale one with kyubi's own verified code where D15's placement test
  allows. Three points need the owner's word. (1) The thresholds: active
  within 12 months, large at 1,000,000 downloads in 90 days or 200
  reverse dependencies or a team-run project of 20,000 lines, audited by
  an imported cargo-vet audit or a third-party audit at most five years
  old. (2) Whether an audit of one layer counts for its stack: no
  published audit of matrix-sdk or matrix-sdk-crypto was found, only
  vodozemac's (2022), so the owner's own example lands in "accept, audit
  pending", which the rule still accepts. (3) Whether `deny.toml` should
  set `unmaintained = "all"`, which would fail `just deny` today on ten
  transitive crates until each is ignored with a reason. The sorted list
  is in
  [research/2026-12-18-dependency-audit.md](research/2026-12-18-dependency-audit.md).
  Code depends on none of it yet; an answer becomes a D-record.

  *Answered by the user, 2026-12-23*
  ([D842](architecture.md#decision-records)): it is a guideline to weigh
  each dependency against, not a hard rule. Large libraries that kyubi
  could not sensibly write itself are accepted, the audited and widely
  used by preference, with safety added on top where possible. A small
  crate that is little used, inactive or unaudited is likely better as
  kyubi's own verified code. What lies between is judged case by case,
  and the crates beneath each dependency are judged too.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (1) the thresholds stay as
  signals. (2) An audit of one layer does not count for its stack. (3)
  `deny.toml` sets `unmaintained = "all"`, with a dated reason for each
  crate that is kept, so that a crate abandoned later is noticed.

- **Q364. How soon does an account start its sync again after an error,
  and does it ever stop trying?** Since D107 an account whose sync
  stopped on an error starts it again after a delay drawn from a window
  that doubles with each failure since its last sync response, from 1–2
  s up to 30–60 s, and keeps trying at 30–60 s for as long as the server
  accepts its token; a wake from sleep or a network change starts it
  within 0–5 s. The numbers are suggested. Should the bounds differ (a
  longer cap sends fewer requests over Tor while a network is down, a
  shorter one recovers sooner where no platform hook reports the network
  coming back)? Should an account whose sync keeps failing on something
  other than the network (a server error, a store error) stop after some
  attempts and ask the user, so that a dead account is told apart from a
  slow one? The reversible choice taken: never stop, since a limit can
  be added later and a stopped account is bug B2 again for a long
  outage. Added by the specifier of verification.md §45, 2026-12-18,
  after the spec's audit: only the room list's `Running`, its second
  response since a start, resets the count, so a server that answers the
  first sync after each start and fails the next sees the account's
  restarts slow to 30–60 s. Each such cycle still moves the account from
  `Error` to `Syncing` (AS-16) and so reads the server facts again
  (GT-13), once a cycle, now at the growing intervals. Is the reset at
  the second response right, and is a facts refresh once a cycle right
  there? The other side, from the shell's review, 2026-12-19: a server
  that answers twice after each start (the list reaches `Running`) and
  fails the third request resets the count every cycle, so the account
  restarts every 1–2 s, and reads the server facts each time, for as
  long as it does. Should a reset wait for the list to run for some
  time? Also: an unasked `Terminated` (the service ended its syncs by
  itself, with no error) is not counted as a failure, so the account is
  `Stopped` and never restarted until the user acts. Should a
  `Terminated` that no stop of the actor's asked for count as a failure
  and arm a restart? [architecture.md, D107; accounts-and-crypto.md,
  States; verification.md §45]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the bounds stay at 1 to 60
  seconds, and kyubi never gives up. Two things change. The count of
  failures is reset only once the room list has run for a while, so that
  a server that fails every third request is not asked again every
  second or two. And a sync that ended by itself without being asked
  counts as a failure and starts again.

- **Q365. Readings of the log viewer's query.** The frozen spec of
  `kyubi-core::log_filter` (component 46, LV-1 to LV-16) reads the
  plan's query as follows where the plan and D108 are silent, as amended
  after its audit on 2026-12-18. Should any read otherwise? (a) Bare
  words are joined by and, each its own term, so `sync failed` keeps the
  records holding both (the first freeze joined them by or; the
  implementer's recommendation was taken). Keyed terms of one key are
  joined by or and keys by and, as in Logcat, so the loosest term of a
  key wins: `level:error level:debug` keeps what `level:debug` keeps,
  `age:5m age:1h` what `age:1h` keeps, `since:5 since:100` what
  `since:5` keeps, and `has:a has:b` the records with either field; (b)
  keys, level names, names, targets, account tags and bare words are
  compared without ASCII case, `has:` exactly, and `age:`'s units are
  small letters only; (c) a tag that starts with `acct-` matches the
  `acct-id` as a prefix, and any other tag matches what follows the
  `acct-`, so `acct:a` does not match every account; an account value
  that is not an `acct-id` counts as no account, and a record in no
  account matches no tag; (d) `age:5m` keeps a record exactly five
  minutes old, and one dated after the clock; (e) a malformed term is
  ignored and the rest of the query applies, rather than the whole query
  being refused; (f) the quick keys rewrite the text with one space
  between terms, keeping negated `-level:` and `-acct:` terms; (g)
  `since:<n>` keeps the records after `n`, not `n` itself; (h) a term
  whose text before its `:` names no key, such as the misspelt
  `nmae:net.`, is a bare word and not reported; the quick keys set the
  level or account and never toggle it off; and a kept `-acct:3f` beside
  the `acct:3f` the `a` key adds gives a query that keeps nothing. The
  spec reads each as written here; a different answer changes LV-2,
  LV-7, LV-8, LV-11 or LV-14. [verification.md, 46; plans/log-viewer.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the readings (a) to (h)
  stand, as built.

- **Q366. How does a profile's keymap count against the user's file?**
  ui-and-keyboard.md lets a profile carry `profiles/<name>/keymap.*`,
  "layered after the user file" (proposed), and architecture.md lists
  the file. The conflict checker's table has a clash for "two bindings
  for the same keys in the same stack from the same layer" (a warning in
  the user's file) and an override only for "a user binding overriding a
  default" (an information). The specification passes a profile's
  bindings as the user's layer (`Layer::User`), so a profile's binding
  over one of the user's file at one depth with another action is a
  clash, as a module's over a default's is under the reading of
  [Q175](#for-the-user); read as a later layer, it would be an override
  the user meant (KT-5 of the
  [audit of 2026-12-16](audits/2026-12-16-core-specs/KT.md)).
  Separately, configuration.md calls the user keymap application-wide,
  and GPUI holds one keymap for all windows, while under D37 windows of
  different profiles can be open at once, so a profile's keymap needs a
  key context or another means to apply in its windows only. Decide
  whether a profile's keymap exists, and if so whether its bindings over
  the user's file are a clash, an override or no finding. Nothing
  reaches this today: the profile layer and the keymap loader are not
  built. [ui-and-keyboard.md, configuration.md, verification.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): a profile has no keymap of
  its own. GPUI holds one keymap for all windows, and the user's file
  serves every profile. The layout of the configuration directory loses
  the file.

- **Q367. What counts as "nothing to draw" for the rich-text fallback?**
  ui-and-keyboard.md (Rich text, Fallback) shows `body` "when sanitizing
  leaves nothing". Since 2026-12-19 (audit RT-2, verification.md HS-8)
  the sanitizer reads that as nothing to draw: no text run with a byte
  other than ASCII white space (U+0009, U+000A, U+000C, U+000D, U+0020),
  no image and no rule; line breaks and empty nodes draw nothing. So
  `<p></p>`, `<p> </p>`, `<br>` and a paragraph that held only a remote
  image show `body`, and `<hr>` alone shows a rule. Two choices are the
  owner's: (1) whether a text of other Unicode white space (a no-break
  space U+00A0, U+3000, zero-width characters) should count as nothing
  too, which needs Unicode tables the core does not have; (2) whether a
  line break alone should count as something, so that `<br>` draws a
  blank row as before. Recommended: keep the reading; it falls back to
  `body` in every case where the row would look blank but those of (1).
  (3) A body a limit cut short that leaves nothing to draw, such as
  4,096 `<br>` before `<p>hello</p>`, or 65,536 spaces before
  `<b>x</b>`, shows `body` with no "Message shortened" notice, and the
  snapshot's `rich.shortened` is false, since `prepare` drops the flag
  with the empty result; before HS-8 changed, the row drew the blank
  lines and the notice. Limits ("A cut event ends with a 'Message
  shortened' notice") and Fallback did not meet before. Should the
  notice still show beside `body`? (Raised by the verus-auditor's audit
  of the frozen spec, 2026-12-19.) Linked from verification.md HS-8 and
  ui-and-keyboard.md, Fallback.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the reading stands, so a
  row that would look blank shows the plain text. (3) No notice beside
  it, since the plain text is whole.

- **Q368. Which layers does "Limited by" name?** Two sentences disagree
  (audit S-5, 2026-12-16). verification.md SR-3 puts a layer whose
  looser value was not applied into the inspection's `clamped_by`;
  configuration.md's `Inspection` (`clamped_by`: "layers whose meet
  changed the value") and its property 11 ("`winner` and `clamped_by`
  name exactly the layers that set or limited it", :2119-2120) and SR-8
  put there the layers that limited the result. configuration.md's
  settings editor shows "Limited by: space *X* (untrusted)" or "Limited
  by: `[public]`" from `clamped_by` (:1768), without tying either to a
  worked example. Since the correction of 2026-12-19 a layer whose meet
  gives its own value is the winner, and the core reports two facts
  apart: a layer *limiting* (its meet changed the result) and a layer
  *limited* (its own value was not applied in full), as
  `Role::Winner { tightened }` and `Role::Met { tightened, clamped }`.
  In worked example 1 (application `true`, profile `private` `false`,
  account `true`) the profile is the winner and limiting, the account
  limited; in worked example 3, in a public room, the `[public]` block
  is the winner and limiting, and in a public direct chat the `[dm]`
  block is limited. A layer limiting without being the winner remains
  only where a meet leaves a value neither layer holds (two
  allow-lists), and it is then also limited.

  The core made two further choices (2026-12-19) for the owner to
  confirm. First, a limit that a later winner by a meet makes safer
  still is overridden, not listed: with
  `security.encryption.receive_from` at application `any-device`,
  profile `cross-signed-or-legacy` and account `cross-signed`, the
  account is the winner and limiting and the profile overridden, since
  without it the result is the same. Second, a limited layer stays
  limited under every later winner (application
  `cross-signed-or-legacy`, profile `any-device`, account
  `cross-signed`: the profile is limited), a layer that was limiting and
  limited included (an allow-list with application `[a, b, c]`, profile
  `[b, c, d]`, account `[b]`: the profile stays limited). A kept clamp
  always sits under a winner strictly safer than the clamped value, so
  no rule could keep some clamps under a later winner and drop others by
  how safe the winner is: this second choice is all or nothing. If the
  owner rejects keeping clamps, the shell can derive that reading from
  positions (drop the limited layers that come before the winner); the
  other way round cannot be done in the shell, since a clamp the core
  cleared is gone. The same holds for the first choice: a superseded
  limit the core reports as overridden cannot be listed again by the
  shell.

  Until this is answered the settings editor shows every met layer with
  either fact under "Limited by" and never the winner
  (`kyubi-settings/src/store.rs` `Role::name`,
  `kyubi-ui/src/settings_editor.rs`), so once the corrected resolver is
  proved worked example 3 in a public direct chat shows "Limited by:
  `[dm]`" under the `[public]` block's value, and worked example 1
  "Limited by: account". Choose: (a) SR-3's reading, "Limited by" lists
  the limited layers (the interim display); (b) SR-8's and
  configuration.md's property 11, it lists the limiting layers, a winner
  by a meet included; or (c) both, under two labels. And confirm or
  reject the two choices above. The design sentence that loses is
  corrected with the answer, and the store's `Role` gains the winner's
  flag. [verification.md SR-3, SR-8; configuration.md
  *Inspecting a setting*, property 11]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (b): "Limited by" names
  the layers that changed the result, a winner that limits included. The
  core's two choices are confirmed. The editor shows a layer whose own
  value was not applied as such, at that layer.

- **Q369. Which spellings of an access token does the log redactor
  match?** Should the log redactor match an access token in spellings
  other than `access_token=` (LR-12's reading,
  [verification.md §6](verification.md#6-log-redactor))? D33 writes
  `access_token=`, so `"access_token": "syt_..."` in a JSON body, or
  `access_token: "..."` in a `Debug` of a struct, is copied to the log.
  matrix-sdk 0.20.0's `SessionTokens` prints neither token in its
  `Debug` (`authentication/mod.rs`, read 2026-12-19), and no pinned
  crate was found logging a login response body; the audit of 2026-12-16
  found no such record. Matching them would widen the secret pattern the
  way LR-12 widened `Authorization`'s. Recommendation: match
  `access_token` and `refresh_token` followed by the same bytes that
  close a quoted name and `:` or `=`, since a token in clear is the
  worst a log can hold. [verification.md, 6; D33]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): yes: `access_token` and
  `refresh_token`, in the spellings recommended here.

- **Q370. Which rows count toward the ten that start a page, and what an
  untouched timeline loads.** Since 2026-12-19 the paging watches count
  rows the selection may rest on (messages, undecryptable events, module
  rows, fallbacks). Rows nothing draws, membership and state rows, day
  dividers and the read marker do not count (reading 33), so `g g` and
  `k` load older history past any run of membership changes. The
  alternatives: count drawn rows (dividers count), or count mirror rows
  with a separate rule for `g g`. The first row on screen is now the
  topmost row the list drew in its latest layout (reading 38), and the
  panel steps after every layout that follows a scroll or a batch. So a
  panel nobody touches loads older rows until ten such rows stand above
  its first row on screen, or the start is reached (reading 39). A
  timeline that fits its screen fills it and loads ten rows more. A room
  of membership and state changes loads, page by page, through its
  history to the start. Opening a room also loads one page more than the
  first fill of thirty events whenever those hold fewer than ten such
  rows above the screen. Before 2026-12-19 an untouched panel loaded
  nothing, and the wheel or a key started paging. The other reading
  keeps that: the screen counts only after a scroll event, so a short
  room stays blank above its rows until the wheel is turned. Is filling
  the screen wanted, and should a room with few selectable rows be
  bounded? Recommendation: keep readings 33 and 39. Links:
  verification.md Timeline list, readings 33, 38 and 39; the audit of
  2026-12-16, C-1; the audit of the frozen paging spec, findings 1 and
  2.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): readings 33 and 39 stay.
  An untouched room fills the screen and loads ten rows more. Since
  2026-12-26 ([D1030](architecture.md#decision-records)) changes of the
  room are rows the selection rests on, so they count too, a folded run
  once and a hidden change not at all. A room whose changes all fold or
  are hidden still loads until ten such rows stand or its start is
  reached.

- **Q372. Are the readings of a stop and of a Tor outage right?** The
  one-time audit found that a pause was lost to the stop of the
  account's actor that the pause causes, and that a `tor` account whose
  sync failed while its bridge was down ended in `Error` after the
  bridge came back ([V.md](audits/2026-12-16-core-specs/V.md), V-1 and
  V-3). The core now decides
  ([verification.md §18](verification.md#18-account-state), AS-6 and
  AS-11, specified 2026-12-19): (1) a stop keeps every state that does
  not sync or send, `Locked` and `Unsupported` as well as `Paused`, so
  an unlock or a resume after a stop still starts the account; the
  diagram draws `Stopped` only from `Syncing`. Is a stop of a locked or
  unsupported account meant to read "stopped" instead? (2) After a Tor
  outage the account goes from "waiting for Tor" to `Starting` and then
  `Syncing`, without showing the `Error` its sync ended on while the
  gate was closed, and it shows `Syncing` at the service's start, before
  any response, so a poll's return fires then; D107 has a sync after an
  outage shown only once a response arrives, and a start from `Starting`
  shown at once. Is that the wanted display? (3) The server facts are
  not read again after a Tor outage, since no step goes from `Offline`
  or `Error` to `Syncing`; features-and-mscs.md asks for a read "after
  the sync loop recovers from an error". Should a Tor outage count? (4)
  A stop of an account waiting for Tor gives `Stopped`, which the
  bridge's `Ready` leaves, so the rebuild of a `tor` account's client
  for a changed helper port (Restart step 5) keeps the actor and asks no
  stop, and `Ready` then starts the account. Should the rebuild instead
  be a new actor, which would need a start edge of its own?
  [verification.md, accounts-and-crypto.md, features-and-mscs.md,
  privacy-and-security.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the readings stand. (3) A
  Tor outage causes no reading of the server facts; the timer of Q235
  does it. (4) The rebuild keeps the actor.

- **Q373. How should a restored session repair its links, focus and
  history?** Three choices in `restore_session`'s merge
  ([verification.md](verification.md#1-workspace-and-layout-tree),
  LT-37; the [audit of 2026-12-16](audits/2026-12-16-core-specs/L2.md),
  L2-5, L2-9, and the audit of its correction on 2026-12-19). (1)
  **One fault between sound regions.** Each region is checked with the
  session's links, focus and history left out, so a session whose four
  regions are each sound passes them all. When the merge with them is
  then not well formed (one filter cycle, a target link to its own
  source's group, a thread or preview mark between two kept regions that
  breaks WF-12, a history that names one group twice or does not begin
  with focus, a focus or history entry that names no tab group, as the
  shell writes for a path that resolves to nothing, or a focus kept in a
  hidden dock), the case is `Plain`: every link, the focus history and
  every mark between regions are dropped, and the rejection list is
  empty. ui-and-keyboard.md, Persistence, lists "merged without links
  and focus history" among the cases without saying what leads to it,
  and says values out of range "are never silently repaired: a region is
  either loaded as written or replaced". Since 2026-12-19 a hidden dock
  in the history no longer leads there. Choose: (a) keep the
  all-or-nothing step (every drop is named in the report); (b) drop only
  what is at fault, each named in the report, the case still `Merged`;
  or (c) refuse the session as written and load the fallback.
  Recommended: (b) for links, marks and history entries, which the
  report already names by index. (2) **A hidden dock in the history.**
  When focus was in a replaced region, the merge passes over history
  entries in hidden docks and takes the first entry that can hold focus,
  else the centre's first group, leaving every kept dock's visibility as
  written. The other reading takes the first remaining entry and shows
  its dock, as `focus(group)` does and as LT-50 does for a dock that
  `close` put focus into after a drop. Recommended: keep passing over; a
  damaged session should not reveal a dock the user had hidden. (3)
  **A session without `mru`.** A missing history gives the merge no
  entries, so a focus in a replaced region falls to the centre's first
  group. Persistence says a missing `mru` means `[focus]` followed by
  each region's groups in reading order; read so, the fallback would be
  the first group, in reading order, of the first kept region that can
  hold focus. Only a hand-written file differs, since kyubi always
  writes `mru`. Recommended: keep. [verification.md LT-37;
  ui-and-keyboard.md, Persistence]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): as recommended: (1) only
  what is at fault is dropped, and each drop is named; (2) a hidden dock
  is passed over and stays hidden; (3) a session without a history gives
  the merge none.

- **Q374. In which order do the three policy sources rank?** The
  glossary's *scope* entry (architecture.md) lists them "in increasing
  precedence: derived policy values ..., the machine policy file, and
  the user's lock file", so the user's lock file wins. configuration.md
  (the layer order's step 8 and *The resolution fold*: "The derived
  policy values come after both policy files, so they win over a machine
  file that says otherwise"), verification.md SR-4 and worked example 5
  rank them the other way, derived above the machine file above the lock
  file, and the proved resolver follows them. architecture.md decides
  where the two disagree, so the owner says which is meant: if
  configuration.md, the glossary entry is corrected; if the glossary,
  the layer order, SR-4 and the resolver change, and a derived value
  could be loosened by the user's lock file. (Found by the
  verus-auditor, 2026-12-19.) [architecture.md glossary;
  configuration.md; verification.md SR-4]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): configuration.md and the
  proved resolver stand: a derived value wins over the machine file, and
  that over the user's lock file, so that no file can loosen what Tails,
  Whonix or a Tor account needs. The glossary is corrected.

- **Q375. Is a default the user disabled where it worked, and left where
  nothing handles it, a binding no view handles?** The conflict table's
  last row reports "an action bound only in stacks where no view handles
  it" (a warning). Take a default `q` bound in a broad context, handled
  in the timeline and not in a settings view. The user writes
  `"q": false` in `Timeline`. The default is now bound only in the
  settings stack, where nothing handles it, so the specification (KT-17,
  amended 2026-12-19) reports a warning on the default, which the user
  can only remove by disabling `q` further. Three answers: (a) keep the
  warning, as the specification does today; (b) never report a binding
  the user disabled anywhere, which also hides a default that is
  disabled in one stack and handled in none; (c) leave a binding out
  when a view handles its action in at least one stack where the binding
  is disabled: the shell already knows which actions each stack's views
  handle, and would pass that for every binding complete in a stack, not
  only for the matches, so the core can tell (c) from (a). The core sees
  where a binding is disabled, not who disabled it, so (b) and (c) read
  "disabled" whoever's the `false` entry is. Which? [ui-and-keyboard.md,
  verification.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (c): no warning where a
  view handles the action in at least one stack in which the binding is
  disabled.

- **Q376. Should a message be heard that arrives while the timeline
  shows no event of the room?** The announcer hears a new message only
  where it lands after an anchor among the rows the window held before
  the batch, a remote event (a message, state or other event row; not a
  date divider, the read marker or an unsent message) or the timeline's
  start row (verification.md §34, AN-9, reading 1). So nothing is heard
  while the panel shows only the account's own unsent or failed messages
  and dividers, or nothing at all, even a message someone sends at that
  moment. The difficulty is that a sync brings history into exactly that
  state: matrix-sdk 0.20.0's event cache removes the events of a sync
  response it already holds and pushes the whole response at the back,
  all marked as from a sync, and a room subscription's first response
  repeats the room's recent events (kyubi subscribes a room at 20 events
  when it opens a live timeline, where the room list carried one). The
  item's origin (`EventTimelineItem::origin()`, public in matrix-sdk-ui
  0.20.0) does not tell new from repeated, and the send queue's own sent
  event is also marked as from a sync. Three rules were specified on
  2026-12-19:
  1. **An anchor before every row** (the rule of `033b392da`, kept):
     silent in a view with no event, whatever arrives. Never announces
     history by this route; misses a message that arrives while the view
     shows only the account's pending messages, or nothing.
  2. **A sync's row needs no anchor where no anchor was held at all**
     (the narrower exemption): hears that message, and also announces a
     room's recent history as new when the view held only a pending own
     message and the room's events come in an unlimited first response
     (a room just joined where the user wrote before its timeline
     arrived, or one whose event cache was emptied while a send was
     pending; up to 20 messages, with no event held).
  3. **A sync's row never needs an anchor before it** (the rule of
     `c4fbee059`, withdrawn): also announces the older events a sync
     repeats after removing the held ones, so opening a small room could
     announce up to 19 old messages. Not offered.

  2 and 3 need the origin from the shell (`TimelineRow` gains it).
  Recommendation: keep 1. "History is never announced" is AN-9's
  property, and the missed case needs a view with no event of the room,
  which is a loading view; the next message after any event arrives is
  heard. Links: verification.md §34; audit P-2 and the verus-auditor's
  four audits of 2026-12-19.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): 1, an anchor before every
  row, so that old messages are never announced as new.

- **Q377. Should a row R cannot decrypt for a missing message index be
  pooled when R holds the session and its own client refuses the
  session's sender?** (Raised 2026-12-19 by the verus-auditor's audit of
  the frozen key-pool spec, finding 3, and widened by its re-audit,
  finding 5; [verification.md](verification.md#3-key-pool-policy),
  readings 7, 8 and 14.) Account R holds Megolm session S only from a
  later index (a forward or backup that started mid-session). For an
  earlier row of S, R's client answers `UnknownMegolmMessageIndex`, or,
  when a withheld notice for S is stored, `MissingMegolmSession` with
  the withheld code: matrix-sdk-crypto 0.20.0 fails the decryption
  before it checks the sender, and reports a partly withheld session as
  a missing key (`machine/mod.rs` L2268–2319). For S's later rows, which
  R can decrypt, the same client refuses the sender
  (`SenderIdentityNotTrusted` under R's `TrustRequirement`). KS-29 pools
  both reasons; KS-22 judges only the decrypting candidate's view of the
  sender ("R's own view may differ, and kyubi does not recompute it",
  accounts-and-crypto.md). So another account of R's profile that trusts
  the sender decrypts the early row and R shows it, though R refuses
  every row of S it can judge.

  Options, each keyed on whether R holds the session
  (`Room::get_encryption_info(session_id, sender)` gives `Some`), not on
  the reason, since the reason does not say it. The shell already makes
  that read, with no permit, at a sight of a row the event cache does
  not hold (reading 14); (b) and (c) would make it for every row taken.

  - (a) Keep the letter (the spec today): pool it. R's refusal applies
    to what R decrypts; the candidate's trust decides a pooled row
    (KS-22).
  - (b) Hold such a row to R's own view: where R holds the session, the
    shell reads R's view of the sender from `get_encryption_info` and
    passes it as a new input; the core pools the row only when that view
    passes R's own `trust_requirement` (the `sdk_accepts` judgement
    KS-22 applies to the candidate). One input and one read per such
    row, and a re-check when R's view changes.
  - (c) Never pool a row whose session R holds: the row is R's to read
    or not; simplest, and loses rows R would have accepted.

  Recommendation: (b), as the design's purpose ("a row R refused itself
  is never pooled") read for rows R cannot decrypt but can judge; (a)
  until the owner chooses. Answering (b) or (c) needs a D-record and a
  change to KS-29 or KS-22 through the specifier.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (b): such a row is held to
  this account's own view of the sender. It is the stricter reading, and
  it needs one more input to the core.

- **Q378. How far apart do the requests for older rows of different
  accounts go when one layout asks for both?** One frame lays out every
  panel shown. Undoing a zoom, loading a workspace or resizing the
  window can make panels of several accounts ask for older rows at once,
  which D11 rules out for one user action. Since 2026-12-19 the shell
  sends such requests one after another by the core's
  `fan_out_schedule`, with a random gap before each account's request
  (verification.md Timeline list, reading 42). The bounds are not
  decided. Until answered the shells take one second as the least gap
  and five seconds as the most: `FAN_OUT_MIN_GAP_MS = 1_000` and
  `FAN_OUT_MAX_GAP_MS = 5_000` in `kyubi-ui`'s timeline list and in
  `kyubi-matrix`'s key pool, whose own reads fan out on the same bounds
  (since `858cc4363`, 2026-12-19). The core's `FAN_OUT_MIN_GAP` is one
  unit, which the shells' milliseconds made one millisecond before
  (B52). A longer gap hides the link better but leaves the screen blank
  longer above a short room. Is that range right, and should "leave with
  all my accounts" and the other fan-outs share it? Recommendation: one
  to five seconds. Links: D11; verification.md §11 (Timing schedule) and
  §36 reading 42; Q370. Since D332 (2026-12-23) the range also says how
  long after one account's request another's still waits: a random gap
  of the range, and at once when that is over.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): one to five seconds, for
  every fan-out within a profile.

- **Q379. May the requesting account's own client be read again through
  `Room::decrypt_event`, under its own permit, as a second sanctioned
  use of that call?** (Raised 2026-12-19 by the verus-auditor's re-audit
  of the key-pool spec, finding 4, and amended after its delta audit,
  findings 1, 2 and 4;
  [verification.md](verification.md#3-key-pool-policy), KS-45 and
  readings 12 to 14; draft record D114.) The design confines
  `Room::decrypt_event` to the pooled decryption, a call that takes a
  `KeyPoolPermit` by value, issued only to a candidate, never the
  requester (accounts-and-crypto.md "Which accounts are asked";
  `clippy.toml`; implementation/rust.md "Sanctioned sites"). K-2 and K-3
  need R's own client's current answer for a row (the event cache keeps
  a stale reason and cannot see an event-focused panel's events, Q371),
  and the only call that gives it is `decrypt_event` in R's own client.

  A failed read can queue an `m.room_key_request` from R for the row's
  session (matrix-sdk-crypto 0.20.0 `machine/mod.rs` L2513–2527). The
  SDK refuses one only when a request for that session is already
  stored, and stores one only when it was made, which needs a verified
  own device at that moment (`gossiping/machine.rs` L797–818). So where
  R's decryption of the row at sync queued one, the read sends nothing
  new; where it could not (no verified own device then, one verified
  since), the read queues R's first request for that session, which
  leaves at R's next sync. Under
  `BackupDownloadStrategy::AfterDecryptionFailure` a failed read would
  also start a backup download (`room/mod.rs` L1981–1986); under the
  proposed `OneShot` mapping it starts none. Because a read can send,
  the reads that one change starts for several accounts (the pool turned
  on for a profile) go out one account at a time on the core's
  `fan_out_schedule` (D11). With no permit nothing is decrypted: a sight
  is given the event cache's stored reason, or whether
  `Room::get_encryption_info` finds the row's session, which sends
  nothing, so the account's own backup fetch does not wait for the pool.

  Sights are not staggered. The sights of several accounts that one
  frame reports (panels of different accounts drawn in one frame, each
  forwarder reporting its undecryptable rows) each read their own client
  at once under a permit, so two accounts' own reads, and any key
  request each queues, can be queued in the same instant; only the reads
  that one change of the pool's facts opens are staggered
  (`send_opened`; the D90 review of the key pool's shell, finding 3(d),
  2026-12-19). A queued request leaves at the account's next sync, which
  the account's own sync loop times (matrix-sdk 0.20.0
  `sliding_sync/mod.rs` L612–650 and L712–722, inferred), so a stagger
  when the read is queued would not set when the request leaves either.
  Left as it is until answered: should a sight's read take a turn on a
  schedule too, wait for the account's next sync, or stay as it is?

  Options:

  - (a) Accept the own read as a second sanctioned site, under a new
    `OwnReadPermit` the core issues only while the pool is on for R's
    profile, another account of that profile is registered and R's
    room-key stream is live (KS-45, D114). Fixes K-2 and K-3 as
    specified.
  - (b) Refuse it: read only the stored reason and, for a row the cache
    does not hold, `get_encryption_info`; accept that K-3 stays open (a
    refusal after a key is not seen) until matrix-sdk refreshes the
    stored reason, and that an event-focused panel's row whose session R
    holds is never decided at its own sight. The specs of KS-43 to KS-45
    would be dropped.
  - (c) Read R's view without decrypting: `Room::get_encryption_info`
    gives R's view of the sender once R holds the session, from which
    the core could judge R's refusal itself (the `sdk_accepts`
    judgement), so `decrypt_event` stays confined; it cannot tell a
    decryption from an unknown index, and needs the owner's answer to
    Q377 too.

  Recommendation: (a).

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (a), the account's own
  read under an `OwnReadPermit`, as built
  ([D114](architecture.md#decision-records)). *Still open for the user:*
  whether the reads that several accounts' panels start in one frame
  should be spread out, since leaving them together makes it easier to
  tell that the accounts belong to one person.

- **Q380. Two readings of the timeline filter: a type registered twice,
  and kinds no timeline shows.** (Raised 2026-12-19 by the
  verus-auditor's audit of the frozen spec of component 30, two DOUBTs;
  [verification.md §30](verification.md#30-timeline-filter), EF-1 to
  EF-3 and EF-11.) (1) Since 2026-12-19 a type's first registration, the
  first entry that declares it as an item or an aggregation, decides its
  role. With
  `[(MessageLike, x, Item, 0), (MessageLike, x, Aggregation, 1)]` and
  module 1 active, `x` is admitted, so module 1's aggregation events are
  drawn as unsupported rows; with the two entries the other way round
  and module 1 active, `x` is denied though term 2 claims it; and with
  two `Item`s of `m.poll.end`, the second module active, the type stays
  denied. features-and-mscs.md's deny table names "every
  `EventRole::Aggregation` type a compiled module declares", while its
  startup check keeps the first registration in a release build and
  drops the rest before the core reads the table. The two disagree only
  where a release build started with a duplicate diagnostic (a debug
  build refuses it) or for a table the check never saw (tests, tools).
  The other reading: an aggregation any compiled module declares denies
  its type unless claimed, which needs the shell to pass the dropped
  entries as well. (2) `rebuild_due` counts every kind, so an `Item` of
  kind `ToDevice`, `RoomAccountData`, `GlobalAccountData` or `Ephemeral`
  asks for a rebuild when its module's gate changes, though the filter's
  closure builds facts only for message-like and state events and no
  event's answer changes: one rebuild too many, never one too few. No
  module declares such an item today. May an `Item` have a kind other
  than message-like or state? If not, a startup check could refuse one,
  as G-7 suggests for a message-like `Hidden` type. Recommended: keep
  (1) as specified, since it is what a release build computes, and
  refuse such an item at startup for (2). [verification.md §30;
  features-and-mscs.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): as recommended: (1) stays
  as specified, and (2) a module that declares an item of any other kind
  is refused at startup.

- **Q381. Which binding does a keymap ambiguity that only GPUI's pending
  flag shows name, and should the checker learn which bindings still set
  the flag?** (Raised 2026-12-19 by the verus-auditor's fifth audit of
  KT-15, findings 1 and 2, with the fourth audit's finding 1;
  [verification.md §15](verification.md#15-keyboard-tools).) (1) Since
  2026-12-19 such a finding names the first binding of its owner's in
  `extending` bound after the first match, or none. So a finding of the
  user's that comes through a match, or through a longer binding of the
  user's bound before the first match, names nothing when the bindings
  bound after it are only kyubi's or the component library's: the user's
  `g g` (place 0), then the component library's `"g x": false` deep, `g`
  and `g x` shallow give the user's warning on the component library's
  `g` with no binding named, while without the component library's `g x`
  pair the same keymap names the user's `g g`. The other reading names
  the first of the owner's in `longer` in that case. (2) The probe does
  not say which bindings of `extending` still hold the flag, since a
  later `false` or `unbind` of the same keystrokes clears it (`gpui-pre`
  0.3.14 `src/keymap.rs` 263-266). So a binding of the user's whose flag
  was cleared still makes a finding the user's and is named (the
  component library's `g` in `A`, the user's `g x` in `A` and
  `"g x": false` in `B`, then a module's `g x` in `A`: the spec gives
  the user's ambiguity naming the dead `g x`, where GPUI waits for the
  module's), and a cleared longer binding can hide the one that set the
  flag (no finding where the user's `g x` set it). Neither reaches a
  user today: gpui-component 0.11.0 and gpui-base 0.11.0 ship no
  multi-keystroke binding, and the checker's shell is not built.
  Recommended: for (1), name the first of the owner's in `longer` when
  none comes after the first match; for (2), add to the probe the places
  of `extending` that still hold the flag, which the shell can compute
  as GPUI does, and have KT-15 read those instead. [verification.md §15;
  ui-and-keyboard.md, Conflict detection]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): as recommended, for both
  parts: (1) a finding names the owner's first binding in `longer` where
  none comes after the first match, and (2) the probe says which
  bindings still hold the flag.

- **Q382. Typed device names: the name sent at login, and other
  accounts' strings.** (Raised 2026-12-19 by Fable's second look,
  [HS-5](audits/2026-12-19-fable-second-look/HS-5.md), HS5-3 and HS5-4;
  [verification.md §5](verification.md#5-device-name-generator).) (a) A
  login sends `accounts.names.device` through
  `.initial_device_display_name(name)` "only when the user typed a name,
  or picked one from the verified generator, after the spec's warning"
  (accounts-and-crypto.md, Login method), while §5 has only
  `rename_step` ask `typed_permit`. Should the login's name ask it too?
  If so: what is the avoid list before an SSO login, when no user ID is
  known yet; what counts as the confirmation of a stored name that is
  flagged; is a stored name the user never saw the warning for (a
  hand-written or copied settings file) sent at all; and does a set
  value also name dehydrated devices? Nothing sends a stored name yet.
  (b) The avoid list holds one account's strings. A name typed for
  `@sam:a.example` that holds the localpart of the user's other account
  `@fox99:b.example` (`fox99-laptop`) is not flagged, and a
  `accounts.names.device` set at application scope gives every account
  the same uncommon name, which links accounts on one server. Should the
  list hold every own account's localpart and server name (the
  profile's, or every profile's), and should a name set above account
  scope be refused or warned about? [verification.md,
  privacy-and-security.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (a) yes, the name sent at
  a login passes the same check as a rename. Before a browser login the
  list holds what is known by then, and the rest is checked after it,
  with an offer to rename. A stored name that is flagged and was never
  confirmed is not sent. Dehydrated devices get no name. (b) The list
  holds the names of every account kyubi has; the warning says that the
  name matches another account and not which. A name set for more than
  one account is warned about.

- **Q383. Read receipts and typing notices: two accounts in one step, an
  overlay, and what a permit marks read.** (Raised 2026-12-19 by Fable's
  second look, [HS-9](audits/2026-12-19-fable-second-look/HS-9.md),
  HS9-1, HS9-3 and HS9-4;
  [verification.md §9](verification.md#9-sending-account-checks).) (a)
  When focus goes from account X's composer to a panel of account Y, one
  step ends X's typing notice and hands Y a read permit, so X's
  `PUT /typing` and Y's receipt leave within milliseconds of each other.
  D11 wants no two accounts acting together; the focus rules want X's
  notice to end when its composer loses focus. End X's notice at once,
  let it lapse (matrix-sdk's notice times out after 4 s), or end it
  after a jittered wait? (b) A read receipt needs only the focused panel
  at its tail and the window active. With the media viewer, a dialog or
  the palette open over the panel, which leaves the workspace's focus as
  it is, or with the user away from an active window, every new message
  is marked read. Should an open overlay that covers the panel, or a
  user idle for some time, hold back automatic read receipts? Either
  needs a new fact in `FocusFacts`. (c) A read permit names a context
  and a kind, not a row: one is handed out for a panel that shows no row
  yet, and the actor marks the SDK's latest event, which can be newer
  than the row the window showed. Should a read permit name the newest
  row the window showed, none be handed out for a panel without rows,
  and the actor mark that row and no later one? [verification.md,
  ui-and-keyboard.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (a) the notice is not
  ended in the same instant: it ends after a random wait, or lapses by
  itself. (b) No read receipt leaves while something covers the
  messages. An idle user is not guessed at. (c) A permit names the
  newest row the window showed, none is given for a panel without rows,
  and nothing newer is marked.

- **Q384. Notifications: user IDs across a series of titles, a backlog
  after a restarted sync, and "do not disturb" over a sleep.** (Raised
  2026-12-19 by Fable's second look,
  [HS-10](audits/2026-12-19-fable-second-look/HS-10.md), HS10-2, HS10-6
  and HS10-7;
  [verification.md §10](verification.md#10-notification-decision).) (a)
  D96 gives a notification that several accounts share their labels, so
  that no record handed to the OS says which user IDs are one person's.
  A `Show` for A, titled with A's user ID, is then replaced under the
  same tag by the merged record titled `Account 1, Account 2`, and every
  notification of one account names its user ID, so the series still
  tells the OS which IDs one person holds; on Linux both records stay up
  (M-2). Is that accepted, or does D96's aim need more than labels on
  the merged record? (That the shell, not the core, chooses labels over
  IDs is in `TODO.md`.) (b) Since D107 an account's sync starts again
  after an error or a sleep, while the notification session lives as
  long as the actor and stays open, so the first response after a
  night's sleep notifies every flagged event in it, with its text at
  `full`. Does a restarted sync begin a new session for NT-10 and NT-16,
  are the events of its first response held back, or does the backlog
  notify? (c) A timed "do not disturb" is counted on GPUI's executor
  clock, a `std::time::Instant`, which on Linux and macOS may not count
  time asleep (from memory of the standard library's documentation; not
  checked). Sixty minutes set at 14:00 with a sleep from 14:10 to 18:00
  would then hold until 18:50, where configuration.md's example ends on
  the wall clock ("until 15:00"). Which clock? [verification.md,
  accounts-and-crypto.md, configuration.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (b) the first response
  after a restarted sync gives one summary with the number of messages,
  not one notification each. (c) The wall clock, so that an hour set at
  14:00 ends at 15:00 whatever the computer did meanwhile.
  *Still open for the user:* (a), whether the user IDs in a series of
  notifications may tell the operating system which accounts are one
  person's.

- **Q385. An event that came encrypted, in a room that reads as not
  encrypted.** (Raised 2026-12-19 by Fable's second look,
  [HS-10](audits/2026-12-19-fable-second-look/HS-10.md), HS10-4, and
  [HS-13](audits/2026-12-19-fable-second-look/HS-13.md), HS13-3.)
  matrix-sdk-base 0.20.0 decrypts every `m.room.encrypted` timeline
  event whatever the room's state, and reads a room as `NotEncrypted`
  once its `m.room.encryption` was asked for and none came. A homeserver
  that leaves the state event out, or a member who sends an encrypted
  event into a room that is not encrypted, gives such an event. (a) With
  `notifications.details.show_encrypted_text = false` its decrypted text
  still reaches the OS at `full`, since `EventFacts.encrypted` is the
  room's state (M-6's single-account form; not reached until the shell
  reads the setting, M-8). (b) With URL previews on, a URL in its
  decrypted text would go to the homeserver's `/preview_url`, where
  privacy-and-security.md says a preview in an encrypted room is "never
  requested, whatever the setting says"; nothing calls
  `preview_requested` yet. Do these rules hold back every event that
  came encrypted, or only the events of a room known to be encrypted?
  The first needs one more fact in each decision's input.
  [verification.md, privacy-and-security.md]

  *(a) built 2026-12-23* ([D503](architecture.md#decision-records),
  proposed): the notification's rule holds back every event that came
  encrypted, whatever the room's state (NT-11). (b) is open.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): for (b) the same. No
  preview is requested for a link in an event that came encrypted,
  whatever the room's state.

- **Q386. Does `network.connections.ipv4_only` reach what the operating
  system and the browser fetch?** (Raised 2026-12-19 by Fable's second
  look, [HS-13](audits/2026-12-19-fable-second-look/HS-13.md), HS13-2;
  [verification.md §13](verification.md#13-network-decisions), EG-15.)
  Under `direct` with the setting on, the revocation permit is `Ok` with
  the family `Ipv4`, but the platform verifier's CRL, OCSP and issuer
  fetches are made by the operating system's own stack, which can leave
  over IPv6 from the real address, naming the homeserver's certificate
  (inventory row 8); and a confirmed link goes to the browser, which
  follows the operating system's routing. D43's reason is an IPv4-only
  VPN. Should the revocation permit be refused under the setting, so
  that the client uses the bundled roots as under `proxy`, and should a
  link warn or become copy-only? If yes, EG-15's "the family changes no
  allow or deny answer" changes; if no, "Not proved" should say that the
  setting does not cover fetches the operating system makes.
  [verification.md, privacy-and-security.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): yes for the certificate
  checks: under the setting the revocation permit is refused, and the
  client uses the bundled roots as it does under `proxy`. A link still
  opens in the browser, and the question before it says that the setting
  does not reach the browser.

- **Q387. May the user confirm a finding in an image kyubi processed?**
  (Raised 2026-12-19 by Fable's second look,
  [HS-17](audits/2026-12-19-fable-second-look/HS-17.md), HS17-3;
  [verification.md §17](verification.md#17-attachment-decisions), AT-6
  and AT-10.) Step 8 of the image pipeline reads "Issue the send permit
  only if that inventory is empty", while privacy-and-security.md's Core
  and shell issues it when the re-parsed inventory is clean "or the user
  explicitly confirmed an item that is not". AT-6 judges a re-encoded or
  stripped image like the user's own file, so a finding in kyubi's own
  output can be confirmed and sent, though it means the strip did not do
  what it claims. Refuse such an item, or ask as for any other? The
  permit would need a fact saying whether the item is kyubi's output.
  Not reachable for a re-encode today; for a strip only where the keep
  lists and the re-parse disagree. [verification.md,
  privacy-and-security.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): refuse it. A finding in
  kyubi's own output means that the cleaning failed, and the message
  says so.

- **Q388. Is a fixture automation session judged over the run, or at
  each request?** (Raised 2026-12-19 by Fable's second look,
  [HS-19](audits/2026-12-19-fable-second-look/HS-19.md), HS19-2;
  [verification.md §19](verification.md#19-data-root-and-the-automation-gate),
  AG-5 and AG-6.) A session "counts as a *fixture* automation session
  only when every account in it is on the harness homeserver"
  (testing-and-automation.md), and a session is the run. `may_reveal`
  reads the accounts held at the request, so a session that held an
  account outside the allowlist counts as a fixture session again once
  that account is removed, while the log ring still holds the records
  logged while it ran (`logs --show` prints them) and the latest
  notification's text stays. An account whose login or restore is in
  flight is not counted yet either. Should a session that ever held such
  an account answer `NotFixtureSession` for the rest of the run?
  [verification.md, testing-and-automation.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): over the run: a session
  that ever held an account outside the harness, or began to sign one
  in, answers `NotFixtureSession` until it ends.

- **Q389. Storage: a registry that does not open under a key that is
  there, and what a finished removal deletes.** (Raised 2026-12-19 by
  Fable's second look,
  [HS-20](audits/2026-12-19-fable-second-look/HS-20.md), HS20-2 and
  HS20-3; [verification.md §20](verification.md#20-storage-decisions).)
  (a) privacy-and-security.md, with D32: "A file that does not open
  under the key is treated as unreadable: the registry is kept untouched
  beside a fresh one"; accounts-and-crypto.md: "a registry that does not
  open under its own key stops startup instead of being replaced". ST-8
  and the shell follow the second. Which stands? The auditor would keep
  the stop and correct the first sentence, since a fresh registry would
  turn any wrong key into an empty account list (HS20-1, Q336 (g)).
  Either way the rule is the core's, with an input for "it did not
  open". (b) Since D110 a finished removal also deletes every rejected
  copy of the session layout, after the registry entry is gone and
  outside the plan; a copy that cannot be deleted stays, and nothing
  reports it. Is clearing the copies a step of the plan, before the
  registry entry? And does "everything kyubi holds for the account"
  reach named layouts under `<config>/layouts/`, which name the
  account's `acct-id` and room IDs in plain text? (2026-12-23: moot,
  since D480 keeps them sealed in the profile's entry of `windows.enc`,
  and an account that leaves the profile is taken out of them at once.)
  [privacy-and-security.md, accounts-and-crypto.md, verification.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (a) startup stops, as
  built. A fresh registry would turn any wrong key into an empty list of
  accounts, so the sentence in privacy-and-security.md is corrected. (b)
  Clearing the rejected copies becomes a step of the plan, before the
  registry entry goes.

- **Q390. Screen capture: a broken settings file, and a failed call.**
  (Raised 2026-12-19 by Fable's second look,
  [HS-23-24](audits/2026-12-19-fable-second-look/HS-23-24.md), HS23-2
  and HS23-3;
  [verification.md §23](verification.md#23-screen-capture-exclusion).)
  (a) "A failed read keeps the window hidden" (privacy-and-security.md),
  but configuration.md drops a layer whose file has a syntax error (at
  startup its scope is empty) or a key whose value fails, and the layers
  below show through. With `privacy.screen_capture.exclude = false` in
  the application file and `true` in a profile file that does not parse,
  the window is open to capture and to Recall, and only a settings
  diagnostic says anything. Is a layer that could not be read a failed
  read for this setting? The same holds of `network.tor.required` (found
  2026-12-21): a requirement in a file that does not parse at the start
  is not seen, and `direct` accounts of its profile connect. So is one
  in a profile directory with two settings files, of which neither is
  used, and one in a base profile that an `extends` chain no longer
  reaches. Recommended: for both, a layer that could not be read counts
  as the safe value. Built that way on 2026-12-22, for every
  security-ordered setting ([D147](architecture.md#decision-records),
  proposed); (a) stays open until the owner confirms it. (b) When
  `SetWindowDisplayAffinity` fails, or GPUI gives no Win32 handle, the
  window stays open to capture behind a status-line notice that the next
  notice replaces, and nothing tries again. A notice that stays, another
  try, or no message content drawn until the call succeeds?
  [verification.md, privacy-and-security.md, configuration.md]

  *Answered by the user, 2026-12-23:* for (a), keep it as built:
  accounts that do not use Tor stay offline until the file is repaired,
  and every other security-ordered setting takes its safest value
  ([D147](architecture.md#decision-records), accepted).

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): for (b): the notice stays
  until a call succeeds, and kyubi tries again whenever the window is
  shown or takes focus. The messages are drawn meanwhile.

- **Q391. Pending invites: dropping a failed one, a retry that shares
  again, and the cause.** (Raised 2026-12-19 by Fable's second look,
  [HS-23-24](audits/2026-12-19-fable-second-look/HS-23-24.md), HS24-1
  and HS24-2;
  [verification.md §24](verification.md#24-pending-invites).) A failed
  invite moves only by the user's two choices, to retry with the history
  share or to invite without it, and nothing drops it. (a) Is there a
  third action that drops a failed invite and sends nothing? (b) When
  the share went through and the server refused the invite (the invitee
  banned or already a member, `M_INVITE_BLOCKED`, the inviter without
  the power level), a retry uploads the bundle and sends it to the
  invitee's devices again before the same refusal, each time (egress
  rows 32 to 35). Does a retry share again when the share is known to
  have gone through? (c) An invite request that timed out after the
  server took it reads as "not sent", though it went out. Is an outcome
  that is not known a third value of `ok`? (d) The design shows the
  failure "with its cause"; the actor keeps `is_ok()` and drops the
  error, so a network failure and a refusal look the same. Should a
  class of cause (transport, a Matrix error code, the crypto store),
  which carries no identifier, be a field of `Outcome` and
  `ReportFailed`? The section's "Built" paragraph says the notice does
  not say which. [verification.md, accounts-and-crypto.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (a) yes, a failed
  invitation can be dropped, which sends nothing. (b) No, keys known to
  have gone through are not shared again. (c) Yes, "not known" is a
  third value, and the text says that the invitation may have arrived.
  (d) Yes, a class of cause that carries no identifier.

- **Q392. May a cross-verification's key query leave when its comparison
  cannot succeed?** (Raised 2026-12-19 by Fable's second look,
  [HS-25](audits/2026-12-19-fable-second-look/HS-25.md), HS25-4;
  [verification.md §25](verification.md#25-verification-actions), KV-9
  to KV-12.) `cross_query_permit` reads the setting alone, so A's key
  query for B leaves, telling A's homeserver that A asks for B, also
  when B's client holds no master key, which `cross_sign_permit` then
  refuses with `NoKey`; each retry is another query. B's held key is
  local and can be read before anything is sent. Should the query permit
  need it, and whatever Q336 (a) adds (B having verified its own
  identity)? Nothing cross-verifies yet. [verification.md,
  accounts-and-crypto.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): no: the query leaves only
  when the other account's own key is held and, as Q336 (a) asks, that
  account has verified its identity.

- **Q393. Which border marks the focused panel?** (Raised 2026-12-20,
  [D116](architecture.md#decision-records).) Today the focused tab
  group's border is the theme's `accent`. With rooms in their own
  colours, the options in [the mockup](design/mockups/workspace.html)
  (`?scene=split&hc=1`) are the accent, a neutral border (light on a
  dark theme, dark on a light one), or the colour of the room the panel
  shows. The room's colour changes as focus moves, so it no longer reads
  as focus, and is unclear for a panel of several tabs; reserving the
  accent's hue out of the palette makes a hole in every theme's wheel.
  The recommendation is neutral, keeping `accent` for chrome that has no
  ID to hash (settings, primary buttons, the navigator's target).
  [ui-and-keyboard.md, design/README.md] *Answered by the user,
  2026-12-20 ([D117](architecture.md#decision-records)):* the colour of
  the room the panel shows, by default; a setting offers the accent or a
  neutral border.

- **Q394. Who turns the palette's expansion on, and where does it run?**
  (Raised 2026-12-20, [D116](architecture.md#decision-records).) (a)
  Should expanding a theme's anchors be the theme's setting, the user's,
  or both? The recommendation is both: the theme bounds it (whether it
  may expand at all, how far from the anchors' lightness and chroma a
  colour may lie, the minimum distance, which the mockup lets one try at
  0.025 to 0.09 with `&palette=max&gap=`), and the user chooses within
  that, on by default where the theme allows, as with a theme's type
  sizes. (b) The expansion needs OKLab, with cube roots in floating
  point, which no exception class covers (EX-1 is pixel geometry), so
  where does it run? Either the shell expands at load and the core
  checks the result (contrast by BC-1 as now, and the minimum distance,
  which in integers needs an integer cube root in Verus), or the core
  expands in integers over a perceptual proxy, or a build-time tool
  writes the list into the theme, which loses the user's choice. Nothing
  reads theme files yet. [verification.md, ui-and-keyboard.md,
  design/README.md] *Answered by the user, 2026-12-20
  ([D117](architecture.md#decision-records)):* (a) both, as recommended,
  with a gap of 0.04 in the built-in themes. (b) was left to the build:
  the core expands in integers (proposed in D117).

- **Q395. Which chord sends as another account in the `kyubi` preset?**
  (Raised 2026-12-20, [D119](architecture.md#decision-records).) The
  composer's table plans `secondary-shift-a` in `Composer` for send as
  (`composer::SwitchAccount`, not built). D119 gives `secondary-shift-a`
  to the account manager, everywhere and in text too, so in `kyubi` the
  composer's binding, deeper, would take the chord from the account
  manager wherever the composer has focus. Give send as another chord in
  `kyubi` (the recommendation: one that D119 leaves free, such as
  `secondary-shift-s`, the account's "send as"), keep
  `secondary-shift-a` for it in the composer alone, or give the account
  manager another chord? [ui-and-keyboard.md, accounts-and-crypto.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): a chord of its own, since
  `secondary-shift-a` belongs to the account manager. The proposed
  `secondary-shift-s` has opened the profile switcher since, so the
  chord is picked among the free ones when "send as" is built; until
  then the palette has it.

- **Q396. Five readings of the identity colours' core.** (Raised
  2026-12-20 by the verus-specifier,
  [verification.md §42](verification.md#42-user-colours) and
  [§47](verification.md#47-palette-expansion).) The frozen spec chose
  each of these where D116, D117 and the mockup do not decide. (a) How
  much of an ID's digest the seed carries: four bits each of relative
  lightness and chroma beside the hue's whole degree, 92,160 values
  (about 16.5 bits) where D106's seed had 360 (about 8.5); the mockup
  takes a byte each, 23.6 million values. More levels place a seed more
  finely between a hue's few lightnesses and chromas; the recommendation
  is four bits each, as specified. (b) The contrast floor of an added
  colour: on each of the four surfaces, the least contrast any anchor
  has there (the mockup's floor, which it takes on the background only).
  An added colour is then never below the theme's worst anchor, and is
  held to 4.5:1 only where every anchor reaches it. The alternative is a
  fixed floor of 4.5:1 for text on every surface. The recommendation is
  the anchors' floor, as specified, with the test of `hashed_colors` at
  4.5:1 covering the anchors. (c) A cap of 512 colours on an expanded
  palette, so that a theme with wide bands and a tiny gap cannot make
  loading slow; the mockup has none, and its themes stay under 250 at a
  gap of 0.025. The recommendation is the cap. (d) When the focused tab
  group has a frame (UC-12): the spec follows the built shell, which
  frames it only in a centre of two or more groups, so a lone centre
  group and a group in a dock have none, where the proposed
  [Focus rules](ui-and-keyboard.md#focus-rules) frame the focused group
  always. The spec keeps the built rule, since D117 changed the frame's
  colour and not when it shows; the owner decides whether a lone centre
  group and focus in a dock get a frame. (e) Anchors closer than the
  gap: `expand_palette` keeps a theme's anchors as they are and holds
  only the added colours to the gap, so D117's "every pair is at least
  the gap apart" fails where two anchors are closer: `kyubi-light`'s
  `#3B6E09` and `#12702A` are 0.0299 apart, under the gap of 0.04 (found
  by the verus-auditor, 2026-12-20). The alternatives are to change
  those anchors in the theme or to read D117's rule as binding the added
  colours only; the recommendation is the latter, as specified, with the
  theme's anchors left to its author. [verification.md, architecture.md
  D116 and D117] *Answered by the user, 2026-12-20
  ([D120](architecture.md#decision-records)):* (a) the seed's width is
  no privacy boundary, since the seed stays in the process and only the
  palette colour drawn shows; it takes the digest bits the rule needs,
  with the hue exactly as today, so four bits each as specified. (b)
  each surface's weakest anchor. (c) the cap of 512 stays. (d) the built
  rule for now: no frame on a lone centre group or in a dock. (e)
  anchors are always kept, and the gap binds the added colours.

- **Q397. How are identifiers with characters outside ASCII shown?**
  (Raised 2026-12-20, [D123](architecture.md#decision-records).) The
  monospace face tells look-alikes apart only within one script. The
  spec (v1.17, Appendices, Identifier Grammar, read 2026-12-20) limits a
  user ID's localpart to `a-z`, `0-9` and `.`, `_`, `=`, `-`, `/`, `+`,
  and a server name to ASCII, but clients must still accept historical
  user IDs whose localparts hold any Unicode but `:` and NUL, and a room
  alias's localpart may hold any Unicode but those two. So
  `#rооm:server` with Cyrillic `о` draws as `#room:server` in any face.
  Should kyubi mark an identifier that holds characters outside
  printable ASCII (a badge, or the characters in another colour), show
  those characters escaped (as `\u{43e}`, or the spec's `=d0=be`
  mapping), or both? The recommendation is to draw such characters
  escaped in the monospace face, with a tooltip that says the identifier
  holds characters outside ASCII, as browsers show a mixed-script domain
  as punycode; the escape is drawn text only (D92). [architecture.md
  D123, design-language.md] *Answered by the user, 2026-12-20
  ([D124](architecture.md#decision-records)):* yes: each character
  outside ASCII is drawn escaped, as `U+` and its code point, in the
  monospace face, with a tooltip that shows the original; ASCII
  characters stay as they are. The rule is decided in the verified core
  ([verification.md §48](verification.md#48-identifier-escapes)).

- **Q398. Are ASCII control characters in an identifier escaped too?**
  (Raised 2026-12-20, [D124](architecture.md#decision-records).) D124
  escapes only characters above U+007F, as the owner asked, and draws
  ASCII as it is. A room alias's localpart may hold any character but
  `:` and NUL (spec v1.17, Appendices, Identifier Grammar, read
  2026-12-20), so it may hold a tab, a line feed, an escape or U+007F,
  which draw as nothing or as a gap and so hide part of the alias.
  Should U+0001 to U+001F and U+007F be drawn escaped the same way? The
  recommendation is yes: they are as invisible as a look-alike, and the
  core's rule would change in one comparison. [architecture.md D124]
  *Answered by the user, 2026-12-21
  ([D130](architecture.md#decision-records)):* yes: U+0000 to U+001F and
  U+007F are drawn escaped like the characters above U+007F; the drawn
  text is printable ASCII only, each escape reads back, and printable
  ASCII is drawn unchanged
  ([verification.md §48](verification.md#48-identifier-escapes)).

- **Q399. What does an identifier's tooltip show of an invisible
  character?** (Raised 2026-12-20 by the verus-auditor's audit of
  component 48, [D124](architecture.md#decision-records).) D124's
  tooltip shows an escaped identifier as written. Of a format character
  (a zero-width joiner, U+200B), a bidirectional control (U+202E, which
  can also reorder the tooltip's own text) or a lone combining mark, the
  original shows nothing useful, or misleads. Should the tooltip's "as
  written" line draw such characters by their escape, or isolate the
  identifier's direction, or leave them as they are? The recommendation
  is to isolate the line's direction and keep the characters, since the
  line above it already names each by its escape.
  [verification.md §48](verification.md#48-identifier-escapes) *Answered
  by the user, 2026-12-21 ([D130](architecture.md#decision-records)):*
  neither: the tooltip names each escaped character once, by its escape
  and its Unicode name (`U+200B ZERO WIDTH SPACE`,
  `U+0009 CHARACTER TABULATION`; a control by its alias), and no longer
  writes the identifier out.

- **Q400. Is a space in an identifier marked?** (Raised 2026-12-21 by
  the verus-auditor's audit of component 48,
  [D130](architecture.md#decision-records).) D130 draws printable ASCII,
  U+0020 to U+007E, as it is, so a space in an identifier draws as a
  gap. A room alias's or room ID's localpart, and a historical user
  ID's, may hold one (spec v1.17, Appendices), and `#a b:example.org`
  then reads like `#a` beside `b:example.org`; where a text wraps, the
  identifier stays whole (D130), but the gap still looks like the end of
  a word. Should a space inside an identifier be escaped as `U+0020`, or
  marked another way (a visible-space glyph such as `␣`, or the tint
  alone)? The recommendation is to escape it as the controls are: the
  drawn text then holds no gap, the tooltip names it, and the core's
  rule changes in one comparison.
  [verification.md §48](verification.md#48-identifier-escapes)

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): escape it, as recommended,
  so that the drawn identifier holds no gap.

- **Q402. What is the broadcast command called?** (Raised 2026-12-21,
  [plans/multi-room-send.md](plans/multi-room-send.md).) `/broadcast` or
  `/announce`, or another; `kyubi-core::announce` already names the
  screen reader's announcer. *Answered by the user, 2026-12-21
  ([D132](architecture.md#decision-records)):* `/broadcast`.

- **Q403. May a broadcast skip the picker?** (Raised 2026-12-21,
  [plans/multi-room-send.md](plans/multi-room-send.md).) The
  recommendation was no. *Answered by the user, 2026-12-21
  ([D132](architecture.md#decision-records)):* flags may skip it
  (`--group`, `--shown`, `--open`, which fit the words
  [Q346](#for-the-user) settled on 2026-12-23), but not the confirmation
  for more than one account unless that is turned off.

- **Q404. What starts checked in the broadcast picker?** (Raised
  2026-12-21, [plans/multi-room-send.md](plans/multi-room-send.md).) The
  composer's own room, or a relation. *Answered by the user, 2026-12-21
  ([D132](architecture.md#decision-records)):* the composer's own room,
  or in a thread panel its thread.

- **Q405. How is a broadcast through several accounts confirmed?**
  (Raised 2026-12-21,
  [plans/multi-room-send.md](plans/multi-room-send.md).) *Answered by
  the user, 2026-12-21 ([D132](architecture.md#decision-records)):* a
  dialog that warns, explains the privacy risk and asks to confirm or
  cancel, on by default (`writing.several_rooms.confirm_accounts`). A
  count of rooms through one account does not ask.

- **Q406. May one room receive a broadcast through two accounts?**
  (Raised 2026-12-21,
  [plans/multi-room-send.md](plans/multi-room-send.md).) *Answered by
  the user, 2026-12-21 ([D132](architecture.md#decision-records)):* no,
  it is redundant: in the picker, checking a room through another
  account moves it there; with a flag, the composer's account is kept
  when it is one of them, and otherwise the first in the rail's order.

- **Q407. What happens to mentions in a broadcast?** (Raised 2026-12-21,
  [plans/multi-room-send.md](plans/multi-room-send.md).) The
  recommendation was plain text in the first version. *Answered by the
  user, 2026-12-21 ([D132](architecture.md#decision-records)):* mentions
  stay mentions, and `@room` too, in every target; push rules notify
  only members. Built on 2026-12-23 (D236).

- **Q408. How far apart do a broadcast's accounts send?** (Raised
  2026-12-21, [plans/multi-room-send.md](plans/multi-room-send.md); D11,
  [Q378](#for-the-user).) *Answered by the user, 2026-12-21
  ([D132](architecture.md#decision-records)):* no delay, since the same
  text correlates the accounts without any timing analysis. Within an
  account the rooms still go one at a time, for the rate limit.

- **Q409. What does a thread panel count as in a broadcast?** (Raised
  2026-12-21, [plans/multi-room-send.md](plans/multi-room-send.md).)
  *Answered by the user, 2026-12-21
  ([D132](architecture.md#decision-records)):* an open thread is
  offered: a target of its own, sent as a thread reply.

- **Q410. May a broadcast carry an attachment?** (Raised 2026-12-21,
  [plans/multi-room-send.md](plans/multi-room-send.md).) The
  recommendation was text only at first. *Answered by the user,
  2026-12-21 ([D132](architecture.md#decision-records)):* attachments
  broadcast as text does: processed and reviewed once, uploaded by each
  target's account. Polls stay out.

- **Q411. Is a reaction key drawn as emoji even without `U+FE0F`?**
  (Raised 2026-12-21, [D133](architecture.md#decision-records).) D133
  follows Unicode: a heart sent as bare `U+2764`, with no variation
  selector, has text presentation and is drawn in the text face, as a
  monochrome heart. A reaction key is almost always meant as an emoji,
  and a client that sends one without the selector would show a symbol
  in kyubi. Should a reaction key that is one grapheme cluster whose
  first character has `Emoji=Yes`, and no `U+FE0E`, be drawn as emoji?
  The recommendation is yes for reaction keys only, and only for a first
  character outside ASCII (so `1`, `#` and `*` stay text), with
  Unicode's rule everywhere else.
  [verification.md §50](verification.md#50-emoji-presentation) *Answered
  by the user, 2026-12-21 ([D133](architecture.md#decision-records)):*
  yes: in a reaction key, a cluster led by an `Emoji=Yes` character
  outside ASCII and not followed by `U+FE0E` is drawn as emoji, decided
  in the verified core (EP-8).

- **Q860. How large may a text file be to be shown?** (Raised 2026-12-23
  with [D570](architecture.md#decision-records), as
  [Q355](#for-the-user) asks it for images.) The card in the timeline
  loads by itself a file whose event declares at most 256 KiB, and never
  one whose event declares no size; the viewer fetches up to 4 MiB, and
  a larger file is only saved. The sizes are the sender's statements,
  and a download cannot be stopped at a limit yet, so a sender who
  declares a small size can make kyubi download a large file without a
  click, where `privacy.media.autoload` allows the preview; kyubi
  refuses the body before it decodes it.
  *Built so, and changed if answered otherwise:* another value changes
  the two constants of `kyubi-core::text_file` and its lemma in values.
  Are these the values? [verification.md, §124]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the sizes stay, 256 KiB
  and 4 MiB.

  *Answered 2027-01-01* ([D1202](architecture.md#decision-records)):
  they are the defaults of two settings.

- **Q861. Are the joiners and the variation selectors named in a text
  file?** (Raised 2026-12-23 with the specification of
  [D570](architecture.md#decision-records).) A text file names what
  cannot be seen, `[U+202E]`, so that it cannot read otherwise than it
  is. Left out are ZWNJ and ZWJ (U+200C, U+200D), which Persian and many
  emoji are written with, and the variation selectors (U+180B to U+180D,
  U+180F, U+FE00 to U+FE0F, U+E0100 to U+E01EF), which emoji and the
  characters of some Japanese names are. The worm GlassWorm hid its code
  in published VS Code extensions that way in October 2025, in runs of
  U+E0100 to U+E01EF, which editors drew as nothing
  ([Snyk](https://snyk.io/articles/defending-against-glassworm/), read
  2026-12-23). *Built as (b), and changed if answered otherwise* (the
  choice of the session that builds D570, after the audit of the
  specification, 2026-12-23): (a) none of them is named. Or (b) each is
  drawn only where writing uses it, and named elsewhere. A joiner is
  drawn after a character from U+0600 on that is no joiner, so not
  between Latin letters. A variation selector is drawn after a character
  outside ASCII that is neither a selector nor a joiner, and U+FE0F in
  the keycaps too (`1`, U+FE0F, U+20E3). A hidden run is seen, and
  Persian, emoji and names stay as they are; a single selector after
  each of many Chinese characters or emoji stays hidden. Or (c) all are
  named. Recommended: (b). [verification.md, §124]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (b), as built.

- **Q420. How are one room's settings stored?** (Raised 2026-12-21,
  [plans/settings-scopes.md](plans/settings-scopes.md#options).) Sealed
  values with presets added later, sealed values only, presets only with
  a generated one per room, or room IDs in plain text as D32 has them?
  *Answered by the user, 2026-12-21
  ([D146](architecture.md#decision-records)):* sealed values, with
  presets added later.

- **Q421. Does the application layer stay beneath the profiles?**
  (Raised 2026-12-21,
  [plans/settings-scopes.md](plans/settings-scopes.md#all-profiles-and-the-profile).)
  Keep it as "All profiles", or make the `default` profile the base of
  every other? Edits go to the window's profile either way. *Answered by
  the user, 2026-12-21 ([D145](architecture.md#decision-records)):* keep
  "All profiles".

- **Q422. Which text editing of room settings remains?** (Raised
  2026-12-21, [D146](architecture.md#decision-records).) The sealed file
  cannot be opened in a text editor. Recommended: "Copy as TOML" and
  "Paste settings" on a room, and an export and import of all of an
  account's rooms, to a file the user names, with a warning that it
  holds room IDs. The alternatives are a text view of the whole sealed
  file inside the app, or nothing.
  [plans/settings-scopes.md](plans/settings-scopes.md) *Answered by the
  user, 2026-12-23 ([D622](architecture.md#decision-records)):* one
  account, room or space at a time, in the user's own editor, through a
  temporary file that names nobody and keeps comments and formatting.

- **Q423. What happens to a room's settings when the room is upgraded?**
  (Raised 2026-12-21, [D146](architecture.md#decision-records).) An
  upgrade gives the room a new ID, and a room admin decides it.
  Recommended: values stricter than the new room would otherwise get
  carry over at once, as do settings without a safety order; looser
  ones, such as public receipts, are offered in one prompt and never
  carried over silently.
  [plans/settings-scopes.md](plans/settings-scopes.md)

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): as recommended: stricter
  values and those without an order carry over at once, and looser ones
  are offered in one question.

- **Q425. A room's or space's pinned parent that cannot be read.**
  (Raised 2026-12-22 by the specification of SR-23,
  [D147](architecture.md#decision-records).) A table's `settings_parent`
  brings in the layers of the space it names. When the key is given
  twice or is not a string, the pin is lost, and the spaces it would
  have brought may have held the stricter values, as a lost `extends`
  loses a base profile;
  [configuration.md's table](configuration.md#what-cannot-be-read) names
  only the latter. A space layer cannot stand in, because the core
  refuses one whose space is not in the chain. Recommended: the table
  that holds the pin counts as unreadable, so it holds the safest value
  of every security-ordered setting it may set. It applies after every
  space the pin could have brought, so nothing lost there can have been
  safer. That reason fails for a security-ordered setting whose max
  scope is `space`, which a room's table may not set; none is
  registered, and a registry test keeps it so.
  (`interface.navigator.sort`, whose max scope is `space` since
  [D450](architecture.md#decision-records), has no such order: a lost
  value of it makes nothing less safe.) Being built as recommended since
  2026-12-22. [configuration.md, verification.md]

  *Answered by the user, 2026-12-23:* the same holds for one room or
  space, as part of the answer to Q390
  ([D147](architecture.md#decision-records), accepted).

- **Q440. An agent and the unredacted log copy.** Since
  [D155](architecture.md#decision-records) the ring holds the log's
  values in the clear. In a development build on real accounts,
  `kyubi-ctl` never prints one, but `kyubi-ctl do log::CopySelected`
  puts them on the clipboard, which an agent can read, as
  `accounts::CopyText` already does with messages; and a snapshot of a
  table sorted by details or account shows the order of values it does
  not show. Should copies of the user's data be refused to `do` and
  `keys` outside a fixture session, and the order kept back there?
  Recommended: refuse both kinds of copy, and leave the order, which
  tells little. [privacy-and-security.md, testing-and-automation.md]
  *Answered by the user, 2026-12-22
  ([D156](architecture.md#decision-records)):* refuse both, the log's
  copies and a message's. The order of the rows stays as it is. The
  question overstated the case: the endpoint starts only on a root whose
  accounts are all the harness's (AG-1, AG-2), so no such session on
  real accounts can be started, and the refusal is a second lock.

- **Q445. Does a drop on the edge of a dock's group still split the
  dock?** (Raised 2026-12-21, [D160](architecture.md#decision-records).)
  The keys no longer split a dock, but a panel dropped on the edge of a
  group in the right or the bottom dock still makes a second group
  there, which is how two lists share a side of the window. Should that
  stay, or should every drop on a dock join it as a tab? The
  recommendation is to keep it: a drop is aimed and shows the area it
  will take, unlike a key pressed in the wrong place.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): it stays. The drop is
  aimed and shows the area it will take.

- **Q460. Does the navigator's Rooms tab still list direct messages?**
  (Raised 2026-12-21, [D176](architecture.md#decision-records).) Since
  direct messages have a tab of their own, the tab of rooms outside
  spaces leaves them out, so no room outside a space is on both pinned
  tabs. The other way would keep that tab complete, and show such a room
  twice. [verification.md §14](verification.md#14-room-list), RL-11.
  *Answered by the user, 2026-12-22:* it leaves them out, as built
  (approved with the landing).

- **Q461. Which settings file do the navigator's buttons write?**
  (Raised 2026-12-21, [D175](architecture.md#decision-records).) The
  buttons for the order and the rows write the setting where it is set
  now, the account's file first, and otherwise the file of the account's
  profile, so a change shows for every account of the profile. The
  alternative is always the account's file, so each account keeps its
  own. [verification.md §70](verification.md#70-room-order), RO-8. A
  profile may extend another. As built, a value the base profile sets
  counts as not set: the change goes to the account's own profile and
  stands over the base's there, and the base's file is never written.
  Recommended, since writing the base would change every profile that
  extends it. The price is that a later change of the base no longer
  shows in that profile until the setting is reset there.
  *Answered by the user, 2026-12-22:* the profile's file, unless the
  account's own sets the value, as built (approved with the landing).
  What was asked did not mention a profile that extends another, so that
  part stays a recommendation.

- **Q500. Where a click leaves the keyboard, and what keeps a preview.**
  (Raised 2026-12-22, [D200](architecture.md#decision-records).) Under
  [D99](architecture.md#decision-records) a click on a room left the
  keyboard in the navigator, a click on a message moves it to the
  timeline's rows, where bare keys act (in the `kyubi` preset, `h`, `l`
  and `d` each send a reaction), and a draft or a sent message turns a
  preview into a kept tab. Should a click on either leave the keyboard
  in the composer, and should writing stop keeping a preview?
  *Answered by the user, 2026-12-22:* D99's rules stay, with one change:
  a click on a room in the navigator focuses that room's composer. A
  click on a message still goes to the rows, and writing still keeps a
  preview. Recorded in D200. *Added by the user, 2026-12-25*
  ([D960](architecture.md#decision-records)): a setting with which
  writing does not keep a preview, off by default.

- **Q501. Are the gaps for mouse-only use part of M6?** (Raised
  2026-12-22, [D200](architecture.md#decision-records).) M6 is the first
  usable release, and its list was written before D200. Recommended:
  yes, the items "One place that a click opens into" and "What the mouse
  cannot do yet" in [TODO.md](../TODO.md), since a newcomer meets each
  of them in the first minutes. *Working choice, 2026-12-22:* yes, as
  recommended, picked by an agent while both are being built. The user
  has not answered and may still take them out. [milestones.md]

  *Answered by the user, 2026-12-23*
  ([D820](architecture.md#decision-records)): yes.

- **Q480. Does the account's own image stay shown once it is sent?**
  (Raised 2026-12-21 by the second audit of the image previews' spec,
  numbered past those in use on other branches.) An upload still being
  sent is previewed from the account's own media store, without a click
  and whatever `privacy.media.autoload` says, up to 64 MiB (PI-8,
  [verification.md §82](verification.md#82-image-previews)). Once it is
  sent it follows the rules of any image. So the user's own preview of
  more than 8 MiB in an encrypted room, or any under `never`, is shown
  while it is being sent and then goes back to waiting for a click.
  Choose: (a) that is wanted, one rule for every image that is sent,
  which is what the frozen spec gives; or (b) an image this account sent
  stays shown while the account's own store still holds it, under the
  same 64 MiB, and follows the rules of any image once the store has
  dropped it or on another device. The recommendation is (b): the bytes
  are on the machine and the user chose them, so showing them sends no
  request and tells nobody anything, and a preview that vanishes when
  its message is sent looks like a failure. (b) needs a new fact in
  `preview_fetch`'s input and a change of PI-8.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (b): the account's own
  image stays shown while its own store holds it, up to 64 MiB. Showing
  it sends nothing.

- **Q481. Two own accounts that show one room fetch its images
  together.** (Raised 2026-12-22 by the review of the image previews.)
  When two accounts' panels show the same room, each account fetches a
  new image within the same second, after a random wait of up to a
  second of its own, as avatars do
  ([ui-and-keyboard.md](ui-and-keyboard.md#image-previews)). Images come
  far more often than avatars change, so a server that has both accounts
  could link them by it. [D11](architecture.md#decision-records) speaks
  of actions of the user on several accounts, and not of this. Choose:
  (a) leave it, as for avatars; or (b) load by itself only in the
  focused panel's account, the other waiting until its panel is focused.
  The recommendation is (a) while two accounts in one room already show
  themselves by reading it at the same time.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (b), the more private one,
  against the recommendation above. An image loads by itself only for
  the account whose panel has the focus; the other account waits until
  its panel is focused. A click still loads it at once. Avatars stay as
  they are.

- **Q482. An image that is not encrypted in an encrypted room.** (Raised
  2026-12-21, numbered past those in use on other branches.) An
  encrypted message can name its image by a plain `url`. The homeserver
  can then read the image and swap its bytes, and kyubi would draw them
  as part of an encrypted message. For that reason a plain *thumbnail*
  of an encrypted image is never used (PI-2,
  [verification.md §82](verification.md#82-image-previews)), but for a
  plain image there is no better file. Choose: (a) preview it like any
  other plain image, with a mark that says it is not encrypted; (b) the
  same without a mark, which is what the frozen spec gives by itself; or
  (c) wait for a click. The recommendation is (a), which leaves the spec
  as it is and is the shell's to draw; (c) needs a new input to
  `preview_fetch`.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (a): the image is shown
  with a mark that says it is not encrypted.

- **Q980. A setting not to ask for replied-to messages.** Since D690
  Kyubi asks the account's own homeserver for the message that a reply
  on screen answers, when this device does not have it. That tells the
  homeserver, and nobody else, that the reply was on screen at about
  that time. Loading a page of messages does not say which of them were
  looked at; the read receipt says it for a room's newest message, also
  when it is private. Should there be a setting that leaves such a quote
  at "not loaded" until one presses a button? Recommended: no setting
  until somebody asks for one, since the homeserver already learns which
  rooms are open and what is read to the end. Built without it.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): no setting until somebody
  asks for one.

- **Q470. A line above the unread messages.** matrix-sdk-ui can put a
  read marker among a timeline's rows, and since D185 it does, because
  one switch turns on both it and the receipts. It stands after the
  event `m.fully_read` names, or, where the account has none, after the
  account's own receipt when the timeline opened (matrix-sdk-ui 0.20.1,
  `TimelineController::replace_with_initial_remote_events`). Kyubi sends
  read receipts and never `m.fully_read`, so the line would stay where
  another client left it. It is drawn as nothing for now. Should kyubi
  send `m.fully_read` with its receipts (account data only this account
  sees, and one more request to its own homeserver), and draw the line?
  Or should it draw a line of its own from where its receipt stood when
  the room was opened, and send nothing? Recommended: the second, which
  adds nothing to the wire. *Built in part, 2026-12-22:* `g u` jumps to
  the first message after where the receipt stood when the room last
  came into focus, and sends nothing. *Answered 2026-12-23* by the
  owner's request that rooms open at the unread mark, read as the
  recommendation: a line of kyubi's own, from where its receipt stood,
  and nothing sent ([D520](architecture.md#decision-records)).
  [ui-and-keyboard.md, The timeline]

- **Q740. Blocking one device of a person.** Other clients can keep a
  single device of a person from reading what one sends. matrix-sdk
  0.20.1 has a local block for it (`LocalTrust::BlackListed`), and
  honours it under `security.encryption.send_to` = `all-devices` and
  `verified-devices`, but its `IdentityBasedStrategy`, which kyubi's
  default `cross-signed-devices` is, looks only at whether the owner
  signed the device, and shares the keys with a blocked one all the same
  (`share_strategy.rs`, read 2026-12-22). So the person panel (D440)
  shows which devices get the account's keys and offers no block.
  Choose: (a) wait, and ask matrix-sdk to honour the block there; (b)
  offer it only where `send_to` is one of the other two values, and say
  why it is missing otherwise; or (c) patch matrix-sdk (a
  `[patch.crates-io]` entry, which needs a D-record). The recommendation
  is (a), and (b) if it takes long: a button that promises to stop a
  device from reading must always do so. [accounts-and-crypto.md,
  ui-and-keyboard.md] *Answered 2026-12-23 by the owner and
  [D444](architecture.md#decision-records):* (c), the button is built
  and matrix-sdk-crypto is patched so that a block holds under every
  value.

- **Q620. What does kyubi do about poll events it cannot read?** A
  poll's back-fill may meet events that do not decrypt, and one of them
  may be a vote or the poll's end. Today the back-fill counts as
  complete, so a tally can miss votes, and a second vote of the user can
  miss an answer they gave from another device, without a word. Should
  the poll say that some of its events could not be read, and should a
  vote then ask first? Leaning: say it beside the tally, and ask only
  where the unread event is the user's own. Beside it: a poll that only
  another own account's keys decrypt shows its text and takes no vote.
  Should it take one, asking first as a reply does (D80)? Raised
  2026-12-22 from the audit's P-7. [features-and-mscs.md, Polls]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): the poll says beside the
  tally that some of its events could not be read. A vote asks first
  only where the unread event is the user's own. A poll that only
  another account's keys decrypt takes a vote after the question a reply
  asks (D80).

- **Q621. Should a send wait as long as the server asks?** After a
  recoverable send error the actor waits D320's own delay, 1–2 s at
  first and 30–60 s at most, whatever the server said. A rate-limited
  server names a wait (`retry_after`), which the SDK's error carries.
  Honouring it is kinder to the server, but it is the server's value:
  without a cap it could hold a message back as long as it likes. The
  count of failures is also one for the whole account, so a room whose
  server limits it is tried again after 1–2 s for as long as another
  room's sends go through. Leaning: the longer of the two waits, capped
  at 60 s. Raised 2026-12-22 by the specification of component 99.
  [architecture.md, D320]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): yes, the longer of the two
  waits, 60 seconds at most.

- **Q730. Should the inbox remember messages over a restart?** (Raised
  2026-12-22 with [D430](architecture.md#decision-records).) The inbox
  keeps what notified in memory only, so after a restart a room that was
  unread shows its count and its latest message, not each mention.
  Keeping them would mean one more sealed value in each account's store,
  holding message text or the event's place. Recommended: leave it in
  memory, and look for the mentions of an unread room in the event cache
  instead, which already holds them. [ui-and-keyboard.md] *Answered
  2026-12-23 by [D433 and D434](architecture.md#decision-records), for
  the owner's wish that the inbox lists the messages and not just the
  rooms:* nothing is kept, and after a start the messages that wait are
  looked up in the event cache, and where it does not reach back to the
  account's receipt, on the homeserver.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): in memory only, as
  recommended.

- **Q412. Which profile does launch start?** (Raised 2026-12-21,
  [plans/profile-switcher.md](plans/profile-switcher.md).) Under D134
  launch activates one profile. Always the one last shown, or also a
  setting naming a fixed profile or asking before anything connects?
  *Proposed 2026-12-22 ([D241](architecture.md#decision-records)):*
  `kyubi --profile`, then `general.start.profile`, `last` by default.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): as proposed there
  ([D241](architecture.md#decision-records)): the profile shown last,
  unless a setting or the command line names one.

- **Q413. Are delays within a profile on by default?** (Raised
  2026-12-21, plans/profile-switcher.md.)
  *Answered by the owner, 2026-12-22:* off, and an opt-in for a profile
  or for one account ([D134](architecture.md#decision-records)).

- **Q414. How does quitting stop several active profiles?** (Raised
  2026-12-21, plans/profile-switcher.md.) Stopping every active profile
  in one instant lines them up at every quit.
  *Proposed 2026-12-22 (D134):* the window closes at once and the
  process stops the profiles one at a time, with random gaps within a
  bounded total, before it exits. An OS shutdown or a killed process
  stops all at once either way. Is a total of ten seconds right? *Noted
  2026-12-22 ([verification.md](verification.md#92-profiles), PF-10):*
  each profile's place is drawn by itself, so two profiles stop in the
  same millisecond once in about 10,000 quits of ten seconds.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): as proposed there: one
  profile at a time with random gaps, ten seconds at most in all.

- **Q415. Two active profiles that share an address.** (Raised
  2026-12-21, plans/profile-switcher.md.) Accounts of two profiles that
  reach their homeservers from the same address (both `direct`, or one
  proxy) are linked by it whatever the timing.
  *Proposed 2026-12-22 (D134):* kyubi says so when a profile is
  activated beside an active one it shares a route with, and refuses
  nothing.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): as proposed there: kyubi
  says so and refuses nothing.

- **Q416. What is "most recently activated"?** (Raised 2026-12-21,
  plans/profile-switcher.md.) *Proposed 2026-12-22 (D241):* the profile
  last shown, since it is the one the user left the app in, not the one
  last activated from inactive.

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): as proposed there: the
  profile shown last.

- **Q640. Does a mention get through a timed mute or quiet hours?**
  (Raised 2026-12-22 with
  [D340 and D341](architecture.md#decision-records), which an agent
  proposed.) As built, nothing does: a room muted for an hour is silent
  for an hour, and a mention only shows in the room's own unread marks.
  Other clients differ: a muted Discord channel still marks a mention.
  The other reading is a setting, `notifications.mentions_break_quiet`,
  off by default. Recommended: leave it as built until it is missed.
  [accounts-and-crypto.md] *Answered by the owner, 2026-12-23:* no, and
  no setting for it. The levels of
  [D500](architecture.md#decision-records) cover the wish: a mute, timed
  or not, is silent for mentions too, and who wants them chooses
  "Mentions and keywords".

- **Q790. Do direct messages notify of everything by default?** (Raised
  2026-12-23 with [D500](architecture.md#decision-records).) The owner
  asked for one level for every room, "Mentions and keywords" where
  nothing is set. Taken word for word, a direct message would then not
  notify unless it names the user. As built, direct rooms have a default
  of their own, `notifications.messages.direct_level`, set to "All
  messages"; set to `same`, they follow the one level. The price: a
  space whose level is "Mute" does not mute its direct messages. An
  account's does ([D504](architecture.md#decision-records)).
  Recommended: keep it. [configuration.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): keep it.

- **Q791. Should a room's level reach the user's other clients?**
  (Raised 2026-12-23 with [D500](architecture.md#decision-records).) As
  built, a level holds in kyubi alone and the homeserver is told
  nothing. Kyubi could also write a room's own level as a push rule, so
  that a phone follows it. The homeserver then learns it, a space's or a
  profile's level still would not reach the phone, and two places could
  disagree. Recommended: leave it until it is missed.
  [accounts-and-crypto.md]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): levels stay in kyubi, and
  the homeserver is told nothing.

- **Q580. Does an invitation raise a notification?** (Raised 2026-12-22
  with [D280](architecture.md#decision-records).) The core's NT-14
  reports none, so an invitation is seen only in the navigator, where
  its row and the Rooms tab are marked. Notifying would tell the user at
  once; it would also let any stranger put a banner on the screen, with
  a room name of their choosing. **Recommended:** notify without the
  room's or the inviter's name ("New invitation"), once per account and
  not again until the user has looked, and only where the account's
  notifications are on. Not built until answered.

- **Q630. A media preview setting that could not be read.** (Raised
  2026-12-22 by the repair of SR-19.) The specification says that a
  value a client does not recognise counts as `off`, and that an absent
  one passes to the global event and then to `on`. It does not speak of
  an event the client asked its store for and got an error, or whose
  content is no JSON object. The nearest it says is "Where room account
  data is not available to the client, such as for rooms the user has
  been invited to but has not joined, clients MUST use the global
  account data event alone"
  ([spec main](https://github.com/matrix-org/matrix-spec/blob/main/content/client-server-api/modules/media_preview_config.md),
  read 2026-12-22), which can be read as (b) for the room's event alone.
  Choose: (a) such an event counts as `off` for the setting, so nothing
  loads by itself until it can be read, which is what SR-19 gives
  ([verification.md §2](verification.md#2-settings-resolver)); or (b) it
  counts as absent. The recommendation is (a): the user may have turned
  previews off in the event that failed, and a click still loads the
  image. [configuration.md, m.media_preview_config]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (a): it counts as `off`,
  and a click still loads the image.

- **Q690. A keyring that forgets.** (Raised 2026-12-22 with
  [D392](architecture.md#decision-records).) Kyubi asks for a passphrase
  only where no keyring opens. On a live system such as Tails a Secret
  Service may well open and lose its keys at shutdown, unless the user
  made it persistent *[inferred, not tried]*. Kyubi would then store its
  keys there, and find accounts and no keys at the next start: the
  registry is set aside and the user signs in again (ST-8). Should kyubi
  offer the passphrase there, and how would it know such a system: from
  the user, who turns `security.lock.key_storage` to `passphrase`, or by
  itself? **Recommended:** from the user, once that setting is built
  ([the plan](plans/on-device-data-security.md)), with a line in the
  documentation; a guess about the system would be wrong on the next
  one. Someone with Tails should first try what happens.

- **Q870. Should kyubi download the account's own pictures to check them
  for metadata?** (Raised 2026-12-23 with
  [D581](architecture.md#decision-records).) The timeline mostly has a
  thumbnail, which carries none. (a) Yes, once each, slowly and up to 8
  MiB: the warning then reaches photos sent from other clients, and the
  homeserver sees whole files fetched that were only drawn small, which
  can help it to recognise kyubi. (b) No, look only at files that are
  here anyway: nothing more is seen, and most such photos are never
  checked. *Answered by the user, 2026-12-23:* (b), with the download as
  a button in the privacy dashboard. `privacy.media.check_own` is
  `downloaded` by default, and kyubi downloads nothing by itself only to
  check it. The button is not built yet ([TODO.md](../TODO.md)).

- **Q770. Which other moderation acts count as ones the account cannot
  take back?** (Raised 2026-12-22 with
  [D470](architecture.md#decision-records).) The question before an act
  says so today when it gives someone the account's own power or more,
  lowers the account's own, or bans someone it could not unban. Three
  more leave something it could not put back itself: a removal by
  someone who may not invite, an invitation by someone who may not
  remove, and lowering a person who had more power only because everyone
  has it. If they count, their question says so and `--yes` never
  answers it, so a command run by such a moderator always stops to ask.
  **Recommended:** no. Another moderator can put each of them right, and
  a warning that comes often is not read. Built that way
  ([verification.md §115](verification.md#115-moderation)).
  [architecture.md, D470]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): no, as built.

- **Q631. Where does a thread go when its split does not fit?** (Raised
  2026-12-22 with [D330](architecture.md#decision-records).) The first
  thread from a timeline opens in a new group to its right. `split`
  refuses that group where the timeline's own is one of a row and holds
  less than a tenth of it, and where it lies eight splits deep; in a row
  of twenty it is wrapped in a split of its own instead. The design does
  not say what `t` does then. Built so, and changed if answered
  otherwise: (a) the thread becomes a tab of the timeline's own group,
  in place of that timeline's earlier thread tab there, and no thread
  place is set, so the next `t` tries the split again. It is what tab
  mode does with `messages.threads.tab_replaces` at its default. Or: (b)
  as (a), but each thread is another tab; (c) `t` is refused and the
  status line says that the group is too small; (d) the thread follows
  `messages.threads.tab_replaces`, so (a) or (b) by the user's setting,
  which the core's `open` would have to be handed; (e) the thread opens
  in the most recently focused other group of the centre, as until now,
  over what is shown there. Recommended: (a). [ui-and-keyboard.md,
  Threads beside their timeline]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (a), as built.

  *Overtaken, 2026-12-25* ([D615](architecture.md#decision-records)): a
  thread makes a split only beside the centre's one tab group, where it
  always fits, so the question no longer arises.

- **Q632. Which tab is active after a merge?** (Raised 2026-12-22 by the
  [one-time audit](audits/2026-12-16-core-specs/L1.md), L1-12.)
  `merge(group, into)` moves all of `group`'s tabs after `into`'s active
  tab and focuses `into`. The design did not say which tab is then in
  front. **Built as (b) since 2026-12-23,
  [D331](architecture.md#decision-records)** (proposed), and changed if
  answered otherwise. (a) The tab that was active in `into` stays in
  front, and the tabs that arrive stand behind it, as built until then.
  Or: (b) the tab that was active in `group` is in front, so that a user
  who merges the focused group keeps looking at the same conversation.
  That is what `join_group`, the drop of a whole group on another, does
  (D102). Recommended: (b), for one rule in both, and because `ctrl-w m`
  is pressed in the group that goes. [ui-and-keyboard.md, Edit
  operations]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (b), as built
  ([D331](architecture.md#decision-records)).

- **Q633. Does a preview expand the collapsed group it lands in?**
  (Raised 2026-12-23 by the audit of the layout's frozen specification,
  D89.) An open puts its tab in front of the group it lands in and
  leaves the group's collapsed flag alone. An open that takes focus is
  seen all the same, since a collapsed group with focus is drawn in
  full. A preview opened with `p` takes no focus, so when its group is
  collapsed the user sees a strip with another tab name and not the
  room. Built so, and changed if answered otherwise: (a) the group stays
  a strip. Or: (b) a preview expands the group it lands in, or in which
  it reveals an open room. Recommended: (b): the user asked to look at
  the room, and collapsing the group again is one key.
  [ui-and-keyboard.md, Preview panels]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (b): a preview expands the
  group it lands in.

- **Q634. May a preview take the front of the group the user is in?**
  (Raised 2026-12-23 by the same audit.) A preview leaves focus where it
  is, and focus is on a tab group. When the navigator is a tab of the
  same group as the room (the room is open there already, or the
  navigator's earlier preview is), `p` puts the room in front of that
  group. Focus has not moved to another group, yet the navigator is
  covered and the room has the keys, so it is read as focused and sends
  receipts, where the design says that `p` leaves focus in the navigator
  and that a preview without focus sends none. Built so, and changed if
  answered otherwise: (a) as described. Or: (b) `p` leaves the navigator
  in front, the room's tab stands behind it, and the status line says
  that the room is in this group; `enter` and a click go to it as now.
  Recommended: (b), since only a key that asks for the room should send
  its receipts. The default target avoids the navigator's own group for
  the same reason. [ui-and-keyboard.md, Preview panels]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (b): the navigator stays
  in front, the room's tab stands behind it, and the status line says
  so. No receipt leaves for a room that was only previewed.

- **Q920. What becomes of an account whose database is gone beside a
  copy of it?** (Raised 2026-12-23 by the audits of component 130,
  [D630](architecture.md#decision-records).) Moving a database into an
  encrypted one leaves the original or the copy under its name wherever
  it stops, so this takes a fault from outside: a file system whose
  rename is not one step, or a file somebody deleted. A new empty
  database would hide that the account's encryption keys are gone. Built
  so, and changed if answered otherwise: (a) the account does not start,
  the status line says why, and the files stay as they are for a person
  to look at, for the two caches too. Or: (b) a missing cache is made
  anew, and only the state and the encryption keys stop the account. Or:
  (c) kyubi offers to use the copy where it opens and passes its checks.
  Recommended: (a), and (c) if it is ever seen to happen. Part of the
  same question: at a start kyubi asks the disk to keep the last rename
  before it opens an encrypted database, and goes on when the disk
  refuses, since some file systems always do and no account could start
  there. [verification.md, Encrypted databases; privacy-and-security.md,
  The SDK's databases]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (a), as built. The offer
  of (c) is made only if the fault is ever seen.

- **Q921. What should lock Kyubi by itself?** (Raised 2026-12-23,
  [D636](architecture.md#decision-records).) A locked kyubi receives no
  message and shows no notification until the passphrase is typed. Built
  so: once a passphrase is set, the machine going to sleep locks it, and
  neither the system's own lock nor a time without a key or click does
  until the user turns it on. Or: (b) both are on as well, the time at
  15 minutes, as in most password managers, for the price of silence
  whenever nobody sits there. Or: (c) nothing locks by itself.
  Recommended: as built.

- **Q871. What does `hash` name a file that is sent unchanged?** (Raised
  2026-12-23 while [D583](architecture.md#decision-records) was
  specified.) The hash is of the bytes that are sent, so that nobody who
  holds the user's original can tell by the name that this is it. A PDF,
  an archive, a text or a video without ffmpeg is sent as it is, and so
  is everything while `privacy.attachments.strip` is off. Its name is
  then the beginning of the hash of the original file. (a) Leave it, and
  have the review dialog say so for such a file. (b) Give such a file a
  random name instead, which breaks the promise that one file has one
  name. Whoever can open the file can compare it with the original in
  either case; the name matters only to someone who sees it without the
  file. Recommended: (a).
  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (a), the name stays the
  beginning of the hash, and the review dialog says so for such a file.
  [verification.md §17](verification.md#17-attachment-decisions)

- **Q560. A long run of one person's messages.** Since
  [D264](architecture.md#decision-records) a message that follows one of
  the same person within five minutes has no name of its own. Each is
  measured against the message above it, so a person who writes for an
  hour without a longer pause is named once, and the name can be further
  up than the window shows. Should a run end by itself, after an hour or
  after a number of messages, or should the name of the first message on
  screen be drawn at the top while its head is scrolled away?
  Recommended: neither for now. The selected message says its sender to
  a screen reader, and scrolling up finds the name. Ending a run after a
  fixed time is a small change to MH-2; the name at the top is the
  shell's alone. [ui-and-keyboard.md, The timeline]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): neither, for now.

- **Q1160. How is somebody verified again whose verified identity
  changed?** (Raised 2026-12-25 by the specification of component 155.)
  The notice about a *broken* or a *lapsed* person offers to verify them
  again
  ([accounts-and-crypto.md](accounts-and-crypto.md#when-somebodys-identity-changes)).
  matrix-sdk 0.20.1 sends the request, and each later step, into the
  direct room with `Room::send` *[source]*
  (`encryption/identities/users.rs`, `encryption/mod.rs`). In an
  encrypted room that shares the room key first, and under
  `cross-signed-devices`, the default, sharing fails with
  `VerifiedUserChangedIdentity` for exactly these people *[source]*
  (`share_strategy.rs`). So the request cannot go out
  *[inferred from the source, not tried]*, nor can this account answer
  one of theirs. Under the two other values of
  `security.encryption.send_to` it goes out. The ways: (a) say so at the
  button, and have the user go on without the verification first and
  verify then; (b) take the verification back as the request is made,
  and let kyubi itself hold the room back until the verification is
  through or the user goes on without, which has to be stored; (c) take
  it back as the request is made and hold nothing back meanwhile, which
  drops the protection of D871 if the verification is never finished;
  (d) have matrix-sdk let the events of a verification through.
  *Recommendation:* (a) now, since it says what happens, and (b) if it
  proves a nuisance. A test against the test homeserver settles first
  whether the request fails as read.
  *Decided by recommendation, 2026-12-25, open to change:* (b)
  ([D873](architecture.md#decision-records)). (a) would make the way
  that protects the user the one that first drops the protection.

- **Q1190. Does a browser chosen for an account still count after the
  account moves to Tor?** (Raised 2026-12-25 by the specification of
  component 158, [D900](architecture.md#decision-records).) "Don't ask
  again" can set a browser for one account. If that account connects
  directly then, the panel warns of nothing. When the account is moved
  to Tor later (D541), or `network.tor.required` is turned on, D900 lets
  the choice count, since it was made for that account: a click opens
  the site in that browser outside Tor, and the user was never told.
  Built so, and changed if answered otherwise: (a) the choice counts.
  Or: (b) it counts only while a link leaves no more behind than when it
  was made, and else a click asks once more, with the warning; Kyubi
  keeps with the choice what the panel warned of. Or: (c) changing the
  connection says that links of this account open in that browser, and
  offers to ask again. Recommended: (b), since it is the informed
  consent the owner asked for, at the price of one more question. The
  core needs no change for it: the shell says `own` only while it holds.
  [verification.md, Which browser a link opens in] *Settled as proposed,
  2026-12-25, by [D902](architecture.md#decision-records):* (b), with
  the consent as a setting of its own, `general.links.leave_unasked`,
  which the core is given in place of `own`.

- **Q1191. Does a browser chosen for an account count while its
  connection is not known?** (Raised 2026-12-25 by the same work.) The
  connection is not known while the account changes it (D541) and where
  the settings cannot be read. D900 lets a choice for the account count
  wherever the panel would warn. Built so, and changed if answered
  otherwise: (a) a click asks, and only Tor Browser opens at once. Or:
  (b) the choice counts there too, as D900 says. Recommended: (a), since
  D541 opens no browser then, it lasts a moment, and the panel still
  opens the link in any browser. [verification.md, Which browser a link
  opens in] *Settled as proposed, 2026-12-25, by
  [D902](architecture.md#decision-records):* a connection that is not
  known counts as Tor, so a click asks unless the user consented to
  leaving Tor.

- **Q1200. How should avatars that take the theme's colours work?**
  (Raised 2026-12-25 with the [plan](plans/svg-avatars.md).) Four
  choices shape both kyubi and the draft of the Matrix proposal. (a)
  What may be recoloured: the whole shape in one colour, or parts of the
  SVG that name theme colours. (b) Which colour fills it: the room's
  identity colour, or one for all rooms, as in Sable. (c) Who can have
  one: rooms and spaces, or people too. (d) Whether SVG is worth its
  risk, or a PNG with a flag "fill my shape" is enough. **Recommended:**
  the whole shape, since one colour always has contrast and needs no
  names every client agrees on; the room's colour, which keeps rooms
  apart; rooms and spaces only; and SVG, read in the confined process,
  because it is sharp at every size and Sable's rooms have it already.

- **Q1170. What is drawn when a security mark cannot be made readable?**
  (Raised 2026-12-25 with component 156,
  [D882, D883](architecture.md#decision-records).) Where no mix of the
  mark's colour with white or black has the contrast, D883 lets the
  caller draw the theme's text colour. Nothing makes that colour
  readable: a theme whose text lacks contrast is only told so, and still
  loads. So a theme with one dark grey and one light grey surface
  (`#404040` and `#aaaaaa` at 3:1) and text in the colour of one of them
  could hide a lock or a warning, which D882 is there to prevent. Nor
  does a record say which ratio a mark needs. (a) Ask for each surface
  by itself and not for all at once: for one background 3:1 and 4.5:1
  can always be reached (stated as part of TV-8), so the case never
  arises for a mark. Or: (b) draw white or black there, whichever has
  the greater contrast. Or: (c) keep the text colour. Recommended: (a)
  for security marks, at 3:1, and 7:1 in high contrast with (b) where
  even that is out of reach. [verification.md, Theme lookup]
  *Settled 2026-12-25 by [D885](architecture.md#decision-records):* (a),
  at 4.5:1, and in high contrast at 7:1 or, out of its reach, 4.5:1.

- **Q1171. Does a theme that extends Kyubi's hide the chosen theme?**
  (Raised 2026-12-25 with component 156,
  [D881](architecture.md#decision-records).) The user chooses Nord and
  takes the text from Aizome. Aizome says `extends = "kyubi"`, as the
  plan's example does, and sets only the interface's font. By D881 the
  other fonts then come from Kyubi's own theme and not from Nord, since
  what Aizome extends comes before the chosen theme, and Kyubi's theme
  sets everything. If Aizome extended nothing they would come from Nord,
  though the two themes look alike when chosen alone. (a) Keep it, and
  have the bundled themes and the example extend nothing where they mean
  Kyubi's theme, which every look ends in anyway. Or: (b) leave Kyubi's
  own theme out of the chain of the theme a part is taken from. Built as
  D881 says. Recommended: (a). [verification.md, Theme lookup]
  *Settled 2026-12-25 by [D885](architecture.md#decision-records):* (a).

- **Q1172. What is a security mark drawn on where the window is
  see-through?** (Raised 2026-12-25 with component 156,
  [D884, D885](architecture.md#decision-records).) D885 makes a mark
  readable on the one surface it is drawn on, and that needs a surface
  with one colour. In a see-through navigator or status bar, what lies
  behind the window shines through, and no colour is sure to be seen on
  it. A theme asks for the see-through window, so a stranger's theme
  could bring this about. (a) Give each mark in a see-through part a
  small solid ground of its own, painted in the theme's surface colour
  without its opacity, and ask for that colour. Or: (b) ask `readable`
  for 4.5:1 on black and on white together, as the plan does for text,
  which leaves nearly only one middle brightness, so that the three
  marks look much alike, and draw a solid ground where it answers that
  there is none. Recommended: (a). Needed only when see-through windows
  are built; until then every surface is solid. [verification.md, Theme
  lookup]
  *Settled 2026-12-26 by [D1000](architecture.md#decision-records):* a
  mark is moved on until it is read over everything that can be behind
  it, which nearly always works since the text there is covered for the
  same contrast, and gets the small ground of (a) where no colour is.

- **Q971. How do the bottom dock's tabs and the status bar's buttons fit
  together?** (Raised 2026-12-26 by the owner.) The inbox, the log and
  the tasks each appear twice, as a tab of the bottom dock and as a
  button in the [status bar](ui-and-keyboard.md#the-status-bar), and in
  different orders: the inbox is first among the tabs, and the last of
  the buttons, which stand at the right. The name of the focused view,
  at the left end, wants an end of the bar too. The two models behind
  this differ: VS Code has tabs in its panel and few buttons, Zed has
  buttons and no tabs. (a) Buttons only: the dock has no tab bar while
  it holds nothing but built-in views. Or: (b) tabs only: the status bar
  shows the counts and is no second way in. Or: (c) both, in one order
  and lined up. Recommended: (a). The owner decided on 2026-12-26 to
  keep both as they are for now, so nothing waits for the answer.

- **Q970. Is a screen reader told that something slow is done?** (Raised
  2026-12-23, while D680 was specified.)
  [D680](architecture.md#decision-records) says that the end of a listed
  task is said once. That covers a command on many people, and also an
  image that took more than five seconds and has loaded, or a file that
  was fetched. Built so, as D680 proposes since, and changed if answered
  otherwise: (a) the end of an image, a file or an act on one person is
  said when it failed, and not when it is done, since the picture, the
  saved file or the person's new state is then there to be read. Or: (b)
  both are said. Recommended: (a), so that a page of slow pictures does
  not talk over what is being read.
  [verification.md, Background tasks](verification.md#138-background-tasks)

- **Q960. Remembering a choice about long messages where something wins
  over the room.** (Raised 2026-12-23 by the specification of component
  135.) A choice remembered from the question of
  [D670](architecture.md#decision-records) is written where the value
  that holds now comes from, and at the narrowest into the room's plain
  value. In the [layer order](configuration.md#layer-order) three things
  still win over that: a condition block of the room's own table, the
  session, and a policy file. Written there, the choice would change
  nothing and the next long message would ask again. And where the
  setting could not be read, nobody knows which scope decides. Built so,
  as D670 proposes, and changed if answered otherwise: (a) the question
  has no *Remember my choice* in these cases; the core's `keep_in` says
  so (`Decides::Stronger`). Or: (b) it is offered, and written into the
  room all the same. Recommended: (a), since a promise that does nothing
  is worse than none. [verification.md §135]

  *Decided by recommendation, 2026-12-23, open to change*
  ([D840](architecture.md#decision-records)): (a), as built.

- **Q1320. Should kyubi hold other protocols, and in which shape?**
  (Raised 2026-12-26.) (a) Each protocol is an app of its own inside
  kyubi's window, which shares the shell and no chat model. (b) Separate
  programs on shared crates. (c) No other protocol; the documentation
  names good clients and bridges. Recommended: (a), begun after the
  first release, with one IRC channel in one panel as the first real
  step and a decision after it whether to go on. (a) and (b) need the
  same split of the shell, so (a) leaves (b) open. The cost that stays
  is upkeep. [plans/protocol-apps.md, D1140]

- **Q1321. Which protocols?** (Raised 2026-12-26.) Recommended: IRC
  first, since free-software projects use it, a client for it is small,
  and it is unlike Matrix enough to test the split. The second is chosen
  when IRC is in use. Delta Chat leads today. XMPP waits for an OMEMO
  library in Rust (Q1327), Nostr for its encrypted groups (Marmot) to
  stay compatible, SimpleX for a helper program on all three systems.
  [plans/protocol-apps.md, The second protocol]

- **Q1322. May one profile hold accounts of several protocols?** (Raised
  2026-12-26.) Accounts of one profile may be linked by their use
  (D134), and people in an IRC channel often see the address one
  connects from. Recommended: yes, since one window for both is the
  point. The dialog that adds the account says what links them and
  offers a new profile. [plans/protocol-apps.md, Security]

- **Q1323. How is plain text kept apart from encrypted text?** (Raised
  2026-12-26.) Recommended: a composer whose messages aren't encrypted
  says so in words in its frame, and text copied in one app asks before
  it is pasted or forwarded into another, as D351 asks between accounts.
  Should an unencrypted Matrix room get the same words? Recommended:
  yes. [plans/protocol-apps.md, Security]

- **Q1324. Does kyubi keep the history of IRC channels on disk?**
  (Raised 2026-12-26.) Most networks keep none, so without it a restart
  empties every channel. Recommended: yes, in the account's sealed
  store, for 90 days, to be changed or turned off for each account.
  [plans/protocol-apps.md, The IRC app]

- **Q1325. Does each protocol run in a process of its own?** (Raised
  2026-12-26.) Recommended: a protocol whose parser is in the verified
  core runs in kyubi's process; a foreign core (chatmail, SimpleX,
  anything in C) runs in its own, and only state crosses the border.
  [plans/protocol-apps.md, The seam]

- **Q1326. Is the space rail shared by all protocols, or Matrix's own?**
  (Raised 2026-12-26.) Recommended: shared, as a rail of groups that an
  account may have: spaces on Matrix, networks on IRC behind a bouncer,
  relays on Nostr. How spaces nest, what they hand down to settings,
  their messages and their editing go to the Matrix app. An account
  without groups keeps the rail with *Rooms* and *Direct messages*.
  [plans/protocol-apps.md, The navigator and the rail]

- **Q1327. Does kyubi write an OMEMO library with its rules proved in
  Verus?** (Raised 2026-12-26.) Recommended: yes if XMPP is wanted, and
  not before the IRC app is in use. OMEMO's own layer (devices, trust,
  one-time keys, the text's encryption) comes first, since it is needed
  on any base. Whether `libsignal` can carry the sessions below it is
  tested before kyubi writes a ratchet. Primitives come from other
  projects, and an outside review comes before anybody relies on it.
  [plans/protocol-apps.md, An OMEMO library of kyubi's own]

- **Q880. When has an `on-demand` account been left?** (Raised
  2026-12-23 with component 146.) D595 pauses it so many minutes after
  the user last turned to it, and not while one of its panels has the
  focus. The specification counts from the last moment one of its panels
  had the focus. Does a panel still have it while another application is
  in front, or the screen is locked? If so, an account whose panel was
  in front when the user walked away never pauses, which is the case the
  setting is for. Recommended: a panel counts as focused only while
  kyubi's window has the system's focus. The core takes either answer.
  [verification.md, 146] *Answered 2026-12-23 as recommended (proposed),
  in [D595](architecture.md#decision-records).*

- **Q881. Does the random wait also follow a disconnect by hand?**
  (Raised 2026-12-23 with component 146.) D596 begins the wait after the
  user's yes to the question. A user who first disconnects one profile
  of a group and then picks the other is asked nothing, and the two
  could follow each other within a second. The specification lets the
  wait follow every ending, however it came, and *Connect now* leaves it
  out as always. Recommended: as specified. [verification.md, 146]
  *Answered 2026-12-23 as recommended (proposed), in
  [D596](architecture.md#decision-records).*

- **Q1100. Offers of older messages that nobody sees.** (Raised
  2026-12-26 by the specification of component 186.) Somebody can send
  the account the keys of a room before the account has joined it,
  before Kyubi knows of their own joining, or from a device they have
  not signed yet. Such a bundle may not be shown yet, but it can become
  one that may. If it counts against the same small limits as what is
  shown, a person nobody sees can fill them, and a real offer is dropped
  without a word. Choose: (a) an offer never pushes out another
  person's, whether it is shown or not; (b) an offer that may be shown
  takes the place of the oldest that may not; or (c) what is remembered
  and what is shown are apart: everything is remembered up to a large
  limit, and what a room shows is worked out anew each time from what
  may be shown then. Recommended: (c). [verification.md §186]

  *Decided by recommendation, 2026-12-26, open to change*
  ([D840](architecture.md#decision-records)), in
  [D1101](architecture.md#decision-records): (c). One bundle per person
  and room is remembered, the newest, 128 per person and 512 per
  account, whether or not the account is in the room. A room shows the 4
  newest of those that may be shown now, and always one that is being
  fetched. So a bundle that may not be shown takes nobody's place, and
  it appears by itself once it may be. Where there are too many, the
  oldest dismissed one goes first, then those of people the account has
  no reason to hear from, and a stranger's new bundle never pushes out
  one of somebody the account knows that is not dismissed. A dismissed
  bundle is remembered as long as there is room, since the SDK's store
  never forgets one and it would be offered again. An earlier answer of
  the same day kept two lists, one of offers in joined rooms and one of
  notes for the others. The audit of the specification found that
  somebody in a joined room whose device was not signed could still fill
  the first.

- **Q1330. The picture of a room whose state is encrypted.** (Raised
  2026-12-26 with [D1092](architecture.md#decision-records).) MSC4362
  encrypts the event that names the picture, not the file, which stays
  readable on the media server. Kyubi could (a) not change such a room's
  picture; (b) change it and say that the homeserver can see the picture
  itself; (c) encrypt the file as attachments are, which on 2026-12-26
  no other client would read. Recommended: (a) until other clients agree
  on (c), and keep showing a picture somebody else set.

- **Q1140. Asking a server for a part of a video.** A jump ahead without
  the whole download needs a `Range` request. Tuwunel 2.1.0 answers it
  with the whole file (tested 2026-12-25), and Synapse's media code
  reads no such header (read 2026-12-23), though a content network in
  front of a server may. The SDK never sends one, so a client that does
  stands out ([D23](architecture.md#decision-records)), and the server
  learns where the user jumps. Off, on, or on for the accounts that
  allow it? Recommended: off in the first version, then a setting for
  each account. [plans/video-playback.md]

- **Q1141. Where a video plays.** In the media viewer, in its row, or
  either? Recommended: in the viewer first, in the row later.
  [plans/video-playback.md]

- **Q1142. Videos over 512 MiB**, the most that is handed to a confined
  process today. "Save as" only, or played with what has arrived in a
  temporary file, encrypted with a key that stays in memory?
  Recommended: "Save as" only at first. [plans/video-playback.md]

- **Q1340. A public room of a space, in the invitation's list.** (Raised
  2026-12-26 by the specification of component 189.) D1104 lists the
  rooms that let in the members of this very space. An encrypted room
  that anybody can join lets them in too, but not because of the space.
  Choose: (a) it is not on the list, and its history is shared by hand;
  or (b) it is listed, since the person can join it as well and anybody
  could have been given its history. Recommended: (a), since a bundle
  that comes from such a room would not be taken without a question
  either (D1107), and a homeserver could add a room to the list by
  opening it. [verification.md §189]

  *Decided by recommendation, 2026-12-26, open to change*
  ([D840](architecture.md#decision-records)): (a), in HA-1.

- **Q1341. A person whose identity changed after the invitation.**
  (Raised 2026-12-26 by the specification of component 189.) The design
  holds the notice back until the change is settled. It does not say
  what comes then. Choose: (a) the note counts for the identity that was
  invited, so nothing more is asked or sent under it, and
  `/sharehistory` stays; or (b) once the user has settled the change,
  the notice comes back for the new identity. Recommended: (a). A new
  identity may be a new person at the keyboard, and the note cannot tell
  which change the user settled. [verification.md §189]

  *Decided by recommendation, 2026-12-26, open to change*
  ([D840](architecture.md#decision-records)): (a), in HA-3, HA-13 and
  HA-14.

- **Q1342. When what should go by itself can't.** (Raised 2026-12-26 by
  the specification of component 189.) The user chose that the rest goes
  when the person joins, or with the next message, and each time it is
  refused, for example since the person has signed no device. Choose:
  (a) nothing is said, and it is tried again on the next occasion; or
  (b) the notice names them after all. Recommended: (a) at first, since
  the notice's *Share* would be refused for the same reason. Where the
  room no longer lets in the space, so that it can never go by itself,
  the notice asks. [verification.md §189]

  *Decided by recommendation, 2026-12-26, open to change*
  ([D840](architecture.md#decision-records)): (a), in HA-13.

- **Q1343. When a ticked room is given up before its seven days are
  over.** (Raised 2026-12-27 by the revision of component 189.) The
  design says that a room refused for a reason that waiting does not
  cure counts as one whose messages all came later. Choose: (a) only
  where the homeserver refuses the file or the message for good, or the
  file can't be made; every refusal by Kyubi's own rules is tried again
  until the seven days are over; or (b) also where the rules refuse for
  something that seldom changes, such as a room that has left the space.
  Recommended: (a). Each of those facts can change back within a week,
  and until then only the notice waits. [verification.md §189]

  *Decided by recommendation, 2026-12-27, open to change*
  ([D840](architecture.md#decision-records)): (a), in the callers of
  `CannotGo`.

- **Q1344. Somebody who comes to a room another way while their
  invitation to the space stands.** (Raised 2026-12-27 by the revision
  of component 189.) The joining of a room can be seen before that of
  the space, so the notes can't tell the two cases apart at that moment.
  Choose: (a) nothing is concluded, and once they join the space the
  notice may ask about messages that they got as a member; or (b) a
  person who has not joined the space some time after the room, such as
  a day, came another way, and the room is never asked about for them.
  Recommended: (a). What the notice says, that Kyubi did not send these
  keys, stays true, and nobody is left without keys and without a
  notice. [verification.md §189]

  *Decided by recommendation, 2026-12-27, open to change*
  ([D840](architecture.md#decision-records)): (a), in HA-11.

- **Q1345. An invitation to a room itself, of somebody who has a note.**
  (Raised 2026-12-27 by the revision of component 189.) matrix-sdk
  shares the room's history with such an invitation, and the notes don't
  know of it. Choose: (a) it counts as a share once the person is in the
  room, so nothing more is asked or sent for this pair; messages between
  that invitation and the joining are then not asked about; (b) the
  notes are not told, and the notice says that Kyubi did not send keys
  that it did send; or (c) it is noted when it goes out, with the
  sessions the account held then, as if the room had gone along with the
  invitation to the space, so what comes between it and the joining is
  asked about or goes by the choice. Recommended: (c), since the notice
  must be true (D1105) and the gap is the same one. Where the room was
  not ticked or went before, the notes have no place for those sessions,
  and (a) holds. [verification.md §189]

  *Decided by recommendation, 2026-12-27, open to change*
  ([D840](architecture.md#decision-records)): (c), in the callers of
  `sent_ahead`. The answer of earlier that day was (a), and changed
  after the second audit.

- **Q1346. Turning a room's encrypted state on while a member's verified
  identity has changed.** (Raised 2026-12-30 by the audit of D1097.) The
  flag itself leaves in the clear and is not held back, and can't be
  undone. The room's name and topic, which are then sent again, are held
  back. So the room is changed for good, and its name stays plain and
  marked until the user has settled the notice and sends the state
  again. Choose: (a) that stays so, and Manage says what is left to do,
  as it does today; or (b) turning it on is refused while the room is
  held back. Recommended: (b), since the question says that the room's
  name will be encrypted, and that would not be so. [D1093, D1097]
  *Answered 2026-12-31 ([D1144](architecture.md#decision-records)):* the
  user chose (b).

- **Q1000. Does a key that comes too early at the question about a link
  from outside start the second again?** (Raised 2026-12-23 while
  [D711](architecture.md#decision-records) was specified.) The question
  takes the keys where Kyubi's window was not the active one, so it can
  come up under the hands of somebody who writes in another program. An
  answer counts a second after the question came up. (a) As D711 says
  and as specified: a key within that second does nothing at all, so the
  first `enter` or `space` after it answers, though the person has typed
  without a pause and seen nothing. Or: (b) a key or a click that comes
  too early starts the second again, as for a setting that a link opened
  (D710), so the question answers only after a second in which nobody
  typed. That holds back somebody who presses `escape` twice in a hurry.
  Recommended: (b). It is a small change to KL-16 of
  [component 141](verification.md#141-app-links). [architecture.md,
  D711] *Decided by recommendation, 2026-12-25, open to change*
  ([D840](architecture.md#decision-records)): (b).

- **Q1280. What ticking a space selects.** The space itself, with a
  separate "Select the rooms in this space", or its rooms with it?
  Recommended: the space itself, so that one tick never leaves or
  changes rooms the user did not look at. *Built as recommended* unless
  the owner says otherwise: the mockup they accepted on 2026-12-26 does
  so, but they did not speak of it.
  [plans/several-rooms-at-once.md](plans/several-rooms-at-once.md#selecting)

- **Q1281. Whether changes to Kyubi's own settings of several rooms are
  reviewed first.** They are local and can be changed back, but the old
  values of many rooms are gone once overwritten. Recommended: review
  them as Matrix state is reviewed. *Answered by the owner, 2026-12-26:*
  as recommended, by accepting the mockup, which shows it (D1020).
  [plans/several-rooms-at-once.md](plans/several-rooms-at-once.md#the-list-of-changes)

- **Q1282. Whether a run over several rooms can be put back.** Kyubi
  knows the old values, so it could offer the same list the other way
  round. Encryption stays on, and everyone in the rooms sees both
  changes. Recommended: yes, as a later step.
  [plans/several-rooms-at-once.md](plans/several-rooms-at-once.md#order-of-work)

- **Q1283. Whether a room's other changes still go when one of its
  values changed meanwhile.** (Raised 2026-12-26 with component 175.)
  D1020 says "the room is left alone", which can mean that change or
  every change of the room. The user agreed to each line, and two
  settings of a room are mostly independent; but a value that somebody
  else just changed may be a sign that they are at work there.
  *Decided 2026-12-26 as D1021:* none of the room's remaining changes
  goes. The page the owner accepted that day says "that room is left
  alone".

- **Q1430. Whether a room at "All messages" counts what the profile's
  own other accounts wrote.** The inbox never lists such a message
  unless `notifications.messages.from_own_accounts` is on, and
  matrix-sdk counts it, so the room has a number without an entry. What
  one account reads counts as read in the others with step 5 of the
  plan, and so does what it wrote, which leaves the messages of an
  account whose own timeline is behind. Recommended: leave it at that.
  [plans/notifications-and-inbox.md](plans/notifications-and-inbox.md)

- **Q1431. Whether the taskbar shows anything for unread messages that
  don't notify.** *Decided 2027-01-01 as D1243*, by the owner's rule for
  such choices, a setting with the quiet choice as the default: nothing,
  or a dot with `notifications.taskbar.badge_unread`.

- **Q1432. Whether deletions of the user's own messages by others stand
  on the inbox's tab of removals or beside messages.** Recommended, and
  taken until the owner says otherwise (2027-01-01): on the tab of
  removals.
  [plans/notifications-and-inbox.md](plans/notifications-and-inbox.md#3-tabs-messages-invites-requests-removals)

- **Q1433. Which invitations notify by default.** Recommended, and taken
  until the owner says otherwise (2027-01-01): those of somebody the
  account shares a direct chat with. All and none are the other choices.
  [plans/notifications-and-inbox.md](plans/notifications-and-inbox.md#4-notifications-for-invitations-and-requests)

- **Q1390. Should decoding videos on the graphics card become an
  option?** *Answered by the owner, 2027-01-02:* not now. It waits until
  4K proves too slow. The question was: off by default, and saying that
  a hostile video then reaches the graphics driver, part of which runs
  in the system's kernel. It would save battery with large videos: 4K at
  60 pictures a second takes about two processor cores
  ([D1206](architecture.md#decision-records)). The confined process
  would need a second, weaker kind of confinement on each system, and
  FFmpeg its hardware decoding (D851). When somebody finds 4K too slow
  or too hungry, it is measured first on a laptop with a graphics card,
  which neither CI nor a cloud machine has. [architecture.md,
  plans/compromises.md]

- **Q1434. What reading a message in one account does in the profile's
  others.** *Answered by the owner, 2027-01-01:* a setting, and by
  default it counts as read there on this computer alone.
  [plans/notifications-and-inbox.md](plans/notifications-and-inbox.md#5-one-message-several-accounts)

- **Q1435. Whether a room's number in the other account goes down with
  the inbox's entry.** Recommended, and taken until the owner says
  otherwise (2027-01-01): both together, so that the two never disagree.
  [plans/notifications-and-inbox.md](plans/notifications-and-inbox.md#5-one-message-several-accounts)

- **Q1490. The mark of the devices of somebody never verified, whose
  identity is a new one.** Such a person's devices are green once the
  new identity signed them ([D1300](architecture.md#decision-records)),
  though the account remembers another identity until the user takes
  note of the change over the message field (D870, *reset*). (a) Green,
  as it is: nobody ever compared the old identity either, and the notice
  says what changed. (b) The warning shield until the user took note:
  then the person panel says it too, but somebody the account shares no
  encrypted room with has no notice to settle, so the panel needs a
  button of its own for it. Recommended: (a). Raised 2027-01-01 by the
  audit of component 217. [accounts-and-crypto.md, verification.md]

- **Q1604. Whether the second check on encryption trust is built, and
  how far.** Recommended: steps 1 to 3 of
  [the plan](plans/trust-check.md#the-order), the first of which only
  reports. Raised 2027-01-02 with D1414. *Answered 2027-01-02:* steps 1
  to 3 are built, in that order. Q1605 is settled before step 2 enforces
  anything.

- **Q1605. What an account does that is marked as verified while Kyubi
  has no evidence for it**, once the check is enforced. (a) Ask the user
  to verify this device or enter the recovery key; under the default
  `send_to` nothing encrypted is sent until then. (b) Take the mark over
  once and say so in the account's settings; then a wrong mark from
  before stays. Recommended: (a), after step 1 has shown how many
  accounts it meets. Raised 2027-01-02. [plans/trust-check.md]

- **Q1606. Whether the patched copy gets the second hook**, which shows
  that a finished comparison covered the very keys that are then trusted
  and signed. For it: two of the four flaws were in verification.
  Against it: the file it changes moves with nearly every release.
  Recommended: not at first, and before Kyubi has QR codes. Raised
  2027-01-02. [plans/trust-check.md]

- **Q1610. Whether Kyubi builds post-quantum sessions of its own before
  Matrix has PQXDH.** (a) In steps: a formal model and the key backup
  first, then the account's own devices, and a look at upstream before
  anybody else is involved. (b) The key backup alone, and PQXDH when it
  is out. (c) Nothing until then. Recommended: (a), which can stop after
  the backup and then is (b). Nothing is built until this is answered.
  Raised 2027-01-02.
  [plans/post-quantum-sessions.md](plans/post-quantum-sessions.md#steps-each-with-a-place-to-stop)

- **Q1611. Who is asked to review that protocol, and under which name.**
  Needed before it is ever on by default, and only if Q1610 is (a).
  Raised 2027-01-02.
  [plans/post-quantum-sessions.md](plans/post-quantum-sessions.md#before-it-is-ever-on-by-default)

## Settled by a test or prototype

- **Q4. GPUI source for a public release.** Keep the `gpui-pre` snapshot
  (D2) with its commit checked against Zed, or switch to a pinned Zed
  git revision and own the components? Decide before the first public
  build. *Partly answered, 2026-12-21, by
  [D137](architecture.md#decision-records):* kyubi now depends on Zed's
  own crates.io release, `gpui` 0.3.0 from `zed-industries/gpui` (`gpui`
  itself trusted-published, its platform crates uploaded by a Zed team
  member), which gpui-component 1.0.0 pins, so the one-person snapshot
  is gone except for `gpui-pre-macros`. Left open: the source check of
  the release against its commit and kyubi's own audit of
  `gpui-pre-macros`
  ([dependencies.md](dependencies.md#gpui-releases-source-checks)), and
  a pinned git revision if the crates.io line stops keeping up.

- **Q7. Servers without simplified sliding sync.** Which servers kyubi
  users run lack MSC4186? Check continuwuity, tuwunel, Dendrite and
  Conduit. Is a `/v3/sync` fallback worth its cost? Until then, D13.
  *Partly answered by a test, 2026-11-30, for tuwunel v2.1.0:* it
  supports simplified sliding sync. Its `/versions` advertises
  `org.matrix.simplified_msc3575: true` (`curl` against a `just e2e-up`
  server, 2026-11-30), and the T1a test
  `simplified_sliding_sync_lists_a_new_room` in
  `crates/kyubi-e2e/tests/real.rs` passes under `just e2e` on Windows
  against tuwunel in the harness's WSL2 distribution: a matrix-sdk
  0.20.0 client built with `VersionBuilder::Discover`, as D13 has kyubi
  build its own, sends one `SlidingSync::sync_once` request with a
  selective list of rooms 0 to 20, and the response's updated rooms
  include a room the user created just before. The T0 test
  `peer_refuses_a_server_without_simplified_sliding_sync` shows the
  other side against a mocked `/versions`: without the flag, `build()`
  fails. Left open: continuwuity v26.9.4, Dendrite and Conduit, and
  whether a `/v3/sync` fallback is worth its cost.

- **Q8. Lossless YAML editing.** Does `yaml-edit` 0.3.x round-trip
  comments under set and remove on nested mappings, flow style and
  anchors? Do `serde-saphyr` (the reader) and `yaml-edit` (the editor)
  agree on every scalar and key, including YAML 1.1 versus 1.2 typing of
  bare `on`/`off`/`yes`/`no`, keys containing dots, aliases and merge
  keys? A property test decides whether YAML is editable from the UI or
  read-only there (D9). *Answered by a test, 2026-12-01:* no; YAML is
  read-only in the UI. yaml-edit 0.3.6 re-indents a replaced block
  sequence to two spaces in a file indented with four, and turns an
  empty flow mapping set to a mapping into a block mapping, so it does
  not keep the indentation unit configuration.md requires. A spike
  adapter that worked around its other faults still failed the lossless
  property test on this in seven of eight runs of 256 cases. The pinned
  inputs and outputs, what the spike covered and what it did not are in
  [research/yaml-lossless-editing.md](research/yaml-lossless-editing.md).
  A later yaml-edit is the upstream wait `yaml-edit-indentation`. The
  reader is serde-saphyr with YAML 1.2 Core booleans: bare `on`, `off`,
  `yes` and `no` are strings. Reader and editor agreement no longer
  matters and was not tested systematically. What follows for the
  manifest and for `advanced.files.new_file_format` is Q118.
  *Revised by the owner, 2026-12-01 (D40):* the failures change
  formatting, not meaning, so YAML is editable after all, under a weaker
  guarantee that its own property test checks.

- **Q9. Imported keys and server-side backup.**
  *Partly answered from source, 2026-11-28, untested:*
  `Client::import_room_keys` passes no backup version, so imported
  sessions stay `backed_up = false`, and it then calls
  `backups().maybe_trigger_backup()`. Imported sessions are therefore
  uploaded to the target's backup whenever backups are enabled, and B's
  homeserver learns session IDs that A's homeserver also holds. Still
  open: confirm against a server, and find a way to suppress backup of
  imported sessions. [accounts-and-crypto.md]
  *Does not arise under D46, 2026-12-02:* no keys are imported between
  accounts, so no account's backup holds another's sessions.

- **Q10. Imported keys under strict trust.** With
  `TrustRequirement::CrossSignedOrLegacy`, do file-imported sessions
  still decrypt after sender-data recalculation? An integration test
  settles it. *Restated under D46, 2026-12-02:* no session is imported,
  so the question as asked does not arise. What remains is how pooled
  results meet the requesting account's
  `security.encryption.receive_from`: `Room::decrypt_event` applies the
  decrypting account's requirement, so kyubi applies the requesting
  account's in the core (KS-22,
  [accounts-and-crypto.md](accounts-and-crypto.md#strict-trust-for-pooled-results-q10)).
  Still open: confirm against a server that a `cross-signed` account
  hides a pooled result from a legacy or unsigned sender that an
  `any-device` account decrypts, and shows one from a cross-signed
  sender. The shield and level shown are the decrypting account's view
  of the sender, which can differ from the requesting account's (one
  verified the sender, the other did not); the test records how often
  that changes what is shown. M5's pool scenario tests it.
  [accounts-and-crypto.md] *Answered by a test, 2026-12-02,* in part:
  yes for an unsigned sender and a cross-signed one. T1a's
  `e2ee::key_pool_hides_what_the_requesters_trust_setting_refuses`
  (`crates/kyubi-e2e/tests/e2ee.rs`), against the harness tuwunel, puts
  A on `any-device` and B on `cross-signed` in one profile. A peer
  device that no cross-signing identity signs sends first, then S, a
  cross-signed kyubi account of another profile; A decrypts both. B,
  joined later without the keys, shows S's message decrypted by A (A
  reports an unverified identity, which meets `cross-signed`) and hides
  the peer's: A's client decrypts it, `show_pooled` refuses it (KS-22),
  and the row stays undecryptable with a notice naming A. S holds the
  session of its own message but is never asked, because it is in
  another profile. Not tested: a legacy session, which a fresh server
  cannot produce (the SDK sets `legacy_session` only for sessions
  received before it recorded sender data), and how often A's and B's
  views of a sender differ in practice, which needs real accounts with
  verification histories.

- **Q11. Screen readers and the virtualized timeline.** How do NVDA,
  Orca and VoiceOver handle GPUI AccessKit lists whose off-screen rows
  are not in the tree? Test with each. *Not settled, 2026-12-03 (M6):*
  what is built and what is not.
  - **Built.** The accessibility pass makes the timeline a `Feed` of
    `Article`s with their place and size in the loaded set. The selected
    row is the active descendant of the focused panel, so `j` and `k`
    should be announced as they move.
  - **NVDA: answered by a test, 2026-12-03.** NVDA 2026.3.2 (Scoop
    `extras/nvda`, installed by the agent on the owner's approval in the
    same session), speech set to the silence synthesizer and logged at
    the IO level, against an automation build on the `default` fixture,
    the window in front, a room of about 120 messages open. Stepping the
    timeline with `k` and `j` (through `kyubi-ctl keys`), NVDA announced
    every newly selected row, sender then text ("<sender>, Message
    number 47 from the peer"), 28 steps in a row, including rows that
    were off screen when the steps began, and it announced the feed
    itself as a grouping named for the room. With 92 rows loaded, the OS
    tree held 50 `Article` nodes, the rows inside the list's overdraw
    (`kyubi-ctl a11y dump`), so NVDA's object navigation and review
    cursor reach only those; the window has no browse mode (it is not a
    document), so there is no virtual cursor to run past them. Reading
    history therefore works through kyubi's own `j`/`k`, which move real
    focus, as the design intends, and not through NVDA's navigation.
  - **Orca: answered by a CI run, 2026-12-14**, in
    [Q131](#settled-by-a-test-or-prototype). Orca 50.3 announced every
    newly selected row as `k` and `j` moved it, as NVDA does, and its
    flat review reached nothing below the window. Not tried on
    2026-12-03: the WSL2 distribution `kyubi-harness` has a WSLg session
    but no Orca, and a Linux build there needs about 10 GB more than the
    drive had free.
  - **VoiceOver** needs a Mac: [Q127](#settled-by-a-test-or-prototype).
  - *Still not settled, 2026-12-14:* VoiceOver is the part left. Q11
    settles with Q127, or with the owner's word that NVDA and Orca are
    enough.

- **Q12. Device names under OAuth.** Does `rename_device` after an OAuth
  login stick on MAS-backed homeservers, or does MAS keep the name it
  derived from the browser? *Not settled in M5, 2026-12-02:* kyubi has
  no OAuth login yet, so there is nothing to measure; the device-names
  scenario of
  [testing-and-automation.md](testing-and-automation.md#e2ee-scenarios)
  waits for it. *Still not settled, 2026-12-07 (M6 R5-B):* the rename
  itself is built (`kyubi_matrix::account::device::rename`, after the
  account manager's dialog), but there is still no OAuth login and no
  MAS in the harness to measure against.
  *Read in MAS's source, 2026-12-26, not measured:* MAS gives Synapse a
  device's name when the device logs in and when it is renamed on MAS's
  own page, and at no other time, so a rename or a removal
  ([D545](architecture.md#decision-records)) should stick, while MAS's
  page goes on showing the name it has.

- **Q13. Erased `vstd` on stable.** Does `kyubi-core` build with plain
  `cargo build` on the pinned toolchain, with ghost code erased, and do
  `#[derive(Debug)]` and similar derives inside `verus!` behave as
  documented? *Partly answered by a test, 2026-11-29:* a scratch library
  crate with a `verus!` function and `vstd = "=0.0.0-2026-11-22-0344"`
  builds and passes `cargo +1.100.0 test` with plain cargo on Windows
  (MSVC), and `cargo verus verify` proves its `ensures`. Still open: how
  `#[derive(Debug)]` and similar derives inside `verus!` behave.
  *Answered by a test, 2026-11-29:* yes to both, on Windows (MSVC). The
  committed `kyubi-core` builds with plain `cargo build -p kyubi-core`
  on 1.100.0 (`just erasure`). A temporary probe module in `kyubi-core`,
  not committed, held an enum and a struct inside `verus!` deriving
  `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq` and `Default`, and two
  functions with `ensures`. Plain `cargo test` printed the derived
  `Debug` output as Rust does (`B(3)`, `Pair { a: 1, b: 2 }`), and
  `cargo verus verify --no-cheating -V check-api-safety` reported 4
  verified, 0 errors. Under Verus, `verus!` adds undocumented `pub`
  methods to each `pub` enum (Q56).

- **Q14. Onion homeservers.** Do matrix-sdk discovery and login work end
  to end against an `http://….onion` homeserver through the SOCKS
  bridge? *Partly answered by a test, 2026-12-02, on the private Tor
  network of the `tor` tier (D44):* `/versions`, password login and the
  account's own client work against `http://<name>.onion` through the
  `kyubi-tor` helper. `tor_account_logs_in_to_an_onion_homeserver` in
  `crates/kyubi-e2e/tests/tor.rs` logs a fixture account in to tuwunel
  v2.1.0 published as an onion service by tor 0.4.9.15 on a chutney
  network, through `kyubi_matrix::account::login_password` with an empty
  harness list, so NP-1's production rule admitted the `http://` URL for
  its `.onion` host alone: matrix-sdk 0.20.0 fetched `/versions` and
  logged in on the throwaway slot, and the account's own client answered
  `whoami` on its slot. The run of 2026-12-02 passed under `just e2e`.
  Not exercised: `.well-known` discovery, because `build_client` takes
  the homeserver URL rather than a server name (TODO.md).
  *2026-12-13 (M6 task 9B):* `build_client` now resolves a typed server
  name through `.well-known` on the onboarding stage, so the onion
  test's login asks the onion host for `/.well-known/matrix/client`
  first; whether that works over an onion server name is still not
  exercised by a test. *On the public Tor network, 2026-12-02:* the one
  `tor-live` run D44 allowed passed
  (`RAN tier=tor-live tests=1 passed=tor_account_logs_in_to_an_onion_homeserver`).
  The same test logged the account in to tuwunel published as an onion
  service on the public network by tor 0.4.9.15 inside the harness's WSL
  distribution, through the plain `kyubi-tor` build, which bootstrapped
  from an empty state directory in about 10 s; the test took 21.2 s, and
  the supervisor's log named neither the onion address nor any
  credential. So `/versions`, password login and the account's own
  client work end to end against an `http://….onion` homeserver through
  the bridge. Left open: `.well-known` discovery over an onion server
  name.

- **Q33. Memory per account.** What do memory, file handles and SQLite
  connections cost per account with
  `SqliteStoreConfig::with_low_memory_config` versus the default (four
  stores per account, each pooling up to `max(2, physical_cpus * 4)`
  connections)? At what account count does the default become a problem?
  [accounts-and-crypto.md] *Partly answered by a measurement,
  2026-12-01, for `with_low_memory_config` only:* on Windows 11, the
  `automation-dev` (unoptimized, debug) build of kyubi with its window
  minimized, against `just e2e-up`'s tuwunel v2.1.0 seeded with the
  default scenario (three tiny rooms, a handful of events each). Each
  phase was sampled six times, 5 s apart, with PowerShell's
  `Get-Process` (`PrivateMemorySize64`, `WorkingSet64`, `HandleCount`),
  after `kyubi-ctl wait idle` and a 20 s settle. Steady private bytes
  were 68.2 MiB with no account, 76.2 MiB with one account syncing and
  one timeline open, and 80.2 MiB with two accounts and a timeline each;
  handles were 431, 513 and 552, and threads 22, 25 and 25. So the first
  account cost about 8 MiB and 82 handles, which includes one-time costs
  (SQLite, the SDK's caches, tokio workers), and the second about 4 MiB
  and 39 handles. The working set is not a usable measure here: Windows
  trims a minimized window's process, and it moved between 100 and 140
  MiB with no change in what ran. Still open: the SDK's default store
  profile, an optimized build, accounts with real history and many
  rooms, and the account count at which the default becomes a problem.
  Settling it needs a release-profile run against a seeded server with
  large rooms, under both profiles.

- **Q34. Re-decryption after a key import.** After `import_room_keys`
  into account B, does the event cache's redecryptor re-decrypt
  undecryptable events in B's open timelines without a reload, and are
  older events decrypted on back-pagination? [accounts-and-crypto.md]
  *Restated under D46, 2026-12-02:* nothing is imported. The question is
  now re-decryption across the pool: when account A receives new keys
  (`room_keys_received_stream`), are B's undecryptable rows in that room
  and session asked again and shown without a reload, and are rows
  loaded later by back-pagination asked too? M5's pool scenario tests it
  (KS-27). *Answered by a test, 2026-12-02,* for open timelines: yes.
  T1a's
  `e2ee::key_pool_asks_again_when_another_account_receives_the_key`: S,
  a kyubi account of another profile, sends before A or B is in the
  room; B joins and its row waits, since A is not in the room. S then
  invites A with MSC4268 history sharing and A joins. Importing the
  bundle fires A's `room_keys_received_stream`: matrix-sdk-crypto
  0.20.0's `import_room_key_bundle_sessions` imports through
  `import_sessions_impl` (`store/mod.rs`), whose save is
  `CryptoStoreWrapper::save_inbound_group_sessions`, which broadcasts
  every saved session (`store/crypto_store_wrapper.rs`) *[source]*; the
  core's `retry_targets` names B's waiting row, and B's open timeline
  shows that row, with the same row key, decrypted by A, without being
  opened again. Rows loaded by back-pagination reach the same forwarding
  task as every other row, which reports each undecryptable row to the
  pool, so they are asked too; that is by construction and not a
  separate test. A timeline the SDK resets (a limited sync) gives its
  rows new row keys, but the pool keeps each row by its event, so a
  reloaded row shows its pooled result again at once and is not asked
  again.

- **Q35. arti guard sharing.** Do `isolated_client()` handles share one
  guard set, as the design assumes? Confirm in the `tor-circmgr` and
  `tor-guardmgr` source. [privacy-and-security.md] *Answered from
  source, 2026-12-01, at the versions `tor/Cargo.lock` pins
  (arti-client, tor-circmgr and tor-guardmgr 0.48.0):* yes.
  `TorClient::isolated_client` (arti-client `src/client.rs` L1501-1508)
  makes a handle with a fresh `IsolationToken` and
  `Arc::clone(&self.client)`, the one `ClientShared`. Its running state
  holds one `ChanMgr`, one `CircMgr` and one `GuardMgr` (L246-281), and
  the `CircMgr` is built with that `GuardMgr` (L1206-1235). The first
  hop of a circuit comes from `select_guard` (tor-circmgr `src/path.rs`
  L406-425), which asks the guard manager with a `GuardUsage` of a kind
  and restrictions only (tor-guardmgr `src/lib.rs` L1832-1841): no
  isolation token reaches guard selection. The token decides only which
  existing circuits a stream may reuse (`owner_token`, tor-circmgr
  `src/usage.rs`). So every slot draws its guards from one sample, which
  is what the design assumed. The shared `ChanMgr` also means two
  accounts' circuits through the same guard may share one TLS channel to
  it (inferred, not traced into tor-chanmgr); the guard sees the user's
  address either way. Not tested: the runs of the `tor` and `tor-live`
  tiers each used one account. The `tor-live` run of 2026-12-02 was also
  meant to show the persisted guard sample, but arti had not written it
  before the helper exited, 20 s after its bootstrap: the run's
  `guards.json` held an empty sample, so it adds no evidence either way.

- **Q36. OAuth through Tor Browser.** Does a loopback redirect URI reach
  kyubi when the user opens the authorization URL in Tor Browser, or
  must Tor accounts always paste the redirect URL back?
  [privacy-and-security.md] *Answered from source, 2026-12-01, not
  tested in a running Tor Browser:* it does not reach kyubi, so Tor
  accounts paste the redirect URL back. Tor Browser 16.0's
  `browser/app/profile/000-tor-browser.js` (branch
  `tor-browser-153.0esr-16.0-1`, commit `873a7d2e`, L11-21) sets
  `network.proxy.no_proxies_on` to `""`,
  `network.proxy.allow_hijacking_localhost` to `true` ("Allow proxies
  for localhost", tor-browser
  [#31065](https://gitlab.torproject.org/tpo/applications/tor-browser/-/work_items/31065))
  and `network.dns.disabled` to `true`, so a request to
  `http://127.0.0.1:<port>/` or `http://localhost:<port>/` goes to the
  bundled tor's SOCKS port instead of the loopback interface. tor's
  manual (`doc/man/tor.1.txt` on `main`, commit `38755f63`, L1189-1194)
  says `ClientRejectInternalAddresses`, default 1, makes tor refuse to
  connect to an internal address such as `127.0.0.1`, and an exit
  rejects private addresses by default as well
  (`ExitPolicyRejectPrivate`, L2403-2407). The redirect therefore fails
  in the browser, whose address bar still holds the URL with the
  authorization code, and the paste-back step of
  privacy-and-security.md's
  [Login without leaving Tor](privacy-and-security.md#login-without-leaving-tor)
  is the only route. Changing those preferences would let the redirect
  through, but it changes Tor Browser's fingerprint, so kyubi never asks
  for it. Unsettled: whether a future Tor Browser built on arti keeps
  this; arti's client refuses local addresses by default too
  (`address_filter.allow_local_addrs`, arti-client 0.48.0), so the
  answer is expected to hold (inferred).

- **Q37. Sessions in Windows Credential Manager.** Does a serialized
  `MatrixSession` or `OAuthSession` fit the 2,560-byte credential blob,
  and does `windows-native-keyring-store` 1.1.0 handle larger secrets?
  The design falls back to `session.enc` if not.
  [privacy-and-security.md] *Partly answered by tests, 2026-11-30:* a
  password login's `MatrixSession` fits. Against tuwunel v2.1.0 it
  serializes to 141 bytes in the form kyubi stores (`StoredSession` in
  `kyubi-matrix`, JSON with a kind tag), measured by the T1a test
  `session_from_a_password_login_fits_the_credential_blob` in
  `crates/kyubi-e2e/tests/keyring.rs`. Its parts were not printed
  separately: the user ID is `@peer-b-<8 hex>:hs.test`, 24 bytes, and
  the login asked for no refresh token, because matrix-sdk 0.20.0's
  `LoginBuilder` requests one only when the client handles refresh
  tokens (`login_builder.rs`, read 2026-11-30), which the peer client
  does not; kyubi's will, so its sessions add a refresh token. A user ID
  is at most 255 bytes and tuwunel's and Synapse's tokens are tens of
  bytes, so every password session should fit even with a refresh token
  (inferred). windows-native-keyring-store 1.1.0 does not handle larger
  secrets: `set_secret` refuses more than
  `CRED_MAX_CREDENTIAL_BLOB_SIZE` (2,560) bytes with `Error::TooLong`,
  and `set_password` encodes UTF-16, which halves the room
  (`src/utils.rs`, `validate_secret` and `validate_password`, read
  2026-11-30), so kyubi uses `set_secret`. The real Credential Manager
  agrees: the opt-in test `real_keyring_q37_round_trip`, under a service
  of its own (`kyubi-test-q37`, never `kyubi`), round-tripped the
  141-byte session, read its `persistence` back as `Local`, accepted a
  2,560-byte value and refused a 2,561-byte one as `TooLarge`, then
  deleted its entries; `cmdkey /list` showed none afterwards. The
  `session.enc` fallback is built and tested against a store with the
  same limit (`crates/kyubi-matrix/tests/storage.rs`). Left open: the
  size of an `OAuthSession`, since the harness has no OAuth login yet
  (T2).

- **Q38. Crash dumps on Windows.** Does
  `WerAddExcludedApplication(exe, FALSE)` also suppress WER LocalDumps
  an administrator configured? [privacy-and-security.md]

- **Q39. Native window handles in the pinned GPUI.** Does `gpui-pre`
  0.3.14 implement `raw_window_handle::HasWindowHandle` for `Window`, so
  kyubi can call `SetWindowDisplayAffinity` and set
  `NSWindow.sharingType`? [privacy-and-security.md]
  *Answered from source, 2026-11-29 (M1):* yes. `gpui-pre` 0.3.14
  implements `raw_window_handle::HasWindowHandle for Window`
  (`src/window.rs`, line 8112), so the screen-capture call needs no
  change to GPUI. Calling it waits on Q28 and the setting, and is
  untested. *Tested on Windows, 2026-12-01 (M4):* gpui-pre-windows
  0.3.14 answers with a `Win32WindowHandle` holding the `HWND`
  (`src/window.rs`, `impl rwh::HasWindowHandle for WindowsWindow`).
  `kyubi_ui::capture::apply` passes it to `SetWindowDisplayAffinity`,
  and `GetWindowDisplayAffinity` on the running window, read from
  outside the process, returned `0x11` (`WDA_EXCLUDEFROMCAPTURE`).
  GPUI's `Window` also has an inherent `window_handle()` returning its
  own `AnyWindowHandle`, so the trait method must be called by its path.
  macOS is untested.

- **Q40. Clipboard formats in the pinned GPUI.** Can `gpui-pre` 0.3.14's
  clipboard write custom formats (Windows registered formats,
  `org.nspasteboard.ConcealedType`, `x-kde-passwordManagerHint`)? If
  not, secret copies need platform clipboard code in `kyubi-ui`.
  [privacy-and-security.md]
  *Answered from source, 2026-12-07 (M6): no, on Windows.*
  gpui-pre-windows 0.3.14's `write_to_clipboard` (`src/clipboard.rs`)
  writes `CF_UNICODETEXT`, and for a string with metadata its own two
  registered formats ("GPUI internal text hash", "GPUI internal
  metadata"), and no format a caller names. So a secret copy bypasses
  GPUI: `kyubi_ui::secret_clipboard` opens the Windows clipboard itself
  and places the three marking formats beside the text. macOS and Linux
  were not read; there the copy is refused until their marking is built
  (TODO.md, "Secret copies on macOS and Linux").

- **Q41. Timeouts with a custom HTTP client.** When matrix-sdk 0.20 gets
  a `reqwest::Client` through `http_client()`, do `RequestConfig`
  timeouts still apply per request, or must every timeout be set on the
  reqwest builder? Tor needs longer connect timeouts.
  *Partly answered from source, 2026-11-28, untested:*
  `RequestConfig::timeout` applies per request to a custom client,
  `read_timeout` reaches only clients the SDK builds itself, and media
  downloads use `Duration::MAX`. Still open: a test must confirm it, and
  the Tor timeout values are not chosen. [privacy-and-security.md]
  *Answered by a test, 2026-11-30 (M2), for the timeout half:*
  `RequestConfig::timeout` applies per request to kyubi's own client.
  matrix-sdk 0.20.0's `execute_request` sets `request.timeout_mut()`
  from the request's config whatever client it was given
  (`src/http_client/native.rs`), and `ClientBuilder::build` applies
  `RequestConfig` timeouts to the client only when it builds the client
  itself (`HttpConfig::Settings`; an `HttpConfig::Custom` client is
  passed through, `src/client/builder/mod.rs`), so `read_timeout` never
  reaches kyubi's client. The T0 test
  `request_timeout_applies_to_kyubis_http_client` in
  `crates/kyubi-matrix/tests/account.rs` builds through
  `kyubi_net::make_http_client` and `build_client` against a mock
  `/whoami` delayed by 3 s: a 300 ms request timeout ends the request in
  under 2 s, and a 10 s one lets the response through.
  `make_http_client` therefore sets no client-wide timeout. Not settled
  by M2 (2026-11-30): the Tor timeout values, which wait on the Tor
  client (M4).

- **Q42. Does gpui-component fetch URLs?** Does `gpui-component` 0.11
  call `App::set_http_client` or `Application::with_http_client`, or
  fetch URLs itself (for example in its Markdown or HTML renderer)?
  Kyubi relies on GPUI's HTTP client staying `NullHttpClient`.
  [privacy-and-security.md] *Answered from source, 2026-11-29 (M1):*
  gpui-component 0.11.0 and gpui-base 0.11.0 never call
  `set_http_client` or `with_http_client` and hold no HTTP client. The
  only fetch is in gpui-kit-assets' `wasm_assets.rs`, compiled only for
  `target_family = "wasm"` (Q52). gpui-base's Markdown renderer turns an
  image destination into `ImageSource::Resource(Resource::Uri(..))`,
  which GPUI would load through its HTTP client, a `NullHttpClient` in
  kyubi, so the load fails and nothing leaves. A view that uses that
  renderer passes `with_image_source` with a resolver to kyubi's own
  media bytes, so no image is attempted from a URL (D16).

- **Q43. Multi-stroke edge cases.** On macOS and Linux, do ctrl-letter
  keystrokes carry a `key_char` that would arm GPUI's 1 s pending-input
  timeout inside text inputs? When escape is pressed during a pending
  sequence, does GPUI deliver escape to the focused element afterwards?
  [ui-and-keyboard.md] *Not settled by M1 (2026-11-30):* M1 ran on
  Windows 11 only, with no text input inside a pending sequence beyond
  the palette; the macOS and Linux half needs those platforms, and the
  escape half a test with a pending sequence over a focused input.

- **Q44. Composer overrides.** Do the composer's overrides of gpui-base
  `Input`'s enter, escape, up and tab, and parenthesized predicates such
  as `(Composer && empty) > Input`, parse and work without breaking IME
  composition or the input's own menus? [ui-and-keyboard.md]
  *Partly answered by a test, 2026-12-14 (M6 18D):* the bindings parse
  and win, and GPUI hands a key to them whether or not text is marked;
  whether a platform hands GPUI a key while its IME composes was read
  from gpui-pre 0.3.14's platform code (and, for Windows, inferred from
  Win32's input model) and is not tested. The tests are the four `q44_`
  GPUI tests in `crates/kyubi-ui/src/workspace/view_tests/composer.rs`,
  against gpui-base 0.11.0, passing on Windows 11 locally; their Linux
  run is CI's. No reading breaks the design, so the composer keeps the
  binding route ([D87](architecture.md#decision-records), proposed).
  - **Parsing and matching.** `(Composer && empty) > Input`,
    `(Composer && completing) > Input` and `Composer > Input` parse.
    `up` bound under the first runs in an empty field, and with text in
    the field gpui-base's own `up` moves the caret.
  - **Precedence.** Bound after `gpui_component::init`, kyubi's
    `Composer > Input` bindings of `enter`, `tab` and `escape` win over
    gpui-base's `Input` bindings of the same keys, and take their effect
    from the input: no newline from `enter`, no indent from `tab`. In
    the real composer `enter` sends the draft as typed and
    `shift-enter`, which kyubi does not bind, still breaks the line.
  - **The input's own menus.** A `TextareaState` has none that keys
    reach: `TextareaMode` keeps `InputModeKind`'s default
    `is_context_menu_open` (always false) and
    `handle_context_menu_action` (never consumes), and its right-click
    menu is the platform's (source, `src/input/base/kind.rs`).
  - **What the override takes from the input.** gpui-base's `escape`
    collapses extra cursors and commits an open composition
    (`unmark_text`, `src/input/base/state.rs`). kyubi's `escape` runs in
    its place: in the test, with text marked, `enter` and `escape` ran
    kyubi's actions and the composition stayed open with its preedit in
    the text, so a send then would carry the preedit. A test window
    gives every key to the bindings first
    (`Window::dispatch_keystroke`), so that is what GPUI does when the
    platform hands it the key.
  - **Whether the platform hands it the key** (source readings, not
    tested; *[inferred]*). macOS gives the key to the input context
    first while text is marked (`gpui-pre-macos`, `window.rs`,
    `is_composing`). X11 forwards every key press to the XIM server and
    handles only what it gives back (`gpui-pre-linux`, `x11/client.rs`,
    `filter_event` and `forward_event`). Windows rests on Win32's input
    model, outside GPUI's source and not checked here: an IME takes a
    key in the message loop before the window sees it, and the window
    gets `WM_KEYDOWN` with `VK_PROCESSKEY` in its place. GPUI's parsing
    (`gpui-pre-windows`, `events.rs`, `parse_normal_key`) names no
    keystroke for a virtual key outside its table unless
    `MapVirtualKeyW` gives it a character (`keyboard.rs`,
    `get_key_from_vkey`); what that gives for `VK_PROCESSKEY` was not
    checked. With no keystroke `handle_keydown_msg` returns without
    dispatching anything. GPUI's Wayland client was not read for it;
    under text-input-v3 the compositor's input method is expected to
    take the keys while it composes.
  - **Not tested.** A real IME on any platform (Microsoft IME, IBus,
    fcitx, macOS's input methods), and `escape` with extra cursors in
    the composer, which kyubi's binding now takes before gpui-base can
    collapse them.

- **Q45. Layout-dependent keys.** Do bindings written as `?`, `<`, `>`,
  `+`, `:` and `alt-1..9` match as intended on non-US keyboard layouts
  and on macOS (where Option-digit types a character)?
  [ui-and-keyboard.md] *Not settled by M1 (2026-11-30):* the M1 bindings
  were exercised only on a US layout on Windows 11; non-US layouts and
  macOS remain untested.

- **Q46. Relative `$schema` paths.** Do editors (VS Code's JSON language
  service in particular) resolve a relative `"$schema"` path in a JSONC
  file from the file's own location? Kyubi writes relative paths so no
  file carries an absolute path containing a username.
  [configuration.md] *Answered by a test, 2026-12-01:* yes, in VS Code.
  The `vscode-json-languageservice` library resolves a relative
  `$schema` against the document's URI only through a `workspaceContext`
  its host supplies, and VS Code's JSON server supplies one that
  resolves from the document's directory. With that function,
  `./schemas/x`, a bare `schemas/x` and `../../schemas/x` all loaded the
  schema and applied it; without a context the path did not resolve.
  Tested with the library's npm `latest` (6.0.0-next.3) under Node on
  synthetic `file:` URIs, not in the editor; other editors depend on
  their host and were not checked
  ([research/json-schema-relative-paths.md](research/json-schema-relative-paths.md)).
  kyubi writes `./schemas/...` in `<config>` and `../../schemas/...` in
  profile and account directories (`kyubi_settings::schema::new_file`).

- **Q47. Reopening a timeline after a gate change.** When a gate change
  alters a timeline's composed event filter, what does reopening it cost
  (re-pagination, event-cache reads), and can the scroll position be
  restored by event ID? Measure with a large room.
  [features-and-mscs.md] *Answered by a test, 2026-12-14:* a rebuild
  asks the homeserver for nothing it held before, and its rows come from
  the event cache. Where they start depends on whether the room's event
  cache shrank in between, so an anchor's row may arrive only once pages
  reach it again. In `kyubi-matrix`'s T0 test
  `actor_timelines::a_rebuilt_timeline_reads_the_store_and_asks_the_homeserver_nothing`
  (a started actor over `MatrixMockServer`, matrix-sdk 0.20.0 with its
  SQLite event-cache store; a room of 400 messages, the last 20 synced,
  paged back to 339 or 359 rows), the actor's rebuild (`OpenTimeline`
  with another claim set) sent, in every local run, a first batch
  holding the last chunk alone, the 20 synced messages; its fill
  (`FIRST_SCREEN`, 30) added 30 more from the store with no `/messages`
  request; and paging back to the old timeline's depth, 15 or 16 pages
  of `PAGE`, read the store as well, with one `/messages` request for
  the page that crosses below that depth. Read in the source, not
  measured: the shrink to the last chunk is asked of a background task
  when the old timeline's event-cache subscriber is dropped, and that
  task shrinks only if no subscriber is there when it runs
  (`event_cache/caches/subscriber.rs`, `Drop for Subscriber`;
  `caches/room/state.rs`, `auto_shrink_if_no_subscribers`). When the new
  timeline subscribes first, or another subscriber of the room's cache
  is alive (a thread timeline, say), the first batch holds every event
  the cache held; the test accepts that outcome too. Not measured: a
  room whose last sync left a gap, an encrypted room, a real homeserver,
  and a client built again (Threads, case (2) in TODO.md).

- **Q48. Raw JSON of encrypted items.** For an item that arrived
  encrypted, does `original_json()` / `latest_json()` return the
  decrypted event that module renderers need, or the `m.room.encrypted`
  envelope? [features-and-mscs.md] *Answered by a test, 2026-12-06:* the
  decrypted event. In the T1a test
  `polls::an_encrypted_poll_is_tallied_voted_on_and_ended`
  (matrix-sdk-ui 0.20.0, tuwunel v2.1.0) a peer's poll start that
  arrived encrypted gives a row whose source is marked encrypted and
  whose JSON has the type `org.matrix.msc3381.poll.start` and not
  `m.room.encrypted`; the polls module's conversion reads it and the
  round votes, ends and creates a poll there. The earlier attempts
  failed on trust, not on the JSON: under kyubi's MSC4153 defaults
  neither side shares a room key with, or accepts one from, a device its
  owner never cross-signed, and the test's peer now bootstraps
  cross-signing.

- **Q49. Reactions on custom-type items.** Does matrix-sdk-ui 0.20
  aggregate `m.reaction` onto `MsgLikeKind::Other` items, or must
  modules aggregate reactions themselves? [features-and-mscs.md]
  *Answered by a test, 2026-12-14:* it aggregates them. In
  `kyubi-matrix`'s T0 test
  `custom_reactions::a_custom_item_carries_its_reactions` (matrix-sdk-ui
  0.20.0 over `MatrixMockServer`, the timeline built with the actor's
  options and its filter with no module active), an event of a custom
  message-like type becomes a `MsgLikeKind::Other` item whose reactions
  hold a remote `m.reaction` to it, grouped by key and then by sender,
  whether the reaction arrives in the sync that brings the event or in a
  later one; a redaction of a reaction takes it out, and the item stays
  `Other` throughout. Not covered: the account's own reactions sent
  through the timeline (local echoes), an encrypted custom event, and
  reactions that arrive by back-pagination before their event. The order
  of a row is not part of this answer ([Q224](#for-the-user)).

- **Q50. Verifying through the whole graph.** Does `cargo verus verify`
  (and `cargo verus build`) work through the root workspace graph, GPUI
  and matrix-sdk included, in acceptable CI time, or should verification
  narrow to `-p kyubi-core`? Which build produces release binaries:
  `cargo verus build --release` or plain `cargo build --release`?
  [verification.md] *Partly answered by a test, 2026-11-29:* it works,
  and verification narrows anyway.
  `cargo verus verify --workspace --fwd-verus-args-to roots --check-toolchain -- --no-cheating -V check-api-safety`
  checks the whole root graph (768 crates, GPUI and matrix-sdk included)
  through the Verus wrapper and exits 0, in 22 min 59 s cold on the
  development machine while two other cargo runs shared the CPU. The
  `-p kyubi-core` gate takes about a minute and checks the same verified
  code, so `just verify` and CI use `-p` for `kyubi-core` and
  `kyubi-socks`. Still open: which build produces release binaries. No
  release build has run; plain `cargo build --release` is the proposal,
  because the erasure build is tested (Q13) and verification is a
  separate gate. *Island crates, measured 2026-12-07:* with
  `verify = true` and an empty `verus!{}` block,
  `cargo verus verify -p kyubi-settings` took 2 min 37 s cold (120
  crates through the Verus driver) and `-p kyubi-media` 49 s (84
  crates), in a worktree's `target/quick`, which grew by about 0.3 GB,
  on the development machine beside other builds; `just verify` runs
  both. `kyubi-matrix` and `kyubi-tor` were not run there: CI's `verify`
  job runs them through `just verify-heavy`, which had not run yet. A
  crate with only a binary target verifies, and a verified dependency
  listed under `trusted_crates` is compiled without being verified again
  while its specifications stay usable (scratch crates).
  *Noted 2026-12-18:* release builds have run since 2026-12-03, every
  one with plain `cargo build --release`: `release-check.yml` on CI, the
  local `just release-check` of 2026-12-14, and `app.yml`, which builds
  the installed app since 2026-12-17 (D93). The question stays open
  until that practice is recorded as its answer.

- **Q51. `--no-cheating` and vstd.** Does
  `cargo verus verify -- --no-cheating` fail on vstd, because
  cargo-verus forwards arguments to every verified package and
  `rust_verify` rejects `--is-vstd` with `--no-cheating`? Does
  `--fwd-verus-args-to roots` avoid it, and does
  `trusted_crates = ["vstd"]` save meaningful time? Read from source,
  not yet run. *Measured, 2026-11-29:* a cold `cargo verus verify` of a
  one-function crate also verifies `vstd` (2,354 obligations), and the
  run took 3 min 26 s on the development machine, so skipping `vstd`
  with `trusted_crates` is worth testing. [verification.md]
  *Answered by a test, 2026-11-29:* yes, yes and yes. Without
  `--fwd-verus-args-to roots`, `cargo verus verify -- --no-cheating`
  fails on `vstd` with "`--is-vstd` is not allowed with
  `--no-cheating`". With it, the run passes and re-verifies `vstd`
  (2,354 verified) when the crate lacks `trusted_crates`: 5 min 55 s,
  while another build shared the CPU. With `trusted_crates = ["vstd"]`,
  as `kyubi-core` and `kyubi-socks` now have it, `vstd` is compiled but
  not verified, and the gate on `kyubi-core` took 59 s including
  compiling Verus's crates. `just verify` uses `-p` with roots.

- **Q52. The first Windows build.** Does the vendored `gpui_tokio`
  compile against `gpui-pre` 0.3.14 and `gpui-pre-util` with only the
  renames? Settle it with the first MSVC build of the whole graph
  (bundled SQLite, aws-lc-rs) and the feature-unification audits: no
  reqwest system proxy, one GPUI, one TLS provider. [dependencies.md]
  *Answered by a test, 2026-11-29:* yes.
  `cargo build --workspace --locked` of the root graph (1,200 packages
  in the lockfile) exits 0 on Windows (MSVC) in 17 min 6 s cold, with
  the vendored `gpui_tokio` changed only by its header and two inner
  attributes. aws-lc-sys assembles with the installed NASM (Q29), and
  SQLite is bundled. The audits
  ([dependencies.md](dependencies.md#feature-unification-audits)) pass
  on the Windows, Linux and macOS targets: no `system-proxy`, one
  `gpui-pre` (0.3.14), aws-lc-sys present, ring absent, no native-tls in
  either workspace, no `prefer-post-quantum`, no jsonschema resolvers,
  one moxcms, no reqwest in `tor/`. With `--target all`, ring and a
  second HTTP client (`gpui-pre-reqwest` 0.12.15) appear, both only
  under `cfg(target_family = "wasm")` in gpui-kit-assets, a target kyubi
  does not build. `tor/` also builds (`cargo build --workspace` exits
  0). Two more native-target facts: `quinn`, `quinn-udp` and `rav1e` are
  in the lockfile but reachable on no native target, and `image` gets
  `exr`, `tiff`, `dds`, `rayon` and seven other features from `gpui-pre`
  and `gpui-pre-windows`, far beyond kyubi-media's `jpeg`, `png`, `gif`
  and `webp` (TODO.md, *Workspace*).

- **Q53. `inventory` under `forbid(unsafe_code)`.** `inventory::submit!`
  expands an unsafe block, an `unsafe extern "C"` function and
  `link_section` statics into the calling crate. Does a crate that uses
  it compile under `#![forbid(unsafe_code)]` on Rust 1.100.0? If not,
  the unsafe policy needs a reasoned exception for macro-generated
  registration. [rust skill] *Answered by a test, 2026-11-29:* it
  compiles. A temporary `inventory::collect!` and `inventory::submit!`
  in `kyubi-feature-api` under `#![forbid(unsafe_code)]` built with
  `CARGO_BUILD_WARNINGS=deny` on Windows. The expansion does contain
  `unsafe extern "C" fn` and an `unsafe` block. rustc does not report
  `unsafe_code` inside the expansion of another crate's `macro_rules!`,
  which is inferred from how the lint behaves and was not read in
  rustc's source. Linux and macOS expand the same body under other
  `link_section` attributes and are untested until CI runs.
  `kyubi-feature-api` and `kyubi-settings` now carry
  `#![forbid(unsafe_code)]`.

- **Q54. `disallowed-methods` across the workspace.** How does clippy
  treat a disallowed path such as `reqwest::Client::builder` in a crate
  that does not depend on reqwest: error, warning, or silence? Settle it
  with a canary that proves the lint fires outside `kyubi-net`. [rust
  skill] *Answered by a test, 2026-11-29:* silence. Clippy on
  `kyubi-core`, which loads none of reqwest, matrix-sdk, GPUI or jiff,
  is clean under the full root `clippy.toml`. The canary in
  `lint-canary/` loads reqwest but none of the others, and clippy
  reports each of its six disallowed paths (`reqwest::Client::new`,
  `reqwest::Client::builder`, the `reqwest::Client` type,
  `std::net::TcpStream::connect`, `std::net::UdpSocket` and
  `std::thread::sleep`) and nothing about the unloaded crates' entries.
  An entry for a loaded crate whose path does not resolve does warn:
  `tokio::task::block_in_place` without tokio's `rt-multi-thread`
  feature, now marked `allow-invalid`. `just lint` fails if the canary
  passes clippy.

- **Q55. The edition of verified crates.** `vstd` is edition 2021, while
  the rest of the graph is 2024. Does a `verify = true` crate in edition
  2024 verify and build under cargo-verus on the pinned release? [rust
  skill] *Answered by a test, 2026-11-29:* yes. `kyubi-core`, edition
  2024 through `[workspace.package]`, verifies under
  `cargo verus verify --no-cheating` and builds with plain cargo, and so
  did the Q13 probe inside it. `vstd` stays edition 2021 in the same
  run.

- **Q56. Workspace lints on verified crates.** Does the workspace lint
  table (clippy `all` and `pedantic`, the restriction lints,
  `unexpected_cfgs` for `verus_only`) pass on a crate whose code is
  inside `verus!`? Verified crates must inherit it, because Cargo
  forbids mixing `[lints] workspace = true` with crate-level keys. [rust
  skill] *Answered by a test, 2026-11-29:* it passes, and the lints do
  reach inside `verus!`. With the probe of Q13 in `kyubi-core`, clippy
  and rustc reported a deliberate `.unwrap()` (`clippy::unwrap_used`)
  and a missing doc comment (`missing_docs`) on a function inside
  `verus!`, and were clean once both were removed. One exception: under
  `cargo verus verify`, `verus!` adds undocumented `pub` methods
  (`is_A`, `get_B_0`, ...) to every `pub` enum, so `missing_docs` warns
  there and only there. `just verify` therefore runs with
  `CARGO_BUILD_WARNINGS=warn`, while clippy, rustdoc and the plain build
  keep denying warnings on the source.

- **Q57. Build-script allowlist.** Should `deny.toml` adopt cargo-deny's
  `[bans.build]` allowlist of crates permitted to run build scripts?
  Decide once the first lockfile shows them. [rust skill]
  *Answered, 2026-11-29:* yes. The two lockfiles hold 134 crates with
  build scripts (124 in the root graph, 60 in `tor/`). `deny.toml` lists
  them in `allow-build-scripts`, so a new build script is reviewed
  before it runs, and sets `executables = "deny"`; no crate in either
  graph ships a native executable.

- **Q58. Testing the appearance glue.**
  `TestWindow::simulate_appearance_change` is not reachable from
  downstream crates in `gpui-pre` 0.3.14. The design moves the decision
  into `kyubi-core` and tests the workspace method directly, which
  leaves one line of glue to an upstream change or a manual check per
  OS. Is there a better seam? [gpui skill]
  *Partly answered by a test, 2026-11-30 (M1):* the decision is
  `kyubi_core::appearance::resolve` (AP-1, verified) and the glue is the
  `WindowAppearance` match in `kyubi-ui`, run from
  `observe_window_appearance`. A manual check on Windows 11 in dark
  mode: `kyubi-ctl snapshot` reported `"appearance":"dark"` and the
  screenshot showed the dark theme. No better seam was found; the change
  callback stays checked by hand per OS.

- **Q59. Lifetime of decrypted images in GPUI.** Images handed over as
  `ImageSource::Image` go into the app's asset cache keyed by a hash of
  their bytes, with no eviction tied to view release. Does
  `Image::remove_asset`, or `ImageSource::Render` plus
  `App::drop_image`, actually free decoded data and textures when a
  panel closes? [gpui skill] *Not settled by M1 (2026-11-30):* M1's
  panels draw no images; it is settled with media in the timeline.

- **Q60. Restoring component default bindings.** After
  `App::clear_key_bindings`, how are gpui-component's and gpui-base's
  own default bindings restored when their init functions are
  crate-private? The proposal (snapshot the bindings right after
  `gpui_component::init` and re-add them first on every keymap rebuild)
  is untried. [gpui skill] *Not settled by M1 (2026-11-30):* M1 binds
  its keymap once, after `gpui_component::init`, and never rebuilds it,
  so the restore was not exercised. It is settled with the keymap
  loader. *Answered by a test, 2026-12-23
  ([D531](architecture.md#decision-records)):* the proposal works.
  `kyubi-ui` copies every binding of the keymap once the component
  library, the preset and the modules have bound theirs, and each read
  of the user's file clears the keymap, binds the copy and then the
  file's entries. The test
  `keymap::user::tests::a_read_starts_from_the_built_in_bindings` counts
  the same bindings before and after.

- **Q71. Restoring an account offline.** `ClientBuilder::build()` with
  sliding-sync discovery needs the network. How does an account restore
  and show its cached rooms while offline? [matrix-sdk skill]
  *Not settled by M2 (2026-11-30):* M2 adds accounts by login only.
  `build_client` uses `VersionBuilder::Discover`, which needs the
  network (gotcha 7), and restoring an account at startup, online or
  offline, is not built yet: accounts are not written to the registry
  ([TODO.md](../TODO.md), the account actor). *Answered by a test,
  2026-12-07 (M6 R7-A; [D73](architecture.md#decision-records),
  proposed):* a restore builds the client with `Versions::Stored`, which
  reads the `/versions` answer matrix-sdk 0.20.0 keeps in the account's
  own state store from its last request made with the account's token
  (`Client::supported_versions`, `client/mod.rs` L2643-L2735, read
  2026-12-07), and chooses the version from it as
  `VersionBuilder::Discover` does; only a store that holds no answer
  asks the server. The registry stays as it was. `kyubi-matrix`'s test
  `restore::an_added_account_restores_offline_with_its_stored_rooms`
  adds an account through the account manager against a mock server,
  stops it, drops the server and restores the account with a new
  manager: the client is built, the session restored and the room list
  shows the room the store holds. A restore whose store holds no answer
  still needs the server; what it then shows is [Q227](#for-the-user).

- **Q72. Offline mode versus staggered restarts.** `SyncService` offline
  mode probes and brings every account back within about a second, which
  defeats D11's independent delays. Use it, or restart each account
  actor after its own random delay? [matrix-sdk skill]
  *Not settled by M2 (2026-11-30):* the actor builds `SyncService`
  without `.with_offline_mode()`, so it uses neither option yet. It
  reports the SDK's `Offline` and `Error` states as account states, and
  nothing restarts it. The choice waits for the restart design and the
  core's D11 timing schedule. *Answered 2026-12-07 (M6 R7-A;
  [D73](architecture.md#decision-records), proposed):* the second.
  Offline mode stays off, as D11's independent delays require, and every
  start of several accounts at once goes through the core's
  `startup_schedule`: at application start since 2026-12-07, each
  restored account's actor after its own delay. Restarting an account
  whose sync stopped on an error or went offline is not built: when to
  try again is a decision over plain data that the core does not have
  yet ([TODO.md](../TODO.md), timed delays). Until then such an account
  stays in the state the core gave it, with the rooms its store holds.

- **Q73. An authenticated-only media fetcher.** How is the media fetcher
  built so it can never fall back to unauthenticated media endpoints,
  and how are its caches keyed per account? [matrix-sdk skill,
  privacy-and-security.md] *Not settled by M2 (2026-11-30):* M2 shows no
  media, and `build_client` kept the SDK's `DefaultMediaFetcher`. The
  fetcher waited for the media work. *Settled for avatars, 2026-12-16:*
  `kyubi_matrix::account::avatars::AuthenticatedMedia` is a
  `MediaFetcher` that sends only the two authenticated requests and
  fails where the server does not know them. Each account's goes through
  its own client and keeps what it fetched in that account's media
  cache, and the interface holds images by account, so none is shared.
  `build_client` gives it to every client in place of the SDK's
  `DefaultMediaFetcher`. It decrypts an encrypted file as that one does:
  the SDK fetches the room keys of shared history (MSC4268) through it.
  Unlike that one it gives up on such a file after 60 s.

- **Q74. Loopback homeservers in tests.** The accepted homeserver URLs
  allow `http://` only for `.onion` hosts, but matrix-sdk's
  `MatrixMockServer` and local test homeservers serve plain HTTP on
  loopback. How do tests pass without weakening the production rule?
  [matrix-sdk skill] *Answered, 2026-11-30 (M2):* by design 1 of
  [testing-and-automation.md](testing-and-automation.md#harness-homeservers-and-the-https-rule),
  built and tested. `policy_check` takes the harness allowlist as plain
  data (NP-1), and `kyubi_matrix::account::build_client` asks it before
  any request. With the mock server's URL on the list, kyubi's own
  constructor builds a client for its plain-HTTP loopback URL
  (`build_client_admits_a_harness_homeserver`); with no list the same
  URL is refused as `homeserver_scheme`, and with a list that does not
  name it as `not_on_harness`, before any request reaches the server
  (`build_client_refuses_plain_http_outside_the_harness`), both in
  `crates/kyubi-matrix/tests/account.rs`. The T1a tests pass the
  fixture's homeserver as the list and log in to tuwunel through the
  same constructor. In the app, `kyubi` passes the harness file's list
  exactly when the core's `choose_secret_store` picks the fixture store,
  whose conditions are D26's (ST-3), and the empty list otherwise. The
  production rule is unchanged.

- **Q75. gpui-base's test support.** Is gpui-base's `test_support`
  module (and gpui-kit's query helpers) suitable for kyubi's
  accessibility assertions under `gpui-pre`? [gpui skill]
  *Partly answered from source, 2026-11-30 (M1):* gpui-base 0.11.0's
  `test_support` is "opt-in headless observation built exclusively on
  public GPUI APIs": elements registered with `.test_support()` expose
  their role, label, value, states, bounds and visibility to a test. It
  needs no test-only state in the app, so it suits kyubi's assertions.
  Not yet used by a kyubi test. *Answered 2026-12-22:* it is not needed.
  gpui 0.3.0's test window implements `a11y_init`, so a view test
  connects a reader with `simulate_accessibility_activation` and reads
  GPUI's own tree with `debug_a11y_tree_json`, for every element and
  without a feature that `cargo deny` refuses. Built as `kyubi-ui`'s
  `workspace/contract_tests.rs`
  ([testing-and-automation.md §4](testing-and-automation.md#4-gpui-view-tests)).

- **Q76. Revocation checks outside the proxy.** On Windows, and possibly
  macOS, the platform certificate verifier can fetch CRLs or OCSP
  responses itself, outside the account's proxy and outside Tor. Does
  it, and should Tor and proxy accounts use a bundled root store without
  OS revocation fetching? If a bundled root store is used, which store
  and which crate (reqwest's `tls_certs_only` with webpki roots, for
  example)? [research/privacy-third-party-egress.md]
  *Partly answered by building it, 2026-12-01 (M4):* the second half.
  Tor accounts use a bundled root store: `webpki-root-certs` 1.0.12
  (Mozilla's roots as DER) through reqwest's `tls_certs_only`, which
  selects rustls's own verifier and fetches nothing. A client keeps the
  platform verifier only with the core's permit for
  `OsFetch::Revocation`, which the core gives under `direct` only
  ([privacy-and-security.md](privacy-and-security.md#the-one-http-client-constructor)).
  Not answered: whether the platform verifier actually fetches outside
  the proxy on Windows or macOS. That needs an OS-level capture or a
  test CA with a loopback CRL or OCSP URL installed in the user's trust
  store, which this work did not do. `proxy` waits on its route;
  `direct` keeps OS revocation and enterprise roots.

- **Q77. WebRTC with relay-only ICE.** With `ice_transport_type` relay,
  does libwebrtc still open TURN allocations on every interface,
  exposing the ISP address under split tunnelling? Does forced relay
  work against LiveKit's built-in TURN?
  [research/privacy-third-party-egress.md]

- **Q78. IME and on-screen keyboard cloud suggestions.** Do Windows IME
  cloud suggestions or touch-keyboard prediction send composer text off
  the machine, and can a GPUI input opt out?
  [research/privacy-third-party-egress.md]

- **Q79. The rustls extension order seed.** Is rustls's ClientHello
  extension order seeded per connection or per client configuration? If
  per configuration, a stable order could link an account's
  reconnections across Tor circuits.
  [research/privacy-fingerprinting.md]
  *Answered by a test and the source, 2026-12-01 (M4):* per connection.
  rustls 0.23.46 draws the seed with
  `random_u16(config.provider.secure_random)` each time it starts a
  handshake (`src/client/hs.rs` L127) and sorts the order-insensitive
  extensions by a hash of that seed (`src/msgs/handshake.rs`,
  `order_insensitive_extensions_in_random_order`). The test
  `direct_client_hello_matches_the_golden_fingerprint` in
  `crates/kyubi-e2e/tests/tls.rs` saw 9 distinct extension orders over 9
  ClientHellos from three clients, three connections each, and asserts
  that the order changes. The order does not link an account's
  reconnections; JA4, which sorts extensions, stays the same.

- **Q86.** Does `Window::render_to_image()` work on a live Windows
  window, including hidden, minimized, occluded and rescaled windows,
  and on macOS? [testing-and-automation.md]
  *Partly answered by a test, 2026-11-29 (M1):* yes for a visible,
  unoccluded window on Windows 11 with the DirectX renderer.
  `gpui-pre-windows` 0.3.14 implements it (`directx_renderer.rs`), and
  `kyubi-ctl screenshot` wrote a 1200 by 780 PNG of the live window that
  showed the rendered frame. It needs `gpui-pre-platform/test-support`,
  which `kyubi`'s `automation` feature enables. Hidden, minimized,
  occluded and rescaled windows, and macOS, are untested.
  *Partly answered by a test, 2026-11-30:* a minimized window works.
  Launched with `--window minimized`, or shown and then minimized by
  hand, kyubi kept answering actions and keystrokes, and
  `kyubi-ctl screenshot` wrote a 1200 by 780 PNG of the current frame,
  including edits made after minimizing (GPUI keeps the drawing
  surface's size while minimized: gpui-pre-windows 0.3.14, `events.rs`,
  `handle_size_msg`). A window that was never shown (`show: false`)
  renders a 1 by 1 image, so `kyubi-ctl` does not offer that mode.
  Occluded and rescaled windows, and macOS, are still untested.

- **Q87.** Can GPUI's AccessKit tree be activated deterministically for
  the in-app endpoint, for example by an in-process `WM_GETOBJECT` on
  Windows or by setting `org.a11y.Status.IsEnabled` on Linux, or does it
  need an external client, or an upstream test-support switch (a
  `[patch]` is awkward under gpui-component's exact pin,
  [Q4](#settled-by-a-test-or-prototype))? [testing-and-automation.md]
  *Partly answered from source, 2026-11-30 (M1):* `gpui-pre` 0.3.14 has
  no public switch. The window builds its tree only after the platform's
  `a11y_init` activation callback fires, which happens when an assistive
  client connects (`window.rs`, the `A11yCallbacks` set up in
  `Window::new`); `is_a11y_active` and `debug_a11y_tree_json` only read
  the state. So the in-app endpoint needs an external client such as
  xa11y over UI Automation (or an in-process `WM_GETOBJECT`, which is
  `unsafe`, Q28), or an upstream switch. Untested.
  *Answered by a test, 2026-12-03 (M6):* an external client is enough,
  and it is deterministic. `kyubi-ctl a11y` attaches to the app's
  process through xa11y (`App::by_pid`, over UI Automation), which
  activates the tree even of a minimized window. It then polls the
  endpoint's `a11y_dump` until the tree holds more than its root, which
  took under a second on Windows. The app still has no switch of its
  own. Linux is [Q89](#settled-by-a-test-or-prototype).

- **Q88.** On Windows 11, does a fresh kyubi window expose a populated
  UIA tree with the expected AutomationIds to xa11y without switching
  windows, and do Invoke and `ValuePattern.SetValue` reach `on_click`
  and gpui-component's Input? [testing-and-automation.md]
  *Partly answered by a test, 2026-12-03 (M6):* yes for the tree and
  `SetValue`. Invoke reaching `on_click` is still open: it was not
  exercised, and three limits apply. A fresh window that
  `kyubi-ctl launch` started minimized was never shown or switched to.
  Once xa11y attached by process ID, GPUI's tree held its 20 nodes, and
  the UIA tree carried every structural `accessibility_id` as an
  AutomationId: `kyubi.region.centre`, `kyubi.dock.left`,
  `kyubi.group.0.0`, `kyubi.panel.start.2`, `kyubi.panel.navigator.1`,
  `kyubi.status` and the palette's; with accounts, the composer,
  timeline rows and navigator entries too. `ValuePattern.SetValue`
  reached gpui-base's `Input`, where the palette query filtered, and its
  `Textarea`, where the composer's draft took the text (in the GUI
  tier). No kyubi control is invocable in AccessKit's sense yet, and
  GPUI's fallback for a Click with no handler of its own, a synthesized
  mouse click at the node's centre, was not isolated, because palette
  entries register their own handler. Evidence: the `a11y` tier of
  `just e2e` (`crates/kyubi-e2e/tests/a11y.rs`), on Windows 11 Home
  10.0.26300. The limits:
  1. A minimized window does not draw by itself, so the OS tree shows a
     change only after the app draws. The endpoint's `session` request,
     which `kyubi-ctl` sends before every read of the OS tree, draws a
     frame.
  2. xa11y's `Locator` actions refuse every element of a minimized
     window as not visible (`hidden_reason` `window_minimized`),
     although the patterns work. `kyubi-ctl` acts on the resolved
     `Element` instead.
  3. AccessKit 0.24 gives InvokePattern only to clickable nodes with no
     selected, toggled or expanded state (`accesskit_consumer` 0.38,
     `Node::is_invocable`). Palette options carry `aria_selected`, so
     they get SelectionItem instead. Its `Select` sends AccessKit's
     Click only when the option is not already selected, and is a silent
     no-op on the selected one. `Select` on an unselected option reached
     its Click handler, and the palette ran the action.

  *Set up, not yet run, 2026-12-07 (M6 R11-C):* the start panel's
  accounts button (`kyubi.panel.start.<p>.accounts`) is the first kyubi
  control that is invocable in AccessKit's sense: a `Button` with an
  `on_click` that dispatches `workspace::OpenAccountManager`, no
  selected, toggled or expanded state, and no accessibility Click
  handler of its own, so UIA Invoke on it takes GPUI's fallback, the
  click synthesized at the node's centre (`gpui-pre` 0.3.14
  `Window::handle_a11y_action`). The `a11y` tier's Invoke test
  (`invoke_reaches_an_on_click_in_a_minimized_window`) checks that the
  button is invocable in GPUI's tree, prints its node and its `find`
  output, presses it in the minimized window and waits for an account
  manager in the snapshot. Its first run on Windows answers the open
  half; until then it stays open.

  *Answered by a test, 2026-12-14 (M6 task 18C):* yes. UIA Invoke on the
  start panel's accounts button, in a window `kyubi-ctl launch` started
  minimized, took GPUI's synthesized click and reached the button's
  `on_click`: the account manager opened. The Invoke test passed in the
  `a11y` tier that ci.yml's `gui-windows` job now runs on a hosted
  `windows-2025` runner, CI run 49297622598. That its window was still
  minimized at the press is *[inferred]*: nextest prints no output for a
  passing test, and in the same job the contract test's window, launched
  the same way, was reported minimized (`window_minimized`, at y =
  -32000). A local run of the tier's tests on Windows 11 passed it too,
  but there the contract test's window was reported visible, so that run
  says nothing of a minimized window. On Linux the same test (AT-SPI
  `click`, the window shown under Xvfb) passed in a11y-linux run
  49219695859. A control with only an `on_click` needs no accessibility
  Click handler of its own for Invoke. The same run found that UIA
  refuses `RangeValue.SetValue` on a split divider,
  [Q314](#waiting-on-upstream).

- **Q89.** Does Xvfb with `at-spi-bus-launcher` and `IsEnabled = true`
  activate `accesskit_unix` without Orca, so the AT-SPI smoke test can
  run on a stock GitHub runner? [testing-and-automation.md]
  *Not settled, 2026-12-03 (M6):* `.github/workflows/a11y-linux.yml`
  runs exactly that variant (Xvfb with Mesa lavapipe, a session bus,
  `at-spi-bus-launcher`, `IsEnabled` set and read back, no Orca),
  nightly, by hand and on a push to master that touches the
  accessibility code. Its log's `Q89-RESULT` line answers this once it
  has run: `populated`, `tree-root-only`, `tree-not-activated`, or
  `window-did-not-start`, which answers
  [Q100](#settled-by-a-test-or-prototype) instead.
  *Answered by a test, 2026-12-03:* yes. On `ubuntu-26.04` the probe
  printed `Q89-RESULT populated`: with Xvfb, a session bus,
  `at-spi-bus-launcher` and `IsEnabled` set, and no Orca,
  `accesskit_unix` built kyubi's tree and xa11y found the workspace's
  regions by role and name. The a11y tier then passed there (both tests,
  run 47195747630 on db2f80c) once two launch faults were fixed: the
  tier ran each window shown, since Xvfb has no window manager to draw a
  minimized one, and the endpoint's Unix socket moved out of a fixture
  path longer than `sun_path` holds (99fcb87). One limit holds on Linux
  only: `set-value` cannot write text, because `accesskit_atspi_common`
  0.19.1 implements no AT-SPI `EditableText`, which xa11y-linux 0.16.2
  writes through (both read in the locked source, 2026-12-03); the Linux
  tier types the value through the keymap instead. GPUI's main branch is
  on accesskit_unix 0.24, whose `accesskit_atspi_common` has it (read
  2026-12-23; upstream wait `accesskit-editable-text`).

- **Q90.** Do GitHub's Windows runners allow `auditpol` and firewall
  changes, and do Filtering Platform events 5156 and 5157 record
  loopback connections? [testing-and-automation.md]
  *Not settled, 2026-12-01 (M4):* there is no CI remote, and the
  development machine's sessions are not elevated, so
  `just leak-test --os` prints
  `SKIPPED tier=leak-os reason=not-elevated`. The OS-level tier is not
  built: with rights it prints `reason=not-built-yet`. Settling this
  needs a Windows runner or the user's go-ahead to change the audit
  policy on this machine. *Answered by a test, 2026-12-02:* yes to both
  changes, and 5156 records loopback; a firewall block rule does not
  filter loopback. The hand-started workflow `probe-q90`
  (`.github/scripts/probe-q90.ps1`) ran on `windows-2025` (run
  46937625224): the job is elevated; `auditpol /set` for Filtering
  Platform Connection exits 0 and reads back as Success and Failure; one
  loopback TCP connection produced two 5156 events naming its port (the
  connect and the accept, filter origin "AppContainer Loopback", with
  both addresses 127.0.0.1 and the process's image path); an outbound
  block rule for one loopback port was added and removed, but the
  connection to that port still succeeded and no 5157 event appeared. So
  the OS-level tier can audit every connection, loopback included,
  through 5156, and its block rule works only on non-loopback addresses,
  as testing-and-automation.md already plans.

- **Q91.** Can matrix-sdk 0.20 register through the registration-token
  UIAA stage against tuwunel v2.1.0 and continuwuity v26.9.4 without
  custom code? [testing-and-automation.md]
  *Partly answered by a test, 2026-11-30, for tuwunel v2.1.0:* yes, with
  the SDK's own API and ruma types, and no request of kyubi's own. A
  `POST /v3/register` without `auth` returns HTTP 401 with one flow,
  `{"stages": ["m.login.registration_token"]}`, and a session (`curl`
  with `-w '%{http_code}'` against a `just e2e-up` server, 2026-11-30).
  `Peer::register` in `crates/kyubi-e2e-peer` sends
  `matrix_auth().register(..)`, reads the flows and session from
  `Error::as_uiaa_response()`, and sends the request again with
  `AuthData::RegistrationToken(RegistrationToken { token, session })`,
  the spec's two-step flow. `just e2e` seeds the default scenario that
  way and the T1a tests register further users the same way, all passing
  on Windows. Left open: continuwuity v26.9.4.

- **Q92.** Is Synapse v1.166.0 with matrix-sdk 0.20 stable enough to be
  the default T1a server, given upstream tests v1.117 and v1.151?
  [testing-and-automation.md]

- **Q93.** *Moot since D25, 2026-11-29: kyubi builds no MCP server.*
  Which MCP revision do current Claude Code and Codex clients negotiate
  with an rmcp 3.12 stdio server? [testing-and-automation.md]

- **Q94.** Does cargo-fuzz work on Windows with MSVC AddressSanitizer on
  the pinned nightly, as the Rust Fuzz Book describes and the cargo-fuzz
  README denies? [testing-and-automation.md]
  *Answered by a run, 2026-12-06 (M6): yes.* cargo-fuzz 0.13.2 on
  `rustc 1.102.0-nightly (2026-12-04)` built `fuzz/`'s three targets
  with its default address sanitizer, and each ran for 60 seconds once
  the directory of `clang_rt.asan_dynamic-x86_64.dll` from the Visual
  Studio 2022 Build Tools was on `PATH` (it was already installed);
  without it the targets exit with `STATUS_DLL_NOT_FOUND`.
  `scripts/fuzz.sh` adds the directory, so `just fuzz` runs on Windows
  as on Linux
  ([testing-and-automation.md, 8. Fuzzing](testing-and-automation.md#8-fuzzing)).

- **Q95.** Can the Matrix proxy for coding agents be pointed at the
  local harness homeserver with throwaway accounts?
  [testing-and-automation.md]

- **Q96.** Does enabling GPUI's `test-support` in an automation build
  change runtime behaviour on Windows beyond the extra dependencies?
  [testing-and-automation.md]

- **Q97.** How should the real MAS login page be driven in the nightly
  T2 test: a headless browser limited to the MAS page, or an HTTP client
  posting the form? [testing-and-automation.md]

- **Q98.** How is real IME composition (CJK input) tested, given that
  `dispatch_keystroke` simulates IME? [testing-and-automation.md]

- **Q99.** Can a client built through kyubi's `build_client` take part
  in matrix-sdk 0.20's encryption mocks by restoring the session token
  that `client_builder_for_crypto_end_to_end` registered, so the T0 E2EE
  scenarios also run through kyubi's own constructor?
  [testing-and-automation.md] *Answered by a test, 2026-11-30 (M2):*
  yes. A client built through `make_http_client` and `build_client`
  takes part in matrix-sdk 0.20.0's encryption mocks when it restores a
  `MatrixSession` with the token `client_builder_for_crypto_end_to_end`
  registered for its user. The registration inserts `Bearer TOKEN_<n>`
  into the server's map as soon as it is called, before any build, and
  the counter starts at 0 (`src/test_utils/mocks/encryption.rs`). The T0
  test `kyubis_client_takes_part_in_the_encryption_mocks` registers
  alice (TOKEN_0) and bob, builds alice through kyubi's constructor,
  restores TOKEN_0 and runs `exchange_e2ee_identities`; alice's crypto
  store then holds bob's device. The T0 E2EE scenarios can therefore run
  through kyubi's own constructor; they are not written yet.

- **Q100.** Does GPUI's wgpu renderer present a live window under Xvfb
  with Mesa lavapipe on a GitHub runner, so T1b and the Linux automation
  smoke test can run there? [testing-and-automation.md]
  *Answered by a test, 2026-12-07 (M6):* yes. ci.yml's `gui-linux` job
  on `ubuntu-26.04` (Xvfb `:99` at 1280x800x24, Mesa lavapipe, a D-Bus
  session, the window shown since Xvfb has no window manager) passed,
  which it does only when the tier prints `RAN tier=gui`, on the first
  `ci/*` run (47721849142, `ci/ci-gate`) and every run after it whose
  build compiled: 47725510267, 47743512146, 47748442680, 47750488728 and
  47752327392. On the last, master `d6af243`'s, it ran the three gui
  tests and all passed. The one failure, 47748643840, was a clippy
  warning that failed every build job, not the window. `gate` needs
  `gui-linux` since. `screenshot` is not asserted on Linux, where
  kyubi-ctl does not build it.

- **Q101.** Does interprocess 2.4.10 expose the peer's credentials
  (`SO_PEERCRED`, `getpeereid`, the named-pipe client's process ID and
  SID) without `unsafe`, or does the peer-credential check need a small
  crate that is allowed `unsafe` code? [testing-and-automation.md]
  *Answered from source, 2026-11-29 (M1):* partly. interprocess exposes
  `peer_creds()` on its local-socket streams through a safe API
  (`src/local_socket/peer_creds.rs`): the process ID and effective UID
  and GID on Linux and the BSDs, the effective UID on macOS, and on
  Windows only the client's process ID, with no SID. So on Windows the
  user check rests on the pipe's security descriptor, which
  `kyubi-automation` sets to `D:P(A;;GA;;;OW)` (only the owner, the user
  kyubi runs as) through interprocess's safe
  `SecurityDescriptor::deserialize`, beside interprocess's own
  `PIPE_REJECT_REMOTE_CLIENTS`. Comparing the client's SID would need
  `unsafe` token calls (Q28). Unix peer checks are wired since
  2026-12-03: `kyubi-automation` drops a client whose
  `peer_creds().euid()` differs from the owner of its 0700 automation
  directory, which it reads with `std` alone, so no `unsafe` is needed;
  it is compiled and tested only in Linux CI.

- **Q107. ffmpeg's network whitelist.** Do `-protocol_whitelist` and
  `-format_whitelist` stop all network access on crafted input, such as
  an HLS playlist disguised as MP4? Until a test shows they do, ffmpeg
  never runs for Tor accounts. [privacy-and-security.md]
  *Moot since 2026-12-26:* kyubi runs no ffmpeg of the user's
  ([D852](architecture.md#decision-records)); its own libraries have no
  network code and work in a process that reaches none.

- **Q108. Shared drafts across panels.** When two panels show the same
  context, how is one composer draft shared between two GPUI inputs
  without losing IME state? [ui-and-keyboard.md]
  *Answered by a prototype, 2026-12-14 (M6 15B):* each panel keeps its
  own input over a draft of committed text, and a composition is kept if
  it is committed before focus moves and nothing writes into an input
  while it composes. Undo is per input and is lost once the other input
  changes the draft. The prototype is
  `crates/kyubi-ui/tests/shared_draft.rs`, six GPUI tests against
  gpui-base 0.11.0, passing on Linux and Windows in CI run 49196868310
  (both `just test` and the 50-seed `just test-ui`).
  - **One input per panel.** One `TextareaState` cannot be drawn by two
    panels: it keeps one layout, one set of bounds, one scroll offset
    and one IME anchor (`InputBaseState`), which two elements would
    overwrite. So each panel keeps its own, and the draft is the shared
    state: a `Change` writes the input's text into the draft and, with
    `set_value`, into the other input; gaining focus loads the draft
    when it differs. That load never ran with a differing draft in the
    tests, since the mirror on `Change` keeps the inputs equal; the
    inputs differ only when an input regains focus still holding a
    preedit (without the commit on `Blur`), and then the load is a
    `set_value` on a composing input, which drops the preedit.
  - **Composition.** The tests drive the inputs through
    `EntityInputHandler`, as a platform IME does. Marked text emits no
    `Change`, so a preedit stays in its own input and never reaches the
    draft or the other input; the commit does, at once. gpui-base does
    not end a composition on `Blur`: unless the glue commits it then
    (`unmark_text`), the input that lost focus keeps its preedit marked
    while the other loads a draft without it, and its later commit would
    write over what the other typed (inferred from the glue, not
    tested). `set_value` on a composing input replaces the preedit and
    unmarks it, dropping the composition, so the glue must never write
    into an input that composes: within one window only the focused
    input composes, but two windows each have a focused input.
  - **Undo.** `set_value` clears an input's history and puts its caret
    at 0. Undo survives a round trip through the other panel that
    changed nothing (the draft is not loaded when it is the same), and
    is lost once the other panel changed the draft. Undo in the input
    that made the change still works and reaches the other input.
  - **Not tested.** A headless test window has no platform IME, so what
    the Text Services Framework, IBus or macOS does when focus moves
    between two inputs, or after its preedit was dropped, is untested. A
    test window also sends `Focus` and `Blur` only once it is active and
    drawn (gpui-pre 0.3.14, `Window::draw`).
  - **Built** on 2026-12-22 as [D412](architecture.md#decision-records),
    with one window only.

- **Q109. Unmatched pending sequences.** When a multi-stroke sequence
  matches nothing, does GPUI type the pending keystrokes into a focused
  text input? [ui-and-keyboard.md]
  *Answered by a test, 2026-12-14 (M6 18D):* yes, unless a pending
  keystroke is bound on its own or focus moved. The tests are the three
  `q109_` GPUI tests in
  `crates/kyubi-ui/src/workspace/view_tests/composer.rs`, with sequences
  bound under `Composer > Input` in the tests alone (kyubi's default
  keymap binds none there), passing on Windows 11 locally; their Linux
  run is CI's. The code is platform-independent (gpui-pre 0.3.14,
  `Window::dispatch_key_event`, `replay_pending_input`;
  `DispatchTree::dispatch_key`, `replay_prefix`).
  - A printable keystroke that starts a sequence is held and not typed
    while it waits. A keystroke that ends no sequence gives it back:
    `j x` against `j k` types `jx`, in order. The one-second timeout
    does the same: `j` alone is typed after a second, not before.
  - A given-back keystroke that is bound on its own runs that binding
    and is not typed: `g x` against `g` and `g g` runs `g`'s action and
    types `x`.
  - A chord prefix with no character types nothing when given back:
    `ctrl-w x` against `ctrl-w q` types `x`.
  - A held keystroke belongs to the focus it was typed in: after focus
    moves, the next keystroke and the timeout both drop it, and it is
    typed into neither input.
  - No code depends on the answer, so it has no D-record: rule 3 of
    Multi-stroke sequences keeps sequences out of text contexts, and the
    conflict checker reports a user binding that puts one there.

- **Q113. `kyubi logs` against a running release build.** How does the
  log outline reach a release build's in-memory ring buffer without a
  listening socket, which fail-closed rule 5 forbids outside the
  dev-only automation feature (D22, D25)? [privacy-and-security.md]

- **Q122. The one-time backup download.** Under D46 each account
  downloads its whole key backup once after recovery
  (`BackupDownloadStrategy::OneShot`). matrix-sdk 0.20.0's own comment
  says that download is unpaginated and "doesn't work for any sizeable
  account", and a failure is only logged, not retried (`backups/mod.rs`
  L874–892). How long does it take, and does it complete, for a backup
  of realistic size against tuwunel; and how does kyubi notice a failed
  download through the public API, to retry it room by room with
  `download_room_keys_for_room`? 0.21.0 has the same comment (read
  2026-12-23; upstream wait `sdk-backup-download`).
  [accounts-and-crypto.md]

- **Q125. Late in-room verification events.** In the T1a test
  `sas_verification_between_two_users_verifies_both_identities` (tuwunel
  v2.1.0, 2026-12-02), kyubi received the peer's SAS accept about 30
  seconds after the peer sent it. That happened in every run against the
  `just e2e-up` stack with the test running alone. In some of those runs
  the peer's MAC and done also arrived late. In the full `just e2e` run
  of the same day, where ten other tests shared the server, the test
  took 9 seconds and showed no such gap. Thirty seconds is the length of
  one sliding-sync long poll. The peer's ready, sent while kyubi was
  idle, arrived at once. The late events had followed closely on one of
  kyubi's own sends. The delay was the same with and without the DM's
  room subscription. Does tuwunel's sliding sync fail to wake a waiting
  request for an event that lands just after the previous response, or
  does matrix-sdk-ui's `SyncService` hold the request? A verification
  works with the delay, but the user waits half a minute at the emoji.
  The test allows 150 seconds for these steps. [accounts-and-crypto.md]
  *Seen in CI, 2026-12-12:* the delay is still there in the full run.
  The test took 31.6 to 62.0 seconds in each of the five `e2e` jobs read
  (runs 47927032527 and 47929876229, both attempts, and 48941235591),
  against 9 seconds in the full `just e2e` run of 2026-12-02: one or two
  long polls per run. The 150-second timeouts of
  `a_peer_user_asks_kyubi_to_verify_in_the_room_they_share` in three of
  those jobs were not this delay. That test never saw the peer's request
  at all, a lost request (Q247), not a late one. In the six `e2e` jobs
  of runs 48954771577 and 48958250914 (2026-12-12, three attempts each)
  the two-user test took 31.6 to 32.2 seconds in five and 2.1 seconds in
  one, so the delay is usual, not certain.
  *Answered by a test, 2026-12-12 (one traced run):* the server, not the
  SDK. A diagnostic commit (`ci/flake-trace`, run 48957719003, not
  landed) printed the times of kyubi's sliding-sync requests and
  responses with their connection (`room-list` or `encryption`, the
  SDK's own names) and of the peer's sends, with no field values. The
  peer's `/send` of its SAS accept returned at 185.941 s, so the server
  held the event. Kyubi's room-list long poll returned at that same
  moment without it. Kyubi sent its next room-list request 29 ms later,
  and the server answered it only at its 30-second timeout, with the
  accept, which kyubi showed 22 ms later. So matrix-sdk-ui's
  `SyncService` held no request. tuwunel v2.1.0 answered the waiting
  request as the event was stored, but without it, and then did not
  answer the next request at once although the event was there
  *[the server's side is inferred from the client's timing]*. No
  matching tuwunel issue was found (matrix-construct/tuwunel issues
  searched 2026-12-12). A report waits for the owner (TODO.md, Late
  in-room verification events). *Corrected, 2026-12-23:* a capture of
  whole requests and answers shows a cause in the SDK that explains the
  usual delay. The server answered each request within 10 ms and held no
  event back; kyubi's reply left 30 seconds after the message it
  answers, as the encryption's long poll ended (B450). The replies are
  sent at once now ([D394](architecture.md#decision-records)), and none
  of 72 runs waited for a long poll. The traced run of 2026-12-12 stays
  unexplained: tuwunel may also be late at times, but nothing seen since
  needs it, so there is nothing to report.

- **Q126. ffmpeg and tiled HEIC on a pipe.** D51 had ffmpeg read a HEIC
  or AVIF attachment on stdin. Can it decode a tiled (grid) HEIF image,
  the form iPhones write, from a pipe? [privacy-and-security.md]
  *Answered by a test, 2026-12-03:* no. ffmpeg 9.0.2 (a gyan.dev full
  build) given the Nokia HEIF conformance file `C007.heic` (a 2560×1440
  tile grid) with `-protocol_whitelist file -format_whitelist mov` wrote
  one 2560×1440 PNG frame; the same file on `pipe:0` with
  `-protocol_whitelist pipe` failed with "Not yet implemented in FFmpeg,
  patches welcome", because the mov demuxer reads a grid only from
  seekable input (`read_image_grid` returns `AVERROR_PATCHWELCOME`
  otherwise, FFmpeg commit 41e349c). Recorded as D52, which replaces
  D51's stdin clause with a private temporary file. *Since 2026-12-23*
  no picture is written to a file for this
  ([D637](architecture.md#decision-records)): a tiled HEIC is refused.

- **Q127. VoiceOver and the virtualized timeline.** How does VoiceOver
  on macOS read kyubi's timeline, a feed whose off-screen rows are not
  in the tree, while `j` and `k` move the selected row and with
  VoiceOver's own cursor? This is
  [Q11](#settled-by-a-test-or-prototype)'s macOS part, split out on
  2026-12-03 because there is no Mac to test on. It needs a signed
  `.app` bundle and a Mac with VoiceOver. [ui-and-keyboard.md]

- **Q131. Orca and the virtualized timeline.** Q11's question for Orca
  on Linux: does Orca announce the selected timeline row as `j` and `k`
  move focus, as NVDA does, and what does its flat review reach of a
  feed whose rows outside the overdraw are not in the tree? Split from
  Q11 on 2026-12-03, when NVDA was answered and Orca was not tried: it
  needs a Linux build of kyubi with a desktop session and Orca, in the
  harness's WSLg session or a CI job that runs Orca. (Listed under
  "Waiting on upstream" until 2026-12-14, though every link named this
  section.) *Answered by a CI run, 2026-12-14 (M6 15B):* Orca announces
  the selected row at every step; its flat review reaches nothing below
  the window.
  - **The run.** `orca-linux` run 49193519406 on `ci/t15b-spikes`
    (`.github/workflows/orca-linux.yml`,
    `.github/scripts/orca-linux.sh`): a `ubuntu-26.04` runner, Orca 50.3
    from Ubuntu's archive, AT-SPI2 2.60.4, Xvfb with openbox as the
    window manager, the automation build logged in as `kyubi-a` on the
    `rooms` scenario's `history` room (500 synthetic messages). Orca
    wrote its debug log, which records every utterance as
    `SPEECH OUTPUT: '...'` whether or not a synthesizer speaks (orca
    50.3, `src/orca/speech.py`). A control message sent through Orca's
    D-Bus `PresentMessage` reached the log first.
  - **`k` and `j`.** Twelve `k` and three `j` through `kyubi-ctl keys`:
    after each step Orca spoke the newly selected row as sender, time
    and text ("*sender*, *time*, history message 492."), 15 steps of 15,
    and on the first step the feed's name ("Messages in history"). The
    script judged each step by matching the selected row's text from the
    snapshot against the speech logged after it; no person was needed.
    Orca ignores focus events from a window that lacks the `active`
    state (`AXUtilities.can_be_active_window`), so the run starts
    openbox, which activates kyubi's window; a run without a window
    manager was not tried.
  - **Flat review.** Driven through Orca's D-Bus remote controller
    (`FlatReviewPresenter`: `ToggleFlatReviewMode`, `GoHome`, then 200
    `GoNextLine`), it spoke only the window's name. Orca's debug log
    shows why: the window's frame reports extents of (-1, -1, -1, -1),
    and Orca 50.3's `_get_on_screen_objects` clips every child against
    its root's rectangle, so it treats the whole tree below the frame as
    off screen and finds one object, the frame. The frame is GPUI's root
    `Window` node. Read from the sources, it has no extents for two
    reasons: GPUI gives the root node no bounds (gpui-pre 0.3.14,
    `window/a11y.rs`; only elements' nodes get them, `element.rs`), and
    AccessKit's fallback for such a root, the window bounds
    (`accesskit_atspi_common` 0.19.1, `node.rs`, `extents`), stays empty
    because nothing calls GPUI's `a11y_update_window_bounds`, which
    would pass them to `set_root_window_bounds` (defined for X11 and
    Wayland in gpui-pre-linux 0.3.14, called nowhere in the gpui-pre
    crates). So whether flat review would stop at the overdraw cannot be
    seen: it reaches no row at all. Seen only under Xvfb with openbox.
    With 31 rows loaded the OS tree held 27 `Article` nodes. As with
    NVDA, reading history works through kyubi's own `j` and `k`, which
    move real focus.
  - **What is left.** Flat review needs extents on the root: GPUI
    calling `a11y_update_window_bounds` (or bounding its root node), or
    an Orca that does not clip by an unhelpful rectangle. GPUI's main
    branch bounds its root node since (read 2026-12-22), and the pin,
    0.3.0, does not, so this waits for the next release, upstream wait
    `gpui-root-bounds` ([TODO.md](../TODO.md#accessibility)). No code
    depends on this answer, so it has no D-record.

- **Q371. Does matrix-sdk 0.20.0 keep a stale reason for an event the
  account's own client later refuses, and does `Room::decrypt_event`
  give the current one?** (Raised 2026-12-19 by the specification of
  K-3, amended the same day after the verus-auditor's audit of the
  frozen spec; [verification.md](verification.md#3-key-pool-policy),
  readings of KS-30 to KS-44 of 2026-12-19, readings 5, 8 and 10.) The
  key pool reads the account's own answer for a row through
  `Room::decrypt_event` on the event's `original_json()`: at each sight
  of a row not yet seen, once more after the row is taken, and again
  whenever the account receives the row's key (or any key, while the
  answer is not known, or on a lag). From the source (read 2026-12-19,
  not run): the event cache's redecryptor (`event_cache/redecryptor.rs`
  L624–672, L717–763) replaces only events that decrypted, so an event
  that fails again keeps the `UnableToDecryptInfo` of its first attempt
  (a missing session), and the timeline item's `UtdCause` is computed
  once from it (matrix-sdk-ui `timeline/event_handler.rs` L274). The
  redecryptor does retry the events of event-focused caches
  (`redecryptor.rs` L601–613, "Resolve in-memory UTDs on the
  event-focused caches", over `caches/mod.rs` L557–588), but
  `RoomEventCache::find_event` (`caches/room/mod.rs` L207–218,
  `caches/room/state.rs` L342–347) reads only the room's linked chunk
  and the store, so the shell's lookup by event ID still misses an event
  only an event-focused cache holds (K-2). `Room::decrypt_event`
  (`room/mod.rs` L1956–1987) decrypts afresh; the crypto machine runs
  the sender trust check only after the Megolm decryption succeeds
  (matrix-sdk-crypto `machine/mod.rs` L2268–2320), so it returns
  `SenderIdentityNotTrusted(..)` when the session and index are known
  and the sender's device fails the client's trust requirement, and
  `UnknownMegolmMessageIndex` before any trust check when the index is
  not. To settle, with two clients against a mock or test homeserver:
  client R with `TrustRequirement::CrossSigned` lacks a room key; a
  sender with an unsigned device sends; R then receives the session
  (forwarded or from a backup). Check (1) the reason stored for the
  event in R's event cache and the timeline item's cause after the key,
  (2) what `Room::decrypt_event` returns for the event then, (3) whether
  that call sends a second key request (under
  `BackupDownloadStrategy::OneShot`, `maybe_download_room_key` should do
  nothing; and the SDK sends a room key request once per session,
  inferred), (4) whether the redecryptor emits any update for the event,
  (5) for an event only an event-focused timeline holds, that
  `find_event` returns `None` while `all_events_of_type` returns it, and
  (6) that a `decrypt_event` call made twice, before and after a key
  arrives, gives the missing session first and the fresh answer second
  (the second read after a take, reading 10). If (1) is fresh, the shell
  can read the stored reason instead; if (2) is not
  `SenderIdentityNotTrusted`, K-3's fix needs another source and the
  spec returns to the specifier.

- **Q424. Can two windows show different themes?** (Raised 2026-12-21,
  [D145](architecture.md#decision-records).) gpui-component 1.0.0 keeps
  one `Theme` for the whole process (`src/theme/mod.rs`), which its
  widgets read as they draw; kyubi's own colours are already per window,
  and the emoji face is one per process (`kyubi-ui/src/emoji.rs`). Test:
  two windows, one light and one dark, with the global theme set at the
  start of each window's draw, checking for redraw loops and for wrong
  colours in overlays. If it fails, gpui-component's widgets follow the
  focused window's profile. [ui-and-keyboard.md,
  plans/settings-scopes.md]

- **Q1450. On which homeservers is nearly everybody of a wave unclear?**
  (Raised 2027-01-01 with component 209,
  [D1262](architecture.md#decision-records); narrowed 2027-01-02.) A
  first joining has neither `prev_content` nor `replaces_state` in its
  `unsigned`. Nor has, on a homeserver that gives no `replaces_state`, a
  change of name whose event before the account may not see. The two
  can't be told apart there, so the core takes silence for a first
  joining only where the homeserver advertises v1.19, which promises
  `replaces_state`, or where an event of the same reading has one
  (CU-11). Nobody who was there before is taken for that. What is open
  is how many of a wave then count as unclear and have to be named by
  hand. Test: a room with a few changes of name and then ten first
  joinings; what Synapse, Tuwunel, Continuwuity and Dendrite say in each
  event of `/messages` and in `/versions`. If a common homeserver says
  neither, `--joined` is of little use there, and the question should
  say why. Of these, Tuwunel (the harness's version, 2027-01-02)
  advertises v1.19 and gives `replaces_state` with `prev_content` for
  each event that replaced one, so nobody is unclear there; the others
  are still to be tried. [verification.md §209]

- **Q1350. A report of an end without a panic.** (Raised 2027-01-01 with
  [D1160](architecture.md#decision-records).) An access violation, a
  full stack and an abort end the process without the panic hook, and
  leave no report. Can a handler (`SetUnhandledExceptionFilter` and a
  stack of its own on Windows, a signal handler on Unix) write the
  addresses of the calls into a file that was opened and encrypted
  beforehand, without allocating and without weakening D632? Or is it
  enough that the next start sees that the last run did not end in
  order, and says so? Recommended: the second first, since it also finds
  an end that no handler sees.

- **Q1370. Pings when the computer wakes.** An HTTP/2 ping whose time
  passed during sleep goes out at once on waking
  ([D1170](architecture.md#decision-records)). Where the clock counts
  the sleep, as Windows' may, every account with an open connection
  sends one at the same moment, which D134 wants spread for whatever
  moves several accounts by itself. Does that happen on Windows, and
  does a connection live long enough through a sleep for it to matter?
  Inferred 2027-01-01, not seen. If so: end the connections on sleep, or
  have the core's schedule open them again. [privacy-and-security.md]

- **Q1612. What other clients do with an unknown event inside Olm.** The
  [plan for post-quantum sessions](plans/post-quantum-sessions.md) sends
  one small such message to each of the account's devices, and expects
  Element Web, Element X and Sable to drop it without a word. Inferred
  2027-01-02, not seen. Test: send one to each on the local server and
  read their logs.

- **Q1580. Do the VPN exits work inside Mullvad's and IVPN's tunnels as
  their pages say?** Kyubi was tried against stand-ins only, as it had
  no subscription (2027-01-02): whether the SOCKS5 proxy at
  `10.64.0.1:1080` and at `10.1.0.1:1080` lets the list be fetched, and
  whether two accounts on two exits reach their homeservers from two
  addresses. To try: connect the VPN, fetch its list in the sheet of VPN
  exits, give two test accounts an exit each, and compare the addresses
  in each account's list of devices
  ([D1390, D1391](architecture.md#decision-records)).

## Waiting on upstream

- **Q6. arti in process.** arti 0.49.0 of 2026-12-01 takes `rusqlite`
  below 0.43, so kyubi *could* embed arti in the GUI process, also with
  the rusqlite 0.43 of matrix-sdk 0.21 (both are on libsqlite3-sys
  0.40). The helper stays, because of arti's `exit(1)` on an obsolete
  consensus (arti issue #1932;
  [D761](architecture.md#decision-records)). Revisit when that issue is
  closed (upstream wait `arti-exit`).

- **Q15. An in-memory room-key export and import API.** matrix-sdk
  exposes only file-based `export_room_keys` and `import_room_keys` on
  `Client`; the `OlmMachine` is `pub(crate)`. An upstream API for
  store-to-store export, or a public "share history now" for MSC4268,
  would remove the temporary file from key sharing.
  *No longer needed under D46, 2026-12-02:* keys are not copied between
  accounts.

- **Q61. Forgetting imported sessions.** matrix-sdk 0.20 has no public
  API to delete an inbound group session, so turning a key share off
  cannot revoke keys already copied. [accounts-and-crypto.md]
  *Does not arise under D46, 2026-12-02:* no account holds another's
  keys.

- **Q62. High-contrast detection.** Neither `gpui-pre` 0.3.14 nor
  gpui-component 0.11 reads the OS high-contrast setting. Read it in
  kyubi per platform, get it added upstream, or keep high contrast as a
  user-chosen theme only? Since 2026-12-22 the user can choose it
  (`appearance.colours.contrast`, D400); a third value, `system`, would
  read the OS setting. *Answered 2026-12-22:* kyubi reads it itself on
  each platform and follows it by default
  ([D401](architecture.md#decision-records)). GPUI 0.3.0 and
  gpui-component 1.0.0 do not read it either. [ui-and-keyboard.md]

- **Q63. Stable poll aggregation.** matrix-sdk-ui 0.20 aggregates only
  `org.matrix.msc3381.poll.*`; stable `m.poll.start` becomes
  `MsgLikeKind::Other`. Until it aggregates stable polls, the polls
  module sends unstable identifiers and aggregates stable responses
  itself (upstream wait `sdk-stable-polls`). 0.21.0 is the same (read
  2026-12-23). [features-and-mscs.md]

- **Q64. Device authorization grant.** matrix-sdk 0.20 has no public API
  to log in with the OAuth device authorization grant (MSC4341, spec
  v1.18); `request_device_authorization` is private and used only by QR
  login. *Answered 2027-01-01:* matrix-sdk 0.21.0, which kyubi is on
  since ([D1172](architecture.md#decision-records)), has
  `OAuth::login_with_device_code`. Building the login is an item of
  [TODO.md](../TODO.md), "Log in with a code on another device".
  [features-and-mscs.md]

- **Q65. MatrixRTC event types in ruma.** ruma-events 0.36 has only
  `m.rtc.notification` and `m.rtc.decline`, so a calls module defines
  its own `EventContent` types until ruma adds `m.rtc.member`,
  `m.rtc.slot` and `m.rtc.encryption_key` (upstream wait
  `ruma-rtc-events`). [features-and-mscs.md]

- **Q66. `LiveRegion` in a pinned gpui-component.** It exists on
  gpui-kit main but not in gpui-component 0.11.0 or gpui-base 0.11.0.
  Until a pinned release has it, kyubi carries its own announcer built
  on `Element::a11y_role` and `write_a11y_info`. The pinned
  gpui-component 1.0.0 has it (`src/live_region.rs`, read 2026-12-23),
  so what is left is to try it in place of the announcer (upstream wait
  `gpui-component-live-region`). [ui-and-keyboard.md, gpui skill]

- **Q80. LiveKit's client fields.** LiveKit's signalling sends the OS,
  OS version and device model. Will upstream accept a way to suppress
  them, or must kyubi fork its signalling crate? `livekit-signaling`
  0.4.3 still sends them (read 2026-12-23; upstream wait
  `livekit-client-fields`). [research/privacy-third-party-egress.md]

- **Q123. MSC4268 bundles under exclude-insecure-devices.** With
  `security.encryption.receive_from` at its default
  `cross-signed-or-legacy`, an invitee drops an MSC4268 bundle from an
  inviter whose identity it has not fetched. matrix-sdk-crypto 0.20.0
  checks the bundle's sender device against the trust requirement like
  any to-device event other than room keys and verification
  (`is_from_verified_device_or_allowed_type`, `olm/account.rs`). The
  device in its `sender_device_keys` cannot be shown cross-signed
  without the inviter's identity, so the event fails with
  `UnverifiedSenderDevice`. The bundle goes out before the invite, so
  the invite cannot make the invitee fetch the identity in time.
  *Observed by a test, 2026-12-02 (M5):* against tuwunel v2.1.0, kyubi
  account A's share reached B's device and B logged the drop and read no
  history. After B had sent in an encrypted room shared with A, which
  made B fetch A's keys, B accepted the bundle and decrypted the history
  (`crates/kyubi-e2e/tests/e2ee.rs`). Two accounts that share no
  encrypted room therefore get no history on invite. Can upstream accept
  a bundle whose sender is checked after the inviter's identity is
  fetched, as `m.room_key` already defers its check? Or should the
  invitee fetch an inviter's identity when an invite arrives and keep
  the event until it can check it? Until then the invite dialog cannot
  promise history. *Since D135 (2026-12-21)*
  `security.encryption.receive_from` defaults to `any-device`, under
  which the check above lets the bundle in (read in `olm/account.rs`,
  not tested); the question stands for an account set to
  `cross-signed-or-legacy` or `cross-signed` (upstream wait
  `sdk-history-bundle`; matrix-sdk-crypto 0.21.0 is the same, and
  matrix-rust-sdk's issue 5770 describes it, open since 2025-10-10, read
  2026-12-23). [accounts-and-crypto.md, Route 1]

- **Q124. A verification request in a new DM room.**
  `UserIdentity::request_verification` sends its request into the DM
  room it finds through the account's `m.direct`, or into a new one it
  creates, while the other user is still only invited (matrix-sdk 0.20.0
  `encryption/identities/users.rs` L271–291).
  *Observed by a test, 2026-12-02 (M5):* against tuwunel v2.1.0, a
  matrix-sdk peer that joined the new room got a `limited` sync timeline
  holding only its own join. The SDK hands a verification event to its
  verification machine only from a sync response, so the peer never saw
  the request, though `/messages` returned it decrypted. A second
  finding came from the same test: right after a join, the SDK does not
  yet count the room as a DM. `Account::mark_as_dm` uploads `m.direct`
  without updating the local copy (`account.rs` L1114–1157), so a
  request made before the next sync opens a second DM. Should matrix-sdk
  read verification events from back-pagination, or tuwunel return
  pre-join history in a join's timeline? Synapse is not checked. Or
  should kyubi create the DM room itself, wait for the other user to
  join and for `m.direct` to return, and only then send the request? The
  T1a test runs in a DM room the two users already share.
  [accounts-and-crypto.md, Verification]
  *Answered by the user, 2026-12-02:* kyubi waits. It creates the DM
  room itself, shows that it is waiting for the other user to join
  (cancellable), and sends the request only once the other user has
  joined and `m.direct` has come back with a sync. That works on any
  server and needs nothing from upstream. Recorded as D47.

- **Q247. An in-room verification request the client cannot take when
  its sync brings it.** In matrix-sdk-base 0.20.0 an in-room
  verification event reaches the verification machine only if it
  decrypts while its sync response is processed
  (`response_processors/e2ee/decrypt.rs`; a late decryption does not
  count) *[source]*. In matrix-sdk-crypto 0.20.0 the machine also
  ignores a request whose sending device is not in the store, with a
  warning (`receive_any_event`, `verification/machine.rs` L392–399)
  *[source]*. Nothing keeps such a request to look at again, and the
  user is never shown it. Four ways in *[source]*:
  - the request is the sender's first event in the room, so it comes
    with a new room key, sent to-device, which the encryption sync can
    bring after the room list's sync brought the event;
  - under `cross-signed-or-legacy` it does not decrypt when the client
    holds nothing about the sending device and the session is not a
    legacy one (`check_sender_trust_requirement`, `machine/mod.rs`
    L2347–2372);
  - a sliding-sync response runs its timeline's verification events
    before it starts tracking the members the same response brought, and
    the key query only follows the response
    (`response_processors/room/msc4186/mod.rs`: `timeline::build` before
    `tracked_users::update_or_set_if_room_is_newly_encrypted`);
  - a `limited` sync response marks the room's members missing
    (`sync_v2.rs` L81–83, `msc4186/mod.rs` L361–363), and the sender's
    next send reloads them and discards its room key (`client.rs`
    L1028), so the message after that comes with a new key, as in the
    first way.

  *Kyubi's own way, 2026-12-23:* the first two are closed by reading the
  room again once the key is there
  ([D395](architecture.md#decision-records)). The third stays when the
  key does not come again.

  *A fifth way, seen 2026-12-23:* a sending device that was added while
  the account started is not in the store at all, and stays out of it
  until its user's devices change again ([B457](bug-ledger.md)). It
  holds for requests between a user's own devices too.

  A request sent to-device, between two devices of one user, is lost in
  the same way when the asking device has just logged in: the machine
  ignores it, with the same warning, until the key query that brings the
  device has returned. *Seen locally, 2026-12-22,* with matrix-sdk
  0.20.1: in one of 120 runs of the T1a test
  `sas_verification_between_a_peer_device_and_kyubi_ends_trusted`, the
  query returned 460 ms after the request; three landings had failed on
  it or its sibling. Both tests now ask again after 40 seconds.

  *Seen in CI:* the T1a test
  `a_peer_user_asks_kyubi_to_verify_in_the_room_they_share` timed out
  waiting for the peer's request at 150 seconds in runs 47927032527,
  47929876229 (2026-12-07) and 48941235591 (2026-12-12), and passed in
  about 32 seconds otherwise. Its request was the peer's first event in
  the room. *Traced, 2026-12-12:* run 48952279897 of a diagnostic commit
  (`ci/flake-trace`, not landed) printed the SDK's callsites (file and
  line, no field values) during that test, and it failed the same way.
  The peer shared a new room key with kyubi's device and sent the
  request. Kyubi logged "Failed to decrypt a room event"
  (`machine/mod.rs` L2529) 10 ms after the send, and "Received a new
  megolm room key" (`store/mod.rs` L713) 43 ms after that. The peer's
  client runs in the same process, but both lines are kyubi's: the peer
  holds its own new session from the start, and that line is logged only
  for a key received *[inferred from the source]*. The "could not
  retrieve the device data" warning never fired. One "Received a new
  verification request" line (`verification/machine.rs` L348) fired 8 ms
  after the failure and 34 ms before kyubi had the key, so it was not
  kyubi's: most likely the peer's own request coming back in its sync,
  which the machine drops as its own *[inferred]*. A second "Failed to
  decrypt" followed 16 ms after the first, also before the key. The
  lines carry no connection name, so that the event came on the room
  list's sync and the key on the encryption sync is inferred from the
  SDK's design. So in this run the first way lost the request. The test
  now has the two exchange a message in the room first, the peer's after
  it has synced kyubi's, so the request goes out under a room key kyubi
  already holds (2026-12-12). A second diagnostic run (48957719003)
  carried the test with the exchange but without that sync, and the test
  failed the same way, as the fourth way predicts
  *[inferred: that run traced the other test only]*. Should matrix-sdk
  hand an in-room verification event to the machine when it decrypts
  late, and keep a request from an unknown device until its sender's
  keys are fetched, as it already defers the sender check of an
  `m.room_key`? Kyubi cannot do it for the SDK: the `OlmMachine` that
  would take the event again is public only under matrix-sdk's `testing`
  feature. matrix-rust-sdk already has these as open issues (checked
  2026-12-12):
  [#7490](https://github.com/matrix-org/matrix-rust-sdk/issues/7490), a
  verification message decrypted late never reaches the machine;
  [#5007](https://github.com/matrix-org/matrix-rust-sdk/issues/5007)
  and
  [#2896](https://github.com/matrix-org/matrix-rust-sdk/issues/2896), a
  request that comes before the device list is updated, or races a key
  query, is ignored; and
  [#7492](https://github.com/matrix-org/matrix-rust-sdk/issues/7492), a
  room without a subscription loses verification messages, and the
  member reload after a `limited` response rotates the key. Adding
  kyubi's trace to #7490 would be an outward post and waits for the
  owner. They are the upstream wait `sdk-late-verification`.
  [accounts-and-crypto.md, Verification]

- **Q314. Split dividers through UI Automation.** AccessKit reports a
  `Splitter`'s RangeValue as read-only, so on Windows no UIA client can
  move a kyubi split divider. `accesskit_consumer` 0.38 (locked through
  `gpui-pre`; still so in 0.39.2) lists `Slider` but not `Splitter` in
  `is_read_only_supported`, so `is_read_only` is true and
  `RangeValue.IsReadOnly` with it, and UI Automation refuses
  `RangeValue.SetValue` with `UIA_E_INVALIDOPERATION` (0x80131509)
  before kyubi's SetValue handler runs. AccessKit's provider never
  returns that error from SetValue itself, so the refusal comes from
  UIA's side *[inferred from `accesskit_windows` 0.34 `node.rs` and the
  issue below]*. Found 2026-12-14 (M6 task 18C): in CI run 49297622598,
  the `a11y` tier of `gui-windows`,
  `kyubi-ctl a11y increment kyubi.split.3.0.divider.0` failed with
  "Platform error (-2146233079): Increment failed", and the contract
  test failed there. A local run on Windows 11 failed the same way with
  the window reported visible, so a minimized window is not the cause.
  AT-SPI is not affected: a11y-linux run 49219695859 moved the divider
  both ways. Upstream has it as
  [AccessKit #866](https://github.com/AccessKit/accesskit/issues/866)
  (open, filed 2026-11-18, a one-line fix proposed with tests, no pull
  request as of 2026-12-14; upstream wait `accesskit-splitter`). Until
  it is fixed and reaches `gpui-pre`, the keyboard (`ctrl-w <`, `>`,
  `-`, `+`) and AT-SPI move a divider, and a UIA automation client
  cannot (Narrator, which goes through the same pattern, presumably
  neither *[inferred, untested]*); the `a11y` tier's contract test
  expects the refusal on Windows (`UIA_E_INVALIDOPERATION`, weights
  unchanged) and fails once a step goes through. Wait for the release,
  patch `accesskit_consumer` meanwhile (a `[patch.crates-io]` entry,
  which needs a D-record), or something else? [ui-and-keyboard.md,
  testing-and-automation.md]
