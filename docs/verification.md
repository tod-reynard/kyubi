# Verification

This document designs the Verus part of requirement R1 ("Rust, with
parts verified with Verus",
[architecture.md](architecture.md#requirements)) and the scope that R8
sets for it: kyubi is itself the experiment in how far AI-written,
Verus-verified code reaches in a practical application
([D18](architecture.md#decision-records)). It says which code is
verified, against which properties, with which pinned tools, how CI
enforces it, in what order the proofs get written, and how the limits of
verification are recorded.

Status: the two verified crates exist, empty, since milestone M0
(2026-11-29), and `just verify` runs the gate on both. No proof of a
component exists yet. "Verified" has the glossary meaning from
[architecture.md](architecture.md#glossary): proved by Verus against a
written specification. Each design element is marked **decided** (backed
by a decision record), **proposed** (the recommendation, open to
revision before code depends on it) or **open** (a question in
[open-questions.md](open-questions.md)).

Every Verus code block in this document is either quoted from the
upstream Verus repository at the pinned release commit, with a link, or
labelled **unchecked sketch**. No sketch has been run through Verus.
Sketches show the shape of a spec; the syntax must be checked against
`vstd` and the guide at the pinned commit before use.

## Contents

- [Summary](#summary)
- [Why Verus](#why-verus)
- [Verified core, unverified shell](#verified-core-unverified-shell)
- [Placement under D15](#placement-under-d15)
- [Reach of verification (D18)](#reach-of-verification-d18)
  - [Verified islands](#verified-islands)
  - [Sans-IO shells](#sans-io-shells)
  - [The ledger](#the-ledger)
  - [Where verification stops](#where-verification-stops)
- [Toolchain and pinning](#toolchain-and-pinning)
- [Crate configuration](#crate-configuration)
- [Trusted computing base](#trusted-computing-base)
- [Verified components](#verified-components)
  - [1. Workspace and layout tree](#1-workspace-and-layout-tree)
  - [2. Settings resolver](#2-settings-resolver)
  - [3. Key-pool policy](#3-key-pool-policy)
  - [4. Matrix identifier and URI parsers](#4-matrix-identifier-and-uri-parsers)
  - [5. Device-name generator](#5-device-name-generator)
  - [6. Log redactor](#6-log-redactor)
  - [7. kyubi-socks](#7-kyubi-socks)
  - [8. Gate evaluation](#8-gate-evaluation)
  - [9. Sending-account checks](#9-sending-account-checks)
  - [10. Notification decision](#10-notification-decision)
  - [11. Timing schedule](#11-timing-schedule)
  - [12. Appearance resolution](#12-appearance-resolution)
  - [13. Network decisions](#13-network-decisions)
  - [14. Room list](#14-room-list)
  - [15. Keyboard tools](#15-keyboard-tools)
  - [16. Rich-text sanitizer](#16-rich-text-sanitizer)
  - [17. Attachment decisions](#17-attachment-decisions)
  - [18. Account state](#18-account-state)
  - [19. Data root and the automation gate](#19-data-root-and-the-automation-gate)
  - [20. Storage decisions](#20-storage-decisions)
  - [21. Log filter source](#21-log-filter-source)
  - [22. Account markers and selection moves](#22-account-markers-and-selection-moves)
  - [23. Screen-capture exclusion](#23-screen-capture-exclusion)
  - [24. Pending invites](#24-pending-invites)
  - [25. Verification actions](#25-verification-actions)
  - [26. Poll tally](#26-poll-tally)
  - [27. Thread rules](#27-thread-rules)
  - [28. Space hierarchy paging](#28-space-hierarchy-paging)
  - [29. Registry duplicates](#29-registry-duplicates)
  - [30. Timeline filter](#30-timeline-filter)
  - [31. Renderer choice and fallback row](#31-renderer-choice-and-fallback-row)
  - [32. The composer's draft](#32-the-composers-draft)
  - [33. The idle settle rule](#33-the-idle-settle-rule)
  - [34. Announcements](#34-announcements)
  - [35. kyubi-ctl's decisions](#35-kyubi-ctls-decisions)
  - [36. Timeline list](#36-timeline-list)
  - [37. Theme contrast](#37-theme-contrast)
  - [38. Member order and filter](#38-member-order-and-filter)
  - [39. Custom-event edits and reaction rows](#39-custom-event-edits-and-reaction-rows)
- [Order of work](#order-of-work)
- [Property tests in the shell](#property-tests-in-the-shell)
- [CI](#ci)
- [Proof maintenance](#proof-maintenance)
- [Expected scale](#expected-scale)
- [Open questions](#open-questions)

## Summary

Two crates are verified as a whole: `kyubi-core` in the main workspace
and `kyubi-socks` in the `tor/` workspace. Both depend on `vstd` only.
Everything else is the shell, which calls the core and treats its
answers as decisions. Under [D18](architecture.md#decision-records)
verification also reaches into the shell through *verified islands*,
synchronous kernels in shell crates that touch library types
([Verified islands](#verified-islands)). The four candidate crates are
set up for them since 2026-12-07, and an island gets its section (40 to
43) when it is specified; the candidates are listed there. Every
attempt, successful or not, is recorded in
[verification-ledger.md](verification-ledger.md).

| # | Component | Crate and module | Property IDs | Main guarantee |
|---|---|---|---|---|
| 1 | Workspace and layout tree | `kyubi-core::layout` | LT-0 to LT-55 | Every edit keeps every region's tree well formed and loses no panel; centre-wide operations leave the docks alone; no link dangles ([D8](architecture.md#decision-records), [D17](architecture.md#decision-records)); no panel bound to an account is opened in, or moved into, a window of another profile than the account's through the two checked edits, and a workspace that holds only its profile's accounts still does after them ([D37](architecture.md#decision-records)); an open for what arrives unasked leaves the focused group, the focused panel, the zoom and the focus history as they are, and makes its panel in a group of the centre (LT-47, specified and proved on 2026-12-12, its readings confirmed by the owner the same day in [Q251](open-questions.md#for-the-user); the shell does not ask it yet; since LT-52, specified on 2026-12-12 for [D79](architecture.md#decision-records) and proved on 2026-12-13, it reads the workspace's own profile and takes none); a workspace's description for a save means the arrangement a save keeps, with every preview and the zoom left out, up to a renumbering of its nodes and panels (LT-53 to LT-55, specified and proved on 2026-12-13, its readings for the owner in [Q307](open-questions.md#for-the-user); the shell does not ask it yet) |
| 2 | Settings resolver | `kyubi-core::settings` | SR-0 to SR-21 | Room and space state cannot change a setting whose max scope is broader, an untrusted layer can only tighten a security-ordered setting, derived policy values only tighten, and a set restricted by `nonempty_scopes` becomes non-empty only from its listed scopes ([D9](architecture.md#decision-records)) |
| 3 | Key-pool policy | `kyubi-core::key_pool` | KS-17 to KS-42 (KS-0 to KS-16 superseded by D46) | Only rows that lack a key are pooled; only the other signed-in, unlocked accounts of the requester's own profile are asked to decrypt, and none when the pool is off; a pooled result is shown only if the requester's own trust requirement accepts the state the decrypting account reports; replying to, quoting or reacting to a pooled row needs confirmation and a receipt never does, and with the room's `key_pool.confirm` read as `allow` no action asks ([D80](architecture.md#decision-records)); under the proposed download mapping no pooled attempt fetches from a key backup; an account that receives keys is asked only for the waiting rows it is a candidate for; no decryption for another account without a `KeyPoolPermit`; a row is taken up on its first sight in a run and never again; an account that starts, or whose key stream lagged, is asked for exactly the waiting rows it is a candidate for; a result stays exactly while a permit would still be issued to its decrypter; a row waits exactly while neither the account's own decryption nor the pool shows it, and the account's own decryption comes first; the pool is on only where `key_pool.enabled` was read as `true`; the selection rests on messages and undecryptable rows; an account whose access token the server rejected is never a candidate; one ask names the candidates in their order, each once, and ends when the row no longer waits or no candidate is left; when the pool turns on for a profile exactly the waiting rows of its accounts are asked again; a rejected token is forgotten only when the actor stops; a stopped requester loses exactly its own rows ([D46](architecture.md#decision-records)); under `once-and-per-message` a row of the account's own that lacks a key fetches it from the backup at its first sight in a run and at no later one, one fetch of a session at a time, none after the backup returned its key, and after a fetch that found nothing only at the first sight of another row of the session (KS-42, specified and proved on 2026-12-13; its readings are [Q308](open-questions.md#for-the-user); the shell does not ask it yet) |
| 4 | Identifier and URI parsers | `kyubi-core::ids` | ID-1 to ID-15 | Accepted exactly when the spec grammar holds; round-trip; a Matrix link names only identifiers that their own parsers accept, and a link kyubi writes reads back as what it was written from; both writers write an identifier with the encoding ruma's writers use ([D23](architecture.md#decision-records)) |
| 5 | Device-name generator and typed-name checker | `kyubi-core::device_name` | DN-1 to DN-13 | Used only when the user asks for a name: generated names come only from fixed word lists and alphabet; a typed name containing a listed local string is flagged ([D23](architecture.md#decision-records)); a typed name is sent only with the core's permit: never an empty name, a name of white space alone or one of more than 64 bytes, and a flagged name only when the user confirmed that very name (DN-9 to DN-13, specified and proved on 2026-12-12, not yet asked by the shell, which waits on [Q261](open-questions.md#for-the-user); `kyubi-matrix`'s `typed_name::` tests them, by neither Verus role) |
| 6 | Log redactor span finder | `kyubi-core::redact` | LR-1 to LR-9 | In every log value, every identifier or secret the grammar matches is replaced by its kind and a caller-supplied tag; bounded output per value ([D22](architecture.md#decision-records)) |
| 7 | SOCKS5 subset parser and credential map | `kyubi-socks` | SX-1 to SX-11 | Reads no more than declared lengths; only authorised credentials map to an account ([D6](architecture.md#decision-records)) |
| 8 | Gate evaluation | `kyubi-core::gate` | GT-1 to GT-13 | A feature module is active only when all four checks pass, never with a transport beyond HTTP on a Tor account, and sends the identifiers of its server tier ([D10](architecture.md#decision-records)) |
| 9 | Sending-account checks | `kyubi-core::send` | SA-1 to SA-15 | Receipts and typing notices come only from the focused panel's account, and a read receipt names the thread on screen; a message is sent only by the account bound to its context, and never without a confirmation that is due; a privacy setting that cannot be read gives the private receipt and no typing notice, and an unread `composer.confirm_send` sends nothing; one send waits behind a panel's confirmation, and a send that arrives while it waits is refused and never takes its place ([D11](architecture.md#decision-records), [D61](architecture.md#decision-records), [D70](architecture.md#decision-records)) |
| 10 | Notification decision | `kyubi-core::notify` | NT-1 to NT-24 | Nothing an account's first sync of a session delivers is reported, nothing more than five minutes older than the session's start ([D65](architecture.md#decision-records), [D69](architecture.md#decision-records)), and nothing under a setting that could not be read; a timed "do not disturb" holds exactly until its end; only a process that chose to post hands a notification to the operating system ([D64](architecture.md#decision-records)); a notification is shown only when the push rules and the resolved settings allow it, reveals no more than the content level of every account it names allows, and is shown once for an event several accounts receive; a thread reply is put to the thread rules first |
| 11 | Timing schedule | `kyubi-core::timing` | TM-1 to TM-10 | Every delay stays within its bounds and is fixed by its seed, and an explicit multi-account action never puts two accounts in the same instant ([D11](architecture.md#decision-records)) |
| 12 | Appearance resolution | `kyubi-core::appearance` | AP-1 to AP-2 | The theme mode follows the setting, and the OS when the setting is `system` |
| 13 | Network decisions | `kyubi-core::egress` (the route, redirect hops, link actions, isolated slots, ICE servers, previews and media), `kyubi-core::network` (policies, URLs, helper restart) | EG-1 to EG-27, LA-1 to LA-11, NP-1 to NP-9, RS-1 to RS-9 | A `tor` or `tor-external` account is never routed directly and never uses UDP; a third party is reached only when its setting is on and the user asked; no route without an `EgressPermit`; no redirect hop from `https` to `http` outside `.onion`, none to another host on an isolated slot, and at most ten in a chain; an isolated slot serves one account and one host; a calls module keeps only relays over TLS or TCP; no URL preview is requested in an encrypted room, and media outside a joined room loads only on a click under the default; a link never reaches the browser from a Tor account; only accepted URLs and policies; the Tor helper is started, restarted and sent its leases by a fixed rule ([D6](architecture.md#decision-records), [D16](architecture.md#decision-records)) |
| 14 | Room list | `kyubi-core::room_list` | RL-7, RL-8, RL-10 to RL-22 (RL-2, RL-4, RL-5 and RL-9 superseded by D38; RL-1, RL-3 and RL-6 wait for the all-accounts view) | The navigator's tabs are the pinned tab and then the account's spaces; a tab lists exactly the rooms the account has not left that belong under it; a tab whose space is gone gives way to the pinned tab, and not while the list of spaces is only being replaced, through which the tab strip keeps the tabs it draws; a space's children are edited only through an account whose power level allows it, with a `SpaceEditPermit` ([D38](architecture.md#decision-records), [D59](architecture.md#decision-records)); an add also makes the space the child room's canonical parent only when the user asked for it and the account may send `m.space.parent` there, under a `SpaceAddPermit` that names it ([D81](architecture.md#decision-records)) |
| 15 | Keyboard tools | `kyubi-core::keys` | KT-1 to KT-22 | Which-key shows exactly the pending bindings; hint labels are distinct, prefix-free and one per target; palette ranking shows exactly the matches, in a deterministic order; the keymap's conflict checker reports exactly the clashes, overrides, ambiguities, bindings reachable in text and bindings no view handles that the matcher's answers show, each with the severity of the design's table; a keystroke is reported as reserved by the operating system exactly when a table of each system's chords holds it (KT-20 to KT-22, a proposed table, specified and proved 2026-12-12) |
| 16 | Rich-text sanitizer | `kyubi-core::rich_text` | HS-1 to HS-8 | No sanitized output holds a construct outside the allowlist; nesting and size are bounded |
| 17 | Attachment decisions | `kyubi-core::attachment` | AT-1 to AT-29 and AT-32 (AT-22 superseded by AT-32) | Outbound names come only from a fixed set and never from the original name; generated text is a fixed-language constant plus user fields; nothing is uploaded without an `AttachmentPermit`, issued only for a clean or explicitly confirmed inventory; an item kyubi cannot clean is asked about or refused, never sent silently with what its parse found; a stripped image keeps only the parts on its format's keep list and nothing after its end; the one EXIF block kyubi writes holds the orientation alone; the name a save dialog offers for an inbound file takes its extension from the sniffed type and is never one the shell interprets; a re-encoded image has no side above `privacy.attachments.max_dimension` unless original quality is asked for, its short edge is the nearest whole pixel (AT-20, AT-21 and AT-23, specified and proved on 2026-12-12), and it is written as lossless WebP exactly when a pixel of it is transparent and as JPEG otherwise (AT-32, specified and proved on 2026-12-13); `kyubi-media` does not ask them yet; a JPEG's JFIF header without a thumbnail is the one benign part, and the findings among an image's parts are those a strip leaves out but for the first benign one (AT-24 and AT-25, specified on 2026-12-12 for [D80](architecture.md#decision-records) and proved on 2026-12-13, not yet asked by `kyubi-media`); the saved name also holds no separator, colon, control character or bidirectional control, is no reserved device name and has at most 255 bytes (AT-26 to AT-29, specified on 2026-12-13 for D80 and proved the same day; nothing calls `saved_name` yet) |
| 18 | Account state | `kyubi-core::account_state` | AS-1 to AS-15 | An `UnknownToken` error always ends in a state that neither syncs nor sends, soft only when the server said so; a signed-out account stays signed out, and no sync report starts an account that does not sync or send; only the user's unlock, resume or login starts an account that does not sync or send; a `tor` account whose bridge is down is in no state that reaches the network, and no other account waits for Tor; a paused account sends nothing; an account keeps its store through a login only after a soft sign-out answered with the same device |
| 19 | Data root and automation gate | `kyubi-core::dirs` | DR-1 to DR-4, AG-1 to AG-8 | An override always shows the portable indicator, the environment never redirects a release build, the automation endpoint never starts outside an isolated harness root, and it shows text, log values, pixels or the OS accessibility tree in clear only under a `RevealPermit`, issued only while every account the session holds is on the harness allowlist |
| 20 | Storage decisions | `kyubi-core::storage` | ST-1 to ST-17 | ACLs are accepted only when owner-only, and a Unix mode only when neither the group nor everyone else has a permission bit; secrets go to the fixture store exactly under the harness and never beside the OS keyring; a fresh state key never silently drops a registry; one removal runs at a time, for one account, in a fixed order with the secrets first among the deletions and the registry entry last, a failed step ends it, and "Remove account" does not begin with the keys at stake unless the user confirmed ([D11](architecture.md#decision-records)) |
| 21 | Log filter source | `kyubi-core::logs` | LF-1 to LF-4 | The launch flag wins in every build; `RUST_LOG` counts only in a development build; otherwise the setting |
| 22 | Account markers and selection moves | `kyubi-core::markers`, `kyubi-core::navigator` | MK-1 to MK-3, NV-1 to NV-5 | An `auto` marker colour is the registry position mod 8; after a removal the position is the number of smaller orders, so neighbours differ across a gap and no `order` is renumbered (awaiting the owner, [Q191](open-questions.md#for-the-user)); a navigator list's selection stays in the list, moves by one and clamps without wrapping |
| 23 | Screen-capture exclusion | `kyubi-core::capture` | SC-1 to SC-4 | A failed read of the setting hides the window from capture, and a value that was read decides ([D42](architecture.md#decision-records)) |
| 24 | Pending invites | `kyubi-core::invite` | IV-1 to IV-10 | An invite goes out without its history share only by the user's choice for an invite that failed and was reported; nothing is sent again on its own; a failed invite keeps its room and user, and a key never names two invites ([D46](architecture.md#decision-records)) |
| 25 | Verification actions | `kyubi-core::key_verification` | KV-1 to KV-16 | The emoji are confirmed only while they are shown; a flow that has ended on either side takes no action, and every step before that can be cancelled ([D25](architecture.md#decision-records)); one of the user's accounts asks for another's identity only for a pair listed in `accounts.cross_verify`, with a second confirmation when either is routed through Tor, and signs the other's master key only when the key its homeserver returned equals, byte for byte, the key the other account holds for itself; no account asks another of the user's accounts to verify, and a flow with one takes `Cancel` alone, also while the list of the user's accounts cannot be read (KV-13 to KV-16, specified and proved on 2026-12-12; the actor asks `request_permit`, `party` and `permits_with` since 2026-12-12, the panel not yet `allowed_with`) |
| 26 | Poll tally | `kyubi-core::poll` | PL-1 to PL-28 | Each user counts at most once for an answer, by the latest response sent before the poll closed; a response that names an unknown answer counts for nothing; no user counts for more than `max_selections` answers; only the creator or a user who may redact ends a poll; no count exceeds the number of voters; the ballot a toggle sends names answers of the poll alone, each once and at most `max_selections`, so it is counted as sent; no vote is sent before the poll's related events are back-filled or after the back-fill failed, and a vote starts from the account's own response that is still on its way ([D67](architecture.md#decision-records)); a failed back-fill is asked for again by itself at most five times, each after a seeded wait that doubles from 30 seconds, one at a time, and otherwise only by a vote, or once for each time the account's sync comes back after it was offline, after a seeded wait ([D80](architecture.md#decision-records)); a poll is sent only with a question, 1 to 20 answers and a number of selections it can honour |
| 27 | Thread rules | `kyubi-core::thread_rules` | TH-1 to TH-13 | A thread that is not subscribed adds nothing but its mentions to a badge and never makes its room unread without one; a thread reply never notifies against the push rules, and without a mention only in a thread `threads.notify` follows; without server subscriptions only threads the user took part in or was mentioned in count as subscribed, for the badges and the thread list alone |
| 28 | Space hierarchy paging | `kyubi-core::space` | SH-1 to SH-15 | A space's hierarchy is paged only through the space browser's own account, with a `HierarchyPermit`, so one panel never pages it through two accounts; a list is asked for a page only while it has more and none is loading; a join goes through the list that holds the room; collapsing a subspace drops exactly what is shown under it; only a row of the browser's own list is removed from its space ([D11](architecture.md#decision-records)) |
| 29 | Registry duplicates | `kyubi-core::registry` | RG-1 to RG-12 | Of the feature modules' registrations the first of each key is kept and no two kept ones share a key; every other registration is reported with the one it lost to; a debug build refuses to start on any duplicate, and every build on two renderers for one key; a slash command is a key by its name and a default binding by its keystrokes and context ([D10](architecture.md#decision-records)) |
| 30 | Timeline filter | `kyubi-core::timeline` | EF-1 to EF-11 | Beside what the SDK shows, a timeline admits an event exactly when an active module claims its type as an item, or it is message-like and its type is neither on the protocol deny table nor declared an aggregation by a compiled module; an inactive module claims nothing; an open timeline is built again exactly when those two terms would answer differently for some event under the new gates ([D10](architecture.md#decision-records)) |
| 31 | Renderer choice and fallback row | `kyubi-core::renderer` | RN-1 to RN-11 | A row is looked up by the key its content's shape gives; an inactive module's renderer never draws, and a row no renderer draws goes to the generic fallback, where one row of its table applies and `timeline.unsupported_events` governs only the rows the design gives it ([D10](architecture.md#decision-records)) |
| 32 | The composer's draft | `kyubi-core::composer` | SL-1 to SL-13 | A draft is a message, an escaped message or a slash command, exactly one of them, and a command's name and arguments are found at fixed offsets ([features-and-mscs.md](features-and-mscs.md#composer-slash-commands)); no edit cuts a mention, a mention an edit does not take keeps its text, and `escape` closes the menu, cancels the edit and the reply and leaves the composer in that order, within four presses; `enter` accepts the selected completion and every other press of `enter` or `secondary-enter` sends (SL-12 and SL-13, specified and proved 2026-12-12) ([ui-and-keyboard.md](ui-and-keyboard.md#the-composer)) |
| 33 | The idle settle rule | `kyubi-core::settle` | IS-1 to IS-6 | `kyubi-ctl` takes the app as settled only when nothing was busy and neither revision moved between two observations at least the quiet period apart, and with a clock that never goes back whenever that holds ([D25](architecture.md#decision-records)) |
| 34 | Announcements | `kyubi-core::announce` | AN-1 to AN-9 | The live region announces new messages for the focused panel's room alone, as one announcement and at most once every two seconds; a failed send and a lost Tor connection of the focused panel's account are said at once, assertively; typing is never announced ([ui-and-keyboard.md](ui-and-keyboard.md#accessibility)) |
| 35 | kyubi-ctl's decisions | `kyubi-core::ctl` | CT-1 to CT-14 | A `kyubi-ctl` call takes its data root from a flag before the environment and from the environment before the scan, uses the newest instance of a root (of `--pid`'s process when one is given), and uses a scanned root only when it is the one whose instance answered, never one of several; a `wait` condition holds exactly when the app's answer says so; a snapshot blocks exactly when a panel holds a dialog open; a panel's ref finds the panel of its number, and only when the view it names is that panel's; `fixture login` finds the account an earlier login recorded exactly when the snapshot lists one of that `acct-id` that is not removed, and takes a new login as made exactly when the account at the first new place syncs (CT-13 and CT-14, specified and proved on 2026-12-12; `fixture login` asks them since 2026-12-14) ([D25](architecture.md#decision-records), [D26](architecture.md#decision-records)) |
| 36 | Timeline list | `kyubi-core::timeline_list` | TL-1 to TL-19 | After every diff of a timeline's rows the panel's list holds the rows eyeball-im leaves in the mirror, and only the rows the diff names are measured again; the selection rests only on a row KS-35 allows, moves to the nearest such row without wrapping, stays on its row wherever a batch moves it, and gives way to the nearest row that is left when its own is gone, never to a row that is new; a paging key moves it half a page or a page of the rows on screen that it may rest on, and stops at the ends (TL-15 to TL-17, specified and proved 2026-12-12); from no selection `j` and `k` select the oldest and the newest row on screen, and a loaded page steps the watch again (TL-18 and TL-19, D82, specified and proved 2026-12-12); older rows are asked for only near the start of the list, one request at a time, and never once the start of the timeline is reached ([ui-and-keyboard.md](ui-and-keyboard.md#the-timeline)) |
| 37 | Theme contrast | `kyubi-core::theme` | BC-1 to BC-5 | A theme's findings are exactly the pairs the design names whose colours lack their contrast: each text token on each surface below 4.5:1, the focus ring, the border, the accent and each account colour beside each surface below 3:1, by WCAG's ratio over the sanitizer's luminance table; each once, in one order ([ui-and-keyboard.md](ui-and-keyboard.md#theme-files-and-tokens)) |
| 38 | Member order and filter | `kyubi-core::members` | MB-1 to MB-8 | The members view lists exactly the members its filter matches, each once; creators first, then by power level and by name, members the rule does not tell apart in the order given; the rule orders every two members, the list is the only one it allows, and a filter never reorders; the selection stays on its member when the list changes, and is dropped when the member is no longer listed (MB-8, specified and proved on 2026-12-12; the view does not ask it yet) ([ui-and-keyboard.md](ui-and-keyboard.md#views), MSC4289) |
| 39 | Custom-event edits and reaction rows | `kyubi-core::custom_event` | CE-1 to CE-13 | Only a valid edit of a custom event applies (one of the event's room, sender and type, no state event, with an `m.new_content`, not redacted, and encrypted where the event is), and of the valid ones the most recent, by timestamp and then by the larger event ID, in whatever order they arrived; a reaction row counts each user once for a key, leaves out redacted reactions and those of ignored users, and stands in the order of its earliest reactions, so a later reaction moves no group ([features-and-mscs.md](features-and-mscs.md#limits-of-the-module-path), Matrix v1.19) |

Components 8 to 39 are decisions that
[D15](architecture.md#decision-records) moves into the core
([Placement under D15](#placement-under-d15)). Their module names are
proposed.

CI runs `cargo verus verify` unfocused, with `--no-cheating`, and the
[API scan](#api-safety-check), on both workspaces, which covers every
crate that sets `verify = true`, island crates included. It checks
formatting with verusfmt, and it builds and tests both workspaces with
plain `cargo` on the same toolchain to prove ghost erasure.

## Why Verus

kyubi's riskiest decisions are small, pure functions over plain data:
which keys may leave an account, which setting value wins, whether a
SOCKS client presented the right credentials, whether a layout edit
dropped a panel. Tests sample these functions; a proof covers every
input. Verus fits this shape for four reasons.

- **It verifies ordinary Rust.** The verified code is the code that
  ships. There is no extraction step and no second implementation to
  keep in sync. Spec and proof code are erased when the crate is built
  ([erasure.md][erasure]).
- **It works with Cargo.** `cargo verus` opts crates in one at a time
  with `[package.metadata.verus] verify = true`, and unannotated crates
  compile normally ([cargo_verus.md][cargo-verus-guide]).
- **It scales to this size.** Published Verus systems verify a few
  thousand lines of exec code at proof-to-code ratios between 2.9 and
  13.3, most in under a minute on 8 cores
  ([Expected scale](#expected-scale)). kyubi's core is estimated at
  about 5,100 to 8,400 lines of exec code for the eighteen components
  specified here.
- **It confines assumptions.** `--no-cheating` rejects `assume`,
  `admit`, `external_body` and `assume_specification` outside code
  marked `#[verus::trusted]` ([tcb.md][tcb]). That makes the trusted
  base a file a reviewer can read.

The cost is a pinned, weekly-moving tool with its own Rust toolchain.
[D1](architecture.md#decision-records) absorbs it by pinning the whole
workspace to that toolchain.

## Verified core, unverified shell

### The two verified crates

**Decided** (crate map in [architecture.md](architecture.md#crate-map);
first boundary in
[Shape of the system](architecture.md#shape-of-the-system)).

- **`kyubi-core`** holds the workspace and its layout trees, the
  settings resolver, gate evaluation, the key-pool policy, the Matrix
  identifier and URI parsers, the device-name generator and typed-name
  checker, the log redactor's span finder, the egress decision, and
  every other decision D15 places there (components 8 to 18 below, and
  those listed under
  [Decisions without a section yet](#decisions-without-a-section-yet)).
  It is synchronous and deterministic, does no I/O, and depends on
  `vstd` only: no GPUI, matrix-sdk, ruma, tokio or serde.
- **`kyubi-socks`** lives in the `tor/` workspace
  ([D5](architecture.md#decision-records)) and holds the SOCKS5 subset
  parser and the credential-to-account map used by `kyubi-tor`. It also
  depends on `vstd` only.

No other crate is verified as a whole. A shell crate may hold a verified
island; it then sets `verify = true` too, with only the island inside
`verus!{}` (proposed, [Verified islands](#verified-islands)). No island
ever adds a dependency to `kyubi-core` or `kyubi-socks`.

```mermaid
flowchart LR
    subgraph shell["shell"]
        ui["kyubi-ui<br/>GPUI views"]
        settings["kyubi-settings<br/>files, schema, serde"]
        matrix["kyubi-matrix<br/>matrix-sdk actors"]
        media["kyubi-media<br/>decoding, re-encoding, metadata parsing"]
        tor["kyubi-tor<br/>arti, tokio I/O"]
        net["kyubi-net<br/>reqwest, Tor supervisor"]
        islands["verified islands (candidates)<br/>inside kyubi-matrix, kyubi-tor,<br/>kyubi-settings, kyubi-media"]
    end
    subgraph verified["verified (Verus)"]
        core["kyubi-core<br/>workspace, resolver, gates, key-pool policy,<br/>ids, device names, redactor spans, egress, redirect hops,<br/>link actions, send checks, notifications, timing, appearance,<br/>screen-capture exclusion, room list, keyboard tools, sanitizer,<br/>attachments, account state"]
        socks["kyubi-socks<br/>SOCKS5 parser, credential map"]
        tcb1["kyubi-core::trusted"]
        tcb2["kyubi-socks::trusted"]
    end
    ui -- "edits, opens, focus moves, keystrokes,<br/>HTML node trees, OS appearance, links,<br/>capture-setting reads" --> core
    settings -- "layers, facts" --> core
    matrix -- "snapshots, share and send requests,<br/>event facts, room-list keys, token errors" --> core
    media -- "sniffed types, metadata inventories" --> core
    net -- "policies, destinations, redirect hops,<br/>helper events, lease questions, delay seeds" --> core
    tor -- "bytes, read sizes" --> socks
    core --- tcb1
    socks --- tcb2
```

### What is never verified

**Decided** for the crates (the crate map fixes them); the reasons are
recorded here. Under D18 a synchronous kernel inside one of these crates
may still be attempted as a verified island; what the table names is
what stays unverified around it.

| Never verified | Reason |
|---|---|
| GPUI views, GPUI focus handles, rendering, reconciliation of the layout tree into entities | GPUI's types and closures are outside Verus's supported subset, and their correctness is visual. `kyubi-ui` is tested with GPUI's test dispatcher. Which panel receives focus, and where an opened panel lands, are core decisions (LT-8, LT-16, LT-19); only carrying them out in GPUI is shell code. |
| Async code: account actors, sync loops, the Tor supervisor, file watching | Verus does not support `async fn`, async blocks or `.await` ([features.md][features]). The supervisor's restart decisions are core decisions (component 13); only the waiting and spawning are shell code. |
| Networking I/O: `kyubi-net`'s reqwest clients, SOCKS I/O in `kyubi-tor`, arti | I/O is unsupported. Whether a request may leave, and by which route, is the core's egress decision ([D16](architecture.md#decision-records), component 13), and that decision is verified. That `kyubi-net` builds the client the decision names, and that reqwest honours it, is tested ([privacy-and-security.md](privacy-and-security.md#fail-closed-rules)). |
| matrix-sdk and ruma glue in `kyubi-matrix` | Third-party types and async APIs. The glue converts SDK state into the plain snapshots the core decides on. Timeline merging and local-echo reconciliation are candidate islands. |
| serde, JSON Schema, JSONC, YAML and TOML parsing and lossless editing in `kyubi-settings` | `Debug` and `serde::Serialize` are listed as not supported ([features.md][features]), and the editors are third-party CSTs. Property tests and fuzzing cover them ([configuration.md](configuration.md)). The conversion of parsed documents into core layers is a candidate island. |
| Decoding, re-encoding and metadata parsing in `kyubi-media` | Library work (`image`, `moxcms` and the metadata parsers in [privacy-and-security.md](privacy-and-security.md#metadata-in-content)), EX-3 and EX-5. What is sent is component 17's decision; converting the parsers' findings into its inventory is a candidate island. |
| Cryptography: Megolm, Olm, store encryption, Argon2id, key export files | Owned by matrix-sdk-crypto and audited crates. kyubi decides *which* local account may decrypt for another, never *how* anything is encrypted or decrypted. |
| `Debug`, `Display` and log formatting | Unsupported for verification; implemented outside `verus!{}`. `kyubi-core` holds them in one module, `fmt`, outside `verus!{}`: impls only, no logic ([D30](architecture.md#decision-records), [Q26](open-questions.md#for-the-user)). |

`kyubi-core` never holds secrets: the key-pool policy sees account
facts, session IDs and verification levels, never key material or
message content. `kyubi-socks` is the exception by design. Its
credential map holds the per-account SOCKS credentials, which
`kyubi-tor` passes in; how they are generated and handed over is
designed in
[privacy-and-security.md](privacy-and-security.md#tor).

### How the shell uses the core

**Proposed** (pattern), following
[calling-verified-from-unverified.md][safe-api-guide].

The shell builds plain input values, calls one core function and acts on
the value it returns. Four rules keep a careless shell from undermining
the proofs:

1. **No preconditions on public functions.** A `requires` clause on a
   function the shell calls is an assumption about the shell, and
   nothing checks it. Public exec functions in both verified crates have
   no `requires`. `just verify` enforces this with a source scan
   ([below](#api-safety-check)).
2. **Invariants live in types.** Structured state (`Layout`,
   `LayerStack`, `KeyPoolPermit`, `CredentialMap`) is a struct with
   crate-private fields and a `#[verifier::type_invariant]`. The shell
   cannot construct or mutate it except through verified functions.
3. **Checked constructors for outside data.** Anything that arrives from
   disk, from matrix-sdk or from the network enters through a
   constructor that returns `Result` and is proved to return `Ok`
   exactly when the input is well formed (properties LT-12, SR-0 and
   SX-4).
4. **Capability tokens for permissions.** A permission the shell must
   hold before an effect is a value only the core can construct:
   `KeyPoolPermit` for a pooled decryption, `SendPermit` for a message,
   `ReceiptPermit` for a receipt or typing notice, `EgressPermit` for a
   route out of the machine, `AttachmentPermit` for an upload,
   `HierarchyPermit` for a page of a space's hierarchy,
   `SpaceEditPermit` for an edit of a space's children, `Authorized` for
   a SOCKS connection. It has private fields, no public constructor and
   no `Clone`, and the shell's effect function takes it by value. Its
   type invariant records the facts that held when it was issued.

Errors are `Result` values with enumerated reasons that the shell maps
to UI text. The core never panics on any input; every component lists
totality as a property.

## Placement under D15

**Decided** by [D15](architecture.md#decision-records): logic goes in
the verified core by default. This section lists the exception classes
D15 refers to, the decisions it adds to the core, and what "verified"
requires of each function there.

### The placement test

A function belongs in `kyubi-core` if it could be written over plain
data (integers, strings, `Vec`, enums, structs) once its inputs were
converted. The shell converts the inputs, calls the core and carries out
the answer. Where the answer authorizes an effect, it is a capability
token ([rule 4](#how-the-shell-uses-the-core)). A helper that decides
something is not written in a shell crate for convenience, and logic is
not moved out of `verus!{}` with `#[verifier::external]` or into a shell
crate to escape a hard proof. A proof that cannot be finished stays an
open, failing item, and the user is asked.

### Exception classes

**Decided** by [D15](architecture.md#decision-records), which names EX-1
to EX-4 and puts the list here (AGENTS.md points here too). EX-5 is the
parsing and serializing that D15 leaves to shell crates, listed so that
a parser which starts to decide is caught. The IDs, the examples and the
comment rule are **proposed**. This is the complete list. Code that
decides something stays out of `kyubi-core` only when it falls in one of
these classes, and a comment at the code names its class by ID. "Faster
to write outside the core" is not a class.

| ID | Class | Why it stays in the shell | Examples | How it is covered |
|---|---|---|---|---|
| EX-1 | Floating-point pixel geometry | The guide lists floating point as "Partially supported" ([features.md][features]), and kyubi's proofs use integers only | element bounds, a divider drag's pixel delta before it is rounded to integer weights, converting a dock's text-unit size to pixels | GPUI tests with recorded layouts |
| EX-2 | Text shaping | Done by GPUI's text system and the platform | line breaking, glyph widths, truncation with an ellipsis, the width of a text unit | GPUI tests; visual review |
| EX-3 | Unicode tables and other work delegated to a library | The tables and algorithms are owned by a library; re-proving them would mean re-implementing it | case folding for palette matching, grapheme boundaries, the HTML parser behind the sanitizer, the log redactor's keyed hash, AEAD encryption of the settings-sync blob | the library's own tests; property tests at the boundary |
| EX-4 | Async control flow | Verus does not support `async` ([features.md][features]) | account actors, draining diff streams, waiting for a delay the core computed, the Tor connect gate reading the state the core computed, spawning the helper | `#[tokio::test]` and GPUI test-dispatcher tests |
| EX-5 | Parsing and serializing file and wire formats | serde and the CST editors are third-party and outside the supported subset ([features.md][features]) | JSONC, YAML and TOML in `kyubi-settings`, saved layouts, the helper's stdout protocol, splitting a URL into scheme and host (the scheme of a clicked link, in `kyubi-ui`'s `workspace/rich_rows.rs`) | property tests and fuzzing |

What is not an exception, because it decides nothing: I/O itself
(reading marker files, mode bits and ACLs, files, sockets), calls into
matrix-sdk, arti, GPUI and the OS, rendering, and the conversion of
library types into core types at the boundary. That code holds no
choice. When a conversion would need one (which flags to keep, which
state counts), the choice goes to the core and the conversion passes raw
facts.

Code under an exception is kept as thin as the library allows. Its
output is converted into core types, and any decision over that output
is made by the core. For example, `kyubi-ui` rounds pixel bounds to
integers and the core picks the focus target; an HTML library parses
`formatted_body` and the core's sanitizer decides what is kept; the
supervisor waits and spawns, and the core decides when.

Adding a class is a change to this table and to D15's reasoning. It
needs a reason why Verus cannot reasonably prove the code, and the
user's review (proposed).

Under [D18](architecture.md#decision-records) this table is also the
experiment's maintained map of where verification stops
([Where verification stops](#where-verification-stops)). Until code
exists, its examples are the planned placements; from the first shell
commit on, they are kept current as the list of places that hold code
under each class.

### Decisions D15 adds to the core

Besides components 1 to 7, the sibling documents place these decisions
in `kyubi-core`. Each has a component section below or is folded into an
existing one:

| Decision | Where it is specified | Owner of the rule |
|---|---|---|
| Regions, links, previews, collapsed groups, what each group draws, where an opened panel lands, the closed-panel list, the jump list, layout undo and the layout loaders | [1. Workspace and layout tree](#1-workspace-and-layout-tree), LT-13 to LT-37 | [D17](architecture.md#decision-records), [ui-and-keyboard.md](ui-and-keyboard.md#the-layout-tree) |
| Whether a panel may be in a window of a profile, from the registry's rows; the edits and the loaders that ask first | [1. Workspace and layout tree](#1-workspace-and-layout-tree), LT-44 to LT-46 and LT-48 to LT-51 | [D37, D79](architecture.md#decision-records) |
| What a save of a workspace keeps and leaves out, and the description it is written as | [1. Workspace and layout tree](#1-workspace-and-layout-tree), LT-53 to LT-55 | [ui-and-keyboard.md](ui-and-keyboard.md#persistence), [D8, D15, D17](architecture.md#decision-records) |
| Where a panel lands that the app opens without the user's action, and that focus stays where it is | [1. Workspace and layout tree](#1-workspace-and-layout-tree), LT-47 and LT-52 | [ui-and-keyboard.md](ui-and-keyboard.md#focus-rules), [accounts-and-crypto.md](accounts-and-crypto.md#verification) |
| The directional focus target, its edge step into an adjacent region, and reading order | folded into the layout tree, LT-8 and LT-21 | [ui-and-keyboard.md](ui-and-keyboard.md#directional-focus) |
| The window's profile, the profile chain, condition facts, the `m.media_preview_config` meet, the values expected after an edit, the settings-sync merge, `permits` and `nonempty_scopes` | [2. Settings resolver](#2-settings-resolver), SR-14 to SR-21 | [configuration.md](configuration.md#properties-verificationmd-proves) |
| Which rows the key pool takes, which accounts it asks, whether a pooled result is shown, whether an action on a pooled row needs confirmation, how a backup is downloaded, and which waiting rows are asked again; the coordinator's choices: which sight of a row takes it up, which rows are asked again when an account starts, a key stream lags or the pool turns on, whether a result stays, how a row stands between the account's own decryption and the pool's, what an unread setting counts as, which rows the selection rests on, and which actor counts as signed in and unlocked; the coordinator's bookkeeping: which candidate one ask names next and when it ends, which rows are asked again when the pool turns on, what a seat taken, a rejected token and a stop do to what the pool knows of an actor, and which rows a stopped requester loses; whether the room's `key_pool.confirm` leaves the asking on; which sight of an undecryptable row fetches its key from the account's backup, and again after a fetch that found nothing | [3. Key-pool policy](#3-key-pool-policy), KS-17 to KS-42 | [accounts-and-crypto.md](accounts-and-crypto.md#the-local-key-pool), [D46](architecture.md#decision-records) |
| Whether a feature module's gate is open for a context, at which server tier, for which reason, and which identifiers the module then uses | [8. Gate evaluation](#8-gate-evaluation) | [features-and-mscs.md](features-and-mscs.md#the-gate) |
| Which account may send a receipt or typing notice, and when the window asks for one; whether a read receipt is public and which typing notice is ended and turned on, from what reading their settings gave | [9. Sending-account checks](#9-sending-account-checks) | [ui-and-keyboard.md](ui-and-keyboard.md#focus-rules), [accounts-and-crypto.md](accounts-and-crypto.md#no-side-effects-across-accounts) |
| The send-as check and its send permit; what an unread `composer.confirm_send` does to a send, and when a session counts as having confirmed one; which send waits behind a panel's confirmation | [9. Sending-account checks](#9-sending-account-checks) | [accounts-and-crypto.md](accounts-and-crypto.md#never-sending-from-the-wrong-account) |
| Which flagged events are reported at all, what an unknown encryption state, the settings as they were read and the threads module's activity count as, whether a notification is shown, with what content, and its posted title and body; an account's highlight count from its rooms, whether a "do not disturb" still holds, what the account's mute counts as when it was read, and whether the process hands notifications to the operating system | [10. Notification decision](#10-notification-decision) | [accounts-and-crypto.md](accounts-and-crypto.md#notifications-and-unread-counts), [privacy-and-security.md](privacy-and-security.md#matrix-leak-controls) |
| Start, rotation, batching, leave and upload delays and orders, and the wait before a Tor account's connect gate reopens, from a seed the shell supplies | [11. Timing schedule](#11-timing-schedule) | [accounts-and-crypto.md](accounts-and-crypto.md#timing-linkage-d11), [configuration.md](configuration.md#optional-settings-sync-one-encrypted-blob), [features-and-mscs.md](features-and-mscs.md#when-the-gate-is-re-evaluated) |
| The theme mode | [12. Appearance resolution](#12-appearance-resolution) | [ui-and-keyboard.md](ui-and-keyboard.md#following-the-os) |
| Whether a request may leave and by which route, and the `EgressPermit` (`kyubi-core::egress`); whether a redirect hop is followed; which action a clicked link gets, also in a panel whose policy the shell does not know, and what a Matrix link opens; which isolated slot a third party's request takes over Tor, which ICE server URIs a calls module keeps, whether a homeserver URL preview is requested and whether one media item loads; which network policies an account may have, and whether the system the markers name counts; accepted homeserver and proxy URLs; the Tor helper's restart rule, what a failed spawn counts as, when a lease is sent to the helper, and whether the helper is needed | [13. Network decisions](#13-network-decisions) | [D16](architecture.md#decision-records), [privacy-and-security.md](privacy-and-security.md#the-egress-decision), [Redirects](privacy-and-security.md#the-one-http-client-constructor), [Links and permalinks](privacy-and-security.md#matrix-leak-controls), [privacy-and-security.md](privacy-and-security.md#tor) |
| The navigator's tabs for an account, which rooms a tab lists, which memberships count as having left a room, the tab kept when the account's spaces change, which accounts are offered for a space edit and which of them is shown, what a space without a level for `m.space.child` asks of them, and the `SpaceEditPermit` | [14. Room list](#14-room-list) | [D38](architecture.md#decision-records), [D59](architecture.md#decision-records), [accounts-and-crypto.md](accounts-and-crypto.md#spaces-across-accounts) |
| Which-key entries and hint labels | [15. Keyboard tools](#15-keyboard-tools) | [ui-and-keyboard.md](ui-and-keyboard.md#keyboard-tools-which-key-palette-switcher-hints) |
| The keymap's conflict findings and their severities | [15. Keyboard tools](#15-keyboard-tools), KT-12 to KT-18 | [ui-and-keyboard.md](ui-and-keyboard.md#conflict-detection) |
| The rich-text sanitizer's allowlist and limits | [16. Rich-text sanitizer](#16-rich-text-sanitizer) | [ui-and-keyboard.md](ui-and-keyboard.md#rich-text-formatted_body-to-kyubis-span-model) |
| Neutral attachment names, `body` and `filename`, fixed-language generated text, the attachment send permit; what is done with an attachment (re-encode, strip, leave as it is, ask, refuse), which segments, chunks and blocks of a stripped image are kept, the flags of a stripped WebP file, the orientation transform and the orientation block kyubi writes; the name the save dialog offers for an inbound file; the size a re-encoded image is scaled to and the format it is written in; which parts of an image are benign and which are findings | [17. Attachment decisions](#17-attachment-decisions) | [privacy-and-security.md](privacy-and-security.md#core-and-shell) |
| The account actor's state: where it starts, and what a report of the sync service, an `UnknownToken` error and the actor's shutdown make of it; where a restored account starts, and what an unlock, a report of the Tor bridge, a pause, a resume, the server's answer to the check of D13 and a login make of it; whether a login resumes the account or replaces its store | [18. Account state](#18-account-state) | [accounts-and-crypto.md](accounts-and-crypto.md#states), [Token refresh and server-side sign-out](accounts-and-crypto.md#token-refresh-and-server-side-sign-out) |
| Where a run's log filter comes from | [21. Log filter source](#21-log-filter-source) | [architecture.md, D34](architecture.md#decision-records) |
| Whether the removal of an account begins, which step it takes next and in which order, what a failed step does to it, and the `RemovalTicket` | [20. Storage decisions](#20-storage-decisions), ST-13 to ST-17 | [accounts-and-crypto.md](accounts-and-crypto.md#removing-an-account), [D11](architecture.md#decision-records) |
| The `auto` account marker colour, and an account's position among the registry's orders once removals have left gaps; moving a navigator list's selection | [22. Account markers and selection moves](#22-account-markers-and-selection-moves) | [accounts-and-crypto.md](accounts-and-crypto.md#account-markers), [D38](architecture.md#decision-records) |
| Whether a window is hidden from screen capture, when the setting was read, when its read failed and when there are no settings | [23. Screen-capture exclusion](#23-screen-capture-exclusion) | [D42](architecture.md#decision-records), [privacy-and-security.md](privacy-and-security.md#screen-capture) |
| Which invites are pending, what the user's invite, retry and invite-without-history and the outcome of a send do to them, and when an invite goes out without its history share | [24. Pending invites](#24-pending-invites) | [D46](architecture.md#decision-records), [accounts-and-crypto.md](accounts-and-crypto.md#when-the-history-share-fails-q70) |
| Which of the verification panel's actions a flow takes at its step, and which of the request's and the SAS's states says where the flow stands | [25. Verification actions](#25-verification-actions) | [D25](architecture.md#decision-records), [accounts-and-crypto.md](accounts-and-crypto.md#verification) |
| Whether one of the user's accounts may ask its homeserver for another's identity, whether it may then sign that account's master key, and the two permits | [25. Verification actions](#25-verification-actions), KV-9 to KV-12 | [accounts-and-crypto.md](accounts-and-crypto.md#cross-verifying-own-accounts-optional-off) |
| Whether the other user of a verification is another of the user's own accounts, whether a request to them goes out, and which actions a flow with them takes | [25. Verification actions](#25-verification-actions), KV-13 to KV-16 | [accounts-and-crypto.md](accounts-and-crypto.md#cross-verifying-own-accounts-optional-off) |
| Which responses to a poll count and for which answers, when a poll closed, who may end it, and whether its results are shown; whether an account can vote yet and which ballot its vote starts from; when a failed back-fill of a poll's related events is asked for again, and how often | [26. Poll tally](#26-poll-tally) | [features-and-mscs.md](features-and-mscs.md#limits-of-the-module-path), MSC3381 |
| Which threads are treated as subscribed, what a thread adds to its own and its room's badge, whether a thread reply notifies, which threads the thread list's filter shows, and whether the subscription toggle is offered | [27. Thread rules](#27-thread-rules) | [features-and-mscs.md](features-and-mscs.md#threads), MSC4306 |
| Which account pages a space's hierarchy, and the `HierarchyPermit`; whether a child's preview is read from the account's own store or asked of its homeserver; whether a list of a space browser is asked for a page, which list a join goes through, what collapsing a subspace drops, whether a row is removed or expands, whether a move of the selection asks for a page, and what `Open` and `Join` do with the selected row | [28. Space hierarchy paging](#28-space-hierarchy-paging) | [features-and-mscs.md](features-and-mscs.md#spaces), [D11](architecture.md#decision-records) |
| Which of the feature modules' registrations are kept when two name the same thing (module IDs, event types, actions, renderer keys, slash commands and default bindings), which are reported, and whether kyubi then starts; how a module's flag is read for the check of its declaration | [29. Registry duplicates](#29-registry-duplicates) | [features-and-mscs.md](features-and-mscs.md#the-featuremodule-trait), [D10](architecture.md#decision-records) |
| Terms 2 and 3 of the timeline filter: the claim set of a timeline, the deny list, whether an event is admitted, and whether an open timeline is built again after a gate change | [30. Timeline filter](#30-timeline-filter) | [features-and-mscs.md](features-and-mscs.md#timeline-filter-composition), [D10](architecture.md#decision-records) |
| Which renderer key a row is looked up by, whether the key's holder or the generic fallback draws it, and which row of the fallback's table applies | [31. Renderer choice and fallback row](#31-renderer-choice-and-fallback-row) | [features-and-mscs.md](features-and-mscs.md#renderer-registry), [D10](architecture.md#decision-records) |
| Whether the composer's draft is a message, an escaped message or a slash command, and where the command's name and arguments are | [32. The composer's draft](#32-the-composers-draft) | [features-and-mscs.md](features-and-mscs.md#composer-slash-commands) |
| What an edit of the draft does to its mentions and which edit is carried out on the text; what one press of `escape` in the composer does; whether `enter` accepts a completion or sends | [32. The composer's draft](#32-the-composers-draft), SL-6 to SL-13 | [ui-and-keyboard.md](ui-and-keyboard.md#the-composer) |
| Whether the automation endpoint may show a snapshot's text, a named log value, the window's pixels or the OS accessibility tree in clear, and the `RevealPermit` | [19. Data root and the automation gate](#19-data-root-and-the-automation-gate), AG-5 to AG-8 | [testing-and-automation.md](testing-and-automation.md#redaction-and-the-d16-review), [D25](architecture.md#decision-records) |
| Whether the app has settled, from the answers to `kyubi-ctl`'s idle polls | [33. The idle settle rule](#33-the-idle-settle-rule) | [testing-and-automation.md](testing-and-automation.md#waiting-for-idle) |
| Where a `kyubi-ctl` call's data root comes from, which instance of a root it uses and what a scan of the roots chooses; whether a `wait` condition holds of the app's answer; which dialogs the panels hold open and whether one blocks; which listed account an earlier `fixture login` made and whether a new login's account syncs | [35. kyubi-ctl's decisions](#35-kyubi-ctls-decisions) | [testing-and-automation.md](testing-and-automation.md#shape), [D25](architecture.md#decision-records) |
| Which rows of a batch of timeline changes are new messages, which events the live region announces, how new messages are put together, how often, and at which politeness | [34. Announcements](#34-announcements) | [ui-and-keyboard.md](ui-and-keyboard.md#accessibility), [D25](architecture.md#decision-records) |
| Which call on a timeline panel's list follows each diff of its rows; where the selection stands, where it goes on a move and where it stands once the rows have changed; and when the panel asks its account's actor for older rows | [36. Timeline list](#36-timeline-list) | [ui-and-keyboard.md](ui-and-keyboard.md#the-timeline) |
| Which of a theme's colours lack the contrast the design asks of them, and whether two colours have a given contrast | [37. Theme contrast](#37-theme-contrast) | [ui-and-keyboard.md](ui-and-keyboard.md#theme-files-and-tokens) |
| Which of a room's members the members view lists under a filter, and in which order; where its selection is once the list has changed | [38. Member order and filter](#38-member-order-and-filter) | [ui-and-keyboard.md](ui-and-keyboard.md#views), MSC4289 |
| Which edit of a custom event applies, and whether any does; which reactions a reaction row counts, how it groups them, in which order, and which group holds the account's own | [39. Custom-event edits and reaction rows](#39-custom-event-edits-and-reaction-rows) | [features-and-mscs.md](features-and-mscs.md#limits-of-the-module-path), Matrix v1.19 |

#### Decisions without a section yet

The sibling documents also place these decisions in the core. Each needs
a component section with properties here before its code lands, and none
may be written in a shell crate meanwhile:

- from [accounts-and-crypto.md](accounts-and-crypto.md): none since
  2026-12-07. The cross-verify key comparison and its permission to sign
  landed as KV-9 to KV-12 of component 25; the account-state transitions
  the actor does not take yet (unlocking, the Tor bridge, pausing and
  resuming, an unsupported server and signing in again) as AS-9 to AS-15
  of component 18, beside the three it takes, which are component 18
  since 2026-12-05. Whether a verification request names another of the
  user's own accounts, which is refused, landed as KV-13 to KV-16 of
  component 25 on 2026-12-12, specified and proved the same day;
- from [privacy-and-security.md](privacy-and-security.md): none since
  2026-12-07. The Unix mode-bit predicate landed as ST-11 and ST-12 of
  component 20; the isolated-slot mapping, the ICE server filter,
  whether a homeserver URL preview is requested and whether one media
  item autoloads as EG-21 to EG-24 of component 13; what to do with an
  attachment, the keep allow-lists, the orientation transform and the
  eight synthetic EXIF byte strings as AT-9 to AT-17 of component 17;
  and the saved-file name and extension rule as AT-18 and AT-19 of
  component 17. The two decisions of the image pipeline that the
  design's table does not list, the size an image is scaled to and the
  format it is encoded in, landed as AT-20 to AT-23 of component 17 on
  2026-12-12, specified and proved the same day; the format changed on
  2026-12-13 for [D85](architecture.md#decision-records), as AT-32,
  specified and proved the same day;
- from [features-and-mscs.md](features-and-mscs.md): none since
  2026-12-07, when the rest of module-side aggregation, which edit of a
  custom event applies and how a reaction row is grouped, landed as
  component 39 (the poll tally landed as component 26 on 2026-12-03;
  whether a gate change means an open timeline is built again as EF-11
  of component 30 on 2026-12-05; the check of each module's egress
  declaration as RG-9 and RG-10 of component 29, and the slash-command
  split as component 32, both on 2026-12-05; the room predicates, "can
  send" in rooms of version 12 included, are GT-6; which account pages a
  space's hierarchy is component 28 and the thread badge, notify and
  treat-as-subscribed rules are component 27, both since 2026-12-03;
  duplicate detection at startup is component 29, filter terms 2 and 3
  with the claim set and the deny-list table are component 30, and the
  renderer key and fallback-row choice are component 31, all three since
  2026-12-03);

Until a decision has property IDs, nothing checks that its code is
properly verified, so this list is the record of that gap and shrinks
only when a section or a fold lands. Proposed homes (2026-11-29): the
isolated-slot mapping and the ICE server filter fold into
[13. Network decisions](#13-network-decisions), beside the egress route,
where the redirect-hop rule landed on 2026-12-01
([Redirect hops](#redirect-hops), EG-16 to EG-20), and where both landed
on 2026-12-07 with the URL preview and the media item
([Isolated slots](#isolated-slots), [ICE servers](#ice-servers),
[Previews and media](#previews-and-media)); the rest of the attachment
table and the saved-file name rule into
[17. Attachment decisions](#17-attachment-decisions); the other
account-state transitions into [18. Account state](#18-account-state);
the keymap conflict findings into
[15. Keyboard tools](#15-keyboard-tools), where palette ranking landed
on 2026-11-29 (KT-9 to KT-11) and they did on 2026-12-07 (KT-12 to
KT-18). The rest need sections of their own; the last of them, what was
left of module-side aggregation, got its section on 2026-12-07
(component 39). Nothing of
[ui-and-keyboard.md](ui-and-keyboard.md#what-kyubi-core-decides)'s table
is on the list since 2026-12-07: its last entries landed as components
34 and 36, as SL-6 to SL-11 of component 32, as component 37 and as
KT-12 to KT-18. The composer's `enter`, which that table also gives the
core, was never on the list; it is SL-12 and SL-13 of component 32 since
2026-12-12.

### What counts as verified

A function in a verified crate counts as verified only when all of these
hold:

1. **Every public exec function's `ensures` states its documented
   property.** The doc comment names the property IDs from this
   document, and the `ensures` clauses state them. Verus's default
   checks (no overflow, no out-of-bounds indexing, termination) are not
   a property. A public exec function with no `ensures` is a defect.
2. **No `ensures` is trivially true.** Review checks each new or changed
   `ensures` against the property it names and rejects one that holds
   for every implementation, such as `r == r`, a clause implied by the
   return type, or a clause that only restates a `requires`. The
   property tests ([below](#property-tests-in-the-shell)) are the second
   check: a spec they cannot tell apart from a wrong implementation is
   too weak.
3. **Assumptions stay in the trusted module, and changes to it need the
   user's review.** `assume`, `admit`, `external_body` and
   `assume_specification` appear only in the crate's one
   `#[verus::trusted]` module
   ([below](#one-trusted-module-per-verified-crate)). The commit that
   adds to it says so.
4. **The gate run passes.** The unfocused `cargo verus verify` run with
   `--no-cheating` succeeds ([No-cheating mode](#no-cheating-mode)), and
   so does the [API scan](#api-safety-check).
5. **Each property's rule is stated twice and its mutants are planned**
   ([D77](architecture.md#decision-records), for properties specified or
   changed from 2026-12-12 on; [D84](architecture.md#decision-records)).
   Its property section names a second statement of the rule in another
   form than the spec function its contract names; the ledger entry
   records the planned slips and misreadings (which the independent
   mutation pass runs, and records which Verus rejected), and names the
   test that checks the spec apart from its author, or its `TODO.md`
   item
   ([implementation/verus.md](implementation/verus.md#specifications-that-catch-a-wrong-rule)).

## Reach of verification (D18)

**Decided** by [D18](architecture.md#decision-records), which records
the user's answer to [Q67](open-questions.md#for-the-user) of
2026-11-29. Kyubi is the experiment R8 names: how far AI-written,
Verus-verified code reaches in a practical application. The scope of
verification is therefore set by what Verus can express, not by what a
proof costs. D15 is never narrowed to save effort. No component in this
document is dropped, moved out of the core, given a weaker `ensures` or
postponed indefinitely because its proof is slow or expensive.

Verification reaches outward in three steps:

1. **The pure core.** Every decision that can be written over plain data
   is in `kyubi-core` (or `kyubi-socks`) and verified: components 1 to
   18 and the decisions listed under
   [Decisions without a section yet](#decisions-without-a-section-yet).
2. **Verified islands.** Synchronous kernels inside shell crates that
   touch library types, verified against trusted specifications of the
   library calls they make ([below](#verified-islands)).
3. **Sans-IO shells.** Async code is written so that the logic between
   two awaits is a synchronous step function, which the core or an
   island can take over ([Sans-IO shells](#sans-io-shells)).

What is left over is recorded, not hidden. Every attempt goes into
[verification-ledger.md](verification-ledger.md)
([The ledger](#the-ledger)), and the exception classes are the map of
where verification stops
([Where verification stops](#where-verification-stops)).

Every time and effort figure in this document (the **Effort** paragraphs
and [Expected scale](#expected-scale)) is an estimate for planning, to
be compared with what the ledger measures. None is a budget, a deadline
or a threshold that stops work or narrows scope.

### Verified islands

**Decided** by D18 in principle: beyond the core, agents also try
verified islands, each island describes the library calls it makes in
its crate's trusted module, and each such assumption is listed. The
mechanics below are **proposed**.

An island is a synchronous kernel inside a shell crate whose inputs or
outputs are library types, so it cannot move into `kyubi-core` as it
stands. Where an island's logic can be split into a conversion and a
decision over plain data, the decision still goes to the core (D15). The
island is what remains: the conversion itself, or a kernel that cannot
be separated from the library types it works on.

**How an island is built** (proposed; the Verus behaviour cited was read
in the guide at the pinned release commit on 2026-11-29):

- The island is one module of its shell crate, written inside
  `verus!{}`. The crate sets `[package.metadata.verus] verify = true`
  and depends on `vstd` at the same exact pin as `kyubi-core`
  ([Pins](#pins)). Everything else in the crate stays outside
  `verus!{}`. An item defined outside the macro "will be treated as
  external to Verus automatically, without needing to use
  `#[verifier::external]` at all" ([reference-attributes.md][attrs]), so
  the rest of the crate compiles as ordinary Rust and is not verified.
- Library types the island reads are made known to Verus with
  `#[verifier::external_type_specification]`, which "makes Verus aware
  of the type `SomeStruct` and all its fields (and for an enum, all its
  variants)", or hides them with `#[verifier::external_body]`
  ([calling-unverified-from-verified.md][cuv-guide]). Library functions
  it calls get an `assume_specification`, whose specification Verus
  "assumes ... holds **without proof**"
  ([reference-assume-specification.md][assume-spec]). Both are trusted
  assumptions. `--no-cheating` rejects `assume_specification` outside
  trusted code ([tcb.md][tcb]); `external_type_specification` is not on
  that list at the pinned commit (read 2026-11-29), so kyubi's own rule
  and the `trust-audit` grep keep it in trusted code too. Both live in
  the crate's one `src/trusted.rs`
  ([One trusted module per verified crate](#one-trusted-module-per-verified-crate)).
- The island's public functions follow
  [How the shell uses the core](#how-the-shell-uses-the-core): no
  `requires`, invariants in types, capability tokens for permissions.
  The [API scan](#api-safety-check) and every rule in
  [What counts as verified](#what-counts-as-verified) apply to it as to
  the core.
- The crate map in [architecture.md](architecture.md#crate-map) names
  only `kyubi-core` and `kyubi-socks` as Verus crates; a crate that
  gains an island is marked there in the same commit. Whether
  `cargo verus verify` runs acceptably on a crate that depends on
  matrix-sdk, arti or GPUI is part of
  [Q50](open-questions.md#settled-by-a-test-or-prototype).

**As configured** (2026-12-07). `kyubi-matrix`, `kyubi-settings` and
`kyubi-media` in the root workspace and `kyubi-tor` in `tor/` set
`verify = true`, depend on `vstd` through their workspace's pin and
declare `#[verus::trusted] mod trusted;` inside a `verus!{}` block at
the crate root, over a `src/trusted.rs` that holds nothing yet. Three
things were settled by running them:

- An island crate lists the verified crate it depends on under
  `trusted_crates`, beside `vstd`: `kyubi-core` in the root workspace,
  `kyubi-socks` in `tor/`. cargo-verus then compiles that crate without
  verifying it a second time, and its specifications stay usable across
  the crate boundary (run in a scratch crate against `kyubi-socks` and
  `kyubi-core`, 2026-12-07). The crate is still gated on its own.
- `just verify` runs the gate on `kyubi-settings` and `kyubi-media`
  after the two verified crates, and `just quick` does when the island
  or `kyubi-core` changed ([D83](architecture.md#decision-records)):
  cold, in a worktree's own `target/quick`, the first took 2 min 37 s
  (120 crates through the Verus driver) and the second 49 s (84 crates),
  and the directory grew by about 0.3 GB (one Windows machine beside
  other builds, 2026-12-07). `kyubi-matrix` and `kyubi-tor` pull
  matrix-sdk and arti through the driver, which this machine does not
  build ([D76](architecture.md#decision-records)); `just verify-heavy`
  runs their gate, and only CI's `verify` job runs that. It had not run
  when this was written.
- An island crate sets `fmt-as-rust = true`. `cargo verus fmt` gives
  every file of a `verify = true` crate to verusfmt, which lays out
  ordinary Rust a little differently from rustfmt (it removed the blank
  line after each file's licence header: 130 files of the four crates in
  one run); with the key the crate is formatted by rustfmt as before,
  and the justfile's `fmt` and `fmt-check` give the island's own files
  to `verusfmt --verus-only`, which formats only what is inside
  `verus!{}`.
- A crate with only a binary target verifies like a library (a scratch
  crate, 2026-12-07; `kyubi-tor` itself is CI's to run).

The erasure build of an island crate is the ordinary build CI's lint and
test jobs make of it; `just erasure` stays with the two verified crates.

**How trusted library specifications are written** (proposed):

1. **The weakest specification the proof needs.** Often that is only
   that a getter is a function of its argument (an uninterpreted spec
   function), or a bound on a length. An assumption never restates the
   library's documentation wholesale, because every clause is a claim
   nobody proves.
2. **Sourced.** Each item names the upstream crate, the version locked
   in `Cargo.lock`, and the path of the function or type, and cites the
   source lines it relies on, with the date they were read. Library
   types and functions are named from that source when the island is
   attempted, not from this document.
3. **Exercised.** Each item names the test that checks it against the
   real library: a property test in the same crate that calls the
   function and checks the assumed postcondition. A wrong assumption
   then has a chance to fail somewhere.
4. **Reviewed.** Adding or changing an item needs the user's review, and
   the commit says so, as for the core's trusted module
   ([D15](architecture.md#decision-records)).
5. **Re-read on every bump.** A dependency update re-reads each item's
   source at the new version before the lockfile changes. An item whose
   source changed is re-reviewed, and what broke is appended to the
   island's ledger entry as upgrade breakage.

**How they are listed.** Each island's assumptions are listed one line
per item in [What kyubi trusts](#what-kyubi-trusts), with the island
they belong to, and in the island's ledger entry under "Trusted
assumptions added". Every verified result then states exactly what it
rests on.

**Candidates.** These are the first islands to attempt, from D18. The
properties are candidates too; an island's section with numbered
properties is written here before its code lands, like a core
component's.

| Island | Crate | Kernel | Candidate properties | Library specifications it needs |
|---|---|---|---|---|
| Timeline merge and local-echo reconciliation | `kyubi-matrix` | Converting each matrix-sdk-ui timeline diff into the matching diff on kyubi's `TimelineRow` list ([architecture.md](architecture.md#runtimes-and-threads)), and replacing a local echo with its remote event | Applying the converted diff to the row list gives the conversion of the SDK's list after the original diff; no transaction ID appears in two rows; a local echo is replaced in place when its remote event arrives, never duplicated or dropped | The SDK's diff and timeline-item types and the accessors the conversion reads |
| SOCKS handshake | `kyubi-tor` | The step between `kyubi-socks` and arti: turning `Step::Connect(Authorized)` into the stream request on that account's isolated client, and arti's connect result into the SOCKS reply bytes | The stream request uses exactly the client of the account the `Authorized` token names and the target host unchanged (SX-7); every connect failure maps to a non-zero reply code; no success reply is written before the stream is open | arti-client's stream-request and error-kind types |
| Format-to-core conversions | `kyubi-settings` | Converting the documents `jsonc-parser`, `toml_edit` and `serde-saphyr` produce into the resolver's `Layer` and `Value` (component 2) | The conversion is total; every key and value is kept or reported in a diagnostic that names it; a key defined twice is reported, never silently picked; an integer outside `i64` or a non-integral number becomes a diagnostic, never a wrapped value | The three parsers' document types and accessors |
| Attachment decision inputs | `kyubi-media` | Converting what the metadata parsers report (segments, chunks, tags) into the plain inventory component 17 decides on | Every item a parser reports appears in the inventory; an item kind the conversion does not recognise becomes `Unknown`, which AT-6 treats as not clean; a parse failure becomes a finding, never an empty inventory (as built on 2026-12-07, a failed parse and a type with no parser set `parse_ok: false` instead, which AT-6 refuses; [Q186](open-questions.md#for-the-user)) | The metadata parsers' segment, chunk and tag types ([privacy-and-security.md](privacy-and-security.md#core-and-shell) names the crates) |

The SOCKS parser and the credential map are already verified, without
library types, in `kyubi-socks` (component 7). The `kyubi-tor` island
covers only the part that touches arti's types.

**When an island fails.** Failure is handled differently from the core.
A core function whose proof cannot be finished stays an open, failing
item with its full `ensures` (D15, [Order of work](#order-of-work)). An
island that will not verify is not deleted and does not block the shell:
it stays as ordinary tested code, its attempt is recorded in the ledger
with what stopped it, and the code is listed under its exception class
in [Where verification stops](#where-verification-stops). If no class
fits, adding one is the user's decision
([Exception classes](#exception-classes)).

### Sans-IO shells

**Decided** by D18; the review rule is **proposed**. Async code in a
shell crate keeps every `.await`, task, timeout and I/O call, and
nothing else. The logic between two awaits is a synchronous step
function: the input that just arrived and the current state go in; the
next state and the actions to perform come out. `rustls` and
`quinn-proto` are built the same way. This document already has three:
`Handshake::feed` (component 7), `restart_step` (component 13) and the
actor's `UnknownToken` step (component 18).

A step function goes one of three ways. If it decides over plain data,
it is a core function (D15). If it converts or works on library types,
it is a candidate island. Otherwise it is shell code that is tested
without a network. Await ordering, cancellation and races stay in the
async shell (EX-4), where Verus cannot follow them, and are tested as
[testing-and-automation.md](testing-and-automation.md) designs. In
review, a decision written inside an `async fn` is a defect: it moves
into a step function.

### The ledger

**Decided** by D18. [verification-ledger.md](verification-ledger.md)
gets one entry for every attempt at a component of this document or a
verified island, including failed and abandoned attempts, written by the
agent that did the work, in the same commit. This document says *what*
is to be proved; the ledger says *what happened*. The ledger owns the
entry's fields and their format.

The ledger's figures are taken the same way every time, so entries can
be compared (proposed):

| Field | How it is taken |
|---|---|
| Size and ratio | Verus's `line_count` tool at the pinned commit, which sorts lines into trusted, spec, proof and exec by syntax ([`line_count` README][line-count]); the ratio is (spec + proof) lines over exec lines. The tool builds from the Verus source; whether the release zip ships it has not been checked. |
| Effort: agent time | Wall-clock time of the agent sessions, with the human review time beside it, per property where practical. |
| Human help | The proofs (lemmas or invariant sets) that needed a human-written skeleton before an agent could finish them ([Proof maintenance](#proof-maintenance), rule 6), and which properties they belong to. |
| Upgrade breakage | On each Verus update by the [Updating Verus](#updating-verus) steps: the functions that stopped verifying, the time to repair them, and whether any repair changed a spec. For an island, also each library update that touched a trusted specification. |
| Effort: verification time | The `verus-times` output of the gate run for the module ([CI](#ci)). |

These figures are results, not gates. A high ratio, a long time or many
skeletons is recorded and reported; it does not stop the work or narrow
D15.

### Where verification stops

**Decided** by D18: code left unverified on purpose is listed by
exception class, and the list is the experiment's map of where
verification stopped. The classes are EX-1 to EX-5 in
[Exception classes](#exception-classes), and that table is the map. Each
component's **Not proved** paragraph names the shell code it leaves,
with its class where it has one. Each ledger entry's "Left unverified"
field names the classes of what its attempt left. A commit that adds
shell code under a class, or moves code out of one into the core or an
island, updates the table in the same commit (proposed).

## Toolchain and pinning

### Pins

**Decided** by [D1](architecture.md#decision-records). The values below
were checked on 2026-11-28 against the sources linked.

| Item | Pin | Source checked |
|---|---|---|
| Verus release | `release/0.2026.11.22.1ce6a59`, published 2026-11-23, commit `1ce6a59bd72713cf486a7660097fe5ac57519617` | [GitHub releases API][release-api]; [research/verus.md](research/verus.md) |
| Rust toolchain | `1.100.0` in the repository-root `rust-toolchain.toml`, components rustfmt and clippy | Verus's own [`rust-toolchain.toml`][verus-toolchain] at the release commit says `channel = "1.100.0"` |
| `vstd` | `=0.0.0-2026-11-22-0344` (exact pin) | [crates.io API][vstd-crate] (published 2026-11-22); cargo-verus's [toolchain manifest for the release][manifest] maps the release to this version |
| Verus's own dependencies | `verus_builtin`, `verus_builtin_macros`, `verus_state_machines_macros` at `=0.0.0-2026-11-22-0344`, pulled in by `vstd` | `vstd`'s [`Cargo.toml`][vstd-toml] at the release commit |
| Z3 | 4.16.0, bundled in the release zip | [`source/tools/get-z3.sh`][get-z3] at the release commit sets `z3_version="4.16.0"`; the manifest agrees |
| cvc5, Singular | not used | The manifest lists cvc5 1.3.4 and Singular 4.3.2 for optional prover modes. kyubi's proofs must not need them. |
| verusfmt | 0.7.4 (2026-09-26) | [crates.io API][verusfmt-crate] |

The toolchain manifest does not exist at the release commit itself;
cargo-verus added it later. It is linked at rolling commit `507b5da`
(2026-11-28), where it reads `verus = "0.2026.11.22.1ce6a59"`,
`vstd = "0.0.0-2026-11-22-0344"`, `z3 = "4.16.0"`.

**One `rust-toolchain.toml` for both workspaces** (proposed). rustup
finds `rust-toolchain.toml` by walking up from the current directory
([rustup overrides][rustup-overrides]), so the file at the repository
root also governs `tor/`. `tor/` must not have its own. arti-client 0.48
needs Rust 1.92 ([research/tor-privacy.md](research/tor-privacy.md)),
which 1.100.0 meets. The `verus` launcher runs
`rustup run 1.100.0 -- rust_verify` itself
([research/verus.md](research/verus.md)), so it uses the same toolchain
either way.

The two workspaces pin `vstd` separately, in `kyubi-core`'s manifest and
in `kyubi-socks`'s manifest in `tor/` (or through each workspace's
`[workspace.dependencies]`). They must always name the same version,
because one Verus binary is paired with exactly one `vstd` release (the
toolchain manifest). Within one workspace a second `vstd` cannot appear
anyway: cargo-verus asserts at most one per resolve set, since every
`0.0.0-*` version is semver-compatible with every other
([`metadata.rs`][metadata-rs]).

### Release archives

**Proposed.** CI and developers download the release zip and check its
SHA-256 before use. The digests below are the `digest` fields the GitHub
releases API reports for each asset. They were read from the API, not
computed from downloaded files.

| Asset | SHA-256 |
|---|---|
| `verus-0.2026.11.22.1ce6a59-x86-linux.zip` | `c955d5958877f4f907cce80aa996d4239a481984829d82e325938c7bf242b0db` |
| `verus-0.2026.11.22.1ce6a59-x86-win.zip` | `3e7d238871baf6fe90d4fa978ee2fdf99f2f4589b198e3eeb1f2ddc7038f08a5` |
| `verus-0.2026.11.22.1ce6a59-x86-macos.zip` | `9833442c8d402f329a1ea2cff0117e77e04009031260d6c88b8c771df1b69982` |
| `verus-0.2026.11.22.1ce6a59-arm64-macos.zip` | `8efd216b6d104bfa4fe946373fe7d260ad0db613c2c71d074744f1c91eda1e4d` |
| `verus-0.2026.11.22.1ce6a59-arm64-linux.zip` | `69e059e0256cdfd48ce5f65b72b68dc54ac5c40e2878e07195dd87fb2b582c0e` |
| `verus-0.2026.11.22.1ce6a59-arm64-win.zip` | `57625f016b71cbe72f758edeb6080e33a3942eab9b3427bb0e4fd58e171cbfd9` |

Download URLs have the form
`https://github.com/verus-lang/verus/releases/download/release/<version>/verus-<version>-<platform>.zip`.
The zip contains `cargo-verus`, so the crates.io `cargo-verus 0.0.0`
placeholder is never installed ([research/verus.md](research/verus.md)).
With the user's go-ahead ([Q3](open-questions.md#for-the-user)), the
Windows x86 zip was installed on the development machine on 2026-11-29
after its SHA-256 was checked against the table above;
[dependencies.md](dependencies.md#installed-on-the-development-machine)
records where.

### Updating Verus

**Decided** in outline by [D1](architecture.md#decision-records) (one
commit moves Verus, `vstd` and the toolchain together); the steps are
**proposed**. A Verus update is its own pull request, containing nothing
else.

1. Pick a weekly release. Read its toolchain from the release's
   `version.json` and its `vstd` version from cargo-verus's toolchain
   manifest for that release.
2. Read the upstream changelog and the migration documents
   (`source/docs/migration-*.md`) between the old and new commits. Two
   breaking changes in 2026 (mutable references in `ensures`, iterator
   specs) show that proofs written against an older release can stop
   parsing.
3. In one commit, change:
   - the root `rust-toolchain.toml`, if the toolchain changed;
   - the `vstd` pin in both workspaces;
   - both `Cargo.lock` files (`cargo update -p vstd` in the root and in
     `tor/`);
   - the release name and SHA-256 table in CI and in this document;
   - the pin table above.
4. If the toolchain changed, check that matrix-sdk, arti and
   gpui-component still build on it, as
   [D1](architecture.md#decision-records) requires. A Verus release that
   moves to a toolchain the application stack cannot use is skipped
   until the stack catches up.
5. Run the full CI. Fix proofs that broke without weakening any
   `ensures` or strengthening any `requires`
   ([Proof maintenance](#proof-maintenance)).
6. Record the new verification times, so a slowdown is visible in
   review.

Skipping releases is normal. kyubi updates Verus when it needs a fix or
a feature, or at least before each kyubi release, not weekly.

## Crate configuration

### Cargo.toml

**Decided** by D1 and D15 and the crate map (`verify = true` for
`kyubi-core` and `kyubi-socks`; proposed for a shell crate that holds a
verified island, [Verified islands](#verified-islands)). The keys below
are quoted from [cargo_verus.md][cargo-verus-guide] at the release
commit:

```toml
[package.metadata.verus]
verify = true
```

The `verus_only` cfg is set during verification only, so Rust's
`unexpected_cfgs` check warns about it. In a workspace the guide puts
the declaration in the root `Cargo.toml`:

```toml
[workspace.lints.rust]
unexpected_cfgs = { level = "warn", check-cfg = ['cfg(verus_only)'] }
```

For member crates the guide writes `[lints.rust] workspace = true`. The
Cargo reference's form is a top-level `[lints]` table with
`workspace = true` ([Cargo workspaces, the lints table][cargo-lints]);
kyubi uses Cargo's form. Both workspace roots carry the declaration,
because `tor/` is a separate workspace. Cargo forbids mixing
`[lints] workspace = true` with crate-level lint keys, so the verified
crates inherit the whole workspace lint table. It reaches code inside
`verus!{}` and passes on it
([Q56](open-questions.md#settled-by-a-test-or-prototype)), and a
verified crate verifies and builds in edition 2024 while `vstd` stays
2021 ([Q55](open-questions.md#settled-by-a-test-or-prototype)); both
were tested on 2026-11-29.

**Proposed.** Each verified crate adds `trusted_crates = ["vstd"]` to
its `[package.metadata.verus]`. cargo-verus then compiles `vstd` without
re-verifying it ([`subcommands.rs`][subcommands-rs] removes trusted
crates from the set to verify), which avoids spending CI time re-proving
a library that kyubi trusts anyway
([Trusted computing base](#trusted-computing-base)). Measured on
2026-11-29 (Q51): the gate on `kyubi-core` with it took 59 s, a crate
without it re-verified `vstd` (2,354 obligations) in 3 min 26 s to 5 min
55 s. Both verified crates set it.

### Metadata key names

cargo-verus parses `[package.metadata.verus]` with serde renames. In
[`metadata.rs`][metadata-rs] at the release commit the keys are
`verify`, `trusted_crates` (underscore), and the hyphenated `no-vstd`,
`is-vstd`, `is-core`, `is-builtin`, `is-builtin-macros` and
`fmt-as-rust`. The table in [`CARGO-VERUS.md`][cargo-verus-md] at the
same commit writes `no_vstd` and `is_vstd`; those spellings would not be
read. kyubi uses only `verify` and `trusted_crates`, but anyone adding
another key must copy it from `metadata.rs`, not from the documentation.

### The `verus_only` cfg

Verus sets `cfg(verus_only)` while verifying and leaves it unset in a
plain build. Its one legitimate use is guarding `use` items that import
spec-only names, which are erased in a plain build and would otherwise
fail to resolve. This form is quoted from [erasure.md][erasure], with
the guide's comment lines left out:

```rust
pub mod test_mod {
    #[cfg(verus_only)]
    use crate::ghost_mod::ghost_fn;
}
```

The guide also allows it on configuration attributes, such as
`#![cfg_attr(verus_only, verifier::loop_isolation(false))]`.

Any other use is **unsound**. The guide's caution says conditional
compilation under this cfg "can introduce unsoundness, breaking the
verification guarantees", because Verus verifies one body while the
compiler builds another. kyubi's rule (**proposed**): `cfg(verus_only)`
appears only on `use` items and on `cfg_attr(verus_only, verifier::...)`
attributes. A CI grep rejects any other occurrence in both verified
crates.

### Building without Verus

The guide says Verus-annotated crates build with plain `cargo build`
([cargo_verus.md][cargo-verus-guide]). In a plain build
`verus_builtin_macros` erases spec, proof and ghost code, and `vstd`'s
nightly features sit behind a cfg that plain builds do not set
([research/verus.md](research/verus.md)). Tested for kyubi on 2026-11-29
([Q13](open-questions.md#settled-by-a-test-or-prototype)): `kyubi-core`
and `kyubi-socks` build with plain `cargo` on 1.100.0 (`just erasure`),
and derives inside `verus!{}` behave as Rust's. The erasure job in
[CI](#ci) keeps checking it.

Which build produces release binaries is open:
`cargo verus build --release` compiles the verified crates in the same
run that verified them, while plain `cargo build --release` trusts the
erasure macros to produce the verified code. Both are expected to work
on the [D1](architecture.md#decision-records) toolchain, but neither has
been run against the full workspace graph
([Q50](open-questions.md#settled-by-a-test-or-prototype)).

### Rust subset inside `verus!{}`

**Proposed** coding rules for both verified crates, from
[features.md][features] and
[research/verus.md](research/verus.md):

- No `async`, function pointers, `Pin`, std `Mutex` or `RwLock`, user
  `Drop`, `transmute`, destructuring assignment, I/O or printing.
- No closures with mutable captures; avoid `dyn` in public signatures.
  No `impl Trait` return types on public functions: the
  [API scan](#api-safety-check) rejects them.
- No public traits inside `verus!` (rule 17 of Proof maintenance, D31;
  its reason since [D75](architecture.md#decision-records)): a spec on a
  public safe trait's method would bind implementations nothing
  verifies, and the [API scan](#api-safety-check) refuses the trait.
  Behaviour that varies goes in an enum the core matches on.
- Exec integers are fixed-width and overflow-checked by Verus; specs use
  `int` and `nat`. Geometry and weights are integers, never floats.
- Maps are `Vec`-backed or keyed by `String` or integer types. `HashMap`
  specs need `obeys_key_model::<K>()`, which vstd provides for `String`,
  `str`, integers, `bool` and some `Box` types, and a custom key type
  would need an assumption ([research/verus.md](research/verus.md)).
  They also need `builds_valid_hashers` for the hasher. For std's
  default `RandomState`, vstd provides it as
  `axiom_random_state_builds_valid_hashers`, part of `group_hash_axioms`
  in `group_vstd_default` ([`std_specs/hash.rs`][vstd-hash]). So
  `HashMap<String, V>` with the default hasher needs no assumption in
  kyubi's trusted module.
- Derives inside `verus!{}` build, behave as Rust's and verify
  ([Q13](open-questions.md#settled-by-a-test-or-prototype), answered
  2026-11-29), so `Clone`, `Copy`, `PartialEq`, `Eq` and `Default` may
  be derived (never `Clone` on a capability token). `Debug` and
  `Display` are written by hand in the `fmt` module outside `verus!`
  ([D30](architecture.md#decision-records)). Serialization belongs to
  the shell crates.
- No `unsafe` code, so every public function falls under the
  [API scan](#api-safety-check): no `requires` on a public exec
  function, no `impl Trait` return, and no public trait.

## Trusted computing base

### What kyubi trusts

A verified property holds only as far as the following are correct. None
of them is proved by kyubi.

1. **The specifications themselves.** A proof shows the code meets its
   spec, not that the spec says what was meant. Each spec function
   carries a doc comment stating the requirement in prose, and the
   [property tests](#property-tests-in-the-shell) check the spec against
   independently written expectations.
2. **Verus and Z3.** `rust_verify`, its VIR and AIR encodings, and Z3
   4.16.0.
3. **rustc 1.100.0** code generation, and ghost erasure
   ([Q13](open-questions.md#settled-by-a-test-or-prototype)).
4. **`vstd`.** Its specifications of `std` (`assume_specification`
   items) and its axioms. At the release commit, Verus treats
   assumptions inside `vstd` as allowed under `--no-cheating`
   (`assumptions_allowed` in [`well_formed.rs`][well-formed-rs] exempts
   `vstd` paths).
5. **The trusted module in each verified crate**, described next.
6. **The library specifications of verified islands.** Each island's
   `assume_specification` and `external_type_specification` items state
   what the island assumes about a library it calls
   ([Verified islands](#verified-islands)). They are listed here one
   line per item, with the island, the library version and the test that
   exercises each. As of 2026-12-07 the list is empty: the four island
   crates' trusted modules hold nothing, and each island's section lists
   the items it needs, which wait for the user's review.
7. **The shell's use of decisions.** The core can only make a permission
   unforgeable; it cannot make the shell ask for one. Each component's
   "not proved" list names what the shell must do and how it is tested.

### One trusted module per verified crate

**Proposed.** Each verified crate has exactly one trusted module,
`src/trusted.rs`, declared at the crate root. Every
`assume_specification`, `external_body`, `external_type_specification`,
`axiom fn` and `assume` in the crate lives there. No other file may
contain them. The declaration form is quoted from [tcb.md][tcb]:

```rust
// lib.rs (crate root)
// Trusted models of the environment and external dependencies live here:
#[verus::trusted]
mod trusted;
```

In kyubi the declaration sits inside `verus! { }` at the crate root.
Outside it, a plain `cargo build` fails with "cannot find module or
crate `verus`", because only Verus registers that tool namespace. The
macro accepts it in both builds, and Verus treats the module as trusted:
an `assume(false)` there passes the `--no-cheating` gate, and the same
in a plain module fails it (tested 2026-11-29, M0).

Trusted code must be transitively closed within its crate: every local
item it references must also be trusted, so a change to untrusted code
cannot alter what the trusted code assumes ([tcb.md][tcb]).

The expected content of the trusted modules of `kyubi-core` and
`kyubi-socks` is **nothing**. An island crate's trusted module is the
exception: it holds the island's library specifications, under the rules
in [Verified islands](#verified-islands). For the two verified crates
the design avoids every need for one: inputs are plain data, randomness
arrives as a seed argument, time is not read, and `vstd` already
specifies the `std` operations the components use. If a real need
appears (for example a `std` method that `vstd` does not specify), the
item goes into `trusted.rs` with a comment that names the upstream API,
why it is needed, and the test that exercises it.

Changes to `trusted.rs` need the user's review, and the commit that
makes one says so ([D15](architecture.md#decision-records)). A non-empty
trusted module is listed in this section with one line per item.

### No-cheating mode

**Proposed** for every CI run and every local "done" check from the
first commit. `--no-cheating` rejects, anywhere not marked
`#[verus::trusted]`
([tcb.md][tcb]):

- `assume` and `admit`;
- `#[verifier::external_body]` on functions, including axioms;
- `assume_specification` and `#[verifier::external_fn_specification]`;
- `#[verifier::assume_termination]`;
- calls enabled by `externals_available_without_declaration`.

`#[verifier::external]` is not affected, because on its own it adds no
assumption. D15 forbids using it to move logic out of `verus!{}`, and
the `trust-audit` job in [CI](#ci) flags it.

`--no-cheating` also refuses some command-line flags. At the release
commit [`config.rs`][config-rs] lists `--verify-root`,
`--verify-module`, `--verify-only-module` and `--verify-function` as
"not allowed with `--no-cheating`", together with `--no-lifetime`,
`--no-erasure-check`, `--no-trait-conflicts`, `--is-vstd` and
`--is-core`. Work therefore runs in two phases:

- **Iterate.** While writing a proof, run a focused check
  (`--verify-module` or `--verify-function`) without `--no-cheating`.
- **Gate.** Before calling work done, and in CI, run the unfocused
  `cargo verus verify` with `--no-cheating`, then the API scan
  (`just verify` runs both). Only this run counts.

At the release commit, `rust_verify` refuses to combine `--no-cheating`
with `--is-vstd` ([`config.rs`][config-rs] lists `--is-vstd` among the
flags "not allowed with `--no-cheating`"), and cargo-verus passes
`--is-vstd` to `vstd` and, by default, forwards every argument after
`--` to every `verify = true` package, `vstd` included
([`subcommands.rs`][subcommands-rs]). Read together,
`cargo verus verify -- --no-cheating` would fail while processing
`vstd`. kyubi therefore forwards Verus arguments to the root crates
only, with `--fwd-verus-args-to roots`. A run confirmed it on
2026-11-29: without the flag, `vstd` fails with "`--is-vstd` is not
allowed with `--no-cheating`"
([Q51](open-questions.md#settled-by-a-test-or-prototype)).

### API-safety check

**Decided** ([D75](architecture.md#decision-records), 2026-12-12): the
gate no longer passes `-V check-api-safety`. Three of the rules that
flag enforced are kyubi's and stay, checked by a source scan,
`scripts/verus-api-check.py`, which `just verify` runs after Verus:

- no public exec function has a `requires` (rule 1 above): nothing
  checks a precondition at a call from unverified code;
- no public function returns `impl Trait`;
- no public trait is declared inside `verus!` (rule 17 of Proof
  maintenance): a spec on a public safe trait's method would bind
  implementations nothing verifies.

"Public" is a bare `pub`; `pub(crate)` and narrower items are called
only from inside their crate, where Verus proves each call's
precondition. The scan reads source text as verusfmt lays it out; it is
a lint, not a parser.

The flag also refused every call to a `vstd` function that carries a
`requires`, anywhere in the crate (`vec[i]`, `Vec::insert`,
`Option::unwrap`, `?`, `vec!`, and by reading every `for` loop), and
panicked on `String ==`. Verus proves a callee's precondition at each
call itself, so those refusals guarded nothing; the 2026-12-06 audit
([its section 6](audits/2026-12-06-verus.md)) found they forced most of
the Rust rewritten for the tool, among them the core's 342 `while`
loops. What follows describes the flag as it was used until 2026-12-12.

The guide page [calling-verified-from-unverified.md][safe-api-guide]
names the flag `-V check-safe-api`. At the release commit the source
spells it **`-V check-api-safety`** ([`config.rs`][config-rs],
`EXTENDED_CHECK_API_SAFETY`), the tests use that spelling
([`safe_api.rs` tests][safe-api-tests]), and an unknown `-V` key is an
error ("unexpected extended option"). kyubi used `-V check-api-safety`
until 2026-12-12.

The option is marked "Experimental". Its implementation
([`vir/src/safe_api.rs`][safe-api-rs]) rejects:

- a public, non-`unsafe` exec function with a non-trivial `requires`;
- a provided method of a public trait with one, and an implementation of
  a public trait's method whose declaration has one;
- any `impl Trait` return type;
- an exec method declared in a public safe trait with a non-default
  unwind spec, or with an `opens_invariants` clause that restricts
  implementations.

For every exec method declared in a public safe trait, it also adds an
SMT obligation that the declaration's `ensures` holds for a body that
returns arbitrary values, with the trait's spec functions at their
defaults. In practice only a trivially true `ensures` passes, so the
verified crates declare no public traits with specs (rule 17, D31). The
check does not look at type invariants or capability tokens; those rest
on Rust's privacy rules.

### Precondition-free public APIs

**Proposed.** The rules in
[How the shell uses the core](#how-the-shell-uses-the-core) apply.
Private functions inside a verified crate may have `requires` clauses
freely; the [API scan](#api-safety-check) looks only at public items.

Type invariants have two consequences the designs below account for. A
type invariant "applies to any exec object" and the type must have "no
fields public outside of the crate"
([reference-type-invariants.md][type-inv-ref]). The declaration form,
quoted from the same page, is:

```rust
impl X {
    #[verifier::type_invariant]
    spec fn type_inv(self) -> bool { ... }
}
```

Verus checks the invariant after every constructor, field assignment and
call that takes `&mut X`. It cannot be broken temporarily, and the page
adds: "This can often be worked around by taking mutable references to
the fields" ([same page][type-inv-ref]). Multi-step edits therefore
operate on an inner field that has no type invariant of its own, with
explicit private pre- and postconditions, and the invariant on the outer
type is re-established when the call returns. The layout tree shows the
pattern.

## Verified components

Conventions for this section:

- **Property IDs.** Each property has an ID such as `LT-3`. Proof
  functions carry the ID in their name
  (`lemma_lt3_split_adds_one_panel`) and in their doc comment. Property
  tests cite the same IDs.

- **Property 0**, where a component has one, covers its constructor.

- **Status.** A property backed by a decision record is marked with it.
  Everything else is proposed. A property whose exact statement depends
  on a rule another document owns states the rule as a named spec
  function and links the owner.

- **Sketches.** Spec signatures are unchecked sketches. Most omit
  bodies, end a signature with `;` where a body would go, and use names
  (`Rect`, `Facts`, `AccountSlot`) that the implementation defines. Some
  sketches also leave out `ensures` to show only a shape; the
  implementation may not
  ([What counts as verified](#what-counts-as-verified)). Postconditions
  on `&mut` parameters use the current form, quoted here from
  [migration-mut-ref.md][mut-ref]: `*old(x)` is the entry value and
  `*final(x)` the updated value.

  ```rust
  fn test(a: &mut u8)
      requires *a < 255,
      ensures *final(a) == *old(a) + 1
  {
      *a = *a + 1;
  }
  ```

  A bare `*x` of a `&mut` parameter in an `ensures` clause is an error
  at the pinned commit: "to dereference a mutable reference parameter in
  a postcondition, disambiguate by wrapping it in either `old` or
  `final`" ([`rust_to_vir_expr.rs`][rust-to-vir-expr]). The migration
  page says the same: "You always need to use `old` or `final`." In a
  `requires` clause, `*x` and `*old(x)` both mean the entry value.
  Agents trained on older Verus, where a bare `*x` in `ensures` meant
  the updated value, get this wrong.

- **Effort** figures are estimates: exec lines, proof lines (specs,
  lemmas and hints together, at the 3x to 5x ratio from
  [Expected scale](#expected-scale)), and engineer-weeks for someone
  already fluent in Verus. They have not been validated. They are for
  planning and for comparison with the ledger's measured figures, never
  a budget or a reason to stop (D18).

### 1. Workspace and layout tree

**Purpose.** A window's workspace (glossary) is its regions, the centre
and the left, right and bottom docks, with a layout tree in each, the
panels in them and the links between them
([D8](architecture.md#decision-records),
[D17](architecture.md#decision-records),
[ui-and-keyboard.md](ui-and-keyboard.md#the-layout-tree)). A layout tree
has splits with an axis, two or more children and integer weights, and
tab groups holding an ordered list of panels with one active. The centre
is a free tiling tree. A dock holds a tab group or a small tree of its
own, has its own size in text units, and is left alone by centre-wide
operations. Links say where a navigation panel opens things (target
links) and whose selection filters whose contents (filter links).
`kyubi-ui` reconciles the workspace into GPUI entities; the core's
value, not gpui-component's dock widgets, is the source of truth.

This component is attempted first ([Order of work](#order-of-work)), and
its ledger entry is the first planned one
([verification-ledger.md](verification-ledger.md)).

**Exec data structure.** A flat arena with generational IDs (decided,
[D8](architecture.md#decision-records)), holding the nodes of every
region, with one root per region (proposed). A flat arena rather than a
`Box` tree follows the Atmosphere result that a flat page table verified
at a 4.3:1 ratio against 13.3:1 for a recursive one
([research/verus.md](research/verus.md)). One arena for all regions
means a move between regions is a move inside one structure, so "no
panel is lost" is one proof rather than a proof per pair of trees.

*Unchecked sketch*, matching the data model in
[ui-and-keyboard.md](ui-and-keyboard.md#data-model):

```rust
pub struct NodeId     { index: u32, generation: u32 }   // unique in the workspace's arena
pub struct PanelId    { raw: u64 }                      // unique in the workspace, from a counter
pub struct ContextKey { raw: u64 }                      // interned by kyubi-ui: view kind plus context
pub struct AcctRef    { raw: u32 }                      // interned by kyubi-ui from an acct-id
pub enum Axis { Horizontal, Vertical }
pub enum Region { Centre, Left, Right, Bottom }
pub enum Visibility { Shown, Hidden, AutoHide }
pub enum PanelRole { Start, Navigation, Timeline, Other }
pub enum PanelAccounts { NoAccount, One(AcctRef), All }  // the accounts a panel's context names
pub enum OpenedAs { Preview, Thread }

enum Node {
    Split { parent: Option<NodeId>, axis: Axis, children: Vec<NodeId>, weights: Vec<u32> },
    TabGroup { parent: Option<NodeId>, panels: Vec<PanelId>, active: usize, collapsed: bool },
}

struct Slot { generation: u32, node: Option<Node> }

struct Dock { root: Option<NodeId>, size: u32, visibility: Visibility }   // size in em or lines

pub enum Link {
    Target { from: PanelId, to: NodeId },    // `from` opens into tab group `to`; a timeline's is its thread place
    Filter { from: PanelId, to: PanelId },   // `from`'s selection filters `to`'s contents
}

struct PanelInfo {
    context: ContextKey,
    role: PanelRole,
    accounts: PanelAccounts,
    per_room: bool,                          // the context names a room, thread or space
    opened_by: Option<(PanelId, OpenedAs)>,  // a navigation panel's preview, or a timeline's replaceable thread panel
}

struct Arena {                   // everything layout undo restores
    slots: Vec<Slot>,
    free: Vec<u32>,
    centre: NodeId,              // the centre always has a tree
    docks: [Dock; 3],            // left, right, bottom; a dock may be empty
    panels: Vec<(PanelId, PanelInfo)>,
    links: Vec<Link>,
    focus: NodeId,               // a tab group in any region; the focused panel is its active panel
    zoomed: Option<NodeId>,      // a tab group, or none; while set, no other group is drawn
    mru: Vec<NodeId>,            // focus history of tab groups in every region, most recent first, bounded
}

pub struct Layout {
    arena: Arena,
    closed: Vec<(PanelInfo, NodeId, usize)>,  // recently closed: facts, old group (may be stale), tab index
    jumps: Vec<PanelInfo>,                    // jump list of focused room, thread and space panels, oldest first
    jump_at: usize,
    undo: Vec<Arena>,                         // earlier arrangements, most recent last
    redo: Vec<Arena>,
    next_panel: u64,
}

impl Layout {
    #[verifier::type_invariant]
    spec fn inv(self) -> bool { self@.wf() }
}
```

`Layout` is the whole workspace's value; `kyubi-ui`'s `Workspace` entity
owns it. The core allocates `PanelId`s from a counter, so uniqueness
holds by construction across every region, and a panel keeps its ID when
it moves between regions; the shell maps each `PanelId` to its GPUI
entity and view state. Counter exhaustion returns an error instead of
wrapping. The core sees each panel's context only as the `ContextKey`
that `kyubi-ui` interns, so no identifier enters the core, and "is this
context already open" is a comparison of keys (LT-19). Three more plain
facts per panel stand in for identifiers: `accounts` (an interned
`AcctRef`, so `close_account` and filter compatibility need no
`acct-id`), `per_room` (for shape-only saves) and `opened_by` (previews
and thread replacement). Edits are methods on `Layout` that call private
`Arena` functions taking `&mut self.arena`, which carry `requires` and
`ensures` on `wf()`; `Layout`'s type invariant is re-established when
they return.

**Spec model.** `Arena` implements `View` as a `LayoutModel`, and
`Layout` as a `WorkspaceModel` that adds the histories.

*Unchecked sketch:*

```rust
pub struct LayoutModel {
    pub nodes: Map<NodeId, NodeModel>,
    pub roots: Map<Region, NodeId>,          // the centre always; a dock only when non-empty
    pub dock_size: Map<Region, nat>,
    pub dock_visibility: Map<Region, Visibility>,
    pub info: Map<PanelId, PanelInfoModel>,
    pub links: Set<LinkModel>,
    pub focus: NodeId,
    pub zoomed: Option<NodeId>,
    pub mru: Seq<NodeId>,
}

pub enum NodeModel {
    Split { parent: Option<NodeId>, axis: Axis, children: Seq<NodeId>, weights: Seq<nat> },
    TabGroup { parent: Option<NodeId>, panels: Seq<PanelId>, active: nat, collapsed: bool },
}

impl LayoutModel {
    pub open spec fn panels(self) -> Set<PanelId>;          // union of every tab group's panels
    pub open spec fn group_of(self, p: PanelId) -> NodeId;   // the tab group holding p
    pub open spec fn region_of(self, n: NodeId) -> Region;   // the region whose root n reaches
    pub open spec fn depth(self, n: NodeId) -> nat;          // steps from n to its region's root
    pub open spec fn wf(self) -> bool;                       // WF-1 to WF-8, WF-10 to WF-16 below
    pub open spec fn rects(self, r: Region, area: Rect) -> IMap<NodeId, Rect>;  // exec: Layout::rects over Area (LT-9)
    pub open spec fn draw_state(self, g: NodeId, win: WindowUnits) -> Drawn;  // Hidden, Strip or Full (LT-27)
}

pub struct WorkspaceModel {
    pub now: LayoutModel,
    pub closed: Seq<(PanelInfoModel, NodeId, nat)>,
    pub jumps: Seq<PanelInfoModel>,
    pub jump_at: nat,
    pub undo: Seq<LayoutModel>,
    pub redo: Seq<LayoutModel>,
    pub next_panel: nat,
}

impl WorkspaceModel {
    pub open spec fn wf(self) -> bool;                       // now.wf(), WF-9 and WF-17
}
```

**Well-formedness** (`wf`, the type invariant). ui-and-keyboard.md's
thirteen numbered conditions are the same invariant, split differently.

- WF-1. Every root in `roots` is in `nodes` and has no parent. The
  centre has a root. No node is the root of two regions.
- WF-2. Every non-root node has a parent in `nodes`, and appears exactly
  once among that parent's children.
- WF-3. Every child listed by a split is in `nodes` and names that split
  as its parent.
- WF-4. The parent relation is acyclic: `depth` is defined for every
  node and is less than the number of nodes. Every node's chain of
  parents ends at a root, so `region_of` is defined for every node.
- WF-5. Every split has from two to `MAX_CHILDREN` children, one weight
  per child, every weight at least `MIN_WEIGHT`, and weights summing to
  `WEIGHT_TOTAL`. No path from a root passes more than `MAX_DEPTH`
  splits.
- WF-6. Every tab group has at least one panel, and `active` indexes one
  of them.
- WF-7. Every `PanelId` appears in at most one tab group, at most once;
  `panels()` is non-empty.
- WF-8. `focus` is a live tab group, `zoomed` is none or a live tab
  group, and `mru` holds only live tab groups, with no duplicates. Every
  `NodeId` in the model resolves to a live slot whose generation
  matches; free slots hold no node.
- WF-9. Every `PanelId` in `now`, `undo`, `redo`, `closed` and `jumps`
  is below `next_panel`, so the next allocated ID is fresh and is never
  one that an undo could bring back.
- WF-10. Panel records. `info` has exactly one entry for each panel in
  `panels()`, and none for any other ID. A start panel is only ever the
  single panel of a centre tab group (ui-and-keyboard.md's condition 9),
  so no dock ever holds one, and `move`, `move_group`, `split_out`,
  `transfer`, `replace_context` and `split` refuse one with
  `StartPanel`. No start panel is recorded in `closed` or `jumps`.
- WF-11. Links. A target link's `from` is a live navigation panel or
  timeline, and its `to` a live tab group; each panel has at most one
  target link. A filter link's `from` is a live navigation panel and its
  `to` another live panel. The filter links, read as edges from `from`
  to `to`, form no cycle.
- WF-12. Marks. A panel's `opened_by` of kind `Preview` names a live
  navigation panel, and one of kind `Thread` a live timeline. Each panel
  is named, for each kind, by at most one panel's `opened_by`.
- WF-13. Docks. Every dock's size lies between that dock's minimum and
  `DOCK_MAX`.
- WF-14. Collapse. Only tab groups carry the collapsed flag, and every
  split keeps at least one child that is not a collapsed group, so every
  region with a tree shows at least one group.
- WF-15. Focus is drawn. `focus` is not in a dock whose visibility is
  `Hidden`, and when `zoomed` is set, `focus == zoomed`.
- WF-16. No self-target. No target link's `to` is the tab group that
  holds its `from`.
- WF-17. Histories. `closed`, `jumps`, `undo` and `redo` are no longer
  than `CLOSED_MAX`, `JUMPS_MAX`, `UNDO_MAX` and `UNDO_MAX`, `jump_at`
  is at most the length of `jumps`, and every model in `undo` and `redo`
  satisfies `LayoutModel::wf`.

`MIN_WEIGHT`, `WEIGHT_TOTAL`, `MAX_CHILDREN`, `MAX_DEPTH`, the extent of
each region's root square, the dock minimums, `DOCK_MAX`, `CENTRE_MIN`,
`CLOSED_MAX`, `JUMPS_MAX` and `UNDO_MAX` are constants owned by
[ui-and-keyboard.md](ui-and-keyboard.md#weights-and-integer-geometry)
(proposed there: 500, 10,000, 20, 8, 2^40; 12 em for a side dock and 4
lines for the bottom one; 120 em and 40 lines; 30 em by 8 lines; 20, 100
and 50), as are the edit semantics
([Edit operations](ui-and-keyboard.md#edit-operations)) and the opening
rules ([Where an open lands](ui-and-keyboard.md#where-an-open-lands)).
Each region's tree is laid out in its own square, so LT-9 holds per
region. The centre is never an empty tree: when its last panel goes, a
start panel takes its place. A dock may be empty, with no tree at all.
The centre always has panels ([D29](architecture.md#decision-records),
Q24).

**Properties to prove.**

- LT-0. Every public constructor (`Layout::single()`: one start panel in
  the centre, empty docks, no links, empty histories) returns a
  well-formed layout. With the type invariant, this and LT-1 are proof
  obligations Verus raises automatically.
- LT-1. Every edit leaves the layout well formed
  ([D8](architecture.md#decision-records)): D8's `split`, `close`,
  `move`, `swap`, `resize` and `focus_move`, and the operations
  ui-and-keyboard.md proposes: `insert`, `activate`, `focus`,
  `toggle_zoom`, `equalize`, `rotate`, `close_others`, `merge`,
  `split_out`, `collapse`, `restore`, `open`, `transfer`, `focus_dock`,
  `toggle_dock_focus`, `set_dock_visibility`, `resize_dock`, `link`,
  `unlink`, `clear_links`, `clear_incoming`, `pin_preview`, `swap_next`,
  `flip_axis`, `close_group`, `close_other_tabs`, `move_group`,
  `replace_context`, `close_account`, `reopen_closed`, `jump`, `undo`
  and `redo`. The queries (`reading_order`, `default_target`,
  `dock_extents`, `draw_state`, `filters_for`, `find`) change nothing.
  The loaders (`from_nested`, `restore_session`, `normalize_weights`,
  `prune`, `shape_only`, `apply_layout`) are LT-12 and LT-37.
- LT-2. Every edit that returns an error leaves the layout unchanged.
- LT-3. `split(group, axis, side)` succeeds only if `group` is a live
  tab group, and then adds exactly one panel in `group`'s region: the
  new panel set is the old set plus one fresh `PanelId`, which is
  returned, and the new tab group holding it is focused. `insert`, and
  an `open` that creates a panel, add exactly one panel in the same way.
- LT-4. `close(p)` removes exactly `p`: the new panel set is the old set
  minus `p`, plus one fresh start panel when `p` was the centre's last
  panel. No other panel is lost
  ([D8](architecture.md#decision-records)). Closing a start panel that
  is the centre's only panel returns `LastPanel`. A split left with one
  child is replaced in its parent by that child. A dock whose last panel
  closes becomes empty. Focus moves as
  [Edit operations](ui-and-keyboard.md#edit-operations) defines: to the
  most recent live group of the same region in `mru`, else to the
  promoted node's first tab group; from an emptied dock, to the most
  recent live group in `mru`, else the centre's first tab group. An
  emptied dock is set to `Hidden` (LT-23). `p`'s facts go to the front
  of `closed`. Links are repaired as LT-18 states.
- LT-5. `move(p, dest)`, with `dest` one of `Into(group, index)`,
  `Beside(group, direction)` or `Region(region)`, puts `p` at `dest`, in
  the same region or another (LT-14). The source group, if emptied, is
  removed as in LT-4. A navigation panel moved by `Region(Centre)` from
  a dock lands `Beside` the most recent centre group on the edge nearest
  that dock, and becomes a tab only when that split fails. A moved
  panel's `opened_by` is cleared.
- LT-6. `swap(a, b)` on two tab groups of one region leaves the panel
  set unchanged and exchanges the two groups' positions in the tree; the
  weights stay with the positions. `swap_next(g)` is `swap(g, h)` for
  the group `h` after `g` in `reading_order`, or before it when `g` is
  last, and fails with `Alone` when `g` is its region's only group.
- LT-7. `resize(split, child, delta)` changes only that split's weights,
  keeps their sum at `WEIGHT_TOTAL` and every weight at least
  `MIN_WEIGHT`, and clamps rather than fails when `delta` would break a
  bound.
- LT-8. Directional focus target. `focus_move(dir)` is total and is the
  only place the focus target for a direction is computed; `kyubi-ui`
  carries out the answer. It either returns `None` and leaves the layout
  unchanged, or sets focus to a live tab group `q` other than the
  focused group `F` and returns `Some(q)`. Either `q` is in `F`'s
  region, and `q`'s rectangle in `rects` shares `F`'s edge in direction
  `dir` and overlaps `F` on the cross axis; or no group of `F`'s region
  qualifies, `enters_docks` (the resolved `keyboard.focus_enters_docks`)
  holds, and `q` is chosen in the adjacent region by
  `edge_step(m, F, dir)`, a spec function ui-and-keyboard.md owns (step
  3 of its rule): centre to the dock on that side, a dock's inner edge
  to the centre, never into a dock with no tree or a `Hidden` one, among
  the entered region's groups on the facing edge. It returns `None`
  exactly when neither yields a group: there is no wrap. Among
  candidates it picks by the rule in
  [ui-and-keyboard.md](ui-and-keyboard.md#directional-focus): first in
  `mru`, else largest overlap, else smallest cross-axis start, so the
  result is a function of the workspace, `mru` and `enters_docks` alone.
  A move whose candidates inside the centre exist never leaves the
  centre. Collapsed groups are candidates like any other. It pushes the
  old focus onto `mru`, clears any zoom, and changes nothing else.
  Geometry is the tree's own integer geometry, not pixels
  ([D8](architecture.md#decision-records)).
- LT-9. `rects(r, area)` for each region `r` with a tree and an area at
  least the minimum size: the rectangles of the region's tab groups lie
  within `area` and are pairwise disjoint, and along each split's axis
  the children's extents sum to the split's extent. All arithmetic is on
  integers, with remainders assigned to the last child. Collapsing a
  group does not change any rectangle; only the drawing differs.
- LT-10. Stale or unknown IDs (wrong generation, freed slot, absent
  panel) make every edit return an error, never act on another node.
- LT-11. Edits never change any panel's identity: a `PanelId` present
  before and after an edit refers to the same panel, with the same
  `ContextKey` and role (the shell's entity map stays valid).
- LT-12. The restoring constructor (`Layout::from_nested` in
  ui-and-keyboard.md), given the regions' nodes and roots, dock sizes
  and visibility, panel records, links, focus and `mru`, returns `Ok`
  exactly when its input satisfies WF-1 to WF-8 and WF-10 to WF-16. A
  restored layout starts with no zoom, no panel marked `Preview`, and
  empty histories (proposed); `Thread` marks are kept as given. An
  absent `mru` is taken as `[focus]` followed by each region's groups in
  `reading_order`, centre first. It sets `next_panel` to one more than
  the largest `PanelId` present, which establishes WF-9 and WF-17.
  Presets go through the same constructor.

**Workspace properties** (D17). LT-13 to LT-19 state the seven rules D17
gives, and are decided; LT-20 to LT-37 are proposed. Each rule a
statement relies on is a spec function whose definition
ui-and-keyboard.md owns:

- `default_target(m, from)`: the centre's most recently focused tab
  group; if `from` is itself in that group, the most recent other centre
  group; if the centre has no other group, a new group to the right of
  `from`'s group, without a link
  ([Navigation panels and links](ui-and-keyboard.md#navigation-panels-and-links)).
  It is always a centre group. ui-and-keyboard.md proposes that it skip
  groups that are a live thread place unless every centre group is one;
  that needs D17's wording amended first, so the spec stays D17's until
  then.
- `same_context(a, b)`: the two panels have equal `ContextKey`s.
- `repair(m, removed)`: the link repair rule in the same section. A
  target link follows a merged group's panels into the group they
  joined; for a group removed by `close` or by a move that empties it,
  it moves to the sibling that took the group's weight if that is a tab
  group, else to that sibling's tab group nearest the removed one. It is
  cleared when the group was the last in its region, when the link is a
  thread place and `close` removed its group, and when the group it
  would move to holds the link's own `from` (WF-16).
- `reading_order(r)`: region `r`'s tab groups by `y0`, then `x0`, on the
  region's geometry
  ([Directional focus](ui-and-keyboard.md#directional-focus)).
- `region_wide(op)`: the operations that act only on the region holding
  focus: `equalize`, `rotate`, `close_others`, `focus_move` and cycling
  in `reading_order` (`ctrl-w w`, `secondary-1..9`)
  ([Regions](ui-and-keyboard.md#regions)).

The properties:

- LT-13. One region, one tab group. In every reachable state, every
  panel lives in exactly one region and one tab group
  ([D17](architecture.md#decision-records)). It follows from WF-1, WF-4
  and WF-7 holding as the type invariant.
- LT-14. Moves between regions lose no panel
  ([D17](architecture.md#decision-records)). `move(p, dest)` with `dest`
  in any region leaves every panel's `PanelId`, `ContextKey` and role
  unchanged, and the panel set unchanged except for one fresh start
  panel when the move empties the centre (LT-4). Afterwards `p` is in
  `dest`'s group and region; `Region(d)` into an empty dock makes `p`
  that dock's single group and shows the dock. A dock emptied by the
  move becomes empty.
- LT-15. Centre-wide operations do not change docks
  ([D17](architecture.md#decision-records)). For every `op` with
  `region_wide(op)`, the nodes, panels, weights, collapsed flags, size
  and visibility of every region other than the focused one are the same
  after `op` as before, so with focus in the centre the docks are
  unchanged; links are repaired by LT-18 alone. Reading-order cycling
  never selects a group in another region, and `focus_move` selects one
  only by LT-8's edge step, when its own region has no candidate, so a
  move across the centre never stops in a dock. `toggle_zoom` changes
  only `zoomed` and focus, so the docks reappear unchanged on unzoom.
- LT-16. Opened content stays out of docks without an explicit link
  ([D17](architecture.md#decision-records)). An `open` that creates a
  panel puts it in a dock group only when that dock holds the group the
  opening panel's target link names (a `Beside` open may then make a new
  group in that dock). Otherwise it lands in `default_target`, a centre
  group, or replaces a preview or the start panel there, by the rules in
  [Where an open lands](ui-and-keyboard.md#where-an-open-lands). A
  thread opened from a timeline lands in the timeline's thread place, a
  target link, so a timeline in a dock with no thread place opens its
  threads in the centre.
- LT-17. Filter links have no cycles
  ([D17](architecture.md#decision-records)). WF-11 holds after every
  edit, and `link(Filter { from, to })` returns `Cycle` and changes
  nothing when the new edge would close a cycle.
- LT-18. No link dangles after any close
  ([D17](architecture.md#decision-records)). After every edit that
  removes a panel or a tab group (`close`, `close_others`,
  `close_group`, `close_other_tabs`, `close_account`, `merge`, a `move`
  or `move_group` that empties a group, an `open` that replaces a
  preview, a thread panel or the start panel, `replace_context`,
  `transfer`, `undo`, `redo`), no link names a removed panel or group. A
  target link whose group was removed points where `repair` says, and is
  otherwise cleared, so its source falls back to `default_target`. A
  link whose `from` was removed, and a filter link whose `to` was
  removed, is cleared. A panel transferred alone loses every link it was
  an end of; for a group transferred whole, LT-25 states which links go
  with it. `replace_context` moves the replaced panel's links to its
  successor (LT-31). No other link changes.
- LT-19. Opening an open context focuses it
  ([D17](architecture.md#decision-records)). When some live panel has
  `same_context` with the key being opened, anywhere in the workspace,
  `open` creates nothing: it focuses that panel (the one whose group is
  most recent in `mru`, if there are several), activates its tab, shows
  its region, and leaves the panel set and the links unchanged. An open
  of kind `Preview` reveals the panel without focusing it (LT-29). So no
  `open` makes a second panel of a context already open. `split`
  (`ctrl-w v`, `ctrl-w s`) is the one edit that does so on purpose.
  `insert`, `transfer` and `from_nested` take keys as given; that they
  are not used to duplicate a context is the shell's (not proved).
- LT-20. Previews. An `open` of kind `Preview` from navigation panel `N`
  marks the new panel as `N`'s preview and leaves focus on `N`. The next
  `open` from `N` that creates a panel puts it in the preview's group at
  the preview's tab index and closes the preview; no other panel is
  removed. `pin_preview(p)`, and `focus` entering `p`, end the preview
  and change nothing else. So that a preview's place is always one the
  opening rules allow, a `move` of a preview and any change to `N`'s
  target link also end `N`'s preview (proposed; without it, a preview
  left in a dock after its link is cleared would let the next open land
  there). A `Preview` open whose new panel lands outside `zoomed` clears
  the zoom, although focus stays on `N`. LT-29 covers a `Preview` open
  of a context that is already open.
- LT-21. Dock focus and reading order. `focus_dock(d)` focuses `d`'s
  first group in `mru`, else its first group in `reading_order`, shows
  `d` if hidden and clears any zoom; on a dock with no tree it returns
  `EmptyDock`. `toggle_dock_focus` goes from the centre to the dock
  whose group comes first in `mru`, else to the first dock with a tree
  in the order left, right, bottom, and returns `NoDock` when no dock
  has one; from a dock it goes to the centre's first group in `mru`,
  else the centre's first in `reading_order`. `focus(g)` on a group in a
  hidden dock shows the dock, and `focus(g)` with `g` not the zoomed
  group clears the zoom. `reading_order(r)` lists every tab group of `r`
  exactly once.
- LT-22. Collapse. `collapse(g)` and `restore(g)` change only `g`'s
  collapsed flag, and `collapse` of the focused group also moves focus
  to the most recent other expanded group of `g`'s region in `mru`, else
  its first in `reading_order`, pushing `g` onto `mru`. Weights, panels,
  links and rectangles stay as they were (glossary: the weight is kept),
  and `restore` after `collapse` gives back the previous model except
  for that focus move. `collapse` returns `LastExpanded` when it would
  break WF-14 or when `g` is its region's only group.
- LT-23. Dock size, visibility and extents. `resize_dock(d, delta)`
  changes only `d`'s size, clamped between `d`'s minimum and `DOCK_MAX`.
  `set_dock_visibility(d, v)` changes only `d`'s visibility, except that
  hiding the dock that holds focus moves focus to the centre's first
  group in `mru`. Every edit that removes a dock's last panel sets its
  visibility to `Hidden` and keeps its size; `set_dock_visibility` may
  still show an empty dock. No edit to the centre changes a dock's size.
  `dock_extents(window_em, window_lines)` changes no stored size or
  visibility. It draws a shown dock as an overlay only when the centre
  would otherwise get less than `CENTRE_MIN`, yielding the right dock
  first, then the bottom, then the left, and no more of them than
  needed. An auto-hide or yielded dock is drawn exactly when the model's
  `focus` is in it; the shell's GPUI focus, which overlays take, is not
  an input.
- LT-24. Links are checked when made. `link` and `unlink` change only
  the link set. `link(Target { from, to })` returns `NotNavigation`
  unless `from` is a live navigation panel or timeline, returns
  `SelfTarget` when `to` holds `from`, needs `to` to be a live tab
  group, replaces `from`'s previous target link, and ends `from`'s
  preview. `link(Filter { .. })` returns `Cycle` or `Incompatible` when
  WF-11 or the views' supported pairs forbid it; an account-list driver
  and a driven panel whose `accounts` is `One(_)` are always
  `Incompatible`. `clear_links(p)` removes `p`'s links and no other, and
  `clear_incoming(g)` removes exactly the target links whose `to` is
  `g`.
- LT-25. Transfer between windows. `transfer(item, to, dest)` with
  `item` a panel `p` removes exactly `p` from the source workspace (with
  LT-4's start-panel rule) and adds exactly one panel to the
  destination: a fresh `PanelId` from the destination's counter, with
  `p`'s `ContextKey`, role and account facts. With `item` a group, it
  does the same for each of the group's panels, in order, as one new
  group, and carries every link whose two ends both moved, renamed to
  the fresh IDs. It returns the map from old to new IDs and whether a
  thread place was lost. It empties `undo` and `redo` in both
  workspaces. Both workspaces stay well formed.
  *Withdrawn on 2026-12-12 ([D79](architecture.md#decision-records)):* a
  panel never moves between windows, and the core has no edit that
  carries one. `transfer`, its types and its lemmas are removed. Where
  another property lists `transfer` among the edits, read it without.
- LT-26. Merge and split-out. `merge(g, into)` moves all of `g`'s panels
  in order after `into`'s active tab, removes the emptied `g` as LT-4
  removes a group, moves links naming `g` to `into`, focuses `into`, and
  leaves the panel set unchanged. `split_out(p, axis, side)` leaves the
  panel set unchanged and returns `Alone` when `p` is its group's only
  panel.
- LT-27. The focused group is drawn in full. `draw_state(m, g, win)`,
  where `win` is the window's size in whole text units, is `Hidden` when
  `g` is in a `Hidden` dock, in an auto-hide or yielded dock that does
  not hold `focus`, or outside `zoomed` while it is set; `Strip` when
  `g` is collapsed and is not `focus`; and `Full` otherwise; whether a
  shown dock has yielded is `dock_extents(win)`'s answer. In every
  reachable state and for every `win`,
  `draw_state(m, m.focus, win) == Full`. This follows from WF-15 and the
  definition. It is what makes SA-2's read-receipt condition safe: a
  focused timeline at its tail is on screen.
- LT-28. No self-target. WF-16 holds after every edit. In particular a
  `move`, `move_group` or `merge` that puts a link's `from` into its
  `to` clears that link, and `repair` never produces a self-target.
- LT-29. Preview of an open context. An `open` of kind `Preview` whose
  key matches a live panel `q` changes only `q`'s group's active index,
  the visibility of `q`'s dock when it was `Hidden`, and `zoomed`, which
  it clears when `q` is outside it. `focus` is unchanged, no panel is
  created or closed, no `opened_by` changes, and the links are
  unchanged.
- LT-30. Thread replacement. An `open` of kind `Thread` from timeline
  `T` that creates a panel, while a panel `u` with
  `opened_by == Some((T, Thread))` is in the group `T`'s thread place
  names, puts the new panel at `u`'s tab index, makes it active, marks
  it `(T, Thread)` and closes `u`; no other panel is removed. Otherwise
  it inserts the new panel by LT-16 and marks it. With
  `threads.open_in = "tab"` no thread place is set (WF-16).
  `pin_preview(u)` clears the mark; `focus` entering `u` does not.
- LT-31. Send-as. `replace_context(p, k, info)`, when no live panel has
  key `k`, gives the panel set `old - p + n` for a fresh `n` with key
  `k` in `p`'s group at `p`'s tab index, rewrites every link end and
  `opened_by` that named `p` to name `n`, and returns `n`. When a live
  panel has key `k`, it focuses that panel by LT-19 and changes nothing
  else. LT-11 is untouched: `p`'s `ContextKey` never changes; `p` goes.
- LT-32. Account removal. After `close_account(a)` no live panel, no
  `closed` entry and no `jumps` entry has `accounts == One(a)`, and
  exactly the panels that had it are removed, by LT-4's rules (one fresh
  start panel if the centre empties). Panels whose `accounts` is `All`
  or `NoAccount` stay. `undo` and `redo` are emptied, so no undo brings
  back a panel of the removed account.
- LT-33. Group-level edits. `move_group(g, dest)` leaves the panel set
  unchanged, keeps `g`'s panels in order with the same active panel, and
  moves the links whose ends are `g` or its panels with them.
  `close_group(g)` removes exactly `g`'s panels, and
  `close_other_tabs(g)` exactly `g`'s panels other than its active one.
  `flip_axis(g)` changes only the axis of `g`'s parent split.
- LT-34. Reopen. `reopen_closed()` removes the front of `closed` and
  then behaves as `open` of its key: open-existing first, else into its
  recorded group at its recorded index when that `NodeId` is still live
  in the same region, else `default_target`. It returns `NothingClosed`
  on an empty list.
- LT-35. Jump list. Whenever `focus` moves to a panel with `per_room`
  whose key differs from `jumps[jump_at - 1]`, its facts are written at
  `jump_at` and the entries after it are dropped, keeping `JUMPS_MAX`.
  `jump(back)` and `jump(forward)` move `jump_at` by one within bounds
  and focus the entry's panel, or open it in `default_target` when it is
  closed; at either end they change nothing.
- LT-36. Layout undo. `undo()` with a non-empty `undo` stack makes `now`
  equal to its top entry up to a renaming of `NodeId`s in which every
  restored node's generation is greater than any generation its slot had
  in the old `now` or the entry. So no `NodeId` that was live or stale
  before the call resolves afterwards (LT-10 holds across it). The old
  `now` is pushed onto `redo`, and `next_panel` does not decrease, so no
  `PanelId` is ever reused (WF-9). `redo()` is symmetric. Every other
  edit that changes a tree, the panel set, a dock's visibility or the
  links pushes the old `now` onto `undo` and empties `redo`; consecutive
  `resize` steps of one split replace the top entry instead of pushing.
  Focus moves, `activate` and `toggle_zoom` push nothing.
- LT-37. Loaders. `normalize_weights(ws)` returns weights that sum to
  `WEIGHT_TOTAL`, are each within one unit of the exact share (largest
  remainder), and are returned unchanged when `ws` already sums to
  `WEIGHT_TOTAL`. `restore_session(nested, fallback)` always returns a
  well-formed workspace and a rejection list. Every region that passes
  its own check is loaded as written, and every region that fails is
  `fallback`'s. Links with an end in a replaced region are dropped, and
  focus and `mru` entries in it are dropped, focus falling back to the
  first remaining `mru` entry, else the centre's first group.
  `prune(nested, unavailable)` removes exactly the named panels, their
  links, and the groups and docks they leave empty, re-normalizing the
  weights of each split that loses a child. `shape_only(m)` removes
  exactly the panels with `per_room` and their links, gives each centre
  group left empty one start panel, and removes each emptied dock group.
  `apply_layout(m, nested)` returns `from_nested(nested)`'s workspace,
  except that when `m`'s focused panel has `per_room` and its key is not
  in the result, the panel is in the result's first centre group in
  `reading_order`, replacing a start panel there.

**Keyboard edits** (added 2026-11-29 for M1). The default keymap's
`TabGroup` table names five edits that the list above implies but does
not state. Each is a core edit rather than view code (D15), with these
properties:

- LT-38. Previous group. `previous_group(g)` returns the first group of
  `g`'s region in `mru` other than `g`, else the group before `g` in
  `reading_order`, else the one after it, and fails with `Alone` when
  `g` is its region's only group. `merge_previous(g)` (`ctrl-w m`) is
  `merge(g, previous_group(g))` and `focus_previous()` (`ctrl-w p`) is
  `focus(previous_group(focus))`.
- LT-39. Cycling. `focus_cycle(forward)` (`ctrl-w w`, `ctrl-w shift-w`)
  focuses the group after (or before) the focused one in its region's
  `reading_order`, wrapping at the ends, and returns `Ok` leaving the
  layout unchanged when the region has one group. It never selects a
  group in another region (LT-15).
- LT-40. Tabs. `activate_relative(g, forward)` (`ctrl-tab`, `g t`) makes
  the tab after (or before) the active one active, wrapping, as
  `activate` would: it also ends a preview when `g` is focused and
  clears a zoom on another group, and changes nothing else.
- LT-41. Directional resize. `resize_toward(g, dir, step)` (`ctrl-w <`,
  `>`, `-`, `+`) resizes the nearest ancestor split of `g` on `dir`'s
  axis by `step`, as LT-7 does. `dir` names the effect on `g`: `Right`
  and `Down` grow the child holding `g`, `Left` and `Up` shrink it (for
  a split's last child the border before it moves). In a side dock with
  no such split, a horizontal step resizes the dock by 2 em instead, and
  in the bottom dock a vertical step by one line, as LT-23 does, with
  the same sign whichever side the dock is on (`step` is not used
  there); otherwise it fails with `NoSplit`. These readings were fixed
  when LT-38 to LT-42 were proved (2026-11-30, ledger).
- LT-42. Dock toggles. `toggle_dock(d)` sets `d`'s visibility to `Shown`
  when it is `Hidden` and to `Hidden` otherwise, and
  `toggle_dock_auto_hide(d)` sets `AutoHide` when it is not `AutoHide`
  and `Shown` when it is; both behave as `set_dock_visibility` (LT-23).

**The thread tab** (added 2026-12-04 for
[D60](architecture.md#decision-records)). With `threads.open_in = "tab"`
and `threads.tab_replaces` on, a thread opens through an edit of its
own, `open_thread_tab(from, facts)`, because no target link can name its
source's own group and so `open(.., Thread)` never lands there:

- LT-43. Thread tab. `open_thread_tab(from, facts)` from a live timeline
  `from` focuses a context that is already open and makes nothing
  (LT-19). Otherwise it makes one panel, marks it `(from, Thread)` and
  focuses it. When `from` is in the centre the panel lands in `from`'s
  own group: while a panel `u` with `opened_by == Some((from, Thread))`
  is in that group, at `u`'s tab index, closing `u`; and otherwise as a
  new tab after the active one. When `from` is in a dock the panel lands
  where an `open` of kind `Thread` puts it (LT-30), so LT-16 holds for
  this edit too. The replaced panel is the only panel that leaves, every
  other panel keeps its facts and its group, no other panel carries
  `from`'s thread mark afterwards and a mark changes only by being
  cleared (WF-12 allows one thread panel a timeline, so an earlier one
  elsewhere loses its mark), and every link afterwards was a link
  before: none is made. It returns `Stale`, `StartPanel`,
  `NotNavigation` (when `from` is not a timeline) or `Exhausted` and
  changes nothing; from a docked timeline it may also return `TooSmall`,
  `DepthLimit` or `Full`, as `open` does.

**Profiles** (added 2026-12-07 for
[D37](architecture.md#decision-records); ledger entry "Workspace and
layout tree (profiles hold accounts)"). A window belongs to one profile
and shows only that profile's accounts, and D37 asks that the edits that
bring a panel into a window, `open` and `transfer`, never bring an
account's panel into a window of another profile. The layout sees an
account as an `AcctRef` and a profile as a `ProfileRef`, both interned
by the shell, and the registry's answer to "which profile is this
account in" as a list of rows. Specified by the verus-specifier in the
submodule `layout::profile`, and frozen. `admits`, `open_within` and one
lemma verified as committed, and the verus-prover proved the other nine
items the same day, so LT-44 to LT-46 are verified. Nothing else in the
crate uses these items, and nothing calls the checked edits yet
([TODO.md](../TODO.md)).

On 2026-12-12 the owner answered
[Q195](open-questions.md#for-the-user)
([D79](architecture.md#decision-records)): a workspace holds its
window's profile, no edit carries a panel to another window, and every
edit that adds a panel, the loaders among them, is checked against the
workspace's own profile. LT-48 to LT-51, below, are that change,
specified and frozen, and proved the same day (ledger entry "Workspace
and layout tree (the workspace holds its profile), verified"). LT-47 is
the number of another change of the same days. `transfer` and
`transfer_within` are removed, with LT-25. `open_within` reads the
workspace's profile and verifies as committed; the four other checked
edits and the four checked loaders are stubs that refuse everything.

*Sketch (as specified on 2026-12-07; the second sketch replaces its two
edits):*

```rust
pub struct ProfileRef { raw: u32 }       // interned by kyubi-ui from a profile's name
pub struct AccountHome { pub account: AcctRef, pub profile: ProfileRef }   // one registry row
pub enum ProfileError { OtherProfile, Edit(EditError) }

pub fn admits(homes: &[AccountHome], window: ProfileRef, accounts: PanelAccounts) -> (r: bool);
impl Layout {
    pub fn open_within(&mut self, from: PanelId, facts: PanelFacts, kind: OpenKind,
                       homes: &[AccountHome], window: ProfileRef)
        -> (r: Result<PanelId, ProfileError>);
    pub fn transfer_within(&mut self, item: TransferItem, to: &mut Layout, dest: Dest,
                           homes: &[AccountHome], window: ProfileRef)
        -> (r: Result<Transferred, ProfileError>);
}
```

`window` is the profile of the window the panel would be in: the
workspace's own for `open_within`, the destination's for
`transfer_within`. `transfer` itself (LT-25) is private to the crate
since this date, so `transfer_within` is the one public edit that moves
a panel between windows. Plain `open` stays public, because `kyubi-ui`
calls it; until those calls go through `open_within` it is an unchecked
door (TODO.md).

*Sketch of the change of 2026-12-12 (as specified):*

```rust
pub enum ProfileLoadError { OtherProfile, Load(LoadError) }

impl Layout {
    pub fn single(start: ContextKey, profile: ProfileRef) -> (r: Layout);
    pub fn profile(&self) -> (r: ProfileRef);

    // The checked edits: the workspace's own profile, the registry's rows.
    pub fn open_within(&mut self, from: PanelId, facts: PanelFacts, kind: OpenKind,
                       homes: &[AccountHome]) -> (r: Result<PanelId, ProfileError>);
    pub fn insert_within(&mut self, facts: PanelFacts, group: NodeId, index: usize,
                         homes: &[AccountHome]) -> (r: Result<PanelId, ProfileError>);
    pub fn split_within(&mut self, group: NodeId, axis: Axis, side: Side, facts: PanelFacts,
                        homes: &[AccountHome]) -> (r: Result<PanelId, ProfileError>);
    pub fn replace_context_within(&mut self, panel: PanelId, facts: PanelFacts,
                                  homes: &[AccountHome]) -> (r: Result<PanelId, ProfileError>);
    pub fn open_thread_tab_within(&mut self, from: PanelId, facts: PanelFacts,
                                  homes: &[AccountHome]) -> (r: Result<PanelId, ProfileError>);

    // The loaders take the profile of the workspace they make.
    pub fn from_nested(d: &LayoutDesc, start: ContextKey, profile: ProfileRef)
        -> (r: Result<Layout, LoadError>);
    pub fn prune(d: &LayoutDesc, unavailable: &Vec<PanelRef>, start: ContextKey,
                 profile: ProfileRef) -> (r: Result<Layout, LoadError>);
    pub fn restore_session(d: &LayoutDesc, fallback: &LayoutDesc, start: ContextKey,
                           profile: ProfileRef) -> (r: (Layout, SessionReport));

    // The checked loaders.
    pub fn from_nested_within(d: &LayoutDesc, start: ContextKey, profile: ProfileRef,
                              homes: &[AccountHome]) -> (r: Result<Layout, ProfileLoadError>);
    pub fn prune_within(d: &LayoutDesc, unavailable: &Vec<PanelRef>, start: ContextKey,
                        profile: ProfileRef, homes: &[AccountHome])
        -> (r: Result<Layout, ProfileLoadError>);
    pub fn apply_layout_within(&self, d: &LayoutDesc, homes: &[AccountHome])
        -> (r: Result<Layout, ProfileLoadError>);
    pub fn restore_session_within(d: &LayoutDesc, fallback: &LayoutDesc, start: ContextKey,
                                  profile: ProfileRef, homes: &[AccountHome])
        -> (r: Result<(Layout, SessionReport), ProfileLoadError>);
}
```

`homes` are the registry's rows, as before. The plain edits (`open`,
`insert`, `split`, `replace_context`, `open_thread_tab`) and the plain
loaders stay public beside the checked forms, because `kyubi-ui` calls
them: until its calls go through the checked forms they are unchecked
doors, and LT-51 holds only of a workspace that is edited through the
checked ones ([TODO.md](../TODO.md)).

- LT-44. The doors. An account is *at home* in a profile when the rows
  list it and every row that lists it names that profile, so an account
  listed under two profiles, or not at all, is at home nowhere, and no
  account is at home in two. `admits` holds for a panel bound to one
  account exactly when that account is at home in `window`, and for
  every panel that names no account or all of them. `open_within`
  answers `OtherProfile` and changes nothing exactly when the panel's
  facts are not admitted, before any other refusal; otherwise it is
  `open(from, facts, kind)`, with `open`'s result and refusals.
  `transfer_within` answers `OtherProfile` and changes neither workspace
  when the item can leave and one of its panels is not admitted in
  `window`; otherwise it is the `transfer` of LT-25, with its result and
  its refusals. So when it succeeds, every panel that arrived names no
  account, all of them, or an account at home in the destination's
  profile. *Superseded in part on 2026-12-12 by LT-48 and LT-49:*
  `open_within` takes no `window` and reads the workspace's own profile,
  and what is said of `transfer_within` is withdrawn with LT-25. Who is
  at home where, and `admits`, stand.
- LT-45. No new account. A workspace *names* an account when one of its
  panels is bound to it, or an entry of its closed-panel list or of its
  jump list, or a panel of an arrangement that undo or redo holds. After
  an `open` that succeeded, every account the workspace names it named
  before, or it is the account the opened panel is bound to. After a
  `transfer` that succeeded, the source names nothing it did not name
  before, and the destination only what it named before and the accounts
  the moved panels are bound to. So a workspace that named only accounts
  at home in its window's profile (*confined*) is still confined after
  an admitted `open`, and after a `transfer` both workspaces are: the
  destination when the moved panels are admitted there, the source
  whatever its profile.
  *Superseded in part on 2026-12-12 by LT-49 and LT-51:* what is said of
  `transfer` is withdrawn with LT-25, and the other four edits that add
  a panel are stated as `open` is.
- LT-46. A moved account. After `close_account(a)` (LT-32) the workspace
  does not name `a`, and names nothing it did not name before. So when
  the registry moves `a` to another profile, changing the rows for `a`
  alone, a window that was confined under the old rows is confined under
  the new ones once `close_account(a)` ran in it: its panels in the old
  profile's windows are closed, and nothing brings one back.
- LT-48. The workspace holds its profile (added 2026-12-12 for the
  owner's answer to Q195; proved the same day). A `Layout` holds the
  profile of its window: `single` and the loaders that make a workspace
  from a description take it, `apply_layout` and `shape_only` give the
  new workspace the old one's, and `profile()` reads it. No edit changes
  it. No edit moves a panel from one workspace to another (LT-25 is
  withdrawn), so a panel's account enters a workspace only through an
  edit or a loader that is handed its facts.
- LT-49. The checked edits (added 2026-12-12; it supersedes LT-44's
  `open_within` and `transfer_within`; proved the same day).
  `open_within`, `insert_within`, `split_within`,
  `replace_context_within` and `open_thread_tab_within` take the
  registry's rows and read the workspace's own profile. Each answers
  `OtherProfile` and changes nothing exactly when the facts it is handed
  are not admitted there, before any other refusal, and also when the
  edit would make no panel and only focus one that shows the context
  already. Otherwise it is the plain edit, with its result and its
  refusals. After one that succeeded, every account the workspace names
  it named before, or it is the account the new panel is bound to.
- LT-50. The checked loaders (added 2026-12-12; proved the same day).
  `from_nested_within`, `prune_within`, `apply_layout_within` and
  `restore_session_within` are the loaders followed by the check of what
  they made. The loader's own refusals come first. Then the answer is
  `OtherProfile`, and no workspace, exactly when the workspace the
  loader makes holds a panel that is not admitted in its profile;
  otherwise it is the loader's result. So `from_nested_within` loads
  exactly the well-formed descriptions whose every panel is admitted;
  `prune_within` does not ask about a panel it prunes;
  `apply_layout_within` asks about the description's panels and the
  focused panel it carries over; and `restore_session_within`, which
  alone of the four has no refusal of its own, asks about the panels of
  the workspace `restore_session` gives, from the session or from the
  fallback, and not about a region it did not use. Nothing is dropped or
  repaired for the profile.
- LT-51. Within its profile (added 2026-12-12; it supersedes LT-45's
  conclusion; proved the same day). A workspace is *within its profile*
  when it is confined (LT-45) to its own. A workspace of one start panel
  is. A workspace a checked loader gives is. And a workspace that is
  stays so through a checked edit that succeeded, and through
  `close_account` (LT-46). This holds of a workspace that is made and
  edited through the checked forms: the plain forms are public and ask
  nothing.

The lemmas of LT-45 and LT-46 are stated over what `open`, `transfer`
and `close_account` promise when they succeed, written as
`open_contract`, `transfer_contract` and `close_account_contract`.
`open_within` and `transfer_within` are proved to give the first two
from `open` and `transfer` themselves. Since 2026-12-12
`transfer_contract` and the two lemmas over it are gone, and
`insert_contract`, `split_contract`, `replace_context_contract` and
`thread_tab_contract` are written the same way.

Each of LT-48 to LT-51 is stated twice
([D77](architecture.md#decision-records)). Every checked edit holds, in
its `ensures`, the three cases by its answer, and beside them the rule
by what was asked: the answer is the profile's refusal exactly when the
facts are not admitted; and that the profile is unchanged. Every checked
loader holds the three cases by its answer over the workspace made, and
beside them the rule over the description's own tables (`desc_admitted`,
`pruned_admitted`), and that what it gives is within its profile. In
another form:

- `lemma_lt44_who_is_admitted_in_values`: four accounts and two
  profiles, one account listed twice and one not listed;
- `lemma_lt48_no_edit_changes_the_profile` and
  `lemma_lt48_an_adding_edit_keeps_the_profile`: every workspace the
  edits' contracts name has the old one's profile;
- `lemma_lt49_an_insert_names_no_new_account` and its three siblings for
  `split`, `replace_context` and `open_thread_tab`, beside LT-45's for
  `open`;
- `lemma_lt50_a_description_is_admitted_as_its_tables_are`,
  `lemma_lt50_a_pruned_workspace_is_admitted_as_what_stays` and
  `lemma_lt50_an_applied_layout_is_admitted_as_its_parts`: what a loader
  makes is admitted as the entries of the description's tables are, so
  the answer does not turn on which workspace the loader's contract
  allows;
- `lemma_lt51_an_admitted_panel_keeps_a_workspace_to_its_profile`, over
  any edit that names no account but the one of an admitted panel,
  `lemma_lt51_a_fresh_workspace_is_confined_as_its_panels_are`, and
  `lemma_lt51_within_its_profile_by_where_an_account_is_named`, by cases
  over the panels on screen and the four histories.

**When the shell asks** (LT-44 to LT-46). The rows are the registry's as
they are at the call, read in the same turn of the main thread as the
edit. A registry edit that moves an account runs `close_account` in
every window of its old profile before any other edit of those windows.
Walked by hand: with rows read before a move, an open is admitted into
the old profile's window and the pass that follows the move closes it;
with rows newer than a window, a panel of the moved account that is
still there does not move to another window of the old profile, since
its account is no longer at home there. A refusal changes nothing, and
the shell says so in the status line. For LT-48 to LT-51, none of which
the shell does yet: it makes each window's workspace with that window's
profile, where today every workspace is made with the same one; it calls
the checked form of every edit that adds a panel and of every loader,
with the rows read in the same turn; and when a checked loader refuses a
session or a layout it starts the window from a start panel or leaves
the workspace as it is, and says so. Walked by hand: rows read before an
account was removed admit a session's panel of it, and the pass that
follows the removal closes it (`close_account`); rows newer than a saved
session refuse the session whole, and the window starts empty.

Where the design did not speak, these readings were made on 2026-12-07
for LT-44 to LT-46, for the owner to confirm
([Q195](open-questions.md#for-the-user)):

- "An account's panel" is a panel whose context names one account. A
  panel that spans all accounts moves between profiles: in a window "all
  accounts" means all accounts of that window's profile.
- The window's profile and the rows are arguments of each call, not
  state of the `Layout`. A profile kept in the workspace would need
  every edit to say that it keeps it, and would still need the rows.
- The profile is asked before `open`'s own refusals, also when the
  context is open already and `open` would only focus its panel.
- An account the rows list twice, or not at all, is at home nowhere.
- `insert`, `split`, `replace_context`, `open_thread_tab` and the
  loaders take a panel's facts as given and are not behind the check.
  D37 names `open` and `transfer`.
- "Names" reaches into the closed-panel list, the jump list and the undo
  and redo stacks, because `reopen_closed`, `jump`, `undo` and `redo`
  make panels from them.

The owner's answer of 2026-12-12 changed the second and the fifth of
these (the workspace holds its profile; the other edits and the loaders
are checked), confirmed the third, and made the first's move between
profiles impossible. Readings made with LT-48 to LT-51 where the answer
was silent, for the owner to confirm
([Q267](open-questions.md#for-the-user)):

- **A loader refuses the whole description.** "Refusing a panel of an
  account not at home" is read, for a loader, as giving no workspace: no
  panel is dropped and no region replaced for the profile. So a session
  saved before an account was removed, or moved to another profile, is
  refused whole. Dropping the panels instead, as `prune` drops the
  unavailable ones, or counting their region as rejected in
  `restore_session`, is a rule the answer does not give.
- **A loader asks about what it makes, after its own refusals.** A panel
  that `prune` removes, a region of a session that was replaced and a
  fallback that was not used are not asked about, and a description that
  does not load is refused for that. The edits ask the profile first.
- **The rows stay an argument.** Only the profile moved into the
  workspace. The registry's rows are read at each call, as before.
- **The plain forms stay public for now.** The checked forms stand
  beside `open`, `insert`, `split`, `replace_context`, `open_thread_tab`
  and the plain loaders, which `kyubi-ui` calls today. Until those are
  private to the crate the core does not enforce that a panel's account
  enters only through a check.
- **The profile is asked first by every checked edit**, also by
  `replace_context_within` and `open_thread_tab_within` of a context
  that is open already, as the answer has it for `open`.
- **The edits that take no facts are neither checked nor proved to keep
  a workspace within its profile.** `undo`, `redo`, `reopen_closed` and
  `jump` bring back only what the workspace named, which "names" counts,
  and the others make no panel; no lemma says so of each. The second
  half of Q195's fourth point is read as not asked for.
- **`shape_only` is not checked.** It makes a workspace of this
  workspace's own panels, less those of rooms, threads and spaces.

**An open that leaves focus where it is** (added 2026-12-12; ledger
entry "Workspace and layout tree (an open that leaves focus)"). Focus
moves only on the user's action
([ui-and-keyboard.md](ui-and-keyboard.md#focus-rules)), and `open`
focuses the panel it opens. So when a verification request arrives, the
panel the design opens for it
([accounts-and-crypto.md](accounts-and-crypto.md#verification)) could
not be opened, and the request leaves a notice ([TODO.md](../TODO.md),
"An open that leaves focus where it is"). `open_background` is the open
for what arrives unasked. It is a separate edit and not a kind of
`open`: no panel opens it, so it follows no target link and makes no
mark, and `open`'s proved contract is as it was. Specified by the
verus-specifier in the new submodule `layout::background`, and frozen
([D77](architecture.md#decision-records)); the verus-prover wrote its
body and proved it and the three lemmas the same day, against the frozen
spec, so LT-47 is verified. The body adds a tab without activating it,
or takes a start panel's place, through steps of its own and not through
LT-3's `insert`, which activates the tab it adds. Nothing calls it yet.

**The owner confirmed LT-47's readings on 2026-12-12
([Q251](open-questions.md#for-the-user)).** The design says that the
panel opens in the background and that focus does not move; where the
panel lands, what it may replace and whether the edit can be undone were
the specifier's readings, listed below, and they stand. The one a user
would meet: a start panel that is focused refuses the open with
`NoPlace`, so a request that arrives while the user is on the start
panel still leaves its notice and opens no panel. A start panel that is
not focused is replaced, as in a new window, whose default layout
focuses the room list in the left dock. How the view draws attention to
a new tab that is out of sight is still open in Q251.

*Sketch (as verified):*

```rust
pub enum BackgroundError { OtherProfile, StartPanel, NoPlace, Exhausted }
impl Layout {
    pub fn open_background(&mut self, facts: PanelFacts, homes: &[AccountHome], window: ProfileRef)
        -> (r: Result<PanelId, BackgroundError>)
        ensures background_contract(old(self)@, final(self)@, facts, homes@, window, r),
                final(self)@.now.focus == old(self)@.now.focus,
                final(self)@.now.focused_panel() == old(self)@.now.focused_panel(),
                r is Err ==> final(self)@ == old(self)@;   // and the other clauses LT-47 names
}
```

`background_contract` says what the edit leaves for each case of
`background_plan`, the decision; the other clauses say the same without
it. `homes` and `window` are LT-44's: the registry's rows and the
profile of this workspace's window. Since LT-52, below, the edit takes
no `window`: the sketch above is the edit as it was proved on
2026-12-12, and LT-52's is the edit as it stands.

- LT-47. A background open. *Superseded in part on 2026-12-12 by LT-52:*
  the edit takes no `window`, and where this property says `window` the
  profile is the workspace's own. The rest stands.
  `open_background(facts, homes, window)` opens the context of `facts`
  and leaves focus where it is: afterwards the focused group, the
  focused panel and what the layout records of it, the zoom and the
  focus history are what they were, whatever it answers. It decides in
  this order.
  - Facts that are not admitted in `window` (LT-44) are refused with
    `OtherProfile`, before any other refusal and also when the context
    is open.
  - A start panel's facts are refused with `StartPanel`.
  - A context that a panel shows already is left exactly as it is, and
    that panel is answered, the one LT-19 names. Its tab is not
    activated, its dock is not shown, and nothing is pushed onto the
    undo stack.
  - Otherwise one panel is to be made in the *landing group*: the
    centre's most recently focused tab group, or, when the focus history
    holds no group of the centre, the centre's first (`default_group`,
    where a reopened panel lands, LT-34). It is the focused group
    whenever focus is in the centre. Where the landing group holds the
    start panel and is focused, the answer is `NoPlace`: a panel that
    joins the start panel's group replaces it (WF-10), and here that
    would replace the focused panel. Else, where the panel counter is
    spent, it is `Exhausted`.
  - Where the landing group holds the start panel and is not focused,
    the new panel takes the start panel's place: the group holds it
    alone, and a link that named the start panel is dropped (LT-18).
  - In every other case the new panel becomes the tab after the active
    one, and the group keeps its active tab, so it shows what it showed.

  The panel made takes the next panel ID and has the facts given and no
  mark. No panel but the start panel leaves, every panel that stays
  keeps what the layout records of it, only the landing group's node
  differs and only in its tabs, the roots and the docks' sizes and
  visibility are the same, and no link is made. The edit is recorded as
  every edit that changes the panel set is (LT-36): the arrangement it
  replaced is pushed onto the undo stack, the redo stack is emptied, and
  nothing is recorded as closed, since a start panel never is (WF-10). A
  refusal changes nothing (LT-2). `open_background` has no precondition
  and never panics.

  Stated a second time by the literal clauses of `open_background`'s
  `ensures`, which do not go through `background_plan`: focus, the
  focused panel, the zoom and the history are unchanged; a refusal and
  an open context change nothing; a panel that was made is new, stands
  in a tab group of the centre that was there and is not the focused
  panel; that group is the landing group, said once by `default_group`
  and once without it (the focused group when focus is in the centre, no
  group of the centre before it in the focus history, and in the history
  when the history holds a group of the centre); the panel is the tab
  after the one its group shows, the group's other tabs standing as they
  stood, or the group's single tab in the start panel's place; no link
  is made, none is dropped where no start panel left, and where one left
  only a link that is no longer sound; and each refusal is given exactly
  when its condition holds. And by three lemmas:
  `lemma_lt47_a_background_panel_lands_in_the_centre` (the landing group
  is a tab group of the centre, the focused one when focus is there, and
  otherwise no group of the centre was focused more recently);
  `lemma_lt47_a_repeated_background_open_makes_nothing` (the same open,
  asked again after it answered a panel, answers that panel and changes
  nothing, so a request that arrives twice makes one panel); and
  `lemma_lt47_a_background_open_keeps_a_window_to_its_profile` (LT-45
  for this edit: it names no account but the one its facts are bound to,
  and a confined workspace stays confined).

- LT-52. A background open asks the workspace's own profile (added
  2026-12-12 for the owner's answer to
  [Q195](open-questions.md#for-the-user),
  [D79](architecture.md#decision-records); it supersedes LT-47's
  `window`; specified and frozen by the verus-specifier, ledger entry
  "Workspace and layout tree (a background open reads the workspace's
  profile)"). `open_background(facts, homes)` takes no profile. It
  decides as LT-47 has it, and the profile it asks about is the one the
  workspace holds (LT-48): facts that are not admitted in the
  workspace's own profile (LT-44) are refused with `OtherProfile`,
  before any other refusal and also when the context is open, and facts
  that are admitted there are never refused for the profile. The
  workspace's profile is the same afterwards, whatever the answer. So a
  caller cannot ask about another profile than the window's, and the
  edit stands with the checked edits of LT-49.

  *Sketch:*

  ```rust
  impl Layout {
      pub fn open_background(&mut self, facts: PanelFacts, homes: &[AccountHome])
          -> (r: Result<PanelId, BackgroundError>)
          ensures background_contract(old(self)@, final(self)@, facts, homes@, r),
                  final(self)@.profile == old(self)@.profile,
                  is_background_other_profile(r)
                      <==> !spec_admits(homes@, old(self)@.profile, facts.accounts);
                  // and every clause LT-47 names, with old(self)@.profile for `window`
  }
  ```

  Stated a second time by the two literal clauses of the sketch, which
  do not go through `background_plan` (the form the checked edits of
  LT-49 hold), and by three lemmas.
  `lemma_lt52_a_background_open_asks_the_workspaces_own_profile`: the
  plan is the profile's refusal exactly when the facts are not admitted
  in the workspace's profile, and of two workspaces that differ in their
  profile alone each is asked about its own.
  `lemma_lt52_which_workspace_refuses_in_values`: with one account at
  home in each of two profiles, a panel bound to the first is refused
  and nothing changes in a workspace of the second's profile, is not
  refused for the profile in a workspace of its own, and a panel that
  spans all accounts or names none is never refused for the profile.
  `lemma_lt47_a_background_open_keeps_a_window_to_its_profile`, as
  restated: the profile stays, and a workspace within its profile
  (LT-51) is still within it after the edit.

  The change verifies as committed, as `open_within`'s did with LT-48:
  the body reads `self.profile` where it read `window`, one token, and
  the proofs of LT-47 carry over; the two new lemmas verify with empty
  bodies. That is the specifier's focused run of `layout::background`
  (16 verified, 0 errors), not the gate. Planned mutants are in the
  ledger entry; none has been run. No reading was needed: D79 names the
  rule and LT-48 the profile. On 2026-12-13 the verus-prover (plan task
  4P2) ran the focused run again, with the same count, and the gate on
  `kyubi-core`, which has no error in `layout::background`; nothing was
  changed, so LT-52 is proved. The planned mutants are not run by the
  prover ([D84](architecture.md#decision-records)).

**When the shell asks** (LT-52). As for LT-47, below, without the
window's profile: the shell hands the facts and the registry's rows as
they are at the call. An event for an account that has left the
workspace's profile is refused as before.

**When the shell asks** (LT-47). Once for an event the user did not make
that is to show a panel, today an arriving verification request, in the
turn of the main thread that handles the event, with the registry's rows
as they are at the call and the window's own profile, as for LT-44. On a
panel answered the shell reconciles its views and moves no focus; on a
refusal it does what it did before this edit existed and leaves the
notice. Walked by hand: an event that is delivered twice finds its
context open the second time and makes nothing (the lemma above); an
event for an account that has left the window's profile is refused, and
no panel of it appears there; an event that is stale when it is handled,
a request that was cancelled meanwhile, still opens its panel, so the
shell asks only for a request the verification component still holds
([component 25](#25-verification-actions)); and when the user later
opens the same context, `open` focuses the panel made here (LT-19).

Where the design did not speak, these readings were made on 2026-12-12
for LT-47, and the owner confirmed them the same day
([Q251](open-questions.md#for-the-user)). The design says only that the
panel "may be in the background when the request arrives", and
[TODO.md](../TODO.md) asked for "the focused panel and group unchanged
and the new panel in a group of the centre".

- The new tab is never activated, also in a group that is not focused:
  every group goes on showing what it showed, apart from a group that
  showed the start panel. A tab that took over a group the user is
  reading, with focus elsewhere, would change what they see without
  their action.
- The landing group is the centre's most recently focused one. TODO.md
  listed "where the account's panels are" as an input; it is not read. A
  rule that put the panel beside the account's other panels would have
  to choose among several groups and say what it does when there is
  none.
- A context that is open is not revealed. LT-29's reveal activates a tab
  and shows a dock, which is a change of what the user sees.
- An unfocused start panel is replaced, as rule 5 of "Where an open
  lands" and the layout's invariant on the start panel say of every
  panel that joins its group. A focused start panel is not: the open is
  refused with `NoPlace`, and the request leaves its notice as before. A
  new group beside the start panel, or another group of the centre,
  would be other answers.
- The edit is an undo step like every edit that makes a panel. So `undo`
  after a request arrived takes the request's panel away before it
  undoes the user's last edit, and an arriving request empties the redo
  stack.
- The edit is behind the profile check and has no unchecked form, where
  plain `open` still has one. The profile is asked first, as in LT-44.
- A collapsed landing group gets the tab and stays collapsed, and a zoom
  on another group stays, so the new tab may be out of sight. Whether a
  tab strip marks such a tab is the view's.

Readings fixed by proof (2026-11-29 and 2026-11-30, the five layout
entries of the [ledger](verification-ledger.md)). Where the properties
above leave a choice or contradict each other, the proved code reads
them so:

- LT-3 and LT-14 against WF-10: `insert`, `open`, `move_panel` and
  `merge` into a group holding the start panel replace it; the panel set
  is the old set plus the arriving panels minus the start panel. WF-10
  is stronger than written: a start panel names no account.
- LT-36: a run of `resize` steps on one split pushes one undo entry, on
  its first step, so one undo returns to before the run. `undo` fails
  with `Full` only when a slot's generation is exhausted.
- LT-18: "the heir's tab group nearest the removed one" is the heir's
  first or last group along the side that faced the removed group. When
  a removal leaves a split whose remaining children are all collapsed,
  the heir is expanded (WF-14).
- LT-23: the right dock yields first when both side docks and
  `CENTRE_MIN` do not fit the width, then the left; the bottom dock
  yields when it and `CENTRE_MIN` do not fit the height.
- `move_group` clears its panels' `opened_by` marks, refuses
  `Dest::Into` (that is `merge`), and stacks vertically into a side dock
  that has a tree. `swap` carries collapsed flags with positions. Every
  edit that sets focus ends the preview mark of the focused group's
  active panel.
- `open` (LT-16, LT-19, LT-20, LT-29, LT-30) checks, in order: stale
  opener, open-existing, thread, preview, target link, default target.
  Among panels of one context the one in the most recent group wins,
  else the least `PanelId`. A preview is replaced in place only in an
  allowed region; one landing in the focused group gets no mark; a
  thread with no place lands by LT-16 and is marked. `open` pushes undo
  only when it makes a panel; a replaced preview or thread panel goes to
  `closed`.
- Links (LT-17, LT-24): `link` takes a `FilterPair`, as the core cannot
  see view kinds; `Cycle` is checked before `Incompatible`; `unlink` of
  an absent link is `Stale`; `clear_links`, `clear_incoming` and
  `pin_preview` with nothing to change succeed and push nothing.
- LT-35: whether an edit records a jump is a function of the arrangement
  after it; `jump(back)` needs two entries before the position; `jump`
  and `reopen_closed` open into the centre's most recent group.
- LT-31 and LT-32: `replace_context` records the old panel in `closed`
  and drops the marks and links the new role cannot carry;
  `close_account` returns `Result<(), EditError>` and records nothing in
  `closed`.
- LT-25: a group cannot be transferred `Into` a group; the destination
  focuses the arrived group; the source records nothing in `closed`.
- Loaders (LT-12, LT-37) take a `LayoutDesc`: per region, one node table
  and one panel table with region-local indices, each node giving parent
  and depth and each panel its group, all checked. IDs are assigned in
  table order, centre first, so a loaded workspace shares no ID with the
  one it replaces. `LoadError` is `BadIndex` (also past `u32::MAX` nodes
  or `u64::MAX - 1` panels), `NotWellFormed` or `Exhausted`.
  `normalize_weights` returns `None` for weights summing to zero.
  `apply_layout` never carries a start panel, adds the carried panel as
  the group's last tab unless it replaces a start panel, focuses it and
  leaves the jump list empty. `shape_only` returns a workspace, never
  drops a start panel, turns a centre group's sole tab into a start
  panel in place, and removes an emptied dock group by `close`'s rules.
  `restore_session` keeps only the session's links and falls back to the
  first tab group of the centre's node table.
- LT-37 `restore_session`: "passes its own check" reads as passing
  together with the regions accepted before it, in the order centre,
  left, right, bottom. The independent reading is false: a thread mark
  between two passing regions is checked by neither, and the node limit
  is on the whole description. The merge clears every thread mark that
  leaves its region. The result carries a `SessionReport` naming the
  case taken (`AsWritten`, `Merged`, `Plain`, `Fallback`, `Start`), the
  rejected regions, and the dropped links, focus history and thread
  marks, so no repair is silent. With one region passing the result is a
  merge; the fallback alone only when none passes and it is sound; a
  start panel only when the fallback is unsound too.
- LT-37 `prune`: each split that loses a child is re-normalized by
  largest remainder at that loss, not once from its first weights; a
  split left with one child is promoted and nothing is re-normalized.
  Panels are pruned in the order first named.
- LT-4 for `close_group`, `close_other_tabs` and `close_others`: each
  panel enters `closed` with the tab index it has when its turn comes
  (0, or 1 for a tab after the active one in `close_other_tabs`).
  `close_others` closes the region's other groups in reading order, each
  group's panels in tab order.
- LT-5: `Dest::Region(r)` into a region with a tree lands after the
  active tab of the region's most recent group, else of the first tab
  group of its tree. Under the navigation rule the new group goes beside
  that group on its own edge (left of it from the left dock, right from
  the right, below from the bottom); "that split fails" means `split`'s
  rules refuse it.
- LT-9: `Layout::rects(r, area)` takes and returns `Area`, half-open
  `u64` corners, and returns `None` exactly when `r` has no tree or the
  area is inside out; groups come in the region's reading order. "At
  least the minimum size" is `20^d` wide and high, `d` the depth of the
  region's deepest tab group, which makes every rectangle non-empty;
  `20^8` covers any tree. Below it containment, disjointness and tiling
  still hold, but a rectangle may be empty. Each cut is the exact
  position rounded down, every child is within one unit of its exact
  share, and the last child ends at the split's end.
- LT-25: `Dest::Region` into an empty dock makes the item its single
  group. Into a region with a tree, a lone panel becomes the tab after
  the active one of the region's most recent group, and a group becomes
  a new group after that group, stacked in a side dock and side by side
  elsewhere. The destination loses only filter links to a start panel a
  tab arrival replaced. A tab arrival in a group other than the focused
  one ends the focused panel's preview mark, as `insert` does. Errors
  are checked in the order: item (`Stale`, `NotTabGroup`, `StartPanel`),
  destination counter (`Exhausted`), `Incompatible`, destination group,
  `OutOfRange`, `TooSmall` or `DepthLimit`, `Full` (only when a new
  group is needed), then the source's `Exhausted`, and any refusal
  leaves both workspaces unchanged. The model cannot say when the arena
  is full, so `Full` is stated as possible, not as exact. After a new
  group beside another, the trees are stated to `split`'s precision:
  every split but the named group's parent is fixed.
- LT-4: `close` returns `Exhausted` only for the centre's last panel
  that is not a start panel.
- LT-3 and LT-26 (2026-12-05): the public `split` and `split_out` say on
  which side the new group stands (`placed_beside`: beside the named
  group, or beside the panel's old group, along the axis and on the side
  asked for). `split` also says what it leaves alone (`split_frame`) and
  which of `TooSmall`, `DepthLimit` and `Full` a refused new group gets
  (`beside_err`), and `insert` says that only its group changes among
  the nodes (`insert_frame`). Until then only the arena's edits stated
  these, so a caller of the public edits could not rely on them.

**A workspace as its description** (added 2026-12-13; ledger entry
"Workspace and layout tree (a workspace as its description)"; specified
and frozen, then proved the same day). A session file and a named layout
hold the workspace as the plain data the loaders read
([Persistence](ui-and-keyboard.md#persistence)), and until now no core
function gave it: the shell would have had to decide what a save keeps
(D15). `Layout::describe` gives it, in `layout/describe.rs`. A
description names its nodes and panels by their place in its tables, so
no `NodeId` or `PanelId` of the workspace is in it, and "the same
arrangement" is stated as a relation, not as equality of IDs.

- LT-53. The saved arrangement. A save keeps the current arrangement:
  the trees with their weights, tab order, active tabs and collapsed
  groups, the docks' sizes and visibility, every panel's facts, the
  links, the thread marks, focus and the focus history. It leaves out
  every preview, which is a panel with a `Preview` mark that is not a
  start panel, and the zoom; the closed-panel list, the jump list and
  the undo and redo stacks are not part of an arrangement. A preview is
  left out as `close` closes a panel (LT-4), the previews taken lowest
  `PanelId` first: a group left empty is removed and its weight goes to
  its sibling, a dock left empty has no tree and is hidden, the centre's
  last panel is replaced by a start panel, the links are repaired
  (LT-18), and focus leaves a removed group as LT-4 says, the focus
  history following it. A thread mark is kept while its timeline is
  saved; no panel is saved with a `Preview` mark. A workspace with no
  preview mark is saved as it is, less its zoom. `saved(w, s)` is the
  rule, and it gives one arrangement
  (`lemma_lt53_the_saved_arrangement_is_one`).
- LT-54. The description. `describe()` returns `Exhausted` exactly when
  the panel counter is spent, and otherwise a description `d` with
  `describes(w, d)`: `d` is well formed (`desc_wf`), so `from_nested`
  loads it (LT-12); it gives the focus history, so the loader takes no
  default; it lists no link twice; and the arrangement it means
  (`described(d)`) is the saved arrangement up to a renumbering of its
  nodes and panels. `same_up_to_renumbering(a, b)` holds when some
  renumbering that gives different nodes different IDs, and different
  panels different IDs, takes `a` to exactly `b`: parents, children in
  order, weights, tabs in order, active tabs, collapsed flags, regions
  and depths, each panel's facts, group and mark, both ends of every
  link, the roots, the docks, focus and the focus history in its order,
  with nothing in `b` that does not come from `a`. So what `from_nested`
  makes of the description is the saved arrangement under new IDs, with
  no zoom, no preview mark, empty histories and the panel counter one
  past its panels (`lemma_lt54_a_description_loads_to_what_was_saved`).
  The description is determined up to the order of its node and panel
  tables, the order of its links, and the centre's `size` and
  `visibility`, which no loader reads.
- LT-55. The shape-only form. The shape-only form of a save
  ([Persistence](ui-and-keyboard.md#persistence), named layouts) is the
  description of the workspace `shape_only` makes (LT-37):
  `l.shape_only()?.describe()`. It holds no room, thread or space: every
  panel entry's facts are those of a panel of the workspace that shows
  none, or a start panel's
  (`lemma_lt55_a_shape_only_description_names_no_room`). The other order
  cannot be written, since `describe` returns no workspace.

Each of the three is stated twice
([D77](architecture.md#decision-records)). LT-53 is defined by `saved`,
a trace of `close`'s steps; it is stated again on `describe` in terms of
the description's own entries (the workspace without a preview mark is
described as it is, `unzoomed`; every panel entry's facts are those of a
panel that is not left out, or the start panel's when every panel of the
centre is, `kept_facts`), by `lemma_lt53_what_a_save_leaves_out`, which
says in terms of sets which panels leave, stay and join, what each keeps
and that a region without a preview keeps every node, and by
`lemma_lt53_the_saved_arrangement_is_one`. LT-54 is defined by
`renumber`; it is stated again by `lemma_lt54_renumbering_in_values`
(two descriptions of one workspace with their tables in different orders
are the same; exchanged weights, exchanged tabs, a missing link, a
reordered focus history and exchanged facts are not) and by
`lemma_lt54_a_renumbering_goes_back` (a renumbering keeps
well-formedness and is undone by the one that goes the other way). The
answer's cases are `r is Ok <==> next_panel < u64::MAX` beside
`describes`. LT-55 is the lemma over `shape_only`'s own contract.

**Three rules said again, and a reader for a fourth** (added 2026-12-14;
ledger entry "Workspace and layout tree (what a save keeps, said
again)"; verified 2026-12-14, the ledger's entry of that name marked
verified). The second independent mutation pass
([D84](architecture.md#decision-records)) found four rules of LT-53 and
LT-54 that one spec function alone stated, so that a wrong reading of
that function was false of no frozen statement, and one such reading
passed the whole gate. No property changes and none is superseded: the
rules are the ones above. Each now has a lemma in
`layout/describe_props.rs` whose conclusion is written in the panels'
own marks and roles, the docks' own panels or the description's own
entries, and names none of `left_out`, `leaves_out`, `saved_visibility`
and the clause of `describes` on the links. For three of the rules that
lemma is a second statement. For the fourth, the links', it is not: it
follows from `describes` by unfolding, and the rule is still stated
once.

- **A start panel is never left out** (LT-53, "which is not a start
  panel"). `lemma_lt53_previews_leave_and_start_panels_stay`: every
  panel whose role is `Start` is saved, with its facts and its group,
  and without its preview mark when it carried one; a panel that carries
  a preview mark and is not a start panel is not saved; a panel that
  carries no preview mark is saved. For the description,
  `lemma_lt53_every_kept_panel_is_described`: every panel that carries
  no preview mark, and every start panel, has an entry with its facts in
  the table of the region that holds it. This is the other direction of
  `kept_facts`, which says that every entry comes from a kept panel.
- **A dock the previews emptied is saved hidden** (LT-53, "a dock left
  empty has no tree and is hidden", and the reading on a dock's
  visibility below). `lemma_lt53_the_docks_a_save_keeps`, dock by dock:
  the dock is saved with a tree exactly when it holds a panel that
  carries no preview mark; a dock that holds panels, every one with a
  preview mark, is saved hidden; a dock that holds no panel keeps its
  visibility; a dock that keeps a panel keeps its visibility, except
  that a hidden one that holds the saved focus is saved shown. For the
  description, `lemma_lt53_an_emptied_dock_is_described_hidden`: such a
  dock is written without a root and hidden.
- **The previews leave lowest `PanelId` first** (LT-53).
  `lemma_lt53_the_start_panel_stands_where_the_highest_preview_stood`:
  when a save puts a start panel in the centre, it stands alone in the
  group that the centre's panel with the highest `PanelId` stood in, and
  that group is the centre's root. In a centre of two tab groups with
  one preview each, lowest first keeps the group of the higher preview,
  and any other order the group of another. This states one thing the
  order decides. What else it decides (a weight, or where focus lands,
  when the previews of one split leave) is still held by `leaves_out`
  and `lemma_lt53_the_saved_arrangement_is_one` alone: an order that
  differs from the rule only among panels that are not the centre's last
  is false of no other statement.
- **A description lists no link twice** (LT-54).
  `lemma_lt54_no_link_is_described_twice`: no two entries of the link
  list mean the same link of the arrangement (`link_of`), so each link
  of the saved arrangement is written once. It is stated of what the
  entries mean and not of the entries. Verus proves it from `describes`
  with an empty body, so it is a reader of the clause, which had none,
  and not a statement apart from it: a reading of `describes` without
  the clause is false of it, and the rule is still held against the body
  by `describes` alone.

**When the shell asks** (LT-53 to LT-55; the shell does not yet). For
the session, after an edit and at exit, on the workspace as it is in
that turn of the main thread; a description read before a later edit is
an older session and nothing else. For a named layout, when the user
saves one: `describe()` for the form with contexts, `shape_only()` and
then `describe()` for the shape-only form. The shell turns the tables
into the nested file form by walking each region from its root, writes
each panel's context for its `ContextKey`, and decides nothing else. On
`Exhausted` it writes nothing, keeps the file it has and says so. What
comes back is loaded by `from_nested` or `restore_session` and their
checked forms, as before.

All of what the item asked for can be said through the loaders: the
focus history's order is kept because the description always gives it. A
description cannot hold the zoom, a preview mark, the histories or the
workspace's IDs, and LT-53 says of each that it is not saved.

Readings made where the design is silent, for the owner to confirm
([Q307](open-questions.md#for-the-user)):

- **A preview is left out as `close` closes it.** "Previews are left out
  of every save" does not say what becomes of a group whose only panel
  was a preview. It is removed as `close` removes it, and its weight
  goes to its sibling, not re-normalized over the split as `prune` does
  for a preset (LT-37). The previews go lowest `PanelId` first, since
  the order shows in the weights.
- **The centre gets a start panel** when every panel of it was a
  preview, as after a `close` (D29): a first run that has only clicked
  once in the room list is saved with a start panel.
- **A start panel that carries a preview mark stays**, without the mark;
  `wf` allows such a panel, and a start panel is never closed for its
  mark. A thread mark whose timeline was a preview is dropped with it.
- **A dock's visibility is its own**, except that a dock the previews
  emptied is hidden, and a hidden dock that focus fell into is shown
  (WF-15). In a workspace reached by edits focus never falls for this,
  because focus entering a preview ends it (every edit that sets focus
  ends the preview mark of the focused group's active panel).
- **The focus history is always written.** A description may leave it
  out; a save never does.
- **A spent panel counter refuses the save**, also when no start panel
  would be needed. With the counter below its end, every index of the
  description fits and `close`'s rules never run out; at its end no edit
  can open a panel either.
- **The shape-only form blanks first.** A centre group that held only
  the preview of a room keeps its place with a start panel, as a centre
  group that held only a room does, where a save with contexts removes
  it.

*Unchecked sketch* of one edit's contract:

```rust
pub fn close(&mut self, p: PanelId) -> (r: Result<Option<PanelId>, CloseError>)   // Some(start panel) if one was made
    ensures
        r matches Ok(None) ==> (*final(self))@.panels() == (*old(self))@.panels().remove(p),
        r matches Ok(Some(s)) ==> (*final(self))@.panels() == (*old(self))@.panels().remove(p).insert(s),
        r is Ok ==> no_dangling_links((*final(self))@),
        r is Err ==> (*final(self))@ == (*old(self))@,
```

**Not proved.** That the GPUI reconciliation renders the workspace
faithfully; pixel rounding when integer units become pixels, and how
many pixels a dock's text units are (EX-1, EX-2); the conversion of the
window's size into whole text units for `dock_extents`; drag-and-drop
and mouse gestures; auto-hide drawing; the keymap that maps keys to
edits; that `kyubi-ui` interns `ContextKey`s so that equal keys mean the
same view and context, and the `accounts` and `per_room` facts
truthfully; that the interner keeps the spec behind every key that
`closed`, `jumps`, `undo` or `redo` names; that the shell runs
`close_account` in every window when an account is removed; that it
draws each group as `draw_state` says; that the shell does not duplicate
a context through `insert`, `transfer` or a saved layout; the
serialization format of saved layouts (only that loading checks
well-formedness, LT-12 and LT-37) and the renaming of a rejected session
file; and that the focus, opening and link-repair rules match what users
expect (property tests with hand-drawn workspaces from
ui-and-keyboard.md check them). A normal form, such as "no split has a
child split on the same axis", is not part of `wf`; adding it later is a
strengthening. For LT-44 to LT-46: that `kyubi-ui` opens through
`open_within`, which it does not yet (plain `open` is public and
unchecked); that `insert`, `split`, `replace_context`, `open_thread_tab`
and the loaders are handed only facts of the window's own profile; that
the other edits keep a workspace confined (none of them takes facts from
outside, and `reopen_closed`, `jump`, `undo` and `redo` make panels only
from what the workspace named, but that is not stated or proved); that
`kyubi-ui` interns one `AcctRef` for an account and one `ProfileRef` for
a profile across every window, passes the registry's rows as they are at
the call and the window's own profile, and runs `close_account` in every
window of an account's old profile when it moves; and that the shell
holds its `AccountHandle`s by profile, which is D37's other half. For
LT-47: that `kyubi-ui` asks, which it does not yet, and only for events
the user did not make, at the moments "When the shell asks" gives; that
the facts it passes are those of the panel the event is to show, and the
rows and the profile the ones LT-44 needs; that its views follow the
workspace without moving focus, since the layout's focus is the group
and which element of a panel holds the keyboard is GPUI's; and that a
tab made out of sight is shown to the user in some way. For LT-53 to
LT-55: that `kyubi-ui` saves through `describe`, which it does not yet;
that it writes the description's tables into the nested file form and
reads them back without changing what they say, and writes for each
`ContextKey` the context it interned; that it calls `shape_only` before
`describe` for a shape-only save and for no other; and that the file
reaches the disk.

**Effort.** 1,400 to 2,100 exec lines; 4,800 to 9,500 proof lines; 9 to
14 weeks (raised on 2026-11-29 from 1,000 to 1,500, 3,500 to 7,000 and 7
to 11 for LT-27 to LT-37). The inductive invariant (WF-2 to WF-4 under
`close` with promotion, and `move` between groups and regions), the link
repair of LT-18 and the generation renaming of LT-36 are the hard parts
and are expected to need human-written skeletons. The ledger entry for
this component records the measured figures beside these estimates.

### 2. Settings resolver

**Purpose.** The resolver combines a setting's values across scopes into
the one effective value for a context
([D9](architecture.md#decision-records),
[configuration.md](configuration.md#scopes)). The scopes, in increasing
precedence, are `default`, `application`, `profile`, `account`, `space`,
`room`, `session` and `policy`. Each setting has a max scope, a merge
kind (`replace`, `deep-merge`, `union`, `tighten-only`) and, if it is
security- or privacy-relevant, a safety order. Scope files may hold
condition blocks such as `"[dm]"`. `kyubi-settings` parses the files,
validates them against the schema and converts them into the resolver's
layer model; the resolver decides. The rules it implements are
[configuration.md](configuration.md)'s: the
[layer order](configuration.md#layer-order), the
[layer-trust rule](configuration.md#layer-trust) and the
[resolution fold](configuration.md#the-resolution-fold).

The security reason to verify it: room state and space membership are
controlled by other users (a space admin can attach any room to a space,
[research/config.md](research/config.md)). The resolver must guarantee
that such state cannot change settings that were meant to be set only at
broader scopes, such as network policy or the key pool, and that an
untrusted layer can only tighten a setting that has a safety order.

**Exec data structure.** *Unchecked sketch:*

```rust
pub enum Scope { Default, Application, Profile, Account, Space, Room, Session, Policy }
pub enum MergeKind { Replace, DeepMerge, Union, TightenOnly }
pub enum Source { File, Sync, Session, CommandLine, MachinePolicy, Derived }
pub enum Value { Bool(bool), Int(i64), Enum(u16), Str(String), List(Vec<Value>), Map(Vec<(String, Value)>) }

pub struct SettingMeta {
    max_scope: Scope,
    merge: MergeKind,
    order: Option<SafeOrder>,   // the safety order; Some = security-ordered
    session: bool,              // may be set at session scope
    restricted: bool,           // never from settings sync or session
    on_homeserver: bool,        // storage = homeserver(...): no file layers
    nonempty_scopes: ScopeSet,  // where a non-empty set counts; every scope by default
    default: Value,
}

pub enum Permit { Any, EmptyOnly, Never(Ignored) }   // configuration.md's `permits` answer

pub struct Layer {
    scope: Scope,
    depth: u8,                        // position in the profile chain or the space chain
    condition: Option<Vec<Condition>>,// None for plain values, Some for a condition block
    source: Source,
    entries: Vec<(String, Value)>,
}

pub struct LayerStack { layers: Vec<(Layer, Trust)> }   // sorted, trust derived by the core

pub fn resolve(stack: &LayerStack, key: &str, meta: &SettingMeta, facts: &Facts) -> (r: Resolved)
    ensures r@ == spec_resolve(stack@, key@, meta@, facts@);
pub fn inspect(stack: &LayerStack, key: &str, meta: &SettingMeta, facts: &Facts) -> (i: Inspection)
    ensures i.value@ == spec_resolve(stack@, key@, meta@, facts@).value;
```

`LayerStack::new(layers, chain)` sorts the layers itself, so the result
cannot depend on the order the shell supplied them in. It takes the
`SpaceChain` value that `space_chain` returned (SR-6), which records for
each hop whether a `settings_parent` pin brought it in. It checks those
pins against the `settings_parent` entries of the room and space layers
it was given, and it computes each layer's trust from the pins and from
the layer's conditions. The shell never labels a layer trusted (SR-13).
`String` keys keep `HashMap` usable without assumptions if a later index
needs one.

**Spec model.** `LayerStack` views as `Seq<(LayerModel, Trust)>` in
application order; `LayerModel` views its entries as
`Map<Seq<char>, ValueModel>`. `spec_resolve` is written as the fold in
[configuration.md](configuration.md#the-resolution-fold). Four spec
functions encode rules that configuration.md owns:

- `permitted(layer, meta, v)`: the layer may set this setting to `v`. It
  is the spec of the exec function `permits(meta, layer)`, which returns
  `Any`, `EmptyOnly` or `Never(reason)`; `permitted` holds when the
  answer is `Any`, or `EmptyOnly` and `v` is the empty set. The answer
  is `Never` for an `application` to `room` layer whose scope is
  narrower than `meta.max_scope`; a condition block when
  `meta.max_scope` is not `room`
  ([content rule](configuration.md#syntax-and-content)); a layer from
  settings sync when `meta.restricted` is true; a session layer from the
  UI unless `meta.session` is true and `meta.restricted` is false
  ([session](configuration.md#session)); a command-line layer when
  `meta.restricted` is true (SR-22). The `default` layer and policy
  layers are never `Never`. Otherwise the answer is `EmptyOnly` when the
  layer's scope is not in `meta.nonempty_scopes`, policy layers and the
  derived policy values included, and `Any` when it is
  ([setting metadata](configuration.md#setting-metadata)).
- `block_applies(layer, facts)`: a condition block's conditions all hold
  for the context.
- `trusted(layer, chain)`: false for a space layer whose binding is not
  pinned, and false for a condition block holding at least one of the
  untrusted conditions `[dm]`, `[encrypted]`, `[public]` and `[invite]`;
  true otherwise. A block whose conditions are all among
  `[low_priority]`, `[favourite]` and `[thread]` is trusted, and a
  combined block such as `"[favourite][public]"` is not
  ([the initial set](configuration.md#the-initial-set),
  [layer trust](configuration.md#layer-trust)).
- `locked(stack, key)`: some policy layer defines the key with a value
  `permitted` accepts.

**Properties to prove.** The IDs map onto the sixteen properties
[configuration.md](configuration.md#properties-verificationmd-proves)
lists. SR-1 to SR-7 are its 1 to 7, SR-8 is its 11, SR-9 its 9, SR-11
its 8, SR-12 its 10, SR-13 its 16, SR-15 to SR-17 its 12 to 14, and
SR-21 its 15. SR-14 and SR-18 to SR-20 cover the other decisions that
document places in `kyubi-core`.

- SR-0. `LayerStack::new` returns `Ok` exactly when no two layers share
  `(scope, depth, condition, source)`, no layer defines a key twice, and
  no policy layer holds a condition block. The result is sorted
  scope-major (SR-7), and each layer carries the trust SR-13 defines.
- SR-1. Precedence. For a `replace` setting that is not
  security-ordered: if a permitted layer that applies defines the key,
  the result is the value of the highest such layer; otherwise it is
  `meta.default`. The same holds for a security-ordered `replace`
  setting when every layer that defines it is trusted. For `deep-merge`:
  at every path inside nested maps, the value is that of the highest
  permitted layer defining the path, and a non-map value replaces a map.
  For `union`: the result is the union of the default's set and every
  permitted layer's set.
- SR-2. Scope non-interference (the key security property). For a
  setting with max scope `s`, two stacks that differ only in layers
  narrower than `s` resolve to the same value. When `s` is broader than
  `room`, the same holds for two stacks that differ only in condition
  blocks or condition facts, because no block may set such a setting. In
  particular, nothing in a room's state, its space chain or its
  condition blocks can change an `application` or `account` setting.
- SR-3. Tighten-only. For a `tighten-only` setting that no policy layer
  pins, call the first permitted layer that defines the key the anchor.
  If the anchor is trusted, the result is the meet of its value and the
  value of every later permitted layer, so it is ⊑ each of them; the
  anchor itself may be less safe than the default, which is how the user
  loosens a setting at the broadest scope they choose. If the anchor is
  untrusted, the result is also ⊑ the default. A value that would loosen
  is not applied and appears in the inspection's `clamped_by` with its
  layer, so the UI can show a diagnostic (glossary, *merge kind*).
- SR-4. Policy dominance. If `locked(stack, key)`, the result is the
  value of the highest-precedence policy layer that defines the key with
  a value `permitted` accepts, whatever the other layers hold and
  whatever the merge kind. A policy value `permitted` rejects (a
  non-empty value outside `nonempty_scopes`, SR-21) pins nothing. The
  three policy sources rank, from highest: the
  [derived policy values](configuration.md#derived-policy-values), then
  the machine policy file, then the user lock file (layer order step 8
  applies them in the reverse order, so the last applied wins). Policy
  pins for every merge kind, and policy layers hold plain values only
  ([policy](configuration.md#policy)). The derived values are computed
  in `kyubi-core` from environment and registry facts, never from room
  state or account data (SR-15).
- SR-5. Edit and reset correctness. For a `replace` setting, after a
  `Set(L, key, v)` edit on a trusted, permitted layer `L` with no higher
  permitted layer defining the key and no later untrusted layer that
  clamps it, the result is `v`. After `Remove(L, key)`, the result
  equals the result for the stack with that one entry deleted. Edits to
  one key never change the result for another key.
- SR-6. Primary-parent chain selection. Given a room and the raw space
  facts `kyubi-matrix` observed (the `m.space.child` and
  `m.space.parent` edges, the account's memberships, the `canonical`
  flags, each parent event's sender power level and the level the space
  requires for `m.space.child`, the `settings_parent` pins and the
  account's pins), `space_chain` decides candidacy and parent-event
  validity itself: a candidate is a joined space that lists the room as
  a child or is named by a valid parent event, and a parent event is
  valid exactly when a matching child event exists or its sender may
  send `m.space.child` in the parent
  ([facts from the spec](configuration.md#facts-from-the-spec)). It then
  returns the chain of spaces whose layers apply, using the
  [primary-parent rule](configuration.md#the-primary-parent-rule): the
  pinned parent, then valid canonical parents by lowest room ID, and
  otherwise no primary parent, so the chain ends there (answered
  2026-12-01, [Q31](open-questions.md#for-the-user)). It terminates; it
  is a function of the graph alone and does not depend on the order
  candidates are listed in; it contains no duplicates and never the room
  itself; its length is at most 8; each element is the primary parent of
  the element before it; each hop records whether a pin selected it; and
  a room with candidates but no pin and no valid canonical candidate has
  an empty chain, so no space layer applies to it.
- SR-7. Condition-block ordering. Layers apply scope-major: every layer
  of a scope precedes every layer of a higher-precedence scope. Within a
  scope, plain values apply first, then blocks by their number of
  conditions, fewest first, with ties broken by the alphabetically
  sorted list of condition names
  ([ordering](configuration.md#ordering)). The profile chain applies
  from its root to the window's profile, and the space chain outermost
  first.
- SR-8. Inspect agrees with resolve. `inspect(...).value` equals
  `resolve(...)`. Its `winner` names the layer whose value was returned
  (for `replace` and `tighten-only`), `clamped_by` names exactly the
  layers whose meet changed the result, and `overridden` names exactly
  the other permitted layers that define the key. The UI's "Overridden
  by" and "Limited by" text comes from this.
- SR-9. Storage-order independence. `resolve` gives the same result for
  every permutation of the layers passed to `LayerStack::new`.
- SR-10. Totality. `resolve` never panics, and deep-merge recursion
  terminates (decreasing on value size).
- SR-11. Untrusted layers never loosen. For a security-ordered setting
  of any merge kind, removing any set of untrusted layers from a stack
  gives a result at least as unsafe: `resolve(with) ⊑ resolve(without)`
  in the setting's safety order.
- SR-12. Profile locality. Changing the profile a context resolves with
  changes a setting's result only if the two profiles' layers differ for
  that key. A setting with max scope `application` gives the same result
  under every profile. An account's contexts resolve with the profile
  the account belongs to ([D37](architecture.md#decision-records)), so
  one account has one result for every setting whatever window shows it.
- SR-13. Trust is derived. A layer's trust is `trusted(layer, chain)`,
  computed by `LayerStack::new`; no input field lets the shell mark a
  layer trusted. A space layer is trusted exactly when every hop from
  the room to that space was selected by a pin, and `LayerStack::new`
  returns `Err` when a hop's pin does not match the `settings_parent`
  entry in the layers it holds.
- SR-14. Permission. A layer that is not `permitted` for a setting
  (narrower than its max scope, a condition block for a setting whose
  max scope is not `room`, a session value from the UI without the
  `session` flag, a `restricted` setting from settings sync, a session
  or the command line, a file value of an `on_homeserver` setting, a
  non-empty value outside the setting's `nonempty_scopes`) never affects
  the result, and `inspect` lists it in `ignored` with that reason. The
  diagnostics and the schemas call the same `permits` function:
  `EmptyOnly` is the diagnostic `nonempty-scope` and the schema's
  `maxItems: 0` ([Interface](configuration.md#interface)).
- SR-15. Derived values only tighten (configuration.md's 12).
  `derived_policy(env, detect_environment, account)` returns a policy
  layer whose every value is the safe end of its key's safety order, so
  for every key `resolve(with derived) ⊑ resolve(without)`. It returns
  `network.require_tor = true` exactly when the environment facts
  classify as Tails or Whonix and `detect_environment` is true, and
  `features.calls = false` exactly when `account` is `tor`,
  `tor-external` or `proxy` ([D48](architecture.md#decision-records);
  `proxy` was added and proved 2026-12-05), so that only a `direct`
  account is offered calls. Its result depends on those three inputs
  alone. Which marker findings classify as Tails or Whonix is NP-6.
- SR-16. Profile chain and pick (configuration.md's 13).
  `profile_chain(profiles, active)` terminates, ends at the active
  profile, repeats no profile, has at most 8 entries, and stops just
  before the first repeated, missing or ninth profile. The window's
  profile is the first present of: the command-line name (first window
  only), the name saved with the window, `window.default_profile`, then
  `default`
  ([How a window picks its profile](configuration.md#how-a-window-picks-its-profile)).
  An account's profile is the one the registry names for it (D37), not
  the window's; a window shows only its profile's accounts, so the two
  agree wherever an account is shown.
- SR-17. Sync merge (configuration.md's 14). Per key, the three-way
  merge takes the remote value only when the local value equals the base
  and the key is not `restricted`; it keeps the local value otherwise.
  It reports a conflict exactly when both sides differ from the base and
  from each other. It never takes a `restricted` key or a key whose
  `sync` excludes it, and the set of keys it may upload is exactly the
  account-scope keys whose `sync` is `default`, or `opt-in` and chosen
  by the user
  ([settings sync](configuration.md#optional-settings-sync-one-encrypted-blob)).
  The padded size is the smallest multiple of 4 KiB at least the
  serialized length. Upload delays are TM-6.
- SR-18. Conditions. `block_applies` evaluates each condition of
  [the initial set](configuration.md#the-initial-set) from the context's
  facts as that table defines it. `[public]` holds exactly when the join
  rule is not `invite`, `knock`, `restricted` or `knock_restricted`, an
  unknown join rule included. `[dm]`, `[encrypted]`, `[public]` and
  `[invite]` make their block untrusted, because another member can make
  them hold; `[low_priority]`, `[favourite]` and `[thread]` do not
  (SR-13).
- SR-19. Homeserver media constraint. The two `on_homeserver` settings
  resolve, per property, to the room event's value, else the global
  event's, else `on`, with unrecognised values read as `off` and the
  stable event type read before the unstable one. The autoload value
  kyubi uses is the meet of the locally resolved
  `privacy.media.autoload` and the constraint: `off` gives `never`,
  `private` gives `never` unless the room is private by SR-18's
  join-rule test, and `on` imposes nothing
  ([m.media_preview_config](configuration.md#mmedia_preview_config)).
- SR-20. Expected values after an edit. For a `SettingEdit` on a layer,
  the expected values the write procedure compares the re-read file with
  are exactly the old values with that one edit applied: `Set` changes
  one key's value, `Remove` deletes one key, and no other key changes
  ([Write procedure](configuration.md#write-procedure), step 5).
- SR-21. Non-empty scopes (configuration.md's 15). For a setting whose
  `nonempty_scopes` is `S`, the result is non-empty only if some trusted
  layer whose scope is in `S` defines a non-empty value for the key. No
  layer outside `S`, policy layers and the derived policy values
  included, can make the result non-empty, so a policy file can pin such
  a set to empty but cannot grant a member of it
  ([the resolution fold](configuration.md#the-resolution-fold), worked
  example 6). That the derive allows `nonempty_scopes` only on `subset`
  sets with an empty default and `session = false` is a registry rule
  and is not proved here.
- SR-22. Command-line layers ([D34](architecture.md#decision-records),
  2026-12-01). A value from `kyubi --set <key>=<value>` or
  `--log-filter` is one layer of scope `session` and source
  `CommandLine`. It is trusted, it lasts for the run, and it is
  permitted for every setting that is not `restricted`, whatever
  `meta.session` says. Being session scope, it outranks every file scope
  and never a policy layer, so SR-4 holds unchanged: a policy lock beats
  the command line.

Readings fixed by proof (2026-12-01, ledger entry "Settings resolver",
which proves SR-0 to SR-9 and SR-11 to SR-22 in `kyubi-core::settings`;
SR-10 holds by construction, since no public function has a `requires`
and Verus checks termination):

- Layer order within a scope is chain position, then source, then plain
  values before condition blocks. Sources apply as `BuiltIn`, `File`,
  `Sync`, `CommandLine`, `Session`, `MachinePolicy`, `Derived`, so a UI
  session toggle beats the command line, and a built-in profile and the
  user's file of the same name are two layers at one chain position.
  Space layers apply in decreasing depth.
- The plain default is the setting's metadata default, not a layer.
  `permits` tries its reasons in the order block content, the default
  and policy exemption (by scope), `on_homeserver` at every file scope,
  max scope, the `session` flag, `restricted`.
- A value of the wrong shape for a safety order counts as least safe. A
  security-ordered `deep-merge` or `union` setting, and a `tighten-only`
  one without an order, resolve as `replace`. Sets and maps are ordered
  lists; a merge keeps the base's order and appends.
- `inspect` reports one role per layer (winner, met, merged, overridden,
  ignored, inactive), and SR-3's clamping and SR-8's tightening are both
  reported as "met". It does not carry configuration.md's `default`,
  `homeserver` and `policy` fields; SR-19's functions stand apart.
- `settings_parent` is read from the plain file layer of the room or
  space only. `LayerStack::new` also refuses a space or room layer whose
  table is not the chain's (`ChainMismatch`) and a pin the chain does
  not follow (`PinMismatch`). An (account, space) context has its own
  space as chain entry 0, counted among the 8. Room IDs compare as UTF-8
  bytes.
- A profile declared twice is read from its first declaration, and an
  undeclared active profile has a chain of itself.
- Sync takes the remote value only when it differs from the local one
  and sync carries the key; the upload set is the account's file
  (account, space and room scopes).
- Keys are strings, as this section's sketch has them, not the interned
  `SettingId` of configuration.md's Interface.
- What the core cannot state and the shell must keep: an account
  resolves with its own profile (SR-12, SR-16), and a command-line value
  lasts for the run (SR-22).

*Unchecked sketch* of the non-interference lemma:

```rust
proof fn lemma_sr2_non_interference(a: StackModel, b: StackModel, key: Seq<char>, meta: MetaModel, f: Facts)
    requires
        agree_at_or_above(a, b, meta.max_scope),
    ensures
        spec_resolve(a, key, meta, f) == spec_resolve(b, key, meta, f),
```

**Not proved.** File discovery, parsing, schema validation and lossless
editing in `kyubi-settings`; the conversion from parsed values into
`Value`; that `kyubi-settings` builds the right layers for a context
(the right account file, the right room table) and computes the
condition facts correctly; that each setting's metadata (max scope,
merge kind, safety order, flags) is the right choice, which is a review
question for each `#[derive(Setting)]` and, for the tag rule, a registry
test; that the space graph `kyubi-matrix` observed matches the
homeserver's; that a pin in a file is what the user meant; file
watching; display in the settings editor; reading the Tails and Whonix
markers; the account-data I/O, AEAD encryption and key storage of
settings sync (EX-3); and that the format adapter's re-read is compared
with SR-20's answer.

**Effort.** 650 to 1,050 exec lines; 2,500 to 4,800 proof lines; 5 to 7
weeks. SR-2, SR-9, SR-11 and SR-12 are relational (two runs compared)
and are the most work; SR-1, SR-3 and SR-4 are direct from the fold.

### 3. Key-pool policy

**Purpose.** R4's "sharing session keys" is read as making Megolm room
keys that one local account holds usable by another
([Q1](open-questions.md#for-the-user), confirmed by the user on
2026-11-29). [D46](architecture.md#decision-records) (accepted
2026-12-02) decides how: when an account cannot decrypt an event, the
other signed-in accounts of its profile decrypt it locally, each in its
own client, and no key is ever copied. The policy decides which accounts
may be asked, whether a pooled result may be shown under the requesting
account's own trust requirement, whether an action on a row needs the
user's confirmation, how each account downloads its key backup, and
which waiting rows are asked again when an account receives keys. It
also makes the choices of the coordinator that runs the pool (KS-30 to
KS-36): which sight of a row takes it up, which rows are asked again
when an account starts, a key stream lags or the pool turns on, whether
a result a row already has stays, how a row stands between the account's
own decryption and the pool's, what a setting that has not been read
counts as, which rows a timeline's selection rests on, and which actor
counts as signed in and unlocked. And it keeps the coordinator's books
(KS-37 to KS-40): which candidate one ask names next and when the ask
ends, which rows are asked again when the pool turns on for a profile,
what a seat taken, a rejected token and a stop do to what the pool knows
of an account's actor, and which rows a stopped requester loses. The SDK
calls (`Client::get_room`, `Room::get_encryption_info`,
`Room::decrypt_event`, `room_keys_received_stream`) are `kyubi-matrix`'s
([accounts-and-crypto.md](accounts-and-crypto.md#the-local-key-pool)).

**Superseded properties.** KS-0 to KS-16 (KS-6 already retired)
specified [D12](architecture.md#decision-records)'s copy between crypto
stores: the `decide`, `admit`, `still_holds` and `post_check` functions
over a `KeySharePermit`. D46 superseded that route on 2026-12-02. None
of them was verified, their numbers are not reused, and their text is in
this file's history before the commit that recorded D46. The key-pool
properties are KS-17 to KS-40.

**Status (2026-12-02).** Written and verified in `kyubi-core::key_pool`:
KS-17 to KS-19 and KS-21 to KS-29 as stated below, and KS-20 in the
corrected form given there (ledger entry "Key-pool policy"); and KS-30
to KS-36, the coordinator's choices, sharpened as each says (ledger
entry "Key-pool policy (the coordinator's decisions)"). The coordinator
`kyubi_matrix::key_pool` calls the functions of KS-17 to KS-29, and
since the wiring of 2026-12-02 the coordinator, the account actor and
`kyubi-ui` call those of KS-30 to KS-36 in place of their own choices
(TODO.md, Done). Before that the shell kept a row the account had since
decrypted itself among the waiting rows, and counted an actor whose
access token the server rejected as signed in.

**Status (2026-12-03).** KS-37 to KS-40, the coordinator's bookkeeping,
are written and verified in the same module (ledger entry "Key-pool
policy (the coordinator's bookkeeping)"). Since the wiring of 2026-12-03
`kyubi-matrix/src/key_pool.rs` calls them in place of its own versions
(TODO.md, Done). Before that it walked the candidates of one ask, picked
the rows of a profile whose pool turned on, kept the rejected-token flag
and forgot a stopped requester's rows itself, and `Forward::report` in
the account actor dropped an undecryptable event of another algorithm
than Megolm before `pool_eligible` was asked.

**Status (2026-12-12).** The owner answered
[Q138](open-questions.md#for-the-user)
([D80](architecture.md#decision-records)): whether acting on a pooled
row asks first is a room-scope setting, `key_pool.confirm`. KS-41,
below, is that change, specified, frozen and proved the same day (ledger
entry "Key-pool policy (the confirmation as a setting)"). It adds
`asks_first` beside `needs_confirmation`, which its body calls. KS-24
and `needs_confirmation` stand as proved, and are the rule under `ask`;
nothing calls `asks_first` yet, and `needs_confirmation` goes once every
call has moved
([TODO.md](../TODO.md)).

**Status (2026-12-13).** KS-42, below, says which sight of an
undecryptable row fetches the row's key from the account's backup under
`encryption.backup_download = once-and-per-message`, and when a session
is fetched again after a fetch that found nothing. It is specified and
frozen, then proved the same day (ledger entries "Key-pool policy (the
backup re-fetch)", not verified and verified): `SessionFetch::row_seen`
asks `backup_fetch_allowed` and `pool_eligible` and reads the record,
and `SessionFetch::answered` records the outcome of a fetch in flight.
KS-25 and `backup_fetch_allowed` stand as proved; `row_seen` holds
KS-25's rule and more, and is what the shell is to ask at the per-row
fetch, which is not built ([TODO.md](../TODO.md)). The design says only
that the fetch is for the account's own undecryptable rows, never for a
pooled attempt, at the moment the row is shown; everything else of KS-42
is a reading, listed below for the owner
([Q308](open-questions.md#for-the-user)).

**Exec data structure.** *As built*: abridged from the verified module,
`crates/kyubi-core/src/key_pool.rs` (2026-12-02), which is the
authority. It replaces the unchecked sketch that stood here.

```rust
pub struct AcctId { raw: u128 }                 // the acct-id's UUID as a number; Copy
pub struct PoolMember {                         // plain data, public fields
    pub acct: AcctId,
    pub profile: String,                        // the registry's profile name (D37)
    pub order: u32,                             // the registry's order
    pub signed_in: bool, pub unlocked: bool,    // the actor is running a signed-in, unlocked client
}
pub enum FactsError { ListedTwice(AcctId) }

pub struct PoolFacts {                          // private fields; type invariant: no account listed twice
    requester: AcctId,
    members: Vec<PoolMember>,                   // every registered account
    enabled: bool,                              // key_pool.enabled, resolved for the requester's profile
}
impl PoolFacts {
    pub fn new(requester: AcctId, members: Vec<PoolMember>, enabled: bool) -> (r: Result<PoolFacts, FactsError>)
        ensures r is Ok <==> listed_once(members_model(members@)),
                r matches Ok(f) ==> f@ == PoolModel { requester, members: members_model(members@), enabled },
                r matches Err(FactsError::ListedTwice(a)) ==> /* `members` names `a` at two places */;
}
pub struct ProfileFacts { members: Vec<PoolMember>, enabled: bool }   // the same, without a requester
impl ProfileFacts {
    pub fn new(members: Vec<PoolMember>, enabled: bool) -> (r: Result<ProfileFacts, FactsError>);
}

pub struct KeyPoolPermit {                      // capability token: private fields, no Clone
    requester: AcctId, decrypter: AcctId, room: RoomId,
    _issued: Ghost<PoolModel>,                  // the facts it was issued under; type invariant: permit_ok
}
impl KeyPoolPermit {
    pub fn requester(&self) -> AcctId;
    pub fn decrypter(&self) -> AcctId;
    pub fn room(&self) -> &RoomId;
}

pub fn candidates(f: &PoolFacts) -> (r: Vec<AcctId>)
    ensures candidate_list(f@, r@), r@.to_iset() == candidate_set(f@), r@.no_duplicates(),
            forall|x: int, y: int| 0 <= x < y < r@.len() ==> listed_before(f@.members, r@[x], r@[y]),
            !f@.enabled ==> r@.len() == 0, !r@.contains(f@.requester);
pub fn permit(f: &PoolFacts, decrypter: AcctId, room: RoomId) -> (r: Option<KeyPoolPermit>)
    ensures r is Some <==> candidate_set(f@).contains(decrypter),
            r matches Some(p) ==> p@ == PermitModel { requester: f@.requester, decrypter, room: room.text() }
                && p.issued_under() == f@ && permit_ok(p@, f@);

pub enum ReceiveFrom { CrossSigned, CrossSignedOrLegacy, AnyDevice }      // encryption.receive_from
pub enum Reported {                    // VerificationState as the decrypting account reports it
    Verified, UnverifiedIdentity, UnsignedDevice, NoDeviceInfo,
    VerificationViolation, MismatchedSender,
}
pub fn show_pooled(requester: ReceiveFrom, decrypter: ReceiveFrom, level: Reported) -> (r: bool)
    ensures r == (at_least_as_strict(decrypter, requester) || meets_without_legacy(requester, level)),
            r ==> forall|legacy: bool| sdk_accepts(decrypter, level, legacy) ==> sdk_accepts(requester, level, legacy);

pub enum RowAction { Reply, Quote, React, Forward, ReadReceipt, Pin, Unpin, Report }
pub enum Provenance { Own, Pooled }
pub fn needs_confirmation(action: RowAction, row: Provenance) -> (r: bool)
    ensures r == (row is Pooled && !(action is ReadReceipt));
// Added 2026-12-12 (KS-41, specified and proved).
pub enum PoolConfirm { Ask, Allow }                                     // key_pool.confirm
pub enum ConfirmRead { Value(PoolConfirm), Failed, Unresolved }
pub fn asks_first(action: RowAction, row: Provenance, confirm: ConfirmRead) -> (r: bool)
    ensures r <==> row is Pooled && !(action is ReadReceipt)
                && confirm != ConfirmRead::Value(PoolConfirm::Allow);

pub enum BackupDownload { Once, OnceAndPerMessage }                    // encryption.backup_download
pub enum FetchCause { OwnRow, PooledAttempt }
pub struct DownloadPlan { pub one_shot: bool, pub own_row_fetch: bool }
pub fn download_plan(setting: BackupDownload) -> (plan: DownloadPlan)
    ensures plan.one_shot, plan.own_row_fetch == (setting is OnceAndPerMessage);
pub fn backup_fetch_allowed(plan: DownloadPlan, cause: FetchCause) -> (r: bool)
    ensures r == (cause is OwnRow && plan.own_row_fetch);
// Added 2026-12-13 (KS-42, specified and proved).
pub enum FetchOutcome { KeyReturned, NotInBackup, NoBackup, Failed }   // how download_room_key ended
pub enum SessionFetch { Unasked, InFlight, KeyReturned, NotInBackup, NoBackup, Failed }
pub struct FetchStep { pub record: SessionFetch, pub fetch: bool }
impl SessionFetch {
    pub fn unasked() -> (record: SessionFetch)
        ensures record is Unasked;
    pub fn row_seen(self, plan: DownloadPlan, cause: FetchCause, reason: UtdReason,
                    first_sight: bool) -> (step: FetchStep)
        ensures step.fetch <==> cause is OwnRow && plan.own_row_fetch
                    && (reason is MissingSession || reason is UnknownIndex) && first_sight
                    && !(self is InFlight) && !(self is KeyReturned),
                step.fetch ==> step.record is InFlight,
                !step.fetch ==> step.record == self;
    pub fn answered(self, outcome: FetchOutcome) -> (after: SessionFetch)
        ensures self is InFlight ==> after == spec_outcome_record(outcome),   // the outcome's variant
                !(self is InFlight) ==> after == self;
}

pub enum UtdReason { MissingSession, UnknownIndex, SenderNotTrusted, Other }   // from UnableToDecryptReason
pub fn pool_eligible(reason: UtdReason) -> (r: bool)
    ensures r == (reason is MissingSession || reason is UnknownIndex);

pub struct ReceivedKey { pub room: RoomId, pub session: String }
pub struct PendingRow { pub requester: AcctId, pub room: RoomId, pub session: String }   // eligible rows only
pub fn retry_targets(f: &ProfileFacts, received_by: AcctId,
                     keys: &[ReceivedKey], pending: &[PendingRow]) -> (r: Vec<usize>)
    ensures forall|i: usize| r@.contains(i) <==> (i < pending@.len()
                && retried(f@, received_by, keys_model(keys@), rows_model(pending@)[i as int])),
            forall|a: int, b: int| 0 <= a < b < r@.len() ==> r@[a] < r@[b];

// The coordinator's choices, KS-30 to KS-36.
pub struct SeenRows { events: Vec<String> }     // private; type invariant: each event ID once; view: Seq<Seq<char>>
impl SeenRows {
    pub fn empty() -> (seen: SeenRows) ensures seen@ == Seq::empty();
    pub fn sight(&mut self, event: &str) -> (first: bool)
        ensures first == !old(self)@.contains(event@),
                final(self)@ == (if first { old(self)@.push(event@) } else { old(self)@ });
    pub fn count(&self) -> usize;
}

pub fn retry_all(f: &ProfileFacts, candidate: AcctId, pending: &[PendingRow]) -> (r: Vec<usize>)
    ensures forall|i: usize| r@.contains(i) <==> (i < pending@.len()
                && is_candidate(f@.facts_for(rows_model(pending@)[i as int].requester), candidate)),
            forall|i: usize| r@.contains(i) <==> (i < pending@.len()
                && retried(f@, candidate, keys_of(rows_model(pending@)), rows_model(pending@)[i as int])),
            forall|a: int, b: int| 0 <= a < b < r@.len() ==> r@[a] < r@[b];
pub fn keeps_result(f: &PoolFacts, by: AcctId) -> (keep: bool)
    ensures keep == is_candidate(f@, by);

pub enum PoolResult { Nothing, Shown, Hidden }                          // what the pool holds for a row
pub enum RowStanding { Own, Pooled, Hidden, Waiting }
pub fn row_standing(own_undecryptable: bool, result: PoolResult) -> (s: RowStanding)
    ensures s is Own <==> !own_undecryptable,
            s is Pooled <==> own_undecryptable && result is Shown,
            s is Hidden <==> own_undecryptable && result is Hidden,
            s is Waiting <==> own_undecryptable && result is Nothing;
pub fn row_pending(own_undecryptable: bool, result: PoolResult) -> (pending: bool)
    ensures pending == (own_undecryptable && !(result is Shown));
pub fn row_provenance(own_undecryptable: bool, result: PoolResult) -> (p: Provenance)
    ensures p is Pooled <==> own_undecryptable && result is Shown;

pub enum EnabledRead { Value(bool), Failed, Unresolved }               // what reading key_pool.enabled gave
pub fn pool_enabled(read: EnabledRead) -> (on: bool)
    ensures on == (read == EnabledRead::Value(true));

pub enum RowKind { Message, Undecryptable, Other, Virtual, Module, Fallback, Undrawn }   // what a timeline row shows
pub fn selectable(kind: RowKind) -> (r: bool)
    ensures r == (kind is Message || kind is Undecryptable || kind is Module || kind is Fallback);

pub enum ActorState { Running, TokenRejected, Stopped }                // what the pool knows of an account's actor
pub struct Availability { pub signed_in: bool, pub unlocked: bool }
pub fn availability(state: ActorState) -> (a: Availability)
    ensures a.signed_in == (state is Running), a.unlocked == !(state is Stopped);
impl PoolMember {
    pub fn new(acct: AcctId, profile: String, order: u32, state: ActorState) -> (m: PoolMember)
        ensures m@ == spec_member(acct, profile@, order, state);       // the two flags are availability(state)'s
}

// The coordinator's bookkeeping, KS-37 to KS-40.
pub struct RowAsk { list: Vec<AcctId>, asked: usize }   // private; type invariant: asked <= len, no account twice
impl RowAsk {                                           // view: AskModel { list: Seq<AcctId>, asked: nat }
    pub fn begin(f: &PoolFacts, only: Option<AcctId>) -> (ask: RowAsk)
        ensures ask@.asked == 0, ask@.list.no_duplicates(),
                forall|c: AcctId| ask@.list.contains(c) <==> is_candidate(f@, c) && (only matches Some(o) ==> c == o),
                only is None ==> candidate_list(f@, ask@.list),
                only matches Some(o) ==> ask@.list == (if is_candidate(f@, o) { seq![o] } else { Seq::empty() }),
                forall|x: int, y: int| 0 <= x < y < ask@.list.len() ==> listed_before(f@.members, ask@.list[x], ask@.list[y]);
    pub fn next(self, own_undecryptable: bool, result: PoolResult) -> (step: AskStep)   // takes the ask by value
        ensures step is Ask <==> own_undecryptable && !(result is Shown) && self@.asked < self@.list.len(),
                step matches AskStep::Ask { candidate, rest } ==> candidate == self@.list[self@.asked as int]
                    && rest@.list == self@.list && rest@.asked == self@.asked + 1,
                step matches AskStep::Ended(end) ==> (end is NotWaiting <==> !own_undecryptable || result is Shown);
    pub fn named(&self) -> usize;                       // how many accounts were named
    pub fn listed(&self) -> usize;                      // how many the ask goes through
}
pub enum AskStep { Ask { candidate: AcctId, rest: RowAsk }, Ended(AskEnd) }
pub enum AskEnd { NotWaiting, Exhausted }

pub enum PoolSwitch { Unchanged, TurnedOn, TurnedOff }
pub fn pool_switch(before: EnabledRead, after: EnabledRead) -> (switch: PoolSwitch)
    ensures switch is TurnedOn <==> !spec_pool_enabled(before) && spec_pool_enabled(after),
            switch is TurnedOff <==> spec_pool_enabled(before) && !spec_pool_enabled(after);
pub fn turned_on_targets(f: &ProfileFacts, profile: &str, pending: &[PendingRow]) -> (r: Vec<usize>)
    ensures forall|i: usize| r@.contains(i) <==> (i < pending@.len()
                && in_profile(f@.members, rows_model(pending@)[i as int].requester, profile@)),
            forall|a: int, b: int| 0 <= a < b < r@.len() ==> r@[a] < r@[b];

pub struct ActorRecord { seated: bool, token_rejected: bool }           // private; Copy
pub enum ActorEvent { SeatTaken, TokenRejected, Stopped }
pub struct ActorStep { pub record: ActorRecord,                        // what the coordinator does, in this order:
                       pub forget_own_rows: bool, pub recheck_results: bool, pub ask_waiting: bool }
impl ActorRecord {
    pub fn no_actor() -> (record: ActorRecord) ensures record == spec_no_actor();
    pub fn state(self) -> (state: ActorState)
        ensures state is Stopped <==> !self.spec_seated(),
                state is TokenRejected <==> self.spec_seated() && self.spec_token_rejected(),
                state is Running <==> self.spec_seated() && !self.spec_token_rejected();
    pub fn step(self, event: ActorEvent) -> (step: ActorStep)
        ensures step == spec_actor_step(self, event),
                step.record.spec_token_rejected() <==> !(event is Stopped) && (self.spec_token_rejected() || event is TokenRejected),
                step.record.spec_seated() <==> !(event is Stopped) && (self.spec_seated() || event is SeatTaken),
                step.forget_own_rows <==> event is Stopped,
                step.recheck_results <==> event is TokenRejected || event is Stopped,
                step.ask_waiting <==> event is SeatTaken;
    pub fn seated(self) -> bool;
    pub fn token_rejected(self) -> bool;
}
pub fn rows_kept_at_stop(stopped: AcctId, requesters: &[AcctId]) -> (kept: Vec<usize>)
    ensures forall|i: usize| kept@.contains(i) <==> (i < requesters@.len() && requesters@[i as int] != stopped),
            forall|a: int, b: int| 0 <= a < b < kept@.len() ==> kept@[a] < kept@[b];
```

`RoomId` is component 4's. The other identifiers are the module's own
plain data. `AcctId` is the `acct-id`'s UUID as the 128-bit number its
hexadecimal digits write (`Uuid::as_u128` in the shell), so the order of
the numbers is the order of the `acct-id`s as text. A profile is its
name, and a session ID is its text; the core compares both byte for
byte. `ProfileFacts` is `PoolFacts` without a requester, and its model's
`facts_for` adds one. Both hold a list that names no account twice,
which `new` checks, so an account has one profile, one order and one
state. `kyubi-matrix` builds the facts from the registry, the actor
states and the resolved settings, asks `candidates`, takes a
`KeyPoolPermit` from `permit` for each account it asks, and hands the
permit by value to the decrypting actor's call, which reads the room and
its own account from the permit. It converts the `VerificationState` of
the result to `Reported` and asks `show_pooled` with both accounts'
resolved `encryption.receive_from`. The action path asks
`needs_confirmation` before the send-as check (component 9). The client
builder asks `download_plan`, and the actor asks `backup_fetch_allowed`
before any call to `Backups::download_room_key`. When an account
receives keys, the coordinator asks `retry_targets` with
`key_pool.enabled` as resolved for that account's profile. No key
material and no message content passes through the core.

For KS-30 to KS-36 the coordinator passes raw facts and carries out the
answer. Each account's asker keeps one `SeenRows` for its run and asks
`sight` for every row its timelines report. The pool keeps, for each
profile, what reading `key_pool.enabled` gave as an `EnabledRead`, and
`pool_enabled` of it is the `enabled` of every `PoolFacts` and
`ProfileFacts`. It keeps, for each account, what it knows of the actor
as an `ActorState`, and builds every `PoolMember` with
`PoolMember::new`. It keeps, for each row it took, whether the account's
own client still holds the row as undecryptable and its `PoolResult`,
and asks `row_pending` which rows wait, `row_standing` what a row shows
and `row_provenance` what `needs_confirmation` is asked with. When an
account's actor starts or its room-key stream lost batches it asks
`retry_all` for that account. When `key_pool.enabled` turns on for a
profile it asks every pending row of the profile's accounts again of all
its candidates, through `candidates`, so they are asked in KS-19's order
(the ledger's reading "`retry_all` is per account"; since 2026-12-03
which rows those are is `turned_on_targets`'s answer, KS-38, and the
order of one ask is `RowAsk`'s, KS-37). Whenever the facts change it
asks `keeps_result` for every row that has a result and drops the result
on `false`. `kyubi-ui` converts what a row shows to a `RowKind` and asks
`selectable` before the selection rests on it. A row that a feature
module's renderer draws is a `Module` row, a row the generic fallback
draws is what `fallback_kind` (RN-10) makes of the fallback's row, and a
row of either in a view that draws none of them is `Undrawn`. The
account actor asks `needs_confirmation` before a pin, an unpin and a
report, as before a reply and a reaction, and refuses one that needs the
confirmation and does not have it.

For KS-41, which the shell does not do yet: wherever it asks
`needs_confirmation` it asks `asks_first` instead, with one more fact,
what reading `key_pool.confirm` gave for the action's room in the acting
account's context. The read is made in the step that decides: by the
panel when it chooses between the dialog and the command, and again by
the account actor when the command arrives, from the settings as they
are then. The actor never takes the panel's read or the panel's answer.
A value that is neither `ask` nor `allow` is passed as `Failed`.

For KS-42, which the shell does not do yet: the account's own asker
keeps one `SessionFetch` for each room and session of a row it has
reported, in memory, starting from `SessionFetch::unasked()`. At each
report of an undecryptable row of the account's own timelines, in the
step that asks `SeenRows::sight`, it asks `row_seen` on the session's
record with the plan the client was built with, `OwnRow`, the reason of
that report and `sight`'s answer; it keeps the record of the answer and,
where the answer says `fetch`, starts one
`Backups::download_room_key(room, session)`. When that call ends it asks
`answered` with how it ended and keeps the result.
`backup_fetch_allowed` is then asked by nothing at the per-row fetch:
`row_seen` holds its rule.

For KS-37 to KS-40 the coordinator keeps two values of the core's and
feeds each what happened (wired 2026-12-03). For each registered account
it keeps an `ActorRecord`, from `ActorRecord::no_actor()`. It feeds
`step` a `SeatTaken` when the account's actor takes its seat, a
`TokenRejected` for every `SessionChange::UnknownToken`, seat or no
seat, and a `Stopped` when the actor stops. It keeps the record of the
answer and does what the answer says, in the order of its fields: it
forgets the account's own rows, keeping exactly the rows
`rows_kept_at_stop` names among all the rows it took; it asks
`keeps_result` for every row that has a result; and it asks the account
for the waiting rows `retry_all` names. The record's `state()` is the
`ActorState` it builds the account's `PoolMember` from. For every read
of `key_pool.enabled` it asks `pool_switch` with the profile's last read
(`Unresolved` when there was none) and the new one: on `TurnedOff` it
asks `keeps_result` for every row that has a result, on `TurnedOn` it
does the same and then asks every row `turned_on_targets` names again of
all its candidates, and on `Unchanged` it does nothing. For each ask of
a row it calls `RowAsk::begin` with facts built then and the account the
ask is narrowed to, if any. Before each account it calls `next` with
what the row holds at that moment. On `Ask` it builds the facts again,
takes the permit for the named account, sends the request, records what
comes back through `show_pooled`, and calls `next` on the rest. On
`Ended` it stops. The actor's forwarding task reports every
undecryptable row, whatever its algorithm, and the asker converts a row
that names no Megolm session to `UtdReason::Other` before it asks
`pool_eligible`.

**Spec model.** `is_candidate(f, c)` holds when `f.enabled` holds, `c`
is not `f.requester`, and the list has an entry of the requester and an
entry of `c` in the same profile, the second signed in and unlocked.
`candidate_set(f)` is the set of those accounts, an `ISet`, because
`Set::new` returns an `Option` in the pinned `vstd`. It is empty when
`f.enabled` is false or the requester is not listed.
`listed_once(members)` says that no account is named twice.
`listed_before(members, a, b)` compares entries by `order` and then by
`acct-id`, and `candidate_list(f, list)` says that `list` holds exactly
the candidates, in that order. `permit_ok(p, f)` says that `f` names no
account twice, that its requester is `p`'s, and that `p`'s decrypter is
a candidate under `f`. `no_more_available(f, g)` is the relation KS-20
is stated over. `at_least_as_strict(a, b)` compares positions in the
safety order `CrossSigned` ⊑ `CrossSignedOrLegacy` ⊑ `AnyDevice`.
`meets_without_legacy(req, l)` is true when `l` is `Verified` or
`UnverifiedIdentity`, or when `req` is `AnyDevice`.
`sdk_accepts(req, l, legacy)` transcribes
`check_sender_trust_requirement` of matrix-sdk-crypto 0.20.0
(`machine/mod.rs` L2326–2404) as a spec function: `Verified` always;
under `Untrusted` everything; under `CrossSignedOrLegacy`
`UnverifiedIdentity`, and `UnsignedDevice` or `None(..)` when `legacy`;
under `CrossSigned` `UnverifiedIdentity` only. It is a model of the SDK,
re-read on every matrix-sdk bump, not a proof about it. The spec
functions are `closed`, and the lemma of each property states what they
mean.

For the coordinator's choices: a row is the text of its event ID, and
the view of a `SeenRows` is the list of the rows seen, in the order of
their first sight. `spec_sight(seen, event)` is one sight: the list
afterwards and whether the row is taken up. `seen_after(sights)` is the
list after a run of sights from an empty one, and
`taken_up_at(sights, i)` says whether sight `i` of the run takes its row
up. `keys_of(rows)` is the room and session of every row, and
`every_key_received(keys, rows)` says that each row's room and session
are among `keys`. `spec_row_standing`, `spec_row_pending` and
`spec_row_provenance` read two facts: whether the account's own client
holds the row as undecryptable, and what the pool holds for it.
`spec_pool_enabled(read)` is `read == Value(true)`.
`spec_availability(state)` gives the two flags of an entry, and
`spec_member` the entry.

For the bookkeeping: the view of a `RowAsk` is an `AskModel`, the list
of accounts the ask goes through and how many of them were named.
`spec_ask_next(m, own_undecryptable, result)` is one step: the account
named and the ask that is left, or nothing when the ask ends, and
`spec_ask_end` says why it ends. `spec_ask_after(m, facts)` is the ask
after a run of steps, each given what the row held then, and is nothing
once a step has ended it; `spec_named_at(m, facts, i)` is the account
step `i` names, if it names one. `spec_pool_switch(before, after)`
compares `spec_pool_enabled` of two reads, and
`in_profile(members, acct, profile)` says that the list has an entry of
`acct` in that profile. An `ActorRecord` is its own model.
`spec_actor_step(record, event)` is one step,
`spec_record_after(events)` the record after a run of events from
`spec_no_actor()`, and `since_last_stop(events, i)` says that neither
event `i` nor any event after it is `Stopped`.
`kept_at_stop(stopped, requesters, kept)` says that `kept` holds exactly
the places of the rows of the other requesters, in order.

**Properties to prove.** All are proved (KS-17 to KS-36 on 2026-12-02,
KS-37 to KS-40 on 2026-12-03).

- KS-17. Candidates. `candidates(f)` holds exactly the accounts of
  `candidate_set(f)`: the other accounts of the requester's profile that
  are signed in and unlocked. The requester is never in it, and it is
  empty when `enabled` is false (D46's `key_pool.enabled`).
- KS-18. Profile boundary. No account of another profile is ever a
  candidate or named in a permit, whatever its state
  ([D37](architecture.md#decision-records)).
- KS-19. Order. `candidates(f)` lists each candidate once, ordered by
  the registry's `order` and then by `acct-id`. It is a function of the
  set of members, independent of the order they are listed in.
- KS-20. Anti-monotonicity. Turning `enabled` off, signing an account
  out, locking it, or moving an account other than the requester to a
  profile the requester is not in never adds a candidate. (Corrected on
  2026-12-02. The clause read "or moving it to another profile", which
  this section's own model refutes twice: an account moved into the
  requester's profile becomes a candidate, by KS-17, and a requester
  moved to another profile gets that profile's accounts.
  `lemma_ks20_a_move_into_the_requesters_profile_adds` proves both
  cases.)
- KS-21. Permit. `permit(f, d, room)` returns a permit exactly when `d`
  is in `candidate_set(f)`, and the permit names `f`'s requester, `d`
  and `room`.
- KS-22. Strict trust is never loosened. For every `Reported` level and
  every legacy flag, if `sdk_accepts(decrypter, level, legacy)` and
  `show_pooled(requester, decrypter, level)` hold, then
  `sdk_accepts(requester, level, legacy)` holds: a pooled result is
  shown only if the requesting account's own requirement accepts the
  state the decrypting account reports. That state is the decrypting
  account's view of the sender, which may differ from the requester's
  (see "Not proved"). With `requester` `CrossSigned`, a result is shown
  only when `decrypter` is `CrossSigned` or the level is `Verified` or
  `UnverifiedIdentity`. The rule also hides no more than it must: a
  result that the decrypting account's client can return is shown
  exactly when no legacy flag would make the requester's requirement
  refuse what the decrypter's accepts (added by the proof, 2026-12-02).
- KS-23. Trust is monotone. Tightening the requester's requirement, or
  loosening the decrypter's, never turns a hidden result into a shown
  one.
- KS-24. Confirmation. `needs_confirmation(a, row)` is true exactly when
  `row` is `Pooled` and `a` is a reply, quote, reaction, forward, pin,
  unpin or report (forward is proposed beyond D46's list; pin and report
  are [D56](architecture.md#decision-records), 2026-12-03, and unpin is
  a reading added with them, 2026-12-04). A read receipt never needs it,
  and no action on an `Own` row does.
  *Superseded in part on 2026-12-12 by KS-41:* this is the rule while
  the room's `key_pool.confirm` is not read as `allow`; under `allow`
  nothing asks. `needs_confirmation` stands until the shell's calls have
  moved to `asks_first`.
- KS-25. Backup download, under the proposed mapping of
  `once-and-per-message` (`OneShot` plus kyubi's own per-row fetch; the
  alternative, `AfterDecryptionFailure`, would let a pooled attempt
  fetch and is open for the owner's review). `download_plan` always asks
  for the one-time download. `backup_fetch_allowed` is false for every
  `PooledAttempt` whatever the setting, and true for an `OwnRow` exactly
  when the setting is `once-and-per-message`
  ([accounts-and-crypto.md](accounts-and-crypto.md#backups-and-their-download)).
- KS-26. Token integrity. Every `KeyPoolPermit` satisfies its type
  invariant: requester and decrypter differ and belong to one profile,
  and the decrypter was a candidate when the permit was issued. Only
  `permit` constructs one. The permit keeps the facts it was issued
  under as ghost state, and the invariant is stated over them.
  (Unforgeability itself is Rust privacy plus the absence of `Clone`,
  not a Verus proof.)
- KS-27. Retry. `retry_targets` returns exactly the waiting rows whose
  room and session are among the received keys and whose requester has
  `received_by` as a candidate, each once and in the order they wait in.
  It never returns a row of `received_by` itself or of an account in
  another profile.
- KS-28. Totality. No function panics or overflows.
- KS-29. Eligibility. `pool_eligible(reason)` is true exactly for a
  missing session or an unknown message index. A row the requester
  refused for sender trust, or any other failure, is never pooled, so no
  candidate's laxer view overrides the requester's refusal.

The coordinator's choices (added 2026-12-02; until then
`kyubi-matrix/src/key_pool.rs` and `kyubi-ui` made them in shell code).
Where a statement is sharper than the one the work started from, it says
so.

- KS-30. Ask once. `SeenRows::sight(event)` answers `true` exactly when
  the row was not seen before in the run, and the row is seen
  afterwards. Over a run of sights from `SeenRows::empty()`, a sight
  takes its row up exactly when no earlier sight showed that row: every
  row shown is taken up at its first sight and at no later one.
  (Sharpened. The statement was "a row is asked when first seen, and
  again only when `retry_targets` names it". A first sight is not always
  an ask: the asker then reads why the row failed and asks only for a
  row the pool takes (KS-29), and the row counts as seen whichever way
  that goes. And a row is asked again by three routes, not one:
  `retry_targets` (KS-27), `retry_all` (KS-31) and a dropped result
  (KS-32). Since 2026-12-03 a fourth route is the core's too: the pool
  turning on for the row's profile, KS-38.)
- KS-31. Ask everything again. `retry_all(f, c, pending)` returns
  exactly the waiting rows whose requester has `c` as a candidate, each
  once and in the order they wait in. They are the rows `retry_targets`
  returns for `c` and any keys among which every waiting row's room and
  session are: the two answers are one list. It never returns a row of
  `c` itself or of an account in another profile, and none while the
  pool is off. (Sharpened: proved for every such list of keys, whatever
  else it holds and however often, since the coordinator's own list
  repeats a session that two rows share.)
- KS-32. Drop a result. `keeps_result(f, by)` is true exactly when `by`
  is in `candidate_set(f)`, which is exactly when `permit(f, by, room)`
  returns a permit, whatever the room. So no result stays while the pool
  is off, and none of an account that is not listed, not signed in, not
  unlocked or in another profile than the requester. It holds for a
  result the requester hides as for one it shows.
- KS-33. A row waits exactly while nothing shows it. From two facts,
  whether the account's own client holds the row as undecryptable and
  what the pool holds for it (nothing, a shown result, a hidden one):
  `row_standing` is `Own` exactly when the account's client does not
  hold the row as undecryptable, whatever the pool holds, so the
  account's own decryption wins; otherwise it is `Pooled`, `Hidden` or
  `Waiting`. `row_pending` is true exactly for `Waiting` and `Hidden`,
  so a hidden row keeps waiting, and a row the account or the pool shows
  does not. `row_provenance` is `Pooled` exactly for `Pooled`, so
  `needs_confirmation` (KS-24) asks only for a row the pool shows.
  (Sharpened. The statement was "a row is pending exactly when it is not
  shown, from its own decryption or a pooled one", over a standing the
  shell would have chosen. Choosing the account's own decryption over
  the pool's result is the decision, so the core takes the two facts.
  `row_standing` and `row_provenance` are added: the shell made the same
  choice again where it converts a row and where it asks for the
  confirmation.)
- KS-34. Unset means off. `pool_enabled(read)` is true exactly when
  `read` is `Value(true)`: the setting was read and resolved to `true`.
  A read that failed and a profile nothing has been read for are off,
  and then no account is a candidate (KS-17). D46's default of `true` is
  the resolver's: a setting no layer writes is read as `Value(true)`.
  What is off is a setting that has not been read, whose value may be
  `false`.
- KS-35. Selectable rows. `selectable(kind)` is true exactly for a
  message, for a row that shows as undecryptable, and for a row that a
  feature module's renderer or the generic fallback draws
  ([D55](architecture.md#decision-records), 2026-12-03). Any other
  event, a day divider, the read marker or the start of the timeline,
  and a row that nothing draws, is never selected.
- KS-36. Signed in. `availability(state)` is signed in exactly for
  `Running` and unlocked exactly for a state other than `Stopped`, and
  `PoolMember::new` builds an entry with those two flags. So, in facts
  that name no account twice, the account of an actor whose access token
  the server rejected, or of no actor, is never a candidate, and the
  account of a running actor is one exactly when KS-17's other
  conditions hold.

The coordinator's bookkeeping (added and wired 2026-12-03; before that
`kyubi-matrix/src/key_pool.rs` did it in shell code). None of it chooses
between the core's earlier answers; each is a step or a choice of rows
that the shell made beside them. Where a statement is sharper than the
one the work started from, or adds to it, it says so.

- KS-37. Asking one row. `RowAsk::begin(f, only)` fixes the accounts one
  ask goes through: the candidate list of `f` (KS-17, KS-19) when `only`
  is `None`, and for `Some(o)` the account `o` alone if it is a
  candidate under `f`, and no account if it is not.
  `next(own_undecryptable, result)`, given what the row holds now, names
  the next account of that list exactly while the row waits
  (`row_pending`, KS-33) and an account is left. Otherwise the ask ends:
  as `NotWaiting` when the row no longer waits, whether or not an
  account is left, and as `Exhausted` when it waits and none is. `next`
  takes the ask by value and gives it back only together with a name, so
  an ask that has ended names no account again. Over any run of steps,
  step `i` names entry `i` of the list exactly when the row waited at
  every step up to it and the list is that long, and nothing otherwise:
  the accounts named are a prefix of the list in its order, each once,
  and none is named after the ask ended. So a result the requester's
  trust requirement hides never ends an ask that has an account left,
  and the first result that is shown ends it. (Sharpened. The statement
  was "the asking ends exactly when a result is shown or the list is
  exhausted". It also ends when the account's own client has decrypted
  the row meanwhile: the shell's `prepare` refused each remaining
  candidate then, because the row no longer waited. The three ends are
  one test, KS-33's, made before each account is named. `NotWaiting` is
  added to tell that end from `Exhausted`, and whether the row waits is
  read first, so a shown result from the last candidate is `NotWaiting`
  and never `Exhausted`: the shell skips its "unanswered" log line when
  an ask ends with a shown result.)
- KS-38. Asking again when the pool turns on.
  `pool_switch(before, after)` is `TurnedOn` exactly when
  `pool_enabled(before)` is false and `pool_enabled(after)` is true
  (KS-34), `TurnedOff` in the reverse case, and `Unchanged` otherwise.
  While it is unchanged the setting makes no account a candidate and
  ends no account's candidacy; after `TurnedOff` there is no candidate,
  and before `TurnedOn` there was none.
  `turned_on_targets(f, profile, pending)` returns exactly the waiting
  rows whose requester is listed in `profile`, each once and in the
  order they wait in. In facts that name no account twice, every
  candidate of such a requester is in `profile` too, and a requester
  outside `profile` has no candidate in it: the rows returned are the
  ones the profile's accounts can be asked for. (Added: `pool_switch`.
  The statement had the rows only; the coordinator told a change from a
  repeated read by comparing two answers of `pool_enabled` itself.)
- KS-39. The actor's record. An `ActorRecord` holds two facts: whether
  an actor has the account's seat, and whether a rejected token is
  noted. `step` answers `SeatTaken` by taking the seat and leaving the
  note as it is, `TokenRejected` by setting the note, seat or no seat,
  and `Stopped` by emptying the seat and clearing the note. `state()` is
  `Stopped` without a seat, `TokenRejected` with a seat and a note, and
  `Running` with a seat and no note. Over any run of events from
  `ActorRecord::no_actor()`, the note is set exactly when a
  `TokenRejected` arrived since the last `Stopped`, before or after the
  seat was taken, and the seat is taken exactly when a `SeatTaken` did.
  So a rejection is forgotten by a stop alone, and with KS-36 an account
  whose token was rejected is no candidate until its actor has stopped
  and another has taken the seat. The step also says what the
  coordinator does. The results are checked (`keeps_result`, KS-32)
  exactly after `TokenRejected` and after `Stopped`, and no step ends an
  account's being signed in or unlocked without that check. The waiting
  rows are asked of the account (`retry_all`, KS-31) exactly after
  `SeatTaken`, and no step makes an account signed in without that.
  (Added: the three orders of a step. The statement had the flag and its
  state. The coordinator chose what follows each event in `attach`,
  `token_rejected` and `Seat::leave`.)
- KS-40. A stopped requester. `ActorRecord::step` says to forget the
  account's own rows exactly for `Stopped`.
  `rows_kept_at_stop(stopped, requesters)`, given the requester of every
  row the pool took, returns exactly the places of the rows whose
  requester is not `stopped`, each once and in the rows' order. So every
  row of the stopped account is forgotten, whatever it holds, and no row
  of another requester is forgotten or moved. The rows that stay are a
  function of the rows: two answers are one list.
- KS-41. The confirmation is a setting (added 2026-12-12 for the owner's
  answer to Q138, [D80](architecture.md#decision-records); it supersedes
  KS-24 in part; proved 2026-12-12). `asks_first(a, row, read)` takes
  what reading the room-scope setting `key_pool.confirm` gave: the value
  `ask` (the default) or `allow`, a read that failed, or nothing read.
  It is true exactly when `row` is `Pooled`, `a` is a reply, quote,
  reaction, forward, pin, unpin or report, and the read is not the value
  `allow`. So under `allow` no action asks, the unpin and the report of
  the row's sender included, and each goes ahead under its permit as
  after a confirmation. A read that failed and a setting nothing has
  been read for ask, as `ask` does: asking is the safe end, as off is
  for `key_pool.enabled` (KS-34). Under every read but `allow` the
  answer is KS-24's. A read receipt never asks and no action on an `Own`
  row does, whatever the read.
- KS-42. The backup re-fetch (added 2026-12-13; specified and proved;
  every clause but (a) is a reading,
  [Q308](open-questions.md#for-the-user)). The shell keeps a
  `SessionFetch` for each room and session of an account: what is known
  of the fetches of that session's key from the account's backup in this
  run. `row_seen(record, plan, cause, reason, first_sight)` is asked at
  each sight of an undecryptable row and answers whether the key is
  fetched now. It is true exactly when all five hold: (a) KS-25 allows
  the fetch, so the cause is the account's own row and the plan has the
  own-row fetch (`once-and-per-message`), and no pooled attempt fetches
  or changes a record ([D46](architecture.md#decision-records)); (b) the
  row lacks a key: the account's own client gave a missing session or an
  unknown message index, the reasons KS-29 pools for; (c) this is the
  row's first sight in the run (`SeenRows::sight`, KS-30); (d) no fetch
  of the session is in flight; (e) no fetch of the session has had the
  backup return a key. When it is true the record is `InFlight`;
  otherwise the record is as it was. `answered(record, outcome)` records
  how the fetch ended: a record in flight becomes the outcome's
  (`KeyReturned`, `NotInBackup`, `NoBackup`, `Failed`), and any other
  record is as it was, so no record is in flight after an answer. So,
  for the question the property answers: after a fetch found nothing,
  the row it was sent for never fetches again in the run, and nor does a
  row first seen while that fetch was in flight; the session is fetched
  again exactly at the first sight of another of its rows, a message
  that arrives later or an older one the user pages to. The same holds
  after a fetch that sent nothing (no backup key or version) and after
  one that failed. A row fetches at most once in a run, at most one
  fetch of a session is out at a time, and no timer, no received key, no
  pool route and no change of the backup's state fetches anything.

Readings fixed by proof (2026-12-02, ledger entry "Key-pool policy",
which proves KS-17 to KS-29 in `kyubi-core::key_pool`):

- The facts are checked. The sketch's `PoolFacts` was plain data, and
  its model did not say which profile is the requester's when a list
  names an account twice. `PoolFacts::new` and `ProfileFacts::new`
  refuse such a list with `FactsError::ListedTwice`, and the shell then
  asks nobody.
- An account that is not signed in or not unlocked can still be a
  requester. The model reads those two facts of a candidate only.
- "By `acct-id`" is by the UUID's number, most significant digit first,
  which is the order of the lower-case text.
- A permit is issued per decrypter and room, not per row or session, and
  `permit` does not read why the row failed. The shell asks
  `pool_eligible` first.
- `MissingSession` is the SDK's `MissingMegolmSession` whatever its
  withheld code, as
  [accounts-and-crypto.md](accounts-and-crypto.md#which-accounts-are-asked)
  names the reason without one.
- `retry_targets` takes one `enabled`, which is right when it is the
  setting of `received_by`'s profile: a row of a requester in another
  profile is not returned whatever the flag says.
- KS-20 says nothing of an account that is signed in, unlocked or moved
  into the requester's profile, each of which adds it by KS-17, nor of a
  requester that moves. The orders may change freely.

Readings fixed by the proof of KS-30 to KS-36 (2026-12-02, ledger entry
"Key-pool policy (the coordinator's decisions)"):

- A row is named by the text of its event ID, compared byte for byte,
  and one `SeenRows` belongs to one account's asker for one run of its
  actor. A new run starts from `SeenRows::empty()` and takes every row
  up again.
- Seen is not asked. A row that the pool did not take at its first
  sight, or that the account's event cache did not hold as undecryptable
  then, is not looked at again in that run.
- `retry_all` answers for one account. When `key_pool.enabled` turns on,
  the coordinator asks it for each account in turn, so the order in
  which one row's candidates are then asked is the order the coordinator
  goes through the accounts in, which KS-19 does not fix ("Not proved").
  As wired on 2026-12-02 the coordinator does not ask `retry_all` then:
  it asks every pending row of the profile again through `candidates`,
  so the order is KS-19's. Since 2026-12-03 KS-38 names those rows.
- `keeps_result` reads the decrypter's candidacy and nothing of the
  result. A requester whose actor stopped still has candidates in the
  model, as before; the coordinator forgets that requester's rows.
- `Unresolved` is both "the window has not told the pool yet" and "the
  process has no settings to read". SC-3 gives a window without settings
  the registered default; here both are off. The application always has
  settings, so the second case is a test's.
- A rejected token leaves an account unlocked and not signed in: its
  client still runs with its store open. One flag is enough to keep it
  out of the candidates. It is still a requester, as a stopped account
  is in the model.
- A pin, an unpin and a report ask first on a pooled row (KS-24, D56).
  D56 names the pin and the report. The unpin is added because the actor
  refused it before and TODO.md's pins item lists it, though an unpin
  puts no event ID into room state. `Report` covers a report of the
  row's event and a report of its sender made from the row; the second
  sends the sender's ID and not the event's. Both readings ask more
  often than D56 requires and are the owner's to confirm
  ([Q138](open-questions.md#for-the-user)).
- A row that nothing draws is `Undrawn` and is not selectable (KS-35):
  the fallback's hidden row (RN-10), and a module's or the fallback's
  row in a view that draws none of them, which is the thread panel
  today. D55 does not name the case; it keeps the selection off an empty
  place.
- `Other` rows are not selectable because the timeline does not draw
  them yet.
  [ui-and-keyboard.md](ui-and-keyboard.md#keyboard-selection-and-focusable-rows)
  proposed that the selection skip virtual items only; since 2026-12-02
  it says the selection skips every other event too, as KS-35 does.
  KS-35 changes if membership and state rows, once drawn, are to be
  selectable. KS-35 is the one part of timeline selection that has
  landed
  ([Decisions without a section yet](#decisions-without-a-section-yet)).

Readings fixed by the proof of KS-37 to KS-40 (2026-12-03, ledger entry
"Key-pool policy (the coordinator's bookkeeping)"):

- An ask names; it does not ask. `Ask` names a candidate under the facts
  the ask began with. The coordinator still takes a permit from facts
  built at that moment, and `permit` can refuse an account that has
  since stopped being a candidate (KS-21). It then calls `next` again
  with the row unchanged.
- The list of an ask is fixed when it begins. An account that becomes a
  candidate while an ask runs is not named by it; it is asked through
  its own `SeatTaken` (KS-39, `retry_all`).
- `next` reads the row, not the last answer. The coordinator records
  what an account gave first (`show_pooled`, KS-22) and then passes what
  the row holds. A row whose result was dropped between two steps
  (KS-32) waits again, and the ask goes on.
- A narrowed ask has at most one account. `only` is the account that
  received keys, started or lost batches; if it is no candidate when the
  ask begins, the ask names nobody and ends as `Exhausted`, or as
  `NotWaiting` if the row no longer waits.
- A non-Megolm row is `Other`. An undecryptable event of another
  algorithm names no Megolm session, so the asker has nothing to ask a
  candidate for. The shell is to convert it to `UtdReason::Other`, as it
  is to convert a row its event cache does not hold as undecryptable,
  and KS-29's clause "`Other` is never pooled" then answers. No property
  was added for it: the conversion decides nothing, and `pool_eligible`
  already covers the case. matrix-sdk-crypto 0.20.0 gives such an event
  the reason `MalformedEncryptedEvent` (`machine/mod.rs`, lines 2502 to
  2505 and 3448, read 2026-12-03), which the shell's `utd_reason` maps
  to `Other` as well; that the timeline item's algorithm and the cache's
  reason always agree is inferred from those lines, not tested.
- `in_profile` reads the list. A requester the list does not hold is in
  no profile, so none of its rows is returned by `turned_on_targets`.
- A rejection noted without a seat stays noted. The session task of an
  actor can report `UnknownToken` before the actor takes its seat. The
  record keeps the note, reads as `Stopped` until the seat is taken and
  as `TokenRejected` from then on. Only `Stopped` clears it, so the
  coordinator has to feed `Stopped` for an actor that ends before it
  took its seat too.
- KS-39's record is the pool's, not the account's state. Component 18's
  `after_unknown_token` will decide whether the account is
  `SoftLoggedOut` or `SignedOut`; both read the same
  `SessionChange::UnknownToken`, and for the pool either one ends the
  account's being signed in.
- A second `SeatTaken` without a stop between leaves the record as it is
  and asks the waiting rows again.
- `rows_kept_at_stop` reads every row the pool took, shown and
  own-decrypted rows included, where `turned_on_targets`, `retry_all`
  and `retry_targets` read the waiting ones.

KS-41 is stated twice ([D77](architecture.md#decision-records)).
`asks_first` holds, beside the equation with `spec_asks_first`, the rule
over its three arguments in literal terms, that `allow` never asks, that
each of the three other reads gives KS-24's answer, and KS-24's two
"never" cases. In another form:

- `lemma_ks41_cases`: each of the eight actions on a pooled row under
  `allow`, each under `ask`, a reply, an unpin, a report and a receipt
  under a failed read and under an unread setting, and three actions on
  a row of the account's own;
- `lemma_ks41_the_setting_only_takes_asking_away`: an action asks under
  a read exactly when KS-24 asks for it and the read is not `allow`;
  whatever asks under any read asks under `ask`; two reads of which
  neither is `allow` answer alike; and over the pool's own bookkeeping
  (KS-33), an action asks exactly when the pool shows the row, the
  action is no receipt and the read is not `allow`.

**When the shell asks** (KS-41). Walked by hand before the freeze. A
read that fails: the panel passes `Failed`, the dialog shows, and the
actor, whose own read fails too or gives `ask`, refuses the command
without the confirmation; nothing is sent unasked. A stale `allow`: the
user turns the setting back to `ask` while a panel holds an `allow` it
read earlier and sends the command without a confirmation; the actor
reads the setting again when the command arrives, gets `ask`, and
refuses it as needing the confirmation, so the panel asks. So the read
that decides is the actor's, made in the step that sends, and a panel's
read only chooses whether to show the dialog. The other way round, a
stale `ask` in the panel shows a dialog the setting no longer asks for,
which costs a key press. The setting is tagged `security` with `ask` the
tighter end, so a room's or a space's own state can turn the asking on
and never off: that is the settings resolver's rule (SR), not this
function's.

Where the answer was silent, these readings were made with KS-41 on
2026-12-12, for the owner to confirm
([Q284](open-questions.md#for-the-user)):

- **A value that is neither `ask` nor `allow` counts as a failed read**,
  and asks.
- **The room is the action's room and the context the acting account's**:
  for a reply from a thread panel, the room of the thread's root.
- **`allow` takes the dialog away and nothing else.** The send-as check,
  the permits and `composer.confirm_send` are asked as before, and the
  pooled row's marker stays.
- **`needs_confirmation` stays public until the calls have moved.**
  Until then the shell asks whatever the setting says, which is the
  behaviour before the answer.

KS-42 is stated twice ([D77](architecture.md#decision-records)).
`row_seen` holds, beside the equation with `spec_row_seen`: the rule
over its five arguments in literal terms; that a fetch implies KS-25's
`spec_fetch_allowed`; that a pooled attempt neither fetches nor changes
the record; that nothing is fetched under a plan without the own-row
fetch, at a sight that is not the first, for a row refused for sender
trust or another reason, while a fetch is in flight or after a key came
back; that after a fetch that found nothing, sent nothing or failed the
answer is the one for a session never asked; and that the record is
`InFlight` exactly when the fetch goes out. `answered` holds each
outcome's record in literal terms, that a record not in flight is
unchanged, and that no record is in flight afterwards. In another form:

- `lemma_ks42_cases`: 24 answers in values, among them a first sight
  after each of `NotInBackup`, `NoBackup` and `Failed` (fetched), under
  `InFlight` and `KeyReturned` (not), a later sight under three records
  (not), the two reasons a key does not cure, `once`, a pooled attempt,
  and eight answers of `answered`;
- `lemma_ks42_one_fetch_at_a_time_and_again_only_at_a_new_row`,
  relational, over a sight, its answer and the sight after: a fetch goes
  out only where KS-25 allows, so under no plan of `once`; the sight
  after a fetch that is still out fetches nothing; after `KeyReturned`
  nothing is fetched and the record stays; after any other outcome the
  next sight answers as it would for a session never asked; no answer
  leaves a fetch in flight and a second answer changes nothing;
- `lemma_ks42_a_row_fetches_at_most_once`, over KS-30's `spec_sight`: a
  row's second sight is not a first one, and fetches nothing under any
  record, plan and reason.

**When the shell asks** (KS-42). The rule is in the paragraph "For
KS-42" above: one call of `row_seen` at each report of an undecryptable
row by the account's own client, one call of `answered` when the fetch
it sent out ends, and no other call. Walked by hand before the freeze:

- *A fetch that fails.* Row A is seen for the first time and its fetch
  goes out; the request fails; the shell tells `Failed`. Nothing asks
  again: A's later sights are not first sights, and nothing but a sight
  asks. The next request for the session waits for a row the account has
  not reported before, which takes a new message or the user paging to
  an older one. A failure cannot loop, and nor can a fetch that found
  nothing.
- *A second row while the first fetch is out.* Row B of the same session
  is seen while A's fetch is in flight: nothing goes out, the record
  stays, and B's first sight is spent. If the fetch returns the key,
  both rows are the SDK's to decrypt again (inferred from its store's
  room-key stream, not read through). If it found nothing, B never
  fetches for itself. So a page of fifty rows of one session costs one
  request.
- *A stale input.* The reason is the one of the report the step is made
  for; if the key arrives between the report and the step, one request
  goes out that was not needed, once. The plan cannot be stale: the
  setting is fixed when the client is built. An outcome that arrives for
  a record that is not in flight (the records were dropped when the
  actor stopped, or the outcome is told twice) changes nothing.
- *An answer that never comes.* If the shell does not tell a fetch's
  end, the record stays `InFlight` and the session is not fetched again
  in the run. That is the closed end; the shell tells every end, a fetch
  it dropped as `Failed`.
- *Several accounts* ([D11](architecture.md#decision-records)). Every
  call is made for one account's own report or one account's own request
  ending. No event of a profile (the pool turning on, an account
  starting, a key another account received) calls either function.

What the SDK gives (matrix-sdk 0.20.0, `encryption/backups/mod.rs`
L503–545 and L571–620, read 2026-12-13). `download_room_key` returns
`Ok(false)` without a request when the store holds no backup decryption
key or no backup version: `NoBackup`. It returns the request's error
when the request fails; the Client-Server API answers 404 `M_NOT_FOUND`
("The key or backup was not found",
`GET /_matrix/client/v3/room_keys/keys/{roomId}/{sessionId}`,
[v1.16](https://spec.matrix.org/v1.16/client-server-api/#get_matrixclientv3room_keyskeysroomidsessionid))
when the backup holds no such key, which the shell passes as
`NotInBackup`. The same answer covers a backup version the server no
longer has, which the SDK's call does not tell apart. No server was
asked, so that a homeserver answers so is from the specification. Every
other error is `Failed`. It returns `Ok(true)` once the key data is
handed to the store, and a key it could not deserialize or decrypt is
skipped with a warning, so `KeyReturned` does not say that the row
decrypts.

Where the design is silent, these readings were made with KS-42 on
2026-12-13, for the owner to confirm
([Q308](open-questions.md#for-the-user)). The design gives clause (a) of
the property, "one fetch for each undecryptable row of the account's
own" (privacy-and-security.md), "at the moment it shows the row"
(accounts-and-crypto.md):

1. **The record is per room and session, not per row.**
   `download_room_key` names a session and many rows share one. A rule
   by row alone would send fifty requests for a page of one session.
2. **A row fetches at its first sight only, whatever came of it.** A
   fetch that failed in transit is not tried again for that row, and a
   row seen while another row's fetch was out has had its turn.
3. **After a fetch that found nothing, the next first sight of a row of
   the session fetches again**, with no count and no wait between. The
   setting is there "because another client may write keys to the backup
   later" (D46), so the session cannot be closed for the run; and a
   request tied to a new row is the link the setting accepts. The SDK's
   own task (`AfterDecryptionFailure`) instead backs off in time, from
   two minutes to a day, which needs a clock and was not taken.
4. **No timer fetches.** A row whose fetch found nothing, with no later
   row of its session, stays undecryptable until the next run.
5. **A restored backup resets nothing.** A newly enabled backup key
   starts the one-time download of the whole backup (`OneShot`), which
   holds every key a row could fetch. A one-time download that fails is
   [Q122](open-questions.md#settled-by-a-test-or-prototype).
6. **A new run starts every session unasked.** The records are kept in
   memory and written nowhere: a stored one would hold session IDs at
   rest.
7. **After the backup returned a key the session is not fetched again in
   the run**, also when the row still does not decrypt (a key that could
   not be read, or one from a later message index).
8. **Only a row that lacks a key fetches**: a missing session or an
   unknown message index, KS-29's reasons. A row refused for sender
   trust is not cured by a key.
9. **A fetch that sent nothing (`NoBackup`) counts as the row's fetch.**
   When a backup key arrives later, reading 5 applies.
10. **No user action fetches again.** None is designed, and one would be
    a named action ([D25](architecture.md#decision-records)).
11. **A row the pool shows still fetches.** The fetch is the account's
    own, and the pool's result is not asked for.
12. **The first fetch does not wait.** The SDK's task waits before it
    asks, in case the key arrives; a wait is a timed delay, which the
    core would schedule, and none is specified. A live message whose key
    another client has not yet written to the backup loses that race and
    falls under reading 4.

**Not proved.** That the facts are true: profile membership comes from
the registry, and signed-in and unlocked from the actor states. That the
shell passes the UUID's number as `Uuid::as_u128` gives it, parses the
room ID it pools for, and passes `key_pool.enabled` as resolved for the
right profile. That the shell asks `pool_eligible` before it asks for
candidates, asks the candidates in the returned order, calls
`get_encryption_info` before `decrypt_event`, drops the pooled plaintext
when an account leaves the candidate set or the setting turns off, holds
that plaintext only in memory, honours `needs_confirmation` and
`show_pooled`, and calls `download_room_key` only when
`backup_fetch_allowed` says so; integration tests in `kyubi-matrix`
check these. That the decrypting actor takes the permit and decrypts
only in the room it names. That `sdk_accepts` matches the SDK, and that
the decrypting account's reported verification state is its true view.
That the decrypting account's view of the sender matches the
requester's: it may not (one verified the sender's identity, the other
did not), and KS-22 speaks only of the state the decrypting account
reports. The decryption itself, and the key request matrix-sdk can still
queue when a candidate holds a session only from a later index
([Q121](open-questions.md#for-the-user), accepted 2026-12-02). How
pooled results behave against a server
([Q10](open-questions.md#settled-by-a-test-or-prototype),
[Q34](open-questions.md#settled-by-a-test-or-prototype)). That the user
understood the confirmation.

For KS-30 to KS-36: that the coordinator and `kyubi-ui` call these
functions where they should (wired 2026-12-02; the T1a and T1b key-pool
tests exercise the paths, which is tested, not verified). That an asker
asks `sight` for every row reported to it and takes a row up only on
`true`. That the rows passed to `retry_targets` and `retry_all` are the
pending ones by `row_pending`, and that the pool is told when an
account's own client decrypts a row. That `retry_all` is asked on each
of its two occasions, for the right account, with `key_pool.enabled` as
resolved for that account's profile; and that when the pool turns on,
every pending row of the profile is asked again through `candidates`.
That `keeps_result` is asked for every row with a result whenever an
account stops, a token is rejected or the setting changes (a start adds
candidates and drops nothing), and that the plaintext is dropped on
`false`. That the `EnabledRead` is what reading the settings gave, and
that a profile's rows are asked again when its read changes to
`Value(true)`. That the pool hears of a rejected token and of a stopped
actor, and builds every entry with `PoolMember::new`. That `kyubi-ui`
converts what a row shows to the `RowKind` of the same name and never
lets the selection rest on a row `selectable` refuses; that it gives
`Module` exactly for a row the core chose a renderer for (RN-2), the
answer of `fallback_kind` for a row the fallback draws, and `Undrawn`
for a row of either in a view that draws none; and that a module's
renderer which answers `Hidden` when it draws its row (an edit it
applies itself) leaves nothing visible on a `Module` row, since the
renderer needs the window to answer and the core is not told. That the
account actor asks `needs_confirmation` with the row's provenance before
a pin, an unpin and a report, and sends none that needs the confirmation
without it (tested in `kyubi-matrix`, not verified).

For KS-41 (nothing calls `asks_first` yet): that `key_pool.confirm` is
registered at room scope with `ask` as its default and the tighter end;
that the `ConfirmRead` is what reading it for the action's room in the
acting account's context gave, at the step that decides; that the actor
reads it again when a command arrives and trusts no panel's read; and
that every call of `needs_confirmation` has moved.

For KS-42 (nothing calls `row_seen` or `answered` yet): that the shell
asks `row_seen` at every report of an undecryptable row of the account's
own and nowhere else, in the step of `SeenRows::sight` and with its
answer; that the record it passes is the one the core last gave it for
the row's room and session, and `unasked()` where it holds none; that
the plan is the one the client was built with; that it calls
`download_room_key` exactly when the answer says so, once, for the row's
room and session; that it tells every fetch's end, once, and reads the
SDK's answer as the outcomes above; that it keeps the records in memory
only and drops them when the account's actor stops; that a pooled
attempt never reaches either function; and that an open timeline shows
the row decrypted after the key is imported.

For KS-37 to KS-40 (wired 2026-12-03; the T1a and T1b key-pool tests and
`kyubi-matrix`'s unit tests of the pool exercise the paths, which is
tested, not verified): that it begins every ask with `RowAsk::begin`,
from facts built then, and asks only the account `next` names; that it
passes `next` what the row holds at that moment, after recording what
the last account gave; and that it stops at `Ended`. That it feeds
`ActorRecord::step` every seat taken, every rejected token and every
stop, the stop of an actor that never took its seat included, keeps the
record of the answer, builds each `PoolMember` from the record's
`state()`, and carries out the answer's three orders in their order.
That the list it gives `rows_kept_at_stop` holds every row it took, in
its own order, and that it keeps exactly the rows named. That it asks
`pool_switch` for every read, with the profile's last read as `before`,
and on `TurnedOn` asks again, of every candidate, exactly the rows
`turned_on_targets` names, from the rows that wait by `row_pending`.
That the forwarding task reports every undecryptable row and that the
asker converts one without a Megolm session to `Other`.

**Effort.** 150 to 300 exec lines; 400 to 1,000 proof lines; 1 to 2
weeks.

### 4. Matrix identifier and URI parsers

**Purpose.** Parse untrusted text into typed identifiers before it
reaches ruma, matrix-sdk, settings tables or the redactor: identifiers
the user types or pastes, `matrix:` URIs handed over by the operating
system, links in messages, and room IDs used as keys in account scope
files. The redactor (component 6) reuses the same grammars as spec
functions.

The grammars come from the spec's appendices at v1.19:
[server names][spec-server-name], [user IDs][spec-user-ids] and
[historical user IDs][spec-historical], [room IDs][spec-room-ids],
[room aliases][spec-aliases], [event IDs][spec-event-ids] and the
[`matrix:` URI scheme][spec-matrix-uri]; and the client-server API's
[`mxc://` URIs][spec-mxc]. The transcription into spec functions, in
brief:

| Kind | Grammar as read in v1.19 |
|---|---|
| Server name | `hostname [ ":" port ]`; `port = 1*5DIGIT`; hostname is an IPv4 literal (four decimal numbers 0 to 255), `"[" 2*45IPv6char "]"`, or `1*255` of DIGIT, ALPHA, `-`, `.` |
| User ID, compliant | `"@" 1*(a-z / 0-9 / - . = _ / +) ":" server_name`, at most 255 bytes in total |
| User ID, historical | Clients MUST accept localparts of any non-surrogate code points except `:` and NUL, including the empty localpart |
| Room ID | `"!" opaque_id`, either with `":" server_name` (localpart excludes `:` and NUL) or, in newer room versions, without a domain; at most 255 bytes |
| Room alias | `"#" localpart ":" server_name`, localpart excludes `:` and NUL, at most 255 bytes |
| Event ID | `"$" opaque_id`, format by room version, at most 255 bytes including any domain |
| `mxc` URI | `mxc://<server-name>/<media-id>`, media ID only `A-Z a-z 0-9 _ -` |
| `matrix:` URI | `matrix:[//authority/]type/id[/type/id][?query][#fragment]` with types `u`, `r`, `roomid`, `e` (and the old `user`, `room`, `event` to be read as `u`, `r`, `e`); query items `action=join|chat` and `via=<server>` |
| `matrix.to` link | `https://matrix.to/#/<identifier>[/<event ID>][?<arguments>]`, all of it in the fragment of the URL, the identifier and the event ID percent-encoded with their sigils; the argument read is `via=<server>` |

Parsing works on the bytes of a `&str`. Because UTF-8 never uses an
ASCII byte value inside a multi-byte character
([RFC 3629, section 1][rfc3629]), checks for `:`, NUL and the ASCII
grammar characters on bytes give the same answer as checks on code
points, and splitting at an ASCII byte splits at a character boundary.
vstd relates `str::as_bytes` to a spec byte sequence
(`b@ == s.spec_bytes()` in [`string.rs`][vstd-string]); whether it has
the lemma that an ASCII byte position is a character boundary has not
been checked.

**Exec data structure.** One struct per kind with private fields holding
the original string and the split offsets:
`UserId { raw: String, colon: usize, compliant: bool }`, `RoomId`,
`RoomAlias`, `EventId`, `ServerName` and `MxcUri`. Each has
`parse(&str) -> Result<Self, IdError>` and `as_str()`.

A Matrix link is
`MatrixUri { kind: UriKind, id: Vec<u8>, event: Option<Vec<u8>>, action: Option<UriAction>, via: Vec<Vec<u8>> }`,
with `parse` for a `matrix:` URI, `parse_matrix_to`, `parse_link` for
either, `format()` and, since 2026-12-05, `format_matrix_to()` and the
constructors `of_user`, `of_alias`, `of_room` and `of_event` from typed
identifiers (ID-13, ID-14), for which each typed identifier gained
`as_bytes()`. Since 2026-12-07 `format()` writes an identifier with
`format_matrix_to()`'s encoding (ID-15, specified by the verus-specifier
and proved by the verus-prover the same day; ledger entry "Matrix
identifier and URI parsers (the `matrix:` writer takes ruma's
encoding)"). Its reasons are a `UriError`. It departs from the sketch
this section had until 2026-12-05,
`MatrixUri { segments: Vec<Entity>, action: Option<Action>, via: Vec<ServerName> }`:
its identifiers are UTF-8 bytes with their sigil, proved to be what the
identifier parser of their kind accepts, and not the typed identifiers,
which keep a `String`. Percent-decoding can give any bytes, and the core
has no verified way to make a `String` of them: vstd specifies no safe
`from_utf8` and no `char::from_u32`, and `from_utf8_unchecked` is
`unsafe`. So the shell turns the bytes into text and parses that. Typed
identifiers would need one trusted specification, which the owner
declined on 2026-12-12 ([Q144](open-questions.md#for-the-user)).

**Spec model.** One `spec fn` predicate per grammar over `Seq<u8>`
(`server_name_ok`, `user_id_compliant`, `user_id_acceptable`, and so
on), and each type's view is its byte sequence plus its components.

*Unchecked sketch:*

```rust
pub open spec fn user_id_char(b: u8) -> bool {
    (b'0' <= b && b <= b'9') || (b'a' <= b && b <= b'z')
        || b == b'-' || b == b'.' || b == b'=' || b == b'_' || b == b'/' || b == b'+'
}

pub fn parse_user_id(s: &str) -> (r: Result<UserId, IdError>)
    ensures
        r is Ok <==> user_id_acceptable(s.spec_bytes()),
        r is Ok ==> r->Ok_0.compliant() == user_id_compliant(s.spec_bytes()),
```

**Properties to prove.**

- ID-1. Soundness. For each kind, `parse` returns `Ok` only if the input
  satisfies that kind's grammar predicate. Each predicate is the spec
  grammar from the table above plus kyubi's stated restrictions: ports
  at most 65535 (ID-7) and no NUL in opaque event and room IDs (below).
- ID-2. Completeness. For each kind, every input satisfying the grammar
  predicate parses. With ID-1, `parse` decides the predicate exactly, so
  it rejects a spec-valid identifier only where a listed kyubi
  restriction does.
- ID-3. Totality. No parser panics or indexes out of bounds on any
  input.
- ID-4. Length limits. Accepted user IDs, room aliases, event IDs and
  room IDs are at most 255 bytes.
- ID-5. Exact decomposition. For an accepted user ID, alias or room ID
  with a domain, the sigil, the localpart, `:` and the server name
  concatenate to the input, and the split is at the first `:` (the
  localpart cannot contain one).
- ID-6. Compliance flag. `UserId::compliant()` is true exactly when the
  input meets the strict grammar. The UI warns before creating anything
  addressed to a non-compliant ID; parsing still accepts it, as the spec
  requires.
- ID-7. Server names. An accepted IPv4 literal has four octets each at
  most 255. kyubi additionally rejects ports above 65535 (a kyubi
  choice; the grammar allows five digits).
- ID-8. `mxc`. `MxcUri::parse` accepts exactly `"mxc://"`, a server
  name, `"/"` and a non-empty media ID over `A-Z a-z 0-9 _ -`.
- ID-9. `matrix:` URIs. Accepted URIs have a supported type sequence
  (`u`, `r`, `roomid`, or `roomid` followed by `e`; `r` followed by `e`
  is accepted and flagged deprecated). Each identifier is
  percent-decoded and then accepted by the matching identifier parser,
  and the decoded bytes are valid UTF-8. `via` values are server names.
  Unknown custom query items are ignored. As built (2026-12-05):
  `MatrixUri::parse` answers as one specification function of the bytes
  of the text says, `spec_parse_matrix`: the value, or the first reason
  in the order the text is read (`Scheme`, `Path`, `Identifier`, `Via`).
  The scheme is `matrix:` in any ASCII case. `//`, an authority and `/`
  may follow it, and a `#` starts a fragment; neither is read. A piece
  of the path ends at `/`, `?` or `#`, and a query item at `&` or `#`.
  The types are compared as written, in lower case, and the drafts'
  `user`, `room` and `event` are read as `u`, `r` and `e`. An identifier
  is the sigil of its type and then the percent-decoded piece: a `%`
  that two hexadecimal digits do not follow refuses the URI, and every
  other byte stands for itself. The `via=` items give their
  percent-decoded values in order, and one that is no server name
  refuses the URI. The first item that is exactly `action=join` or
  `action=chat` names the action, which is kept only where it fits:
  `join` for a room and `chat` for a user. Every other item is ignored.
- ID-10. Identifier round trip. For every accepted identifier `x`,
  `parse(x.as_str()) == Ok(x)`, and `as_str()` returns the input
  unchanged.
- ID-11. URI round trip. For every value `u`,
  `MatrixUri::parse(u.format()) == Ok(u)`. The reverse (formatting a
  parsed URI gives back the input) holds only for inputs in canonical
  percent-encoding and is not claimed in general. As built (2026-12-05):
  `format` writes `matrix:`, the type (`u`, `r` or `roomid`), `/` and
  the identifier without its sigil; then `/e/` and the event ID without
  its sigil when there is one; then `?`, a `via=` item for each routing
  server and the action, joined by `&`. A byte is written as itself when
  it is unreserved in RFC 3986 (a letter, a digit, `-`, `.`, `_`, `~`)
  or `:`, and as `%` and two upper-case hexadecimal digits otherwise.
  The property is `lemma_id11_uri_round_trip`: for every well-formed
  value `m`, `spec_parse_matrix(spec_format(m)) == Ok(m)`. Values are
  compared by what they name, since Verus cannot state the equality of
  two exec values that hold a `Vec`.
  *Superseded in part on 2026-12-07 by ID-15:* the sentence on which
  bytes are written as themselves, and with it the percent-encoding of a
  routing server, described `format` until that day and no longer does.
  The round trip, its statement and its lemma stand, now over the text
  ID-15 describes.
- ID-12. `matrix.to` links (added 2026-12-05).
  `MatrixUri::parse_matrix_to` accepts `https://matrix.to/#/` in any
  ASCII case, an identifier, optionally `/` and an event ID, and
  optionally `?` and query items, and answers as `spec_parse_matrix_to`
  says. The identifier and the event ID are percent-decoded whole, sigil
  included, so a sigil may stand as itself or encoded. The decoded bytes
  are valid UTF-8 that the parser of the kind their sigil names accepts:
  `@`, `#` or `!`, and `$` for the event. An event ID follows only a
  room. All of the text lies in the fragment of the URL, so a `#` ends
  nothing: a piece of the path ends at `/` or `?`, and a query item at
  `&`. The `via` values are server names. Every other item is ignored,
  `action` included, so a `matrix.to` link names no action. The value is
  a `MatrixUri` and meets the same invariant as one read from a
  `matrix:` URI. No text is a link of both forms, so
  `MatrixUri::parse_link`, which component 16 asks (HS-3), gives what
  the one parser that accepts the text reads.
- ID-13. `matrix.to` round trip (added 2026-12-05).
  `MatrixUri::format_matrix_to` writes a value as
  `https://matrix.to/#/`, the identifier with its sigil, then `/` and
  the event ID with its sigil when there is one, then `?via=` and
  `&via=` items for the routing servers. The property is
  `lemma_id13_matrix_to_round_trip`: for every well-formed value `m`,
  `spec_parse_matrix_to(spec_format_matrix_to(m))` is `Ok` of `m`
  without its action, which is `m` itself when it names none. A
  `matrix.to` link carries no action (ID-12), so none is written. A byte
  of an identifier is written as itself when it is printable ASCII other
  than `"`, `#`, `%`, `/`, `<`, `>`, `?`, `\`, `` ` ``, `{` and `}`, and
  as `%` and two upper-case hexadecimal digits otherwise; a server name
  is written as it stands, since its grammar holds no byte a query item
  cannot. That is the text ruma 0.18's `MatrixToUri` writes (ruma-common
  0.21.0, `PATH_PERCENT_ENCODE_SET` and its `Display`, read 2026-12-05),
  which D23 asks for, with one departure: ruma leaves a `%` in an
  identifier as it is, and such a link does not read back, so `%` is
  written as `%25`. As for ID-11, the reverse is not claimed.
- ID-14. Constructors (added 2026-12-05). `MatrixUri::of_user`,
  `of_alias`, `of_room` and `of_event` make a value from typed
  identifiers, with no precondition and no refusal: its kind is the
  identifier's, its identifier and event ID are the bytes of the typed
  identifiers, its routing servers are the bytes of the server names
  given, in order, and it names no action. An alias takes no routing
  servers. The value meets the invariant of a parsed one
  (`uri_model_ok`), so by ID-11 and ID-13 both writers' texts read back
  as it. Each typed identifier's `as_bytes` gives its bytes with the
  fact that its grammar accepts them. There is no constructor for an
  event in a room named by its alias, the form the specification
  deprecates, and none that sets an action.
- ID-15. The `matrix:` writer takes ruma's encoding (added 2026-12-07;
  it supersedes the encoding ID-11 described). `MatrixUri::format`
  writes a byte of an identifier as `format_matrix_to` writes it
  (ID-13): as itself when it is printable ASCII other than `"`, `#`,
  `%`, `/`, `<`, `>`, `?`, `\`, `` ` ``, `{` and `}`, and as `%` and two
  upper-case hexadecimal digits otherwise. A routing server is written
  as it stands, since its grammar holds no byte a query item cannot. The
  rest of the text is as ID-11 has it: `matrix:`, the type, `/` and the
  identifier without its sigil; `/e/` and the event ID without its
  sigil; then `?`, the `via=` items in order and the action, joined by
  `&`. That is the text ruma 0.18's `MatrixUri` writes (ruma-common
  0.21.0, `MatrixId::to_string_with_type`, the `Display` of `MatrixUri`
  and `PATH_PERCENT_ENCODE_SET`, read in the registry on 2026-12-07), so
  a `matrix:` URI kyubi writes is the one a plain matrix-rust-sdk client
  writes ([D23](architecture.md#decision-records)), with the one
  departure ID-13 has: a `%` in an identifier is written as `%25`, where
  ruma leaves it and the URI then does not read back. The reason for the
  change: until 2026-12-07 `format` encoded every byte that is not
  unreserved in RFC 3986 or `:`, so for an identifier that holds `=`,
  `+`, `!` or the like kyubi's URI differed from the one every client on
  ruma writes, which told a reader of the URI which client wrote it.
  Nothing had sent a `matrix:` URI yet. The property is
  `lemma_id15_format_writes_what_ruma_writes`, which states the text for
  a value with at most one of an event, a routing server and an action,
  piece by piece, and ID-11's round trip, which holds of the new text.
  `to_encode`, the one encoder left, is an open specification function,
  so what "as `format_matrix_to` writes it" means is in the lemma's
  statement.

Event IDs and domain-less room IDs are checked only for sigil,
non-emptiness and length. kyubi additionally rejects NUL in them (a
proposed kyubi choice, to be checked against the room-versions
specification before implementation).

Readings fixed by proof (2026-11-30, ledger entry "Matrix identifier
parsers", which proves ID-1 to ID-8 and ID-10; the `matrix:` URI parser,
ID-9 and ID-11, was not attempted):

- An IPv4 literal lies within the DNS-name grammar, so `999.999.999.999`
  is accepted as a name, and no accessor classifies a host as IPv4. A
  port is 1 to 5 digits of value at most 65535, leading zeros accepted.
  A server name is at most 261 bytes.
- Historical and alias localparts may be empty, and the split is at the
  first `:`, so `:b:c` is refused and `:b:1` has port 1. A room ID is
  `!` and 1 to 254 non-NUL bytes, with a domain exactly when its first
  `:` is followed by a server name. `mxc` URIs have no length limit
  beyond the server name's.
- Accessors return byte offsets, not `&str` slices, because vstd gives
  `str` slicing no postcondition. ID-10 is proved as "the text is
  accepted again, and the split and flags are functions of the text". An
  `IdError` names a defect the text has, not the first in an order.

Readings fixed by proof (2026-12-05, ledger entry "Matrix identifier and
URI parsers (Matrix links)"), each for the owner to confirm:

- The authority and the fragment of a `matrix:` URI are accepted and
  dropped. The specification reserves both and gives them no meaning,
  and nothing is fetched from either.
- `action=join` is kept for a room, named by its alias or its ID, with
  or without an event. The specification says only that the action
  applies to a room.
- A `matrix:` path with a trailing `/`, a third entity or an unknown
  type is refused. So is a `matrix.to` link with anything after its
  event ID, or with a `/` and no event ID. A piece is split before it is
  decoded, so an event ID of room version 3 keeps the slashes that are
  percent-encoded.
- A byte that RFC 3986 would have had encoded (a space, `[`, a character
  outside ASCII) stands for itself, as the specification asks for
  `matrix.to` links that are not fully encoded. A `+` is not a space.
- A group link of the old kind (`+group:server`) is no Matrix link.
- The keys of query items are compared as written: `%76ia=` is a custom
  item, and so is `VIA=`.
- An identifier may hold any character its grammar allows, control
  characters in a historical localpart included. The shell shows it as
  untrusted text, as it shows any identifier a server sends.

Readings fixed by proof (2026-12-05, ledger entry "Matrix identifier and
URI parsers (the `matrix.to` writer and the constructors)"), each for
the owner to confirm:

- A `matrix.to` link is written with ruma's encoding of an identifier
  and not with `format`'s, which encodes more (the sigils, `=`, `+`,
  `!`). `format` is unchanged, so a `matrix:` URI kyubi writes differs
  from the one ruma writes for an identifier that holds such a byte.
  Nothing sends a `matrix:` URI yet; before something does, `format`
  should take the same set ([TODO.md](../TODO.md)). (It took it on
  2026-12-07, as ID-15.)
- A `%` in an identifier is written as `%25`, where ruma writes `%`.
- A value read from a `matrix:` URI with an action is written as a
  `matrix.to` link without it.

**Disagreements with ruma's parsers** (recorded 2026-12-07 from both
parsers' source, ruma-common 0.21.0; each has an example in
`kyubi-matrix`'s `tests/uri_differential.rs`). kyubi's answers are this
section's; ruma's differ as follows.

- ruma refuses a `matrix:` query item it does not know, a second
  `action`, and any `matrix.to` argument but `via`; kyubi ignores them
  (ID-9, ID-12). It compares `https://matrix.to/#/` as written, where
  kyubi takes any ASCII case.
- ruma keeps any action, one that does not fit and one it does not know
  included, where kyubi keeps `join` for a room and `chat` for a user
  only. ruma percent-decodes query keys and values as a form does, so
  `action=jo%69n` is a join to ruma and an item kyubi does not know.
- ruma keeps a `%` that two hexadecimal digits do not follow as itself;
  kyubi refuses the URI.
- ruma takes a `matrix:` path that starts with `/`, drops one `/` at
  either end of a path (of a `matrix.to` link too), removes `.` and `..`
  segments after an authority, and reads an event named before its room.
  kyubi refuses each.
- ruma parses a port as a `u16`, which takes a sign and leading zeros
  beyond five digits, and an IPv6 literal as an address; kyubi reads the
  grammar of the table above, so `:+8448` and `:008448` are refused and
  `[1:2]` is accepted. ruma takes a room ID or an event ID of the sigil
  alone, and checks the server name after a `:` in an event ID, which
  kyubi reads as opaque.
- ruma's `MatrixId::parse_with_sigil` reads the first byte of each piece
  around a `/` of a `matrix.to` path, and a piece can be empty
  (`https://matrix.to/#///$event`): it panics where kyubi refuses. Not
  yet reported upstream ([TODO.md](../TODO.md)).

**Not proved.** Room-version-specific formats such as the encoding of
hash-based event IDs; that a server agrees an identifier exists; RFC
3513 validity of IPv6 literals beyond the grammar's character set;
internationalised domain names; that the shell turns the bytes of a
link's identifier into the same text before it parses them; that the
shell writes a mention or a permalink with `format_matrix_to`: the
permalinks `shift-y` copies are written with it since 2026-12-13, which
`kyubi-matrix`'s `permalink::` tests compare with ruma's, and no shell
path writes a mention yet ([TODO.md](../TODO.md)); agreement with ruma's
parsers, `MatrixUri` and `MatrixToUri` included, which a differential
property test checks; that `format_matrix_to` writes what ruma's
`MatrixToUri` writes, which `kyubi-matrix`'s `matrix_to::` tests compare
on samples; that `format` writes what ruma's `MatrixUri` writes (ID-15),
which the `id15_` tests of the same file compare on the same samples,
with and without an action.

**Effort.** 500 to 800 exec lines; 1,500 to 3,000 proof lines; 3 to 5
weeks. Byte-level grammar proofs are routine but long; ID-2 and ID-11
dominate.

### 5. Device-name generator

**Purpose.** Under [D23](architecture.md#decision-records) kyubi sends
no device display name by default: none at password or SSO login, none
for dehydrated devices, and after an OAuth login it clears a
server-derived name where the server allows it
([Q12](open-questions.md#settled-by-a-test-or-prototype)). This
component therefore generates nothing unless the user asks. It stays for
users who want to tell their devices apart: such a user may pick a
neutral name from the verified generator or type one, and either is set
only after the spec's warning that device display names are publicly
visible ([spec v1.19, device management][spec-devices]). The generator
must be unable to emit a hostname, an OS user name, an MXID or the
client's name. Proving that the output is drawn only from fixed word
lists is easier and stronger than proving the absence of PII substrings
([research/verus.md](research/verus.md)). A typed name passes through a
checker that flags it if it contains a string the user would not want to
publish ([privacy-and-security.md](privacy-and-security.md)).

**Status (2026-12-04).** Written and verified in
`kyubi-core::device_name`: DN-1 to DN-8 (ledger entry "Device-name
generator"). Called since 2026-12-07 by the account manager's rename
dialog: `kyubi_matrix::account::device` draws the two indices from the
OS generator (the low bits of a v4 UUID) for `generate`, and runs every
name through `check_typed` before `rename_device`, with the avoid list
in the order the MXID's localpart, the server name, the host name, the
OS user name ([TODO.md](../TODO.md), the device-rename item, for what is
left). The two word lists were written for kyubi by the agent that
proved the component and wait for the owner's review by hand
([TODO.md](../TODO.md)); the copy to review is
`crates/kyubi-matrix/tests/golden/device-name-words.txt`, which a test
holds the code's tables to. DN-9 to DN-13, whether a typed name is sent
at all, are specified and proved since 2026-12-12 and not asked yet ("A
typed name: whether it is sent", below).

**Exec data structure.** Two word lists in `kyubi-core::device_name`,
each a table of 256 string literals by position (`first_word(i)`,
`second_word(j)`; the earlier sketch's constant arrays of byte strings
became tables, which Verus reads literal by literal),
`pub fn generate(i: u16, j: u16) -> String`, and
`pub fn check_typed(name: &str, avoid: &[String]) -> Verdict`. The shell
draws the indices from the OS random number generator, and collects the
`avoid` list locally (the MXID localpart, the server name, the OS host
name and the OS user name). The output format and the word lists are
owned by [privacy-and-security.md](privacy-and-security.md), which
proposes `<word>-<word>` from two fixed lists of 256 lowercase ASCII
words, at most 64 bytes, with no `kyubi-` prefix, because a prefix would
put kyubi's name on the wire. The lists as written hold words of 3 to 9
letters, so a name has 7 to 19 bytes.

**Spec model.** `spec_language(name)` holds for every `f + "-" + s` with
`f` in the first list and `s` in the second.
`spec_contains_folded(name, s)` holds when `s` occurs in `name`, both as
UTF-8 bytes, with ASCII letters compared case-insensitively: a byte of
`A` to `Z` is compared as its small letter and every other byte as
itself.

**Properties to prove.**

- DN-1. Language. For all indices, `generate(i, j)@` is in the language.
  Indices out of range are reduced modulo the list length.
- DN-2. Alphabet. Every byte of the output is in `a-z` or is `-`, one
  byte a character. Proved for the word lists themselves, literal by
  literal with `reveal_strlit`, 16 words to a lemma.
- DN-3. Length. The output is at most 64 bytes.
- DN-4. Coverage. Every element of the language is produced by some pair
  of indices.
- DN-5. Totality. `generate` never panics.
- DN-6. Checker exactness. `check_typed` returns `Flagged(k)` exactly
  when the `k`-th string in `avoid` is the first one that is not empty
  and satisfies `contains_folded(name, avoid[k])`, and `Clear` when none
  does. `k` is the string's position in `avoid` as given, counted from
  0, empty strings included in the count; an empty string flags nothing
  (2026-12-04; the sentence read "the `k`-th non-empty string" before,
  which left open whether `k` counted the empty ones).
- DN-7. The checker decides and changes nothing. It returns a verdict,
  never an altered name, so the shell sends either the user's text or
  nothing.
- DN-8. Totality. `check_typed` never panics, on any UTF-8 input and any
  list.

The generator's only inputs are the indices. That it cannot read the
hostname or any account data is a fact about its signature and the
crate's lack of I/O, not a proof.

**A typed name: whether it is sent** (added 2026-12-12, ledger entry
"Device-name generator (whether a typed name is sent)"). `check_typed`
flags a name and decides nothing else. Whether a name is sent at all was
the shell's: `kyubi_matrix::account::device::rename_step` refuses the
empty name itself, sends a flagged name when its caller says the user
confirmed, and sends a name of white space alone ([TODO.md](../TODO.md),
the device-rename item). Specified by the verus-specifier in the
submodule `device_name::typed` and frozen
([D77](architecture.md#decision-records)), and proved against that spec
by the verus-prover the same day without a change to it, so DN-9 to
DN-13 are **proved**; `rename_step` does not ask it yet. The properties
decide what is published as the name of the account's device, so they
are on the high-stakes list
([implementation/verus.md](implementation/verus.md#specifications-that-catch-a-wrong-rule)):
the owner reads the function's top-level `ensures`.

*Sketch (as verified):*

```rust
pub const TYPED_NAME_MAX: usize = 64;
pub enum NameRefusal { Empty, TooLong, Blank, Flagged(usize) }
pub struct NamePermit<'a> { /* private */ }   // name()

pub fn typed_permit<'a>(name: &'a str, avoid: &[String], confirmed: Option<&str>)
    -> (answer: Result<NamePermit<'a>, NameRefusal>);
```

`name` is the text of the rename dialog as typed. `avoid` is
`check_typed`'s list. `confirmed` is the name the user chose to send
although it was flagged, and `None` when there is no such choice. The
permit is a capability token with a private field and no `Clone`, and
the name it holds is what is sent.

- DN-9. The empty name is never sent, confirmed or not: "Kyubi never
  sends an empty name, which would itself be distinctive"
  ([D23](architecture.md#decision-records)).
- DN-10. A name of white space and nothing else is never sent, confirmed
  or not. White space is Unicode's `White_Space` property, which
  `char::is_whitespace` tests: 25 characters in Unicode 18.0. One other
  character in the name and this rule does not refuse it.
- DN-11. A name of more than 64 bytes of UTF-8 is never sent, confirmed
  or not. A name within the bound has at most 64 characters, whatever
  they are.
- DN-12. A flagged name needs the user's confirmation of that very name.
  A name that some entry of `avoid` flags (DN-6) is refused, with the
  position of the first entry that flags it, unless `confirmed` is the
  name itself, character for character. A confirmation of another name
  counts for nothing. No confirmation sends a name DN-9 to DN-11 refuse,
  and a name no entry flags needs none.
- DN-13. The permit, the order, totality. Every name that none of the
  four rules refuses gets the permit, and the permit holds the name as
  typed: nothing is trimmed, folded or put in its place (DN-7). Of the
  refusals the first that applies is answered, in the order `Empty`,
  `TooLong`, `Blank`, `Flagged`. `typed_permit` has no precondition,
  never panics and depends only on its arguments.

Each rule is stated a second time, apart from the specification function
of the contract's last clause (D77). DN-9: the clause that `Empty` is
answered exactly for a name of no characters, and the first case of
`lemma_dn13_cases`. DN-10: the clause for `Blank`, written with vstd's
`is_white_space`, the specification of `char::is_whitespace`, and not
with the rule's own list of ranges; `lemma_dn10_white_space`, that the
two agree on every character, with eleven characters in values; and the
cases of a space, and of a space, an ideographic space and a tab. DN-11:
the clause for `TooLong`, written over the name's UTF-8 encoding with
the number 64; `lemma_dn11_the_bound`, what the bound means in
characters, and that it counts bytes (33 characters outside ASCII are
too long); and the cases of 64 letters, 65 letters and 65 spaces. DN-12:
the clauses for `Flagged` and for a permit, written over `spec_flags`
and the confirmation itself; `lemma_dn12_what_a_confirmation_changes`,
which is relational (a confirmation sends no name that is empty, too
long or blank, and adds exactly the flagged names among the rest); and
`lemma_dn12_which_confirmation`. DN-13: the clause that the permit's
name is the name asked about, and `lemma_dn13_cases`, among them a name
between two spaces that is sent as typed.

**When the shell asks** (DN-9 to DN-13). `rename_step` asks
`typed_permit` once for every rename command, a generated name's too,
with the name the command carries and the avoid list collected then.
`Client::rename_device` is called only with a permit and sends
`permit.name()`. The confirmation is a name, not a yes or no: the text
for which the dialog showed its warning and the user chose to send
anyway. Today the dialog compares that text with the field's itself and
the command carries a yes or no; the comparison moves into the core
([D15](architecture.md#decision-records)), and the command carries the
text. Walked through with a name changed after the warning: a name is
flagged, the user changes a letter and chooses to send anyway; the
confirmation names the old text, so the new name is flagged again with
its own warning and nothing is sent. Walked through with an avoid list
that changes: the OS user name could not be read at the first ask and
can at the second; the confirmed name is asked about with the new list
and is sent, since the confirmation is for the name and not for the
entry that flagged it.

Where the design did not speak, these readings were made on 2026-12-12
for DN-9 to DN-13, for the owner to confirm
([Q261](open-questions.md#for-the-user)). DN-10 and DN-11 are the
specifier's proposals, which TODO.md's item asked for; DN-9 is D23's.

- White space is the `White_Space` property (`PropList.txt` of Unicode
  18.0.0, dated 2026-08-07, read 2026-12-12: U+0009 to U+000D, U+0020,
  U+0085, U+00A0, U+1680, U+2000 to U+200A, U+2028, U+2029, U+202F,
  U+205F, U+3000). An invisible character outside it is not white space:
  a name of a zero-width space (U+200B) or of a byte-order mark (U+FEFF)
  alone is sent.
- The bound is the generator's (DN-3), in bytes of UTF-8. Synapse
  refuses a device name of more than 100 with `M_TOO_LARGE`
  (`MAX_DEVICE_DISPLAY_NAME_LEN` in `synapse/handlers/device.py` at
  commit `d61bdff7a445`, of March 2025, read 2026-12-12; the current
  branch was not read again, and that the 100 are characters is
  inferred). A name of at most 64 bytes is within that limit under
  either count.
- Nothing is trimmed. A name with white space around it is sent with it,
  as DN-7 has the checker change nothing.
- No other character is refused: a control character, a line break
  between two letters, a right-to-left override.
- An over-long name is `TooLong` whatever it holds, a name of 65 spaces
  too.
- A confirmation is for a name, not for the entry that flagged it or for
  the avoid list of that moment. It compares character for character,
  with no folding.
- A generated name is asked about like a typed one. One that an entry of
  the avoid list occurs in, a user name of three letters that is a word
  of the list, is flagged.

**Not proved.** That the words are inoffensive and non-identifying, and
that none of them names kyubi (reviewed by hand); that no two words of a
list are the same, which a test checks; index quality and uniformity of
the distribution; that the `avoid` list holds the right strings; that
the checker catches identifying names it was not given (a nickname, a
street) or a listed string written with other letters (case outside
ASCII, another normalization form); that the shell sends this string and
not another; that the homeserver keeps the name, including after OAuth
login ([Q12](open-questions.md#settled-by-a-test-or-prototype)). For
DN-9 to DN-13, which are proved: that `rename_step` asks `typed_permit`,
which it does not yet; that `rename_device` is called only with the
permit and sends `permit.name()`; that the confirmation passed is the
text the dialog showed its warning for, and the avoid list the one
collected for that ask; anything about a character that cannot be seen
and is outside `White_Space`: a name of a zero-width space or of a
byte-order mark alone is sent; anything about a control character, a
line break or a right-to-left override in a name; what a homeserver does
with the name it is sent, whether it accepts one within the bound, trims
it or shows it as typed; and that the white-space set and the bound are
the ones the user wants
([Q261](open-questions.md#for-the-user)).

**Effort.** 100 to 200 exec lines; 300 to 700 proof lines; 1 to 2 weeks.

### 6. Log redactor

**Purpose.** Logs must not carry MXIDs, room IDs, other identifiers or
secrets
([privacy-and-security.md](privacy-and-security.md#logs-and-the-verified-redactor)).
[D22](architecture.md#decision-records) makes every log record a
`tracing` event with a stable event name and typed fields, written as
one JSON Lines object, and requires every value to pass through this
redactor before it reaches the in-memory ring buffer, a file or a
terminal.

What D22 needs from this component (proposed):

- **Every value, one at a time.** The logging layer calls the redactor
  once for each value in a record: each field value and each span field
  value, whatever its recorded type, and the message, in the text form
  the sink would write. It does so before JSON escaping, so the redactor
  sees the raw text and escaping cannot hide an identifier from it.
- **Names are never redacted.** The record's time, level, target, event
  name, span names and field names are not passed. Event and field names
  are written-out string constants that tests pin (D22), so they cannot
  hold an identifier, and redacting them would break `kyubi logs`'s
  outline, which shows them.
- **The outline is unchanged by redaction.** `kyubi logs` shows each
  field's name and type and no value. The type comes from the field's
  recorded kind, not from the redacted text, so a placeholder never
  changes it.
- **The shell rule that follows.** No identifier, secret or message
  content is ever used as an event, field or span name or a target, and
  no name is built at run time. A registry test over every event name
  and field name checks them against component 4's grammars, and review
  checks the rest.

`kyubi-core` has no keyed hash and no randomness, so the redactor is
split, as the [crate map](architecture.md#crate-map) says: the core
finds the spans and substitutes them, and the logging layer computes
each span's tag as a keyed hash under a key generated at startup.

**Exec data structure.**
`pub fn find(input: Vec<u8>, known: &KnownServers) -> Found`, a single
left-to-right scan that at each position takes the leftmost, longest
match and continues after it. `Found` keeps the input and its spans in
private fields and exposes the spans' text and kinds read-only, so the
logging layer can hash them.
`pub fn apply(found: Found, tags: &[Tag]) -> Vec<u8>` replaces each span
with `<kind::tag>` (D36). Because `apply` takes a `Found`, it cannot be
handed spans that `find` did not compute for that input. `Tag::new`
accepts 4 to 16 characters of `[0-9a-f]`. The patterns are the
identifier grammars from component 4 (broad forms, including historical
user IDs and the percent-encoded forms of request paths) and secret
patterns such as `Authorization` header values and `access_token=` query
values, and the known server names. `KnownServers::new(names)` keeps the
admissible names of those the logging layer passes (each account's
homeserver host and the server part of each account's own user ID): a
valid hostname of component 4's grammar that contains a `.`, or a
bracketed IPv6 literal. The categories, the placeholder form and the
secret patterns are owned by
[privacy-and-security.md](privacy-and-security.md) and decided by
[D33](architecture.md#decision-records) (from
[Q25](open-questions.md#for-the-user)).

**Spec model.**
`spec fn next_match(s: Seq<u8>, i: nat) -> Option<(nat, nat, Kind)>`
(leftmost, longest), `spec fn spec_find(s) -> Seq<SpanModel>` defined by
recursion on the scan position, and
`spec fn spec_apply(s, spans, tags)`.

**Properties to prove.**

- LR-1. Span finding. The spans of `find(input)` equal
  `spec_find(input@)`: they are in order, do not overlap, and are
  exactly the leftmost, longest matches.
- LR-2. Coverage. With one tag per span, the output holds `<kind::tag>`
  in place of each span, and no byte of a matched span is copied to the
  output. With the wrong number of tags, `apply` returns a fixed marker
  and none of the input.
- LR-3. Preservation. Bytes outside spans are copied unchanged and in
  order, so redacted logs stay readable.
- LR-4. No residue (required by D33). No substring of `apply`'s output
  is accepted by component 4's parsers, matched by a secret pattern, or
  equal, ASCII case-insensitively and at hostname boundaries, to an
  admissible known server name. This holds only if the placeholder and
  its neighbours cannot combine into a new match, so it constrains the
  placeholder design. *Superseded in part on 2026-12-12 by LR-9:* for an
  event ID and for a room ID without a domain, what the parsers accept
  is every `$` or `!` followed by one or more bytes that are not NUL.
  The owner's answer to Q114 ends the span of such an ID at the first
  space or control byte, so text like `! retrying`, which the room ID
  parser accepts, can now stay in the output. LR-9 says what stays out
  for these two kinds. The rest of this property stands as written: user
  IDs, room aliases, room IDs with a domain, `mxc` URIs, secrets and
  known server names.
- LR-5. Tags. `Tag::new` returns `Ok` exactly for 4 to 16 bytes of
  `[0-9a-f]`, so no tag can itself form an identifier.
- LR-6. Bounded output. The output for one value is at most
  `MAX_VALUE_BYTES` (proposed 16 KiB, the figure earlier drafts gave a
  whole record). Truncation is applied after substitution, so a cut can
  never expose part of a matched span, and a truncated value ends with a
  fixed marker. A record's total size is then bounded by its number of
  values, which its constant field list fixes; that bound is the sink's,
  not proved.
- LR-7. Totality. `find` and `apply` never panic on any bytes, including
  invalid UTF-8.
- LR-8. Known server names. `KnownServers::new` keeps exactly the
  admissible names (a hostname with a `.`, or a bracketed IPv6 literal),
  lowercased. A span of kind `server` starts at `i` and ends at `j`
  exactly when `input[i..j]` equals a kept name ASCII
  case-insensitively; `i` is 0, `input[i-1]` is not a hostname byte
  (`A-Z a-z 0-9 - .`), or a span of another kind ends at `i`; and `j` is
  the input's length, `input[j]` is not a hostname byte, or a match of
  another kind or another kept name starts at `j` (D36); among the
  matches at `i` the leftmost, longest rule of LR-1 applies across every
  kind. With no kept name, `find`'s spans are those of the other kinds
  alone.
- LR-9. Where an opaque ID's span ends (added 2026-12-12 for the owner's
  answer to [Q114](open-questions.md#for-the-user),
  [D78](architecture.md#decision-records); it supersedes LR-4 in part,
  and the reading of 2026-11-30 that such a span reaches to the next
  NUL; specified by the verus-specifier and frozen, ledger entry "Log
  redactor (where an opaque ID's span ends)"; proved by the verus-prover
  the same day, ledger entry "Log redactor (where an opaque ID's span
  ends), verified"). The answer: "a span of an opaque room or event ID
  ends at the first space or control byte, so `failed! retrying in 5s`
  keeps its text; LR-4 still holds, as each `!x` and `$x` starts a
  span." An opaque ID is an event ID or a room ID without a domain. Its
  span is its sigil and one or more bytes, none of them a space (`0x20`)
  or a control byte (`0x00` to `0x1F`, and `0x7F`), in at most 255
  bytes. Under the leftmost, longest rule of LR-1 such a span starts at
  each `!` and each `$` whose next byte is neither, and it ends before
  the first space or control byte, at the end of the value, or at 255
  bytes. A `!` or a `$` that stands before a space or a control byte, or
  at the end of the value, starts no such span and is copied (LR-3). A
  room ID with a domain keeps component 4's grammar and is a match
  whatever its localpart holds; at a `!` the longer of the two forms is
  the span. For these two kinds, no residue (LR-4) now reads: no
  substring of the output is a room ID with a domain, and none is the
  span of an opaque ID. So in the output every `!` and every `$` is the
  last byte or stands before a space or a control byte. `find` and
  `apply` keep their signatures and their `ensures`; `free_ok` and
  `is_residue`, which those name, are what changed.

Readings fixed by proof (2026-11-30, ledger entry "Log redactor"):

- Kind words are `user`, `room`, `alias`, `event`, `mxc`, `secret` and
  `server`; ties between kinds of equal length go in that order.
  "Component 4's parsers" in LR-4 means the user ID, room ID, alias,
  event ID and `mxc` parsers. `ServerName::parse` is left out, since
  every word is a server name.
- A percent-encoded form is `%40`, `%21`, `%23` or `%24` followed by one
  or more path-segment bytes (visible ASCII except `/ ? & # < > " '`).
  No server name is required, `mxc` has no encoded form, and LR-4 does
  not cover the encoded forms.
- The secret patterns are `access_token=` (exact case) followed by
  visible ASCII except `& # < > " '`, and `authorization` (any case),
  `:`, spaces, then printable ASCII except `<` and `>` to the end of the
  line. The span includes the name. JSON or `Debug` spellings are not
  matched.
- `KnownServers::new` drops a name with a port, so the logging layer
  passes hosts. `matrix:` URIs are not a D33 category and are not
  redacted.
- The markers are `<mismatch>` and `<truncated>`; the cut is at 16,373
  bytes before it moves back (D36).
- A room or event ID span reaches to the next NUL or 255 bytes, so a `!`
  or `$` in ordinary text swallows what follows it
  ([Q114](open-questions.md#for-the-user)).
  *Superseded on 2026-12-12 by LR-9:* the span of an opaque ID ends at
  the first space or control byte.

LR-9 is stated a second time, apart from `opaque_span_ok` and the two
definitions that use it ([D77](architecture.md#decision-records)):

- `lemma_lr9_what_an_opaque_span_is`: the span written out in bytes
  (each above `0x20`, none `0x7F`); a span is an opaque ID of component
  4's grammar; such an ID with no space and no control byte in it is a
  span whole; and ten bytes with what each is.
- `lemma_lr9_where_an_opaque_span_ends`, over the longest match of a
  kind: at a `$`, and at a `!` where no room ID with a domain starts,
  there is a match exactly when the next byte is neither a space nor a
  control byte, and the longest one ends at the first such byte, the end
  of the value or 255 bytes.
- `lemma_lr9_a_room_id_with_a_domain_is_a_match`: what a match of kind
  `room` and of kind `event` is, in cases, and that the longest match at
  a `!` is no shorter than either form.
- `lemma_lr9_spans_in_values`: six short values with their spans
  (`see !abc now`, `$a b`, a `!` before a space, a `$` before a tab, a
  `$` before the two bytes of `é`, and a `0x7F` inside).
- `lemma_lr9_the_text_of_q114_is_kept`: `failed! retrying in 5s` has no
  match at any byte and no span, and `apply` writes it unchanged.
- `lemma_lr9_no_sigil_before_a_visible_byte`: what no residue says of
  the two sigils, over the bytes of the output.
- `lemma_lr9_what_lr4_gives_up`, a relation between LR-4 as it stood and
  LR-9: every residue of LR-9 is text the room ID or the event ID parser
  accepts; the texts those parsers accept that are no residue any more
  are exactly the opaque IDs with a space or a control byte after the
  sigil; and `!`, a space and `r` are one.

Readings made on 2026-12-12 for LR-9 where the answer was silent, for
the owner to confirm ([Q266](open-questions.md#for-the-user)):

- **A room ID with a domain is not changed.** Its localpart may hold a
  space, as a historical user ID's may, so `failed! retrying at 12:30`
  is still one span from the `!` to the `30`: a `!`, a localpart, `:`
  and a server name. The answer names opaque IDs, and cutting this form
  too would be a second relaxation of LR-4. Whether its localpart should
  end at a space as well is the question.
- **Space and control byte, as bytes.** A space is the byte `0x20`. A
  control byte is `0x00` to `0x1F`, or `0x7F`. Every byte from `0x80` up
  belongs to a span: the redactor reads bytes (LR-7), so a no-break
  space or a C1 control written in UTF-8 does not end a span, and
  neither does a letter outside ASCII.
- **Nothing else ends a span.** Punctuation belongs to it: of
  `!important;` the span is the whole word with its `;`, and `$HOME/bin`
  is one span. Only `!` and `$` before a space, a control byte or the
  end of the value stay readable.
- **An opaque ID that holds a space is redacted up to the space.** The
  specification's grammar allows such an ID; the text after the space
  stays in the log. This is the part of LR-4 the answer gives up, and
  `lemma_lr9_what_lr4_gives_up` states it.
- **The other forms are not changed**: the percent-encoded forms, whose
  bytes were visible ASCII already, user IDs, room aliases, `mxc` URIs
  and the secret patterns.

**Not proved.** That the pattern list catches every kind of PII: display
names, room names and message bodies have no pattern and must never be
logged, which is a shell rule enforced by review and tests. That every
log path uses the redactor, including panic messages, the helper's
stderr and third-party crates' log records. That the sink passes every
value of every record and nothing but the constant names bypasses it (a
recording-sink test), and that event and field names are constants (the
pinned-name tests and review). The JSON Lines serialization itself
(EX-5). That the keyed hash hides the identifier (it is outside the
core). Running time (Verus proves termination, not complexity); a
benchmark covers it.

**Effort.** 300 to 500 exec lines; 1,000 to 2,500 proof lines; 3 to 4
weeks, after component 4.

### 7. kyubi-socks

**Purpose.** `kyubi-tor` accepts SOCKS5 connections from kyubi's
per-account HTTP clients on a loopback port and maps each connection's
username and password to that account's isolated arti client
([D5](architecture.md#decision-records),
[D6](architecture.md#decision-records),
[research/tor-privacy.md](research/tor-privacy.md)). Another local
process must not be able to borrow an account's circuits. The subset
accepted: SOCKS version 5, method `X'02'` username/password only,
command `CONNECT` only, address types IPv4, domain name and IPv6. The
message formats are from [RFC 1928][rfc1928] and
[RFC 1929][rfc1929]:

| Message | Fields (bytes) |
|---|---|
| Method selection | `VER` (1, `X'05'`), `NMETHODS` (1), `METHODS` (1 to 255) |
| Username/password request | `VER` (1, `X'01'`), `ULEN` (1), `UNAME` (1 to 255), `PLEN` (1), `PASSWD` (1 to 255) |
| Connect request | `VER` (1), `CMD` (1, `CONNECT` is `X'01'`), `RSV` (1, `X'00'`), `ATYP` (1: `X'01'` IPv4, `X'03'` domain, `X'04'` IPv6), `DST.ADDR` (4, or 1 length octet plus that many, or 16), `DST.PORT` (2, network order) |

**Exec data structure.** A sans-I/O pull parser: the async shell asks
how many bytes the parser needs next, reads exactly that many, and feeds
them in.

*Unchecked sketch:*

```rust
pub struct CredentialMap { entries: Vec<(Vec<u8>, Vec<u8>, AccountSlot)> }   // type invariant
pub struct Handshake { state: State }
pub struct Authorized { account: AccountSlot, host: Target, port: u16 }    // capability token

pub enum Step {
    Need(u16),                     // read exactly this many bytes next
    Reply(Vec<u8>),                // write these bytes, then continue
    Connect(Authorized),           // open the stream through this account's client
    Close(Vec<u8>),                // write these bytes, then close
}

impl Handshake {
    pub fn new() -> Self;
    pub fn feed(&mut self, bytes: &[u8], creds: &mut CredentialMap) -> Step;
}
```

**Spec model.** The handshake views as a state in a small state machine,
plus the sequence of bytes consumed so far. `CredentialMap` views as
`Map<(Seq<u8>, Seq<u8>), AccountSlot>`.

**Properties to prove.**

- SX-1. Declared lengths. Every `Need(n)` asks for a fixed header size
  or a length the peer declared (`NMETHODS`, `ULEN`, `PLEN`, the domain
  length octet), never more. `feed` with a slice of the wrong length
  returns `Close` without reading it.
- SX-2. Bound. A complete handshake consumes at most 1,032 bytes: 257
  for method selection, 513 for authentication, 262 for the request.
- SX-3. Authorisation. `Connect(a)` is returned only if the received
  username and password are an entry of the credential map, and
  `a.account` is that entry's account.
- SX-4. Map construction. `CredentialMap::new(entries)` returns `Ok`
  exactly when usernames are pairwise distinct, accounts are pairwise
  distinct, and every username and password is 1 to 255 bytes. So each
  credential maps to at most one account.
- SX-5. Order. `Connect` happens only after the client offered method
  `X'02'` and the parser replied with authentication status `X'00'`. If
  `X'02'` is not offered the reply is `X'05' X'FF'` and the connection
  closes. There is no path through method `X'00'` (no authentication).
- SX-6. Rejections. A command other than `CONNECT` closes with reply
  code `X'07'`; an address type other than `X'01'`, `X'03'` or `X'04'`
  closes with `X'08'`; a wrong version or a non-zero `RSV` closes;
  failed authentication closes with a non-zero status, as RFC 1929
  requires.
- SX-7. Target fidelity. The target host is the `DST.ADDR` bytes
  unchanged (a domain name is never resolved locally, keeping DNS at the
  proxy as [D6](architecture.md#decision-records) requires), and the
  port is the big-endian value of `DST.PORT`.
- SX-8. Totality and termination. `feed` never panics, and every
  handshake ends in `Connect` or `Close` within a fixed number of steps.

Credential comparison is written to touch every byte regardless of where
a mismatch occurs. Verus proves the comparison's result, not its timing.

- SX-9. Destination pin (2026-12-01). A slot registered as
  per-destination has at most one pinned host. `Connect(a)` is returned
  for such a slot only if the slot has no pin or its pin is `a.host`,
  and it pins the slot to `a.host`. A request that would end on a
  per-destination slot pinned to another host closes with reply code
  `X'02'`, and nothing else is refused that way. Two hosts are the same
  when their address types and bytes are the same; a domain name is
  compared as bytes, without case folding, and the port is not part of
  the pin. No `feed` changes or removes an existing pin, pins a slot of
  another kind, or changes the registered credentials. `insert` leaves
  every pin alone and starts its slot unpinned; `remove` clears the pin
  of the slot it removes and no other.
- SX-10. Map edits (2026-12-01). `insert(credential)` returns `Ok`
  exactly when SX-4's conditions hold for the map with the credential
  added; the map then holds it too, unpinned, and is otherwise
  unchanged. `remove(slot)` removes exactly the credential of that slot
  and says whether there was one.
- SX-11. Outcome reply (2026-12-01). `connect_reply(outcome)` is the
  ten-byte reply of RFC 1928, section 6: `VER` 5, the reply code, `RSV`
  0, `ATYP` `X'01'`, and a zero bound address and port. The code is
  `X'00'` for an open stream, `X'04'` for an unreachable host, and
  `X'01'` for any other failure.

Readings fixed by proof (2026-12-01, ledger entry "kyubi-socks", which
proves SX-1 to SX-11):

- `feed` takes `&mut CredentialMap`, because the `feed` that returns
  `Connect` writes the pin. `Handshake::need()` says how many bytes the
  next `feed` takes; IPv4 and IPv6 addresses are read with their port,
  and a domain name before its port. A wrong-length slice, or a `feed`
  after the end, closes with no bytes.
- Rejected method selection replies `05 FF`; every failed subnegotiation
  replies `01 01`; a request is rejected by its first bad field in wire
  order (`VER` and `RSV` with `X'01'`, `CMD` with `X'07'`, `ATYP` with
  `X'08'`), and an empty domain name with `X'01'`. Credentials are
  checked at the password and again at the end of the request, so a pair
  removed in between gets `X'01'`.
- A slot is `{ id: u64, kind }`, and slot IDs are pairwise distinct;
  passwords may repeat. The helper's `add_client` message carries the
  slot's kind, one to one with `SlotKind`, since 2026-12-01
  ([privacy-and-security.md](privacy-and-security.md#the-kyubi-tor-helper)).

**Not proved.** Timing side channels; that the listener binds only to
loopback; the async I/O and `copy_bidirectional` in `kyubi-tor`; arti's
isolation between `isolated_client` handles; the randomness of the
credentials; that `kyubi-net` uses the right credentials for each
account; the helper's stdout protocol.

**Effort.** 200 to 300 exec lines (the research estimate for the parser
is about 200, [research/tor-privacy.md](research/tor-privacy.md)); 600
to 1,500 proof lines; 2 to 3 weeks.

### 8. Gate evaluation

**Purpose.** A feature module is active for a context only when four
checks pass, in order: *build*, *flag*, *server* and *room*
([glossary](architecture.md#glossary),
[D10](architecture.md#decision-records)). A module declares its gate as
data; `kyubi-core::gate` evaluates it. The gate's data model, the tier
order and the reasons are owned by
[features-and-mscs.md](features-and-mscs.md#the-gate). Specified and
verified 2026-12-03 for milestone M6 (ledger entry "Gate evaluation");
no shell code calls it yet.

*Sketch (as verified):*

```rust
pub struct SpecVersion { pub major: u64, pub minor: u64 }
pub enum TransportNeeds { HttpOnly, MediaOutsideHttp, Webview }
pub enum ServerRequirement {
    ClientOnly { stable_since: Option<SpecVersion> },
    Tiered { version: Option<SpecVersion>, stable_flag: Option<String>,
             unstable_flag: Option<String> },
}
pub enum RoomFeature { ExtensibleEvents, PrivilegedCreators }
pub enum RoomPredicate { CanSend(String), CanSendState(String), RoomVersionFeature(RoomFeature),
                         IsSpace, Encrypted, All(Vec<RoomPredicate>), Any(Vec<RoomPredicate>) }
pub struct CoreGate { pub server: ServerRequirement, pub capability: Option<String>,
                      pub transport: TransportNeeds, pub room: Option<RoomPredicate> }

pub struct AdvertisedFlag { pub name: String, pub enabled: bool }
pub struct Capability { pub key: String, pub enabled: bool }
pub struct ServerFacts { pub versions: Vec<SpecVersion>, pub unstable_features: Vec<AdvertisedFlag>,
                         pub capabilities: Vec<Capability>, pub policy: NetworkPolicy }
pub struct SendLevel { pub event_type: String, pub state: bool, pub level: i64 }
pub struct RoomFacts { pub creators_unlimited: bool, pub is_creator: bool, pub power: i64,
                       pub levels: Vec<SendLevel>, pub extensible_events: bool,
                       pub encrypted: bool, pub is_space: bool }

pub enum ServerTier { Spec, StableFlag, Unstable, Unsupported }
pub enum GateReason { Flag, NetworkPolicy, Server, Capability, Room, Active(ServerTier) }
pub struct Resolution { pub active: bool, pub tier: ServerTier, pub reason: GateReason }
pub enum NameSet { Stable, Unstable }
pub struct IdentifierUse { pub receives: bool, pub sends: Option<NameSet>,
                           pub migrates_unstable: bool }

pub fn resolve(gate: &CoreGate, flag: bool, server: &ServerFacts, room: Option<&RoomFacts>)
    -> (r: Resolution)
    ensures r == spec_resolve(*gate, flag, *server, room);
pub fn identifier_use(resolution: Resolution) -> (r: IdentifierUse)
    ensures r == spec_identifier_use(resolution);

// The wiring around an evaluation (`gate::wiring`, GT-8 to GT-13).
pub enum FlagRead { Value(bool), NotBoolean, Unresolved }
pub fn flag_value(read: FlagRead) -> (on: bool)
    ensures on == (read == FlagRead::Value(true));
pub struct Arrivals { pub server: bool, pub room: bool, pub settings: bool }
pub fn room_ready(arrived: Arrivals) -> (ready: bool)
    ensures ready == (arrived.server && arrived.room && arrived.settings);
pub struct SettingsMemo { /* the generation of the last lookup that answered */ }
impl SettingsMemo {
    pub fn unasked() -> (memo: Self) ensures memo@ is None;
    pub fn lookup_due(&self, same_inputs: bool, generation: u64) -> (due: bool)
        ensures due == !(self@ == Some(generation) && same_inputs);
    pub fn after_lookup(&mut self, answered: bool, generation: u64)
        ensures final(self)@ == if answered { Some(generation) } else { old(self)@ };
}
pub enum GateScope { Account, Room }
pub struct GateChange { pub start_services: bool, pub stop_services: bool, pub notify: bool }
pub fn gate_change(scope: GateScope, before: Option<Resolution>, now: Resolution,
                   has_services: bool) -> (change: GateChange);
pub struct ReadyStep { pub ready: bool, pub run_hooks: bool }
pub fn ready_step(ready: bool, resolved: bool, syncing: bool) -> (step: ReadyStep)
    ensures step.run_hooks == (!ready && resolved && syncing), step.ready == (ready || step.run_hooks);
pub enum SyncPhase { Starting, Syncing, Offline, Error, TokenRejected, Stopped }
pub fn refresh_due(last: SyncPhase, now: SyncPhase) -> (due: bool)
    ensures due == (now is Syncing && (last is Offline || last is Error));
```

`CoreGate` is the module's declared `Gate` converted to core types, and
holds what `resolve` reads: the server requirement, an optional
`/capabilities` key, the transport needs and an optional
`RoomPredicate`, which is data, not a function. The module's maturity
decides only the default of its flag, and its egress needs are put to
`kyubi-core::egress`, so neither is in `CoreGate`. `ServerFacts` holds
the account's advertised versions, its `unstable_features` entries and
its capabilities as the server gives them, and its network policy
(`kyubi-core::egress`'s `NetworkPolicy`). `RoomFacts` holds what a
predicate reads: whether the room's version gives creators unlimited
power and whether it uses extensible events, whether the user is a
creator, the user's power level, the levels the room requires for the
event types the module sends, the encryption state and whether the room
is a space. `flag` is the resolved value of `features.<id>` for the
context, from component 2. The build check happened at compile time:
only linked modules are evaluated. `room` is `None` for an account
context, where the room check is not made.

**Properties.**

- GT-1. Conjunction. `r.active` holds exactly when the flag is on, the
  module's transport is allowed by the account's network policy
  (`transport_allowed`, owned by features-and-mscs.md), the server tier
  is not `Unsupported`, the capability, if the module names one, is not
  advertised as disabled, and, for a room context of a module with a
  room predicate, the predicate holds. A capability that is not listed
  is not disabled. Where a key is listed more than once, one entry that
  says disabled is enough.
- GT-2. Tier. The tier is `Spec` if the advertised versions contain a
  version at or after the required one: the same major version and no
  earlier a minor one, or a later major version. Otherwise it is
  `StableFlag` if the stable flag is advertised as `true`; otherwise
  `Unstable` if the unstable flag is advertised as `true` or the module
  is client-only; otherwise `Unsupported`. A flag advertised as `false`
  counts as absent, and where a name is listed more than once, one entry
  that says `true` is enough. For a client-only module the required
  version is the one its types are stable in, if there is one, so such a
  module is at `Spec` or at `Unstable` and never at the other two. The
  tier is the server's, whatever the other checks say.
- GT-3. Network policy. A module whose transport is not `HttpOnly` is
  never active for an account whose network policy is `tor` or
  `tor-external`, and `transport_allowed` refuses nothing else.
- GT-4. Reason. `r.reason` names the first check that failed, in the
  order of the flowchart in features-and-mscs.md (flag, network policy,
  server, capability, room), or the tier when the module is active:
  `r.active` holds exactly when the reason is `Active(r.tier)`.
- GT-5. Determinism and totality. The result is a function of its
  inputs, independent of the order of the entries in the versions, in
  `unstable_features` and in the capabilities, and of an entry being
  listed twice, and `resolve` never panics.
- GT-6. Room predicates. `RoomPredicate` evaluates over `RoomFacts`
  alone. `CanSend(t)` and `CanSendState(t)` hold for a creator of a room
  whose version gives creators unlimited power (version 12, MSC4289),
  who is above every level
  ([features-and-mscs.md](features-and-mscs.md#room-version-12-consequences)).
  For anyone else they hold exactly when the facts list a level for
  sending `t` as a message event or as a state event, and the user's
  power level reaches every level listed for it; a type with no listed
  level cannot be sent. `IsSpace`, `Encrypted` and `RoomVersionFeature`
  read the matching fact; `All` and `Any` are conjunction and
  disjunction, and an empty `All` holds while an empty `Any` does not.
- GT-7. Identifiers from the tier. `identifier_use` gives the identifier
  set the module sends: the stable one for `Spec` and `StableFlag`, the
  unstable one for `Unstable`, and none when the module is inactive or
  the tier is `Unsupported`. The account-data rule follows the same
  [table](features-and-mscs.md#how-the-tier-selects-identifiers): both
  names are read whenever the module receives, the written name is the
  sent one, unstable data is migrated only where the stable name is
  written, and no answer asks for the unstable copy to be deleted.
- GT-8. An unread flag is off (added 2026-12-04, as are GT-9 to GT-13,
  for the decisions the M6 shell made around the gate). `flag_value`
  answers `true` exactly for `FlagRead::Value(true)`: the setting
  resolved, and to the boolean `true`. A value that is not a boolean and
  a read that resolved nothing are off, so with GT-1 no module is active
  on the strength of a default or of another scope's value.
- GT-9. A room waits for all three. `room_ready` holds exactly when the
  account's server facts, the room's facts and the room's resolved
  room-scope settings have all arrived
  ([D54](architecture.md#decision-records)). Until then the room keeps
  the resolutions it had, which for a new room is none.
- GT-10. A lookup after every change, and none repeated. A room watch
  keeps a `SettingsMemo`, the settings generation of its last lookup
  that answered. `lookup_due(same_inputs, generation)` holds exactly
  when no lookup has answered, or the room's inputs differ from that
  lookup's, or the generation does. `after_lookup` remembers an answered
  lookup by its generation and leaves the memo as it was after one that
  did not answer, which therefore stays due and is made again.
- GT-11. Services follow the account-level resolution. `gate_change`
  compares a module's earlier resolution for a context with the new one.
  The `on_gate_changed` hook is called exactly when they differ, a first
  resolution included. At account scope a module that has services has
  them started exactly on a change to active and stopped exactly on a
  change from active, never both, so they run exactly while its
  account-level resolution is active. A room's resolution, and a module
  without services, start and stop nothing.
- GT-12. Ready once. `ready_step` runs the modules' `on_ready` hooks
  exactly when they have not run, the account has its first
  account-level resolution and its sync is running; the account is ready
  from then on, so no later step runs them again.
- GT-13. Facts are read again on a recovery. `refresh_due(last, now)`
  holds exactly when `now` is `Syncing` and `last` is `Offline` or
  `Error`
  ([features-and-mscs.md](features-and-mscs.md#when-the-gate-is-re-evaluated)).
  A first start, a rejected token and a shutdown ask for nothing.

Where this section and features-and-mscs.md said different things, they
were reconciled on 2026-12-03 as follows. features-and-mscs.md gives
`ClientOnly` a `stable_since` version, which this section did not
mention: GT-2 now covers it. It lists the join rule and the room version
among `RoomFacts`; no predicate reads either, so `RoomFacts` holds the
two properties of the version that predicates read and no join rule,
until a predicate needs one. Its `Tiered` names the version field
`spec`, a Verus keyword; the core's field is `version`. Neither document
said what an entry listed twice counts as, what "can send" is for a type
with no listed level, or what the tier is when an earlier check failed;
GT-1, GT-2 and GT-6 now say.

**Not proved.** That `ServerFacts` and `RoomFacts` match what the server
and the room state say, and are refreshed when they change; that the
shell lists a level for every event type a predicate names, with the
default the room's power levels give a type they do not list, and
reports a creator as one; that the composed event filter and the
renderer registry follow the active set; that a module sends and writes
only under the names `identifier_use` gives; the Cargo feature that
decides the build check; the default of a module's flag. For GT-8 to
GT-13 (wired 2026-12-04; `kyubi-ui`'s feature tests and `kyubi-matrix`'s
mock-server tests exercise the paths, which is tested, not verified):
that the shell reports a flag's read truthfully, a failed or missing
read as `Unresolved`, and passes `flag_value`'s answer to `resolve`;
that it asks `room_ready` before it evaluates a room and evaluates
nothing it refuses; that a room watch computes `same_inputs` against the
inputs of its last answered lookup, replaces those inputs exactly when
it records an answer, and asks the store exactly when `lookup_due` says
so; that the feature state passes `Account` for the account-level list
and `Room` for a room's, starts and stops services and calls the hook as
`gate_change` says, and keeps `ready_step`'s `ready` between calls; that
the actor asks for the facts when `refresh_due` says so, for every step
of its state. The `SyncPhase` of a state is the core's since 2026-12-05
(`account_state::sync_phase`, AS-7).

**Effort.** Measured, not estimated: the ledger entry gives it.

### 9. Sending-account checks

**Purpose.** Two decisions keep an account from acting in another
account's name. Receipts and typing notices go only from the focused
panel's account ([D11](architecture.md#decision-records)), under the
conditions in [ui-and-keyboard.md](ui-and-keyboard.md#focus-rules). A
message, reply, edit or reaction goes only through the account bound to
its context, under the send-as check in
[accounts-and-crypto.md](accounts-and-crypto.md#never-sending-from-the-wrong-account).
Both answers authorize an effect, so both are capability tokens.
Specified and verified 2026-12-04 for milestone M6, in
`kyubi-core::send` (ledger entry "Sending-account checks").
`receipt_permit` is called since 2026-12-05: `kyubi-ui`'s
`workspace/receipts.rs` asks it after every change of focus, rows,
window activation or draft, and the actor's
`kyubi_matrix::account::receipts` takes the permit by value and is the
only caller of `Timeline::mark_as_read` and `Room::typing_notice` for
automatic sending. `send_check` is called since 2026-12-05 by the
actor's `kyubi_matrix::account::send_as` for the timeline panel's
message, reply and reaction, whose send functions take the permit by
value; the thread panel's and the polls' sends do not ask it yet
(TODO.md, "Wire the send-as check into every send path"). SA-9 to SA-12
were added on 2026-12-05 (ledger entry "Sending-account checks and the
room list (the shell's decisions)") for what the actor decided around
the two checks, and the actor asks them: `send_as` goes through
`SendSession::check`, and `receipts` asks `receipt_public` and
`typing_step`. SA-13 and SA-14 followed the same day (ledger entry
"Sending-account checks (when a permit is asked)") for when `kyubi-ui`
asks: `workspace/receipts.rs` reports the focus to `ReceiptWatch::step`
and does what it answers. SA-15 was added on 2026-12-06 (ledger entry
"Space hierarchy paging (a browser's rows) and the send that waits") for
which send a panel holds behind its confirmation, a choice the M6 shell
work had made in `kyubi-ui`. It changed on 2026-12-07 for the owner's
[D70](architecture.md#decision-records): a send that arrives while one
waits is refused, where it took the waiting send's place before (ledger
entry "Sending-account checks (a send that arrives while one waits is
refused)"). No shell code asks `hold_send` yet ([TODO.md](../TODO.md)).

*Sketch (as verified):*

```rust
pub enum ReceiptKind { Read, Typing }
pub struct PanelContext { pub account: AcctRef, pub room: u64, pub thread: Option<u64> }
pub struct FocusFacts { pub panel: Option<PanelContext>, pub composer_focused: bool,
                        pub draft_nonempty: bool, pub at_tail: bool, pub window_active: bool }
pub struct ReceiptPermit { context: PanelContext, kind: ReceiptKind, .. }   // token

pub fn receipt_permit(focus: FocusFacts, asked: PanelContext, kind: ReceiptKind)
    -> (permit: Option<ReceiptPermit>)
    ensures permit is Some <==> spec_receipt_allowed(focus, asked, kind);

pub struct SendContext { pub account: AcctId, pub room: u64 }
pub struct SendFacts { pub account: AcctId, pub room: u64, pub relation: Option<SendContext>,
                       pub confirmed_for: Option<AcctId> }
pub enum ConfirmSend { Never, FirstInSession, Always }
pub enum Refusal { NotOwnAccount, NotJoined, CrossContext }
pub struct SendPermit { account: AcctId, room: u64, .. }                    // token
pub enum SendAnswer { Permit(SendPermit), NeedsConfirmation, Refused(Refusal) }

pub fn send_check(cmd: SendFacts, actor: AcctId, joined: bool,
                  confirm: ConfirmSend, confirmed_this_session: bool) -> (answer: SendAnswer)
    ensures answer@ == spec_send(cmd, actor, joined, confirm, confirmed_this_session);

pub enum PrivacyRead { Value(bool), Failed, Absent }
pub struct TypingStep { pub stop: bool, pub start: bool }
pub fn receipt_public(read: PrivacyRead) -> (public: bool)
    ensures public <==> read == PrivacyRead::Value(true);
pub fn typing_step(on: Option<u64>, permit: &ReceiptPermit, read: PrivacyRead) -> (step: TypingStep)
    ensures step == spec_typing_step(on, permit@, read);

pub enum ConfirmRead { Value(ConfirmSend), Failed, Absent }
pub struct SendSession { confirmed: bool }                                   // private field
impl SendSession {
    pub fn unconfirmed() -> (session: SendSession) ensures !session@;
    pub fn check(&mut self, cmd: SendFacts, actor: AcctId, joined: bool, read: ConfirmRead)
        -> (answer: SendAnswer)
        ensures answer@ == spec_session_send(cmd, actor, joined, read, old(self)@),
                final(self)@ == spec_confirmed_after(old(self)@, cmd, answer@);
}
```

`Refusal` gained `SettingUnread` with them, which only
`SendSession::check` answers with.

```rust
pub struct ReadMark { pub context: PanelContext, pub newest: Option<u64> }
pub struct TypingOn { pub account: AcctRef, pub room: u64 }
pub struct ReceiptAsks { pub read: Option<ReceiptPermit>, pub stop_typing: Option<AcctRef>,
                         pub typing: Option<ReceiptPermit> }
pub struct ReceiptWatch { read: Option<ReadMark>, typing: Option<TypingOn> }   // private fields
impl ReceiptWatch {
    pub fn idle() -> (watch: ReceiptWatch);
    pub fn step(&mut self, focus: FocusFacts, newest: Option<u64>, draft_changed: bool)
        -> (asks: ReceiptAsks)
        ensures final(self)@ == spec_watch_step(old(self)@, focus, newest, draft_changed).watch;
    pub fn read_not_taken(&mut self);
    pub fn typing_not_taken(&mut self);
}

// Added 2026-12-06 (SA-15); changed 2026-12-07 (D70), as verified.
pub struct Held<T> { pub waits: T, pub refused: Option<T> }
pub fn hold_send<T>(waiting: Option<T>, arriving: T) -> (held: Held<T>)
    ensures held == spec_hold_send(waiting, arriving),
            waiting matches Some(first) ==> held.waits == first && held.refused == Some(arriving),
            waiting is None ==> held.waits == arriving && held.refused is None;
```

Each function takes the names its caller holds. `kyubi-ui` asks
`receipt_permit`, so a `PanelContext` names its account as the layout
interns it (`AcctRef`) and its room and thread as the interned keys the
views hold; `thread` is the thread a thread panel shows and `None` for a
panel on the room's main timeline
([D61](architecture.md#decision-records)). An account's actor asks
`send_check`, so a `SendContext` names its account by the number of its
`acct-id`, as the key pool does (`key_pool::AcctId`), and its room by
the actor's interned key. Nothing here holds a Matrix identifier.

`FocusFacts` holds the focused panel's context, or none when no panel
has focus or its context is not one account and one room (a navigator, a
view that spans accounts), and four flags: whether that panel's composer
has focus, whether its draft is not empty, whether its timeline is at
its tail, and whether the window is active. `SendFacts` holds the
command's `acct-id` and room, for a relation the context of its target
event, and the account the user's confirmation named when the command
carries one. `ConfirmSend` is the resolved `composer.confirm_send`.

**Properties.**

- SA-1. Focused account only. A `ReceiptPermit` is returned exactly when
  `spec_receipt_allowed` holds, which requires that the request name the
  focused panel's context: its account, its room and, by D61, its
  thread, or the main timeline. The permit names that context and the
  kind asked for. A focused panel without one account and room gets
  none. So while a thread panel has focus, no read receipt is allowed
  for the room's main timeline or for another thread, and while a panel
  on the main timeline has focus, none for any thread. A typing notice
  is the room's on the wire; its permit still names the whole context of
  the panel whose composer is typed in (`spec_names`, the one place that
  says what a request must name).
- SA-2. Conditions. A typing permit is returned exactly when that
  panel's composer has focus with a non-empty draft. A read-receipt
  permit is returned exactly when its timeline is at its tail and the
  window is active. `spec_condition` states these as ui-and-keyboard.md
  defines them, over the four flags.
- SA-3. One account. For any focus state, at most one context, and so at
  most one account, can receive a `ReceiptPermit`, whatever the kinds
  asked for.
- SA-4. Binding. The answer is a `SendPermit` exactly when the command's
  `acct-id` is the actor's own, that account is joined to the room, any
  relation passes SA-5, and no confirmation is due under SA-6. The
  permit names that account and room.
- SA-5. No cross-context relation. For a reply, quote, edit or reaction,
  the answer is `Refused` when the target event's context is not the
  command's (account, room).
- SA-6. Confirmation. With `confirm_send` set to `always`, or to
  `first-in-session` before the session's first confirmation, the answer
  is `NeedsConfirmation` unless the command carries the user's
  confirmation for that account; a confirmation that names another
  account counts for nothing. A refusal comes first: a command that SA-4
  or SA-5 refuses is refused whatever it carries, so the user is never
  asked to confirm a send that would be refused. The order of the
  refusals is the wrong account, then the room not joined, then the
  relation.
- SA-7. Tokens. Both permits satisfy type invariants recording the facts
  above, have private fields, no public constructor and no `Clone`, and
  are consumed by value by the actor's send path. (Unforgeability is
  Rust privacy, as for KS-26.) Each permit holds, as ghost state, the
  facts it was issued under: a `ReceiptPermit`'s invariant is that
  `spec_receipt_allowed` held of its context and kind in that focus
  state, and a `SendPermit`'s that `spec_send` answered with its
  (account, room).
- SA-8. Totality and determinism. Both functions have no precondition,
  never panic, and their answers depend only on their inputs. The same
  holds of the functions of SA-9 to SA-12.
- SA-9. Unread privacy settings (added 2026-12-05). What reading
  `privacy.receipts.public` or `privacy.typing.send` for a room gave is
  a `PrivacyRead`: the value, a read that failed (nothing answered, or
  the value is no boolean), or no settings at all (an actor started
  without a settings route). The setting counts as on only for the value
  `true`. So `receipt_public` answers a public receipt exactly then, and
  every other outcome gives the private receipt.
- SA-10. The typing notice follows its permit (added 2026-12-05).
  `typing_step` takes the room the account's typing notice is on in, or
  none, a `ReceiptPermit` by reference, and what reading
  `privacy.typing.send` for the permit's room gave. It turns a notice on
  exactly when the permit is a typing permit and the setting counts as
  on (SA-9), and then in the permit's room. It ends the notice that is
  on unless that is the one turned on again: it is in another room, or
  no notice is turned on. So an account has at most one typing notice
  on, none is turned on without a typing permit, and none stays on once
  the setting is off or cannot be read.
- SA-11. An unread `composer.confirm_send` (added 2026-12-05).
  `SendSession::check` is the send-as check over what reading the
  setting for the command's room gave, a `ConfirmRead`. With a value it
  answers as `send_check` does for that value (SA-4 to SA-6). An actor
  without settings goes by `never`, the default the setting is
  registered with. When the read failed it permits nothing and asks for
  no confirmation: a command SA-4 or SA-5 refuses keeps that refusal, in
  their order, and every other command is refused with `SettingUnread`.
- SA-12. The session's confirmation (added 2026-12-05). A `SendSession`
  holds whether the session has confirmed a send, starts unconfirmed and
  has a private field. After a check it counts as confirmed exactly when
  it did before, or the answer is a permit for a command that carried
  the user's confirmation for its own account. A refused command, one
  that still needs its confirmation and one that carried none change
  nothing, and nothing takes a confirmation back. So under
  `first-in-session` the user is asked until a confirmed send is
  permitted, and not again in that session.
- SA-13. A read receipt is asked once (added 2026-12-05). A window keeps
  one `ReceiptWatch`, which notes what the last read receipt was handed
  out for: a panel's context and its newest row. `step` takes the focus
  state, the focused panel's newest row and whether its draft changed
  since the last step. It hands out a read permit exactly when one is
  issued for the focused panel (SA-1, SA-2) and that panel's context
  with that newest row is not what the watch notes. While none is issued
  the watch notes nothing. So a step that repeats the last one's focus
  and newest row asks for no second receipt, and a new row, a refocus
  and a reactivation each ask again.
- SA-14. No typing notice outlives its permit (added 2026-12-05). The
  watch also notes the account and room whose typing notice is on.
  `step` hands out a typing permit exactly when one is issued (SA-2) and
  the focused draft changed. It names the account whose notice is on, to
  end it, exactly when no typing permit is issued for that account and
  room under the step's focus: the draft is empty, the composer lost
  focus, or another panel has it. The notice is ended before the new
  permit is handed over. So after every step the notice the watch notes
  as on, if any, is one a typing permit is issued for, and at most one
  is on in a window. `read_not_taken` and `typing_not_taken` drop what a
  step noted when the account's actor did not take the permit.
- SA-15. One send waits, and it stays (added 2026-12-06; changed
  2026-12-07, [D70](architecture.md#decision-records)). A panel holds at
  most one send behind the confirmation `composer.confirm_send` asks for
  (SA-6). `hold_send` takes the send that waits there already, if one
  does, and a send that arrives and has to wait. While one waits, it
  stays the one that waits, and the send that arrives is handed back as
  refused: the panel does not hold it and never sends it, and says why
  in its status line. So the confirmation the user is reading never
  changes under them, and answering it confirms or cancels the send it
  names and no other. With none waiting, the send that arrives waits and
  nothing is refused. A send is refused exactly while another waits, and
  every send given comes back, as the one that waits or as the one
  refused. Over any run of sends that arrive with none answered, the
  send that waited at the beginning still waits at the end (the first of
  the run, when none waited), and every later one was refused when it
  arrived. The sends are the shell's own values, which the function does
  not read. Until 2026-12-07 the send that arrived took the place and
  the one that waited was handed back as cancelled.

Readings fixed by proof (2026-12-05, ledger entry "Sending-account
checks and the room list (the shell's decisions)"), each for the owner
to confirm. The first three were the M6 shell task's, written in
`kyubi-matrix`, and are the core's now:

- A privacy setting that cannot be read takes its safe end, and so does
  one that an actor without a settings route never reads: private
  receipts and no typing notices.
- `composer.confirm_send` differs: an actor without settings sends
  without a confirmation, since `never` is the registered default, while
  a read that failed refuses the send. The first is the permissive end
  of the setting. It is what lets an actor that was started without
  settings send at all, which only tests do today.
- The session counts as confirmed when the confirmed command gets its
  permit, before the message is queued or sent. A confirmed send that
  then fails still counts.
- A command that would be refused anyway gets that reason, and not
  `SettingUnread`, when the setting cannot be read. The shell used to
  read the setting first and report the unread setting.
- A notice in the same room is turned on again without being ended
  first, as the shell did.
- A read permit the account's actor did not take leaves nothing noted,
  where the shell kept what it had noted before. Both ask again at the
  next step.
- Whether the focused panel's draft changed is one flag that `kyubi-ui`
  reports, from the panel whose composer changed and the panel that has
  focus.

A reading of 2026-12-06 (run F8), which the owner has since replaced
(SA-15). The shell let a send that arrived take the place of the one
that waited and dropped that one without a word, so a reply that waited
lost its target. The core kept the replacement and handed the replaced
send back as cancelled. The owner answered
[Q154](open-questions.md#for-the-user) the same day: the send that
arrives is refused ([D70](architecture.md#decision-records)), which is
SA-15 as specified on 2026-12-07.

Readings made on 2026-12-07 with D70's change of SA-15, for the owner to
confirm. The refused send is handed back and not dropped, so the panel
can leave it as it was before the user tried to send it: its draft stays
in the composer and a reply keeps its target, as after a send that
failed. D70 says only that it is refused with a reason in the status
line. The function says nothing of who sent which send: a second send
from the same composer and a module's send (a poll vote) that arrives
while a reply waits are refused alike. A send that arrives after the
waiting one was answered is held, since the panel then passes none as
waiting.

**Not proved.** That `kyubi-ui` reports the focus, draft and tail state
truthfully, and hands a receipt permit to the actor of the account it
names; that the actor sends a threaded receipt only for the thread its
permit names, and reaches the SDK's receipt and typing calls from
nowhere else; that the actor's send path is the only route to
matrix-sdk's send queue; membership truth, which the room's homeserver
reports; forwarding's re-upload through the target account's client;
that the actor keeps one `SendSession` for its lifetime and passes what
reading the settings gave as it is; that it ends and turns on the typing
notice `typing_step` names, in that order; that the confirmation dialog
names the account; that `kyubi-ui` runs `ReceiptWatch::step` after every
change of focus, rows, activation or draft, with one watch a window, and
carries its answer out in order, telling the watch when an actor did not
take a permit. For SA-15 (asked by `kyubi-ui` since 2026-12-07): that a
panel asks before it holds a send, passes the send it holds as waiting
and none once the user has answered, keeps the one answered as waiting,
shows the reason for the one handed back as refused, and never sends
that one. The read receipt that `threads::MarkRead` sends is public or
private as `kyubi-ui` reads `privacy.receipts.public` for itself; it
does not ask `receipt_public` yet ([TODO.md](../TODO.md)). Whether a
receipt the user asks for by a command (`threads::MarkRead`, the room
list's mark-read) also needs a permit is
[Q135](open-questions.md#for-the-user): SA-2's conditions are those of
automatic sending, and such a command is sent today without one.

**Effort.** Measured, not estimated: the ledger entry gives it.

### 10. Notification decision

**Purpose.** Whether an event produces an OS notification, what it
contains, how notifications from several local accounts are merged, and
the badge total are core decisions over the resolved settings and plain
event facts
([accounts-and-crypto.md](accounts-and-crypto.md#notifications-and-unread-counts)).
What a notification may reveal follows the privacy defaults, which
[privacy-and-security.md](privacy-and-security.md) owns. The shell posts
what the core returns. Specified and verified 2026-12-04 for milestone
M6, in `kyubi-core::notify` (ledger entry "Notification decision").
Asked since 2026-12-05 by each window's notifier (`kyubi-ui`'s
`workspace/notifier.rs`), over the facts each account's actor reports
(`kyubi_matrix::account::notify`). What those two decided on the way is
the core's since 2026-12-05 too, in `kyubi-core::notify::report` (NT-10
to NT-15; ledger entry "Notification decision (what the notification
path decides)"). NT-16 to NT-20 were added on 2026-12-06 (ledger entry
"Notification decision (the session's start, do not disturb, an
account's count, delivery and the mute)"). NT-16 is the owner's
[D65](architecture.md#decision-records), which the actor's notification
task asks with each event's `origin_server_ts`. It changed on 2026-12-07
for the owner's [D69](architecture.md#decision-records): the rule allows
five minutes of clock difference (ledger entry "Notification decision
(the session-start rule allows five minutes)"). NT-18 to NT-20 are
decisions the M6 shell work had made in `kyubi-ui`, `kyubi` and
`kyubi-matrix`, and each asks the core now; NT-20 is the mute of
[D66](architecture.md#decision-records) as it was read. NT-17, a timed
"do not disturb", has no caller yet ([TODO.md](../TODO.md), desktop
notifications).

On 2026-12-12 the owner's answer to
[Q136](open-questions.md#for-the-user) made two things settings
([D78](architecture.md#decision-records)): whether the `full` level
shows the decrypted text of an encrypted room, and whether a
notification names its room. NT-21 to NT-24, below, are specified and
frozen, and were proved the same day (ledger entry "Notification
decision (the text of an encrypted room and the room's name are
settings), verified"). The shell does not pass the two settings yet
([TODO.md](../TODO.md)).

*Sketch (as verified):*

```rust
pub enum ContentLevel { Generic, Sender, Full }
pub struct ThreadReply { pub mode: ThreadNotify, pub subscription: Subscription }
pub struct EventFacts<'a> { pub account: AcctRef, pub room: u64, pub event: u64, pub sender: u64,
                            pub encrypted: bool, pub push_notify: bool, pub push_highlight: bool,
                            pub thread: Option<ThreadReply>,
                            pub sender_name: &'a str, pub body: &'a str }
pub struct NotifySettings { pub enabled: bool, pub content: ContentLevel, pub images: bool,
                            pub show_account: bool, pub from_own_accounts: bool,
                            pub muted: bool, pub do_not_disturb: bool }
pub struct Shown { pub event: u64, pub account: AcctRef, pub room: u64,
                   pub content: ContentLevel, pub images: bool, pub show_account: bool }
pub struct Named { pub account: AcctRef, pub room: u64, pub label: bool }
pub struct Notification<'a> { pub accounts: Vec<Named>, pub sender: Option<&'a str>,
                              pub text: &'a str, pub image: bool, pub opens: Named,
                              pub record: Shown }
pub enum Silence { PushRules, Thread, Disabled, Muted, DoNotDisturb, OwnAccount, AlreadyNamed }
pub enum NotifyAnswer<'a> { Silent(Silence), Show(Notification<'a>), Merge(Notification<'a>) }

pub fn decide_notification<'a>(ev: &EventFacts<'a>, s: NotifySettings, own: &[u64],
                               already: &[Shown]) -> (answer: NotifyAnswer<'a>)
    ensures answer@ == spec_notify(ev@, s, own@, already@);

pub struct AccountCounts { pub highlights: u64, pub muted: bool }
pub fn badge_total(accounts: &[AccountCounts]) -> (total: u64)
    ensures total == spec_capped(spec_unmuted_highlights(accounts@, accounts@.len()));

// What the notification path decides around the decision (`notify::report`).
pub enum ListState { Init, SettingUp, Recovering, Running, Error, Terminated }
pub enum FlaggedAs { Sync, Stripped }
pub enum Passed { Flagged(FlaggedAs), State(ListState) }
pub struct NotifySession { /* private */ }
pub struct SessionStep { pub session: NotifySession, pub reports: bool }
impl NotifySession {
    pub fn start(started: Option<u64>) -> (session: NotifySession)
        ensures !session.synced(), session.started() == started;
    pub fn step(self, passed: Passed, sent: Option<u64>) -> (r: SessionStep)
        ensures r.session.synced() == spec_synced_after(self.synced(), passed),
                r.session.started() == self.started(),
                r.reports == (spec_reports(self.synced(), passed)
                              && spec_not_too_old(self.started(), sent));
}
pub const START_ALLOWANCE_MS: u64 = 300_000;   // five minutes (D69)
pub enum RoomEncryption { Encrypted, NotEncrypted, Unknown }
pub fn counts_as_encrypted(state: RoomEncryption) -> (encrypted: bool);
pub enum Read<T> { Value(T), Failed, Absent }
pub struct NotifyReads { pub enabled: Read<bool>, pub content: Read<ContentLevel>,
                         pub images: Read<bool>, pub show_account: Read<bool>,
                         pub from_own_accounts: Read<bool>,
                         pub threads_notify: Read<ThreadNotify> }
pub struct AsRead { pub settings: NotifySettings, pub threads_notify: ThreadNotify }
pub fn settings_as_read(reads: NotifyReads, muted: bool, do_not_disturb: bool)
    -> (r: Option<AsRead>)
    ensures r == spec_settings_as_read(reads, muted, do_not_disturb);
pub fn thread_rules_apply(in_thread: bool, room_active: Option<bool>, account_active: bool)
    -> (r: bool);
pub struct Posted { pub title: String, pub body: String }
pub fn posted_text(notification: &Notification<'_>, labels: &[Option<String>])
    -> (posted: Posted);

// Added 2026-12-06 (NT-17 to NT-20).
pub enum DoNotDisturb { Off, UntilExit, Timed { set_at: u64, minutes: u64 } }
pub fn dnd_holds(dnd: DoNotDisturb, now: u64) -> (holds: bool)
    ensures holds == spec_dnd_holds(dnd, now);
pub fn account_counts(rooms: &[u64], muted: bool) -> (counts: AccountCounts)
    ensures counts.highlights == spec_capped(spec_sum(rooms@, rooms@.len())),
            counts.muted == muted;
pub enum Delivery { System, Withheld }
pub fn delivery_for(automation_started: bool) -> (delivery: Delivery)
    ensures delivery is Withheld <==> automation_started;
pub fn delivery_of(chosen: Option<Delivery>) -> (delivery: Delivery)
    ensures delivery is System <==> chosen == Some(Delivery::System);
pub fn muted_as_read(read: Read<bool>) -> (muted: Option<bool>)
    ensures muted == spec_read(read, false);
pub fn muted_for_badge(read: &Read<bool>) -> (muted: bool)
    ensures muted <==> *read == Read::Value(true);
```

*Sketch of the change of 2026-12-12 (as specified): each type keeps the
fields above and gains these.*

```rust
pub struct EventFacts<'a> { /* .. */ pub room_name: &'a str }
pub struct NotifySettings { /* .. */ pub encrypted_text: bool, pub show_room: bool }
pub struct Shown { /* .. */ pub encrypted_text: bool, pub show_room: bool }
pub struct Notification<'a> { /* .. */ pub room: Option<&'a str> }
pub struct NotifyReads { /* .. */ pub encrypted_text: Read<bool>, pub show_room: Read<bool> }
```

`EventFacts` holds the event as one account received it: the account, as
the layout interns it, and its room, as that account's interned key; the
event and its sender, as identities the shell interns for the whole
profile, so that two accounts name one event, or one user, by one
number; whether the room is encrypted; whether the SDK's push-rule
evaluation says notify and whether it highlights the event; for a reply
in a thread, the room's resolved `threads.notify` and what is known of
the account's subscription to the thread; and the two text fields a
notification could carry, the sender's name and the message text, which
pass through and are never compared. `NotifySettings` holds the values
component 2 resolved for that (account, room): whether notifications are
enabled, the content level, `notifications.images`,
`notifications.show_account`, `notifications.from_own_accounts`, and the
account's mute and do-not-disturb state. `own` holds the users of the
profile's local accounts.

`already` holds one `Shown` record for each account a notification that
was shown names: the event, the account's context, and what that context
allowed. A `Show` or `Merge` answer returns the record of the event's
own account, and the shell keeps it with the records it passes from then
on. `Show` asks for a new notification; `Merge` replaces the one already
shown for the event.

**Properties.**

- NT-1. Shown only when allowed. A notification is shown only when the
  push-rule result says notify, notifications are enabled for the
  context, and the account is neither muted nor in do-not-disturb.
- NT-2. Content. A notification's fields are no more revealing than the
  resolved `notifications.content` level allows, by `content_allowed`
  (owned by
  [privacy-and-security.md](privacy-and-security.md#matrix-leak-controls)).
  At `generic`, the default, it carries the fixed text "New message" and
  the local account label only, with no sender and no body. At `sender`
  it may add the sender but no body. Only `full` may carry message text,
  and then only as `content_allowed` permits for an encrypted room. The
  owning document does not define `content_allowed`; it is specified
  here as two functions, flagged for the owner
  ([Q136](open-questions.md#for-the-user)): `spec_shows_sender`, from
  the `sender` level up, and `spec_shows_body`, at `full` and never for
  an encrypted room, which is the literal reading of "no content for
  encrypted rooms". The answer's `text` is the event's message text
  where the body is shown and the fixed text otherwise, and its `sender`
  is the event's sender name where the sender is shown. A notification
  that names several accounts (NT-4) is cut to the lowest of their
  levels, so it reveals no more than any of them allows.
  *Superseded in part on 2026-12-12 by NT-21:* "never for an encrypted
  room". The text of an encrypted room is shown at `full` where its
  setting allows, and `spec_shows_body` takes that setting as a third
  argument. The rest stands.
- NT-3. Own accounts. An event whose sender is one of the user's local
  accounts' user IDs produces no notification unless `from_own_accounts`
  is true for that context.
- NT-4. Deduplication. For one event ID, at most one notification is
  shown, and it names every local account that would have shown one. A
  new notification (`Show`) is answered only while no record names the
  event. An account that receives an event some record names is merged
  into that notification (`Merge`), which then names the account of
  every record that names the event, in the records' order, and the
  event's own account last; an account a record already names for the
  event gets nothing more (`AlreadyNamed`). Once the returned record is
  kept, no later answer for the event is `Show`.
- NT-5. Totals. `badge_total` is the sum of highlight counts over the
  accounts that are not muted, and does not overflow: a sum too large
  for a `u64` is held as the largest one, never wrapped, as TH-6 holds a
  room's count.
- NT-6. Totality and determinism. Both functions have no precondition,
  never panic, and their answers depend only on their inputs.
- NT-7. Account label and images. The account label appears exactly when
  `notifications.show_account` is true for the context: each account a
  notification names carries its own flag. An image is included only
  when `notifications.images` is true, for every account the
  notification names, and only where the sender is named, since the
  image is the sender's. The answer never contains a URL for the OS to
  fetch: it holds the event's two text fields, the fixed text and flags,
  and no field for an address.
- NT-8. Activation. The context a notification opens on activation is
  the notifying event's (account, room), and for a deduplicated
  notification one of the accounts it names: the first one named, so
  that the notification the user has seen keeps its target when another
  account joins it.
- NT-9. Thread replies. An event the shell reports as a reply in a
  thread shows nothing unless `reply_notifies` (component 27, TH-8 and
  TH-9) lets it through, for the room's `threads.notify`, the thread's
  subscription and the same push-rule result NT-1 reads. An event that
  is no thread reply is not put to the thread rules.
- NT-10. Nothing before the first completed sync (added 2026-12-05). An
  account's actor registers its notification handler before its sync
  starts, so the handler is handed every event the push rules flag, old
  ones included. `NotifySession::step` hears, in the order they arrive,
  each flagged event and each state the account's room list reports, by
  the names of matrix-sdk-ui's `room_list_service::State`. An event is
  reported only when a state that follows a completed sync (`SettingUp`,
  `Recovering` or `Running`) was heard before it in the session. `Init`,
  `Error` and `Terminated` open nothing, and once such a state is heard
  the session stays open whatever follows. So in any run of things heard
  from `start`, nothing heard before the first completed sync is
  reported, and every timeline event heard after it is, unless NT-16
  holds it back (since 2026-12-06). The session's flag is private: no
  caller sets it.
- NT-11. Unknown encryption (added 2026-12-05). `counts_as_encrypted`
  reads a room as encrypted unless it is known not to be. A room whose
  encryption state the client does not know yet counts as encrypted, so
  by NT-2 its notification carries the fixed text at every content
  level. *Superseded in part on 2026-12-12 by NT-21:* the conclusion. A
  room that counts as encrypted is treated as an encrypted room is: the
  fixed text at every level where `notifications.show_encrypted_text` is
  off for the context, and the text at `full` where it is on.
- NT-12. Settings as read (added 2026-12-05). `settings_as_read` takes
  what reading each of the five `notifications.*` settings and
  `threads.notify` gave: a value, a failed read, or nothing to read.
  Where any read failed it answers none and the event is not reported,
  so no notification is shown under a setting that could not be read. A
  value read is used as read. A setting with nothing to read takes its
  registered default: enabled, `generic` (the least revealing level), no
  images, the account label shown, nothing from own accounts, and
  `subscribed` for `threads.notify`. The account's mute and
  do-not-disturb pass through. Since 2026-12-12 it takes two reads more,
  by the same rule (NT-23).
- NT-13. Where the thread rules apply (added 2026-12-05).
  `thread_rules_apply` says whether an event is put to the thread rules
  (NT-9): exactly a reply in a thread where the threads module is active
  for the event's room. The room's own answer decides when the shell
  knows it. Where it does not, the account's answer stands in.
- NT-14. Only timeline events (added 2026-12-05). A session step reports
  an event only when it was handed over as an event of a room's
  timeline. An invite's stripped state, which has no event ID by which
  NT-4 could know it again, is never reported.
- NT-15. What is posted (added 2026-12-05). `posted_text` puts a
  notification's title and body together, from the notification and the
  label the window has for each account it names. The title is the label
  of each account named with `label` for which a label is given, in the
  order named, joined by a comma and a space, and nothing else. The body
  is the notification's text, behind the sender's name and a colon
  exactly when the notification names the sender. So what is posted
  holds nothing the notification does not: no sender at `generic`, and
  no label of an account whose context hides it.
  *Superseded in part on 2026-12-12 by NT-24:* "and nothing else" holds
  of the title of a notification that names no room.
- NT-16. Nothing more than five minutes older than the session's start
  (added 2026-12-06, [D65](architecture.md#decision-records); changed
  2026-12-07, [D69](architecture.md#decision-records)). A session starts
  with the wall clock's time, in milliseconds since the Unix epoch, and
  `step` takes each event's `origin_server_ts` in the same unit. An
  event is reported only when NT-10 and NT-14 report it and it is not
  too old: both times are known, and the event's is not more than the
  allowance before the session's start. The allowance is
  `START_ALLOWANCE_MS`, five minutes, 300,000 ms. So an event dated
  exactly five minutes before the start is reported and one dated a
  millisecond earlier is held back, whenever it arrives: an old event of
  a room that first arrives in a later response of the sync does not
  notify. An event dated at the start, or in the future, is never held
  back by its time, and an event that is not too old would not be at any
  later time either. The difference is taken over the integers, so a
  session that started within five minutes of the epoch holds nothing
  back by its time, and nothing wraps at the largest times. An event
  whose time cannot be read is not reported, and neither is any event of
  a session whose start is not known. The start is private and no step
  changes it. NT-16 only takes away from what NT-10 and NT-14 report.
  Until 2026-12-07 the rule had no allowance: an event was held back as
  soon as it was older than the start at all.
- NT-17. A timed "do not disturb" holds exactly until its end (added
  2026-12-06). `dnd_holds` takes the "do not disturb" the shell keeps
  and a time on the clock it was set by, in milliseconds, which never
  runs backwards. None holds while it is off, and one without an end
  holds until kyubi exits. A timed one holds at every time before its
  length in minutes has passed since it was set, and at no time from
  then on: once it has ended it holds at no later time. Its end is
  computed without overflow, so a length too large for the clock holds
  for as long as the clock counts.
- NT-18. An account's count is the sum of its rooms' (added 2026-12-06).
  `account_counts` gives one account's part of the badge total from its
  rooms' highlight counts: their sum, held as the largest `u64` when it
  is larger, never wrapped, with the account's mute as given. So
  `badge_total` (NT-5) over accounts counted this way is the sum over
  every room of the accounts that are not muted, held the same way:
  holding each account's sum first changes nothing.
- NT-19. Only a process that chose to post delivers (added 2026-12-06,
  [D64](architecture.md#decision-records)). `delivery_for` gives the
  delivery a session chooses at its start: withheld exactly when its
  automation endpoint started, and posting otherwise. `delivery_of`
  reads a process's delivery from what it chose: posting only when that
  is what it chose, and withheld also for a process that never chose. So
  a notification reaches the operating system only in a session that is
  no automation session and whose start-up said so.
- NT-20. The mute as read (added 2026-12-06,
  [D66](architecture.md#decision-records)). Two functions take what
  reading `notifications.muted` gave, as NT-12 takes the other settings.
  For both a value read is the mute, and with nothing to read the
  account is not muted, the registered default. `muted_as_read` answers
  for an event's notification: a failed read gives nothing, and the
  event is not reported, so no notification is shown under a mute that
  could not be read. `muted_for_badge` answers for the badge total: an
  account is left out only when its mute was read and is on, so a failed
  read hides no highlight. `settings_as_read` and `badge_total` take the
  mute as a plain value, per account, as they did before D66.
- NT-21. The text of an encrypted room (added 2026-12-12 for the owner's
  answer to Q136; it supersedes NT-2's "never for an encrypted room";
  proved the same day). `NotifySettings` gains `encrypted_text`, the
  resolved `notifications.show_encrypted_text` of the event's (account,
  room): a new boolean of room scope whose default is `true`. At `full`,
  the text of an event of an encrypted room is shown exactly when that
  setting is on for every account the notification names; a `Shown`
  record keeps what its account's context allowed, as it keeps the
  level. Below `full` no text is shown, as before, and outside an
  encrypted room the setting is not read. So with the setting off the
  decision is NT-2 as it was.
- NT-22. The room's name (added 2026-12-12 for the same answer; not
  proved yet). `EventFacts` gains `room_name`, the name of the event's
  room as a notification could show it, and the answer gains `room`. A
  notification names its room exactly when `notifications.show_room`, a
  new boolean of room scope whose default is `false`, is on for every
  account the notification names, and the room has a name. The name is
  the event's own `room_name`, which passes through and is never
  compared. The content level plays no part.
- NT-23. The two settings as read (added 2026-12-12; proved the same
  day). `NotifyReads` gains the reads of the two settings, and
  `settings_as_read` takes them by NT-12's rule: a failed read of either
  reports nothing, a value read is used as read, and with nothing to
  read each takes its registered default, the text of an encrypted room
  shown and the room not named.
- NT-24. The title with a room (added 2026-12-12; it supersedes NT-15's
  "and nothing else"; proved the same day). Where a notification names
  its room, `posted_text` puts the room's name in the title: alone where
  the title shows no label, and behind the labels, a colon and a space
  otherwise. Where it names none the title is NT-15's. The body is
  unchanged.

Each of the four is stated twice
([D77](architecture.md#decision-records)). `decide_notification` holds
the mirror, `answer@ == spec_notify(..)`, and beside it, for a new
notification, its text and its room written out over the event and the
settings, and for a merged one that neither is shown against the setting
of the event's own context. `settings_as_read` holds its mirror and the
three cases of each read, and `posted_text` the title without a room and
the title of a room alone. In another form:

- `lemma_nt21_the_text_of_an_encrypted_room`: `spec_shows_body` as a
  table of its cases; that outside an encrypted room the other value of
  the setting gives the same text; and, for an encrypted room, that the
  text is the event's exactly when the event's own context and every
  record that names the event are at `full` with the setting on;
- `lemma_nt22_the_rooms_name`: that a room named is the event's own and
  not empty, exactly when it is named, and that the answer is the same
  at every content level;
- `lemma_nt21_nt22_in_values`: one event of an encrypted room that two
  accounts receive, under the defaults, with each setting changed, and
  merged into a notification whose first account allowed neither;
- `lemma_nt23_the_two_settings_as_read`, a relation between reads that
  differ in the two alone: whether anything is answered does not turn on
  their values, a value read is the value used, nothing to read gives
  the defaults, and nothing else of the answer changes;
- `lemma_nt24_the_title_with_a_room`: the title's three cases, and three
  titles in values;
- `lemma_nt2_content`, `lemma_nt2_merge_respects_every_account` and
  `lemma_nt12_a_setting_as_read`, restated, and NT-11's lemma, renamed
  `lemma_nt11_an_unknown_room_counts_as_encrypted` and restated for a
  context with the setting off.

Readings made on 2026-12-12 where the answer was silent, for the owner
to confirm ([Q265](open-questions.md#for-the-user)):

- **A merged notification takes the stricter of each setting.** The
  answer leaves open how a notification that names two accounts is cut
  (the last sentence of Q136). NT-21 and NT-22 follow what NT-2 and NT-7
  do for the level and the image: the text of an encrypted room and the
  room's name are shown only where every account named allows them.
- **The room's name at every level.** Whether a notification names its
  room is its own setting and does not wait for `sender` or `full`: a
  `generic` notification with the setting on shows "New message" under
  the room's name.
- **The name is the event's own account's.** Two accounts may hold
  different names for one room. A merged notification carries the name
  the account of the latest event passed, as it carries that event's
  text.
- **A room without a name is not named.** An empty `room_name` gives no
  room, whatever the setting.
- **Where the name goes.** In the title, behind the account labels and a
  colon ("work, home: Den"), or alone where no label is shown. The
  answer says only that the notification names its room.
- **An unknown encryption state follows the setting too.** A room that
  counts as encrypted (NT-11) shows its text at `full` under the
  default, as a room known to be encrypted does.
- **Nothing to read is the default.** As NT-12 has it for the other
  settings: an actor without a settings route shows the text of an
  encrypted room at `full` and names no room.

Where the design did not speak, these readings were made on 2026-12-05
(run F7), for the owner to confirm. NT-10 is the rule TODO.md proposed,
and it reads "a completed sync" off the room list's state; the other
rule TODO.md named, an event's timestamp against the session's start,
was not taken then; the owner added it on 2026-12-06, answering
[Q147](open-questions.md#for-the-user), and it is NT-16. A
`threads.notify` with nothing to read is `subscribed`, its registered
default, which is not the strictest of its three values. A
`threads.notify` the settings lookup has no value for is reported as
nothing to read, since only the threads module registers it and the
lookup does not say why a key has no value. Where the threads module's
activity for a room is not known, the account's stands in, and no shell
code knows the room's yet. An invite shows nothing. The title's
separator and the body's "sender: text" are what the shell wrote before.

Readings made on 2026-12-06 (run F8), for the owner to confirm. For
NT-16: D65 compares a timestamp the sending server chose with the
session's start, which is this machine's clock. No allowance was made
for a difference between the two, so a new event from a server whose
clock runs behind this machine's by more than the time since the session
started was held back. The owner answered
[Q153](open-questions.md#for-the-user) the same day: five minutes are
allowed ([D69](architecture.md#decision-records)), and the two smaller
readings stand. An event dated exactly at the start is reported. Where
either time cannot be read nothing is reported, the same end NT-12
takes. For NT-17: "do not disturb" is one value of three shapes, and a
timed one counts its length in minutes from a monotonic clock, so the
shell passes the minutes of `notifications::DoNotDisturb { minutes }` as
they are and the core multiplies; a timed one of no length never holds.
At a time before it was set, which a clock that never runs backwards
does not give, it holds. For NT-19: the two functions take the rule D64
states and the default the shell had ("a process that never chose a
delivery posts nothing"). For NT-20: an unreadable mute shows no
notification and hides no highlight. The shell task that read the
setting chose both ends, and its window says in the status line that the
mute could not be read.

Readings made on 2026-12-07 with D69's change of NT-16, for the owner to
confirm. "More than five minutes older" is read to the millisecond: an
event dated exactly 300,000 ms before the start is reported. The
allowance is one-sided. It moves the line for events older than the
start and changes nothing for an event dated in the future, which D65
already lets through. The rule still compares with the session's start
alone: how long the session has run is not read, so an event dated four
minutes before the start is reported whether it arrives at the start or
a day later.

**Not proved.** The SDK's push-rule evaluation and unread counts; that
the OS shows what kyubi posts; what the OS notification centre stores or
syncs; writing a decrypted avatar file for the OS when images are on;
that the shell interns an event ID and a user ID to one number for every
account of the profile, and never across profiles; that it reports every
thread reply as one, with its room's `threads.notify` and its thread's
subscription, and no other event; that it keeps each returned record and
drops the records of a notification the user dismissed or that expired;
that two accounts report the same encryption state for one room; that
the shell shows a `Merge` in place of the earlier notification and not
beside it. For NT-10: that the actor passes events and states in the
order they arrived; that matrix-sdk-ui sets `SettingUp`, `Recovering`
and `Running` only after a response was taken in and its handlers ran
(0.20.0, `room_list_service/mod.rs`, read 2026-12-05); and what a
session receives after its first response. With sliding sync the room
list grows over several responses, and an old event of a room that first
arrives in a later one is flagged like a new event: NT-10 holds back the
first response's events, not the whole backlog, and NT-16 holds back the
rest by their timestamps. For NT-16: that the actor reads the wall clock
once, before the account's sync starts, and that the clock is right;
that an event's `origin_server_ts` is when it was sent, which the
sending server claims (D65 accepts this); that the actor passes the
field as the event carries it; and that this machine's clock and the
sending server's differ by less than the allowance. A server more than
five minutes behind this machine still has its new events held back, and
the backlog of the last five minutes before a session's start notifies
on login, which D69 accepts. For NT-11 and NT-12: that the actor reports
the encryption state its client holds, a missing or malformed value as a
failed read, and no settings route as nothing to read. For NT-13: that
the actor passes the gate's answer for the event's room as the threads
module's hook last sent it (`ThreadCommand::RoomActive`), which the gate
holds only while a panel shows the room, none once the gate dropped it
(`on_room_dropped`), and the account's answer beside it. For NT-15: that
the window gives the label of each named account in the order named, and
posts the two strings unchanged. For NT-5 and NT-18: that the counts
given are each room's unread highlights. The window passes the count the
account's own client keeps from its read receipts (matrix-sdk's
`num_unread_mentions`), which covers encrypted rooms, and not the
server's `highlight_count`, which cannot see a mention inside an
encrypted event. Which of the two the shell reads is where the number
comes from, not a decision over it, and no function takes it; whether
the room list sends a room again when only its count changes was read in
the source, not tested: matrix-sdk-ui 0.20.0's room list sends a `Set`
for every room a `RoomInfoNotableUpdate` names
(`merge_stream_and_receiver`), and matrix-sdk 0.20.0's event cache sends
one with `READ_RECEIPT` when the counts it computes change (read
2026-12-13). For NT-17: that the shell keeps the time a "do not disturb"
was set from a clock that never runs backwards (GPUI's executor clock),
asks at the same clock, and passes the answer as `do_not_disturb` (the
window's notifier, since 2026-12-13). The actor reads "do not disturb"
as the session toggle of `notifications.enabled`, which the loop serving
its settings lookups ends before each lookup once the answer is no. For
NT-19: that `kyubi` passes whether its automation endpoint started, that
`kyubi-ui` keeps what was chosen and asks `delivery_of` before each
post, and that nothing reaches GPUI's `show_system_notification` by
another way. For NT-20: that the actor and the window pass what reading
the setting gave. The actor reports a lookup that nothing serves, and a
missing or malformed value, as a failed read, and no settings route as
nothing to read; the window reads the setting at account scope with each
account's marker and reports any failure as a failed read. For NT-21 to
NT-24, none of which the shell does yet ([TODO.md](../TODO.md)): that
the actor reads `notifications.show_encrypted_text` and
`notifications.show_room` for the event's (account, room) and passes
what each read gave, where today it passes both as nothing to read; that
it passes the room's name as its client holds it, where the notifier
passes an empty one today; that the shell keeps each returned record
whole, the two new flags with it; and that the window posts the title as
`posted_text` gives it.

**Effort.** Measured, not estimated: the ledger entry gives it.

### 11. Timing schedule

**Purpose.** Accounts that act together can be linked by colluding
homeservers ([D11](architecture.md#decision-records)). Every delay,
order and window in
[accounts-and-crypto.md's timing table](accounts-and-crypto.md#timing-linkage-d11)
is computed by `kyubi-core::timing` from random seeds that the shell
draws from the OS and passes in, one for each delay and one for each
account of a schedule. So are the delays other documents place in the
core: the settings-sync upload delays
([configuration.md](configuration.md#optional-settings-sync-one-encrypted-blob)),
the per-account refresh phase of server facts
([features-and-mscs.md](features-and-mscs.md#when-the-gate-is-re-evaluated)),
and the delay before the second half of a mutual cross-verification
([accounts-and-crypto.md](accounts-and-crypto.md#cross-verifying-own-accounts-optional-off)),
and the wait before a Tor account's connect gate opens once the helper
is ready again
([privacy-and-security.md](privacy-and-security.md#restart), step 4).
The shell only waits for the durations the core returns.

**Status (2026-12-05).** Written and verified: `delay_in` and
`gate_open_delay` (2026-12-02, ledger entry "Timing schedule (one delay)
and Network decisions (failed spawns, lease admission, helper needed)"),
and `phase_in`, `startup_schedule` and `fan_out_schedule` (2026-12-05,
ledger entry "Timing schedule (the schedules and the phase)"), with TM-1
to TM-5, TM-7, TM-9 and TM-10. Of TM-6 the core proves what a schedule
gives for any number of accounts; that the shell puts every account of
one kind of action into one call is the shell's. TM-8 is withdrawn: the
key-share delays it bounded went with D12's copy
([D46](architecture.md#decision-records), 2026-12-02). Since 2026-12-07
the restore at application start calls `startup_schedule` once over one
seed for each account it starts
(`kyubi_matrix::account::manager::Manager::restore`; tested in
`kyubi-matrix`'s
`restore::two_accounts_of_one_start_wait_as_one_schedule_call_says`).
Nothing calls `fan_out_schedule` or the phase yet
([TODO.md](../TODO.md)).

**Exec data structure.** *Unchecked sketch:*

```rust
pub fn startup_schedule(seed: u64, accounts: &[AcctId], max_secs: u32) -> (r: Vec<(AcctId, u32)>)
    ensures startup_ok(r@, accounts@, max_secs), r@ == spec_startup(seed, accounts@.to_set(), max_secs);
pub fn fan_out_schedule(seed: u64, accounts: &[AcctId], bounds: Bounds) -> (r: Vec<(AcctId, u32)>)
    ensures fan_out_ok(r@, accounts@, bounds@), r@ == spec_fan_out(seed, accounts@.to_set(), bounds@);
pub fn delay_in(seed: u64, lo: u32, hi: u32) -> (r: u32)                // one bounded delay
    ensures lo <= hi ==> lo <= r <= hi, lo > hi ==> r == lo;
pub fn phase_in(seed: u64, period: u32) -> (r: u32)                     // a timer's offset
    ensures period > 0 ==> r < period, period == 0 ==> r == 0;
```

`startup_schedule` also serves resuming several paused accounts at once.
`fan_out_schedule` serves every explicit multi-account action ("leave
with all my accounts", mutual cross-verification) and several accounts'
pending settings-sync uploads. `phase_in` gives the weekly
dehydrated-device rotation offset and the server-facts refresh phase.
Taking `lo > hi` and `period == 0` as fixed answers is a proposed choice
that keeps the functions total.

*As verified (2026-12-02):*

```rust
pub const GATE_OPEN_DELAY_MIN_SECS: u32 = 0;

pub fn delay_in(seed: u64, lo: u32, hi: u32) -> (r: u32)
    ensures r == spec_delay_in(seed, lo, hi),
        lo <= hi ==> lo <= r <= hi, lo > hi ==> r == lo,
        lo <= hi ==> r - lo == seed as int % (hi - lo + 1);
pub fn gate_open_delay(seed: u64, max_secs: u32) -> (secs: u32)
    ensures secs == spec_gate_open_delay(seed, max_secs),
        GATE_OPEN_DELAY_MIN_SECS <= secs <= max_secs,
        secs as int == seed as int % (max_secs + 1);
```

`delay_in` is in the unit of its bounds. `gate_open_delay` is
`delay_in(seed, GATE_OPEN_DELAY_MIN_SECS, max_secs)`, in seconds: the
wait before one Tor account's connect gate opens once the helper is
ready. Its bounds are the startup delay's, which step 4 of the
[restart rule](privacy-and-security.md#restart) asks for ("like the
startup delay"): none to the resolved
`privacy.timing.startup_delay_max_secs`, which the shell passes as
`max_secs`. The core fixes no upper bound of its own, so the setting
governs both delays, and a setting of 0 turns both off. The shell draws
one seed for each account and each opening.

*As verified (2026-12-05):*

```rust
pub struct Draw { pub account: AcctId, pub seed: u64 }       // one seed for one account
pub struct Step { pub account: AcctId, pub wait: u32 }
pub struct GapBounds { pub min: u32, pub max: u32 }
pub const FAN_OUT_MIN_GAP: u32 = 1;

pub fn phase_in(seed: u64, period: u32) -> (phase: u32)
    ensures phase == spec_phase_in(seed, period),
        period > 0 ==> phase < period, period == 0 ==> phase == 0,
        period > 0 ==> phase as int == seed as int % period as int;
pub fn startup_schedule(draws: &[Draw], max_secs: u32) -> (steps: Vec<Step>)
    ensures startup_ok(steps@, draws@, max_secs);
pub fn fan_out_schedule(draws: &[Draw], bounds: GapBounds) -> (steps: Vec<Step>)
    ensures fan_out_ok(steps@, draws@, bounds);
```

The schedules depart from the sketch in one way: they take a seed for
each account, a `Draw`, where the sketch took one seed for the whole
list. With one seed the core would have to derive each account's delay
by mixing the seed with the account, and whether the derived delays are
independent of each other is nothing a proof here states: a linear mix
passes TM-1, TM-2 and TM-4 while the differences between the accounts'
delays are the same at every launch. With a seed for each account, each
delay is `delay_in` of that account's own seed, TM-9 holds for it, and
the independence of the seeds stays where this section already left it,
with the shell. `startup_ok` and `fan_out_ok` are closed predicates; the
lemmas named in the readings below say what they give.

A step of a start waits from the start of the schedule, in seconds, and
the steps stand in the order the accounts start in. A step of a fan-out
waits from the step before it, and the first from the start of the
schedule, in the unit of its bounds: the shell runs the steps one at a
time, waits each step's gap and then lets its account act.

The bounds (`privacy.timing.startup_delay_max_secs`, default 30; the
per-account rotation offset; the minimum gap between accounts in a
fan-out, `MIN_GAP`, which accounts-and-crypto.md has yet to name) are
owned by accounts-and-crypto.md. All of them arrive as resolved settings
or constants. Start delays are independent draws, so two accounts may
start in the same second; the separation property applies to explicit
multi-account actions only, as the timing table states.

**Properties to prove.**

- TM-1. Bounds. Every delay lies within its stated bounds.
- TM-2. Permutation. The schedule lists every given account exactly
  once, and no other.
- TM-3. Separation. In a fan-out schedule, consecutive actions are
  separated by at least `MIN_GAP`, so no two accounts act in the same
  instant.
- TM-4. Determinism. The schedule is a function of the seed, the set of
  accounts and the bounds, independent of the order the accounts are
  listed in.
- TM-5. Totality. No function panics or overflows.
- TM-6. Several accounts, one kind of action. Whenever more than one
  account has the same kind of timed action pending (settings-sync
  uploads, resumes, the halves of a mutual cross-verification), their
  delays come from one schedule, so TM-2 holds, and TM-3 holds for every
  fan-out.
- TM-7. Phases. Each rotation offset and refresh phase lies in
  `[0, period)` and is a function of the seed passed for that account
  alone, never of another account's timer.
- TM-8. *Withdrawn (2026-12-02).* It bounded the batching window of
  shares triggered by decryption failures and the bulk-share delay of
  D12's copy, which [D46](architecture.md#decision-records) replaced
  with a key pool that sends nothing and needs no delay. The number is
  not reused.
- TM-9. Seeds (added 2026-12-02). With `lo <= hi`,
  `delay_in(seed, lo, hi)` is `lo + seed mod (hi - lo + 1)`. So every
  delay within the bounds is some seed's, two seeds get the same delay
  exactly when they differ by a multiple of `hi - lo + 1`, and two
  different seeds fewer than that apart get different delays. TM-1 alone
  would be met by a function that always answered `lo`; this is not.
- TM-10. Gate reopening (added 2026-12-02). The wait before one
  account's connect gate opens once the Tor helper is ready is
  `gate_open_delay(seed, max_secs)`, which is
  `delay_in(seed, 0, max_secs)` in seconds. It lies between none and
  `max_secs`, the startup delay's bounds, it is none when `max_secs` is
  0, and every whole second in between is some seed's wait.

Readings fixed by proof (2026-12-02):

- One delay is whole units of its bounds, and the gate's is whole
  seconds, as the setting is. Two accounts therefore get the same second
  with a chance of about one in `max_secs + 1`, one in 31 at the
  default. That is what this section already accepts for start delays; a
  finer unit would be a call to `delay_in` with bounds in milliseconds.
- TM-4 is claimed for one delay only: the answer is a function of the
  seed and the bounds. What it says of a schedule, that the order the
  accounts are listed in does not matter, waits on the schedules.
- The gates reopen by one `gate_open_delay` draw an account, each with
  its own seed, and not by one `startup_schedule` call. So TM-6 is not
  claimed for them. Whether it should cover them is for the design to
  say when `startup_schedule` is written.
- The core names no default for `max_secs`: 30 is the registered default
  of the setting, which `kyubi-settings` owns.

Readings fixed by proof (2026-12-05, ledger entry "Timing schedule (the
schedules and the phase)"), each for the owner to confirm:

- TM-2. A schedule lists exactly the accounts its draws name, each once
  (`lemma_tm2_a_start_lists_each_account_once`,
  `lemma_tm2_a_fan_out_lists_each_account_once`). A list that names an
  account twice is taken as it stands, and the account still gets one
  step: in a start with the least delay its seeds give, in a fan-out
  with its least seed. The shell draws one seed an account, so this only
  keeps the functions total and their answers independent of the order.
- TM-3. The gap before each account of a fan-out is
  `delay_in(seed, lo, bounds.max)`, where `lo` is `bounds.min` and never
  less than `FAN_OUT_MIN_GAP`, one unit. So of any two steps, the later
  acts at least `lo` later for every step from the earlier to it,
  whatever the bounds are (`lemma_tm3_fan_out_steps_are_apart`, for any
  two steps and not only consecutive ones). The first account waits its
  own gap too: an action the user asks of all accounts starts one gap
  after it is asked. `MIN_GAP` is `bounds.min`, which
  accounts-and-crypto.md has yet to name.
- TM-4. A schedule is a function of the draws it is given and of its
  bounds: two lists that hold the same draws, in any order and however
  often, give the same schedule
  (`lemma_tm4_a_start_depends_on_the_draws_alone`,
  `lemma_tm4_a_fan_out_depends_on_the_draws_alone`). A start stands in
  the order of its delays and a fan-out in the order of its accounts'
  seeds, and accounts that tie stand by their `acct-id`.
- TM-6. The core proves TM-2 for every schedule and TM-3 for every
  fan-out, of any number of accounts. That every account with the same
  kind of action pending is in the one list the shell passes is not
  something the core can see.
- TM-7. `phase_in(seed, period)` is `seed mod period`, which is
  `delay_in(seed, 0, period - 1)`, and 0 for a period of 0. It takes one
  seed and one period, so no other account's timer enters it
  (`lemma_tm7_phase_is_within_its_period`,
  `lemma_tm7_every_phase_is_reached`).
- TM-9 holds for each account of a schedule: its delay or its gap is
  `delay_in` of a seed drawn for that account
  (`lemma_tm9_a_start_delay_comes_from_the_accounts_own_seed`,
  `lemma_tm9_a_gap_comes_from_the_accounts_own_seed`).
- The gates of the Tor accounts still reopen by one `gate_open_delay`
  draw each and not by a schedule;
  [Q120](open-questions.md#for-the-user) is open.

**Not proved.** The seed's quality, and how evenly the delays fall
beyond what TM-9 says of the seeds; that the shell draws an independent
seed per account and per draw; that the order of a fan-out and its gaps,
which come from the same seeds, are independent of each other; that the
shell puts every account of one kind of action into one schedule (TM-6);
that the shell passes the resolved setting as `max_secs`; that the shell
waits as told; that random delays defeat a correlating observer, which
they do not fully do (accounts-and-crypto.md says what they cannot fix).

**Effort.** 80 to 150 exec lines; 250 to 600 proof lines; 1 week.

### 12. Appearance resolution

**Purpose.** R3: light and dark themes, following the system by default.
The decision is a function over two enums: the setting `appearance.mode`
(`system`, `light`, `dark`) and the OS appearance (`light`, `dark`), as
[ui-and-keyboard.md](ui-and-keyboard.md#following-the-os) designs it.
`kyubi-ui` converts GPUI's `WindowAppearance` into the OS enum and
applies the answer to the global theme.

**Properties to prove.**

- AP-1. Mode. `light` and `dark` return themselves whatever the OS says;
  `system` returns the OS appearance.
- AP-2. Totality. The function never panics.

**Not proved.** The conversion from `WindowAppearance`, the callback
that delivers OS changes
([Q58](open-questions.md#settled-by-a-test-or-prototype)), and the theme
files.

**Effort.** Under 50 exec lines and 100 proof lines; a day.

### 13. Network decisions

**Purpose.** [D16](architecture.md#decision-records) makes whether a
request may leave the machine, and by which route, a `kyubi-core`
decision in `kyubi-core::egress`, answered with an `EgressPermit` that
`kyubi-net` requires, and [D6](architecture.md#decision-records) makes
Tor fail closed.
[privacy-and-security.md](privacy-and-security.md#the-one-http-client-constructor)
puts the rule for redirect hops there too, since the egress decision is
asked again on every hop.
[privacy-and-security.md](privacy-and-security.md#matrix-leak-controls)
places the action a clicked link gets in the same module, and
[privacy-and-security.md](privacy-and-security.md#tor) places two more
network decisions in the core (`kyubi-core::network`, module name
proposed): which network policies an account may have, with the URLs it
accepts, and the Tor helper's restart rule. Since 2026-12-07 the egress
module also holds the four decisions that
[privacy-and-security.md](privacy-and-security.md#the-egress-decision)
and its leak controls give the core: the isolated slot of a destination,
the ICE servers a calls module keeps, whether a URL preview is
requested, and whether one media item loads. `kyubi-net` and the
onboarding view convert inputs, call the core and carry out its answers;
they never re-check the rules themselves. The egress inventory and the
third-party egress review are D16's and live in
[privacy-and-security.md](privacy-and-security.md#egress-inventory).
Row numbers below are that inventory's (checked 2026-11-29), not those
of its earlier draft in
[research/privacy-third-party-egress.md](research/privacy-third-party-egress.md#egress-inventory-proposed),
which numbers the paths differently.

#### The egress route

The module is `kyubi-core::egress` (D16, **decided**). Its inputs are
D16's: the account's network policy, the destination class, the
transport, the settings in force, and the *stage*, which says whether
the request is made during onboarding, before the account exists, or by
a running account. One more input is **proposed** in
[privacy-and-security.md](privacy-and-security.md#the-egress-decision):
whether the request follows an explicit user action.

*Unchecked sketch:*

```rust
pub enum NetworkPolicy { Tor, TorExternal, Proxy, Direct }
pub enum Destination { Homeserver, OtherHomeserver, ThirdParty(FeatureId), OperatingSystem }
pub enum Transport { Tcp, Udp }
pub enum Stage { Onboarding, Account }             // onboarding: discovery and login, before the account exists
pub enum Slot { Account, Throwaway, PerDestination }
pub enum Route { Direct, UserProxy, Tor(Slot) }

pub struct EgressSettings {
    third_party_on: bool,   // the resolved setting of that feature for the context
    require_tor: bool,      // the resolved network.require_tor
}

pub struct EgressPermit {   // capability token: private fields, no public constructor, no Clone
    policy: NetworkPolicy, dest: Destination, transport: Transport, stage: Stage,
    route: Route, bypasses_proxy: bool,
}

impl EgressPermit {
    #[verifier::type_invariant]
    spec fn inv(self) -> bool { permit_safe(self@) }   // the route agrees with the facts it records
}

pub fn route(policy: NetworkPolicy, dest: Destination, transport: Transport, stage: Stage,
             user_action: bool, s: &EgressSettings) -> (r: Result<EgressPermit, Denial>)
    ensures
        r is Ok <==> spec_allowed(policy, dest, transport, stage, user_action, s@),
        r is Ok ==> r->Ok_0@ == spec_permit(policy, dest, transport, stage, s@),
        r is Err ==> r->Err_0@ == spec_denials(policy, dest, transport, stage, user_action, s@);
```

**The `EgressPermit`** (D16 names it; its shape is proposed). The route
is decided when `kyubi-net` builds a client for an account and
destination class, on every redirect hop, and on every request kyubi's
own code makes for a feature, the three points in
[privacy-and-security.md](privacy-and-security.md#the-egress-decision).
`make_http_client` and `kyubi-net`'s request functions take the permit
by value, so no client, feature request or hop exists without a
decision. The permit's type invariant records the facts it was issued on
and its route, and `kyubi-net` reads the route and the destination class
from the permit itself, never from a second argument (proposed).
Requests matrix-sdk makes through the account's client are covered by
that client's permit: for matrix-sdk traffic the token gates building
the client, not each connection the client then opens.

- EG-1. Tor is never direct (D6, D16). For `tor` and `tor-external`,
  every permit's route is `Tor(_)`, never `Direct` and never
  `UserProxy`.
- EG-2. No UDP over Tor (D16). For `tor` and `tor-external`, a request
  with transport `Udp` is denied, whatever the destination and settings.
- EG-3. Third parties only when their setting is on (D16). A
  `ThirdParty` destination is allowed only when `third_party_on` is true
  for the context, under every policy.
- EG-4. Isolation per destination over Tor (proposed;
  privacy-and-security.md's egress property 4). For `tor` and
  `tor-external`, a permit for a `ThirdParty` destination has route
  `Tor(PerDestination)`, so `kyubi-net` must give it a fresh isolation
  token for that destination and never the account's slot
  ([privacy-and-security.md](privacy-and-security.md#isolation-between-accounts-over-tor)).
- EG-5. Homeserver traffic over Tor uses the account's slot (D6), and
  onboarding requests, made before the account exists, use
  `Tor(Throwaway)`, so a failed attempt is not linked to the account
  (inventory row 2).
- EG-6. Proxy accounts. For `proxy`, every allowed request goes through
  `UserProxy`, never `Direct`, and no `Udp` request is allowed, whatever
  its destination, the settings and the user's action: calls were a
  `proxy` account's only use of UDP, and
  [D48](architecture.md#decision-records) (from
  [Q19](open-questions.md#for-the-user), 2026-12-03) never offers them
  to it. `bypasses_proxy` is set exactly for a request the operating
  system carries out, which under `proxy` is the browser alone (EG-9).
  (Amended for D48 and proved 2026-12-05. Before, a `Udp` request was
  allowed for a `ThirdParty` destination whose setting was on, with
  `bypasses_proxy` set so that the UI could warn.)
- EG-7. Require Tor. When `require_tor` is true, every request of a
  `direct` or `proxy` account is denied, which matches NP-4.
- EG-8. No policy, no request (restated 2026-11-29; proposed,
  privacy-and-security.md's egress property 6). The network policy is a
  required argument of `route`, not an `Option`, so no request can be
  put to the decision before the account has a policy, onboarding
  included: the onboarding form calls `route` only after the user has
  chosen one. This is a fact about the signature, enforced by Rust's
  types, not a Verus proof. Earlier drafts took `Option<NetworkPolicy>`
  and proved that every request was denied with none; with the argument
  required, that case cannot be written.
- EG-9. The operating system. An `OperatingSystem` destination that
  makes the OS fetch from the network, such as a revocation fetch or a
  link handed to the browser, is denied for `tor` and `tor-external`
  (inventory rows 8 and 9, proposed). OS paths that kyubi hands
  something to without asking the OS to fetch, such as notifications and
  saved files (OS side channels, row 25; saved files processed by the OS
  or another program, row 27), are not decided by `route`. What they may
  contain is decided by their own components (notifications by component
  10), and any network contact the OS or another program then makes is
  outside kyubi. Added 2026-11-30: the destination names the fetch,
  `OperatingSystem(OsFetch)` with `OsFetch` `Browser` (rows 5 and 9) or
  `Revocation` (row 8), and a revocation fetch is also denied under
  `proxy`, so only `direct` is allowed one.
- EG-10. Determinism and totality. `route` is a function of its inputs
  and never panics, and a denial lists every rule that failed.
- EG-11. Third parties only on a user action (proposed;
  privacy-and-security.md's egress property 5 and its review item 9). A
  `ThirdParty` destination is denied unless `user_action` is true, under
  every policy and whatever `third_party_on` says. With EG-3, a third
  party is reached only when its setting is on for the context *and* the
  request follows an explicit action of the user's.
- EG-12. The stage (proposed). With stage `Onboarding`,
  `OtherHomeserver` and `ThirdParty` destinations and every `Udp`
  request are denied; a `Homeserver` destination (inventory row 2:
  discovery and login) is allowed, and under `tor` and `tor-external`
  its route is `Tor(Throwaway)`. An `OperatingSystem` destination during
  onboarding, such as the OAuth page opened in the browser (row 5), is
  decided by EG-9 as at any other stage. With stage `Account`, no permit
  has route `Tor(Throwaway)`. So an onboarding attempt reaches no host
  but the server being joined and the hosts it names, and a running
  account never borrows a throwaway slot.
- EG-13. The permit is the only route (proposed). Every `EgressPermit`
  satisfies its type invariant, `permit_safe`, which states that its
  route agrees with the policy, destination, transport and stage it
  records, as EG-1, EG-2, EG-4 to EG-6, EG-9 and EG-12 require. `route`
  is its only constructor. It has private fields and no `Clone`, and the
  functions that use it take it by value. (Unforgeability is Rust
  privacy, as for KS-26.)
- EG-14. UDP under `direct` (2026-11-30). Under `direct`, a `Udp`
  request is allowed only for a `ThirdParty` destination; with EG-3 and
  EG-11, only one whose setting is on, after a user action, and never a
  homeserver.
- EG-15. IPv4 only (2026-12-01,
  [D43](architecture.md#decision-records)). `EgressSettings` gains
  `ipv4_only`, the resolved `network.direct.ipv4_only`. A permit records
  an address family: under `direct` with `ipv4_only` true it is `Ipv4`,
  and `kyubi-net` binds the client to IPv4. In every other case it is
  `Any`, since `tor`, `tor-external` and `proxy` connect only to their
  configured endpoint. The family changes no allow or deny answer.

#### Redirect hops

reqwest follows redirects inside the client, where neither matrix-sdk
nor `kyubi-net` sees the hop. Every client therefore gets
`redirect::Policy::custom`, whose closure asks `kyubi-core::egress` and
follows the hop exactly when the answer says so
([Redirects](privacy-and-security.md#the-one-http-client-constructor);
privacy-and-security.md's egress property 7; the rules are
**proposed**). The closure keeps the `EgressPermit` its client was built
with and converts each attempt into plain data: the URL that answered
with the redirect and the URL it names, each split into scheme, host and
port by a URL library (EX-5), and the number of URLs the chain has
requested. The rule was listed under
[Decisions without a section yet](#decisions-without-a-section-yet)
until 2026-12-01, when it was folded in here and proved (ledger entry
"Network decisions (redirect hops, the SOCKS port) and screen-capture
exclusion"). The proof is of the decision: `kyubi-net` does not set the
policy yet ([TODO.md](../TODO.md)).

On 2026-12-12 the owner's answer to
[Q119](open-questions.md#for-the-user) refused two of the hops these
rules left followed ([D78](architecture.md#decision-records)). EG-25 and
EG-26, below, are specified and frozen, and were proved the same day
(ledger entry "Network decisions (two more refused hops, another
server's media), verified").

*Sketch (as verified on 2026-12-01; `off_onion` as specified on
2026-12-12):*

```rust
pub const MAX_REDIRECT_HOPS: usize = 10;
pub struct HopRefusals { pub unsplit: bool, pub downgrade: bool, pub off_onion: bool,
                         pub other_host: bool, pub too_many: bool }
pub struct HopAnswer { pub follow: bool, pub refusals: HopRefusals }

pub fn redirect_hop(permit: &EgressPermit, from: Option<&UrlParts>, to: Option<&UrlParts>,
                    chain_len: usize) -> (r: HopAnswer)
    ensures r == spec_hop(permit@.route, hop_url(from), hop_url(to), chain_len as int);
```

`from` is the last of reqwest's `Attempt::previous()`, `to` is
`Attempt::url()`, and `chain_len` is `previous().len()`: the URL the
request began with and every hop followed since. `UrlParts` is the type
of
[Account policy and accepted URLs](#account-policy-and-accepted-urls).
The shell passes each scheme and host as the URL library gives it, and
passes `None` for a URL that does not split because it has no host.

- EG-16. No downgrade. A hop from `https` to `http` is refused unless
  the next host ends in `.onion`, on every route and wherever the hop
  stands in its chain. Over Tor to a clear-web host such a hop would
  send the request to the exit in plain text; an onion homeserver is
  reached over `http` (NP-1). The rule reads the two schemes and the
  next host and nothing else, and it refuses nothing else: a hop from
  `http` to `http` is no downgrade, and neither is one from `https` to
  `https`.
- EG-17. An isolated slot stays on its host. When the permit's route is
  `Tor(PerDestination)`, a hop whose next host is another host than the
  current one is refused. By EG-4 that route is exactly the one of a
  `tor` or `tor-external` permit for a third party, so the client such a
  permit builds never follows a hop to another host. Along a chain every
  hop of which was followed on that route, every URL is on the host of
  the first. On every other route the rule refuses nothing: an account's
  slot follows a hop to another host, as a CDN redirect needs (inventory
  row 3). *Superseded in part on 2026-12-12 by EG-26:* which hosts are
  one host to this rule. It compared them as NP-1 does, without their
  trailing dots; EG-26 counts the dots. What the paragraph says of the
  route, of EG-4, of a followed chain and of every other route stands.
- EG-18. The hop limit. A hop is refused when `chain_len` is more than
  `MAX_REDIRECT_HOPS = 10`, so a chain follows at most ten hops: a chain
  every hop of which was followed holds at most eleven URLs. Ten is
  reqwest's default, `Policy::limited(10)`, which follows while
  `previous().len()` is at most 10 (`src/redirect.rs` of reqwest 0.13.5,
  read in the registry on 2026-12-01). A custom policy replaces that
  limit, so the core enforces it. matrix-sdk 0.20.0's own client sets no
  redirect policy (no file under its `src/` names one, searched the same
  day), so with the same limit a kyubi client follows a chain exactly as
  far as any matrix-rust-sdk client does
  ([D23](architecture.md#decision-records)).
- EG-19. Unsplit URLs (proposed by the proof task, 2026-12-01). A hop
  whose current or next URL is `None` is refused, so the shell has no
  failure path of its own that could follow a hop. The two rules that
  read the URLs then say nothing.
- EG-20. Determinism and totality. `redirect_hop` has no precondition,
  never panics and depends only on its arguments. A refusal lists every
  rule that failed, each flag set exactly when its own rule fails, and
  the hop is followed exactly when no flag is set. Since 2026-12-12
  there are five flags, EG-25's `off_onion` among them.
- EG-25. No plain hop off an onion host (added 2026-12-12 for the
  owner's answer to Q119; proved the same day). A hop from `http` on a
  host that ends in `.onion` to `http` on another host is refused, on
  every route and wherever the hop stands in its chain, and the refusal
  says so with a flag of its own, `off_onion`. The request to the onion
  service was encrypted by Tor; the next one would be plain HTTP to a
  host the service chose. The rule reads the two schemes and the two
  hosts and nothing else, and the two hosts are compared as NP-1
  compares them, without their trailing dots. It refuses nothing else: a
  hop that starts on a host that does not end in `.onion`, a hop that
  stays on its host, a hop that starts at `https` and a hop that goes to
  `https` are none of its business. The two hops the answer keeps
  followed are stated as kept: within the hop limit and off an isolated
  slot, a hop to a host that ends in `.onion` from one that does not is
  followed, whatever the schemes, and so is a hop from `http` to `http`
  that starts on a host that does not end in `.onion`, to another host
  too, which the leak harness relies on.
- EG-26. On an isolated slot a trailing dot makes another host (added
  2026-12-12 for the same answer; it supersedes EG-17's comparison of
  hosts; proved the same day). On the route `Tor(PerDestination)` the
  current and the next host are one host exactly when they are the same
  bytes with `A` to `Z` folded: every trailing dot is counted. So a hop
  from `host` to `host.` is refused there, and so is the hop back. The
  rule refuses every hop EG-17 refused, since two hosts that are the
  same bytes are one host without their trailing dots too. Along a chain
  every hop of which was followed on that route, every URL's host is the
  first one's, dots and all. Every other rule compares as before: the
  `.onion` tests of EG-16 and EG-25, EG-25's "another host" and EG-21's
  slot of a host read a host without its trailing dots.

Each of the two is stated twice
([D77](architecture.md#decision-records)). `redirect_hop`'s `ensures`
holds the mirror, `r == spec_hop(..)`, and beside it each flag's rule
written out over the arguments, the stronger conclusion for a third
party's client over Tor, and the two hops the answer keeps followed. In
another form:

- `lemma_eg25_no_plain_hop_off_an_onion_host`: the flag's cases over the
  schemes and the hosts, and the four kinds of hop the rule leaves
  alone;
- `lemma_eg25_off_onion_reads_schemes_and_hosts`, a relation between two
  hops: the flag is the same whenever the schemes and the hosts are,
  whatever the route, the ports and the place in the chain, and a hop
  from one onion host to another is refused;
- `lemma_eg25_hops_the_answer_keeps_followed`: the answer's two kept
  hops, over the specification;
- `lemma_eg26_a_trailing_dot_is_another_host`, a relation between the
  two comparisons: one host to an isolated slot is one host to NP-1, so
  what EG-17 refused is refused; and a host and the same host with a dot
  added are one host to NP-1, two to an isolated slot, refused there in
  both directions and by this rule on no other route;
- the lemmas of EG-17, EG-19 and EG-20, restated for five flags and for
  the new comparison (`lemma_eg17_isolated_slot_stays_on_its_host`,
  `lemma_eg17_third_party_over_tor_stays_on_its_host`,
  `lemma_eg17_followed_chain_stays_on_one_host`,
  `lemma_eg19_unsplit_url_is_refused`,
  `lemma_eg20_refusal_lists_every_failed_rule`,
  `lemma_eg20_plain_hops_are_followed`). The last now says exactly which
  `http` to `http` and `https` to `https` hops are followed.

Readings made on 2026-12-12 where the answer was silent, for the owner
to confirm ([Q264](open-questions.md#for-the-user)):

- **Another onion host is another host.** The answer says "to `http` on
  another host", and EG-25 reads it as written: a plain hop from one
  onion host to another onion host is refused, though Tor would encrypt
  that request too. The narrower reading refuses only a hop to a host
  that does not end in `.onion`.
- **A hop to `https` is left alone.** From `http` on an onion host to
  `https` on another host is followed off an isolated slot, as before:
  the answer names `http`, and the next request is encrypted.
- **Every isolated slot, not `tor-external` alone.** The answer names
  `tor-external`, where no helper stands between the client and Tor. The
  rule reads the route, which is the same under `tor`; there the
  helper's pin, which compares bytes exactly (SX-9), refuses the hop
  already, so the two policies now agree in the core as well.
- **Letters still fold.** To an isolated slot `Host` and `host` are one
  host; only dots are counted. The helper's pin does not fold, and stays
  the stricter of the two.
- **EG-21 is not changed.** A request to `host.` still takes the
  isolated slot of `host`, since `isolated_slot` compares without
  trailing dots; only the redirect between the two is refused.

Readings fixed by proof (2026-12-01):

- **The core compares.** Schemes and hosts compare as in NP-1: UTF-8
  bytes with `A` to `Z` folded, a host without its trailing dots, and
  `.onion` by NP-1's `onion_host`. So `Example.ORG.` and `example.org`
  are one host, the shell lowercases nothing, and `http://name.onion.`
  is an onion host here as it is for NP-1, with the same condition
  (TODO.md): the name that reaches Tor must be read as an onion address.
  The helper's per-destination pin compares bytes exactly (SX-9), so it
  is the stricter of the two barriers.
- **"Isolated" is read from the permit**, not passed as a flag: the hop
  is asked under the permit the client was built with, as
  [The egress route](#the-egress-route) has `kyubi-net` read the route
  from the permit itself.
- **The host alone.** EG-17 compares hosts, not ports or schemes, as the
  helper's pin does. The ports of both URLs play no part in any rule.
- **Independent flags.** A hop that fails several rules has several
  flags set, as a `Denial` has.

Not covered by these rules, and so followed (for the owner; TODO.md): a
hop from an `http` onion URL to an `http` clear-web URL, which is no
`https` to `http` hop; a hop to an `.onion` host by a `direct` or
`proxy` client, which NP-2 would refuse of a homeserver; and a hop to a
scheme other than `http` and `https`, which reqwest 0.13.5 itself
refuses after the policy has answered.
*Superseded in part on 2026-12-12 by the owner's answer to Q119:* the
first of these is refused by EG-25, with every other plain hop from an
onion host to another host, and the second stays followed, as the answer
says.

#### Link actions

Which action a clicked link gets is a `kyubi-core::egress` function of
the parsed scheme and host and the account's network policy
([Links and permalinks](privacy-and-security.md#matrix-leak-controls),
D15; every rule here is **proposed**). The shell splits the URL with a
URL library (EX-5), runs component 4's parser on `matrix:` and
`https://matrix.to/#/` links, calls the core, and carries out the
answer: navigates in the app, shows the confirmation with the full URL,
copies the link, or does nothing. Opening in the system browser is
egress inventory row 9; permalinks are row 10.

*Unchecked sketch:*

```rust
pub struct LinkFacts {
    scheme: String, host: String,          // split by a URL library (EX-5)
    matrix: Option<MatrixUri>,             // Some when component 4 accepted it as a matrix: or matrix.to link
    unc_path: bool,                        // a \\host\share path or a file: URL
}
pub enum LinkAction { OpenInApp(MatrixUri), Confirm { bypasses_proxy: bool }, CopyOnly, Refuse }

pub fn link_action(link: &LinkFacts, policy: NetworkPolicy, require_tor: bool) -> (r: LinkAction)
    ensures r@ == spec_link_action(link@, policy, require_tor);
```

- LA-1. Matrix links stay in the app. When `matrix` is `Some(u)`, the
  answer is `OpenInApp(u)` under every policy, and nothing is fetched. A
  `matrix.to` link the parser rejects is an ordinary `https` link
  (HS-3).
- LA-2. Tor accounts never reach the browser. For `tor` and
  `tor-external`, every link that LA-1 does not open in the app gets
  `CopyOnly` or `Refuse`, never `Confirm`.
- LA-3. `magnet:` is copied. A `magnet` link gets `CopyOnly` under every
  policy, because a torrent client's DHT exposes the address.
- LA-4. Local paths are refused. A `file:` URL or a UNC path gets
  `Refuse` under every policy.
- LA-5. Known schemes are confirmed. Under `proxy` and `direct`, with
  `require_tor` false, a link whose scheme is `https`, `http`, `ftp` or
  `mailto` (the schemes HS-2 keeps, less `magnet`) gets `Confirm`, with
  `bypasses_proxy` set exactly under `proxy`. Every other scheme gets
  `Refuse`. Schemes compare ASCII case-insensitively.
- LA-6. Agreement with the route. `Confirm` hands the link to the
  operating system, so `link_action` returns it only where `route` would
  allow an `OperatingSystem(Browser)` destination over `Tcp` for the
  same policy and the same `require_tor` (EG-7, EG-9). For that,
  `link_action` takes the resolved `network.require_tor` as a third
  argument, and while it is true returns `CopyOnly` for every link it
  would otherwise `Confirm`; links it refuses stay refused (reading of
  2026-12-01, below).
- LA-7. Determinism and totality. `link_action` never panics and depends
  only on its inputs.

What a link that LA-1 opens in the app then opens, and the action of a
link in a panel whose policy the shell does not know, are
`kyubi-core::egress::open`, specified and verified 2026-12-05 (ledger
entry "Network decisions (what a Matrix link opens)"). The actor of the
panel's account reads the link with component 4's parser and collects,
from what its client holds and without a request, the rooms the link's
identifier names: the room with that ID, the rooms that carry that
alias, or the direct rooms with that user, each with whether the account
has joined it.

*Sketch (as verified):*

```rust
pub struct HeldRoom { pub room: u64, pub joined: bool }
pub enum LinkOpens { Room { room: u64, event: bool }, AskJoin, AskChat, Join, Chat }
pub fn link_opens(uri: &MatrixUri, held: &[HeldRoom], confirmed: bool) -> (r: LinkOpens)
    ensures r == spec_link_opens(uri@.kind, uri@.event is Some, held@, confirmed);

pub enum PanelPolicy { Known { policy: NetworkPolicy, require_tor: bool }, Unknown }
pub fn link_action_for(link: &LinkFacts, policy: PanelPolicy) -> (r: LinkAction)
    ensures r == spec_link_action_for(link@, policy);
```

- LA-8. A joined room opens (added 2026-12-05). Where the account has
  joined one of the rooms held for the link, `link_opens` answers that
  room: the first joined one in the order given, whatever the link's
  kind and whatever `confirmed` says, with whether the link names an
  event to select there. A room is answered in no other case, so a link
  never opens a room the account has not joined.
- LA-9. Nothing starts without asking (added 2026-12-05). Where the
  account has joined none of the rooms, the answer is a question:
  `AskJoin` for a link to a room, `AskChat` for a link to a user. `Join`
  and `Chat` are answered only when the caller passes the user's
  confirmation, and never while a joined room is held.
- LA-10. The action and the routing servers change nothing (added
  2026-12-05). The answer reads the link's kind and whether it names an
  event. A link's `action=join` or `action=chat` joins nothing and
  starts nothing by itself: the user is asked with or without it.
- LA-11. A panel whose policy is not known (added 2026-12-05).
  `link_action_for` is `link_action` under the panel's policy where the
  shell knows it. Where it does not, the answer is the one under `tor`
  with `network.require_tor` on: a Matrix link, and no other, opens in
  the app, and no link is confirmed, so none reaches the browser. For
  every policy the panel might have, that answer is the policy's own
  except that what the policy would confirm is copied.

Where the design did not speak, these readings were made on 2026-12-05
(run F7), for the owner to confirm. The first joined room wins where
several are held for one link: several direct rooms with one user, or
several rooms under one alias. A link to an event in a room the account
has not joined asks about the join like any link to the room. A link's
`action` never saves the question. A panel whose policy is not known is
the strictest panel, and the shell knows no panel's policy yet.

**Not proved.** That the URL library splits the URL the way the browser
will read it; that the shell copies or opens exactly the URL the
confirmation showed; that the linkifier never makes a `file:` URL or UNC
path clickable in the first place; what the browser or mail client then
does. For LA-8 to LA-10: that the actor gives every room its client
holds for the identifier, in the client's order, with the membership the
client holds, and reads none from the server; that an alias found among
the client's rooms still names that room; that the shell opens the room
answered through the panel's own account; and that it joins or starts a
chat only on `Join` or `Chat`, having passed `confirmed` only after the
user agreed to that link. No dialog asks yet: the shell passes false and
shows each question as a refusal. For LA-11: that the shell passes
`Known` only with the policy of the panel's own account.

#### Isolated slots

Under `tor` and `tor-external` a third party never rides the account's
slot (EG-4): it gets an isolated slot, one for each pair of an account
and a destination host
([Isolation between accounts over Tor](privacy-and-security.md#isolation-between-accounts-over-tor),
[The egress decision](privacy-and-security.md#the-egress-decision)).
Which slot a request takes is `kyubi-core::egress::isolated_slot`,
specified on 2026-12-07 by the verus-specifier (ledger entry "Network
decisions (isolated slots, ICE servers, previews and media)"), and
proved by the verus-prover the same day. Nothing calls it yet:
`kyubi-net` refuses a `Tor(PerDestination)` route as not wired.

*Sketch (as specified):*

```rust
pub struct HeldSlot<'a> { pub id: u64, pub acct: AcctId, pub host: &'a [u8] }
pub enum SlotChoice { NotIsolated, NoHost, Reuse(u64), Open }
pub fn isolated_slot(permit: &EgressPermit, held: &[HeldSlot<'_>], acct: AcctId, host: &[u8])
    -> (choice: SlotChoice)
    ensures
        choice is NotIsolated <==> permit@.route != Route::Tor(Slot::PerDestination),
        choice is NoHost <==> /* isolated route */ && dotless(host@).len() == 0,
        choice matches SlotChoice::Reuse(id) ==> /* the first held slot of this account and host has this ID */,
        choice is Open <==> /* isolated route, a host */ && spec_first_serving(held@, acct, host@, held@.len()) is None;
```

A `HeldSlot` is one isolated slot `kyubi-net` has opened or is opening:
the random ID it is registered with the helper under, and the account
and the destination host it was opened for. The credentials stay in the
shell, which draws them, because randomness is I/O.

- EG-21. The slot of an account and a host. Under a permit whose route
  is not `Tor(PerDestination)` the answer is `NotIsolated`, so no
  isolated slot is used or opened but for a third party over Tor. A
  destination whose host is empty once its trailing dots are gone gets
  `NoHost`, and the request is not made. Otherwise the answer is `Reuse`
  with the ID of the first held slot that was opened for the same
  account and the same host, and `Open` exactly when the list holds
  none. Hosts are compared as the redirect rule compared them until
  2026-12-12 (EG-17; EG-26 has counted the dots there since, and this
  property was not changed with it,
  [Q264](open-questions.md#for-the-user)): ASCII case-insensitively,
  without their trailing dots. So a request never takes a slot opened
  for another account or for another host; no second slot is opened for
  a pair that holds one; two requests answered with one slot come from
  one account and name one host; and once the slot a request opened
  stands in the list, the same account's next request to that host
  reuses a slot.

**When the shell asks.** The list is state the shell holds, so the
property above is only as good as the rule for keeping it. `kyubi-net`
keeps one list of the isolated slots it has opened or is opening. Before
every request under a `Tor(PerDestination)` permit it asks with the list
as it stands, and acts on the answer in the same synchronous step,
before any await. On `Open` it draws the slot's ID and credentials and
adds the entry at once, so that a second request for the pair, which may
come before the helper has registered the slot, is answered `Reuse` and
no pair gets two slots. On `Reuse` it takes the slot with that ID. A
request on a slot whose registration is still under way waits for it,
and fails when the registration fails or when the list no longer holds a
slot of that ID; it never goes out on another slot. An entry leaves the
list when its registration failed and when the view that needed the slot
closes (`remove_client`), and only then; a helper restart registers the
entries again and removes none. Two runs were walked through this rule
before the specification was frozen. Two requests for one pair that
arrive together: the first gets `Open` and its entry is in the list
before the second asks, which gets `Reuse`. A registration that fails:
the entry goes, the requests waiting on it fail, and a new slot is
opened only by a later request, which under EG-11 follows a user action.

Readings made on 2026-12-07, for the owner to confirm:

- The pair is an account and a host, as the design has it. The port and
  the scheme are not part of it, so two services on one host share a
  slot.
- A host is compared as text: an IP literal in two spellings is two
  hosts, and an internationalised name is compared in the form the URL
  library gave it.
- A destination without a host gets no slot, as a redirect to a URL
  without a host is refused (EG-19).
- The answer names a slot by its ID and not by its place in the list, so
  an answer acted on late names a slot that is gone and fails, and never
  points at another pair's slot.
- Should the list hold two slots for one pair, the first is used.

#### ICE servers

No calls module exists ([Calls](privacy-and-security.md#calls)). If one
is written, its ICE is relay-only and the relay is reached over TLS or
TCP alone (requirement 3 there): kyubi supplies the ICE server list
itself, and which of the URIs the homeserver or the SFU named survive is
`kyubi-core::egress::ice_kept`, specified on 2026-12-07 with the
isolated slots and proved with them.

*Sketch (as specified):*

```rust
pub struct IceUri<'a> { pub scheme: &'a [u8], pub transport: Option<&'a [u8]> }
pub fn ice_keeps(uri: IceUri<'_>) -> (kept: bool)
    ensures kept == spec_ice_keeps(uri);
pub fn ice_kept(uris: &[IceUri<'_>]) -> (kept: Vec<usize>)
    ensures kept@.map_values(|i: usize| i as int) == spec_ice_kept(uris@, uris@.len());
```

An `IceUri` is one URI as the shell split it (EX-5): its scheme, and the
value of its `transport` parameter or none.

- EG-22. Only relays over TLS or TCP are kept. A URI is kept exactly
  when its scheme is `turns` and it names no transport or names `tcp`,
  or its scheme is `turn` and it names `tcp`. Everything else is
  dropped: `stun` and `stuns`, a `turn` URI without a transport (which
  means UDP), any URI that names `udp` or a transport kyubi does not
  know, and any other scheme. `ice_kept` names the kept URIs by their
  places in the list, each once and in the list's order.

Readings made on 2026-12-07, for the owner to confirm:

- A `turns` URI with `transport=udp` is dropped. The design's sentence
  keeps "only `turns:` URIs and `turn:` URIs with `transport=tcp`", and
  its heading is "TURN over TLS or TCP only"; `turns` over UDP is DTLS
  (RFC 7065, recalled and not re-read), which the heading rules out.
- Scheme and transport are compared ASCII case-insensitively.
- The filter reads no network policy. That a calls module never runs for
  a `tor`, `tor-external` or `proxy` account is the gate's, the derived
  policy value's and the route's (GT-3, SR-15, EG-2, EG-6).
- An empty answer is an answer: a relay-only call then has no relay.
  Whether the call is refused is not decided here.

#### Previews and media

Two requests to the account's own homeserver are allowed by the route
(inventory rows 3 and 4) and still not always made
([URL previews, Media and avatars](privacy-and-security.md#matrix-leak-controls)).
Whether they are made is `kyubi-core::egress::preview_requested` and
`media_loads`, specified on 2026-12-07 with the isolated slots; both
verify as specified.

On 2026-12-12 the owner's answer to
[Q160](open-questions.md#for-the-user) made the item's server an input
([D78](architecture.md#decision-records)). EG-27, below, is specified
and frozen, and was proved the same day (the same ledger entries as
EG-25 and EG-26).

*Sketch (as specified; `own_server`, `other_servers` and
`own_media_server` on 2026-12-12):*

```rust
pub fn preview_requested(setting: &Read<bool>, encryption: RoomEncryption) -> (requested: bool)
    ensures requested <==> *setting == Read::Value(true) && encryption is NotEncrypted;

pub enum MediaKind { Media, Avatar }
pub struct MediaItem { pub autoload: Read<Autoload>, pub previews: MediaPreviews,
                       pub invite_avatars: InviteAvatars, pub join_rule: JoinRule,
                       pub membership: Option<Membership>, pub kind: MediaKind,
                       pub own_server: bool, pub other_servers: Read<bool>, pub clicked: bool }
pub fn media_loads(item: &MediaItem) -> (loads: bool)
    ensures loads == spec_media_loads(*item), item.clicked ==> loads,
            loads && !item.clicked ==> item.own_server || item.other_servers == Read::Value(true);
pub fn own_media_server(item_server: &[u8], account_server: &[u8]) -> (own: bool)
    ensures own <==> item_server@.len() > 0 && item_server@ == account_server@;
```

`Read` and `RoomEncryption` are component 10's (`kyubi-core::notify`),
`Autoload`, `MediaPreviews`, `InviteAvatars` and `JoinRule` component
2's (SR-19), and `Membership` component 14's.

- EG-23. A URL preview. `preview_requested` takes what reading
  `privacy.url_previews.server` gave for the room and what the client
  knows of the room's encryption. A preview is asked of the homeserver
  exactly when the setting was read as on and the room is known not to
  be encrypted. So none is requested in an encrypted room whatever the
  setting says, none in a room whose encryption is not known, and none
  while the setting is off or could not be read.
- EG-24. One media item. `media_loads` takes the item's facts. A click
  on the item always loads it. Without one, the item loads by the
  autoload value in force: `privacy.media.autoload` as it was read,
  `never` when the read gave no value, met with the homeserver's
  constraint for the room as SR-19 says (the function computes the meet
  itself, so the shell cannot pass a value the constraint was not
  applied to). Under `never` nothing loads. Under `joined` an item loads
  exactly when the account has joined the item's room, so media and
  avatars of an invite, of a room preview, of the room directory and of
  a room the account left or is banned from wait. Under `all` everything
  loads but the avatar of an invite while the homeserver's setting for
  invite avatars is off. The homeserver's settings only hold items back:
  an item that loads without a click also loads with the constraint `on`
  and invite avatars on. *Superseded in part on 2026-12-12 by EG-27:*
  "the item loads by the autoload value in force" holds for an item of
  the account's own server, and for another server's only where its
  setting is on.
- EG-27. Another server's media (added 2026-12-12 for the owner's answer
  to Q160; proved the same day). `MediaItem` gains two facts:
  `own_server`, whether the item's server is the account's own, and
  `other_servers`, what reading `privacy.media.autoload_other_servers`
  gave for the item's room. That setting is new: a boolean of room scope
  whose default is `true`, so that another server's media loads as the
  account's own does unless the user turns it off, globally or for a
  profile, an account, a space or a room. Without a click, an item that
  another server hosts loads only where the setting was read as on, and
  then exactly as EG-24 says; where it is off, could not be read or was
  not there, the item waits for its click. An item of the account's own
  server does not read the setting. A click loads every item, as before.
  The setting and the server only hold items back: whatever loads
  without a click also loads from the account's own server, and with the
  setting on. `own_media_server` says whose server an item's is: the
  server name of the item's `mxc://` URI and the server name of the
  account's user ID are the same bytes, and are not empty.

EG-27 is stated twice ([D77](architecture.md#decision-records)).
`media_loads` holds the mirror, `loads == spec_media_loads(*item)`, and
beside it the rule as one implication: an item that loads without a
click is the account's own server's, or its setting was read as on. In
another form:

- `lemma_eg27_another_servers_media_waits_for_its_setting`, relations
  between items that differ in one fact: an own-server item answers the
  same under every reading of the setting; with the setting on, the
  answer is the same for either server; changing the server to the
  account's own, or the setting to on, never stops an item loading; and
  where nothing is held back for its server the answer is EG-24's table,
  written out;
- `lemma_eg27_in_values`: seven items of a joined room under the default
  `joined`, each with its answer;
- `lemma_eg27_own_server_is_the_same_name`: `own_media_server`'s rule in
  cases, with two one-byte names that differ in case;
- `lemma_eg24_what_loads_without_a_click`, restated with the server and
  the setting under `joined` and under `all`.

Readings made on 2026-12-12 where the answer was silent, for the owner
to confirm ([Q264](open-questions.md#for-the-user)):

- **A setting that cannot be read holds back.** The default `true` is
  what the settings layer resolves when nothing is set. A read that
  failed, and a read with nothing to read, hold another server's media
  back, as the same two give `never` for `privacy.media.autoload`
  (EG-24).
- **The account's own server is the server name of its user ID**,
  compared with the server name of the item's `mxc://` URI. It is not
  the host of the homeserver's URL, which differs wherever a server
  delegates.
- **Byte for byte.** `Example.org` and `example.org` are two servers
  here, and so are a name with a port and the same name without one. A
  server name that kyubi and the homeserver spell differently makes the
  account's own media count as another server's, which only matters once
  the setting is off, and then holds back more, not less.
- **No server is another server.** An item whose URI names no server is
  not the account's own.
- **Avatars too.** The setting covers every `MediaItem`, an avatar as
  much as an image, since each is fetched by its `mxc://` URI.

Readings made on 2026-12-07, for the owner to confirm:

- A room whose encryption is not known counts as encrypted for a
  preview, as it does for a notification (NT-11).
- A click loads the item under `never` too, and under the homeserver's
  `off`: both say what loads by itself.
- An item of no room has no membership and waits under `joined`: an
  entry of the room directory, as the design says, and also a user's
  avatar shown outside any room and the account's own. Whether those
  should load, and whether media hosted on another server should load
  only on a click, at least for a Tor account, is
  [Q160](open-questions.md#for-the-user); the item's server is not an
  input yet.
- The avatar of an invite is an avatar shown for a room the account is
  invited to, the room's or the inviter's. configuration.md notes that
  the default `joined` already keeps it from loading; under `all` the
  homeserver's `invite_avatars = off` is what holds it back.

#### Account policy and accepted URLs

*Unchecked sketch:*

```rust
pub struct UrlParts { scheme: String, host: String, port: u16 }   // split by a URL library (EX-5)
pub struct HarnessServer { scheme: String, host: String, port: u16 }
pub enum Environment { Plain, Tails, Whonix }

pub fn policy_check(homeserver: &UrlParts, policy: NetworkPolicy, proxy: Option<&UrlParts>,
                    require_tor: bool, env: Environment, harness: &[HarnessServer]) -> (r: PolicyAnswer)
    ensures r@ == spec_policy(homeserver@, policy, proxy.map(|p| p@), require_tor, env, harness@);
pub fn classify_environment(found: &EnvFindings) -> (e: Environment)
    ensures e == spec_classify(found@);
```

Since 2026-12-07 (NP-9) `policy_check` takes the resolved
`network.tor.detect_environment` after `env`, and
`env_in_force(env, detect_environment)` gives any other code the system
the rules read.

`PolicyAnswer` says whether the homeserver URL is accepted, which
policies the account may have, whether it may start, the onboarding
preselection, and every reason for a refusal. The rules are
[privacy-and-security.md](privacy-and-security.md#network-policies)'s.

- NP-1. Homeserver URLs. With an empty `harness` list, a homeserver URL
  is accepted exactly when its scheme is `https`, or its scheme is
  `http` and its host ends in `.onion`
  ([Onion homeservers](privacy-and-security.md#onion-homeservers)). With
  a non-empty list, a homeserver URL is accepted exactly when its
  scheme, host and port equal one entry's, `http` included, and every
  other homeserver is refused, `https` and `.onion` ones too, so a build
  pointed at the harness cannot log in to a real server (proposed, the
  harness allowlist that D19 introduced and
  [D26](architecture.md#decision-records) keeps dev-only). Scheme and
  host compare ASCII case-insensitively, and the port is the one the URL
  names or its scheme's default (proposed). D26 and
  [testing-and-automation.md](testing-and-automation.md#harness-homeservers-and-the-https-rule)
  propose the list as the answer to
  [Q74](open-questions.md#settled-by-a-test-or-prototype), answered by
  the M2 harness on 2026-11-30 (`kyubi-matrix`'s account tests and the
  T1a tier); whether onion homeservers work end to end is
  [Q14](open-questions.md#settled-by-a-test-or-prototype). Added
  2026-11-30: a host is read without its trailing dots for every rule,
  so `name.onion.` is an onion host, and a harness entry admits a
  homeserver only when the entry's scheme is `http` or `https`.
- NP-2. Onion homeservers. An account whose homeserver host ends in
  `.onion` may have only `tor` or `tor-external` (fail-closed rule 4).
- NP-3. Proxy URLs. `tor-external` accepts only `socks5h`. `proxy`
  accepts `http`, `https` and `socks5h`. `socks5` and `socks4` are never
  accepted, because they resolve names locally.
- NP-4. Require Tor. When `network.require_tor` resolves true, an
  account whose policy is `direct` or `proxy` may not start, and
  onboarding offers only `tor` and `tor-external`.
- NP-5. Tails and Whonix. When the environment is `Tails` or `Whonix`,
  `tor` is refused, because it would be Tor over Tor, and onboarding
  preselects `tor-external`; otherwise it preselects the resolved
  `network.default_policy` when that is allowed, and `tor` when it is
  not (2026-11-30), so the preselection is always an allowed policy.
  `policy_check` takes the default as an argument.
- NP-6. Environment. `classify_environment` returns `Whonix` exactly
  when a Whonix-Workstation marker was found, `Tails` exactly when the
  Tails marker was found and no Whonix marker was, and `Plain`
  otherwise. The `TOR_SOCKS_*` variables never change the
  classification; they only prefill a new account's endpoint field. The
  marker list is
  [privacy-and-security.md](privacy-and-security.md#tails-and-whonix)'s.
- NP-7. Determinism and totality. Both functions never panic, and a
  refusal lists every rule that failed.
- NP-8. The SOCKS port (2026-12-01). A `tor-external` account whose
  SOCKS URL names no port is refused, with a flag of its own,
  `proxy_port`. Kyubi connects to that endpoint itself, and `socks5h`
  has no default port that says where the user's Tor listens. So a
  `tor-external` account that may start has a `socks5h` URL with a port.
  No other policy's URL is asked for one: `proxy` hands its URL to
  reqwest, and `tor` and `direct` read none. The shell passes the port
  as `Option<u16>`, exactly what the URL library reports. url 2.5.9's
  `Url::port()` is `None` when the URL has no digits after the host, and
  also when the port is the default of `http`, `https`, `ws`, `wss` or
  `ftp` (`parse_port` and `default_port` in `src/parser.rs`, read in the
  registry on 2026-12-01). That second case touches only schemes NP-3
  already refuses for `tor-external`. A named port of 0 is not refused;
  a connection to it fails.
- NP-9. Detection decides whether the markers count (added 2026-12-07,
  specified by the verus-specifier; ledger entry "Network decisions
  (detection as an input of the account policy)"). `policy_check` takes
  the resolved `network.tor.detect_environment` beside the system the
  markers classify as. While the setting is on, its answer is the one
  NP-1 to NP-8 give for that system. While it is off, its answer is the
  one for a plain system, whatever the markers say: `tor` is among the
  allowed policies, no account is refused as Tor over Tor, and
  onboarding preselects the default policy when that is allowed and
  `tor` when it is not. No other part of the answer reads the setting.
  `env_in_force` gives the same system to any other code that asks which
  system kyubi runs on, and it is the system the derived policy values
  read: `network.require_tor` becomes a derived policy value exactly
  when the system in force is Tails or Whonix (SR-15), so the two
  decisions cannot disagree on whether kyubi is on Tails.

Readings fixed by proof (2026-11-30, the ledger entry "Network decisions
(egress route and account policy)"). EG-1 to EG-13 and NP-1 to NP-7 are
proved in `kyubi-core::egress` and `kyubi-core::network` under these
readings:

- Refusals and denials are sets of flags, each set exactly when its own
  rule fails; "may start" is "no refusal flag set". The policies an
  account may have depend on its host, `require_tor` and the
  environment, not on its own policy or proxy.
- Comparison folds `A` to `Z` over UTF-8 bytes, as
  `str::eq_ignore_ascii_case` does, for schemes, hosts, the `.onion`
  suffix and proxy schemes. A URL's port is `Option<u16>`; the core
  supplies 443 for `https` and 80 for `http`.
- `tor-external` and `proxy` need a proxy URL, and its absence is a
  refusal of its own; `tor` and `direct` read none. Only the proxy's
  scheme is read. (Since NP-8, 2026-12-01, whether a `tor-external` URL
  names a port is read too. "May start" is still "no refusal flag set",
  now over eight flags.)
- Every `proxy` permit has route `UserProxy`. (Until D48 a `proxy`
  account could get a UDP permit, which had that route too and
  `bypasses_proxy` set; since 2026-12-05 it gets none.) `bypasses_proxy`
  is set for a `proxy` account's request that the operating system
  carries out. A third party gets `Tor(PerDestination)`; anything else
  gets `Tor(Throwaway)` during onboarding and `Tor(Account)` afterwards,
  so `OtherHomeserver` shares the account's slot (row 29).
- `Destination::ThirdParty` carries no feature ID, and one `UrlParts`
  type serves homeservers, proxies and harness entries.

The readings that failed open were closed on 2026-11-30 (ledger entry
"Network decisions (fail-open readings closed)"): trailing dots, harness
schemes, revocation fetches under `proxy` (EG-9), UDP under `direct`
(EG-14) and the preselection (NP-5). Two changes widen an answer: with
an empty harness list `http://name.onion.` is now accepted, which is
safe only if the name that reaches Tor is classified as an onion address
(TODO.md); and a harness entry matches a host that differs only in
trailing dots. Still open: `network.tor.detect_environment` as an input,
and onboarding asking for the policy before the server name, which
`policy_check` needs together. (The setting became an input on
2026-12-07, as NP-9; the onboarding order is still open.)

Readings made on 2026-12-07 for NP-9, for the owner to confirm. With
detection off kyubi takes the system for a plain one in every rule, so
on Tails a `tor` account may then start, as Tor over Tor: the user
turned detection off, and
[configuration.md](configuration.md#derived-policy-values) already drops
the derived `network.require_tor` in that case. The setting is passed
resolved, as `derived_policy` takes it, which is possible because no
rule sets it. The shell may still read the marker files while detection
is off; what it found then changes no answer.

#### Tor helper restart

*Unchecked sketch:*

```rust
pub enum HelperEvent { Exited { code: Option<i32>, at_secs: u64 }, SpawnFailed { at_secs: u64 },
                       Listening { port: u16 }, Bootstrap { ready: bool, at_secs: u64 },
                       UserRestart }
pub enum Command { CloseGates, Spawn { after_secs: u32, port_hint: u16 }, Resend,
                   RebuildClients, OpenGates, GiveUp { maybe_outdated: bool } }
pub struct LeaseAdmission { pub send_now: bool, pub schedule_open: bool }

pub fn restart_step(s: &SupervisorState, ev: HelperEvent) -> (r: (SupervisorState, Vec<Command>))
    ensures restart_ok(s@, ev, r.0@, r.1@);
pub fn lease_admission(s: &SupervisorState) -> (r: LeaseAdmission)
    ensures r == spec_lease_admission(s@);
pub fn helper_needed(policies: &[NetworkPolicy]) -> (needed: bool)
    ensures needed == spec_helper_needed(policies@);
```

The supervisor in `kyubi-net` turns stdout EOF, child exits, failed
spawns and helper messages into `HelperEvent`s with timestamps, calls
`restart_step`, and carries out the commands in order. When an account
takes a lease, its slots and its connect gate, it asks `lease_admission`
whether to send the lease's `add_client` messages now and whether to
schedule the opening of its gate now. Whoever owns the supervisor asks
`helper_needed`, with the network policy of every account, whether there
is to be a helper at all. The rule is the **Spawn** paragraph and the
**Restart** steps of
[The kyubi-tor helper](privacy-and-security.md#the-kyubi-tor-helper) in
privacy-and-security.md. `SpawnFailed`, `lease_admission` and
`helper_needed` were added on 2026-12-02; until then the supervisor
decided all three itself.

- RS-1. Gates close at once. On `Exited`, the first command closes every
  Tor account's connect gate, before any spawn.
- RS-2. Backoff. The `n`-th consecutive restart waits `min(2^(n-1), 60)`
  seconds.
- RS-3. Giving up. After five exits within ten minutes, the answer is
  `GiveUp` and no `Spawn` follows until `UserRestart`. `maybe_outdated`
  is set exactly when every exit in the run that led to `GiveUp` had
  code 1 and came either before that helper instance's first
  `Bootstrap { ready: true }` event or at most
  `HELPER_OUTDATED_WINDOW_SECS = 120` seconds after it, as step 6 of the
  restart rule in
  [privacy-and-security.md](privacy-and-security.md#the-kyubi-tor-helper)
  sets it (proposed). The state therefore keeps, per instance, the time
  of its first `ready` event, which the `at_secs` of `Bootstrap`
  supplies.
- RS-4. Port. Every `Spawn` carries the last port as its hint. A
  `Listening` event with the same port issues no `RebuildClients`; a
  different port issues it exactly once.
- RS-5. Gates open only when ready. `OpenGates` is issued only on a
  `Bootstrap { ready: true }` event after the last `Listening` and, when
  the port changed, after `RebuildClients`.
- RS-6. Determinism and totality. `restart_step` never panics, and the
  exit history it keeps is bounded.
- RS-7. Failed spawns (added 2026-12-02). A `SpawnFailed { at_secs }`
  event is answered exactly as `Exited { code: None, at_secs }`, in
  every state. So the gates close first (RS-1), the spawn after it waits
  the backoff of that restart (RS-2), and it counts as one of the five
  exits within ten minutes (RS-3). Over a run, replacing every failed
  spawn by an exit without a code at the same time changes no state and
  no command. It is never reported as outdated, which is a reading for
  exit code 1 alone: the `GiveUp` it causes has `maybe_outdated` unset,
  and so has every `GiveUp` while the history the state keeps holds it,
  whatever the code of the exit that makes the supervisor give up.
- RS-8. Lease admission (added 2026-12-02). `lease_admission` answers
  `send_now` exactly when a helper instance has reported its port, and
  `schedule_open` exactly when the gates are open; the helper then has a
  port to open the gate on. No lease is left out. Every `Listening`
  event the supervisor acts on gets `Resend`, and only such an event
  brings it to a state where a lease is sent at once. Over a run from a
  state that does not wait for a ready event, an event that gets
  `OpenGates` comes after a `Listening` event that got `Resend`, with no
  `Exited`, no `SpawnFailed` and no other `Listening` event in between:
  the instance whose readiness opens the gates is the one that `Resend`
  went to. The gates come to be open only by `OpenGates`.
- RS-9. Helper needed (added 2026-12-02). `helper_needed(policies)` is
  true exactly when at least one account has the policy `tor`. So it is
  false for no account, and for `tor-external`, `proxy` and `direct`
  accounts alone; with one more account it is true exactly when it was
  or the new policy is `tor`; and when the only `tor` account goes away
  it is false.

Readings fixed by proof (2026-12-01, ledger entry "Network decisions
(IPv4 family, link actions, helper restart)", which proves EG-15, LA-1
to LA-7 and RS-1 to RS-6):

- EG-15: every `direct` permit issued with `ipv4_only` on is `Ipv4`, UDP
  and operating-system permits included, where `kyubi-net` has no client
  to bind.
- Link actions: the first row that fits decides. A Matrix link opens in
  the app; a UNC path or `file` link is refused; `magnet` is copy-only;
  `https`, `http`, `ftp` and `mailto` get `Confirm` under `proxy` and
  `direct` with `require_tor` off, else copy-only; any other scheme is
  refused. So `Refuse` depends on the link alone, and the policy only
  turns `Confirm` into `CopyOnly`. That is stricter than LA-6's last
  sentence, which said copy-only for every link while `require_tor` is
  on: a local path or an unknown scheme stays refused. `LinkFacts`
  carries a `matrix` flag, which is the shell's claim until the
  `matrix:` URI parser exists (ID-9).
- The restart rule's first spawn is the shell's;
  `SupervisorState::started()` is the state after it. Gates are open
  exactly in `Ready`.
  - Events §13 leaves out spawn nothing and open no gate. An exit after
    giving up only closes gates. A new port while ready closes gates,
    resends, rebuilds clients and waits for a fresh ready event. A ready
    event before `Listening` opens nothing.
  - Restarts count as consecutive until a ready event, a give-up or the
    user's restart, capped at 7. The user's restart spawns at once.
  - The fifth exit gives up when it comes at most 600 s after the fourth
    before it. `maybe_outdated` needs exit code 1 before the first ready
    event or at most 120 s after it.
  - A clock running backwards counts as within either window. Events
    carry no instance identity, so the shell feeds an instance's events
    before its `Exited`.

Readings fixed by proof (2026-12-02, ledger entry "Timing schedule (one
delay) and Network decisions (failed spawns, lease admission, helper
needed)", which proves RS-7 to RS-9):

- A failed spawn is an exit without a code in every phase, the ones it
  cannot physically meet too: with the gates open it closes them, and
  after giving up it gets `CloseGates` alone. The exit it leaves in the
  history has no code, which is what keeps a later give-up from being
  reported as outdated. It leaves the history as any exit does, once
  four exits have come after it. The first spawn is still the shell's:
  if it fails, the shell feeds `SpawnFailed` to the started state.
- The shell feeds one `Exited` or one `SpawnFailed` for a spawn, never
  both.
- Seven clauses of RS-2, RS-3 and RS-5 named `Exited` as the only event
  that spawns after a backoff, gives up, ends `Ready` or gets
  `CloseGates` after giving up. Each now names `SpawnFailed` beside it,
  and says of the four earlier events what it said before. The ledger
  entry lists them, old and new.
- A lease taken while the supervisor waits for a ready event (in
  `Listening`) is sent at once, and its gate waits for `OpenGates`. One
  taken after giving up is neither sent nor scheduled until the user
  restarts Tor and the new instance listens.
- `helper_needed` reads the policies and nothing else. Which accounts
  are in the list, those of every profile or only enabled ones, is the
  caller's.

**Not proved.** That the supervisor feeds `SpawnFailed` exactly when it
could not start an instance; that it keeps a lease where `Resend` reads
it from the moment it asks `lease_admission`, sends it when told and
schedules its gate when told, with a `gate_open_delay` of a fresh seed
(TM-10); that the owner of the supervisor passes `helper_needed` every
account's policy, and starts and stops the helper by its answer; that
`kyubi-net` builds the reqwest client the permit names and that reqwest
honours it, including redirects and every URL shape (the test
`tor_policy_never_connects_directly`,
[fail-closed rules](privacy-and-security.md#fail-closed-rules)); that
every client sets the custom redirect policy, that its closure passes
the attempt's own URLs and count under the client's own permit and
follows only when `redirect_hop` says so, and that reqwest asks the
policy on every hop; that the URL library reports a port exactly when
the URL names one (NP-8, EX-5); that every egress path asks the core,
which rests on the clippy rules, the dependency audits and the egress
review; that the inventory is complete; egress the operating system
makes on its own, such as revocation fetches
([Q76](open-questions.md#settled-by-a-test-or-prototype)) and IME cloud
suggestions ([Q78](open-questions.md#settled-by-a-test-or-prototype));
WebRTC's own candidates
([Q77](open-questions.md#settled-by-a-test-or-prototype)); that the
shell passes NP-1 an empty `harness` list except in a build with
`debug_assertions`, the data-root override in effect and a harness file
in that root, which is tested
([testing-and-automation.md](testing-and-automation.md#harness-homeservers-and-the-https-rule));
that the connect gate refuses connections while closed (EX-4); arti's
isolation between tokens and handles; the URL library's split into
scheme and host (EX-5); that the marker files say what they seem to. For
EG-21: everything the rule under "When the shell asks" says of
`kyubi-net`, which holds the list: that it asks before every request
under a `Tor(PerDestination)` permit and acts on the answer before any
await, adds an entry on `Open` and only then, takes the slot of the ID
on `Reuse`, never sends a request on another slot, and removes an entry
when its registration failed and when its view closes; that the IDs it
draws differ; that the account passed is the one whose request it is and
the host the one the request goes to; and the helper's pin of a
`per_destination` slot, which is `kyubi-socks`'s. For EG-22: that a
calls module passes every URI it was given and hands libwebrtc only
those at the places answered; that the URI's scheme and `transport`
value are split as RFC 7065 reads them (EX-5); that libwebrtc then
allocates no UDP relay. For EG-23 and EG-24: that the one call site of
the preview request and every fetch of media ask first; that the
encryption state, the membership and the join rule passed are those the
client holds for the room the item is shown in; that `clicked` is set
only by the user's action on that item; and what the homeserver does
with a request once it is made. For EG-27: that the shell passes
`own_media_server` the server name of the item's own `mxc://` URI and
the server name of the user ID of the account that shows the item, that
it puts the answer and no other value in `own_server`, and that
`other_servers` is what reading `privacy.media.autoload_other_servers`
gave for the room the item is shown in; none of it is built
([TODO.md](../TODO.md)). For EG-25 and EG-26: nothing beyond what the
paragraph says of the redirect policy. For NP-9: that the shell passes
the resolved `network.tor.detect_environment` of the application scope,
which `kyubi_matrix::account` does since 2026-12-07 (the binary resolves
it at startup and the account manager hands it to every client it
builds; a test in `tests/account.rs` shows a `tor` account on Tails
refused with the setting on and admitted with it off); and that
onboarding asks `env_in_force` before it prefills the endpoint field,
which it does not yet, since no onboarding form exists
([TODO.md](../TODO.md)).

**Effort.** 380 to 700 exec lines; 1,050 to 2,400 proof lines; 2 to 4
weeks (raised on 2026-11-29 from 330 to 600 and 900 to 2,100 for EG-11
to EG-13 and the link actions).

### 14. Room list

**Rewritten for the navigator, 2026-12-04.**
[D38](architecture.md#decision-records) replaced the merged
cross-account room list with the navigator: an account rail, space tabs
and a room tree. [D59](architecture.md#decision-records) dropped the
space list view that would have filtered it. This section now specifies
what the navigator and space edits need, over one account's lists, in
`kyubi-core::room_list` (ledger entry "Room list"). The property numbers
of the merged list are kept and marked: RL-2, RL-4, RL-5 and RL-9 are
withdrawn, RL-1, RL-3 and RL-6 wait for a decision, and RL-7 and RL-8
are proved with the new RL-10 to RL-15. Since 2026-12-05 the account
actor's tab filter asks `tab_lists`, `kyubi-ui`'s navigator asks
`nav_tabs`, the actor's `kyubi_matrix::account::space_edits` takes the
`SpaceEditPermit` by value for the one edit call, and `kyubi-ui`'s
`workspace/nav_tab.rs` asks `kept_tab_after` (RL-16, ledger entry "Room
list (the kept tab over batches)") after every batch of changes to the
browsed account's spaces, which decides by `kept_tab`. The space
browser's offer of `space_editors` is not called yet (TODO.md, "Spaces:
the rest of the module"). RL-20 (`strip_after`, what the tab strip draws
over the same batches) was specified on 2026-12-07 by the
verus-specifier, in the frozen-spec commit "Freeze the spec of the tab
strip over batches (RL-20)" (ledger entry "Room list (the tab strip over
batches)"); the verus-prover proved its one open lemma the same day
(verified), and `kyubi-ui` does not call it yet ([TODO.md](../TODO.md)).

**Status (2026-12-12).** The owner's answer to Q146
([D81](architecture.md#decision-records)) has an add send only
`m.space.child` unless the user ticks the add dialog's option, which
also makes the space the child room's canonical parent. RL-21
(`parent_offered`) and RL-22 (`space_add_permit`, `SpaceAddPermit`) were
specified that day by the verus-specifier, in the frozen-spec commit
"Freeze the spec change of a space child's parent (RL-21, RL-22)"
(ledger entry "Room list (a space child's parent)"), and proved by the
verus-prover the same day against that spec, unchanged. RL-15 is
superseded in part and marked so; `space_edit_permit` and its proof are
untouched, and a removal still goes under its permit. Nothing calls the
new functions yet ([TODO.md](../TODO.md)).

**Purpose.** The navigator browses one account at a time. Which tabs it
shows for the browsed account, which rooms a tab lists, and which tab it
falls back to when the account's spaces change are `kyubi-core`
decisions over the account's own lists
([ui-and-keyboard.md](ui-and-keyboard.md#navigator)): every entry is one
(account, room) context of the browsed account. So is the power-level
check for space edits
([Spaces across accounts](accounts-and-crypto.md#spaces-across-accounts)):
adding or removing a space's child is an action through one account,
offered only for accounts with the needed power level, and the answer
that authorizes it is a capability token
([rule 4](#how-the-shell-uses-the-core)). The functions read plain lists
and name no view, so another navigation view can be built on them (D59).

*Sketch (as verified):*

```rust
pub enum Tab { Outside, Space(u64) }
pub struct RoomFacts { pub room: u64, pub left: bool, pub is_space: bool }
pub struct SpaceList { pub space: u64, pub top_level: bool, pub rooms: Vec<u64> }

pub fn nav_tabs(spaces: &[u64]) -> (tabs: Vec<Tab>)
    ensures tabs@ == spec_tabs(spaces@);
pub fn kept_tab(current: Tab, spaces: &[u64]) -> (tab: Tab)
    ensures tab == spec_kept_tab(current, spaces@);
pub enum TabStep { Wait, Keep, Browse(Tab) }
pub fn kept_tab_after(current: Tab, batch: &[DiffKind], spaces: &[u64]) -> (step: TabStep)
    ensures step == spec_kept_tab_after(current, batch@, spaces@);
pub enum StripStep { Hold, Show }   // RL-20
pub fn strip_after(batch: &[DiffKind]) -> (step: StripStep)
    ensures step == spec_strip_after(batch@),
            step is Hold <==> batch@.len() == 0 || batch@[batch@.len() - 1] is Clear,
            forall|current: Tab, spaces: Seq<u64>|
                step is Hold <==> spec_kept_tab_after(current, batch@, spaces) is Wait;
pub enum Membership { Joined, Left, Invited, Knocked, Banned }
pub fn room_facts(room: u64, membership: Membership, is_space: bool) -> (facts: RoomFacts)
    ensures facts.left == spec_has_left(membership);
pub fn tab_lists(tab: Tab, room: RoomFacts, lists: &[SpaceList]) -> (listed: bool)
    ensures listed == spec_tab_lists(tab, room, lists@);
pub fn tab_entries(tab: Tab, rooms: &[RoomFacts], lists: &[SpaceList]) -> (entries: Vec<usize>);

pub struct EditorFacts { pub account: AcctRef, pub joined: bool, pub power: i64,
                         pub required: i64, pub creators_unlimited: bool, pub is_creator: bool }
pub struct SpaceEditPermit { account: AcctRef, space: u64, .. }   // token

pub fn required_level(level: Option<i64>) -> (required: i64)
    ensures required == spec_required_level(level);
pub fn space_editors(candidates: &[EditorFacts]) -> (offered: Vec<usize>);
pub fn first_editor(count: usize) -> (place: Option<usize>)
    ensures place == spec_first_editor(count);
pub fn next_editor(count: usize, shown: usize) -> (place: Option<usize>)
    ensures place == spec_next_editor(count, shown);
pub fn space_edit_permit(space: u64, candidates: &[EditorFacts], account: AcctRef)
    -> (permit: Option<SpaceEditPermit>)
    ensures permit is Some <==> spec_edit_allowed(candidates@, account);

// Added 2026-12-12 (RL-21, RL-22), specified and proved.
pub enum ParentAsk { ChildOnly, Canonical }
pub enum AddRefusal { Space, Parent }
pub struct SpaceAddPermit { account: AcctRef, space: u64, child: u64, parent: bool, .. }   // token
pub fn parent_offered(in_child: Option<EditorFacts>, account: AcctRef) -> (offered: bool)
    ensures offered == spec_parent_allowed(in_child, account);
pub fn space_add_permit(space: u64, candidates: &[EditorFacts], account: AcctRef, child: u64,
                        in_child: Option<EditorFacts>, ask: ParentAsk)
    -> (r: Result<SpaceAddPermit, AddRefusal>)
    ensures r is Ok <==> spec_edit_allowed(candidates@, account)
                && (ask is ChildOnly || spec_parent_allowed(in_child, account)),
            r matches Err(AddRefusal::Space) <==> !spec_edit_allowed(candidates@, account),
            r matches Ok(permit) ==> (permit@.parent <==> ask is Canonical);
```

Rooms and spaces are the interned keys of the browsed account's actor,
and accounts are the layout's interned accounts. `spaces` holds the
account's top-level joined spaces in the order its actor gives them.
`RoomFacts` is one room of the account's room list: whether the account
has left it (a room it has joined, been invited to or knocked on is not
left) and whether it is a space. A `SpaceList` is what the actor reports
of one joined space, as matrix-sdk-ui's `SpaceFilter` gives it (0.20.0,
`spaces/mod.rs`, read 2026-12-04): for a top-level space its direct
children, and for a space below one every room under it. `EditorFacts`
is what one local account's actor reports of a space: whether the
account has joined it, its power level there, the level the space's
power levels require for `m.space.child`, whether the space's room
version gives creators unlimited power, and whether the account's user
is a creator.

**Properties.**

- RL-1. Coverage of the merged list. *Waits for a decision.* In the
  navigator's all-accounts view each entry is one (account, room)
  context and nothing is folded, so coverage there is RL-13 once for
  each account. The all-accounts rail item is proposed, not accepted
  (D38), and is not specified here.
- RL-2. Folding. *Withdrawn: superseded by D38.* Nothing is folded; a
  room two accounts joined is two entries
  ([Q16](open-questions.md#for-the-user), answered 2026-12-01).
- RL-3. Counts stay per account. *Waits for a decision*, with RL-1: a
  navigator entry is one account's context and has no chip of another
  account, and a room's badge is computed from one account's counts
  (TH-6). The room list shows no counts yet.
- RL-4. Order of the merged list. *Withdrawn: superseded by D38.* A
  tab's entries keep the order of the account's own room list (RL-13).
- RL-5. Opening a shared entry. *Withdrawn: superseded by D38.* An entry
  opens through its own account.
- RL-6. Space union. *Waits for a decision.* D59 dropped the space list
  view the union was for. It would be needed again only if D38's
  all-accounts item is built with one tab for a space two accounts
  joined, which is open (D59).
- RL-7. Space edits. The accounts offered for a space edit are exactly
  those whose power level in the space reaches the level `m.space.child`
  requires, with creators treated as in GT-6: a creator of a room whose
  version gives creators unlimited power is above every level.
  `space_editors` answers with the places of exactly those accounts,
  each once, in the order given. An account that has not joined the
  space is never offered, whatever level is reported for it.
- RL-8. Determinism and totality. All functions have no precondition,
  never panic and depend only on their inputs.
- RL-9. Account-filter override. *Withdrawn: superseded by D38.* The
  navigator has no account filter and no linked account list.
- RL-10. Tab order. The navigator's tabs for the browsed account are the
  pinned tab of rooms outside any space, then one tab for each of the
  account's top-level joined spaces, in the order given.
- RL-11. The pinned tab. It lists exactly the rooms the account has not
  left that are no space and that no space's list holds, at any level.
- RL-12. A space's tab. It lists exactly the rooms and subspaces the
  account has not left that a top-level list of that space holds: the
  space's direct children. A room a space's tab lists is never on the
  pinned tab, and a tab of a space the actor reports no list for lists
  nothing.
- RL-13. Entries. `tab_entries` answers with the places, in the browsed
  account's room list, of exactly the rooms RL-11 or RL-12 lists for the
  tab, each once and in the list's order. Every entry is a room of the
  browsed account's own list.
- RL-14. The kept tab. After the account's spaces change, the navigator
  browses the tab it browsed before exactly when that is still one of
  the account's tabs (RL-10), and the pinned tab otherwise. The answer
  is always one of the account's tabs, so the navigator never stays on
  the tab of a space the account has left.
- RL-15. The edit permit. A `SpaceEditPermit` is issued exactly when the
  candidates name the asked account and every entry that names it may
  edit by RL-7, and it names that account and the space. So an edit goes
  only through an offered account, and where the candidates name each
  account once, through exactly the offered ones. The permit has private
  fields, no public constructor other than `space_edit_permit` and no
  `Clone`, is taken by value by the edit call, and its type invariant
  records, as ghost state, the candidates it was issued under.
  (Unforgeability is Rust privacy, as for KS-26.)
  *Superseded in part on 2026-12-12 by RL-22*
  ([D81](architecture.md#decision-records)): an add goes under a
  `SpaceAddPermit`, which names the child room too and says whether it
  names the child room's `m.space.parent`. What RL-15 says of
  `space_edit_permit` stands as proved, and a removal goes under its
  permit, which names `m.space.child` alone.
- RL-16. The kept tab over batches (added 2026-12-05). The account's
  actor sends the changes to its spaces in batches, and matrix-sdk-ui
  replaces the list with a clear and an append that two batches may
  carry. `kept_tab_after` takes the tab browsed, the kinds of one
  batch's changes in order (the `DiffKind` of component 30) and the
  spaces as they are once the batch is applied. Its answer is `Wait`
  exactly when the batch holds nothing or its last change is a clear:
  the list is being replaced and nothing is decided. Otherwise the tab
  after the step is RL-14's: the answer is `Keep` exactly when the tab
  browsed is still one of the account's tabs, and `Browse` of the pinned
  tab when it is not, so every tab the answer names is one of the
  account's tabs and is not the tab browsed. A replacement split over
  two batches decides as one change: through a first batch that ends in
  a clear the navigator keeps its tab, whatever the list holds in
  between, and the two steps end on the tab one step over both batches
  gives. So the navigator never leaves a tab whose space is still among
  the account's spaces after the append.
- RL-17. Left rooms (added 2026-12-05). `room_facts` makes a `RoomFacts`
  from an account's membership of a room, by the names of matrix-sdk's
  `RoomState`. The room counts as left exactly when the account left it
  or is banned from it, so no tab lists such a room (RL-11, RL-12); a
  room it has joined, been invited to or knocked on is not left.
  matrix-sdk-ui's own filter of rooms not left reads the membership the
  same way (0.20.0).
- RL-18. A missing level (added 2026-12-05). `required_level` gives the
  `required` of an `EditorFacts` from the level the space's power levels
  give for `m.space.child`, or none when the account's actor read no
  level. A level is passed on unchanged. A space without one asks for
  the highest level there is, `i64::MAX`. An account's power reaches
  that only when it is that level itself, so otherwise only a creator of
  a room whose version gives creators unlimited power may edit (RL-7).
  Power levels on the wire are at most 2^53 - 1, and the actor reports a
  creator's unlimited power by its two flags and not by a number.
- RL-19. The editor shown (added 2026-12-05). Of the accounts
  `space_editors` offers, the space browser shows one at a time.
  `first_editor(count)` names the place shown first among the `count`
  offered: the first, which by RL-7's order is the first candidate that
  may edit, and none when none is offered. `next_editor(count, shown)`
  names the place shown after `shown`: one place on, and after the last
  the first again. So the place shown is always inside the offered list,
  every offered account has its turn, and an account that is not offered
  is never shown. A place outside the list is followed by the first.
- RL-20. The tab strip over batches (added 2026-12-07). The navigator's
  tab strip draws the tabs RL-10 gives for a list of spaces that the
  strip shows. Drawn from the account's own list, it shows the pinned
  tab alone between the clear and the append of a replacement, while the
  navigator stays on its space's tab (RL-16). So the strip shows a list
  of its own, and `strip_after` says what a batch of changes to the
  account's spaces does to it, from the kinds of the batch's changes in
  order. The answer is `Hold` exactly when the batch holds nothing or
  its last change is a clear: the strip goes on showing the spaces it
  showed. Otherwise it is `Show`: the strip shows the account's spaces
  as they are once the batch is applied. Stated over the strip and the
  tab browsed together:
  - the strip holds exactly when `kept_tab_after` answers `Wait` for the
    batch, whatever tab is browsed, so the strip and the tab browsed
    change in the same steps and never apart;
  - while the navigator waits, the strip and the tab browsed are both
    what they were; after every other batch the strip shows the
    account's spaces and the tab browsed is one of its tabs (RL-14),
    whatever the strip showed before;
  - so a tab that is on the strip when the navigator browses it is on
    the strip after every batch for as long as it is browsed: the
    navigator never browses a tab the strip does not draw;
  - a replacement split over two batches is one change: through a first
    batch that ends in a clear the strip draws what it drew, whatever
    the list holds in between, and after the second it draws what one
    step over both batches gives.
- RL-21. The parent's offer (added 2026-12-12 with RL-22 for
  [D81](architecture.md#decision-records); proved 2026-12-12). Making a
  space the canonical parent of a child room is an `m.space.parent`
  event with `canonical: true` in the child room. `parent_offered` takes
  what the account's actor reports of the child room as an
  `EditorFacts`, whose `required` is the level that room's power levels
  give for `m.space.parent` (through `required_level`, so RL-18 holds
  for a room that gives none), or nothing when the actor reported
  nothing of the room. The add dialog offers the option exactly when the
  report is there, is of the asked account, and by it the account has
  joined the child room and its power level reaches the level the event
  requires there, a creator of a room whose version gives creators
  unlimited power counting as above every level: RL-7's rule, read in
  the child room for the second event. No report offers nothing.
- RL-22. The add permit. `space_add_permit` takes the space and its
  candidates as `space_edit_permit` does, the child room, the report of
  the child room as RL-21 takes it, and what the user chose in the
  dialog (`ParentAsk`). A `SpaceAddPermit` is issued exactly when the
  edit of the space's children is allowed through the account (RL-15)
  and, where the user asked for the canonical parent, the parent is
  offered (RL-21). It names the account, the space, the child room, and
  the child room's `m.space.parent` exactly when the user asked for it:
  never unasked, whatever the account may do in the child room. The
  refusal is `Space` exactly when the edit is not allowed, whatever was
  asked of the parent, and `Parent` exactly when the edit is allowed,
  the parent was asked for and is not offered; then nothing is sent, the
  `m.space.child` event included. The permit has private fields, no
  public constructor other than `space_add_permit` and no `Clone`, is
  taken by value by the add call, and its type invariant records, as
  ghost state, the candidates and the child room's report it was issued
  under: a permit that names the parent was issued to an account that
  may send it there. A removal's permit is a `SpaceEditPermit`, a type
  that cannot name the parent.

Each of the two rules is stated a second time, in another form (D77).
For RL-21, `lemma_rl21_cases` gives the offer in values: a member at the
level the event requires is offered it and one a level below is not; an
account that has not joined is not, at any level; a creator with
unlimited power is, below the level, and a creator of a room of an older
version is not; a report of another account and no report offer nothing;
and in a room that gives no level a member at 2^53 - 1 is not offered.
For RL-22, `lemma_rl22_the_add_agrees_with_the_offers` relates the
permit to the two offers: without the option an add is permitted exactly
when the edit is and its permit never names the parent; with it, exactly
when the edit is and the parent is offered, and its permit names the
parent; the space's refusal does not turn on the option; the parent's
refusal comes only with the option, where the same add without it would
be permitted. The mutants planned for the independent pass (D84): the
parent offered with no report, or on a report of another account; the
level compared the wrong way or strictly; `joined` dropped; the permit
naming the parent unasked, or not naming it when asked; `Parent` refused
before `Space`; an add with the option permitted on the space's check
alone; the permit naming the space as the child.

**When the shell asks** (RL-21, RL-22; nothing asks yet). The space
browser's add dialog is opened for the account shown (RL-19) and a child
room picked from that account's joined rooms. The dialog asks
`parent_offered` with that account's actor's report of the child room
when the room is picked and again whenever that report changes while the
dialog is open, and shows the option exactly while the answer is `true`;
an option that goes away is unticked. On confirm the actor that sends
the edit asks `space_add_permit`, with its own reports as they are then
and the dialog's choice, and takes the permit by value: it sends
`m.space.child` in the space the permit names for the child it names,
and `m.space.parent` with `canonical: true` in that child room only
where the permit's `parent` answers `true`. It reaches neither send from
anywhere else, and a removal reaches only the first, under a
`SpaceEditPermit`. Two runs were walked through the rule before it was
frozen. The account's level in the child room drops between the tick and
the confirm: the dialog showed the option on the old report, the actor
asks with the new one, the answer is `Parent`, and neither event is
sent; the user sees why and may add without the option. And the actor
has no report of the child room, because its power levels have not
arrived: nothing is offered, an add without the option goes out as one
event, and an add that somehow asks for the parent is refused whole. A
report that failed to load and one not loaded yet are both no report;
the safe end is one event.

Where the answer to Q146 leaves a choice, these readings were made for
RL-21 and RL-22 on 2026-12-12, for the owner to confirm
([Q285](open-questions.md#for-the-user)):

- An add that asks for the parent where the account may not send it is
  refused whole, and is not sent as `m.space.child` alone: the user
  asked for two events and would get one without being told.
- The add has a permit type of its own, `SpaceAddPermit`, beside
  `SpaceEditPermit`, which now serves a removal alone. The answer's "the
  permit names the second event and the child room" is met by the add's
  permit; a removal's cannot name the parent while that part of Q146 is
  open.
- The level `m.space.parent` needs in the child room is that room's
  level for the event type, read as RL-18 reads a space's: a room that
  gives none asks for the highest level. The Matrix default for a state
  event without a level of its own, the room's `state_default`, is for
  the actor to pass when it reads the room's power levels; the core does
  not guess it.
- Only the account that sends the edit is asked about the child room. No
  other local account's level there is read, and none sends the parent
  for it (D11, D46).
- The core does not check that the child room has no canonical parent
  already, or that the account has joined the child room for the
  `m.space.child` event itself: the first event needs power in the space
  alone.

Where the design did not speak, these readings were made for RL-20 on
2026-12-07, for the owner to confirm:

- The strip holds all of its tabs through a replacement, in their order
  and with their names, and not only the tab browsed. TODO.md asked that
  "the tab strip holds through a replacement"; holding the browsed tab
  alone would still take the other tabs away for a frame.
- A batch that holds nothing leaves the strip as it is, as it leaves the
  navigator's tab (RL-16).
- The strip is decided for every account, browsed or not: the answer
  reads the batch alone. So an account whose list is being replaced
  while another is browsed still shows its tabs when the navigator turns
  to it between the two batches.

**Not proved.** That each account's `RoomListService` and `SpaceService`
streams are right, and that the actor converts each `SpaceFilter` to a
`SpaceList` faithfully; the SDK filters (unread, DMs, favourites, name)
that run before a tab's rule; that the SDK follows every clear of the
list of spaces with an append, which RL-16's wait rests on (eyeball-im
0.9.1 broadcasts an append even when it adds nothing, and matrix-sdk-ui
0.20.0 appends after each clear; both read 2026-12-05); that `kyubi-ui`
asks after every batch for the browsed account, with the kinds of that
batch and the spaces as they are once it is applied, and moves only when
the answer names a tab; that the actor reports the power levels, the
room version and the creators of the space as its homeserver gives them,
which decides whether an edit the core permits is accepted; that
`kyubi-ui` asks `space_edit_permit` before every `add_child_to_space`
and `remove_child_from_space` and reaches them from nowhere else, and
sends the edit through the client of the account the permit names; that
the candidates hold only accounts of the window's profile, each once.
For RL-19: that `kyubi-ui` gives the length of the list `space_editors`
answered, shows the account at the place answered and no other, and asks
`space_edit_permit` for that account. For RL-20: that `kyubi-ui` asks,
which it does not yet; that it keeps the spaces a strip shows for each
account, asks `strip_after` after every batch of that account's spaces
with the kinds of that batch, and on `Show` takes the account's spaces
as they are once the batch is applied, with their names; that the strip
of an account starts from that account's spaces; that everything that
reads the navigator's tabs (the strip, a move to the next or previous
tab, the snapshot, the space browser) reads the spaces the strip shows
and not the account's list; and that the same batch is put to
`kept_tab_after` for the browsed account. The wait itself rests on the
SDK following every clear with an append, as RL-16's does. For RL-21 and
RL-22 (nothing calls them yet): that the report of the child room is the
asked account's own, with the level its homeserver gives for
`m.space.parent`; that the dialog shows the option only while
`parent_offered` answers `true` and passes `Canonical` only when the
user ticked it; that the actor sends `m.space.child` itself and not
through matrix-sdk-ui's `add_child_to_space`, which also writes the
parent; that it sends the parent only under a permit whose `parent`
answers `true`, in the room that permit names as the child, with
`canonical: true` and the space as its state key; that a removal sends
`m.space.child` alone; and what the two homeservers accept, which the
core's answer does not decide. The two events are not one transaction:
the first may be accepted and the second refused, which the actor
reports and the core does not model.

**Effort.** Measured, not estimated: the ledger entry gives it.

### 15. Keyboard tools

**Purpose.** The which-key overlay and hint mode decide what to show and
what a keystroke means; `kyubi-ui` makes the GPUI calls and converts
their results
([which-key](ui-and-keyboard.md#which-key-overlay),
[hint mode](ui-and-keyboard.md#hint-mode)).

*Unchecked sketch:*

```rust
pub fn which_key(pending: &[Keystroke], bindings: &[(Vec<Keystroke>, ActionName)],
                 groups: &GroupRegistry, docs: &ActionDocs, elapsed_ms: u32, delay_ms: u32)
    -> (r: Option<Vec<WhichKeyEntry>>);
pub fn hint_labels(targets: &[(TargetId, IntRect)], alphabet: &[u8]) -> (r: Result<Vec<(TargetId, Label)>, HintError>);
pub fn hint_narrow(labels: &[(TargetId, Label)], typed: &[u8], key: HintKey) -> (r: HintState);
```

**Status (2026-12-05).** Written and verified in `kyubi-core::keys`:
KT-1 to KT-3 and KT-9 to KT-11 (2026-11-29, ledger entry "Keyboard
tools"), and hint mode, KT-4 to KT-8 (2026-12-05, ledger entry "Keyboard
tools (hint mode)"). Since 2026-12-05 the shell's hint mode
(`kyubi-ui`'s `workspace/hints.rs`) labels and narrows through them
only; its targets are tab groups and timeline rows so far
([TODO.md](../TODO.md)). On 2026-12-12 the reading order of hint targets
changed for the owner's answer to Q145
([D79](architecture.md#decision-records)): KT-19, below, is specified
and frozen, and was proved the same day (ledger entry "Keyboard tools
(hint rows), verified"): `hint_labels` orders by rows.

*As verified (2026-12-05), hint mode:*

```rust
pub struct HintTarget { pub id: u64, pub left: i64, pub top: i64 }
pub struct HintLabel { pub target: u64, pub source: usize, pub label: Vec<u32> }
pub enum HintKey { Letter(u32), Backspace, Escape }
pub enum HintState { Narrowed { typed: Vec<u32>, remaining: Vec<usize> }, Completed { target: u64 }, Cancelled }

pub fn hint_labels(targets: &[HintTarget], alphabet: &[u32]) -> (r: Result<Vec<HintLabel>, HintError>)
    ensures r is Err <==> spec_distinct(alphabet@).len() < 2,
        r matches Ok(labels) ==> labels_ok(labels@, targets@, spec_distinct(alphabet@));
pub fn hint_narrow(labels: &[HintLabel], typed: &[u32], key: HintKey) -> (state: HintState)
    ensures narrowed_ok(state, labels@, typed@, key);
```

`labels_ok` and `narrowed_ok` are closed predicates; the lemmas named in
the readings after KT-11 say what they give.

- KT-1. Delay. The overlay is shown exactly when the pending sequence is
  non-empty and `elapsed_ms` is at least `keyboard.which_key_delay`.
- KT-2. Exactly the pending bindings. Each entry stands for the bindings
  whose sequence extends the pending one by that entry's next keystroke,
  and every such binding is under exactly one entry. No binding that
  does not extend the pending sequence is shown.
- KT-3. Labels and order. An entry that completes a binding is labelled
  with the first line of its action's documentation; a prefix is
  labelled with its group name from the key-group registry. Entries are
  ordered by next keystroke (proposed), independent of the order GPUI
  returned the bindings in.
- KT-4. One label per target. With `n` targets and an alphabet of `k`
  distinct letters, `k` at least 2, every target gets exactly one label,
  the labels are distinct, and every label has length
  `max(1, ceil(log_k n))`, so a single target still gets a one-letter
  label. With `n = 0` the result is empty and hint mode does not start.
  Equal lengths make the set prefix-free. The rule is
  [ui-and-keyboard.md](ui-and-keyboard.md#hint-mode)'s.
- KT-5. Reading order. Labels in the alphabet's lexicographic order go
  to the targets in `reading_order` of their integer bounds, a rule
  ui-and-keyboard.md owns. Since 2026-12-12 the reading order of hint
  targets is KT-19's, by rows.
- KT-6. Narrowing. After typed letters `t`, the remaining targets are
  exactly those whose label starts with `t`. When one label equals `t`,
  the answer is that target, completed. A letter that leaves no label,
  or `escape`, cancels. `backspace` removes the last typed letter.
- KT-7. Alphabet. An alphabet with fewer than two distinct letters is an
  error and hint mode does not start (proposed).
- KT-8. Totality. No function panics, and label lengths cannot overflow.

Palette and switcher ranking (added 2026-11-29 for M1, the proposed home
named under
[Decisions without a section yet](#decisions-without-a-section-yet)).
The shell case-folds each entry's name and the query into sequences of
code points (EX-3) and passes them in; the score is integer, after Zed's
`fuzzy` as D24 item 5 names it:

```rust
pub fn rank(query: &[u32], entries: &[Vec<u32>]) -> (r: Vec<usize>);   // indices into `entries`
```

- KT-9. Matches. Index `i` is in the result exactly when `query` is a
  subsequence of `entries[i]`; an empty query matches every entry. Each
  index appears at most once.
- KT-10. Order. The result is sorted by the spec function
  `score(query, entries[i])` from highest to lowest, ties broken by the
  lower index first, so the order depends only on the inputs and not on
  any hash or iteration order.
- KT-11. Score. `score` is the best total over the ways of matching
  `query` as a subsequence: one point per matched code point, plus a
  bonus of 2 for each matched code point directly after the previous
  matched one, plus 3 when the first matched code point is the entry's
  first. An entry equal to the query, or having it as a prefix, scores
  at least as high as any entry that only contains it scattered.

Readings fixed by proof (2026-12-05, ledger entry "Keyboard tools (hint
mode)"), each for the owner to confirm:

- KT-4. A label is the number of the target's place in reading order,
  from 0, written with the alphabet's distinct letters as digits, the
  first letter as 0, with `max(1, ceil(log_k n))` digits: the least
  length of at least 1 with which `k` letters write `n` labels. So the
  labels are distinct, all of one length, and none starts another
  (`lemma_kt4_one_distinct_label_per_target`). The answer names each
  target by the shell's identifier and by its place in the shell's list.
- KT-5. Reading order is by the top edge and then by the left edge, as
  for tab groups, and two targets with one corner stand as the shell
  listed them. Only the top left corner of the bounds is read
  ([Q145](open-questions.md#for-the-user)). The labels follow the order
  of the alphabet's distinct letters as the targets follow reading order
  (`lemma_kt5_labels_follow_reading_order`).
  *Superseded in part on 2026-12-12 by KT-19:* the owner answered Q145,
  and the order is by rows. Two targets on one line of text whose tops
  differ by a pixel stood apart under this reading, the one further
  right first when its top was the higher. That the labels follow the
  alphabet's order as the targets follow reading order stands.
- KT-6. `hint_narrow` takes the letters typed before the key, and the
  key. `escape` cancels. A letter is added, and `backspace` removes the
  last letter, or nothing when none is typed. Then one of three holds.
  No label starts with the typed letters, and the mode is cancelled. Or
  a label is exactly the typed letters, and the mode is completed with
  its target: the first such label, if a list that `hint_labels` did not
  make holds two. Or the answer holds the typed letters and the places
  of exactly the labels that start with them
  (`lemma_kt6_what_a_key_does`). So `backspace` cancels only when there
  is no label at all.
- KT-7. The alphabet's letters are code points, and a letter that occurs
  twice counts once, at its first place (`lemma_kt7_distinct_letters`).
  Fewer than two distinct letters is the error `HintError::Alphabet`,
  with targets or without.
- KT-8. The length of a label is counted in `usize` and the reach of the
  alphabet in `u128`, so neither overflows for any number of targets.

**Hint rows** (added 2026-12-12 for
[D79](architecture.md#decision-records), the owner's answer to
[Q145](open-questions.md#for-the-user); specified by the verus-specifier
and frozen, ledger entry "Keyboard tools (hint rows)"; proved by the
verus-prover the same day, ledger entry "Keyboard tools (hint rows),
verified"). The answer: "Hint targets are grouped into rows (targets
whose vertical extents overlap read as one row), rows go top to bottom,
and targets go left to right within a row." KT-5 itself stands: the
labels follow reading order. What changes is the reading order of hint
targets, which the reading of 2026-12-05 took from tab groups. A row
needs the bottom edge of a target's bounds, so `HintTarget` gains it,
and `kyubi-ui` passes it since this date. `hint_labels` keeps its
signature and its `ensures`; `labels_ok` orders by `reads_before`, whose
definition is the one that changed.

*Sketch (as specified):*

```rust
pub struct HintTarget { pub id: u64, pub left: i64, pub top: i64, pub bottom: i64 }

spec fn spec_row_line(targets: Seq<HintTarget>, y: int) -> bool;      // the line `y` crosses no target
spec fn row_above(targets: Seq<HintTarget>, a: int, b: int) -> bool;  // such a line: below `a`'s top, not below `b`'s
spec fn same_row(targets: Seq<HintTarget>, a: int, b: int) -> bool;   // neither row is above the other
spec fn reads_before(targets: Seq<HintTarget>, a: int, b: int) -> bool;
```

- KT-19. Reading order by rows (it supersedes the reading of KT-5 made
  on 2026-12-05). A target's vertical extent runs from its top edge to
  its bottom edge in whole pixels, downwards, the top edge counted in
  and the bottom edge not. A horizontal line *crosses* a target whose
  top edge is above it and whose bottom edge is below it. Target `a`'s
  row is *above* target `b`'s when a line that crosses no target lies
  below `a`'s top edge and not below `b`'s; two targets are in one row
  when neither's row is above the other's. So two targets whose extents
  overlap are in one row, and so are two targets joined by a chain of
  targets each of which overlaps the next; and a target with a height
  that lies wholly above a line no target crosses is in a row above
  every target that lies wholly below it. `a` reads before `b` when
  `a`'s row is above `b`'s; in one row, when `a`'s left edge is further
  left; with one left edge, when `a`'s top edge is higher; and with one
  top left corner, when the shell listed `a` first. This is a strict
  total order of the targets, so `labels_ok` holds of exactly one order,
  the one the answer lists them in (KT-5).

The rule is stated a second time, apart from `reads_before`'s own
definition, by four lemmas. `lemma_kt19_reading_order_is_total` says
that reading order is a strict total order, that being in one row is
transitive, and that a row is above or below another as a whole.
`lemma_kt19_overlapping_targets_share_a_row` says in terms of the
extents that two targets with a height whose extents overlap are in one
row and read by their left edges.
`lemma_kt19_a_clear_line_parts_two_rows` says that a target with a
height that ends at or above a line, where every target lies wholly
above or wholly below that line, reads before every target that begins
at or below it, whatever their left edges.
`lemma_kt19_reading_order_in_values` gives five lists in values: the two
targets of Q145, whose tops differ by a pixel, read left to right; a
staircase of three targets, each overlapping the next and the first not
the third, is one row; two targets whose edges touch are two rows; two
short targets stacked beside a tall one are one row, read down the left
column and then the tall one; and a target of no height.

Readings made on 2026-12-12 for KT-19, for the owner to confirm
([Q263](open-questions.md#for-the-user)):

- A chain makes one row. Overlap is not transitive, so "targets whose
  vertical extents overlap read as one row" is read as the smallest
  grouping in which every two overlapping targets are together. A tall
  target beside two short ones stacked makes all three one row. The
  other reading, a row as the targets one horizontal line crosses, gives
  no order in that case, since the tall target would be in two rows.
- Edges that touch do not overlap: a target whose top edge is another's
  bottom edge is in the row below, since an extent does not count its
  bottom edge in.
- A target of no height, whose bottom edge is not below its top edge,
  crosses nothing. It is in the row its top edge lies in: the row of a
  target a line through that edge crosses or that begins there, or else
  a row of its own. The function stays total (KT-8) and the shell need
  not filter such a target out.
- In one row, targets with one left edge read from the higher top edge
  down, and then as the shell listed them.
- Only the left edge orders a row. A target's right edge and width are
  not read, and `HintTarget` does not hold them.

**Conflict findings** (specified 2026-12-07 by the verus-specifier and
proved by the verus-prover the same day, the lemma of KT-17 once the
specifier had amended it with a length bound on the keymap; ledger entry
"Keyboard tools (keymap conflict findings)"), the home this document
proposed for them. "GPUI's predicates are boolean expressions, so
overlap between two predicates is not decidable by inspecting them.
kyubi checks bindings against the context stacks it actually produces
instead": for every registered stack and every keystroke sequence of the
keymap the checker asks the matcher, "`kyubi-ui` converts those results,
with each binding's source layer, into plain data", and "a `kyubi-core`
function classifies them into the findings and severities"
([Conflict detection](ui-and-keyboard.md#conflict-detection)). The
registry's duplicate check compares default bindings as text (RG-11), so
it misses two spellings of one keystroke and two predicates that match
one panel ([TODO.md](../TODO.md)); here both meet in one probe, because
a probe is taken for a sequence as GPUI parsed it and for a stack. No
shell code calls the functions yet: `kyubi-ui` has no keymap loader and
no checker.

*Sketch (as frozen):*

```rust
pub enum Layer { Components, Defaults, Module, User }
pub enum Owner { Shipped, User }
pub enum Severity { Info, Warning, Error }
pub enum FindingKind { Clash, Override, Ambiguous, PrintableInText, SequenceInText,
                       UnknownAction, Deprecated, Reserved, Unhandled }
pub struct BindingSeen { pub layer: Layer, pub action: u64 }
pub struct Match { pub binding: usize, pub depth: usize, pub handled: bool }
pub struct Probe { pub in_text: bool, pub printable_first: bool, pub strokes: usize,
                   pub matched: Vec<Match>, pub pending: bool, pub longer: Vec<usize> }
pub struct Finding { pub kind: FindingKind, pub owner: Owner, pub probe: Option<usize>,
                     pub binding: usize, pub other: Option<usize> }

pub fn finding_severity(kind: FindingKind, owner: Owner) -> (severity: Option<Severity>);
pub fn conflict_findings(bindings: &[BindingSeen], probes: &[Probe]) -> (found: Vec<Finding>)
    ensures found@ == spec_conflict_findings(bindings@, probes@);
```

`bindings` is the keymap in the order it is bound in: the component
library's own bindings, kyubi's defaults, the feature modules', the
user's file. `action` is the shell's number for a binding's action with
its arguments, the same for two bindings exactly when their actions are
equal. A `Probe` is the matcher's answer for one keystroke sequence in
one key-context stack: `matched` is what `Keymap::bindings_for_input`
gives, in its order, the binding that wins first, each with the depth
its predicate matches at (`KeyBindingContextPredicate::depth_of`, and
the stack's length for a binding without a predicate) and whether a view
that produces the stack handles its action there; `pending` is the
matcher's own flag, that the sequence is also the start of a longer
binding; `longer` holds the places of those longer bindings
(`Keymap::possible_next_bindings_for_input`); `in_text` says that the
stack holds `Input`, `printable_first` that the sequence's first
keystroke is a printable key without `ctrl`, `alt` or `cmd`, and
`strokes` how many keystrokes it has. All three calls are public in
`gpui-pre` 0.3.14 (`src/keymap.rs`, `src/keymap/context.rs`, read
2026-12-07). A binding is *somebody's* when it is a default's or a
module's (what kyubi ships) or the user's; a binding of the component
library, and a place the keymap does not hold, is nobody's.

- KT-12. Severities. `finding_severity` is the design's table: a finding
  of what kyubi ships is an error and one of the user's file a warning,
  except that an unknown action is an error for both, a binding no view
  handles a warning for both, and an override an information for the
  user's file and nothing for what kyubi ships. The three kinds the
  loader finds of one entry by itself (an unknown action or arguments
  its schema refuses, a deprecated name, a chord the operating system
  reserves) get their severity here and are not read from probes.
- KT-13. A clash. A match of a probe has a clash exactly when it is
  somebody's and a match before it in the matcher's order is of the same
  owner, at the same depth, with another action. The finding is of that
  owner, is shown on the match that loses, the later of the two in the
  matcher's order, and names the first match it clashes with. At one
  depth the matcher lists the binding that was bound later first, so the
  finding lands on the one bound earlier.
- KT-14. An override. A probe has one exactly when its first match is a
  binding of the user's and a later match is a binding of the keymap
  that is not the user's, with another action. The finding is the
  user's, is shown on the user's binding and names the first match it
  overrides.
- KT-15. An ambiguity. A probe has one exactly when the matcher says the
  sequence is also the start of a longer binding, its first match is a
  binding of the keymap, and one of its matches or longer bindings is
  somebody's. The finding is the user's when a binding of the user's is
  among them and otherwise that of what kyubi ships.
- KT-16. In a text input. A match of a probe whose stack holds `Input`
  has a finding when the sequence's first keystroke is printable, and
  one when the sequence has two keystrokes or more, in each case exactly
  when the match is somebody's and of its owner.
- KT-17. No view handles it. A binding of the keymap has a finding
  exactly when it is somebody's and no probe has it among its matches
  with a view that handles its action. A binding that matches in no
  probe at all is one. The lemma states this for a keymap of no more
  bindings than a `usize` counts (amended 2026-12-07), which every
  keymap `conflict_findings` is given is, since it takes a slice. A
  match and a finding name a binding by its place as a `usize`, and a
  longer keymap would have places that no `usize` names.
- KT-18. Exactly these. The answer holds the findings of the sites and
  no other: each clash, override, ambiguity and binding reachable in
  text where its rule holds, probe by probe (a probe's clashes, its
  override, its ambiguity, then its matches reachable in text), and then
  the bindings no view handles in the keymap's order. A finding that
  only the component library's bindings take part in is not made. The
  answer depends on its arguments alone, and neither function has a
  precondition or panics (KT-8).

Readings chosen on 2026-12-07 where the design does not decide, for the
owner ([Q175](open-questions.md#for-the-user) asks about the first
three):

- "From the same layer" is read as the same column of the table: what
  kyubi ships, defaults and modules together, or the user's file. So a
  module's binding against a default's, or against another module's, is
  a clash and an error, as RG-11 already takes the modules' default
  bindings for one key space and as TODO.md asks. The component
  library's own bindings are a layer the table does not name: they clash
  with nothing, a binding of kyubi's that wins over one is no finding,
  which is how the design overrides `enter` and `escape` under
  `Composer > Input`, and a binding of the user's that wins over one is
  an override.
- A clash holds at one depth only. "Deeper contexts win" is the
  matcher's precedence and the design uses it: a thread panel holds a
  timeline, and both bind `g r`. Where two bindings match at one depth
  only the order of the keymap decides, and that is the conflict.
- A finding is the user's file's when a binding of the user's takes part
  in it. An ambiguity between a default and a binding of the user's is
  therefore a warning, whichever of the two is the longer.
- An override is counted at any depth, once a probe, and only when the
  actions differ; a binding of the user's that a deeper default still
  wins over is no finding.
- A binding reachable in text is reported for every match, not for the
  winner alone, since an action no view handles falls through to the
  next match; one binding may be both printable and a sequence.
- "Bound only in stacks where no view handles it" includes a binding
  bound in no registered stack at all, which is what a misspelt context
  gives.
- Findings are per probe: one stack and one sequence. The same two
  bindings may clash in several stacks, and the shell groups what it
  shows.
- `false` and `unbind` entries are never among the matches, since the
  matcher takes them and what they disable out, so they make no finding.

**Chords the operating system reserves** (specified 2026-12-12 by the
verus-specifier under [D77](architecture.md#decision-records), in the
frozen-spec commit "Freeze the spec of the chords the OS reserves (KT-20
to KT-22)"; ledger entry "Keyboard tools (chords the OS reserves)"). The
verus-prover proved both functions the same day, without a change to the
specification. The design's table has the finding "A chord the OS
reserves (for example `alt-f4` and `alt-space` on Windows, `cmd-space`
and `cmd-tab` on macOS, `ctrl-space` for IME switching)"
([Conflict detection](ui-and-keyboard.md#conflict-detection)), and KT-12
gives it its severity. Which chords those are was not specified: the
design gives five examples, not a list. The table below is a
**proposal** for the owner ([Q273](open-questions.md#for-the-user));
only the five examples are the design's. It is in `kyubi-core::keys`, in
the `chords` module. No shell code calls the functions yet: `kyubi-ui`
has no keymap loader. KT-19 is not used here: another specification of
the same day takes it.

*Sketch (as frozen):*

```rust
pub enum System { Windows, MacOs, Linux }
pub enum ChordKey { Space, Tab, Escape, Delete, Up, Down, F(u8), Char(char), Other }
pub struct Chord { pub control: bool, pub alt: bool, pub shift: bool, pub platform: bool,
                   pub function: bool, pub key: ChordKey }
pub fn reserved_chord(os: System, chord: Chord) -> (reserved: bool)
    ensures reserved == spec_reserved_chord(os, chord),
            reserved ==> chord.control || chord.alt || chord.platform,
            chord.platform && !(os is MacOs) ==> reserved,
            chord.key is Space && chord.control && !chord.alt && !chord.shift && !chord.platform
                ==> reserved,
            chord.key is Other && !chord.platform ==> !reserved;
pub fn first_reserved(os: System, strokes: &[Chord]) -> (at: Option<usize>)
    ensures at matches Some(i) ==> i < strokes@.len() && spec_reserved_chord(os, strokes@[i as int])
                && forall|j: int| 0 <= j < i ==> !spec_reserved_chord(os, strokes@[j]),
            at is None <==> forall|j: int| 0 <= j < strokes@.len()
                ==> !spec_reserved_chord(os, strokes@[j]);
```

A `Chord` is one keystroke of a binding as GPUI parsed it (`gpui-pre`
0.3.14, `Keystroke` and `Modifiers`, read 2026-12-12): the five
modifiers GPUI keeps and the key. `platform` is the Windows key, Command
or Super. `ChordKey` names the keys the table reads: `F(4)` is `f4`,
`Char` is a key GPUI names by one character, as GPUI writes it, in lower
case, and every key the table does not read is `Other`. `System` is the
system the answer is asked for. It is an argument and not read from the
build, so each system's table can be asked for and tested on any of
them; the loader passes the system kyubi runs on.

- KT-20. The table. `reserved_chord` answers true exactly for these
  chords, on the system of their row. A row names its modifiers exactly.

  | System | Reserved | Source |
  |---|---|---|
  | Every system | `ctrl-space` | The design's example ("`ctrl-space` for IME switching"); Windows lists it for the Chinese input method, macOS for "the previous input source" |
  | Windows | every chord with the Windows key | Microsoft, "Keyboard shortcuts in Windows", the Windows-key list |
  | Windows | `alt-f4`, `alt-space`, `alt-tab`, `alt-shift-tab`, `alt-escape`, `alt-shift-escape`, `ctrl-escape`, `ctrl-shift-escape`, `ctrl-alt-tab`, `ctrl-alt-delete` | The same page; `alt-f4` and `alt-space` are the design's examples; the `shift` forms of `alt-tab` and `alt-escape` are *inferred* (the reverse of a listed chord) |
  | macOS | `cmd-space`, `alt-cmd-space`, `ctrl-alt-space`, `cmd-tab`, `shift-cmd-tab`, `alt-cmd-escape`, `ctrl-cmd-q`, `shift-cmd-q`, `alt-shift-cmd-q`, `shift-cmd-3`, `shift-cmd-4`, `shift-cmd-5`, `ctrl-up`, `ctrl-down`, `alt-cmd-d` | Apple, "Mac keyboard shortcuts"; `cmd-space` and `cmd-tab` are the design's examples; `shift-cmd-tab` is *inferred* (the reverse of `cmd-tab`) |
  | Linux | every chord with the Super key | GNOME, "Useful keyboard shortcuts": Super alone and its combinations |
  | Linux | `alt-f2`, `alt-escape`, `alt-shift-escape`, `ctrl-alt-tab`, `ctrl-alt-delete` | The same page |
  | Linux | `alt-f4`, `alt-tab`, `alt-shift-tab`, `alt-space`, `ctrl-alt-f1` to `ctrl-alt-f12` | *Inferred*, not on the page read: GNOME's and KDE's default window-manager bindings and the kernel's switch of virtual terminals |

  Sources, each read on 2026-12-12:
  [Microsoft](https://support.microsoft.com/en-us/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec),
  [Apple](https://support.apple.com/en-us/102650) and
  [GNOME](https://help.gnome.org/users/gnome-help/stable/shell-keyboard-shortcuts.html).
  The pages carry no version; the rows are the systems' defaults at that
  date, and a user can change most of them. *Second statement:*
  `lemma_kt20_the_table_by_key`, which gives the same table by key and
  not by system, for every chord; `lemma_kt20_the_designs_examples`, the
  five examples; and `lemma_kt20_macos_in_values`, 13 rows of macOS and
  six chords that are not rows (`cmd-q`, `cmd-3`, `shift-cmd-6`,
  `cmd-k`, `alt-f4` and `alt-space`, which are Windows's).

- KT-21. The rules of the table. No chord without control, alt and the
  platform key is reserved on any system, so no bare key and no `shift`
  chord is. On Windows and on Linux every chord with the platform key is
  reserved, whatever else it holds; on macOS the platform key is
  Command, most chords with it are an application's own, and only the
  rows above are reserved. The function key (`fn`) is not read: a chord
  with it is reserved exactly when the chord without it is. A key the
  table does not name is reserved only by the platform-key rule. The
  chords kyubi binds by default are reserved nowhere.
  *Second statement:* the function's own four clauses, written over the
  chord and not over `spec_reserved_chord`, and
  `lemma_kt21_the_rules_of_the_table`, relational for the function key
  and in values for nine of kyubi's default chords.

- KT-22. The first reserved keystroke. `first_reserved` takes the
  keystrokes of one binding in order and answers the place of the first
  one the system reserves, and none exactly when it reserves none of
  them. A binding with a reserved keystroke anywhere in its sequence has
  the finding; a binding of no keystrokes has none. *Second statement:*
  the function's clauses, a quantifier over the places, and
  `lemma_kt22_the_first_reserved_keystroke_in_values`.

- KT-8 covers both functions: no precondition, no panic, and the answer
  depends only on the arguments.

Readings chosen on 2026-12-12 where the design does not decide, for the
owner ([Q273](open-questions.md#for-the-user)):

- The table itself, apart from the five examples. It lists chords the
  system takes before an application sees them or gives a meaning that a
  user relies on everywhere. It does not list chords that are an
  application's convention (`cmd-q`, `cmd-w`, `cmd-h`, `ctrl-c`), which
  the design's defaults use.
- "The OS" is the system kyubi runs on. A keymap file moved to another
  system is checked against that system's rows there.
- `ctrl-space` is reserved on every system, as the design's example
  names no system for it.
- Linux is one table, GNOME's defaults with the inferred rows. Other
  desktops differ, and a tiling window manager binds the Super key by
  the user's own file, which the rule for Super covers.
- A row names its modifiers exactly, apart from the platform-key rule:
  `ctrl-alt-space` is not `alt-space`. The systems' own tables are
  written so.
- A reserved keystroke anywhere in a sequence makes the finding, not
  only the first keystroke: `ctrl-w alt-f4` closes the window.
- Whether a binding with a reserved chord is loaded or skipped is not
  decided here. The design's table says "error" for what kyubi ships and
  "warning" for the user's file, and "entry skipped" only for an unknown
  action.

The functions keep no state and read nothing but their arguments, so no
answer is taken from a stale input.

**Not proved.** For the reserved chords: that the table is what each
system does, which rests on the pages read and on the rows marked
inferred, and changes with the systems; that the loader converts each
keystroke as GPUI parsed it, modifier for modifier, with a key of one
character as GPUI writes it and every key the table does not read as
`Other`; that it passes the system kyubi runs on; and that it asks for
every binding and reports the finding with `finding_severity`'s
severity. GPUI's pending-input behaviour, including its 1 s timeout and
what `escape` does during a sequence
([Q43](open-questions.md#settled-by-a-test-or-prototype)); that the
bindings `kyubi-ui` passes are what GPUI's matcher returned; rounding
element bounds to integers (EX-1); dispatching the chosen action. For
the conflict findings: that the checker takes a probe for every
registered stack and every keystroke sequence of the keymap as GPUI
parsed it, so that two spellings are one sequence; that the registered
stacks are the ones the views produce; that `matched`, the depths,
`pending` and `longer` are what the matcher and the predicates gave, in
the matcher's order, and that the matcher's own rules are as read
(deeper first, later first at one depth, `false` and `unbind` taken
out); that two bindings have one action number exactly when their
actions are equal, arguments included; that `handled`, `in_text` and
`printable_first` are true of the stack and the sequence; that the
loader finds an unknown action, a deprecated name and a reserved chord
and asks `finding_severity` for each. Which chords an operating system
reserves was not specified until 2026-12-12; it is KT-20 to KT-22,
above, a proposal. That the shipped keymap has no error is a test over
the defaults and every module, not a proof.

**Effort.** 150 to 250 exec lines; 400 to 900 proof lines; 1 to 2 weeks.

### 16. Rich-text sanitizer

**Purpose.** Received `formatted_body` HTML is never rendered as HTML.
An HTML parser library in `kyubi-ui` produces a plain node tree (EX-3,
EX-5), and the sanitizer in `kyubi-core` maps it onto kyubi's `RichText`
model under the allowlist and limits in
[ui-and-keyboard.md](ui-and-keyboard.md#rich-text-formatted_body-to-kyubis-span-model),
which follows the spec's suggested tags and attributes
([spec v1.19, m.room.message msgtypes][spec-msgtypes]).

**Status (2026-12-05).** Written and verified in
`kyubi-core::rich_text`: HS-1 to HS-8 (ledger entries "Rich-text
sanitizer" of 2026-12-04 and "Rich-text sanitizer (Matrix links)" of
2026-12-05; the second closed HS-3 once component 4 had its parser for
`matrix:` URIs and `matrix.to` links). Since 2026-12-05 a timeline row
with an HTML `formatted_body` is drawn through it: html5ever parses the
body in `kyubi-ui` (`kyubi_ui::html`), which writes the tree out with a
`Close` for every element, and `workspace/rich_rows.rs` draws the
tokens. The parser is fuzzed since 2026-12-06 (the `formatted_body`
target) and run over a corpus since 2026-12-13 (the shell's property
tests below); since 2026-12-13 it runs on GPUI's background executor,
not the UI thread.

*Sketch, as the code has it:*

```rust
pub struct HtmlAttr { name: String, value: String }
pub enum HtmlToken { Open { tag: String, attrs: Vec<HtmlAttr> }, Close, Text(String) }
pub struct Limits { max_depth: usize, max_spans: usize, max_text: usize }   // Limits::standard(): 32, 4096, 65536
pub struct Theme { background: Rgb, high_contrast: bool }

pub enum Kind { Paragraph, Heading(u8), Quote, BulletList, OrderedList { start: Option<u64> }, Item,
                CodeBlock, Table, Row, Cell { header: bool }, Caption, Details, Summary,
                Bold, Italic, Underline, Strike, Code { language: Option<String> }, Superscript,
                Subscript, Link { href: String }, MatrixLink { href: String },
                Colour { colour: Rgb },
                Spoiler { reason: Option<String> } }
pub enum RichToken { Open { kind: Kind, source: usize }, Close, Text { source: usize, len: usize },
                     Break { source: usize }, Rule { source: usize },
                     Image { source: usize, src: String, alt: Option<String> } }

pub fn sanitize(input: &[HtmlToken], limits: Limits, theme: Theme) -> (r: RichText)
    ensures (r.models(), r.cut_short()) == spec_sanitize(input@, limits, theme),
            spec_sanitized_ok(input@, limits, theme, r.models(), r.cut_short());
```

The sketch departs from the one this section had before the code
(2026-12-04). Both the input and the output are flat lists in document
order, where the earlier sketch had a recursive `HtmlNode` tree and left
the output's shape open: the shell writes the parser's tree out as
`Open`, the element's content and `Close`, and the model's tree of
blocks and inlines is written the same way. No function recurses over
the input, so a message nested ten thousand levels deep costs a counter
and no stack, which totality (HS-8) needs and Verus's termination check
does not see. The layout tree is a flat arena for a like reason
([D8](architecture.md#decision-records)). A text run names the input
text it comes from and how many of its bytes are kept, so the core
copies no message text, and the shell slices the text at a place proved
to be a character boundary. Every other token names its input element
too, which is what lets HS-1 and HS-2 be stated token by token.

`sanitize` is proved equal to one specification function,
`spec_sanitize`: a run over the tokens whose step says, case by case,
what each token adds. The properties below are lemmas over that
function, and `spec_sanitized_ok` gathers them in the function's
`ensures`.

- HS-1. Tags. Every block and inline in the output comes from a tag in
  the allowlist. Any other tag is dropped and its text kept, except
  `mx-reply`, `script` and `style`, which are dropped with their
  content. As built: `p` and `div` are paragraphs; `h1` to `h6`,
  `blockquote`, `ul`, `ol`, `li`, `pre`, `table`, `tr`, `th`, `td`,
  `caption`, `details` and `summary` are their blocks; `b` and `strong`,
  `i` and `em`, `u`, `del` and `s`, `code`, `sup` and `sub` are their
  inlines; `br`, `hr` and `img` are leaves; `a` and `span` are nodes
  only with an attribute HS-2 keeps, and their content alone otherwise;
  `thead` and `tbody` keep their rows and make no node. Tags are
  compared as the parser gives them, in lower case.
- HS-2. Attributes. Only the listed attributes survive. A link keeps its
  `href` only for the schemes `https`, `http`, `ftp`, `mailto` and
  `magnet`. An image keeps its source only for `mxc://`, so a remote
  `<img src="https://…">` produces no image and nothing to fetch.
  Colours survive only as `#RRGGBB`. As built: a scheme and its colon
  stand at the very start of the target, in any ASCII case, and the
  target is kept unchanged; an image's `src` is an `mxc://` URI that
  component 4's parser accepts, and its `alt` is kept beside it; an
  `ol`'s `start` is one to nine decimal digits; a `code`'s `class` is
  `language-` and a name of 1 to 32 bytes from `A-Z a-z 0-9 + - # . _`,
  and nothing else; a `span` with `data-mx-spoiler` is a spoiler, with
  the attribute's value as its reason when it is not empty, and its
  colours are then not read. `data-mx-maths`, `data-mx-bg-color` and an
  image's `width`, `height` and `title` are not kept.
- HS-3. Matrix links. A `matrix:` or `https://matrix.to/#/` link becomes
  in-app navigation or a mention only when component 4's parser accepts
  it; otherwise it is an ordinary link under HS-2. As built
  (2026-12-05): an `a` whose `href` `MatrixUri::parse_link` accepts
  (ID-9, ID-12) becomes a `MatrixLink` node that keeps the `href`
  unchanged, and no other element does. The shell asks the same function
  what the link names, and shows a mention or opens the link in the app.
  A `matrix:` target the parser refuses has none of HS-2's schemes and
  is no link at all, and a `matrix.to` target it refuses is an ordinary
  `https` link. A `MatrixLink` is an inline, so it counts as a span
  (HS-5).
- HS-4. Nesting. No output path is deeper than 32 levels; content below
  that is flattened into its parent block, in order. The limit is
  `limits.max_depth`: an element that would open a node at that depth
  keeps only its content. Every node the output opens it also closes, at
  the element's own end or at the end of the output.
- HS-5. Size. An event's output holds at most `RICH_TEXT_MAX_SPANS`
  (4,096) spans, counting every inline node of the model, and at most
  `RICH_TEXT_MAX_TEXT` (65,536) UTF-8 bytes of text over all its text
  runs, the per-event limits ui-and-keyboard.md proposes
  ([Limits](ui-and-keyboard.md#rich-text-formatted_body-to-kyubis-span-model)).
  The cut is made in document order: content is kept until the next span
  or byte would pass a limit, a text run is cut only at a Unicode scalar
  boundary, and the rest is dropped, with the result marked as
  shortened. The output size is bounded by a linear function of the
  input size. As built: a span is an inline node, a text run, a line
  break or an image; a block and a rule are none. A text that does not
  fit is cut at the last scalar boundary that does, and adds no run when
  that is its start. The output holds at most two tokens for each token
  of the input. An empty text makes no run.
- HS-6. Text kept in order. The output's text is the input's text in
  order, minus the content of the elements HS-1 drops with their
  content, cut only where HS-5 requires. Stated as one equation: the
  bytes the output's text runs show, joined, are a start of the bytes of
  the input's texts outside the dropped elements, joined, and all of
  them unless the result is marked as shortened.
- HS-7. Colour contrast. A kept colour is adjusted to at least 4.5:1
  contrast against the theme's background, computed in integers, and
  dropped under a high-contrast theme. The rule, written with the code
  (2026-12-04): relative luminance is WCAG's 0.2126 R + 0.7152 G +
  0.0722 B over a table of the 256 linear channel values in
  ten-thousandths, and two colours have the contrast when 2 (L1 + 0.05)
  is at least 9 (L2 + 0.05), L1 the lighter. A colour that has it is
  kept as it is. One that lacks it is moved toward white when the
  background's luminance is at most 0.18333333 and toward black
  otherwise, an eighth of the way at a time, and the first step that has
  the contrast is taken; the eighth step is white or black itself, which
  is proved to have it against every background. Only a text colour is
  kept. A `data-mx-bg-color` is dropped: text inside an element with its
  own background, a nested `data-mx-color` among it, would be drawn on a
  background the adjustment did not see, and keeping it needs the
  sanitizer to carry the background down the nesting
  ([Q142](open-questions.md#for-the-user)).
- HS-8. Totality. `sanitize` never panics. An empty result is reported
  as such, so the shell shows `body` as plain text. It takes any list of
  tokens: a `Close` without its `Open` is passed over, and an element
  left open is closed at the end.

**Not proved.** That the HTML parser builds the tree the input means,
which fuzzing checks, and that the shell writes it out in document order
with a `Close` for every `Open`, void elements such as `br` included: a
`br` written without one leaves its frame for its parent's `Close` to
take, and inside a dropped element it leaves the rest of the message
dropped; that GPUI draws the model faithfully; that the integer
linearization table for contrast is correct, which a test compares with
WCAG's formula in floating point; that the composer's Markdown output
stays within the same allowlist, unless the composer passes it through
`sanitize` too (proposed); that blocks and inlines nest as HTML's
content model says, since the renderer draws any nesting; white space,
which is kept as the parser gives it.

**Effort.** 300 to 500 exec lines; 900 to 2,000 proof lines; 2 to 3
weeks.

### 17. Attachment decisions

**Purpose.** What kyubi sends carries metadata too, and D16's review
covers it: a local file name, fallback text in the UI's language, EXIF
location ([D16](architecture.md#decision-records),
[Metadata in content](privacy-and-security.md#metadata-in-content)).
[privacy-and-security.md](privacy-and-security.md#core-and-shell) places
the decisions over attachments in `kyubi-core` and owns their rules.
This component specifies four of them: the neutral outbound name, `body`
and `filename`, fixed-language generated text, and the attachment send
permit. The rest of that table (strip, re-encode, ask or refuse; the
keep allow-lists; the orientation transform) is listed under
[Decisions without a section yet](#decisions-without-a-section-yet).
(Since 2026-12-07 it is specified here too, as AT-9 to AT-17: "The
processing step" below. The saved-file name of
[Saved files and data directories](privacy-and-security.md#saved-files)
follows it as AT-18 and AT-19, and the size and the format of a
re-encoded image as AT-20 to AT-23 since 2026-12-12, the format as AT-32
since 2026-12-13.) `kyubi-media` sniffs, decodes, re-encodes and
re-parses, and converts what the independent parser found into the plain
inventory this component decides on (a candidate island,
[Verified islands](#verified-islands)). The same rules cover every
upload path: message attachments, profile, room and space avatars,
image-pack images and stickers. Every rule here is **proposed**.

**Status (2026-12-04).** Written and verified in
`kyubi-core::attachment`: AT-1 to AT-8 (ledger entry "Attachment
decisions"). The account actor's poll sends call `generated_text` for
the fallback of a poll start and of a poll end. Since 2026-12-07 (M6
R5-A) the account actor calls `attachment_permit` over the inventory of
`kyubi-media`'s processed item (`kyubi_media::Prepared`) before the one
upload path, `kyubi_matrix::account::attachments::upload`, which takes
the permit by value and sends the name, `body` and `filename` it
carries.

*Sketch, as the code has it:*

```rust
pub enum Stem { Image, Video, Audio, VoiceMessage, File }
pub enum MimeKey { Jpeg, Png, Gif, Webp, Heic, Avif, Mp4, Webm, QuickTime,
                   Ogg, Mp3, M4a, Flac, Wav, Pdf, Zip, Text }   // the fixed allow-list
pub struct Sniffed { stem: Stem, mime: Option<MimeKey> }        // None: no entry on the list

pub fn neutral_name(s: Sniffed) -> (r: String)
    ensures r@ == spec_neutral(s), spec_name_language(r@);

pub fn outbound_name(keep_name: bool, s: Sniffed, original: &str) -> (r: String)
    ensures r@ == spec_outbound_name(keep_name, s, original@);

pub fn body_and_filename(caption: Option<&str>, keep_name: bool, s: Sniffed, original: &str)
    -> (r: (String, Option<String>))                       // (body, filename)
    ensures r@ == spec_body_filename(caption, spec_outbound_name(keep_name, s, original@));

pub enum Generated<'a> { VoiceMessage, Location, LocationAttachment,
                         PollFallback { question: &'a str, answers: &'a [String] }, PollEnd }
pub fn generated_text(kind: Generated<'_>) -> (r: String)
    ensures r@ == spec_generated(kind@);

pub struct Finding { id: u64, kind: FindingKind }          // FindingKind: Location, ..., Unknown
pub struct Inventory { findings: Vec<Finding>, parse_ok: bool }   // from the independent re-parse
pub enum Unstrippable { Ask, Refuse }
pub enum UploadDest { Room(u64), ProfileAvatar, RoomAvatar(u64), UserImagePack, RoomImagePack(u64) }
pub struct Upload<'a> { acct: AcctId, dest: UploadDest, item: u64, sniffed: Sniffed,
                        caption: Option<&'a str>, keep_name: bool, original: &'a str }
pub enum NotClean { ParseFailed, Refused, Unconfirmed { finding: u64 } }

pub struct AttachmentPermit {                              // capability token: private fields, no Clone
    acct: AcctId, dest: UploadDest, item: u64,
    name: String, body: String, filename: Option<String>,
    _issued: Ghost<IssueFacts>,                            // the facts it was issued under
}

pub fn attachment_permit(upload: &Upload<'_>, inv: &Inventory, confirmed: &[u64],
                         policy: Unstrippable)
    -> (r: Result<AttachmentPermit, NotClean>)
    ensures r is Ok <==> spec_clean_or_confirmed(inv@, confirmed@, policy),
            r matches Err(reason) ==> spec_refusal(inv@, confirmed@, policy, reason),
            r matches Ok(p) ==> spec_permit_ok(p@, p.issued_under());
```

`item` is the handle `kyubi-media` gives one processed item, so a permit
names the bytes the shell will upload without the core holding them. A
room is the shell's interned key, never a room ID. The fixed table of
stems, extensions and generated texts is owned by
[privacy-and-security.md](privacy-and-security.md#file-names-bodies-and-generated-text).

The sketch departs from the one this section had before the code, in
four places (2026-12-04). `body_and_filename` takes the sniffed type and
computes the neutral name itself, where it took a neutral name as a
string: a caller could have passed any text. `generated_text` takes one
argument whose kinds carry their own inputs (AT-5). The upload's facts
are one struct, `Upload`. And `outbound_name` is a function of its own,
because the permit and the review panel both need the name the item is
sent under.

**Properties to prove.**

- AT-1. Neutral names come from a finite set. Every output of
  `neutral_name` is a stem (`image`, `video`, `audio`, `voice-message`,
  `file`), a `.`, and an extension from the fixed allow-list, or
  `file.bin`. Every byte is in `[a-z0-9.-]`, one byte a character, and a
  name has at most 18 bytes. (privacy-and-security.md states `[a-z.-]`,
  but its own example `video.mp4` has a digit; the alphabet here
  includes digits.) This is the device-name proof pattern (DN-1, DN-2).
  The stem says what the item is sent as and the extension comes from
  the sniffed type; the two are independent facts from the shell, so
  `image.mp4` is a name of the set.
- AT-2. The original name never leaks. `neutral_name` takes no name at
  all, and with `keep_name` false, `outbound_name` and
  `body_and_filename` give the same answer for every `original`: no byte
  of the original name reaches `body` or `filename`.
- AT-3. Fallback. A sniffed type with no allow-list entry gives
  `file.bin`, whatever its stem.
- AT-4. `body` and `filename`. The name an item is sent under is the
  neutral name, or the original name when `keep_name` is true and the
  original name is not empty: an empty name cannot be kept. With a
  non-empty caption, `body` is the caption and `filename` is that name.
  Without one (an empty caption counts as none), `body` is that name and
  `filename` is absent. `body` is never empty, because the spec requires
  it in media events.
- AT-5. Generated text in a fixed language. `generated_text` returns its
  kind's entry of the one table, `spec_generated`: a fixed English
  constant, or, for a kind that carries the user's own text, that text
  at the kind's places and nothing else. Each kind takes its own typed
  inputs (the earlier sketch's `fields: &[UserField]` is gone), so a
  text cannot be asked for with the wrong number of fields. It has no
  locale input, so its output is the same whatever the UI language. A
  number is written as its decimal numeral: ASCII digits, no sign, no
  separator, no leading zero. A kind that needs a time takes it as an
  integer and writes it as UTC ISO 8601, never in a locale format; no
  kind takes a time yet (2026-12-04). The table's texts are in
  [privacy-and-security.md](privacy-and-security.md#file-names-bodies-and-generated-text).
- AT-6. The send permit. `attachment_permit` returns `Ok` exactly when
  the re-parse succeeded and either the inventory holds no finding, or
  `policy` is `Ask` and every finding in it is among those the user
  confirmed for this item. A failed re-parse, or a finding of kind
  `Unknown`, counts as not clean. Read as follows (2026-12-04): a failed
  re-parse never gets a permit, whatever was confirmed, since the first
  sentence asks for a re-parse that succeeded
  ([Q141](open-questions.md#for-the-user)); a finding of kind `Unknown`
  counts like any other, so it refuses the item under `Refuse` and needs
  its own confirmation under `Ask`. A refusal says why: the re-parse
  failed, the policy refuses, or a finding is not confirmed, in which
  case it names the first such finding.
- AT-7. Binding. A permit names its account, its destination, the
  processed item, the name the item is sent under, and the `body` and
  `filename` that `attachment_permit` computed itself by AT-1 to AT-4
  from the sniffed type, the caption, the keep-name flag and the
  original name, so the shell cannot pass in a name the rules did not
  produce. The review panel shows these values, read from the same
  functions. It satisfies a type invariant recording that AT-6 held for
  the facts it was issued under, which it carries as ghost state, has
  private fields, no public constructor and no `Clone`, and the upload
  path in `kyubi-matrix` takes it by value. (Unforgeability is Rust
  privacy, as for KS-26.)
- AT-8. Determinism and totality. Every function never panics and
  depends only on its inputs.

**A poll end's text (read 2026-12-12; AT-5 is not changed).** The
owner's answer to [Q140](open-questions.md#for-the-user)
([D80](architecture.md#decision-records)) has AT-5's table match what
Element X sends for a poll's end, once its source was read. It was read,
and it gives two texts: Element X iOS sends
`The poll with event id: <event ID> has ended`, and Element X Android
the same with a full stop; Q140 names the files, the commits and the
date. Neither names the top answer, and both hold the poll start's event
ID, which `Generated::PollEnd` does not carry. The table keeps
`The poll has ended.`: choosing between the two, and putting an event ID
into the text, is the owner's ([Q298](open-questions.md#for-the-user)),
and `generated_text` has a caller, so a choice frozen here would be sent
once proved. The change, when it comes, gives `PollEnd` the event ID as
text, adds a row to AT-5's table in
[privacy-and-security.md](privacy-and-security.md#file-names-bodies-and-generated-text)
and changes the call in `kyubi-matrix`'s `account/polls.rs`.

**The processing step (added 2026-12-07).** The rest of
[privacy-and-security.md's table](privacy-and-security.md#core-and-shell)
was specified on 2026-12-07 by the verus-specifier, in three submodules
of `kyubi-core::attachment` (ledger entry "Attachment decisions (the
processing step)"); the verus-prover proved them the same day, and
`kyubi-media` calls them since 2026-12-07 (`kyubi_media::process`; the
re-encode stops before the decisions that have no core function, below,
and the ffmpeg routes, built in `kyubi-media` since 2026-12-12, are not
given an ffmpeg by the account actor yet). They are what `kyubi-media`
asks before an item reaches the permit: what to do with the item, which
parts of an image survive a strip, and how its orientation is carried.

*Sketch (as specified):*

```rust
pub enum Action { ReEncode, Strip, AsIs, Ask, Refuse }
pub struct ActionFacts { pub mime: Option<MimeKey>, pub animated: bool, pub strip: bool,
                         pub original_quality: bool, pub unstrippable: Unstrippable,
                         pub ffmpeg: bool, pub policy: NetworkPolicy }
pub fn attachment_action(facts: ActionFacts, inventory: &Inventory) -> (action: Action)
    ensures action == spec_action(facts, inventory@);

pub enum Verdict { Keep, Drop, End }
pub fn jpeg_verdict(marker: u8, data: &[u8]) -> (verdict: Verdict)
    ensures verdict == spec_jpeg_verdict(marker, data@);
pub fn png_verdict(kind: &[u8]) -> (verdict: Verdict) ensures verdict == spec_png_verdict(kind@);
pub fn webp_verdict(code: &[u8]) -> (verdict: Verdict) ensures verdict == spec_webp_verdict(code@);
pub struct GifBlock<'a> { pub introducer: u8, pub label: u8, pub application: &'a [u8] }
pub fn gif_verdict(block: GifBlock<'_>) -> (verdict: Verdict) ensures verdict == spec_gif_verdict(block);
pub fn kept_places(verdicts: &[Verdict]) -> (kept: Vec<usize>)
    ensures kept@.map_values(|i: usize| i as int) == spec_kept_places(verdicts@, verdicts@.len());
pub fn webp_flags(flags: u8, orientation_block: bool) -> (kept: u8)
    ensures kept == spec_webp_flags(flags, orientation_block);

pub enum Transform { Upright, FlipHorizontal, Rotate180, FlipVertical,
                     Rotate90FlipH, Rotate90, Rotate270FlipH, Rotate270 }
pub fn orientation_transform(tag: u16) -> (transform: Transform)
    ensures transform == spec_transform(tag);
pub fn orientation_exif(transform: Transform) -> (block: Vec<u8>)
    ensures block@ == spec_orientation_exif(transform);
pub fn orientation_block(tag: u16) -> (block: Option<Vec<u8>>)
    ensures block is Some <==> 2 <= tag <= 8;
pub fn orientation_of_block(bytes: &[u8]) -> (transform: Option<Transform>)
    ensures transform == spec_orientation_of_block(bytes@);
```

`inventory` is what `kyubi-media`'s parse of the item as the user gave
it found, in the type AT-6 reads. `mime` is the sniffed type on AT-1's
allow-list, or none. `ffmpeg` says whether there is an ffmpeg kyubi may
run: the one `privacy.attachments.ffmpeg_path` names, or one on `PATH`
that the user approved ([D51](architecture.md#decision-records)).

- AT-9. The action. With `privacy.attachments.strip` on, a still JPEG,
  PNG, WebP or GIF image is re-encoded, or stripped by the keep lists
  when original quality is asked for and its parts could be read. An
  animated one is stripped, since re-encoding would lose the animation.
  A HEIC or AVIF image is re-encoded, and an MP4 or QuickTime video
  stripped, through the user's ffmpeg, where there is one and the
  account's policy is neither `tor` nor `tor-external`: ffmpeg is a
  network client of its own, and
  [Q107](open-questions.md#settled-by-a-test-or-prototype) is open.
  Audio is stripped of its tags. Nothing is stripped by kyubi's own code
  whose parse failed, since a strip works on the parts the parse found.
  Every other item is left as it is: WebM video, documents, archives,
  plain text, a type without an entry, an image or a video that would
  need an ffmpeg that may not run, and every item while the setting is
  off.
- AT-10. An item left as it is gets the permit's answer. Its inventory
  is the one the permit will read, so the action says now what AT-6 will
  say: `Refuse` when the parse failed, or when it found something and
  `privacy.attachments.unstrippable` is `refuse`, and then no
  confirmation gets a permit; `AsIs` when the parse found nothing, and
  then a permit needs no confirmation; `Ask` otherwise, and then a
  permit is issued exactly when every finding is confirmed. An item that
  is re-encoded or stripped is judged by AT-6 alone, over the re-parse
  of what the step produced.
- AT-11. The JPEG keep list. `jpeg_verdict` takes a segment's marker
  code and its data. The end-of-image marker (`0xD9`) is kept and ends
  the file. The coding segments are kept: the codes `0xC0` to `0xDF` but
  for the reserved `0xC8`, which are the frame headers, the Huffman,
  arithmetic and quantization tables, the restart interval and markers,
  the start of image and of a scan, the number of lines and the
  hierarchical mode's two. An APP14 segment (`0xEE`) is kept exactly
  when its data begins with `Adobe`. Everything else is dropped: APP0 to
  APP13, APP15, comments and every reserved code.
- AT-12. The PNG keep list. `png_verdict` takes a chunk's type as the
  four bytes the file holds. `IEND` is kept and ends the file. `IHDR`,
  `PLTE`, `IDAT`, `tRNS`, `sRGB`, `gAMA`, `cHRM`, `cICP`, `acTL`, `fcTL`
  and `fdAT` are kept. Every other chunk is dropped: the text chunks,
  `eXIf`, `tIME`, `iCCP`, `pHYs` and any type the list does not name.
- AT-13. The WebP keep list and flags. `webp_verdict` keeps `VP8 `,
  `VP8L`, `VP8X`, `ALPH`, `ANIM` and `ANMF` and drops every other chunk,
  `EXIF`, `XMP` and `ICCP` among them; no chunk ends the file.
  `webp_flags` gives the flags byte of `VP8X` after the strip: the alpha
  and the animation flag stay as the file had them, the ICC flag, the
  XMP flag and the reserved bits are cleared, and the EXIF flag is set
  exactly when kyubi puts its own orientation block in (AT-17).
- AT-14. The GIF keep list. `gif_verdict` takes a block's introducer, an
  extension's label and an application extension's eleven bytes. The
  trailer is kept and ends the file. An image is kept, the graphic
  control extension, and the application extension `NETSCAPE2.0`, which
  holds the loop count. Everything else is dropped: comments, plain
  text, every other application extension and a block of no known kind.
- AT-15. Nothing after the end. `kept_places` takes the verdicts on a
  file's parts in the file's order and names the parts that are written,
  by their places: exactly those that are not dropped and that no ending
  part stands before, each once and in order. So a dropped part is never
  written, and nothing after a JPEG's first end-of-image marker, a PNG's
  `IEND` or a GIF's trailer is: appended images, a motion photo's video
  and any other trailing bytes go.
- AT-16. The orientation transform. `orientation_transform` takes the
  value of the EXIF `Orientation` tag. The values 1 to 8 name the eight
  transforms of the EXIF table, 1 being none; any other value names no
  transform either, as for an image without the tag. Each transform has
  one value and each value one transform.
- AT-17. The orientation block. `orientation_exif` writes one of eight
  constant byte strings, one for each transform: 26 bytes, a big-endian
  TIFF header and one directory whose one entry is `Orientation` (tag
  `0x0112`, type SHORT, count 1) with the transform's value, with no
  other tag, no thumbnail and no second directory. The eight strings
  differ in one byte. `orientation_block` says which of them a stripped
  image gets: none when its value names no transform, so an upright
  image carries no EXIF at all, and the transform's block otherwise.
  `orientation_of_block` answers a transform exactly when the bytes are
  that transform's block, byte for byte, so the re-parse of what kyubi
  wrote can tell its own block from a finding, and nothing else passes
  as kyubi's.

The bytes of a block, with `V` the value 1 to 8:

```text
4D 4D 00 2A  00 00 00 08    "MM", 42, the directory at offset 8
00 01                       one entry
01 12  00 03  00 00 00 01   Orientation, SHORT, count 1
00 0V  00 00                the value, and padding
00 00 00 00                 no next directory
```

It is the TIFF structure alone, which img-parts 0.4.2's `set_exif` takes
for all three formats: it writes `Exif\0\0` before it in a JPEG's APP1
segment (`JpegSegment::new_exif`) and nothing before it in a PNG's
`eXIf` chunk and a WebP's `EXIF` chunk (read in the registry on
2026-12-07).

The codes the keep lists compare were checked on 2026-12-07 against the
constants of the libraries the workspace locks, read in the registry:
the JPEG marker codes against img-parts 0.4.2's `jpeg/markers.rs`
(`SOF0` to `SOF15`, `DHT`, `JPG`, `DAC`, `RST0` to `RST7`, `SOI`, `EOI`,
`SOS`, `DQT`, `DNL`, `DRI`, `DHP`, `EXP`, `APP0` to `APP15`, `COM`); the
PNG chunk types against png 0.18.1's `chunk.rs`; the WebP chunk codes,
with the spaces of `VP8` and `XMP `, against img-parts' `CHUNK_*`
constants and the `VP8X` flag bits against its `webp/flags.rs`; and the
GIF block and extension codes and `NETSCAPE2.0` against gif 0.14.2's
`common.rs` and `reader/mod.rs`. All agree. The shell tests compare the
core with the same codes written out again, so they would not have shown
a wrong one.

Where the design did not speak, these readings were made on 2026-12-07
for AT-9 to AT-17, for the owner to confirm. The first three are
[Q161](open-questions.md#for-the-user).

- The design names four actions: strip, re-encode, ask, refuse. A fifth,
  `AsIs`, is for an item kyubi does not process whose parse found
  nothing: a clean PDF, a text file. AT-6 gives such an item a permit
  without a question, so "ask" would ask about nothing.
- A video in which the parse found nothing is such an item. The design
  says kyubi "sends a video unmodified only after the user confirms it
  in the review panel, which lists what was found"; that is read as
  being about what was found, since AT-6, which stays as it is, issues a
  permit for a clean inventory.
- With `privacy.attachments.strip` off nothing is processed, and the
  item's own inventory decides: a photo with EXIF is then asked about
  finding by finding, or refused under `refuse`.
- A still image whose parts could not be read is re-encoded also when
  original quality was asked for: the default is the more private of the
  two. An animated one cannot be re-encoded and is refused, as AT-6
  refuses a failed parse.
- A still GIF is a raster image like the others: re-encoded, or filtered
  by AT-14 under original quality. The design gives the block filter for
  animated GIFs alone.
- WebM video is left as it is whether or not there is an ffmpeg: the
  design's `-format_whitelist` names `mov` and `mp4`.
- The JPEG list keeps the number-of-lines segment and the hierarchical
  mode's two (`0xDC`, `0xDE`, `0xDF`), which the research record's list
  does not name and the design's "coding segments" covers (ITU-T T.81's
  marker table, recalled and not re-read). Each has a fixed size, and
  dropping one breaks the image that uses it.
- An APP14 segment is kept when its data begins with `Adobe`, whatever
  follows those five bytes.
- A PNG ends at `IEND` and a GIF at its trailer, as a JPEG ends at its
  end-of-image marker; the design says so of the JPEG alone.
- The GIF list drops the plain text extension, and keeps `NETSCAPE2.0`
  alone of the loop extensions.
- The design counts eight constant byte strings. All eight are in the
  core's table; the one for an upright image is never inserted, since it
  would add an EXIF block that says nothing.
- A block is big-endian. Either byte order reads the same.
- The eight blocks, and the tables an image re-encoded by kyubi carries,
  mark an image as sent from kyubi, as the design accepts for the
  encoder's tables.

**The saved-file name (added 2026-12-07).** The sender chooses an
inbound file's name and extension, so "Save as" never takes them as
given
([Saved files and data directories](privacy-and-security.md#saved-files)).
The name the save dialog pre-fills is
`kyubi-core::attachment::saved_name`, specified on 2026-12-07 by the
verus-specifier (ledger entry "Attachment decisions (the saved-file
name)"); the verus-prover proved it the same day, and nothing calls it
yet: no "Save as" exists.

*Sketch (as specified):*

```rust
pub fn saved_name(sniffed: Sniffed, offered: &str) -> (name: String)
    ensures name@ == spec_saved_name(sniffed, offered@),
            !spec_shell_interpreted(encode_utf8(name@)),
            name@.len() > 0;
```

`sniffed` is the type sniffed from the file's bytes (AT-1's `Sniffed`),
and `offered` the name the sender's event carries.

- AT-18. The extension is the sniffed type's.
  *Superseded in part on 2026-12-13 by AT-27 to AT-29:* "the offered
  name" is the offered name cleaned, cut and kept from being a device
  name, and "nothing is taken away" holds only of a name that needs none
  of the three. For a type on AT-1's allow-list the name ends in that
  type's extension: it is the offered name when that already ends in it,
  in any ASCII case, and the offered name with a full stop and the
  extension appended otherwise. Nothing is taken away from the offered
  name, so the user sees what the sender called the file. An offered
  name that is empty once the dots and spaces at its end are gone gives
  the neutral name of the sniffed type (AT-1). For a type without an
  entry the name is the offered one, or the offered one with `.bin`
  (AT-19).
- AT-19. Never a name the shell interprets.
  *Superseded in part on 2026-12-13 by AT-26:* the list is thirteen
  extensions, these six and seven more. A name is one the shell
  interprets when, without the dots and spaces it ends in, it ends in
  `.lnk`, `.url`, `.library-ms`, `.searchconnector-ms`, `.scf` or
  `.desktop`, in any ASCII case. No answer of `saved_name` is such a
  name, whatever was sniffed and whatever was offered. For a type
  without an entry, an offered name of that kind gets `.bin` appended;
  for a type with one, the name ends in an extension of the allow-list,
  none of which the shell interprets.

Readings made on 2026-12-07, for the owner to confirm:

- The design names four extensions and "inferred, `.scf`, `.desktop` and
  the like". The core's list is those six. Which further types belong on
  it is [Q162](open-questions.md#for-the-user).
- The extension is appended, never put in place of the offered one:
  `photo.png` whose bytes are a JPEG becomes `photo.png.jpg`. The design
  says where the extension comes from and not what becomes of the old
  one.
- Dots and spaces at the end of a name do not hide an extension, since
  Windows drops them when it creates the file: `x.lnk.` and `x.lnk` get
  `.bin` too.
- A file of a type without an entry keeps any other extension it was
  offered with, `.exe` included: the design appends `.bin` for the types
  the shell reads on sight, and such a file still gets its
  `Zone.Identifier`.
- Nothing else of the name is judged: a path separator, a control
  character, a right-to-left override, a reserved device name, the
  name's length. The save dialog shows the name, and the user picks the
  place. (Superseded on 2026-12-13 by AT-27 to AT-29, for the owner's
  answer to Q162.)

**The saved-file name cleaned (added 2026-12-13).** The owner's answer
to [Q162](open-questions.md#for-the-user)
([D80](architecture.md#decision-records)) adds seven extensions to
AT-19's six and has the core clean the rest of the offered name: path
separators and control characters are replaced, bidirectional override
and isolate characters are removed, a reserved device name is changed so
that it is no longer one, and the name is cut to a length the file
systems allow, keeping its extension. "The exact replacements are the
verus-specifier's to state": they are AT-26 to AT-29, specified and
frozen (ledger entry "Attachment decisions (the saved-file name
cleaned)"). They change `spec_saved_name` and add to `saved_name`'s
`ensures`; its body was rewritten and AT-26 to AT-29 were proved on
2026-12-13 against that spec. Nothing calls `saved_name` yet.

*Sketch (as specified):*

```rust
pub fn saved_name(sniffed: Sniffed, offered: &str) -> (name: String)
    ensures name@ == spec_saved_name(sniffed, offered@),
            !spec_shell_interpreted(encode_utf8(name@)),      // thirteen extensions
            name@.len() > 0,
            spec_trimmed(encode_utf8(name@)).len() > 0,       // not blank
            sniffed.mime matches Some(mime) ==>
                ends_folded(encode_utf8(name@), spec_dot_extension(mime)),
            forall|k: int| 0 <= k < name@.len() ==> {
                let c = name@[k];
                &&& c != '/' &&& c != '\\' &&& c != ':'
                &&& c as u32 >= 0x20 &&& !(0x7f <= c as u32 <= 0x9f)
                &&& !(0x202a <= c as u32 <= 0x202e)
                &&& !(0x2066 <= c as u32 <= 0x2069)
            },
            !spec_reserved(name@),
            encode_utf8(name@).len() <= 255;
```

Every clause after the first is said of the answer itself, whatever was
offered. `spec_saved_name` applies the rules in this order: the offered
name is cleaned (AT-27) and cut (AT-29); a name that is then blank gives
the neutral name (AT-18); any other is kept from being a device name
(AT-28) and gets the sniffed type's extension (AT-18), or `.bin` (AT-19,
AT-26).

- AT-26. Thirteen extensions. A name is one the shell interprets when,
  without the dots and spaces it ends in, it ends in one of AT-19's six
  or in `.pif`, `.website`, `.theme`, `.search-ms`, `.appref-ms`,
  `.webloc` or `.inetloc`, in any ASCII case. No answer of `saved_name`
  is such a name, and a name of that kind for a type without an entry
  gets `.bin` appended, as AT-19 has it for the six.
- AT-27. Cleaning. The offered name is cleaned character by character
  and in order. A bidirectional control is left out: U+202A to U+202E
  (the embeddings, their pop and the overrides) and U+2066 to U+2069
  (the isolates and their pop). A path separator (`/`, `\`), a colon and
  a control character (U+0000 to U+001F, U+007F to U+009F) become `_`.
  Every other character stays. So no answer of `saved_name` holds a
  separator, a colon, a control character or a bidirectional control,
  whatever was offered; a name behind a right-to-left override is shown
  in the order it is stored in; and a name of plain characters is not
  changed by the cleaning.
- AT-28. No reserved device name. A name is a reserved device name of
  Windows when what stands before its first full stop, without the
  spaces that end it, is `CON`, `PRN`, `AUX` or `NUL`, or `COM` or `LPT`
  and one of the digits `1` to `9` or the superscript digits one, two
  and three (U+00B9, U+00B2, U+00B3), in any ASCII case: `NUL`,
  `nul.txt`, `NUL.tar.gz`, `CON .txt` and `COM¹` are, `COM0`, `COM10`,
  `CONSOLE` and `_CON` are not. Such a name gets a `_` before it. No
  answer of `saved_name` is a reserved name.
- AT-29. The length. A cleaned name of more than 240 bytes of UTF-8 is
  cut to at most 240. It keeps its extension, which is the name from its
  last full stop on when that full stop is not its first character and
  the extension with its full stop has at most 16 bytes, and before it
  the longest beginning of the rest that fits, ending between two
  characters. A name within 240 bytes is not cut. What the other rules
  add is at most one `_`, a full stop and an extension of four bytes, so
  no answer of `saved_name` has more than 255 bytes, the longest name of
  the file systems kyubi runs on.

Each is stated twice ([D77](architecture.md#decision-records)). In
`saved_name`'s `ensures`, beside `spec_saved_name`: the clauses of the
sketch, written over the answer's own characters and bytes. And by
lemmas. AT-26: `lemma_at19_never_a_name_the_shell_interprets`, restated
with the thirteen extensions as byte lists and what `.bin` is appended
to. AT-27: `lemma_at27_cleaning` (which characters stay, as code points;
a cleaned name holds only those and is never longer; a plain name is
unchanged; cleaning two names and joining them is cleaning the joined
name; one character alone) and `lemma_at27_cleaning_in_values` (six
names, among them `gpj` behind a right-to-left override and a name with
a left-to-right mark, which stays). AT-28:
`lemma_at28_reserved_names_in_values` (twelve reserved names and ten
that are not) and `lemma_at28_unreserved` (never reserved afterwards;
unchanged when it was not; `_` and the name when it was; an extension
changes nothing). AT-29: `lemma_at29_the_cut` (at most 240 bytes; a
short name untouched; a cut name begins as the name did and ends in the
extension kept; no longer beginning fits) and
`lemma_at29_the_extension_kept` (what an extension is, without the
recursion, and four values). AT-18 as it now stands:
`lemma_at18_the_extension_is_the_sniffed_types`, restated over the name
that was cleaned, cut and kept from being a device name, with the old
conclusion for an offered name that needs none of the three.

The reserved names and characters were read on 2026-12-12 in Microsoft's
"Naming Files, Paths, and Namespaces"
(<https://learn.microsoft.com/en-us/windows/win32/fileio/naming-a-file>):
the reserved characters `< > : " / \ | ? *`, the NUL character and the
characters 1 to 31; the reserved names `CON`, `PRN`, `AUX`, `NUL`,
`COM1` to `COM9`, `COM¹`, `COM²`, `COM³`, `LPT1` to `LPT9`, `LPT¹`,
`LPT²`, `LPT³`, "also avoid these names followed immediately by an
extension; for example, NUL.txt and NUL.tar.gz are both equivalent to
NUL"; and that a name should not end in a space or a full stop. The
seven extensions are the owner's list; that the shell interprets each
was not checked.

Readings made on 2026-12-13 for AT-26 to AT-29 where the answer was
silent, for the owner to confirm
([Q296](open-questions.md#for-the-user)):

- **The replacement is `_`**, one for each character replaced, so the
  name keeps its length and its shape.
- **The colon is replaced with the separators.** On Windows it parts a
  drive and an alternate data stream from a name, and on classic macOS
  it was the separator. The answer names "path separators".
- **`< > " | ? *` stay.** Windows refuses them in a name; the answer
  does not name them, and the save dialog reports them. They are not a
  way to write outside the folder the user picked.
- **The embeddings are removed with the overrides.** The answer names
  "bidirectional override and isolate characters"; U+202A to U+202C
  reorder text as the overrides do. The marks U+200E, U+200F and U+061C
  stay: they reorder nothing by themselves, and right-to-left names need
  no control to be drawn right.
- **A device name gets `_` in front.** `_NUL.txt` keeps the offered name
  readable and its extension where it was.
- **A device name is judged before its first full stop and without the
  spaces that end that part**, as Microsoft's page has it for
  `NUL.tar.gz`; the superscript digits count; `COM0` and `LPT0` are not
  reserved on that page and are not here. `CONIN$` and `CONOUT$` are not
  on it either and are left.
- **The cut is at 240 bytes of UTF-8**, not at 255: what the rules add
  afterwards then always fits, and one number serves every file system.
  NTFS counts 255 UTF-16 units, which a name of 255 UTF-8 bytes never
  exceeds.
- **The extension a cut keeps is the last one, of at most 16 bytes with
  its full stop.** `archive.tar.gz` keeps `.gz`; a longer "extension" is
  taken for part of the name and cut with it.
- **The order.** Cleaning comes first, so what the later rules judge is
  the name as it will be saved. A name that is blank once cleaned and
  cut gives the neutral name. The cut may end a name in a space or a
  full stop, which Windows drops; AT-19's trimming already reads names
  so, and no rule removes them.
- **AT-18's "nothing is taken away" now holds of a name that needs no
  cleaning**: one of plain characters, no device name and at most 240
  bytes. Of any other, what is kept is the cleaned and cut name.

**The size and the format of a re-encoded image** (added 2026-12-12,
ledger entry "Attachment decisions (the size and the format of a
re-encoded image)"). A still image that AT-9 says to re-encode is
decoded, turned upright and converted to sRGB. Then the design has two
steps that had no core function: "Downscale to a long edge of
`privacy.attachments.max_dimension` (2048 px), unless the user picks
original quality", and "Encode JPEG, or PNG when the image has alpha"
([privacy-and-security.md](privacy-and-security.md#images), steps 5 and
6). Specified by the verus-specifier in the submodule
`attachment::encode` and frozen
([D77](architecture.md#decision-records)), and proved against that spec
by the verus-prover the same day without a change to it, so AT-20 to
AT-23 were **proved** (AT-22 is superseded since 2026-12-13, as the next
paragraph says); `kyubi-media` does not ask them yet: its re-encode
still stops with `MediaError::Undecided` ([TODO.md](../TODO.md)).
Component 17 is on the high-stakes list, so the owner reads the
functions' top-level `ensures`.

**The format changed on 2026-12-13** (ledger entry "Attachment decisions
(the format of a re-encoded image, from its pixels)"). The owner
answered [Q260](open-questions.md#for-the-user)
([D85](architecture.md#decision-records)): the size stands as specified,
and an image is written as JPEG when no pixel is transparent and as
lossless WebP when one is, where AT-22 wrote PNG for an image with an
alpha channel. AT-32 states the new rule and supersedes AT-22.
`image_encoding` takes whether a pixel is transparent in place of
whether the image has an alpha channel, and `Encoding` has `Webp` where
it had `Png`. Specified by the verus-specifier and frozen
([D71, D77](architecture.md#decision-records)), and proved against that
spec by the verus-prover the same day without a change to it, so AT-32
is **proved**. AT-20, AT-21 and AT-23 stand as proved, and `scaled_size`
and its lemmas are untouched. `kyubi-media` does not ask
`image_encoding` yet.

*Sketch (as verified; the format as of 2026-12-13):*

```rust
pub struct Pixels { pub width: u32, pub height: u32 }
pub enum ScaleRefusal { Empty, Unread, Zero }
pub enum Encoding { Jpeg, Webp }

pub fn scaled_size(width: u32, height: u32, max_dimension: Option<u32>,
                   original_quality: bool) -> (size: Result<Pixels, ScaleRefusal>);
pub fn image_encoding(transparent: bool) -> (encoding: Encoding);
pub fn encoded_as(encoding: Encoding) -> (sniffed: Sniffed);
```

`width` and `height` are the decoded image's, after its orientation was
applied. `max_dimension` is `privacy.attachments.max_dimension` as it
was read, and `None` when the read failed. `original_quality` is what
`attachment_action` was told for the item. `transparent` is whether any
pixel of the image, as it is about to be written, is transparent, which
AT-32 defines. (Until 2026-12-13 the argument was `has_alpha`, whether
the decoded image has an alpha channel, and the second format `Png`.)

- AT-20. The bound. Unless original quality was asked for, neither side
  of the answer is greater than `max_dimension`, and without a bound
  there is no answer. No answer is larger than the image on either side:
  the rule only ever makes an image smaller. A greater bound never gives
  a smaller image. With original quality the answer is the image's own
  size and the bound is not looked at, read or not.
- AT-21. The scale. An image keeps its size exactly when original
  quality was asked for or neither of its sides is greater than the
  bound. Any other image gets the bound as its long edge, on the side
  that was the long one, and as its short edge the whole number nearest
  to `short * bound / long`: a half is rounded up, and the edge is never
  less than 1. So a wide image stays wide and a tall one tall, a square
  stays square, and an image turned a quarter turn gets the answer
  turned.
- AT-22. The format. `image_encoding` answers PNG exactly when the image
  has an alpha channel and JPEG exactly when it has none. `encoded_as`
  gives what the output is sent as: an image of its format's own type,
  `image/png` or `image/jpeg`, so that its neutral name (AT-1) is
  `image.png` or `image.jpg`, whatever type the input was sniffed as.
  *Superseded on 2026-12-13 by AT-32*
  ([D85](architecture.md#decision-records), the owner's answer to Q260):
  the format is decided from the pixels, and PNG is not written.
- AT-23. Refusals, their order, totality. `scaled_size` refuses an image
  without pixels with `Empty`, whatever else is given. For any other
  image, without original quality, it refuses with `Unread` when the
  bound could not be read and with `Zero` when the bound is 0. Each
  refusal is given exactly when it applies, and nothing else is refused.
  The three functions have no precondition, never panic and depend only
  on their arguments.
- AT-32. The format, from the pixels (2026-12-13, D85; supersedes
  AT-22). `image_encoding` answers lossless WebP exactly when a pixel of
  the image is transparent and JPEG exactly when none is. A pixel is
  transparent when its alpha sample, in the eight bits it is written
  with, is below 255, so a partly transparent pixel counts. The core is
  given that as one boolean, which the shell computes from the pixels it
  is about to write ("When the shell asks, since 2026-12-13"). An image
  without an alpha channel has no transparent pixel and passes `false`,
  and so does an image whose alpha channel holds 255 throughout.
  `encoded_as` gives what the output is sent as: an image of its
  format's own type, `image/webp` or `image/jpeg`, so that its neutral
  name (AT-1) is `image.webp` or `image.jpg`, whatever type the input
  was sniffed as, and never `image/png`. So a re-encoded image is sent
  as a JPEG exactly when none of its pixels is transparent. AT-23's last
  sentence holds of the two changed functions as it did: no
  precondition, no panic, nothing but the arguments.

Each rule is stated a second time, apart from the specification function
its contract names (D77). AT-20: the clause of `scaled_size`'s `ensures`
that neither side is above the bound;
`lemma_at20_never_larger_never_above_the_bound`; and
`lemma_at20_a_greater_bound_gives_no_less`, which is relational. AT-21:
the clause that says when the size is kept, as `<==>`; the clauses for a
scaled image, which give the long edge as the bound and the short edge
through `nearest_short`, a statement of "nearest, a half up, at least 1"
as two inequalities without a division; `lemma_at21_the_rounding`, that
the number the rule computes meets that statement and is the only one
that does; `lemma_at21_turned`, relational; and `lemma_at21_cases`,
seventeen answers in values. AT-22: the two `<==>` clauses of
`image_encoding`, the clauses of `encoded_as`, and `lemma_at22_formats`,
with the two neutral names as text (until 2026-12-13; the lemma went
with AT-22). AT-23: the three `<==>` clauses of `scaled_size`, one for
each refusal, and the last four cases of `lemma_at21_cases`. AT-32: the
two `<==>` clauses of `image_encoding` over `transparent`; the two
`<==>` clauses of `encoded_as`, one for each type; `lemma_at32_formats`,
the answers in values with the two neutral names as text; and
`lemma_at32_jpeg_only_without_a_transparent_pixel`, which reads the rule
back from the type sent to the pixels, says that `image/png` is never
sent, and that two images get one format exactly when they agree on
whether a pixel is transparent.

The cases: 4000 by 3000 under 2048 becomes 2048 by 1536, and turned,
1536 by 2048; 1920 by 1080 and 2048 by 2048 keep their size; 6000 by
4000 gives 1365.33 and so 2048 by 1365; 4096 by 2731 gives 1365.5 and so
2048 by 1366; 5 by 3 under a bound of 2 gives 1.2 and so 2 by 1, and 4
by 3 gives 1.5 and so 2 by 2; 8 by 4 under a bound of 5 gives 2.5 and so
5 by 3, which a rounding of the half to the even number would make 5 by
2; a strip of 16384 by 1 becomes 2048 by 1; 5000 by 4999 becomes 2048 by
2048.

**When the shell asks** (AT-20 to AT-23). `kyubi-media` asks
`scaled_size` once for an image `attachment_action` said to re-encode,
after the image is decoded and its orientation applied, so that width
and height are those of the upright image. The bound is read then, and
`original_quality` is the value the action was asked with. It resizes
with a call that takes a width and a height and produces exactly those
(`DynamicImage::resize_exact`, which its `encode` uses today), never
with `DynamicImage::resize` or `thumbnail`, which compute a size of
their own (`image` 0.25.10, `images/dynimage.rs` and `math/utils.rs`,
read 2026-12-12 in the cargo registry). It asks `image_encoding` with
`DynamicImage::color().has_alpha()` of the image it is about to write,
after the conversion to sRGB, writes the image in the format answered,
and names and sends the output as `encoded_as` says. Walked through with
a read that fails: the setting cannot be read, `scaled_size` answers
`Unread`, nothing is encoded and the item is not sent; with original
quality asked for, the same image is encoded at its own size, since
nothing needs the bound. Walked through with a setting that changes
between two items of one send: each item is scaled under the bound read
for it.

**When the shell asks, since 2026-12-13** (AT-32, D85). This supersedes
the sentence above on `has_alpha`; what is said of `scaled_size` stands.
`kyubi-media` asks `image_encoding` once for an image, after
`scaled_size` answered a size and the image was resized to it, with
whether a pixel is transparent. It computes that from the image it is
about to write and from nothing earlier:

- where `DynamicImage::color().has_alpha()` is false it passes `false`
  without looking;
- otherwise it takes the image's eight-bit RGBA samples
  (`DynamicImage::to_rgba8`, the buffer it hands the WebP encoder) and
  passes whether any alpha sample is below 255.

The orientation, the conversion to sRGB and the resize come before that
look, and nothing changes a sample between the look and the write. For
JPEG it writes the image's `to_rgb8` at the quality
`privacy.attachments.jpeg_quality` was read as; that drops an alpha
channel which holds 255 throughout, and so loses nothing. For WebP it
writes the RGBA samples it looked at with `WebPEncoder::new_lossless`.
It names and sends the output as `encoded_as` says.

What the libraries do, read on 2026-12-13 in the cargo registry at the
locked versions:

- The encoder (`image` 0.25.10, `codecs/webp/encoder.rs`) writes VP8L
  only and takes `Rgb8` or `Rgba8` among its colour types. With no ICC
  profile, EXIF or XMP set, `image-webp` 0.2.4 (`encoder.rs`) writes the
  simple container: `RIFF`, `WEBP` and one `VP8L` chunk. `VP8L` is a
  chunk AT-13 keeps, so such a file holds nothing `webp_verdict` drops.
  It refuses a side above 16,384, which is `kyubi-media`'s own limit on
  a decoded side, so every image decoded can be written.
- The decoders (`image` 0.25.10, `codecs/`): the PNG decoder sets
  `Transformations::EXPAND`, which by the `png` crate's documentation
  turns a `tRNS` chunk into an alpha channel (inferred from that
  documentation, not run); the GIF decoder's colour type is `Rgba8`
  always; the WebP decoder's is `Rgba8` when the file says it has alpha
  and `Rgb8` otherwise. So a still GIF, and a PNG or WebP stored with an
  alpha channel, is written as JPEG when none of its pixels is
  transparent. The look does not rest on any of this: it reads the
  samples, whatever decoder gave them.

Walked through. An opaque PNG stored as RGBA: every alpha sample is 255,
the answer is JPEG and it is sent as `image.jpg`. The same with one
pixel of alpha 254: lossless WebP, sent as `image.webp`. An image whose
only transparent pixel the resize averages to 255: the look comes after
the resize and finds none, so it is a JPEG, and nothing that is written
was transparent; a look before the resize would have answered for pixels
that are not written. A 16-bit image whose alpha the conversion to eight
bits makes 255 everywhere: a JPEG, for the same reason. An image for
which `scaled_size` refused: `image_encoding` is not asked.

Where the design did not speak, these readings were made on 2026-12-12
for AT-20 to AT-23, for the owner to confirm
([Q260](open-questions.md#for-the-user)). The owner answered on
2026-12-13 ([D85](architecture.md#decision-records)): the rounding and
the two refusals are as wanted, and the two readings on the format,
marked below, changed:

- The rounding is to the nearest whole pixel, a half upwards, and never
  to nothing. It is the rule `image`'s own `resize` applies in floating
  point (`resize_dimensions`, `math/utils.rs`), written in whole
  numbers, so the two can differ where the quotient is within a rounding
  error of a half. A strip of 16384 by 1 keeps one row, and its aspect
  ratio is then not kept.
- The long edge of a scaled image is the bound exactly, never a pixel
  less.
- "Downscale": an image within the bound is never enlarged.
- With original quality the bound is not read. The design's sentence
  says "unless the user picks original quality" of the downscale as a
  whole.
- A bound that could not be read refuses the image, and so does a bound
  of 0. Neither is read as "no limit": an image sent at its full size
  shows the sensor's pixel dimensions, which the design lists among the
  things an image carries. A bound that could not be read is not
  replaced by the default of 2048 either.
- The core takes every bound from 1 upwards. configuration.md calls the
  setting "bounded" and gives no bounds, and the setting is not
  registered yet.
- An image without pixels is refused. No decoder kyubi uses gives one;
  the refusal keeps the function total.
- "Has alpha" is whether the decoded image has an alpha channel, not
  whether any of its pixels is transparent: an opaque image stored with
  an alpha channel becomes PNG.
  *Superseded on 2026-12-13 by the owner's answer to Q260 (3):* AT-32
  looks at the pixels, and such an image becomes JPEG.
- The design's step 6 ends "Lossy WebP input becomes JPEG, because
  `image`'s WebP encoder is lossless only". The rule here looks at the
  alpha channel alone, so a lossy WebP image with one becomes PNG, and
  one without becomes JPEG as the sentence says. The input's type is not
  an input.
  *Superseded in part on 2026-12-13 by the owner's answer to Q260 (4):*
  a WebP image with a transparent pixel becomes lossless WebP, lossy
  before or not, and one without becomes JPEG; step 6 was rewritten for
  D85. The input's type is still not an input.
- An animated image is not asked about: AT-9 strips it and does not
  re-encode it.
- `attachment_action` takes `original_quality` as a plain value (AT-9).
  What `kyubi-media` passes for a `privacy.attachments.original_quality`
  that could not be read is not decided by either function; passing
  `false` is the side that scales.

D85 says "when no pixel is transparent" and no more. These readings were
made on 2026-12-13 for AT-32, for the owner to confirm
([Q305, Q306](open-questions.md#for-the-user)):

- A partly transparent pixel is transparent: any alpha sample below the
  greatest counts, not only 0. A JPEG of such a pixel would lose what
  shows through it.
- The pixels judged are the ones written: eight bits a sample, after the
  resize. A decoded image of 16 bits a sample whose alpha the conversion
  rounds to 255, and an image whose transparency the resize averages
  away, are JPEGs. Judged on the decoded image instead, they would be
  WebP files without a transparent pixel in them.
- An image without an alpha channel is never transparent, and the shell
  does not look at its pixels. The core does not take the channel as a
  second argument: with one boolean there is no pair of facts that
  contradict each other.
- The input's type is not an input, as before. A PNG, a still GIF or a
  lossless WebP without a transparent pixel becomes a JPEG, which is
  lossy; D85's reason names that case ("an opaque image stored with an
  alpha channel is sent as the smaller JPEG").
- A lossless WebP is written with the colours its transparent pixels
  hold, also where the alpha is 0 and nothing of them shows. What an
  editor left under an erased area is then sent. PNG under AT-22 did the
  same. Whether kyubi should clear the colour of a pixel of alpha 0
  before it writes is Q305; no function here decides it, and the shell
  does not clear anything until it is answered.
- The JPEG quality is not specified in the core. This section keeps the
  encoder's parameters out of it: "Not proved" listed the resampling
  filter and the quality as what "no function decides", and D85 makes
  the quality a setting whose typed read bounds it from 1 to 100
  (`JpegQuality` in `kyubi-settings`), which the shell passes to the
  encoder as it is. No rule over it is left for a function to decide,
  but one case is: what is passed when the setting could not be read.
  `scaled_size` refuses on an unread bound; whether an unread quality
  refuses the image too, or the default of 85 stands in, is Q306. Until
  it is answered the shell encodes no JPEG without a quality that was
  read, and puts no number of its own in its place.

**Which parts are findings (added 2026-12-12).** The owner's answer to
[Q187](open-questions.md#for-the-user)
([D80](architecture.md#decision-records)) keeps the allow-list reading
of "what was found": `kyubi-media` lists as a finding every part of a
JPEG, PNG, WebP or GIF image that a strip would leave out. It changes
two things. The re-encode runs the JPEG keep list over what the encoder
wrote, so kyubi's own output carries no dropped part. And a benign
header is not a finding, so with stripping off a JPEG is not asked about
for its JFIF segment alone. The list of benign parts, each with its
reason, is the core's: the new submodule `attachment::found`, specified
and frozen by the verus-specifier (ledger entry "Attachment decisions
(which parts are findings)"). Its two functions were proved on
2026-12-13 against that spec, and nothing calls them yet.

*Sketch (as specified):*

```rust
pub fn jpeg_benign(marker: u8, data: &[u8]) -> (benign: bool)
    ensures benign == spec_jpeg_benign(marker, data@),
            benign <==> marker == 0xe0 && data@.len() == 14
                && data@[0] == 0x4a && data@[1] == 0x46 && data@[2] == 0x49
                && data@[3] == 0x46 && data@[4] == 0x00
                && data@[12] == 0x00 && data@[13] == 0x00,
            benign ==> spec_jpeg_verdict(marker, data@) is Drop;

pub fn found_places(verdicts: &[Verdict], benign: &[bool]) -> (found: Vec<usize>)
    ensures found@.map_values(|i: usize| i as int)
                == spec_found_places(verdicts@, benign@, verdicts@.len()),
            forall|i: int| 0 <= i < verdicts@.len() ==>
                ((exists|k: int| 0 <= k < found@.len() && found@[k] as int == i) <==> {
                    ||| exists|j: int| 0 <= j < i && verdicts@[j] is End
                    ||| (verdicts@[i] is Drop && !(i < benign@.len() && benign@[i]
                        && forall|j: int| 0 <= j < i && j < benign@.len() ==> !benign@[j]))
                }),
            forall|k: int| 0 <= k < found@.len() ==> found@[k] < verdicts@.len(),
            forall|a: int, b: int| 0 <= a < b < found@.len() ==> found@[a] < found@[b];
```

`marker` and `data` are a JPEG segment's marker code and its data
without the two length bytes, as `jpeg_verdict` takes them (AT-11).
`verdicts` are the verdicts on a file's parts in the file's order, as
`kept_places` takes them (AT-15), and `benign` says of each part whether
it is benign.

- AT-24. The benign parts. One part is benign: a JPEG's JFIF header that
  holds no thumbnail. `jpeg_benign` answers `true` exactly for an APP0
  segment (`0xE0`) whose data is 14 bytes, begins with `JFIF` and a zero
  byte, and ends in two zero bytes, the width and the height of the
  thumbnail it does not hold. The reason: almost every JPEG carries it,
  `image`'s encoder writes it first, and its seven other bytes are the
  JFIF version, the unit of the pixel density and the two densities, and
  nothing else. A JFIF header that holds a thumbnail, a JFXX extension,
  the same bytes under another marker, a header cut short and every
  other segment are not benign. No part of a PNG, a WebP or a GIF file
  is benign, so there is no such function for them. Benign is not kept:
  every benign segment is one AT-11 drops, and a strip leaves it out as
  before.
- AT-25. Which parts are findings. `found_places` names, by their places
  and in the file's order, each once: the parts that stand after a part
  that ends the file; and the parts the keep list drops, but for the
  first part flagged benign. So at most one part of a file passes as
  benign, a second JFIF header is a finding, and a benign part after the
  end is one. A part a strip writes (AT-15) is never a finding. With
  nothing flagged the findings are exactly the parts a strip leaves out,
  which is the rule as it was. And the keep list over its own output
  finds nothing: the parts `kept_places` names, taken as a file in their
  order, hold no finding whatever is flagged. That is why kyubi's
  re-encoded output passes the permit once `kyubi-media` runs the keep
  list over what the encoder wrote. A list of flags shorter than the
  list of verdicts flags none of the parts it does not reach, and flags
  beyond the verdicts are not read. No precondition, no panic (AT-8).

Each is stated twice ([D77](architecture.md#decision-records)). AT-24:
`spec_jpeg_benign`, and beside it in `jpeg_benign`'s `ensures` the bytes
written out one by one and that a benign segment is dropped;
`lemma_at24_the_benign_header_in_values`, eight segments, among them the
header `image` writes (version 1.2, 300 dots an inch), one of version
1.1 with an aspect ratio, the header with a one-pixel thumbnail, a JFXX
extension, the header's bytes under the EXIF marker and `Adobe`; and
`lemma_at24_a_benign_segment_is_dropped`. AT-25: `spec_found_places`,
and beside it in `found_places`'s `ensures` the rule part by part
without the specification functions, the bound and the order;
`lemma_at25_which_parts_are_findings` (the same over the spec function);
`lemma_at25_findings_and_what_a_strip_writes` (never both written and a
finding; with no flag, exactly what a strip leaves out; at most one part
passed); `lemma_at25_the_keep_list_over_its_own_output_finds_nothing`;
and `lemma_at25_findings_in_values`, a JPEG of six parts under four
lists of flags and two shorter files.

The header's layout was read on 2026-12-12 in the registry, in `image`
0.25.10's `codecs/jpeg/encoder.rs`: `build_jfif_header` writes `JFIF`
and a zero byte, the version `01 02`, the density unit, two 16-bit
densities and two zero bytes, 14 bytes, as the first segment after the
start of image; an APP1 or APP2 segment follows only when the caller set
EXIF or an ICC profile. `png` 0.18.1's encoder writes `pHYs`, `eXIf` and
`iCCP` only when the caller set them.

**When the shell asks** (AT-24, AT-25). `kyubi-media` asks when it
builds the inventory of a JPEG, PNG, WebP or GIF image, of the item as
the user gave it and again of what the step produced: it lists the
file's parts in order, asks the format's verdict for each, asks
`jpeg_benign` for each segment of a JPEG and passes no flag for another
format, and reports a finding for each place `found_places` answers,
beside the kinds of the EXIF fields it reads. After a re-encode it
writes the parts `kept_places` names of the encoder's output, and
re-parses that. Both are functions of one parse, so no answer is stale;
a parse that failed has no parts and is not asked about. Walked by hand:
a JPEG with stripping off whose only dropped part is its JFIF header has
no finding and is sent as it is (AT-9, AT-10); the same file with a
comment is asked about for the comment alone; `image`'s output is the
start of image, a JFIF header and coding segments, of which the keep
list drops the header, so what is uploaded holds none. What the shell
reports for a place (the finding's kind and ID, and whether each part or
each kind is listed once) stays the shell's, and is the part of Q187
that is still open.

Readings made on 2026-12-12 for AT-24 and AT-25 where the answer was
silent, for the owner to confirm
([Q297](open-questions.md#for-the-user)):

- **One part is benign.** The answer says "a benign header, such as the
  JFIF `APP0` segment". No second part was found that almost every file
  of its format carries and that tells nothing of the person, the place
  or the device. A PNG's `pHYs` holds the same density, and the design
  names it among what is dropped; it stays a finding, like `tIME`,
  `iCCP` and a JPEG's comment and ICC profile.
- **The header's seven other bytes are not read.** Any version, unit and
  density pass. A density tells which program wrote the file (72, 96 or
  300 dots an inch), which the encoder's tables tell too.
- **A thumbnail is never benign**, also one of a single pixel, and
  neither is a header that names a thumbnail's size and holds no bytes
  for it.
- **Only the first flagged part passes.** A file with two JFIF headers
  is asked about for the second, so repeated headers cannot carry bytes
  past the review.
- **After the end nothing is benign.**
- **Benign is "not a finding", not "kept".** AT-11 is as it was: a strip
  and a re-encode still leave the header out.
- **The flags are an argument.** `found_places` does not read the
  segments, so that one function serves the four formats. That the flags
  are `jpeg_benign`'s answers is the shell's.
- **Which outputs the keep list is run over.** The answer names the JPEG
  the re-encoder writes. The core's `kept_places` serves all four
  formats; whether `kyubi-media` also runs a list over the re-encoder's
  other output (PNG as AT-22 stands, lossless WebP since D85) is not
  decided here.

**Not proved.** That the sniffed type is right; that the independent
parser finds everything the file holds (the reason it is independent of
the writer); that the bytes `kyubi-media` uploads are the bytes it
inventoried under that item; that `kyubi-matrix` builds only
`AttachmentSource::Data`, never a path-based source (a wrapper API and
review,
[What the SDK does not do](privacy-and-security.md#what-the-sdk-does-not-do));
the image pipeline, decoders and encoders (EX-3); that the English
constants say what they should; that the allow-list's extensions are the
right ones for their types; that the user understood what they
confirmed; that a kept original name is one the user wants to publish.
For AT-9 to AT-17, none of which has a caller yet: that `kyubi-media`
asks `attachment_action` and does what it answers, re-encoding and
stripping only then; that for an item left as it is the inventory it
hands `attachment_permit` is the one it handed `attachment_action`
(AT-10 holds of one inventory, and AT-6 names an independent re-parse;
where the two differ the permit decides, which fails closed); that the
inventory it passes is the parse of the item as the user gave it, and
that a type it has no parser for is reported as one it could not parse
or with a finding ([Q141](open-questions.md#for-the-user)); that
`animated` and `ffmpeg` are true facts, and that the ffmpeg kyubi runs
is the one the user configured or approved, under the flags
[privacy-and-security.md](privacy-and-security.md#video-audio-documents-and-archives)
lists; that it lists every part of a file in the file's order, with the
marker, type or block facts the file holds, asks the verdict for each
and for the chunks inside a WebP animation frame, and writes exactly the
parts `kept_places` names; that the bytes of a kept part hold what its
name says (a kept APP14 segment's data after `Adobe`, an image block's
data); that it writes the flags `webp_flags` gives; that it reads the
orientation value from the item's EXIF, applies the transform named to
the pixels with the `image` crate (EX-3), and inserts the block where
the format's reader will find it; that the re-parse leaves out of the
inventory only a block `orientation_of_block` recognises. For AT-18 and
AT-19: that a "Save as" exists and pre-fills what `saved_name` answers;
that the type passed was sniffed from the file's own bytes; what the
user then types over the name; that the operating system reads a name's
extension as the rule does (the trimming of dots and spaces is
Windows's, inferred and not tested); and every other way a name can
mislead. For AT-26 to AT-29, which are proved: that each of the seven
further extensions is one the shell interprets, and that thirteen are
all of them; that the characters replaced and removed are all that can
mislead or misplace a name (the six characters Windows refuses besides
stay, and so do look-alike letters and the three directional marks);
that Windows reads device names as Microsoft's page says; that 255 bytes
is the bound of the file system saved to; and what the save dialog and
the user then make of the name. For AT-24 and AT-25, which are proved:
that `kyubi-media` asks them, which it does not yet; that the flags it
passes are `jpeg_benign`'s answers for the same segments in the same
order, and that it passes none for another format; that it reports a
finding for every place answered; that it runs the keep list over what
the re-encoder wrote; that the seven bytes of a JFIF header a file is
not asked about tell nothing that matters; and that no other part should
have been benign. For AT-20, AT-21, AT-23 and AT-32, which are proved:
that `kyubi-media` asks them, which it does not yet; that the width and
the height it passes are the decoded image's after its orientation was
applied; that the bound is the setting as it was read, and that a failed
read is passed as one; that `original_quality` is the value
`attachment_action` was asked with, and what is passed when that setting
cannot be read; that the image is resized to exactly the size answered,
written in the format answered and sent as `encoded_as` says; that
`transparent` is what "When the shell asks, since 2026-12-13" says,
taken from the samples that are written and after the resize (until
2026-12-13: that `has_alpha` is the colour type's of the image it
writes); that an image stored with an alpha channel and without a
transparent pixel comes out a JPEG and one with a transparent pixel a
WebP, which only a test through the real decoders and encoders shows;
that the WebP written holds one `VP8L` chunk and nothing else, which the
re-parse of step 7 checks and no proof does; what a lossless WebP holds
under its transparent pixels ([Q305](open-questions.md#for-the-user));
the resampling filter, which no function decides; the JPEG quality,
which is the setting's since D85 and which no function decides, and what
is passed when it could not be read
([Q306](open-questions.md#for-the-user)); what the encoder's tables and
the output's size in bytes tell of kyubi; the ffmpeg routes for HEIC and
AVIF images, which the account actor does not run yet; and that the
bound is one the user wants.

**Effort.** 150 to 300 exec lines; 450 to 1,000 proof lines; 1 to 2
weeks.

### 18. Account state

**Purpose.** Each account's actor publishes one state
([States](accounts-and-crypto.md#states)), and which state follows an
event is a `kyubi-core` decision (D15). The actor's part is a sans-IO
step ([Sans-IO shells](#sans-io-shells)): it converts what the SDK hands
it into plain data, asks the core with its current state, and publishes
the answer. Three events move the state today:

- the sync service reports its state (`after_sync`);
- the homeserver stops accepting the access token, which matrix-sdk
  reports as `SessionChange::UnknownToken` with a `soft_logout` flag,
  and the account moves to `SoftLoggedOut` or `SignedOut`
  ([Token refresh and server-side sign-out](accounts-and-crypto.md#token-refresh-and-server-side-sign-out);
  `after_unknown_token`);
- the actor is shut down (`after_stop`).

The module is `kyubi-core::account_state`. `after_unknown_token` and its
property are accounts-and-crypto.md's (proposed there). The states are
its [States](accounts-and-crypto.md#states) diagram with `Error` and
`Stopped`, which the actor had of its own until 2026-12-05.

**Status (2026-12-05).** Written and verified: AS-1 to AS-3 on
2026-12-04 (ledger entry "Account state"), and AS-4 to AS-8 on
2026-12-05 (ledger entry "Account state (the actor's steps)"). The
account actor calls all of it since 2026-12-05. Its state is the core's
`AccountState`, kept in one cell
(`kyubi_matrix::account::actor::StateCell`) that the sync task, the
session task and the shutdown step through the core's functions, each
step under one lock. The state the automation protocol named
`token_rejected` is `soft_logged_out` or `signed_out` now.

**The other edges (specified 2026-12-07).** The States diagram's edges
that no actor takes yet are the submodule `account_state::edges`, AS-9
to AS-15 below, specified by the verus-specifier and frozen (ledger
entry "Account state (the user's and the actor's own edges)"): where a
restored account starts, unlocking, the Tor bridge, pausing and
resuming, a server kyubi does not support, and signing in again. Every
function and every lemma about one edge verified as committed, and the
verus-prover proved the two lemmas over runs the same day, so AS-9 to
AS-15 are verified. Since 2026-12-07 (M6 R7-A) the restore at
application start calls `at_restore`, `after_bridge` and
`after_server_check` (`StateCell::restored`, `bridge_reported`,
`server_checked`); nothing calls the others yet
([TODO.md](../TODO.md)).

*Sketch, as the code has it:*

```rust
pub enum AccountState { Locked, Starting, WaitingForTor, Syncing, Offline, Error, Paused,
                        Unsupported, SoftLoggedOut, SignedOut, Stopped }
pub enum SyncReport { Idle, Running, Offline, Error, Terminated }

pub fn at_start() -> (state: AccountState)
    ensures state == AccountState::Starting;
pub fn after_sync(current: AccountState, report: SyncReport) -> (next: AccountState)
    ensures next == spec_after_sync(current, report);
pub fn after_unknown_token(current: AccountState, soft_logout: bool) -> (r: AccountState)
    ensures r == (if soft_logout && current != AccountState::SignedOut { AccountState::SoftLoggedOut }
                  else { AccountState::SignedOut }),
            !spec_syncs_or_sends(r);
pub fn after_stop(current: AccountState) -> (next: AccountState)
    ensures next == spec_after_stop(current);
pub fn sync_phase(state: AccountState) -> (phase: SyncPhase)
    ensures phase == spec_sync_phase(state);

// account_state::edges (as specified, 2026-12-07)
pub enum BridgeReport { Down, Ready }
pub enum SignInAgain { Resumes, Replaces, Refused }

pub fn at_restore(enabled: bool, keys: bool) -> (state: AccountState);
pub fn after_unlock(current: AccountState) -> (next: AccountState);
pub fn after_bridge(current: AccountState, policy: NetworkPolicy, report: BridgeReport)
    -> (next: AccountState);
pub fn after_pause(current: AccountState) -> (next: AccountState);
pub fn after_resume(current: AccountState, keys: bool) -> (next: AccountState);
pub fn after_server_check(current: AccountState, supported: bool) -> (next: AccountState);
pub fn sign_in_again(current: AccountState, same_device: bool) -> (outcome: SignInAgain);
pub fn after_sign_in(current: AccountState, same_device: bool) -> (next: AccountState);
```

A `SyncReport` is matrix-sdk-ui's `sync_service::State` by the names of
its variants (0.20.0, `sync_service.rs`, read 2026-12-05): `Idle` before
the service starts and after its `stop()`, `Running`, `Offline` in the
service's offline mode, `Error` when one of its syncs ended on an error,
an unknown token included, and `Terminated` when its syncs ended by
themselves without one.

**Properties to prove** (proposed).

- AS-1. The answer. The result is `SoftLoggedOut` exactly when
  `soft_logout` is true and `current` is not `SignedOut`, and
  `SignedOut` in every other case. So a hard sign-out is never turned
  back into a soft one.
- AS-2. Nothing more is sent. The result of a rejected token, and of a
  stop, is never a state that syncs or sends (`Starting`,
  `WaitingForTor`, `Syncing`, `Offline`, `Error`), whatever `current`
  is. `Error` joined the set on 2026-12-05: an account whose sync
  stopped on an error still holds a token the server accepts, and can
  send.
- AS-3. Totality. Every function is defined and never panics for every
  state, not only `Syncing`, because the error can arrive from any
  request that carried the token, including one in flight when the
  account went offline or was paused. The States diagram draws only the
  usual edges.
- AS-4. Signed out stays. None of the three steps leaves the signed-out
  states. A sync report and a stop leave `SoftLoggedOut` and `SignedOut`
  exactly as they are, and another rejected token keeps the account
  signed out, where it can only turn a soft sign-out into a hard one
  (AS-1). So the sync service's `Error`, which follows a rejected token,
  does not hide the sign-out. (Until 2026-12-07 this read "no step"; the
  three steps were then all there was. A login is the one edge that
  leaves these states, AS-14 and AS-15.)
- AS-5. Sync reports. A report moves only an account that syncs or sends
  (the states of AS-2): `Running` to `Syncing`, `Offline` to `Offline`,
  `Error` to `Error` and `Terminated` to `Stopped`, and `Idle` changes
  nothing. An account that is locked, paused, unsupported, signed out or
  stopped stays as it is under every report, so a report never starts an
  account again.
- AS-6. Stop. After the actor's shutdown the state is `Stopped`, except
  that a signed-out account stays signed out. None of the three steps
  leaves `Stopped` but a rejected token, which signs the account out.
  (Of the other edges, a pause does: AS-12.)
- AS-7. The phase. `sync_phase` gives the `SyncPhase` that
  `gate::refresh_due` takes (GT-13): `Syncing`, `Offline` and `Error`
  are the phases of the same name, and no other state is one of the
  three. So the server facts are read again exactly when a step leads to
  `Syncing` from `Offline` or `Error`.
- AS-8. The machine. The actor starts in `Starting` (`at_start`). Over
  every run of the three steps, an account that does not sync or send
  never does again, and a signed-out account stays signed out. The
  states entered from `Starting` are `Starting`, `Syncing`, `Offline`,
  `Error`, `SoftLoggedOut`, `SignedOut` and `Stopped`, and never
  `Locked`, `WaitingForTor`, `Paused` or `Unsupported`, whose edges are
  not built. "The three steps" are a sync report, a rejected token and a
  stop: what the SDK and the actor's shutdown drive. AS-9 to AS-15 add
  the edges the user and the actor's own events take, as a second, wider
  machine that holds the three steps unchanged.
- AS-9. Where an account starts (added 2026-12-07, as are AS-10 to
  AS-15). `at_restore` takes the registry entry's `enabled` field and
  whether the account's store key and session were read (false when
  either is missing or the keyring is locked). The answer is `Paused`
  exactly when the entry is not enabled, `Locked` exactly when it is
  enabled and the keys were not read, and `Starting` otherwise. So an
  account syncs or sends from its start only when it is enabled and its
  keys were read. `at_start` stays for an account that was just added.
- AS-10. Unlock. `after_unlock` makes a locked account `Starting` and
  leaves every other state as it was.
- AS-11. The Tor bridge. `after_bridge` takes the account's network
  policy and what its connect gate reported
  ([Restart](privacy-and-security.md#restart)): `Down` (the helper has
  not reported `ready`, or it exited) or `Ready` (the gate opened, after
  the account's own delay, TM-10). Only an account under the `tor`
  policy is moved. On `Down` it is `WaitingForTor` if it synced or sent,
  and so is none of `Starting`, `Syncing`, `Offline` and `Error`; on
  `Ready` an account that waited is `Starting`. No report makes an
  account sync or send that did not, or the reverse. An account comes to
  wait for Tor only under `tor`, on `Down`.
- AS-12. Pause and resume. `after_pause` gives `Paused`, except that a
  signed-out account stays signed out, and never a state that syncs or
  sends: a paused account sends nothing at all. `after_resume` moves a
  paused account alone, to where an enabled entry starts (AS-9):
  `Starting` when its keys were read then, `Locked` when they were not.
- AS-13. An unsupported server. `after_server_check` takes whether the
  homeserver has what kyubi requires
  ([D13](architecture.md#decision-records)). A server that has it
  changes nothing. One that lacks it makes an account that syncs or
  sends `Unsupported` and leaves every other state as it was, so the
  answer is never a state that syncs or sends.
- AS-14. Signing in again. `sign_in_again` says what a login that
  succeeded does for the account, from its state and whether the server
  gave the device the account had. It `Resumes` the account, with its
  device and its store, exactly when the account was `SoftLoggedOut` and
  the device is the same. It `Replaces` the account's store exactly when
  the account was `SignedOut` or `Locked`. Every other case is
  `Refused`: an account that syncs or sends never signs in a second
  time. `after_sign_in` is `Starting` exactly when the login was not
  refused, and the state as it was otherwise.
- AS-15. The wider machine. Its edges are the three steps and the six
  above. An edge that leads from a state that does not sync or send to
  one that does is an unlock of a locked account, a resume of a paused
  one whose keys were read, or a login of an account that was signed out
  or locked, and it leads to `Starting`. So over every run that holds
  none of these three, an account that does not sync or send never does
  again: no sync report, rejected token, stop, bridge report, pause or
  server's answer starts an account. From a signed-out state every edge
  but a login leads to a signed-out state. From `Paused` only a resume,
  a rejected token and a stop lead elsewhere. Over a run whose bridge
  reports all name a policy other than `tor`, an account that did not
  wait for Tor never does. Every function is total (AS-3).

**When the actor steps** (AS-9 to AS-15; the module's documentation says
the same). Each function is asked once for each event, under the lock of
the one cell, in the order the actor learns of the events:
`after_unlock` once the keys were read after the user's unlock, and
never for an unlock that failed; `after_server_check` once the server
answered, and never for a check that failed on the network;
`after_sign_in` once a login succeeded. Whenever a step answers
`Starting`, the actor asks `after_bridge` next, with the gate's state at
that moment, before it builds or starts anything, and then `after_sync`
with its sync service's state as it is then, when it has one: the
service reports a state only when it changes, so a helper that came back
on its old port leaves a running service silent. Walked by hand, and in
`kyubi-matrix`'s `tests/account_edges.rs`: a `Ready` that is stale
because the gate closed again gives `Starting`, and the question that
follows gives `WaitingForTor` again; an unlock, a resume, a bridge
report and a server's answer that arrive after a sign-out or a stop
change nothing. One run is not closed by the rule: a `Running` report
the actor read before the gate closed and steps after it gives `Syncing`
(AS-5) until the service's next report. The connect gate and the route
(EG-1) stop the traffic, not this state.

Where the design did not speak, these readings were made on 2026-12-07
for AS-9 to AS-15, for the owner to confirm
([Q192](open-questions.md#for-the-user)):

- An entry that is not enabled starts `Paused` whatever its keys, so a
  paused account's keys are not read at startup.
- A resume reads the keys as a start does, and gives `Locked` without
  them. The diagram draws `Paused` to `Starting` alone.
- `Ready` leads to `Starting`, and a login after a soft sign-out to
  `Starting`, where the diagram draws both to `Syncing`. `Syncing` is
  then entered only by the sync service's `Running` report (AS-5), and a
  `tor` account that signed in again passes its bridge like any start.
- Only the `tor` policy waits for the bridge. A `tor-external` account
  goes through the user's own Tor, which kyubi does not supervise; when
  that endpoint is down its sync reports `Offline`.
- A sync report still moves an account that waits for Tor (AS-5 is
  unchanged), so `WaitingForTor` says that the bridge went down and the
  service has reported nothing since.
- A pause takes every state but the signed-out two, `Locked`,
  `Unsupported` and `Stopped` included, and a resume is then the one way
  back from `Stopped` and `Unsupported` within a run. The diagram draws
  the pause from `Syncing` alone and no edge out of `Unsupported`.
- A pause does not hide a sign-out, and at the next start the account is
  `Paused` (the registry does not hold the sign-out); resumed, its token
  is rejected again.
- The server's answer counts for every state that syncs or sends, not
  for `Starting` alone, and is forgotten by a paused, locked or stopped
  account, whose next start asks again.
- A hard sign-out and a locked account always replace the store, also
  when the server gave the old device ID again: the server holds no keys
  for that device any more.
- A soft sign-out answered with another device is refused, so nothing is
  deleted. The alternative is to replace the store, as after a hard
  sign-out; the device the login made is the shell's to sign out.
- `Unsupported`, `Paused` and `Stopped` refuse a login.

Readings fixed by proof (2026-12-05, ledger entry "Account state (the
actor's steps)"), each for the owner to confirm:

- `Error` and `Stopped` are states of the core's enum, and of the States
  diagram, which did not have them. `Error` counts as a state that syncs
  or sends.
- An `Idle` report changes nothing. The service is idle before it starts
  and after the actor stopped it, and the actor's own events say which.
  The actor used to read it as `Starting`.
- A `Terminated` report stops an account that syncs or sends, as the
  actor read it before. No sync report leaves `Stopped`: starting a
  stopped account again takes an event of the actor's own, and none
  exists yet.
- A stop keeps a signed-out account signed out. The actor used to
  publish `Stopped` in every case.
- A rejected token signs out an account in any state, `Stopped`
  included, as AS-1 already said of every state.

**Not proved.** That the actor steps its state for every report, every
`UnknownToken` and its shutdown, through the one cell and under its
lock; that it stops its sync and send paths when the answer is a
signed-out state, which it does not do yet: the SDK's requests fail on
the rejected token, and no send is refused by the state
([TODO.md](../TODO.md)); that the SDK reports the flag the server sent,
and the sync service's state as it is. For AS-9 to AS-15: that any actor
takes these edges, of which the restore at application start takes
`at_restore`, `after_bridge` (with `Down`, as no account holds a lease)
and `after_server_check` since 2026-12-07, and none takes the others
yet, and then that it asks in the order and at the moments the stepping
rule gives; that `enabled` is the registry's and `keys` says truthfully
whether both the store key and the session were read; that the policy
passed is the account's own for the whole run (a changed policy rebuilds
the client and its actor); that `same_device` compares the device the
login returned with the one the account's session held; that the shell
replaces the store exactly on `Replaces`, keeps it on `Resumes`, and
signs out the device of a refused login; that a paused account's actor
is stopped and its registry entry's `enabled` is written; and what the
gate's reports are worth (the helper supervisor's, RS-1 to RS-9).

**Effort.** Measured, not estimated: the ledger entries give it.

### 19. Data root and the automation gate

**Purpose.** Two decisions of D26 (accepted 2026-11-29): which
configuration, data and cache directories kyubi uses, and whether a
development build may start the automation endpoint
([testing-and-automation.md](testing-and-automation.md#gating-dev-builds-only)).
Both are functions over plain data, so they are core decisions under
D15. Added 2026-11-29 for M1; until then they were listed under
[Decisions without a section yet](#decisions-without-a-section-yet).

*Unchecked sketch:*

```rust
pub enum BuildKind { Development, Release }
pub enum RootSource { PlatformDefaults, Flag, Environment }
pub struct RootChoice { pub source: RootSource, pub portable_indicator: bool }
pub fn choose_root(build: BuildKind, flag: bool, env: bool) -> (r: RootChoice);
pub enum GateRefusal { ReleaseBuild, NoFlag, NoOverride, NoHarness, EmptyAllowlist, ForeignAccount }
pub fn automation_may_start(build: BuildKind, flag: bool, root: RootSource, harness: Option<&[String]>,
                            stored: &[String]) -> (r: Result<AutomationPermit, GateRefusal>);
```

`flag` and `env` say whether `--data-root` and `KYUBI_DATA_ROOT` were
given; the shell keeps the paths and joins the core's fixed subdirectory
names `config`, `data` and `cache` onto the chosen root. `harness` is
the harness file's homeserver allowlist when the root holds one, and
`stored` the homeservers of the accounts already stored in the root.
`AutomationPermit` is a capability token with a private field and no
`Clone`; the endpoint's start function takes it by value.

- DR-1. Flag first. With `flag`, the source is `Flag` in every build.
- DR-2. Environment only in development builds. Without `flag`, the
  source is `Environment` exactly when `env` holds and the build is
  `Development`; in a `Release` build `env` never changes the result.
- DR-3. Defaults. Otherwise the source is `PlatformDefaults`.
- DR-4. Indicator. `portable_indicator` holds exactly when the source is
  not `PlatformDefaults`, so every result that uses an override sets it.
- AG-1. Exactness. `automation_may_start` returns `Ok` exactly when the
  build is `Development`, `flag` (`--automation`) holds, `root` is not
  `PlatformDefaults`, `harness` is present, its allowlist is non-empty,
  and every entry of `stored` is in it.
- AG-2. Never beside real accounts. In particular `Ok` is never returned
  with an empty or absent allowlist, or with a stored homeserver outside
  it.
- AG-3. Reasons. On refusal the reason is the first failing condition in
  the order of `GateRefusal`'s variants.
- AG-4. Totality. None of the functions panics.

**The reveal decision** (added 2026-12-05, ledger entry "The reveal
permit and the idle settle rule"). Once the endpoint runs, every request
that would show something in clear asks the core again
([testing-and-automation.md](testing-and-automation.md#redaction-and-the-d16-review)):
"the reveal decision still checks it on every request, so a bug in the
gate does not by itself reveal anything". Until this date
`kyubi-automation` asked `automation_may_start` a second time and read
the answer as a flag, which was the predicate without a decision of its
own.

*Sketch (as verified):*

```rust
pub enum Reveal { SnapshotText, LogField, Pixels, OsTree }
pub struct RevealPermit { /* private */ }
impl RevealPermit { pub fn reveals(&self, what: Reveal) -> (r: bool); }
pub fn may_reveal(build: BuildKind, root: RootSource, harness: Option<&[String]>,
                  held: &[String], what: Reveal) -> (r: Result<RevealPermit, GateRefusal>);
```

`held` holds the homeservers of the accounts the session holds at the
moment of the request, and `root` and `harness` are what the start gate
was given. `what` names what the request would show: the text of a
snapshot or of the app's own accessibility dump (`--unredacted`), the
stored value of a named log field (`logs --show`), the window's pixels
(`screenshot`), or the operating system's accessibility tree (the `a11y`
subcommands that read it). `RevealPermit` is a capability token with
private fields and no `Clone`. The endpoint's converters take it, and
each asks `reveals` of the permit it is handed.

- AG-5. A fixture session. `may_reveal` returns `Ok` exactly when the
  build is `Development`, `root` is not `PlatformDefaults`, `harness` is
  present, its allowlist is non-empty, and every entry of `held` is in
  it. That is the start gate of AG-1 with its flag given, asked of the
  accounts held now, so a session whose accounts let the endpoint start
  may be shown in clear.
- AG-6. Never beside real accounts. Nothing is shown in clear in a
  release build, on the platform's own directories, without an
  allowlist, with an empty one, or once the session holds an account
  whose homeserver is outside it. What the session held when the
  endpoint started plays no part.
- AG-7. Reasons. On refusal the reason is the first failing condition in
  the order of `GateRefusal`'s variants, and never `NoFlag`.
- AG-8. One permit, one thing. A permit records what was asked, and
  `reveals(what)` holds for that alone, so a permit for a snapshot's
  text shows no pixels. The conditions are the same whatever is asked.

**Not proved.** That the shell passes the flags, the environment and the
harness file's contents truthfully, reads `KYUBI_DATA_ROOT` only in
development builds, and draws the indicator; the platform defaults from
`directories`; that the endpoint's start function is the only way to
start it (a shell integration test). For the reveal decision: that
`kyubi-automation` passes the build kind (it passes `Development`, and
does not compile into any other build), the root's source and the
allowlist the gate was given, and the homeservers of every account the
session holds at that moment; that every path of the endpoint that shows
text, a log value or pixels in clear takes a permit and asks `reveals`
of it, which the crate's converters do by their signatures and a review
checks; and the operating system's accessibility tree, which `kyubi-ctl`
reads itself through xa11y in another process: a permit cannot cross the
socket, so the endpoint answers `kyubi-ctl`'s `Session` request with a
flag derived from a permit for `OsTree`, and `kyubi-ctl` refuses the
subcommands without it. Nothing in the app can keep another local
process from reading that tree.

**Effort.** Under 150 exec lines and 400 proof lines; a few days. The
reveal decision: measured, in its ledger entry.

### 20. Storage decisions

**Purpose.** The decisions behind kyubi's state at rest
([privacy-and-security.md](privacy-and-security.md#at-rest), D14, D32)
that the shell found while writing `kyubi-matrix`'s storage and
`kyubi-platform`: whether a directory's ACL is owner-only, which secret
store an installation uses, the next account label and order, what to do
with the state key, and where a session goes. Module
`kyubi-core::storage`; verified 2026-11-30 (ledger entry "Storage
decisions"). The Unix counterpart of the ACL check, whether a mode keeps
everyone but the owner out
([File permissions](privacy-and-security.md#file-permissions)), was
specified on 2026-12-07 by the verus-specifier as ST-11 and ST-12
(ledger entry "Storage decisions (the Unix mode)"), and proved by the
verus-prover the same day; nothing calls it yet
([TODO.md](../TODO.md)).

Removing an account
([accounts-and-crypto.md](accounts-and-crypto.md#removing-an-account))
was specified on 2026-12-07 by the verus-specifier as ST-13 to ST-17, in
the submodule `storage::removal` (ledger entry "Storage decisions
(removing an account)"): whether a removal begins, which step it takes
next, and what a failed step does to it. Everything but one lemma about
the order verified as committed, and the verus-prover proved that lemma
the same day, so ST-13 to ST-17 are verified. Since 2026-12-07 (M6 R6-A)
the shell removes accounts through them: the account manager in
`kyubi-matrix` holds the one `Removals`, `account::removal` has an
effect for each step that takes the ticket, and `kyubi-ui`'s account
manager starts the run ([TODO.md](../TODO.md), "Removing an account").

*Sketch of the mode check (as specified):*

```rust
pub struct ModeRefusals { pub group: bool, pub world: bool }
pub fn mode_refusals(mode: u32) -> (r: ModeRefusals)
    ensures r == spec_mode_refusals(mode),
            r.group <==> mode & 0o070 != 0, r.world <==> mode & 0o007 != 0;
pub fn mode_acceptable(mode: u32) -> (r: bool)
    ensures r == spec_mode_acceptable(mode), r <==> mode & 0o077 == 0;
```

*Sketch of the removal (as specified):*

```rust
pub enum RemovalKind { Remove, ForgetLocally }
pub enum RemovalStep { SignOut, ClosePanels, StopActor, DeleteSecrets, DeleteData,
                       DeleteCache, DeleteSettings, DeleteEntry }
pub struct RemovalFacts { pub kind: RemovalKind, pub last_device: Option<bool>,
                          pub recovery_set_up: Option<bool>, pub key_loss_confirmed: bool,
                          pub keep_settings: bool }
pub enum RemovalRefusal { Busy, KeyLossUnconfirmed }
pub struct RemovalTicket { /* private */ }      // acct(), step()
pub enum RemovalNext { Do(RemovalTicket), Finished, Failed(RemovalStep), NotRunning }
pub struct Removals { /* private */ }
impl Removals {
    pub fn idle() -> (r: Removals);
    pub fn running(&self) -> (r: Option<AcctId>);
    pub fn begin(&mut self, acct: AcctId, facts: RemovalFacts)
        -> (r: Result<RemovalTicket, RemovalRefusal>);
    pub fn done(&mut self, ticket: RemovalTicket, ok: bool) -> (r: RemovalNext);
}
```

The shell holds one `Removals` for the process. `begin` answers the
ticket of the first step, the shell carries that step out for the
ticket's account, and hands the ticket back to `done` with whether the
step succeeded; the answer is the next ticket or the end of the run.
`RemovalTicket` is a capability token with private fields and no
`Clone`: each of the shell's eight effect functions is to take it by
value or by reference and act on its account alone. `last_device` and
`recovery_set_up` are what `Recovery::is_last_device()` and the recovery
state gave, `None` when the read failed.

- ST-1. ACL acceptance. `acl_acceptable` returns true exactly when a
  DACL is present, it is protected, and every entry is an allow entry
  whose trustee is the current user, SYSTEM or Administrators.
- ST-2. ACL refusals. A missing DACL, an unprotected one, an entry that
  is not an allow entry and an entry for any other trustee each give
  false, wherever the entry stands; a present, protected DACL with no
  entry is acceptable.
- ST-3. The fixture store only under the harness. `choose_secret_store`
  returns `FixtureFile` exactly when the build is `Development`, the
  root is not `PlatformDefaults` and the root holds a harness file. A
  `Release` build never gets it.
- ST-4. The keyring, then the passphrase. Otherwise the store is
  `OsKeyring` exactly when the setting is `keyring` and a keyring store
  opens, and `Passphrase` in every other case; `keyring_unavailable` is
  set exactly when the store is `Passphrase` and the setting is
  `keyring`.
- ST-5. Never beside the OS keyring. Whenever the automation gate is
  open (AG-1), the store chosen for the same build, root and harness
  file is `FixtureFile`.
- ST-6. Account label. `next_account_label(used)` returns the least N ≥
  1 not in `used`, and 0 exactly when every number from 1 to `u32::MAX`
  is in it.
- ST-7. Account order. `next_order(orders)` returns `Some(0)` for an
  empty list, otherwise one more than the greatest entry, and `None`
  exactly when `u32::MAX` is among them.
- ST-8. State key. `state_key_action` returns `UseExisting` exactly when
  the key is present, `CreateFresh` exactly when neither key nor
  registry exists, and `SetAsideRegistry` exactly when the registry
  exists and the key does not, so a fresh key never silently drops an
  existing registry.
- ST-9. Session place. `session_place(too_large)` returns `SealedFile`
  exactly when the keyring refused the session as too large, and
  `Keyring` otherwise.
- ST-10. Determinism and totality. No function has a precondition or
  panics, and each answer depends only on its arguments.
- ST-11. Mode acceptance (added 2026-12-07). `mode_acceptable` takes a
  Unix mode as the operating system reports it and returns true exactly
  when none of the six permission bits of the file's group and of
  everyone else is set (`0o077`): the directory or file is neither
  group- nor world-accessible. So `0o700` and `0o600`, the modes kyubi
  creates its directories and files with, are acceptable, and `0o750`,
  `0o755`, `0o701` and every other mode that gives either class a
  permission are not. `mode_refusals` says why, for the message the
  startup check shows: `group` is set exactly when one of the group's
  three bits is (`0o070`), `world` exactly when one of everyone else's
  is (`0o007`), and a mode is acceptable exactly when neither is set.
- ST-12. Only six bits are read (added 2026-12-07). The answer for a
  mode is the answer for its six group and world permission bits alone.
  The owner's bits, the set-user-ID, set-group-ID and sticky bits and
  the bits that say what kind of file it is change nothing, so the shell
  passes `st_mode` as it read it, and two modes that agree on the six
  bits get the same answer.
- ST-13. One removal at a time, for one account (added 2026-12-07, as
  are ST-14 to ST-17). `Removals` holds at most one run. While one is in
  progress `begin` answers `Busy`, for the same account and for any
  other, and changes nothing. Every ticket of a run is for the run's
  account, and a ticket handed back for another account, or for another
  step than the run's current one, is answered `NotRunning` and changes
  nothing. So from a removal's beginning to its end no step is handed
  out for any other account: one action removes one account and is never
  fanned out ([D11](architecture.md#decision-records)).
- ST-14. The order. The steps of "Remove account" are `SignOut`,
  `ClosePanels`, `StopActor`, `DeleteSecrets`, `DeleteData`,
  `DeleteCache`, `DeleteSettings` and `DeleteEntry`, in that order;
  "Forget locally" takes the same without `SignOut`. Each is handed out
  once, and only after the one before it was reported done: a step that
  succeeded is followed by the next of the plan, and the last by
  `Finished`. So the device is signed out before anything is closed or
  deleted, nothing is deleted before the actor stopped, the secrets go
  before the stores they open, and the registry entry goes last.
- ST-15. A failed step ends the run. `done` with `ok` false answers
  `Failed` with the step, the run is over, and no further step is handed
  out. In particular a sign-out that failed deletes nothing, and the
  registry entry stays whenever an earlier step failed.
- ST-16. Keys are not lost unasked. With no run in progress, `begin`
  succeeds exactly when the removal is "Forget locally", or it was read
  that this is not the account's last device, or that recovery is set
  up, or the user confirmed the loss of keys; otherwise it answers
  `KeyLossUnconfirmed`. A read that failed counts as the worse case.
- ST-17. What is deleted. `DeleteSettings` is a step exactly when the
  user does not keep the settings; `SignOut` exactly for "Remove
  account"; every other step is in every plan, and no plan holds a step
  twice. `begin`, `done` and `running` have no precondition and never
  panic.

Where the design did not speak, these readings were made on 2026-12-07
for ST-11 and ST-12, for the owner to confirm:

- "Group- or world-accessible" is read as any permission bit of either
  class, write-only and search-only included.
- The owner's own bits are not judged. A directory its owner cannot
  search fails when kyubi opens it, which is no question of who else
  gets in.
- The predicate is the same for a directory and for a file. The design
  asks it of a store's directory; a file kyubi wrote with `0600` passes
  it too.
- Who owns the directory is not an input: the design calls the check "a
  `kyubi-core` predicate over the integer". Whether the check should
  also refuse a directory that another user owns is
  [Q159](open-questions.md#for-the-user).

**When the shell asks** (ST-13 to ST-17). `begin` is asked when the user
confirms the dialog, with `last_device` and `recovery_set_up` read then,
not when the dialog opened: if the account became its user's last device
meanwhile, the answer is `KeyLossUnconfirmed` and the dialog shows the
warning. `done` is asked once for each ticket, when its step returned.
Walked by hand, and in `kyubi-matrix`'s `tests/removal.rs`: a step that
fails ends the run with the registry entry in place, and since every
step can be carried out again the user runs the removal again, or
forgets the account locally when it was the sign-out that failed; a
ticket handed back late, after its run ended, is `NotRunning`. A process
that dies in the middle leaves an entry the next start reads as it finds
it: with its secrets gone the account is `Locked` (AS-9) and can only be
forgotten or signed in to again, and before that it starts and, after a
sign-out, has its token rejected. Neither reads as "a removal was under
way"
([Q193](open-questions.md#for-the-user)).

Where the design did not speak, these readings were made on 2026-12-07
for ST-13 to ST-17, for the owner to confirm (Q193):

- The secrets are the first thing deleted. The design's step 5 names the
  stores, the cache and the keyring entries together, in that sequence
  of words. Deleted first, the store key and the session leave nothing
  that can run or be read if a later step fails or the process dies;
  deleted last, a "Forget locally" that died half-way would leave a
  valid session beside an empty store.
- The question about the settings is asked in the dialog, and its answer
  is an input of `begin`. The design lists it as step 6, between the
  deletions.
- The design's step 7, that the rows the account decrypted for others
  revert, is no step here: it is what the key pool's own rules do when
  the actor stops (component 3).
- "One account per action" is read as one run at a time. A second
  removal is refused while one runs, not queued, and the core puts no
  delay between two removals the user asks for one after the other.
- A failed step ends the run, and the core retries nothing. A failed
  deletion therefore leaves the registry entry, so that the account can
  still be found and removed.
- "Forget locally" is not held back by the key-loss check, which needs
  the server. The design gives it steps 3 to 8.
- "Sign out everywhere" is not specified: it ends the account's other
  sessions and then removes the account by this run.

**Not proved.** That the shell reads the ACL, the build, the root, the
harness file and the keyring's answer truthfully; that a registry
failing to open under a present key is reported (`Registry::load`); what
the shell does with `next_order`'s `None`. A development build with a
harness file but an empty allowlist keeps secrets in the fixture file
while NP-1 accepts real homeservers; ST-3 follows D26's conditions as
written (TODO.md). For ST-11 and ST-12: that the startup check exists
and asks, which no code does yet; that it reads the mode of the
directory itself and of each directory it means to check, and refuses to
open the store when the answer is no; that kyubi creates its directories
with `0700` and its files with `0600` whatever the umask; access the
mode bits do not show, such as the owner being another user (Q159) or a
parent directory that lets others replace this one. For ST-13 to ST-17:
that the shell holds one `Removals` for the process (the account
manager's, since 2026-12-07), carries out each step for the ticket's
account alone and nothing of an account without a ticket (a shell
integration test of each effect path), reports truthfully whether a step
succeeded, and hands every ticket back (a ticket that is dropped leaves
the run busy until the process ends); that every step can be carried out
again after a failure; what `DeleteSecrets` deletes under each secret
store (ST-3, ST-4); that `ClosePanels` runs `close_account` in every
window (LT-32) and `StopActor` tells the key pool; that the facts are
read when the user confirms; the modules' `on_removed` hooks; orphan
directories found at the next start; and the time between two removals
the user asks for, which is the user's.

**Proposed: an empty harness allowlist** (2026-12-13, for the owner to
read; nothing here is decided, specified or proved, and ST-3 stands as
written above; [Q311](open-questions.md#for-the-user)).

*The gap.* `choose_secret_store` reads whether the root holds a harness
file, not what the file lists. The shell's `read_harness`
(`crates/kyubi/src/main.rs`) answers a list for any `harness.json` with
a `homeservers` array, an empty one included, and one whose entries are
not text, which it drops. So a development build under a data-root
override whose harness file lists no homeserver gets the fixture store
(ST-3), and the shell passes NP-1 that empty list, under which NP-1
accepts every `https` homeserver and every `http` onion one. An account
on a real server can then be added, and its secrets, the store key among
them, are written to the fixture store, which is one file for each
secret holding the bytes it was given (`FileStore` in
`crates/kyubi-matrix/src/storage/secrets.rs`). The automation endpoint
and the reveal decision are not part of the gap: AG-1 and AG-5 already
refuse an empty allowlist. A release build is not either (ST-3).

*What D26 says.* The fixture store and the harness's `http` homeservers
"apply only in development builds, and only under an override that
carries a harness file". Those are conditions without which neither
applies; D26 does not say that a harness file is enough, and does not
speak of an empty list. Both rules below stay inside it.

*Rule A, the one the TODO item asks about: ST-3 also requires a
non-empty allowlist.* `FixtureFile` exactly when the build is
`Development`, the root is not `PlatformDefaults`, the root holds a
harness file and its allowlist is not empty. `choose_secret_store` then
takes the allowlist, or whether it is empty, in place of `harness_file`.

- ST-5 still holds, and by the same argument: an open automation gate
  has a non-empty allowlist (AG-1), so the store chosen for the same
  build, root and harness file is the fixture store. The lemma would
  have to say that both functions are given the same list.
- With an empty list the store falls to ST-4: the OS keyring, or the
  passphrase, which is not built yet, so today the app would end with
  that message where no keyring opens. A real account's secrets would
  then be in the user's keyring and not in a plain file.
- What it leaves: a root set up for the harness can still log in to a
  real server, and a test root then writes to the user's own keyring.
  That is already so for a development build under an override with no
  harness file at all. Whether two roots' keyring entries can collide
  was not read.

*Rule B: close it in NP-1.* A harness file that lists no homeserver
admits no homeserver: NP-1 refuses every URL when the root is a harness
root and the list is empty. `policy_check` then has to tell "no harness"
from "a harness with an empty list", which one list cannot say, so its
`harness` argument becomes an `Option`, or the shell is told by the core
that such a root starts no account. ST-3 stays as it is.

- No real account exists in such a root, so no secret of one is written
  anywhere, to the file or to the keyring. This is NP-1's own stated aim
  for the non-empty list, "so a build pointed at the harness cannot log
  in to a real server", carried to the empty one.
- It changes component 13 and the shell's call (`account.rs`, `admit`),
  not this component.

*Proposed.* Rule B, and Rule A only if the owner wants a development
root with an empty harness file to stay usable for real accounts. Rule A
alone answers the question as it was asked and closes the plain file,
but leaves the real login. A third course is to change nothing: the gap
needs a development build and a harness file written by hand with an
empty list. Whether `kyubi-ctl launch` can write one was not read.

*If the owner agrees to either:* a decision record (D26 is not
contradicted, so whether it is a new record or one that supersedes D26
is the owner's), a specification by the verus-specifier, a proof, and a
ledger entry. None of these is written.

### 21. Log filter source

**Purpose.** One decision of [D34](architecture.md#decision-records)
(accepted 2026-11-30): where a run's log filter comes from. It is a
function over plain data, so it is a core decision under D15, in
`kyubi-core::logs`; verified 2026-11-30 (ledger entry "Log filter
source").

*Sketch (as verified):*

```rust
pub enum FilterSource { Flag, Environment, Setting }
pub fn choose_filter(build: BuildKind, flag: bool, env: bool) -> (r: FilterSource);
```

`flag` says whether `--log-filter` was given and `env` whether
`RUST_LOG` is set; the shell keeps the directives and builds the filter
from the source the core names. `BuildKind` is component 19's.

- LF-1. Flag first. With `flag`, the source is `Flag` in every build.
- LF-2. Environment only in development builds. Without `flag`, the
  source is `Environment` exactly when `env` holds and the build is
  `Development`; a `Release` build never answers `Environment`, and
  `env` never changes its result.
- LF-3. Setting. Otherwise the source is `Setting`.
- LF-4. Totality. `choose_filter` has no precondition and never panics.

**Not proved.** That the shell passes the flag and the environment
truthfully and builds the filter from the source named; what counts as
`RUST_LOG` being set (the shell decides whether an empty value counts);
what happens when the chosen source's directives do not parse; and that
no source of the filter turns the redactor off (D22, D34), which belongs
to the logging layer and the redactor.

### 22. Account markers and selection moves

**Purpose.** Two small decisions over plain data, core decisions under
D15. `kyubi-core::markers` resolves an `auto` account marker colour
([accounts-and-crypto.md](accounts-and-crypto.md#account-markers)).
`kyubi-core::navigator` moves the selection of one of the navigator's
lists: the account rail, the space tabs or the room tree
([D38](architecture.md#decision-records)). Verified 2026-12-01 (ledger
entry "Account markers and selection moves").

The position of an account once removals have left gaps in the
registry's orders was specified on 2026-12-07 by the verus-specifier as
MK-2 and MK-3 (ledger entry "Account markers (the position after a
removal)"), and frozen.
**It is one reading of two, and waits on the owner's answer**
([Q191](open-questions.md#for-the-user), the milestone plan's U11): the
colour follows the account's position among the orders, and no `order`
is renumbered. The other reading renumbers `order` on removal, keeps
`marker_colour(order)` and needs none of MK-2 and MK-3; they are in a
commit of their own, and the verus-prover proved the five open items the
same day, as frozen and before the owner's answer, in another, so that
answer replaces those two commits and nothing else. MK-2 and MK-3 are
verified under this reading. Since 2026-12-07 (M6 R6-A) `kyubi-ui`'s
`Marker::new` calls `auto_marker_colour` with the registry's orders, in
a commit of its own, which an answer for renumbering reverts
([TODO.md](../TODO.md)).

*Sketch (as verified):*

```rust
pub fn marker_colour(order: u32) -> (r: u8);
pub fn marker_position(orders: &[u32], order: u32) -> (r: usize);   // as specified, 2026-12-07
pub fn auto_marker_colour(orders: &[u32], order: u32) -> (r: u8);   // as specified, 2026-12-07

pub enum Step { Next, Prev, First, Last, To(u32) }
pub fn move_selection(current: Option<u32>, len: u32, step: Step) -> (r: Option<u32>);
```

`order` is the account's position in the registry order, counting from
0, and the answer is a position in the eight-colour palette. `current`
is a list's selection, an index counting from 0 or `None`, and `len` is
the list's length.

- MK-1. Auto colour. `marker_colour(order)` is `order % 8`, and so is
  below 8. Two different positions fewer than eight apart get different
  colours, so the first eight accounts get eight different colours and
  neighbours in the order always differ.
- MK-2. The position among the orders (added 2026-12-07, as is MK-3;
  awaiting Q191). `marker_position(orders, order)` is the number of
  `orders` smaller than `order`, where `orders` are the `order` fields
  of the accounts shown together. It depends on nothing else, so not on
  how the list is arranged, and is below the list's length for a listed
  account. In a registry no account was removed from (each number from 0
  up to the count, once) it is the account's `order`. An account with a
  smaller order than another's has a smaller position. When an entry is
  taken out, an account with a greater order than the removed one moves
  up by one and every other keeps its position, which is what
  accounts-and-crypto.md says of an `auto` colour: it "changes when the
  user reorders accounts or removes one earlier in the order".
- MK-3. The colour from the position.
  `auto_marker_colour(orders, order)` is that position modulo 8, and so
  below 8. Two accounts whose positions are fewer than eight apart get
  different colours, whatever numbers removals left between their
  orders: orders 0 and 8, once the accounts between them are gone, are
  neighbours with two colours, where `marker_colour` gives both the
  first. Where the orders have no gap the answer is
  `marker_colour(order)`, so nothing changes until an account is
  removed.
- NV-1. In the list. The result is `None` exactly when `len` is 0, and
  otherwise is below `len`, whatever `current` and `step` are.
- NV-2. Next and previous. From an item of the list, `Next` gives the
  item after it and `Prev` the item before it. The last item stays under
  `Next` and the first under `Prev`: neither wraps. From an index past
  the end of a list that has an item, both give the last item.
- NV-3. Ends. In a list that has an item, `First` gives 0 and `Last`
  gives `len - 1`.
- NV-4. Go to. `To(i)` gives `i` when `i < len`. Otherwise it keeps the
  selection, brought into range: an item of the list is unchanged, an
  index past the end becomes the last item, and no selection becomes the
  first item, since NV-1 allows no `None` in a list that has an item.
- NV-5. From no selection. With `len > 0`, `Next` gives 0 and `Prev`
  gives `len - 1`.

Both functions have no precondition and never panic, and neither do the
two of MK-2 and MK-3.

Where the design did not speak, these readings were made on 2026-12-07
for MK-2 and MK-3; the first is the question itself (Q191):

- The position is counted, and `order` is not renumbered. Removing an
  account then writes nothing to the other accounts' registry entries,
  and `next_order` (ST-7) keeps answering one more than the greatest
  order in use. Under either reading the accounts after a removed one
  move up one colour, as the design says; a reading that kept every
  remaining account's colour would be `order % 8` of the old numbers, at
  the price of neighbours sharing a colour.
- The orders counted are the ones the shell hands over. Whether those
  are all of the registry's or the orders of the window's profile (D37),
  where a rail shows that profile's accounts side by side, is not
  decided here.
- An order listed twice is counted twice. The registry gives each
  account an order of its own (ST-7).

**Not proved.** That the shell passes the account's true position in the
registry order and the list's true length, and stores the answer; the
conversion of `usize` lengths to `u32`; the theme token a palette
position is drawn with; that a pinned colour never reaches
`marker_colour`. For MK-2 and MK-3: that the orders `kyubi-ui` hands
over are the registry's (`Manager::orders`, read when the markers are
refreshed: after an account starts or is removed and after a settings
write; the window's own accounts' orders when the registry cannot be
read); and that removal leaves the other entries' `order` as it was
(`AccountBook::remove`, tested in `kyubi-matrix`'s
`tests/removal_effects.rs`).

### 23. Screen-capture exclusion

**Purpose.** One decision of [D42](architecture.md#decision-records)
(accepted 2026-12-01): whether a window is hidden from screen capture,
given what reading `privacy.screen_capture.exclude` gave
([privacy-and-security.md](privacy-and-security.md#screen-capture)). The
setting's value is the resolver's (component 2). What is decided here is
what happens when there is no value: the read failed, or the process has
no settings store. It is a function over plain data, so it is a core
decision under D15, in `kyubi-core::capture`. Added and verified
2026-12-01 (ledger entry "Network decisions (redirect hops, the SOCKS
port) and screen-capture exclusion"); until then `kyubi-ui`'s workspace
decided it.

*Sketch (as verified):*

```rust
pub enum CaptureRead { Value(bool), Failed, Absent { default: bool } }
pub fn capture_exclusion(read: CaptureRead) -> (exclude: bool);
```

The shell reads the setting for the window's profile and converts the
outcome: `Value` with the resolved value, `Failed` when the profile's
layers could not be stacked or the setting's group could not be read
from them, and `Absent` with the default the setting is registered with
when no settings store exists. It applies the answer to the window with
`SetWindowDisplayAffinity`.

- SC-1. A failed read hides. `capture_exclusion(Failed)` is `true`. Of
  all outcomes only two leave the window open to capture: `Value(false)`
  and `Absent { default: false }`.
- SC-2. A read value decides. `capture_exclusion(Value(v))` is `v`, so a
  user who turned the setting off is not overruled.
- SC-3. No settings. `capture_exclusion(Absent { default })` is
  `default`.
- SC-4. Totality. The function has no precondition, never panics and
  depends only on its argument.

**Not proved.** That the shell converts the read's outcome truthfully,
passes the registered default and not another value, and applies the
answer to every window; that the registered default is `true` on Windows
(D42), which is `kyubi-settings`'s; what `SetWindowDisplayAffinity` then
does; the notices the shell shows for a failed read and for the first
hidden window.

**Effort.** Under 30 exec lines and 50 proof lines; an hour.

### 24. Pending invites

**Purpose.** What an account does with an invite, from the user's
command to the outcome of its send, and with an invite that failed.
[D46](architecture.md#decision-records) records the owner's answer to
[Q70](open-questions.md#for-the-user): a history share that fails aborts
the invite, kyubi shows the failure with two actions, retry and invite
without history, and does nothing without the user's choice
([accounts-and-crypto.md](accounts-and-crypto.md#when-the-history-share-fails-q70)).
Which invites are pending, what each input does to them, and when an
invite may go out without the share are decisions over plain data, so
they are core decisions under D15, in `kyubi-core::invite`. The actor's
part is a sans-IO step ([Sans-IO shells](#sans-io-shells)). Added and
verified 2026-12-02 (ledger entry "Pending invites and verification
actions"); until then the account actor in `kyubi-matrix` decided them
in `Actor::invite` and the three command arms that call it. Since
2026-12-02 the actor keeps a `PendingInvites` in place of its own map
and carries out what `step` answers: `Actor::invite` feeds one user
input, sends the `Send` it gets, and feeds that send's `Outcome`, also
when the room or the user is no longer known.

*Sketch (as verified):*

```rust
pub enum InvitePhase { InFlight, Failed }
pub struct PendingInvite { pub room: u64, pub user: u64, pub phase: InvitePhase }
pub enum InviteInput { UserInvite { room: u64, user: u64 }, UserRetry { key: u64 },
                       UserWithoutHistory { key: u64 }, Outcome { key: u64, ok: bool } }
pub enum InviteAction { Send { key: u64, room: u64, user: u64, share: bool },
                        ReportFailed { key: u64, room: u64, user: u64 }, OutOfKeys }

impl PendingInvites {
    pub fn empty() -> (s: PendingInvites);
    pub fn get(&self, key: u64) -> (found: Option<PendingInvite>);
    pub fn next_key(&self) -> (next: u64);
}
pub fn step(pending: &PendingInvites, input: InviteInput)
    -> (r: (PendingInvites, Option<InviteAction>));
```

The actor keeps one `PendingInvites`, which starts empty. It turns each
of the user's three commands and the end of each send into an
`InviteInput`, calls `step`, keeps the state it gets back, and carries
out the action if there is one: at most one a step. `room` and `user`
are the shell's interned keys, never a Matrix identifier. The state
holds a counter and, by key, the invites that are *in flight* (a send
was ordered and has not reported its outcome) or *failed* (no invite
went out, and the invite waits for the user's choice). `Send` with
`share` set is the SDK's invite, which shares the room's history first;
with `share` unset it is the invite request alone. `ok` is false when
the share, the invite request or anything before them failed.

- IV-1. A new invite shares. `UserInvite` takes the counter's value as
  the invite's key, puts the invite in flight for its room and user, and
  gets `Send` with `share` set. When the counter has no key left, the
  state is unchanged and the answer is `OutOfKeys`: nothing is sent.
- IV-2. No send without the user. A `Send` answers only `UserInvite`,
  `UserRetry` or `UserWithoutHistory`, in the same step, and names that
  input's invite. An `Outcome` never gets a `Send`, whatever it reports,
  so no invite is ever sent again on its own. A step gets at most one
  action.
- IV-3. The two choices act on a failed invite only. `UserRetry` and
  `UserWithoutHistory` for a failed invite put it in flight again and
  get `Send` for the room and the user it had, with `share` set for a
  retry and unset without history. For a key that names no invite, or
  one in flight, the state is unchanged and there is no action.
- IV-4. A failed outcome keeps the invite. `Outcome { ok: false }` for
  an invite in flight leaves exactly that key pending, failed, with its
  room and user unchanged, and gets `ReportFailed` for them.
- IV-5. A successful outcome removes only its key.
  `Outcome { ok: true }` for an invite in flight forgets that invite,
  keeps every other and the counter, and gets no action.
- IV-6. A stray outcome does nothing. An `Outcome` for a key that names
  no invite in flight leaves the state unchanged and gets no action. So
  an outcome that comes twice is reported once, and one for a failed
  invite does not report it again.
- IV-7. Without history only after a failure. In one step, a `Send` with
  `share` unset answers `UserWithoutHistory` for an invite that was
  failed. Over a run from a state in which that invite was not failed,
  the empty one included, there is before it a failed `Outcome` for the
  same invite, answered with `ReportFailed`, with no action that
  concerns the invite in between: the user was told of the failure, and
  nothing was done with the invite from then until the user's choice.
- IV-8. A key is never reused. The counter never goes back, only
  `UserInvite` moves it, and every pending key is below it. Over a run
  from a well-formed state, any two actions that concern the same key,
  each a `Send` or a `ReportFailed`, name the same room and the same
  user.
- IV-9. Other invites are untouched. A step changes at most one invite,
  the one its input names or the new one. Every other key is pending
  exactly when it was, with the room, the user and the phase it had, and
  an invite that stays pending keeps its room and user.
- IV-10. Determinism and totality. `step` has no precondition and never
  panics, an input in a state has exactly one answer, and the state
  stays well formed over every run.

**Not proved.** That the actor feeds a user input only for the user's
command, and never on its own; that it feeds no `UserInvite` for a room
key that names no room the account knows, answering `UnknownRoom`
instead (a conversion of the command's input, since 2026-12-02); that it
feeds exactly one `Outcome` for each `Send`, also when it could not
start the send, as for a room that left the client after the `Send`, and
says truthfully whether the invite went out; that it carries out a
`Send` with `share` set by `Room::invite_user_by_id` and one with it
unset by the invite request alone, and reaches that request from nowhere
else; that the SDK shares before it invites; that the failure is shown
with its two actions; that an interned key names the room and the user
the user chose, and goes on naming them; what the shell tells the user
on `OutOfKeys`. matrix-sdk 0.20 reports the share and the invite request
as one error, so `ok: false` covers both, and an invite whose request
failed after its share went through is offered "without history" as
well. Two invites of one user to one room are two entries. A failed
invite stays pending until one of the two choices: no input drops it,
and the state is not stored, so it ends with the actor.

**Effort.** Measured, not estimated: the ledger entry gives it.

### 25. Verification actions

**Purpose.** Interactive verification of a device or a user
([accounts-and-crypto.md](accounts-and-crypto.md#verification)) moves
only by the user's commands, each a named action of the verification
panel ([D25](architecture.md#decision-records)): accept the request,
start emoji verification (SAS), accept the SAS the other side started,
confirm that the emoji match, and cancel. Which of these a flow takes at
the step it has reached, and which of the SDK's two states, the
request's and the SAS's, says where the flow stands, are decisions over
plain data, so they are core decisions under D15, in
`kyubi-core::key_verification`. Added and verified 2026-12-02 (ledger
entry "Pending invites and verification actions"); until then the
account actor in `kyubi-matrix` passed every command to the SDK, which
ignores a call its state does not take. Since 2026-12-02 the actor asks
`flow_step` and `permits` before each of its five verification commands
and answers a refused one with `CryptoError::NotAllowed`, without
calling the SDK. The panel, which is to ask `allowed`, is not built.

*Sketch (as verified):*

```rust
pub enum RequestPhase { Created, Requested, Ready, Transitioned, Done, Cancelled }
pub enum SasPhase { Created, Started, Accepted, KeysExchanged { emoji: bool },
                    Confirmed, Done, Cancelled }
pub enum FlowStep { Created, Requested, Ready, OtherMethod, SasCreated, SasStarted,
                    SasAccepted, Emoji { shown: bool }, Confirmed, SasDone, Done, Cancelled }
pub enum FlowAction { Accept, StartSas, AcceptSas, Confirm, Cancel }
pub struct ActionSet { pub accept: bool, pub start_sas: bool, pub accept_sas: bool,
                       pub confirm: bool, pub cancel: bool }

pub fn flow_step(request: RequestPhase, sas: Option<SasPhase>) -> (step: FlowStep);
pub fn allowed(step: FlowStep) -> (set: ActionSet);
pub fn permits(step: FlowStep, action: FlowAction) -> (ok: bool);
```

`RequestPhase` and `SasPhase` are the public states of matrix-sdk
0.20.0's `VerificationRequestState` and `SasState`, one to one, without
what their variants carry; `emoji` says whether the SDK gave the emoji
of the short authentication string, which the panel then shows. For a
command the actor reads both states, asks `flow_step` where the flow
stands and `permits` whether that step takes the action, and calls the
SDK only if it does. The panel asks `allowed` which actions to offer.

| Step | Actions |
|---|---|
| `Created`: this side asked, and the other has not answered | `Cancel` |
| `Requested`: the other side asked | `Accept`, `Cancel` |
| `Ready`: both accepted the request | `StartSas`, `Cancel` |
| `OtherMethod`: the flow moved to a method other than SAS | `Cancel` |
| `SasCreated`: this side started SAS | `Cancel` |
| `SasStarted`: the other side started SAS | `AcceptSas`, `Cancel` |
| `SasAccepted`: the keys are being exchanged | `Cancel` |
| `Emoji`, shown: the emoji are there to compare | `Confirm`, `Cancel` |
| `Emoji`, not shown: no emoji came with the keys | `Cancel` |
| `Confirmed`: this side confirmed and waits for the other | `Cancel` |
| `SasDone`, `Done`, `Cancelled`: the flow has ended | none |

The steps are read from the locked source of matrix-sdk 0.20.0 and
matrix-sdk-crypto 0.20.0 (2026-12-02, in the cargo registry:
`matrix-sdk/src/encryption/verification/requests.rs` and `sas.rs`,
`matrix-sdk-crypto/src/verification/requests.rs`, `sas/mod.rs` and
`sas/inner_sas.rs`). What the SDK's calls do there:

- `VerificationRequest::accept` acts only on a request that is
  `Requested` (`InnerRequest::accept`), `start_sas` on one that is
  `Ready` or `Transitioned`, and `cancel` on one that is `Created`,
  `Requested`, `Ready` or `Transitioned` (`InnerRequest::cancel`). A
  request answered by another of the user's devices shows as
  `Cancelled`.
- `SasVerification::accept` acts only on a SAS that is `Started`
  (`InnerSas::accept`), `confirm` only once the keys are exchanged
  (`InnerSas::confirm`), and `cancel` on every SAS that is neither done
  nor cancelled (`InnerSas::cancel`). The public `SasState` folds the
  inner `MacReceived` into `KeysExchanged` and `WaitingForDone` into
  `Confirmed`, so a confirmation at `KeysExchanged` holds on both paths.
- `KeysExchanged` carries `emojis: Option<..>`: there are none when the
  two devices agreed on decimals alone.

The table allows an action only where the SDK's call acts, and is
narrower in three places. `StartSas` is allowed at `Ready` alone, though
the SDK would also start SAS over another method. `Confirm` needs the
emoji shown, though the SDK confirms a string that kyubi did not show.
And nothing is allowed once either the request or the SAS has ended,
though the SDK's call on the other of the two would still act:
`VerificationRequest::cancel` acts on every request that is still
`Transitioned`, whatever its SAS says, and sends the cancellation. How
long such a pair lasts was not established. On the other side's `done`
event the SDK marks the request done before its SAS, in one handler
(`VerificationMachine`, `machine.rs`), so a finished SAS beside a
request still `Transitioned` was not found to outlast that event. KV-7
does not rest on it.

- KV-1. The table. `allowed(step)` holds exactly the actions the table
  gives for the step, and every action that moves the flow on comes with
  `Cancel`.
- KV-2. Confirm only over shown emoji. `Confirm` is allowed at `Emoji`
  with the emoji shown, and at no other step. Keys exchanged without
  emoji leave nothing to compare, and `Confirm` is not allowed there.
- KV-3. Nothing after the end. `SasDone`, `Done` and `Cancelled` take no
  action, and only they take none.
- KV-4. Cancel until the end. `Cancel` is allowed exactly at the steps
  that do not end the flow.
- KV-5. One way forward. `Accept` is allowed exactly at `Requested`,
  `StartSas` exactly at `Ready` and `AcceptSas` exactly at `SasStarted`.
  So each action besides `Cancel` has one step, and a step takes at most
  one of them.
- KV-6. Agreement and totality. `permits(step, action)` is whether
  `allowed(step)` holds the action. The three functions have no
  precondition, never panic and depend only on their arguments.
- KV-7. Which state counts. `flow_step` takes the first that fits: a
  cancelled request or a cancelled SAS gives `Cancelled`, a finished SAS
  gives `SasDone`, a finished request gives `Done`; otherwise the SAS's
  state is the step once there is a SAS, and the request's state while
  there is none, where a request that moved to a method without a SAS is
  at `OtherMethod`. So the flow has ended exactly when either state says
  so, and it then takes no action, `Cancel` included, whatever the other
  state says.
- KV-8. Confirm from the two states. For a flow as the actor reads it,
  `Confirm` is allowed exactly when the SAS has exchanged keys, the SDK
  gave emoji, and the request is neither done nor cancelled. `Accept`
  and `StartSas` are allowed only while the flow has no SAS, and
  `AcceptSas` only at a SAS that is `Started`.

**Cross-verifying own accounts** (added 2026-12-07, ledger entry
"Verification actions (cross-verifying own accounts)"). One of the
user's accounts may verify another without a flow at all
([accounts-and-crypto.md](accounts-and-crypto.md#cross-verifying-own-accounts-optional-off)):
A asks its homeserver for B's identity, kyubi compares the master key
that came back with the one B's own client holds, and A signs B's master
key when they are equal. It is off unless the pair is listed in
`accounts.cross_verify`, and each of its two requests tells A's
homeserver that A and B belong together. "The comparison is a
`kyubi-core` decision over the two keys' bytes and the pair's
`accounts.cross_verify` entry, and it returns the permission to sign."
Specified by the verus-specifier in the submodule
`key_verification::cross`, and frozen; the verus-prover proved its two
private loops the same day, so KV-9 to KV-12 are verified. Nothing
cross-verifies yet ([TODO.md](../TODO.md)).

*Sketch (as specified):*

```rust
pub const MASTER_KEY_LEN: usize = 32;
pub struct CrossPair { pub a: AcctId, pub b: AcctId }
pub struct CrossFacts<'a> { pub signer: AcctId, pub signed: AcctId,
                            pub signer_user: &'a [u8], pub signed_user: &'a [u8],
                            pub pairs: Option<&'a [CrossPair]>,
                            pub signer_policy: NetworkPolicy, pub signed_policy: NetworkPolicy,
                            pub linkage_confirmed: bool }
pub enum CrossRefusal { Unread, SameAccount, SameUser, NotListed, Unconfirmed, NoKey, KeysDiffer }
pub struct CrossQueryPermit { /* private */ }   // signer(), signed()
pub struct CrossSignPermit { /* private */ }    // signer(), signed(), key()

pub fn cross_query_permit(facts: &CrossFacts<'_>) -> (r: Result<CrossQueryPermit, CrossRefusal>);
pub fn cross_sign_permit(query: CrossQueryPermit, fetched: Option<&[u8]>, held: Option<&[u8]>)
    -> (r: Result<CrossSignPermit, CrossRefusal>);
```

`pairs` is `accounts.cross_verify` as it was read, `None` when the read
failed. The user IDs are the two sessions', as UTF-8 bytes. `fetched` is
B's master key as A's homeserver returned it
(`Encryption::request_user_identity`, then
`UserIdentity::master_key().get_first_key()`), and `held` the master key
B's own client holds for itself, each the 32 bytes of
`Ed25519PublicKey::as_bytes` or `None` when the identity has no Ed25519
master key (matrix-sdk 0.20.0 `encryption/identities/users.rs`,
matrix-sdk-crypto 0.20.0 `types/cross_signing/master.rs` and
`common.rs`, vodozemac 0.11.2 `types/ed25519.rs`, read 2026-12-07 in the
cargo registry). Both permits are capability tokens with private fields
and no `Clone`: the key query is to take the first, and the signing call
(`UserIdentity::verify`) the second.

- KV-9. The pair's entry. `cross_query_permit` issues the permit for A's
  key query exactly when the setting was read and lists the pair of A
  and B, in either order; A and B are different accounts and different
  users; and, when either is routed through Tor (`tor` or
  `tor-external`), the user gave the second confirmation. So at the
  setting's default, an empty list, nothing is asked of a homeserver,
  and a setting that could not be read permits nothing.
- KV-10. The comparison. `cross_sign_permit` issues the permit to sign
  exactly when both keys are there, each is 32 bytes long, and they are
  equal byte for byte. An absent key gives `NoKey`, also beside another
  absent key, as does a key of any other length; two whole keys that
  differ give `KeysDiffer`.
- KV-11. What the permit says. A signing permit is made only from a
  query permit, which it spends, and names that permit's two accounts in
  the same direction and the key that was compared. So nothing is signed
  for a pair KV-9 refuses, a permit for A to sign B is none for B to
  sign A, and one query allows one comparison.
- KV-12. Reasons and totality. A refused query names the first reason in
  the order `Unread`, `SameAccount`, `SameUser`, `NotListed`,
  `Unconfirmed`, so the confirmation is asked for only of a listed pair.
  Neither function has a precondition or panics.

**When the shell asks** (KV-9 to KV-12). The query permit is asked
immediately before A's key query, with the setting read then, not when
the user opened the dialog: a pair taken off the list meanwhile is
refused. The signing permit is asked once both keys are read. The
signing call then reads the master key of the identity it is about to
sign once more and signs only while it equals `permit.key()`, since the
identity object may have been updated by a sync between the comparison
and the call. A key query that fails asks for no signing permit, and the
query permit is dropped. The mutual direction is a second pair of
permits, asked after the delay the timing schedule gives (component 11).

Where the design did not speak, these readings were made on 2026-12-07
for KV-9 to KV-12, for the owner to confirm
([Q194](open-questions.md#for-the-user)):

- An entry of `accounts.cross_verify` is an unordered pair, and allows
  both directions.
- "A pair that includes a Tor account" is one with a `tor` or a
  `tor-external` account.
- An account does not cross-verify itself, and two accounts of one user
  ID do not cross-verify each other: for one's own identity
  `UserIdentity::verify` does something else, which this permit is not
  for.
- A master key is compared as the first Ed25519 key of the identity's
  master key, 32 bytes. The spec allows one key there, and the SDK reads
  the first.
- The two accounts' profiles are not an input: the setting is of the
  application scope and may name accounts of two profiles.
- A refused comparison spends the query permit; asking again takes a new
  one, which sends nothing by itself.

**No flow between own accounts** (added 2026-12-12, ledger entry
"Verification actions (no flow between own accounts)"). "Interactive
verification (`request_verification`) is worse, because it creates a DM
room between A and B that both homeservers see. kyubi never uses it
between its own accounts"
([accounts-and-crypto.md](accounts-and-crypto.md#cross-verifying-own-accounts-optional-off)).
Nothing enforced that: the actor could not tell whether the other user
is another of the user's accounts. Specified by the verus-specifier in
the submodule `key_verification::own` and frozen
([D77](architecture.md#decision-records)), and proved against that spec
by the verus-prover the same day without a change to it, so KV-13 to
KV-16 are **proved**. The actor asks `request_permit` before the key
query and the request, and `party` and `permits_with` before each
command of a flow, since 2026-12-12, with a list that leaves out every
account whose user ID was not read in this run (see
[TODO.md](../TODO.md) and Q258); the panel does not ask `allowed_with`
yet. The four properties decide what reaches a homeserver, so they are
on the high-stakes list
([implementation/verus.md](implementation/verus.md#specifications-that-catch-a-wrong-rule)):
the owner reads the functions' top-level `ensures`.

*Sketch (as verified):*

```rust
pub enum Party { SameUser, OwnAccount, Unread, Other }
pub struct RequestPermit<'a> { /* private */ }   // other()

pub fn party(account_user: &[u8], other_user: &[u8], own_users: Option<&[&[u8]]>) -> (who: Party);
pub fn request_permit<'a>(account_user: &[u8], other_user: &'a [u8],
                          own_users: Option<&[&[u8]]>) -> (permit: Option<RequestPermit<'a>>);
pub fn allowed_with(step: FlowStep, who: Party) -> (set: ActionSet);
pub fn permits_with(step: FlowStep, action: FlowAction, who: Party) -> (ok: bool);
```

`account_user` is the user ID of the account that would take part and
`other_user` the other side's, each as UTF-8 bytes; for a flow the other
side is `VerificationRequest::other_user_id` (matrix-sdk 0.20.0
`encryption/verification/requests.rs` L119, read 2026-12-12 in the cargo
registry). `own_users` holds the user IDs of the user's own accounts as
the shell read them, and is `None` when it could not read them. The
permit is a capability token with a private field and no `Clone`.

- KV-13. Who the other user is. `party` answers `SameUser` exactly when
  the other user's ID equals the account's own, byte for byte, whatever
  the list holds and whether or not it was read: two devices of one user
  verify each other as before. For every other user it answers `Unread`
  when the list could not be read, `OwnAccount` when the list holds the
  user's ID byte for byte, and `Other` when the list was read and does
  not hold it. The order of the list and an ID listed twice count for
  nothing, an account added to the list never turns `OwnAccount` into
  `Other`, and two different users on the list are each the other's
  `OwnAccount`.
- KV-14. No request between own accounts. `request_permit` issues the
  permit exactly when the party is `SameUser` or `Other`. So an account
  asks a homeserver nothing about another of the user's accounts for a
  verification, makes no room with it and sends it no request; and it
  does none of the three with any other user while kyubi cannot tell who
  the user's accounts are. The permit names the user it was asked about.
- KV-15. Only `Cancel` in a flow with an own account. With `OwnAccount`
  or `Unread`, `allowed_with(step, who)` holds `Cancel` at every step
  that does not end the flow, and nothing else. So such a flow is never
  accepted, never moved to SAS and never confirmed, wherever it stands
  and whichever side began it. With `SameUser` and `Other` the set is
  `allowed(step)`: KV-1 to KV-8 stand as they are.
- KV-16. Agreement and totality. `permits_with(step, action, who)` is
  whether `allowed_with(step, who)` holds the action, and it is never
  true where `permits(step, action)` is false. `Cancel` is permitted
  with every party exactly where KV-4 permits it. The four functions
  have no precondition, never panic and depend only on their arguments.

Each rule is stated a second time, apart from the specification function
its contract names (D77). KV-13: the clauses of `party`'s `ensures` that
are written over the list itself, with `exists` and `forall`;
`lemma_kv13_cases`, ten answers in values; and
`lemma_kv13_what_the_list_changes`, which is relational (the list says
nothing about the account's own user; a list that grows refuses no less;
two lists of the same user IDs answer alike; two listed users are each
the other's own account). KV-14: the clauses of `request_permit`'s
`ensures` over the list itself, and `lemma_kv14_who_is_refused`. KV-15:
the `only(..)` clause of `allowed_with`, the `Cancel` clause of
`permits_with`, and `lemma_kv15_only_cancel`, the table row by row.
KV-16: `lemma_kv16_agreement`.

**When the shell asks** (KV-13 to KV-16). An outgoing request is three
steps that each reach a homeserver: the key query for the other user's
identity (`Encryption::request_user_identity`), the direct room, which
kyubi creates and then waits in until the other user has joined
([D47](architecture.md#decision-records)), and the request. The actor
asks `request_permit` immediately before each call that takes one of the
three, with the list read then, and each call takes the permit asked for
it. `UserIdentity::request_verification` makes the room and sends the
request in one call when it finds no direct room (matrix-sdk 0.20.0
`encryption/identities/users.rs`, read 2026-12-12 in the cargo
registry). Until D47 is built the actor refuses such a request after the
key query, when `Client::get_dm_room` finds no room, so the SDK makes
none (2026-12-13; when the wait ends is not specified yet, TODO.md);
there are two asks, and three after. A permit is not kept across the
wait. Walked through with a list that changes: the first two permits are
issued and the room is made; while kyubi waits, the user signs in to the
other account; the third ask then answers no permit, the request is not
sent, and the room stays as it is. Walked through with a read that
fails: the ask answers no permit for any user but the account's own, and
the step is not taken. For a flow, the actor asks `party` and then
`permits_with` before each of its five commands, where it asks `permits`
today, with the list read then; the panel asks `allowed_with`. So a flow
that began before the other account was added to kyubi takes `Cancel`
alone from then on, and a flow whose other account was removed from
kyubi goes on as KV-1 to KV-8 say. A request that arrives is held and
shown without an ask: what is asked is each action.

Where the design did not speak, these readings were made on 2026-12-12
for KV-13 to KV-16, for the owner to confirm:

- Which accounts the list holds is not the core's: it compares the user
  IDs it is given. TODO.md and the M6 plan say "the profile's account
  list"; the design's sentence says "its own accounts". Whether the
  accounts of the user's other profiles are on it is
  [Q258](open-questions.md#for-the-user). Either way the list is to hold
  an account in every state in which kyubi can read its user ID (paused,
  signed out, not yet started), since the room links the two accounts
  whatever state the other one is in.
- A list that could not be read refuses every user but the account's
  own, as KV-9 refuses under a setting that could not be read. Verifying
  another device of the same user does not need the list.
- The list counts as not read while the user ID of one of its accounts
  cannot be read. The user ID is in the account's session and not in the
  registry
  ([accounts-and-crypto.md](accounts-and-crypto.md#the-account-registry-and-acct-ids)),
  so a locked account has none kyubi can read: while an account is
  locked, no other account of the list verifies with another user. The
  other reading, that a locked account is left out, lets a request
  through to the user of the locked account. Part of Q258.
- Two accounts of one user ID, which kyubi allows
  ([accounts-and-crypto.md](accounts-and-crypto.md#the-same-user-id-logged-in-twice)),
  are two devices of one user: `SameUser`, and they verify each other.
- A user ID is compared byte for byte, as KV-9 compares two. Two IDs
  that differ only in the case of a letter are two users here, also
  where the letter is in the server name, which a name lookup reads the
  same in either case. An ID a homeserver or the SDK gave is in one
  spelling; whether an ID the user typed is brought to that spelling
  before the ask is the shell's (Not proved).
- `Cancel` stays, as KV-4 has it: the user can end a flow with another
  of their accounts, which sends a cancellation into a room both
  homeservers already see (inferred from the spec's verification in a
  room; what `Cancel` sends is not traced, see Not proved). Whether a
  request from an own account is rather left unanswered, or not shown at
  all, is [Q259](open-questions.md#for-the-user).
- Kyubi cancels nothing by itself. A flow that began before the other
  account was added stops at the user's next command and is not
  cancelled for them.
- Only the user IDs are inputs. The network policy, the profile and
  `accounts.cross_verify` are not: a pair listed for cross-verification
  is still refused an interactive flow.

**Not proved.** That the actor asks `permits` before every call into the
SDK's verification objects, and the panel offers only what `allowed`
gives; that it converts the SDK's states one to one, and sets `emoji`
exactly when `SasVerification::emoji()` gives the emoji the panel shows;
that the two states do not move between the read and the call, which the
SDK then ignores; that each SDK call does what its step says; what
`Cancel` sends, and to which object; that nothing but a user's command
advances a flow (the SDK itself cancels a flow that times out, which is
a change of state and not an action); that the user compared the emoji.
A request state other than `Transitioned` beside a SAS is no pair the
SDK produces; the SAS's state counts there. The table has no action for
"the emoji do not match" apart from `Cancel`, and no QR method: with the
`qrcode` feature on, a flow can move to QR, which is `OtherMethod` here.
For KV-9 to KV-12: that anything cross-verifies, which nothing does yet;
that the key query takes the query permit and the signing call the
signing permit, which a shell integration test is to check; that
`fetched` is what A's homeserver returned for B's user ID and `held`
what B's own client holds, each read as the sketch says; that the
signing call compares the identity's key with the permit's once more;
that the user IDs and policies are the two accounts' own; that the
second confirmation names the linkage on both homeservers; the two
requests' rows in the egress inventory and their review, which the
design asks for before this is built
([D16](architecture.md#decision-records)), and their routes (EG); the
delay before the mutual direction; and that a homeserver returns the
same key to A as B uploaded, which is what the comparison tests. For
KV-13 to KV-16, which are proved: that anything asks them, which nothing
does yet; that the list holds the user ID of every one of the user's
accounts, and is given as not read when one of them cannot be read
([Q258](open-questions.md#for-the-user)); that an ID the user typed is
in the spelling the homeserver uses; that the actor asks
`request_permit` immediately before the key query, the room and the
request, and gives each call the permit asked for it; that it asks
`party` before every command of a flow and passes the answer on
unchanged; that `account_user` is the session's own user ID and
`other_user` the flow's other user as the SDK reports it; that the SDK
answers no request and moves no flow on without a command (KV-1 to KV-8
rest on the same); that two user IDs which differ in their bytes are two
users to the homeservers too; what `Cancel` sends; and whether the user
is told why a request was refused.

**Effort.** Measured, not estimated: the ledger entry gives it.

### 26. Poll tally

**Purpose.** A poll's result is an aggregation the polls module makes
itself for the events matrix-sdk does not aggregate
([features-and-mscs.md](features-and-mscs.md#limits-of-the-module-path)).
Which responses count, for which answers, and when the poll closed are
decisions over plain data, so they are core decisions under D15, in
`kyubi-core::poll`. Specified and verified 2026-12-03 for milestone M6
(ledger entry "Poll tally"). Called since 2026-12-03 by
`kyubi-feature-polls` (`convert.rs`: `tally`, `may_end`,
`results_visible`) and by the account actor before it sends an end
(`kyubi_matrix::account::polls`: `may_end`). Two decisions about what an
account sends were added on 2026-12-05 (ledger entry "Poll ballots and
drafts"): `next_ballot`, the ballot a toggle of one answer sends, which
no shell code calls yet, and `check_poll_draft`, whether a drafted poll
can be sent, which the account actor asks before it builds a poll start
(`kyubi_matrix::account::polls`). The whole of a vote was added on
2026-12-06 for the owner's [D67](architecture.md#decision-records)
(ledger entry "Poll tally (vote readiness and the ballot a vote starts
from)"): `vote_ballot`, which the account actor's vote path asks
(`kyubi_matrix::account::poll_start::ballot`) and which asks `tally` and
`next_ballot` itself.

The rules are MSC3381's, read on 2026-12-03 from
[the proposal's text](https://github.com/matrix-org/matrix-spec-proposals/blob/main/proposals/3381-polls.md)
on the `main` branch of matrix-spec-proposals. Where the text leaves a
choice, the tally follows `compile_poll_results` in ruma-events 0.36.0
(`src/poll.rs`, read in the cargo registry the same day), which
matrix-sdk 0.20 uses for the unstable polls it aggregates, so that a
poll shows one result whichever of the two tallied it:

- "If *any* of the supplied answers is unknown, the sender's vote is
  spoiled": ruma checks every selection before it truncates the list to
  `max_selections`, and so does the tally.
- "Only a user's most recent vote (by `origin_server_ts`) is accepted,
  even if that event is invalid": of two responses of one user with one
  timestamp ruma keeps the one it met first, and so does the tally.
- "only votes sent on or before that timestamp are considered": the cut
  is by timestamp, never by position in the timeline.
- "only the first (valid) closure event by `origin_server_ts` is
  counted", and an end event "from someone other than the poll creator
  or user with permission to redact other's messages" is ignored.

The tally differs from ruma in one case: ruma never counts a response
whose timestamp is 0, and the tally does.

*Sketch (as verified):*

```rust
pub const MAX_ANSWERS: usize = 20;
pub struct Poll { pub answers: Vec<u64>, pub max_selections: u64, pub creator: u64 }
pub struct PollEnd { pub sender: u64, pub ts: u64, pub can_redact: bool }
pub struct PollResponse { pub sender: u64, pub ts: u64, pub selections: Vec<u64> }
pub enum PollKind { Disclosed, Undisclosed, Unknown }
pub struct PollTally { pub closed_at: Option<u64>, pub votes: Vec<Vec<u64>>, pub voters: Vec<u64> }

pub fn tally(poll: &Poll, ends: &[PollEnd], responses: &[PollResponse]) -> (t: PollTally);
pub fn may_end(creator: u64, user: u64, can_redact: bool) -> (may: bool);
pub fn results_visible(kind: PollKind, closed: bool) -> (visible: bool);

pub enum BallotRefusal { Closed, UnknownAnswer, Full }
pub fn next_ballot(poll: &Poll, closed: bool, counted: &[u64], answer: u64)
    -> (r: Result<Vec<u64>, BallotRefusal>);
pub enum DraftFault { NoQuestion, NoAnswers, TooManyAnswers, BlankAnswer,
                      NoSelections, TooManySelections }
pub fn check_poll_draft(question: &str, answers: &[String], max_selections: u64)
    -> (r: Result<(), DraftFault>);

// Added 2026-12-06 (PL-18, PL-19).
pub enum Backfill { Loading, Complete, Failed }
pub enum VoteRefusal { Loading, Incomplete, Ballot(BallotRefusal) }
pub fn vote_ballot(poll: &Poll, ends: &[PollEnd], responses: &[PollResponse], own: u64,
                   backfill: Backfill, queued: &[Vec<u64>], answer: u64)
    -> (r: Result<Vec<u64>, VoteRefusal>);

// Added 2026-12-07 (PL-20 to PL-25), proved the same day.
pub const BACKFILL_RETRIES: u32 = 5;
pub const BACKFILL_FIRST_WAIT_SECS: u32 = 30;
pub struct RetryWait { pub secs: u32, pub failure: u32 }
pub struct BackfillWatch { /* private */ }
impl BackfillWatch {
    pub fn begun() -> (watch: BackfillWatch);
    pub fn standing(&self) -> (standing: Backfill);
    pub fn run(&self) -> (run: u64);
    pub fn ended(&mut self, run: u64, ok: bool, seed: u64) -> (wait: Option<RetryWait>);
    pub fn due(&mut self, failure: u32) -> (ask: bool);
    pub fn voted(&mut self) -> (ask: bool);
}

// Added 2026-12-12 (PL-26 to PL-28), specified and proved.
pub struct ReturnWait { pub secs: u32, pub run: u64 }
pub fn sync_returned(last: SyncPhase, now: SyncPhase) -> (returned: bool)
    ensures returned <==> now is Syncing && last is Offline;
impl BackfillWatch {
    pub fn returned(&self, seed: u64) -> (wait: Option<ReturnWait>)
        ensures wait is Some <==> !(self@.standing is Complete);
    pub fn back_due(&mut self, run: u64, now: SyncPhase) -> (ask: bool)
        ensures ask <==> old(self)@.standing is Failed && old(self)@.run == run
                    && now is Syncing && run < u64::MAX;
}
```

The polls module keeps a poll's related events, converts each end event
to a `PollEnd` and each response to a `PollResponse`, in the order of
the timeline, and asks `tally`. Users and answers are the shell's
interned keys: a selection that names no answer of the poll gets a key
no answer has. `can_redact` says whether the end's sender may redact
other users' events in the room. `votes` has one list for each answer
the poll has, in the poll's order, holding the users whose vote counts
for it, so an answer's count is the length of its list. `voters` holds
the users whose vote counts for at least one answer.

For `next_ballot`, `closed` says whether the poll has closed, `counted`
holds the answers the tally counts the account for (the answers whose
list holds the account, in the poll's order), and `answer` is the one
the user toggles. The answer is the selections of the response to send.
For `check_poll_draft`, `question` and `answers` are the texts the user
typed and `max_selections` the number chosen. Its bounds are MSC3381's,
read on 2026-12-05 from the proposal's text on the `main` branch:
`max_selections` "must be greater than or equal to `1`", `question` is
required, and the answers are "truncated to 20 maximum options".
ruma-events 0.36.0 refuses a poll start with no answer or more than 20
(`PollAnswers::try_from`, `src/poll/start.rs`, read in the cargo
registry the same day) and checks nothing else.

For `vote_ballot`, `ends` and `responses` are the poll's related events
the account holds, as `tally` takes them, and `own` is the account's
user. `backfill` says where the back-fill of those events from
`/relations` stands: it has not ended, it ended and brought every page,
or it ended on an error. `queued` holds the selections of each response
of the account's own to this poll that is not among `responses` yet,
queued or sent and not yet echoed, in the order they were queued.
`answer` is the answer the user toggles.

The retry rule (2026-12-07, ledger entry "Poll tally (when a failed
back-fill is asked for again)") is a watch the account's actor keeps for
each poll, core state as `ReceiptWatch` and `PageWatch` are, and steps
at four moments and at no other, not when sync resumes and not on a
frame:

- `begun` when it starts the poll's first back-fill, which has the
  number 0;
- `ended` when a back-fill it started ends, with the number that
  back-fill was started under, whether every page arrived, and a seed it
  draws then from the operating system for this one call. Where the
  answer is a wait, the actor arms one timer for its seconds;
- `due` when that timer fires, with the failure the wait named;
- `voted` when the user's toggle of an answer of the poll reaches it,
  after it read `standing` for the vote itself, so that a vote on a
  failed poll is still refused as `Incomplete` (PL-18) and starts the
  retry.

Where `due` or `voted` answers `true`, the actor starts one back-fill
under the number `run` now gives. So a back-fill goes out again only on
a wait the core gave, which is at least 30 seconds and happens at most
five times, or on a vote of the user's; a back-fill's own answer never
asks for the next one. Three runs were walked through the rule before it
was frozen. A failure arms a wait, a vote starts the next back-fill,
that one fails too, and then the first wait is over: it finds the count
of failures at two, not one, and asks nothing; the second wait asks. A
failure arms a wait, a vote's back-fill completes, and the wait is over:
it finds the poll complete. And a room's polls are dropped and kept
again while a back-fill or a wait of the old watch is still out: the new
watch starts at number 0 with no failure, so the old back-fill's end or
the old wait could be taken for the new one's. The core cannot tell the
two watches apart; the actor must stop a dropped watch's back-fills and
timers, or drop their reports (**Not proved**, below).

*Superseded in part on 2026-12-12* by the owner's answer to Q179
([D80](architecture.md#decision-records); ledger entry "Poll tally (a
back-fill asked for again when sync comes back)"; PL-26 to PL-28,
specified and proved that day): the four moments stand, and the watch is
stepped at two more, so "not when sync resumes" no longer holds.

- `returned`, once for each poll the actor keeps a watch of, each time
  the account's sync state changes and `sync_returned` answers `true`
  for the state it reported before and the one it reports now, with a
  seed it draws then from the operating system for this one call. Where
  the answer is a wait, the actor arms one timer for its seconds. The
  step changes nothing in the watch.
- `back_due` when that timer fires, with the number the wait named and
  the account's sync state at that moment. Where it answers `true`, the
  actor starts one back-fill under the number `run` now gives.

So a back-fill goes out again on a failure's wait, at most five times;
on a return's wait, at most once for each return; or on a vote. A
back-fill that a return's wait asked for is a back-fill like any other:
its failure counts, and gives a failure's wait while the count is at
most five. Nothing resets the count. Three more runs were walked through
the rule before it was frozen. A failure arms a wait of at least 30
seconds, sync comes back and arms a wait of at most 30, and the return's
wait is over first: it asks, the watch moves to the next number, and the
failure's wait finds a back-fill running, or, if that one failed too,
another count, and asks nothing. The other way round, the failure's wait
asks first and the return's wait finds another number, also once that
back-fill has failed: one return asks for at most one back-fill, and
never for one beside a retry's. Sync comes back and drops again before
the return's wait is over: the wait finds sync not running and asks
nothing, so no request goes out to a server that cannot be reached, and
the next return gives a new wait. And a poll whose five retries are
spent stands failed through a long outage: each return asks once, and a
failure of that back-fill gives no wait, so between two returns nothing
but a vote asks.

**Properties.**

- PL-1. Who may end a poll. A user may end a poll exactly when the user
  is its creator or may redact other users' events. `may_end` says so
  for the panel's `End` action, and `tally` ignores every other end
  event.
- PL-2. The first valid end closes the poll. The poll is open while no
  end event is valid, and otherwise closed at the earliest timestamp
  among the valid ones, whatever their order.
- PL-3. In time. While the poll is open every response is in time; once
  it closed, exactly those with a timestamp at or before the closing
  one. Only a response in time decides a vote.
- PL-4. The latest response decides. Of one user's responses in time,
  the one with the latest timestamp decides the user's vote, and of two
  with the same timestamp the one given first. It decides also when it
  is spoiled or empty: the user then has no vote, and an earlier
  response does not count in its place. At most one response of a user
  decides, and every user with a response in time has one that does.
- PL-5. An unknown answer spoils the vote. A response one of whose
  selections, anywhere in its list, names no answer of the poll has an
  empty ballot. No ballot names an answer the poll does not have.
- PL-6. At most `max_selections`. The ballot of a response that is not
  spoiled is its first `max_selections` selections, so no user counts
  for more answers than that. With `max_selections` at 0 every ballot is
  empty.
- PL-7. One vote a user and answer. A user is in an answer's list
  exactly when the response that decides the user's vote names the
  answer on its ballot, and no user is in a list twice, also when the
  response names the answer twice. An answer the poll does not have gets
  no vote.
- PL-8. Counts never exceed the voters. A user is a voter exactly when
  the deciding response's ballot is not empty, no user is a voter twice,
  every user in an answer's list is a voter, and so no answer's count is
  above the number of voters, which is at most the number of responses.
- PL-9. A late response changes nothing. A response sent after the poll
  closed leaves every answer's list and the voters as they are without
  it.
- PL-10. The first 20 answers. A poll has the answers its start event
  lists, in their order, up to the twentieth; a selection of a later one
  is a selection of an unknown answer.
- PL-11. Undisclosed results wait for the end. `results_visible` holds
  for a closed poll whatever its kind, and for an open one only when it
  is disclosed. A kind kyubi does not know counts as undisclosed.
- PL-12. Determinism and totality. The five functions, `vote_ballot`
  since 2026-12-06 and the steps of `BackfillWatch` since 2026-12-07,
  have no precondition, never panic, and their answers depend only on
  their arguments, for a step the watch included.
- PL-13. The ballot an account holds (added 2026-12-05, with PL-14 to
  PL-17). `next_ballot` reads it from `counted`: the entries that name
  an answer of the poll, each once, in their order, up to
  `max_selections`. It holds answers of the poll alone, and while it is
  not full it holds every counted entry that names one. A list that is a
  ballot already, as the tally gives it, is held as it is.
- PL-14. Toggling takes an answer out or puts it in. An answer the
  account holds is taken out, and every other answer stays. An answer it
  does not hold is put in: in a poll of one selection it replaces the
  ballot, and in any other it is added to the answers held.
- PL-15. When no ballot is sent. `next_ballot` refuses with `Closed` for
  a closed poll, with `UnknownAnswer` for an answer the poll does not
  have, and with `Full` for an answer the account does not hold when its
  ballot already holds `max_selections` answers and the poll allows more
  than one. A poll that allows none takes no answer.
- PL-16. The tally counts a ballot as it is sent. The ballot names
  answers of the poll alone, each once, and at most `max_selections` of
  them, so it is not spoiled (PL-5) and nothing is cut from it (PL-6).
  It may be empty, which takes the account's vote back.
- PL-17. A poll that can be sent. `check_poll_draft` answers `Ok`
  exactly when the question is not blank, there are 1 to 20 answers,
  none of them blank, and `max_selections` is from 1 to the number of
  answers; otherwise it gives the first failing condition, in the order
  of `DraftFault`'s variants. Such a poll has every answer it lists
  (PL-10). A text is blank when it is empty or holds nothing but spaces,
  tabs, line feeds and carriage returns.
- PL-18. No vote before the back-fill ended, or after it failed (added
  2026-12-06 with PL-19, [D67](architecture.md#decision-records)).
  `vote_ballot` refuses with `Loading` while the poll's related events
  are still being back-filled and with `Incomplete` after the back-fill
  failed, whatever the events held, the responses queued and the answer
  are: an earlier answer of the account may be missing from what it
  holds, and a ballot computed without it would take that answer back
  unseen. A ballot is sent only after a complete back-fill. The refusals
  come in the order of `VoteRefusal`'s variants, the toggle's own
  (PL-15) last.
- PL-19. The ballot a vote starts from. After a complete back-fill the
  ballot sent is `next_ballot`'s (PL-13 to PL-16), for the poll as the
  events held close it, over the ballot the vote starts from. Where a
  response of the account's own is still on its way, that is the
  selections of the one queued last, whatever the tally counts. Where
  none is, it is the answers the tally counts the account for: exactly
  the poll's answers whose list of votes holds the account, in the
  poll's order. A ballot `next_ballot` gave is held as it is when the
  next vote starts from it, so a second toggle before the first one's
  echo keeps the first one's answers: one that takes an answer out
  leaves every other answer of the queued ballot, and one that puts an
  answer in, in a poll of more than one selection with room left, keeps
  them all beside the new one.
- PL-20. One back-fill at a time (added 2026-12-07 with PL-21 to PL-25,
  and proved by the verus-prover the same day). A `BackfillWatch` asks
  for a back-fill only from a failed one: never while one is running,
  and never once the poll is complete, which no step leaves. Each
  back-fill it asks for gets the next number, and the end of a back-fill
  is taken only while one is running and only under that back-fill's
  number; any other end changes nothing. An end that brought every page
  completes the poll, and one that did not leaves it failed.
- PL-21. A failure waits, longer each time. The end of a back-fill gives
  a wait exactly when it is taken as a failure and the poll's failures,
  this one included, are at most five (`BACKFILL_RETRIES`). The wait
  after the first failure is at least 30 seconds
  (`BACKFILL_FIRST_WAIT_SECS`), and the least doubles with each failure:
  30, 60, 120, 240 and 480 seconds. Each wait is at most twice its
  least, and is `delay_in` of the seed between the two (TM-9), so the
  seed picks the second and two accounts with different seeds seldom
  wait the same time ([D11](architecture.md#decision-records)). A wait
  carries the failure it was given for.
- PL-22. A wait that was overtaken asks nothing. When a wait is over,
  `due` asks for a back-fill exactly when the poll's back-fill stands
  failed at the very failure the wait was given for. The count of
  failures never goes down and every failure that a retry follows raises
  it, so a wait asks nothing once a later back-fill failed, is running
  or completed the poll, and the same wait does not ask twice.
- PL-23. A vote asks at once. `voted` asks for a back-fill exactly when
  the poll's back-fill stands failed, however often it failed, also
  after the last retry. A vote on a poll that is loading or complete
  asks for nothing.
- PL-24. How often. Over any run of steps from a poll's first back-fill,
  in any order and with any numbers, the back-fills asked for by a wait
  are at most five. Every other back-fill after the first was asked for
  by a vote of the user's. *Superseded in part on 2026-12-12 by PL-28*
  ([D80](architecture.md#decision-records)): the five stand for the
  waits a failure gives, and a back-fill is also asked for by a return's
  wait, so "every other" now reads "by a vote or by a return's wait".
  What PL-24 says of the four steps it names stands as proved.
- PL-25. What a vote finds. `standing` is what `vote_ballot` takes for
  the back-fill (PL-18): loading from the moment a back-fill is asked
  for until its end is taken, complete after an end that brought every
  page and from then on, and failed otherwise. So a vote is refused as
  `Loading` while a retry runs and as `Incomplete` between a failure and
  the next retry and after the last one, and a ballot is sent once a
  back-fill has completed.
- PL-26. A return gives a wait (added 2026-12-12 with PL-27 and PL-28
  for the owner's answer to Q179,
  [D80](architecture.md#decision-records); proved 2026-12-12).
  `sync_returned` answers whether a change of the account's sync state
  is sync coming back after it was offline: exactly when sync runs now
  and had stopped on a network error. A first start, sync running again
  after another error, a rejected token and a shutdown are no return.
  `returned` then gives a poll a wait exactly when the poll is not
  complete, whether its back-fill stands failed or is running and
  whatever its count of failures. The wait is at most 30 seconds
  (`BACKFILL_FIRST_WAIT_SECS`), `delay_in` of the seed from none to that
  (TM-9), so the seed picks the second and two accounts that come back
  together seldom ask together
  ([D11](architecture.md#decision-records)). It carries the number of
  the back-fill asked for last. The step leaves the watch as it was.
- PL-27. A return's wait asks once. When the wait is over, `back_due`
  asks for a back-fill exactly when the poll's back-fill stands failed,
  no back-fill was asked for since the wait was given (the watch is
  still at the number the wait carries), and the account's sync is
  running. Every ask moves the watch to the next number and no step
  brings a number back, so a wait that a retry, a vote or another
  return's wait has overtaken asks nothing, and the same wait does not
  ask twice. A wait that is over while a back-fill is running, for a
  complete poll, or while sync is not running asks nothing. An ask
  starts one back-fill under the next number (PL-20) and leaves the
  count of failures as it was.
- PL-28. How often, with returns. Over any run of steps from a poll's
  first back-fill, a return's wait among them, in any order and with any
  numbers, the back-fills asked for by a failure's wait are at most
  five, and the count of failures is at most six. Two returns' waits
  that asked found the watch at two different numbers, the later the
  greater: of all the waits given under one number, which are those of
  the returns between two asks, at most one asks. So the returns' waits
  ask at most once for each return, and every other back-fill after the
  first was asked for by a failure's wait or by a vote. A return's wait
  asks only from a failed back-fill and leaves one running.

Where MSC3381 leaves a choice, these readings were made on 2026-12-05,
for the owner to confirm. A toggle at a full ballot is refused, and the
ballot stays as it is; in a poll of one selection the new answer
replaces the old one, as a radio button does, since there a second
answer can only mean a change of mind. The MSC bounds `max_selections`
from below alone; the draft check also refuses a number above the number
of answers, which no ballot could use. It refuses a blank question and a
blank answer, which the MSC's "required" does not spell out. Blank is
decided over the UTF-8 bytes, so a text of other Unicode spaces alone is
not blank.

Readings made on 2026-12-06 (run F8) where D67 leaves a choice, for the
owner to confirm. Of several responses of the account's own that are on
their way, the one queued last is the ballot the vote starts from: each
response carries a whole ballot, and the server will date the last one
latest. A queued response is believed over the tally also when a
response of the account from another device arrived meanwhile, which the
next toggle then overwrites; D67 accepts that for the time a response is
on its way. A poll the actor keeps nothing for is reported as still
loading. A vote is refused for a poll whose back-fill failed until the
actor loads the poll's related events again; when it does is PL-20 to
PL-25 since 2026-12-07.

Readings made on 2026-12-07 for the retry rule, which the design leaves
entirely open ("by a rule the core gives (when, how often)",
[TODO.md](../TODO.md)); the owner decides them under
[Q179](open-questions.md#for-the-user):

- A failed back-fill is asked for again by itself, five times at most,
  after waits that double from 30 seconds, each lengthened by up to as
  much again by a seed. The five least waits add up to fifteen and a
  half minutes and the longest to thirty-one. After that only a vote
  asks.
- The numbers are the core's constants, not settings.
- A vote on a failed poll asks at once and is itself still refused; the
  user votes again once the poll has loaded. The core does not hold the
  vote back and send it later.
- A retry is a whole back-fill: the watch does not know pages. Whether
  the actor starts again from the first page or from the page that
  failed is the actor's.
- A failure is a failure whatever its cause: the watch does not read the
  error, so a poll the server refuses for good is asked for five times
  like one the network dropped.
- Nothing but a wait or a vote asks: not the account's sync coming back,
  and not the poll's row being drawn again. (*Superseded on 2026-12-12*
  by the owner's answer: sync coming back asks too, PL-26 to PL-28. A
  row being drawn again still asks nothing.)
- The count of failures is not reset by a vote, and a complete poll is
  never asked for again. A watch asks for nothing more once its
  back-fill's number reaches the largest a `u64` counts, which no
  session reaches.

Each of the three rules of 2026-12-12 is stated a second time, in
another form (D77). PL-26: `sync_returned`'s and `returned`'s contracts
give the rule in literal terms beside the specification functions, and
`lemma_pl26_a_return_gives_a_wait` gives nine changes of the sync state
in values and the wait as the seed's remainder modulo 31. PL-27:
`back_due`'s contract gives the rule over the watch's own fields, and
`lemma_pl27_a_return_wait_asks_once` relates it to every step: no step
lowers the number, a step that asked overtakes every wait given before
it, the same wait does not ask twice, and the four earlier steps are as
PL-20 to PL-24 have them. PL-28 is
`lemma_pl28_five_retries_and_one_a_return` over runs of steps, with the
bound of PL-24 stated again for runs that hold a return's wait. The
mutants planned for the independent pass (D84): a return after another
error, or at a first start, counts; a complete poll gets a wait; the
wait is `delay_in` between 30 and 60, or carries the count of failures
and not the number; `back_due` asks without reading the number, asks
while a back-fill is running, asks while sync is not running, or resets
the count of failures; `returned` asks at once and gives no wait.

Readings made on 2026-12-12 where the answer to Q179 leaves a choice,
for the owner to confirm ([Q286](open-questions.md#for-the-user)):

- "After it was offline" is sync running again after it stopped on a
  network error (`SyncPhase::Offline`). Sync running again after another
  error asks for the server's facts again (GT-13) and does not ask for a
  poll's back-fill: such an error says nothing of the network.
- "The same per-account jitter" is a seeded wait of the same width as
  the first retry's lengthening: between none and 30 seconds, by a seed
  drawn for that poll and that return alone. There is no least wait,
  since the server has just answered. The answer names no number.
- The wait is given to every poll that is not complete, a poll whose
  back-fill is running included: if that back-fill fails before the wait
  is over, the wait asks for it again. A wait that is over while the
  back-fill still runs asks nothing.
- A back-fill a return asked for counts as a failure when it fails, like
  any other, and a return does not reset the count: a poll that has
  spent its five retries is asked for once a return and no more.
- A return's wait that is over while sync is not running is spent, and
  is not kept for later: the next return gives a new one.
- One return gives one wait a poll, so a room of many failed polls sends
  as many requests within the 30 seconds, each at its own second. The
  core does not spread them further or cap them.

**Not proved.** That the module feeds every end event and response that
relates to the poll, each once, and none that was redacted (MSC3381: a
redacted response reverts the vote to the one before it); that it feeds
them in timeline order, on which the result depends only where two
responses of one user share a timestamp; that an interned key names the
user or the answer it stands for, and that an unknown selection gets a
key no answer has; that `can_redact` is the room's redaction power check
for the sender, creators of a version 12 room included; that the
timestamps are the events' `origin_server_ts`, which the sending server
chooses; that responses the account cannot decrypt are missing from the
tally, which the MSC asks clients to tell the user; that the view shows
results only when `results_visible` says so, and offers no vote on a
closed poll. Two answers the start event lists under one ID have one key
and so the same list. matrix-sdk tallies the unstable polls it
aggregates with ruma's function, not this one; PL-4's and PL-5's
readings are chosen so that the two agree, except on a timestamp of 0.
For `vote_ballot` (asked by the account actor's vote path since
2026-12-06, `kyubi_matrix::account::poll_start::ballot`; that the ballot
a vote starts from is the tally's count for the account, and that the
poll counts as closed exactly when the tally closes it, are proved since
then, where the shell computed both before): that the events given are
those the actor holds for the poll, and the back-fill's state what its
aggregator recorded; that `queued` holds exactly the account's own
responses that are not among the events held. The actor notes each
response when the room's send queue takes it, under the queue's
transaction ID, and notes too, when it starts to watch the room's queue,
each response the queue still holds, from this run or an earlier one of
kyubi (since 2026-12-07). When the queue reports that the server took
it, the note gains the event's ID, and it is dropped once an event is
among those held that is that event or carries the note's transaction in
its `unsigned` part, which the server adds for the device that sent it;
it is dropped too when the queue reports the response cancelled. A
report that comes before the note it is for, the two running on
different tasks, is kept, up to 64 a room, for the note to find, and a
report that the server took a response, missed because the queue's
broadcast lagged, leaves the note to the echo's transaction. A
cancellation missed that way has no echo and leaves its note until the
room's polls are dropped ([TODO.md](../TODO.md)): no code of kyubi's
cancels a queued poll response (none holds the queue's send handle, and
a response is no timeline item a user could cancel), and matrix-sdk 0.20
cancels a queued event by itself only for a reaction the server already
has. A response the queue could not send stays in the queue and stays
noted. That a homeserver puts the transaction in the echo's `unsigned`
part is the server's: the client-server spec's `transaction_id` of
unsigned data, "the client-supplied transaction ID, if the client being
given the event is the same one which sent it" (r0.6.1's text, read from
a search snippet on 2026-12-07, not from the current spec's page), and
matrix-sdk-ui 0.20 matches its own local echoes by it. tuwunel v2.1.0
sent it to the sending token over `/v3/sync` and simplified sliding sync
in a curl probe of 2026-12-13, and the T1a polls round checks it on the
account's own responses (not yet run in CI on that date;
[TODO.md](../TODO.md)); a server that did not send it would leave a note
whose report was missed until the room's polls are dropped. Also: that
the response sent carries exactly the ballot, with each key turned back
into its answer's ID; that another response of the account, sent from
another device before this one arrives, is not overwritten unseen. For
`check_poll_draft`: that the account actor asks it before every poll
start it builds, which is the one place that builds one
(`kyubi_matrix::account::polls::create`; the mock-server tests
`a_poll_needs_an_answer` and `a_draft_the_core_refuses_is_not_sent`
exercise it), and passes the question, the answers and the number as
they are sent. For the back-fill watch (called by the account actor's
aggregator and vote path since 2026-12-07,
`kyubi_matrix::account::polls`): that the actor steps it at the four
moments above and at no other, hands `ended` the number the back-fill
was started under, arms one timer for each wait and none otherwise, and
starts one back-fill for each step that asks; that a seed is a fresh
draw from the operating system for each failure, shared with no other
account or poll (D11), which is tested and not verified, as for every
delay of component 11, and that where the operating system gives none
the actor arms no timer, so that only a vote asks again (a choice of the
shell's, logged as `account.poll_backfill_unseeded`); that a dropped
watch's back-fills and timers are stopped or their reports dropped, so
that none reaches a later watch of the same poll (the actor does both:
each watch carries a tag no other watch of the account had, every
back-fill and timer carries its watch's tag and a report under another
tag is dropped, and dropping a room's polls stops its back-fills and
timers); that the timer waits the seconds it was given; and what a
back-fill asks of the homeserver, which is matrix-sdk's own request with
its own retries. For PL-26 to PL-28 (nothing calls them yet): that the
actor asks `sync_returned` at every change of the account's sync state
with the state it reported before and the one it reports now, as it asks
`refresh_due`; that on `true` it steps `returned` once for each watch it
keeps, with a fresh seed for each, and arms one timer for each wait and
none otherwise, and none where the operating system gives no seed; that
it hands `back_due` the number the wait carried and the sync state at
the moment the timer fires, and starts one back-fill for each step that
asks; and that a dropped watch's return timers are stopped or their
reports dropped like its other timers, since the core cannot tell a
later watch of the same poll from the one the wait was given to.

**Effort.** Measured, not estimated: the ledger entry gives it.

### 27. Thread rules

**Purpose.** Which threads count for the unread badges, when a thread
reply notifies, and which threads kyubi treats as subscribed where the
server offers no thread subscriptions are decisions over counts and
flags ([features-and-mscs.md](features-and-mscs.md#threads)), so they
are core decisions under D15, in `kyubi-core::thread_rules`. Specified
and verified 2026-12-03 for milestone M6 (ledger entry "Thread rules");
no shell code calls it yet. The fallback of TH-2 was widened to mentions
on the owner's decision of the same day, which also confirmed TH-8 as
written (ledger entry "Thread rules, the fallback counts mentions").

The subscription rules are MSC4306's, read on 2026-12-03 from
[the proposal's text](https://github.com/matrix-org/matrix-spec-proposals/blob/rei/msc_thread_subscriptions/proposals/4306-thread-subscriptions.md)
on its branch `rei/msc_thread_subscriptions`: "The default state is
unsubscribed"; "Messages in unsubscribed threads should not count as
activity at all", with the exception that a mention "should generate a
notification as usual"; and "Messages in subscribed threads should
always count as a notification". Where the account uses thread
subscriptions, matrix-sdk 0.20 itself subscribes automatically, after
the user sends in a thread and when a thread event mentions the user
(`event_cache/tasks.rs`, read in the cargo registry the same day), and
the server decides whether an automatic subscription comes too late
after an unsubscription. So the core takes the server's answer as it is
and decides nothing about subscribing.

*Sketch (as verified):*

```rust
pub struct UnreadCounts { pub messages: u64, pub notifications: u64, pub mentions: u64 }
pub enum Subscription { Unavailable, Unknown, Unsubscribed, Subscribed }
pub enum ThreadNotify { Subscribed, All, Mentions }
pub struct ThreadFacts { pub subscription: Subscription, pub participated: bool,
                         pub mentioned: bool, pub counts: UnreadCounts }
pub enum ThreadMark { None, Quiet, Unread, Mention }
pub struct ThreadBadge { pub mark: ThreadMark, pub count: u64, pub mentions: u64 }
pub struct RoomBadge { pub unread: bool, pub count: u64, pub mentions: u64 }
pub enum ThreadFilter { All, Mine }

pub fn treated_as_subscribed(subscription: Subscription, participated: bool, mentioned: bool)
    -> (subscribed: bool);
pub fn thread_badge(thread: ThreadFacts) -> (badge: ThreadBadge);
pub fn room_badge(main: UnreadCounts, threads: &[ThreadFacts]) -> (badge: RoomBadge);
pub fn reply_notifies(mode: ThreadNotify, subscription: Subscription, push_notify: bool,
                      mention: bool) -> (notifies: bool);
pub fn listed(filter: ThreadFilter, subscription: Subscription, participated: bool,
              mentioned: bool) -> (shown: bool);
pub fn subscription_offered(subscription: Subscription) -> (offered: bool);
pub enum UnreadMove { Next, Prev }
pub fn next_unread(marks: &[ThreadMark], current: Option<usize>, step: UnreadMove)
    -> (r: Option<usize>)
    ensures r matches Some(i) ==> spec_nearest_unread(marks@, current, step, i as int),
            r is None <==> forall|j: int| !spec_unread_target(marks@, current, j);
```

`UnreadCounts` are the three per-thread counts matrix-sdk's event cache
keeps (MSC3773), and the same three for the room's main timeline: unread
messages, unread events the push rules notify for, and unread events
they highlight, which are the mentions. `Subscription` is `Unavailable`
where the account does not use thread subscriptions, because its server
does not advertise `org.matrix.msc4306` or `threads.subscriptions` is
off; otherwise it is the server's answer for the thread, or `Unknown`
while that is not loaded. `participated` says whether the user started
the thread or replied in it. `mentioned` says whether someone mentioned
the user in the thread at any time: a mention the user has read counts
as much as an unread one. `ThreadNotify` is the resolved
`threads.notify` of the room. `push_notify` and `mention` say whether
the push rules notify for a reply and whether they highlight it.

**Properties.**

- TH-1. The server's answer decides. Where the account uses thread
  subscriptions, a thread is treated as subscribed exactly when the
  server says the account is subscribed, whatever the user did in the
  thread. A thread whose answer is not known yet is not subscribed.
- TH-2. The fallback. Where the account does not use them, a thread is
  treated as subscribed exactly when the user started or replied in it,
  or someone mentioned the user in it, at any time and not only in an
  unread event. This is kyubi's own reckoning, "for local badges only":
  it counts for the badges (TH-3 to TH-7) and the thread list (TH-10),
  never for notifications (TH-8), and nothing is sent to the server. The
  owner decided on 2026-12-03 that a mention counts, as it does where
  the server offers subscriptions and the SDK subscribes on one.
- TH-3. A subscribed thread counts in full. A thread treated as
  subscribed adds its notifications to its room's count, and never less
  than its mentions.
- TH-4. Mentions always count. Any other thread adds its mentions and
  nothing else, so a mention counts in every thread, and a thread that
  is not treated as subscribed and holds no mention adds nothing.
- TH-5. Marks. A thread's mark is `Mention` exactly when it holds an
  unread mention and none exactly when nothing in it is unread.
  Otherwise it is `Unread` for a thread treated as subscribed and
  `Quiet` for one that is not, and a `Quiet` thread adds nothing to any
  count.
- TH-6. The room's sums. The room's count is the main timeline's
  notifications, and never less than its mentions, plus what each thread
  adds by TH-3 and TH-4. Its mentions are the main timeline's plus every
  thread's. The count is never below the mentions. A sum too large for a
  `u64` is held as the largest one, never wrapped.
- TH-7. Activity. The room is unread exactly when the main timeline has
  something unread or a thread's mark is `Unread` or `Mention`, and a
  room with a count is unread. A thread that is not treated as
  subscribed and holds no mention leaves the room's badge as it is
  without the thread: its messages are no activity of the room.
- TH-8. Followed threads. A reply that mentions nobody notifies only in
  a thread that `threads.notify` follows: every thread under `all`, a
  thread the server says the account is subscribed to under
  `subscribed`, none under `mentions`. A thread that is only treated as
  subscribed by TH-2 is not followed: on a server without thread
  subscriptions the fallback raises badges and never notifications, so a
  reply there notifies only if it mentions the user or `threads.notify`
  is `all` (confirmed by the owner, 2026-12-03).
- TH-9. The rule only narrows. A thread reply notifies only when the
  push rules say so, as NT-1 requires of every notification, and a
  mention the push rules notify for always does. Where the account uses
  thread subscriptions the push rules already hold MSC4306's two rules;
  the rule here then repeats their answer under `subscribed` and narrows
  it under `mentions`.
- TH-10. The list filter. The thread list's `Mine` filter shows exactly
  the threads treated as subscribed (TH-1, TH-2) and the threads the
  user started or replied in: those the server says the account is
  subscribed to, those the user took part in and, where the account does
  not use thread subscriptions, those the user was mentioned in. `All`
  shows every thread.
- TH-11. The toggle. Subscribing and unsubscribing are offered exactly
  where the account uses thread subscriptions.
- TH-12. Determinism and totality. The seven functions have no
  precondition, never panic, and their answers depend only on their
  arguments.
- TH-13. The next unread thread (added 2026-12-04).
  `next_unread(marks, current, step)` takes the marks of the listed
  threads in the list's order, the selected thread's index and a
  direction. It answers the nearest thread in that direction, wrapping
  at the ends of the list, whose mark is `Unread` or `Mention` and that
  is not the selected thread, and `None` exactly when no other thread
  has such a mark. With no thread selected, or a selection the list has
  outgrown, `Next` answers the first such thread and `Prev` the last.
  Two threads are never the same number of steps away, so the nearest is
  one thread. A `Quiet` thread is never a stop (TH-5).

**Not proved.** The SDK's push-rule evaluation and its unread counts,
per thread and for the main timeline, and that the main timeline's
counts leave thread events out; that `participated`, `mentioned` and the
server's answer are reported truthfully and refreshed, and in particular
that `mentioned` is set for a thread that holds an unread mention and
stays set once the mention is read (the SDK keeps a count of unread
mentions only, so the threads module has to remember the rest); that the
shell reports every thread reply to the notification decision as one,
and no other event (the decision itself asks `reply_notifies` for an
event so reported: component 10, NT-9, since 2026-12-04); that the SDK's
automatic subscriptions follow MSC4306, which says a subscription on
sending is a manual one where the SDK sends an automatic one; the
server's ordering of an automatic subscription against an
unsubscription. Under `all` an account that uses thread subscriptions
still gets no notification for a reply in an unsubscribed thread,
because the push rules say none and TH-9 never notifies against them.
For TH-13: that the thread list gives `next_unread` the marks of the
threads it shows, in the order it shows them, each from `thread_badge`,
with the selected thread's place among them, and selects the thread at
the index it answers.

**Effort.** Measured, not estimated: the ledger entry gives it.

### 28. Space hierarchy paging

**Purpose.** A space that several local accounts have joined could be
paged through each of them, and their homeservers could correlate the
requests. Only the space browser's own account pages the hierarchy
([features-and-mscs.md](features-and-mscs.md#spaces), "Hierarchy
pagination and D11"), and which account may page is a core decision
under D15, in `kyubi-core::space`. The answer authorizes an effect, so
it is a capability token ([rule 4](#how-the-shell-uses-the-core)).
Specified and verified 2026-12-03 for milestone M6 (ledger entry "Space
hierarchy paging"). Called since 2026-12-03 by the space browser in
`kyubi-ui` (`workspace/space_browser.rs`, which asks `hierarchy_permit`
and `browse_as`), and the permit is consumed by
`kyubi_matrix::account::spaces::Hierarchies::page`, the one caller of
`SpaceRoomList::paginate`. SH-9 to SH-13 were added on 2026-12-06
(ledger entry "Space hierarchy paging (a browser's rows) and the send
that waits") for what the browser decided about the rows it shows once
subspaces expanded in place: `workspace/space_browser.rs` and
`workspace/space_edit.rs` convert their lists and rows to plain data and
ask. SH-14 and SH-15 were specified on 2026-12-07 (ledger entry "Space
hierarchy paging (the page a selection asks for, and what Open and Join
do)") for the two decisions that run left in the shell: when a move of
the selection asks for the next page, and what `spaces::Open` and
`spaces::Join` do with a child's membership. `browser_select`,
`browser_open` and `browser_join` ask them since 2026-12-07.

*Sketch (as verified):*

```rust
pub struct BrowserContext { pub account: AcctRef, pub space: u64 }
pub struct HierarchyPermit { account: AcctRef, space: u64 }   // token

pub fn hierarchy_permit(panel: Option<BrowserContext>, account: AcctRef, space: u64)
    -> (permit: Option<HierarchyPermit>)
    ensures permit is Some <==> spec_may_page(panel, account, space);
pub fn browse_as(panel: BrowserContext, account: AcctRef) -> (next: BrowserContext);

pub struct ChildLink { pub parent: u64, pub child: u64, pub listed_by: AcctRef }
pub fn descendant_permit(panel: Option<BrowserContext>, account: AcctRef, space: u64,
                         chain: &[ChildLink]) -> (permit: Option<HierarchyPermit>)
    ensures permit is Some <==> spec_may_page_descendant(panel, account, space, chain@);
pub struct JoinedRooms { pub account: AcctRef, pub rooms: Vec<u64> }
pub fn joined_by(accounts: &[JoinedRooms], room: u64) -> (joined: Vec<AcctRef>)
    ensures joined@ == spec_joined_by(accounts@, room);

pub enum PreviewSource { Store, Summary }
pub fn preview_source(membership: Option<Membership>) -> (source: PreviewSource)
    ensures source is Store <==> spec_previews_from_store(membership);

// Added 2026-12-06 (SH-9 to SH-13): what a browser does with its rows.
pub enum ListPaging { Idle { end: bool }, Loading, Failed }
pub fn may_ask_page(paging: ListPaging) -> (asks: bool);
pub struct ShownRow { pub list: Option<u64>, pub room: u64 }
pub enum HeldBy { Nothing, Own, Expansion(u64) }
pub fn list_holding(rows: &[ShownRow], room: u64) -> (held: HeldBy)
    ensures held == spec_list_holding(rows@, room);
pub struct Expanded { pub number: u64, pub parent: Option<u64> }
pub struct CollapseTarget { pub number: u64, pub selects_parent: bool }
pub fn collapse_target(own: Option<u64>, list: Option<u64>) -> (target: Option<CollapseTarget>);
pub fn dropped_with(expanded: &[Expanded], target: u64) -> (dropped: Vec<u64>)
    ensures dropped@ == spec_dropped(expanded@, target, expanded@.len());
pub fn may_remove(list: Option<u64>) -> (may: bool) ensures may <==> list is None;
pub enum ExpandAnswer { Expand, AlreadyShown, NotASpace }
pub fn expand_answer(is_space: bool, expanded: bool) -> (answer: ExpandAnswer);

// Specified 2026-12-07 (SH-14, SH-15).
pub fn select_asks_page(selection: usize, shown: usize) -> (asks: bool)
    ensures asks <==> selection + 1 >= shown;
pub struct SelectedChild { pub is_space: bool, pub membership: Option<Membership> }
pub enum OpenAnswer { NothingSelected, Browser, Timeline, AskJoin }
pub fn open_answer(selected: Option<SelectedChild>) -> (answer: OpenAnswer)
    ensures answer == spec_open_answer(selected);
pub enum JoinAnswer { NothingSelected, AlreadyJoined, AskJoin }
pub fn join_answer(selected: Option<SelectedChild>) -> (answer: JoinAnswer)
    ensures answer == spec_join_answer(selected);
```

A `ChildLink` is one step of the chain a browser holds from its own
space down to a subspace it shows in place: a space, a child that a page
of that space's hierarchy listed, and the account the page was loaded
through. A `JoinedRooms` is one local account with the rooms and spaces
it has joined, as the shell's cross-account room identities, which are
the same for one room whichever account sees it; the list is the
profile's accounts in registry order.

`panel` is the context of the space browser panel that asks for a page:
its account, as the layout interns it, and its space, as the shell's
interned key. It is `None` for a panel that is no space browser or names
no single account.

A browser shows the children of its own space and, under each subspace
it shows in place, that subspace's children. Each such list is paged
under a number of its own. A list is named by `None` for the browser's
own space and by its number otherwise. An `Expanded` is a subspace shown
in place: the number of its list, and the list that holds its row. A
`ShownRow` is a row with the list that holds it and its room, as the
browsing account's interned key. The expansions are given in the order
they were made, so each stands after the one whose list holds its row.

**Properties.**

- SH-1. Only the panel's account. A `HierarchyPermit` is issued exactly
  when the panel's context is the asking account and the asked space,
  and it names them. Another account that has joined the space gets
  none.
- SH-2. One account a panel. Whatever the panel's context, at most one
  account can get a permit for it, and for one space only; a panel
  without a space-browser context gets none.
- SH-3. Browse as. `browse_as` keeps the panel's space and sets its
  account to the chosen one. From then on the chosen account may page
  for the panel and no other may.
- SH-4. Token, totality and determinism. `HierarchyPermit` has private
  fields, no public constructor other than `hierarchy_permit` and
  `descendant_permit` and no `Clone`, and is taken by value by the
  paging call. (Unforgeability is Rust privacy, as for KS-26.) Its two
  fields are any account and any space, so it has no type invariant to
  state. The four functions have no precondition, never panic, and their
  answers depend only on their arguments.
- SH-5. A descendant is paged over the panel's own chain (added
  2026-12-04, as are SH-6 and SH-7). `descendant_permit` issues a permit
  for `space` exactly when the panel's context is the asking account and
  the chain leads from the panel's space to `space`: an empty chain when
  `space` is the panel's own (SH-1's answer); otherwise the first link
  starts at the panel's space, each link's child is the next link's
  parent, the last link ends at `space`, and every link was listed by a
  page loaded through that account. The permit names that account and
  `space`.
- SH-6. One account for the whole tree. Whatever the panel's context,
  and whichever spaces and chains are asked about, at most one account
  gets a permit for the panel from either function. A chain with a link
  that another account's page listed grants none, and a panel without a
  space-browser context gets none. So one panel never pages any part of
  a tree through two accounts ([D11](architecture.md#decision-records)).
- SH-7. The accounts that joined. `joined_by(accounts, room)` names
  exactly the accounts whose joined set holds `room`, once for each
  entry, in the order the entries were given: the answer for the first
  `k` entries is the start of the answer for all of them. It reads the
  lists alone.
- SH-8. The preview's source (added 2026-12-05). `preview_source` takes
  the account's membership of a space's child, by the names of
  matrix-sdk's `RoomState` (the `Membership` of component 14), or none
  for a room the account's client does not hold. The preview is read
  from the account's own store exactly when the account has joined the
  room or is banned from it, and then nothing is requested. For every
  other room the summary is asked of the account's homeserver. So a room
  the account has joined is never asked about. The two memberships are
  those for which matrix-sdk's own `Client::get_room_preview` answers
  from its store (0.20.0, `client/mod.rs`, read 2026-12-05); for any
  other it asks the server, by more paths than the browser uses.
- SH-9. A page is asked only of a list that has more and is not loading
  (added 2026-12-06, as are SH-10 to SH-13). `may_ask_page` takes where
  a list's paging stands. While a page of the list is being loaded none
  is asked, so one list never has two pages on their way; a list at its
  end is not asked again; a list whose last page failed may be asked
  again. Which account may load the page is the permit's matter (SH-1,
  SH-5). Each function of SH-9 to SH-13 has no precondition, never
  panics, and answers from its arguments alone.
- SH-10. A join goes through the list that holds the room.
  `list_holding` gives the list of the first row shown that names the
  room: the browser's own or an expansion's. The actor joins over the
  servers that list's page named. Where no row names the room the answer
  is nothing, and nothing is joined.
- SH-11. Collapsing drops what is under the target, and nothing else.
  `collapse_target` says what `Collapse` on a row drops: an expanded
  subspace collapses itself and the selection stays on its row; any
  other row shown in place collapses the expansion that lists it, and
  the selection moves to that expansion's row; a row of the browser's
  own list that is not expanded collapses nothing. `dropped_with` names
  the expansions that go with the target: the target where it is listed,
  and every expansion whose row stands in the list of one dropped before
  it. Every expansion it names is the target or stands in the list of
  one dropped before it, so an expansion that is not under the target
  stays.
- SH-12. Only a row of the browser's own list is removed from its space.
  `may_remove` refuses a row shown in place: it is a child of a
  subspace, and the edit the browser offers names the browser's own
  space (RL-15).
- SH-13. Only a subspace expands, and only once. `expand_answer` expands
  a subspace that is not shown in place, leaves one that is as it is,
  and expands nothing for a row that is no space.
- SH-14. The last row asks for a page (specified 2026-12-07, as is
  SH-15). `select_asks_page` takes where the selection rests after a
  move, counted from zero over the rows shown, and how many rows the
  browser shows, the rows of its expansions included. It asks for a page
  exactly when no row shown stands after the selection: on the last row,
  at any place beyond it, and wherever the selection is in a browser
  that shows no row. While a row stands after the selection nothing is
  asked, and a selection that asks still asks from any later place. The
  page asked for is the next one of the browser's own list, also when
  the last row stands in a subspace's list. Whether that list is asked
  at all stays SH-9's answer and which account may load the page the
  permit's (SH-1), so reaching the last row asks nothing of a list that
  is loading or at its end. The numbers are compared without overflow.
  Each function of SH-14 and SH-15 has no precondition, never panics,
  and answers from its arguments alone.
- SH-15. What `Open` and `Join` do with the selected row. Both take the
  row the selection rests on, or none: whether its room is a space, and
  the browsing account's membership of it by the names of SH-8, or none
  for a room the account's client does not hold. Without a row both do
  nothing. `open_answer` gives a subspace a space browser of its own,
  whatever the membership; a room its timeline exactly when the account
  has joined it; and every other room the question whether to join it,
  with nothing opened. So no timeline opens for a room the account has
  not joined. `join_answer` refuses a room or subspace the account has
  joined, so nothing is joined twice, and asks for every other one.
  Neither answer joins anything: the join waits for the user's
  confirmation (`spaces::ConfirmJoin`, SH-10). Where `Open` asks to
  join, `Join` asks too.

Where the design did not speak, this reading was made on 2026-12-05, for
the owner to confirm. A room the account is banned from is previewed
from the account's own store, as a joined one is: the shell chose this
before, and matrix-sdk does the same. RL-17 counts such a room as left
for the navigator's lists. Whether a banned room should be asked of the
server like a room the account left, or not previewed at all, is the
owner's to say.

Readings of 2026-12-06 (run F8), for the owner to confirm; each is what
the shell did, except the last. A list whose page failed is asked again
by the same request that asks any list. A room listed under two lists is
joined through the first row that names it, not the row the user
selected when asked, because the browser keeps the room it asks about
and not its row. Reaching the last row shown asks the browser's own list
for a page, also when that row stands in a subspace's list; a subspace's
own next page is asked by `spaces::LoadMore` on one of its rows. That
trigger is SH-14 since 2026-12-07; the choice of the selected row's list
for `LoadMore` and `Preview` is still read off the selection in the
shell ([TODO.md](../TODO.md)). The change: a join of a room that no row
names any more is refused, where the shell sent it to the browser's own
list, whose actor then failed to find the room.

Readings made on 2026-12-07 with SH-14 and SH-15, for the owner to
confirm; each is what the shell did. A browser that shows no row asks
for a page on any move of the selection, which is how a browser whose
first page failed asks again. A selection beyond the last row, which a
shrinking list can leave for a moment, asks as the last row does. `Open`
gives a subspace a browser of its own even when the account has not
joined the subspace: its hierarchy can be read without joining. `Open`
and `Join` ask to join a room the account is banned from, or has knocked
on, like any other room it has not joined; the homeserver then refuses
or the confirmation says what it joins. An invited room is asked about
the same way, and joining it accepts the invite. `Join` on a joined
subspace is refused like `Join` on a joined room.

**Not proved.** That the space browser, which `kyubi-ui` hosts for the
spaces module and which asks on its behalf, asks for a permit before
every page and reaches `SpaceRoomList::paginate` from nowhere else; that
it pages through the client of the account the permit names; that it
learns of other accounts' membership from their local room lists, with
no request; that it re-targets the panel only on the user's "browse as";
that two panels showing one space through two accounts are not paged at
the same moment, which is the timing schedule's matter (component 11).
For SH-5 to SH-7 (no shell code calls them yet): that the browser builds
a chain only from children its own pages listed, records for each link
the account whose page it was, and drops the chain on "browse as"; that
the identities given to `joined_by` name one room by one value across
accounts and are read from each account's local room list, with no
request, which is what keeps the answer "computed from local data alone"
(the function is pure, so it cannot ask; whether its inputs were
gathered without a request is the shell's); that the accounts are given
in registry order. For SH-8: that the account's actor passes the
membership its client holds, variant by variant; that matrix-sdk answers
`get_room_preview` from its store, with no request, for a joined and a
banned room; and that for `Summary` the actor asks the room summary
endpoint and nothing else. For SH-9 to SH-13: that the browser asks
before every page, join, collapse, remove and expand, and passes its
lists and rows as they are: each list's paging state variant by variant,
the rows in the order shown with the list that holds each, and the
expansions in the order they were made with the list of each one's row.
`dropped_with` reads that order: for expansions given out of it, it
drops those reached through parents listed earlier and no more. That the
actor of the panel's account, asked to page, does not page a list on its
own while one page is on its way is the actor's. For SH-14 and SH-15 (no
shell code calls them yet): that the browser asks `select_asks_page`
after every move of the selection, with the place the selection has
after the move and the number of rows it shows then, and asks SH-9 and
the permit before the page; that it passes the selected row's kind and
the membership the account's actor reported, variant by variant; and
that it carries the answer out as it is: a browser, a timeline or the
join question through the panel's own account, and a refusal in the
status line.

**Effort.** Measured, not estimated: the ledger entry gives it.

### 29. Registry duplicates

**Purpose.** Every linked feature module registers an ID, event types,
action names and renderer keys. Before `kyubi` freezes the registries it
has a `kyubi-core` function find the names registered twice
([features-and-mscs.md](features-and-mscs.md#the-featuremodule-trait)):
"A duplicate is a startup error in debug builds, and a diagnostic plus
'first registered wins' in release builds." Which registration is kept,
which is reported and whether kyubi starts are decisions over the list
of names, so they are core decisions under D15, in
`kyubi-core::registry`. Specified and verified 2026-12-03 for milestone
M6 (ledger entry "Registry duplicates"). Called since 2026-12-03 by
`kyubi_feature_api::registry::Modules::check`, which `kyubi` runs before
the window opens.

*Sketch (as verified):*

```rust
pub enum EventKind { MessageLike, State, RoomAccountData, GlobalAccountData, ToDevice, Ephemeral }
pub enum RendererSlot { Content, EventType, MsgType }
pub enum KeyKind { Module, Event(EventKind), Action, Renderer(RendererSlot), Command, Binding }
pub struct RegistryKey { pub kind: KeyKind, pub name: String, pub context: String }
pub struct Duplicate { pub index: usize, pub first: usize, pub kind: KeyKind }
pub struct RegistryCheck { pub kept: Vec<usize>, pub duplicates: Vec<Duplicate> }
pub enum RegistryOutcome { Clean, FirstWins, Refuse }

pub fn check_registry(keys: &[RegistryKey]) -> (r: RegistryCheck);
pub fn outcome(check: &RegistryCheck, debug_build: bool) -> (o: RegistryOutcome);

// A module's own declaration (`registry::declaration`, RG-9 and RG-10).
pub enum DeclaredClass { Homeserver, OtherHomeserver, ThirdParty, OperatingSystem }
pub enum DeclaredSwitch { None, ModuleFlag, OtherSetting }
pub struct DeclaredEgress { pub class: DeclaredClass, pub transport: Transport,
                            pub switch: DeclaredSwitch }
pub enum Maturity { Spec, Accepted, Experimental }
pub enum FlagMerge { Replace, TightenOnly }
pub struct ModuleDeclaration { pub maturity: Maturity, pub transport: TransportNeeds,
                               pub egress: Vec<DeclaredEgress>, pub flag_default_on: bool,
                               pub flag_merge: FlagMerge }
pub struct DeclarationFaults { /* one flag for each rule a declaration breaks */ }
pub fn check_declaration(declaration: &ModuleDeclaration) -> (faults: DeclarationFaults)
    ensures faults == spec_faults(*declaration);
pub fn sound(faults: DeclarationFaults) -> (r: bool);

// How the check reads a module's flag (RG-12).
pub enum FlagDefault { On, Off, Unread }
pub enum RegisteredMerge { Replace, DeepMerge, Union, TightenOnly }
pub enum FlagRead { Missing, Registered { default: FlagDefault, merge: RegisteredMerge } }
pub struct FlagFields { pub default_on: bool, pub merge: FlagMerge }
pub fn flag_as_read(flag: FlagRead) -> (fields: FlagFields)
    ensures fields == spec_flag_as_read(flag);
```

`keys` lists every registration in registration order: each module's ID,
each name of each of its event types with the type's kind, each action
name, each renderer key with its slot, each slash command's name, and
each default binding with its keystrokes as the name and its key context
as `context`. A key is a kind and a name, and for a binding a context
too; the names are ones kyubi's own code declares. Every registration
but a binding leaves `context` empty, and the check does not read it for
them. The answer gives positions in that list. `debug_build` says
whether the build has debug assertions on.

**Properties.**

- RG-1. Keys. Two registrations have the same key exactly when they name
  the same kind of thing by the same name (and, for two bindings, in the
  same context, RG-11). A module ID, an action name, an event type of
  one kind and a renderer key of one slot never clash with one another,
  and an event type clashes only with the same name of the same kind.
- RG-2. First registered is kept. The kept registrations are exactly the
  first registration of each key, each once, in registration order.
- RG-3. Kept registrations are duplicate-free. No two of them have the
  same key.
- RG-4. Every dropped registration is reported. The report lists exactly
  the registrations that are not the first of their key, each once, in
  registration order. Each names the first registration of its key,
  which is kept, and what the key names.
- RG-5. Partition. Every registration is kept or reported and none is
  both. Nothing is reported exactly when no key is registered twice.
- RG-6. Outcome. With nothing reported the registries are frozen as
  given. With something reported, a debug build refuses to start. A
  release build writes a diagnostic and freezes the kept registrations
  alone, unless RG-7 applies.
- RG-7. A renderer clash is refused in every build. When a reported
  registration is a renderer key, the outcome is a refusal to start, so
  that the order modules register in never changes what a row is drawn
  with.
- RG-8. Determinism and totality. The four functions have no
  precondition, never panic, and their answers depend only on their
  arguments.
- RG-9. The egress declaration (added 2026-12-05, with RG-10, from
  [Egress needs](features-and-mscs.md#egress-needs)).
  `check_declaration` reports a fault for each rule a module's
  `Gate::egress` breaks against its transport: a `ThirdParty` entry that
  names no switch; an entry of another class that names one; a `Udp`
  entry of a module whose transport is `HttpOnly`, which the gate would
  not keep off `tor` and `tor-external` accounts (GT-3); and a module
  whose transport is `Webview` that does not declare both a
  (`ThirdParty`, `Tcp`) and a (`ThirdParty`, `Udp`) entry switched by
  its own flag. So in a declaration with no fault an entry names a
  switch exactly when it reaches a third party.
- RG-10. The flag ([Flag tier](features-and-mscs.md#flag-tier)). A
  module that reaches a third party, or whose transport is not
  `HttpOnly`, must have its flag off by default and tighten-only, and an
  `Experimental` module must have its flag off by default;
  `check_declaration` reports each breach. So a flag that is on by
  default belongs to a module that is not experimental, needs HTTP alone
  and reaches no third party. `sound` holds exactly when no fault of
  RG-9 or RG-10 is reported.
- RG-11. Commands and bindings (added 2026-12-05, an extension of RG-1's
  keys; ledger entry "The timeline's rebuild rule and the registry's
  command and binding keys"). A slash command is a key by its name, and
  clashes with no action, module ID, event type or renderer key of that
  name. Two default bindings are the same key exactly when they have the
  same keystrokes in the same context, both compared as the fragments
  write them, so one keystroke may be bound in two contexts. A duplicate
  of either is kept, reported and handled as RG-2 to RG-6 say of an
  action name: a debug build refuses to start, and a release build keeps
  the first registration.
- RG-12. The flag as read (added 2026-12-05). The startup check fills
  the two flag fields of a `ModuleDeclaration` with `flag_as_read`, from
  what it found of the module's `features.<id>` flag: nothing, or the
  flag's registered default (`true`, `false`, or one that cannot be read
  or is no boolean) and its merge kind, by the names of
  `kyubi-settings`' `MergeKind`. The flag is off by default only when
  its default reads as `false`, and tighten-only only when it is
  registered so. A module with no flag, a default that cannot be read
  and every other merge kind are read as on by default and `replace`.
  Under the reading of no flag a declaration has every fault it has
  under any flag the check could have found, so a reading can only add
  faults: a module that reaches a third party, needs more than HTTP or
  is experimental does not start unless it registers a flag whose
  default reads as `false`, and for the first two one that is
  tighten-only.

Where the design's two passages said different things, they were
reconciled on 2026-12-03 as follows. "The FeatureModule trait" gives the
debug and release rule for "module IDs, event-type claims and action
names". "Renderer registry" says of a renderer key held twice that "a
clash is a startup error, found by the same `kyubi-core` duplicate
check", and that kyubi rejects clashes "so that the order modules link
in can never change rendering", which first-registered-wins would not
give. RG-6 and RG-7 keep both passages as written: one check, and a
renderer clash refused in every build. Neither passage says whether an
event type that two modules only read (`EventRole::Hidden`) is a clash;
the check answers for the keys it is given, and which names the shell
passes is listed below. For slash commands the design says "A command
name already taken by the core or another module is a startup error"
([Composer slash commands](features-and-mscs.md#composer-slash-commands)),
with no word on the build, and TODO.md asked that a command or binding
registered twice be "reported like an action". RG-11 follows the second
(2026-12-05): a debug build refuses, which is a startup error where the
clash can be fixed, and a release build keeps the first registration, as
for an action. Whether a release build should refuse a command clash
too, as it refuses a renderer clash, is the owner's to say. For bindings
the design has a test, not a startup rule ("A test loads every compiled
module's fragments into one keymap and fails on a duplicate (context,
keystrokes) pair"); RG-11 gives the startup check the same pair.

**Not proved.** That the shell passes every registration, in the order
the modules registered, and passes the core timeline's own renderers
first, which is what makes "a module may claim a core kind only if no
core renderer exists for it" a case of RG-7; that it registers a
renderer under every name of an event type, stable and unstable, which
is what makes a lookup by event type match both; which event types it
passes, and so whether a type two modules only read is reported; that it
freezes the registries from the kept registrations and carries the
outcome out; that the order `inventory` yields is the same from one
build to the next, on which "first registered" rests. For RG-11: that
the shell passes every module's slash commands and default bindings,
with a binding's context in `context` and nothing there for any other
kind; that two bindings which differ as text but mean the same (another
spelling of a keystroke, `secondary-` against the modifier it resolves
to, two predicates that both match one panel) are found, which this
check does not try (keymap conflict findings are to fold into
[15. Keyboard tools](#15-keyboard-tools)); and that the shell passes the
core's own commands and default bindings, those of the keymap preset in
force, ahead of every module's (since 2026-12-07, `CoreDefaults`), so a
module's clash with one of them is reported against the core's, which
are never dropped. For RG-9 and RG-10 (asked at startup by
`kyubi-feature-api`'s `declaration` module since 2026-12-05): that the
startup check gives each module's `Gate::egress`, transport, maturity
and flag metadata as the module declares them, with `ModuleFlag` exactly
for a switch that is the module's own `features.<id>` key, and refuses
to start on a declaration that is not `sound`; that a module asks for
permits only for entries it declared, which no startup check can see.
For RG-12: that the shell reports `Registered` exactly for a setting the
module registers under its own `features.<id>` key, with the default its
metadata gives and its merge kind by name. `DeepMerge` and `Union` have
no meaning for a boolean flag and are read as `replace`, a reading for
the owner to confirm.

**Effort.** Measured, not estimated: the ledger entry gives it.

### 30. Timeline filter

**Purpose.** kyubi installs a filter of three terms on every timeline
([features-and-mscs.md](features-and-mscs.md#timeline-filter-composition)).
Term 1 is the SDK's `default_event_filter`, a library call the shell's
closure makes. Terms 2 and 3, the claim set and the deny list are core
decisions under D15, in `kyubi-core::timeline`. Specified and verified
2026-12-03 for milestone M6 (ledger entry "Timeline filter"). Called
since 2026-12-03: `kyubi_feature_api::registry::Modules::claim_set` asks
`claim_set` for each open timeline, and the closure in
`kyubi_matrix::account::filter` asks `admits` for each event.

*Sketch (as verified):*

```rust
pub enum EventRole { Item, Aggregation, Hidden }
pub struct EventTypeEntry { pub kind: EventKind, pub name: String, pub role: EventRole,
                            pub module: usize }
pub struct EventFacts { pub kind: EventKind, pub event_type: String }
pub struct ClaimSet { /* private */ }

pub fn claim_set(table: &[EventTypeEntry], active: &[bool]) -> (claims: ClaimSet)
    ensures claims.built_from(table@, active@);
pub fn admits(facts: &EventFacts, claims: &ClaimSet) -> (admitted: bool)
    ensures forall|table, active| claims.built_from(table, active)
        ==> admitted == spec_admits(table, active, facts.kind, facts.event_type@);
pub fn protocol_denied(name: &str) -> (denied: bool);
pub fn protocol_deny_list() -> (list: Vec<&'static str>);

pub enum DiffKind { Append, Clear, PushFront, PushBack, PopFront, PopBack,
                    Insert, Set, Remove, Truncate, Reset }   // eyeball_im::VectorDiff's variants
pub fn refills_first_screen(batch: &[DiffKind]) -> (refill: bool)
    ensures refill == exists|i| 0 <= i < batch@.len() && (batch@[i] is Clear || batch@[i] is Reset);

pub fn rebuild_due(table: &[EventTypeEntry], before: &[bool], after: &[bool]) -> (due: bool)
    ensures due == exists|kind, name| spec_admits(table@, before@, kind, name)
                                   != spec_admits(table@, after@, kind, name);
```

`table` is the modules' event-type tables flattened into one list, one
entry for each name of each type, stable and unstable, in registration
order. `module` is the declaring module's position in `active`, the
resolved gates of the timeline's (account, room): `active[m]` is
`Resolution::active` of module `m` there
([8. Gate evaluation](#8-gate-evaluation)). `claim_set` is computed once
for a timeline, and the filter closure asks `admits` for each event,
with the event's kind and type string as `EventFacts`. `ClaimSet` has
private fields and no constructor other than `claim_set`.

The protocol deny table holds 21 type strings, classified from
ruma-events 0.36.0's table of message-like types (`src/enums.rs`, read
in the cargo registry on 2026-12-03):
`m.key.verification.{ready,start,cancel,accept,key,mac,done}`;
`m.call.{answer,hangup,candidates,negotiate,reject,select_answer,sdp_stream_metadata_changed}`
and `org.matrix.call.sdp_stream_metadata_changed`; `m.call.notify` and
`org.matrix.msc4075.call.notify`; `m.encrypted` and
`org.matrix.msc1767.encrypted`; `m.poll.response` and `m.poll.end`.

**Properties.**

- EF-1. First registered wins. Where a type, a kind and a name, is
  declared by more than one entry, the first entry decides its role and
  its module, as the registry check keeps it (RG-2). A type has at most
  one first entry.
- EF-2. Active claims. A type is claimed exactly when its first entry
  declares it as an item and that entry's module is active for the
  timeline's context. A module the resolved gates do not list is not
  active, and with no active module nothing is claimed.
- EF-3. The deny list. A message-like type is denied exactly when it is
  on the protocol deny table or its first entry declares it as an
  aggregation. Which modules are active plays no part: an inactive
  module's aggregations are denied too. The table is the 21 names above,
  and the list `protocol_deny_list` returns holds exactly the names
  `protocol_denied` accepts.
- EF-4. Terms 2 and 3. An event is admitted exactly when its type is
  claimed, or it is message-like and its type is not denied.
- EF-5. The claim is tested first. A type an active module claims as an
  item is admitted even when the protocol deny table lists it, as the
  closure is written.
- EF-6. Only a claim admits an event that is not message-like. State
  events are term 1's.
- EF-7. The fallback and the aggregations. A message-like type that no
  entry declares is admitted exactly when the protocol table does not
  deny it. So is a type whose first entry is an item of an inactive
  module, which is then not claimed and goes to the generic fallback. A
  type whose first entry is an aggregation is never admitted, whichever
  modules are active.
- EF-8. A claim set answers as its table does. For the claim set of a
  table and a list of resolved gates, `admits` answers what EF-4 says of
  that table and those gates.
- EF-9. Determinism and totality. The five functions have no
  precondition, never panic, and their answers depend only on their
  arguments.
- EF-10. A refill follows a replaced list (added 2026-12-04).
  `refills_first_screen(batch)` answers `true` exactly when the batch of
  diffs, given by their kinds, holds a `Clear` or a `Reset`: the SDK
  replaced the timeline's whole list, as matrix-sdk 0.20.0's event cache
  does after a limited sync with a gap, and the first screen is filled
  again. Any other batch, an empty one included, asks for no refill.
- EF-11. A rebuild follows a changed answer (added 2026-12-05, ledger
  entry "The timeline's rebuild rule and the registry's command and
  binding keys"). `rebuild_due(table, before, after)` answers `true`
  exactly when some type, a kind and a name, is admitted by terms 2 and
  3 under one of the two lists of resolved gates and not under the
  other. `before` is the list the open timeline's filter was built with
  and `after` the newly resolved one. Without a rebuild the filter in
  place answers for every event as the claim set of the new gates would
  (EF-8). An answer that changed is a claim that changed, so a rebuild
  is never due between equal claim sets or equal gates. A message-like
  type the protocol table does not deny never makes one due: the
  fallback admits it while no module claims it.

Where this section and features-and-mscs.md say different things, they
were reconciled on 2026-12-03 as follows. The design lists the event's
`msgtype` among the facts the closure converts; no rule of terms 2 and 3
reads it, since an `m.room.message` is message-like and not denied
whatever its `msgtype`, so `EventFacts` holds none until a rule does.
The design's table names `m.call.notify` and `m.encrypted`; ruma 0.36.0
knows each under an unstable name too, and the core's table lists both
names of each, as the design does for `sdp_stream_metadata_changed`. The
design's closure tests the claim before the deny list, and its table
says of the denied class "never an item"; the two differ for a type that
an active module claims as an item and the protocol table denies, and
EF-5 follows the closure. No module of the first release claims such a
type.

The design had the shell reopen a timeline "when a gate change alters
which modules are active", and asked whether "the claim set changed" was
the better trigger. EF-11 (2026-12-05) is narrower than both: the claim
set can change while the filter's answer for every event stays the same,
and then nothing about the timeline's items changes. The filter closure
is the claim set's only reader in `kyubi-matrix` (read 2026-12-05:
`account::filter::compose`, and an identity test in the actor's
`open_timeline`), so a rebuild that changes no answer would build the
same items again. A timeline opens before its room's facts arrive, with
no module active; under EF-11 it is built a second time only where a
module that then becomes active claims a type the fallback would not
have admitted.

**Not proved.** That the closure calls `default_event_filter` and ors it
with `admits`; that `EventFacts` gives the event's kind and type as ruma
reports them; that `table` holds every name of every module's
`EventTypeSpec` in registration order and `active` the gates resolved
for the timeline's (account, room); that the protocol table matches
ruma's message-like types, which a test in `kyubi-matrix` is to pin;
that the SDK applies an aggregation whatever the filter answers, and
builds an item for every event the filter admits. For EF-10: that the
account actor gives each diff the `DiffKind` of its variant's name, and
paginates back when `refills_first_screen` says so and only then (the
mock-server test
`a_limited_sync_resets_the_list_and_a_refill_restores_it` exercises it).
For EF-11: that `kyubi-ui` asks `rebuild_due` with the gates the open
timeline's filter was built with, and with the same table `claim_set`
read, and sends `OpenTimeline` with the new claim set exactly when it
says so; that nothing but the filter reads a timeline's claim set, on
which "no answer changed, so nothing to rebuild" rests; and term 1,
which the core cannot see: `default_event_filter` keeps every state
event, so a state type's claim changes no item, and `rebuild_due` still
says a rebuild is due for it. That errs towards one rebuild too many,
never one too few.

**Effort.** Measured, not estimated: the ledger entry gives it.

### 31. Renderer choice and fallback row

**Purpose.** Each timeline row is drawn by one renderer or by the
generic fallback. "Which `RendererKey` a row gets, and whether it goes
to the fallback, is a `kyubi-core` decision"
([features-and-mscs.md](features-and-mscs.md#renderer-registry)), and so
is which row of the fallback's table applies
([features-and-mscs.md](features-and-mscs.md#the-generic-fallback-and-view-source)).
They are core decisions under D15, in `kyubi-core::renderer`. Specified
and verified 2026-12-03 for milestone M6 (ledger entry "Renderer choice
and fallback row"). Called since 2026-12-03 by
`kyubi_feature_api::dispatch`, which `kyubi-ui`'s timeline asks for each
row a module or the fallback draws.

*Sketch (as verified):*

```rust
pub enum RowShape { Typed, OtherMessageLike, OtherState, UnknownMsgType }
pub struct RendererKey<'a> { pub slot: RendererSlot, pub name: &'a str }
pub enum Holder { None, Core, Module { active: bool } }
pub enum FallbackReason { NoRenderer, Inactive, ParseFailed }
pub enum Rendering { Renderer, Fallback(FallbackReason) }
pub enum UnsupportedEvents { Show, Stub, Hide }
pub struct FallbackFacts { pub state: bool, pub replaces: bool, pub has_body: bool,
                           pub text: Vec<bool> }
pub enum FallbackRow { Body, Text(usize), MessageStub, StateStub, Hidden }

pub fn renderer_key<'a>(shape: RowShape, content_kind: &'a str, event_type: &'a str,
                        msgtype: &'a str) -> (key: RendererKey<'a>);
pub fn render_with(holder: Holder, parse_failed: bool) -> (r: Rendering);
pub fn fallback_row(facts: &FallbackFacts, setting: UnsupportedEvents) -> (row: FallbackRow);
pub fn fallback_kind(row: FallbackRow) -> (kind: RowKind)        // RowKind is the key pool's (KS-35)
    ensures (row is Hidden) == (kind is Undrawn), !(row is Hidden) == (kind is Fallback);
pub enum UnsupportedRead { Nothing, Show, Stub, Hide, Unknown }   // one scope's read of the setting
pub fn unsupported_events(room: UnsupportedRead, account: UnsupportedRead)
    -> (setting: UnsupportedEvents);
```

`RowShape` is the shape of the row's content as the account actor
converted it: content the SDK understands (`Typed`), an event that keeps
only its type (`MsgLikeKind::Other` and `OtherState`), or an
`m.room.message` whose `msgtype` the SDK does not know. `Holder` says
who holds the row's key in the registry: nobody, a renderer of the core
timeline, or a module's renderer with whether the module's gate is
active for the row's context. `parse_failed` is set when the holder
reported that it could not parse the row's JSON. `FallbackFacts` is what
the shell extracted of the event: whether it is a state event, whether
its `m.relates_to` has `rel_type` `m.replace`, whether its content has a
string `body`, and for each representation of its `m.text` or
`org.matrix.msc1767.text` whether it is `text/plain`, a string counting
as one such representation. `UnsupportedEvents` is the resolved
`timeline.unsupported_events`.

**Properties.**

- RN-1. The key. Content the SDK understands is looked up by its content
  kind (`Content`). An event that keeps only its type is looked up by
  that type (`EventType`), whether it is message-like or a state event.
  An `m.room.message` with an unknown `msgtype` is looked up by the
  `msgtype` (`MsgType`). The key's name is the row's own string for the
  slot, unchanged.
- RN-2. Who draws. The holder of the key draws the row exactly when a
  renderer holds the key, it is a core renderer or its module is active
  for the row's context, and it parsed the row. A module that is
  inactive for the context never draws.
- RN-3. The fallback's reason. Every other row goes to the generic
  fallback, for the first reason that applies: no renderer holds the
  key, the holder's module is inactive, the holder could not parse the
  row. Only the last adds the "could not parse" note.
- RN-4. Unknown state events. A state event that reaches the fallback is
  the one-line stub "`<sender>` changed `<type>`", whatever the setting
  says and whatever else was extracted.
- RN-5. Relation-only events. Any other event that replaces another is
  hidden, whatever the setting says.
- RN-6. `show`. Under `show` any other event shows its `body` when it
  has a string one. Without one it shows a representation of its
  `m.text`: the first that is `text/plain`, or the first of all when
  none is. Without that either, or with an empty list of
  representations, it is the stub of a message-like event.
- RN-7. `stub` and `hide`. Under `stub` every row RN-6 governs is the
  stub, and under `hide` it is hidden. The setting governs nothing else.
- RN-8. One row. The table gives every event exactly one row.
- RN-9. Determinism and totality. The five functions have no
  precondition, never panic, and their answers depend only on their
  arguments.
- RN-10. The selection and the fallback (added 2026-12-04 for
  [D55](architecture.md#decision-records)). `fallback_kind(row)` is
  `Undrawn` exactly for the hidden row and `Fallback` for every other
  row of the table. So the timeline's selection (KS-35) rests on a row
  the fallback draws and never on one it hides: under `hide` no
  unsupported message-like event is selected, an event that replaces
  another never is, and an unknown state event's stub always may be.
- RN-11. The room's value, else the account's (added 2026-12-04).
  `unsupported_events(room, account)` gives the
  `timeline.unsupported_events` a timeline draws by, from what reading
  the setting gave for the timeline's room, as its account actor
  resolved it ([D54](architecture.md#decision-records)), and for its
  account. The room's read decides whenever something was read for the
  room; with nothing read for it, the account's read decides. A read
  stands for `stub` or `hide` only when it is that text. A text that is
  none of the three values, and nothing read at either scope, is `show`:
  the setting governs only how an unsupported event looks, so a failed
  read never hides one.

Where the design did not speak, these choices were made on 2026-12-03.
The fallback's table lists its rows without an order between them: RN-4
to RN-6 take a state event first, then a replacement, then `body` before
`m.text`. A state event comes first, so that a change of room state is
never hidden for what its content says about a relation. That is a
choice of this section: the Matrix rules for which events may replace
which were not read for it. "Relation-only event" is read as the case
[Limits of the module path](features-and-mscs.md#limits-of-the-module-path)
describes, an edit of a custom event (`rel_type` `m.replace`); an event
with another relation is drawn as any other. The design says the setting
controls the table's first four rows, so under `hide` an unknown state
event still shows its stub (RN-4). The design gives the row of an
`m.room.message` with an unknown `msgtype` as "`body`, as above"; such
an event without a `body` falls through to `m.text` and the stub like
any other. The `Parse` step is the module's own and stays in the shell;
the core decides what follows a failure (RN-3).

**Not proved.** That the account actor reports a row's shape and strings
truthfully, and the registry the holder of the key and its module's
activity for the row's context; that the registry asks `render_with`
before it calls a renderer and again when the renderer reports a parse
failure, and calls no renderer on another answer; that a renderer is
registered under every name of its type and that the core's renderers
are in the registry (component 29, **Not proved**); the extraction of
`body`, `m.text` and `m.relates_to`, and which representation is
`text/plain`; that the fallback draws the chosen row as the table says,
sanitizes a representation like a formatted message, adds the note for a
failed parse, never fetches media and never follows a URL from an
unknown event; the resolution of `timeline.unsupported_events`
(component 2); that `kyubi-ui` gives `unsupported_events` each scope's
read by the text's own name, `Nothing` for a room whose values have not
arrived or hold no text for the setting, and draws by its answer
(`kyubi-ui`'s `unsupported_events_follow_the_rooms_value` exercises it).

**Effort.** Measured, not estimated: the ledger entry gives it.

### 32. The composer's draft

**Purpose.** "The composer splits `/name rest`, calls the command's
`parse` and dispatches the returned action. It never sends the text as a
message. Text starting with `//` is sent literally, with one slash
removed. The split and the `//` rule are a `kyubi-core` function over
the composer's text"
([features-and-mscs.md](features-and-mscs.md#composer-slash-commands)).
That function is `kyubi-core::composer::split_draft`, specified and
verified 2026-12-05 for milestone M6 (ledger entry "The composer's draft
and a module's declaration"). No shell code calls it yet.

*Sketch (as verified):*

```rust
pub enum Draft { Message, Escaped, Command { name_end: usize, rest: usize } }
pub fn split_draft(text: &[u8]) -> (draft: Draft)
    ensures draft is Message <==> spec_is_message(text@),
            draft is Escaped <==> spec_is_escaped(text@),
            draft is Command <==> spec_is_command(text@),
            draft matches Draft::Command { name_end, rest } ==> spec_name_end(text@, name_end as int);
```

`text` is the draft's bytes. The offsets in a `Command` are byte offsets
into it: the name is the bytes from 1 to `name_end`, and the arguments
are the bytes from `rest` on.

**Properties.**

- SL-1. A message. A draft that does not start with a slash, the empty
  draft included, is a `Message`: the whole draft is sent.
- SL-2. The escape. A draft that starts with two slashes is `Escaped`:
  it is sent from its second byte on, so a message can begin with a
  slash.
- SL-3. A command. Any other draft, which starts with one slash that no
  second slash follows, is a `Command` and is never a message. Its name
  ends at the first space, tab, line feed or carriage return after the
  slash, or at the end of the draft, and holds none of the four. Its
  arguments start one byte after the name's end, or are empty when the
  name ends the draft. A lone slash is a command with an empty name.
- SL-4. One of three. Every draft is exactly one of the three.
- SL-5. Determinism and totality. `split_draft` has no precondition,
  never panics, and its answer depends only on the draft.

Where the design did not speak, these choices were made on 2026-12-05.
The name ends at ASCII whitespace of four kinds, not at any Unicode
space. Exactly one separator byte is skipped before the arguments, so a
command's `parse` sees any further spaces. A draft that is a slash and
then a separator is a command with an empty name, which no command has:
the composer says so and sends nothing.

**Mentions and `escape`** (specified 2026-12-07 by the verus-specifier,
and proved by the verus-prover the same day; ledger entry "The
composer's draft (mention ranges and the order of `escape`)"). Two more
decisions of the composer are over plain data
([ui-and-keyboard.md](ui-and-keyboard.md#what-kyubi-core-decides)): "A
chosen mention is an atomic range in the draft model (deleted as a unit,
kept in place by edits around it). How an edit moves or removes the
ranges is a `kyubi-core` function over the edit and the range list", and
`escape` acts "in order: close the completion menu, cancel the pending
reply or edit, leave the composer"
([The composer](ui-and-keyboard.md#the-composer),
[Composer](ui-and-keyboard.md#composer)). No shell code calls
`edit_mentions` yet: the composer has no mentions and no completion
menu. Since 2026-12-14 (M6 task 18D) `kyubi-ui`'s handler of
`composer::Leave` asks `escape_step` on every press, with no menu and no
edit open, since the composer has neither, and carries out the step
answered.

*Sketch (as frozen):*

```rust
pub struct Mention { pub start: usize, pub end: usize }
pub struct DraftEdit { pub start: usize, pub end: usize, pub inserted: usize, pub mention: bool }
pub enum EditFault { Mentions, Range, EmptyMention, TooLong }
pub struct Edited { pub start: usize, pub end: usize, pub len: usize, pub mentions: Vec<Mention> }
pub fn edit_mentions(len: usize, mentions: &[Mention], edit: DraftEdit) -> (r: Result<Edited, EditFault>);

pub struct ComposerState { pub completing: bool, pub editing: bool, pub replying: bool }
pub enum EscapeStep { CloseMenu, CancelEdit, CancelReply, Leave }
pub fn escape_step(state: ComposerState) -> (step: EscapeStep);
```

Every offset and length is in UTF-8 bytes of the draft, the unit of
gpui-base 0.11.0's inline tokens (`src/input/base/inline_tokens.rs`:
"Coordinates are always source bytes", read 2026-12-07). `len` is the
draft's length before the edit and `mentions` its mention list. A
`DraftEdit` replaces the bytes from `start` up to `end` by `inserted`
bytes of new text; `mention` says that the new text is one mention, as
when a completion is chosen. The answer gives the edit to carry out on
the text, the draft's length after it and the mentions after it. The
*carried edit* is that edit: the given one with its ends moved out of
any mention.

- SL-6. A mention list in, a mention list out. `mentions` is the mention
  list of a draft of `len` bytes when no mention is empty, none ends
  past the draft's end, and each ends where the next starts or before
  it. `edit_mentions` answers `Ok` exactly when `mentions` is one, the
  edit lies in the draft (`start <= end <= len`), new text said to be a
  mention is not empty, and the draft after the edit is no longer than a
  `usize` counts; otherwise it answers the first of those that fails, in
  the order of `EditFault`'s variants. The carried edit lies in the
  draft, the length after it is `len` less the bytes it takes out plus
  the bytes put in, and the mentions after it are the mention list of
  that draft.
- SL-7. A mention is atomic. Of an edit that is carried out, every
  mention lies wholly before it, wholly behind it or wholly within it,
  so none is cut. A replacement or a deletion is carried out over the
  bytes it was given and over the whole of each mention an end of it
  lies inside: its start moves to that mention's start and its end to
  that mention's end. An insertion stays an insertion and takes no
  mention: inside a mention it is made at the mention's end.
- SL-8. Kept in place. A mention before the carried edit keeps its
  range. A mention behind it is moved by the bytes put in less the bytes
  taken out, which is how far its text moved. A mention within it is
  gone. New text that is a mention is one, over exactly that text. The
  list after the edit holds these and nothing else, in the draft's
  order.
- SL-9. Around a mention, an edit is what it was. An edit neither of
  whose ends lies strictly inside a mention is carried out as given. An
  end at a mention's bound is not inside it: typing directly before a
  mention moves it, and typing directly after it leaves it.
- SL-10. One thing a press, in the design's order. `escape_step` answers
  the first of four that there is something for: close the completion
  menu while one is open, cancel the edit while the draft is in edit
  mode, clear the reply target while there is one, leave the composer.
  The composer is left only when no menu is open and neither an edit nor
  a reply is pending.
- SL-11. Never a trap. When each step is carried out, the fourth press
  at the latest leaves the composer, whatever was open at the first. A
  step is carried out when what it names is closed or cancelled and
  nothing that the order puts before it is open afterwards.
- SL-5 covers both functions: no precondition, no panic, and the answer
  depends only on the arguments.

Readings chosen on 2026-12-07 where the design does not decide, for the
owner ([Q176](open-questions.md#for-the-user) asks about the first two):

- "Cancel the pending reply or edit" is two steps when both are there,
  the edit first. An edit puts the earlier draft aside and cancelling it
  "restores the previous draft", which may have a reply target, so the
  edit is on top. `replying` is about the draft the composer shows.
- An insertion inside a mention is made behind the mention, and a
  replacement that reaches into a mention takes all of it. This is what
  gpui-base 0.11.0's textarea does to its inline tokens
  (`normalize_token_range` and `InlineTokenStore::replace`, read
  2026-12-07), the first candidate for mention pills, so the draft model
  and the text field agree. The caret cannot rest inside a token there,
  so the insertion case arises only for an edit that comes from another
  composer of the same draft.
- A deletion that reaches into a mention deletes the whole mention, text
  included: "deleted as a unit". The core does not turn the rest of the
  mention into plain text.
- The mention list is judged before the edit's range, and both before
  the length: a list that is no mention list is `Mentions` whatever the
  edit is.
- The function is stateless: the shell holds the draft's mentions and
  hands them in. A list out of order, or with two mentions that share a
  byte, is refused, never repaired.

**What `enter` does** (specified 2026-12-12 by the verus-specifier under
[D77](architecture.md#decision-records), in the frozen-spec commit
"Freeze the spec of the composer's enter (SL-12, SL-13)"; ledger entry
"The composer's draft (what `enter` does)"). The verus-prover proved it
the same day, without a change to the specification. It is the
composer's third decision over plain data: "What `enter` does in the
composer: accept the selected completion while a completion menu is open
(`completing`), otherwise send; `secondary-enter` always sends", over
"the key pressed, whether a completion menu is open and which entry is
selected"
([What kyubi-core decides](ui-and-keyboard.md#what-kyubi-core-decides),
[Composer](ui-and-keyboard.md#composer)). Since 2026-12-14 (M6 task 18D)
the composer's `composer::Send` handler asks it on every press, with
`secondary` telling `secondary-enter` from `enter`, and passes no menu,
since the composer has no completion menu yet.

*Sketch (as frozen):*

```rust
pub enum EnterKey { Enter, SecondaryEnter }
pub struct CompletionMenu { pub entries: usize, pub selected: Option<usize> }
pub enum EnterStep { Accept { entry: usize }, Send }
pub fn enter_step(key: EnterKey, menu: Option<CompletionMenu>) -> (step: EnterStep)
    ensures step == spec_enter_step(key, menu),
            step is Accept <==> key is Enter && (menu matches Some(open)
                && (open.selected matches Some(entry) && entry < open.entries)),
            step matches EnterStep::Accept { entry }
                ==> (menu matches Some(open) && open.selected == Some(entry)),
            key is SecondaryEnter ==> step is Send,
            menu is None ==> step is Send,
            (menu matches Some(open) && open.selected is None) ==> step is Send;
```

`menu` is the completion menu while one is open, and `None` while none
is: the same fact as SL-10's `completing`. `entries` is how many entries
the menu holds, and `selected` the place of the selected one, from 0.

- SL-12. `enter` accepts the selected completion. A press accepts
  exactly when the key is `enter`, a menu is open, and the menu has a
  selected entry that it holds, at a place below its number of entries.
  The answer names that entry by its place, and the press sends nothing.
  *Second statement:* the function's own clauses, written over the key
  and the menu and not over `spec_enter_step`, and
  `lemma_sl12_enter_accepts_the_selected_entry`, in values: each of
  three entries, a selection past the menu's end, no selection, and an
  empty menu.
- SL-13. Every other press sends. `secondary-enter` sends whatever is
  open, `enter` sends while no menu is open, and `enter` sends on a menu
  with no selected entry. A press does one of the two things.
  *Second statement:* the function's clauses for `secondary-enter`, for
  no menu and for no selected entry, and
  `lemma_sl13_every_other_press_sends`, relational: the two keys differ
  exactly where `enter` accepts.
- SL-5 covers the function: no precondition, no panic, and the answer
  depends only on the arguments.

Readings chosen on 2026-12-12 where the design does not decide, for the
owner ([Q271](open-questions.md#for-the-user) asks about the first):

- On a menu with no selected entry `enter` sends. The design's "with
  `completing`, accept the completion" assumes that one is selected. The
  other reading, that such a press does nothing or closes the menu,
  would need a third answer.
- A selection the menu does not hold, at its number of entries or past
  it, is no selection, so the core never names an entry the menu lacks.
  A menu of no entries is open and selects nothing.
- `secondary-enter` with a menu open sends, and the answer says nothing
  of the menu: closing it when the draft is sent is the shell's.
- `Send` means that the press is a send. Whether there is anything to
  send, whether the draft is a command (SL-1 to SL-4) and whether the
  send waits for a confirmation (SA-9 to SA-12) are decided after it,
  where they are decided today.
- `shift-enter` is gpui-base's binding and inserts a new line. It is not
  asked here.

The function keeps no state. The shell asks on each press of the two
keys, with the menu as it is at that press, and the menu is the
composer's own state on the UI thread, so no answer is taken from a
stale input.

**Not proved.** That the offsets fall between characters: a slash and
the four separators are single bytes below `0x80`, which never occur
inside a longer UTF-8 character, but the core has no model of UTF-8
here; that the composer asks `split_draft` before it sends anything and
never sends a `Command` as a message; the lookup of the name among the
registered commands, the command's `parse`, the dispatch of its action,
and the hint for a command of an inactive module. For `edit_mentions`:
that the draft model asks it for every edit of the draft, with the
length and the mentions as they stand, carries out the edit it answers
and keeps the mentions it answers; that the offsets are UTF-8 bytes on
grapheme boundaries, which gpui-base checks for its tokens and the core
does not; that a mention's range holds the mention's text, on which
"covers the same text" rests; and that the answer agrees with what
gpui-base's textarea does to its own tokens, which was read from its
source and is not tested against it ([TODO.md](../TODO.md)). For
`escape_step`: that the composer asks on every press of `escape` with
the state as it is then, carries out the one step answered, and that
carrying a step out leaves what SL-11 assumes; that typing may open a
menu again, after which a press closes it again; GPUI's own handling of
`escape` during IME composition and pending input
([Q44](open-questions.md#settled-by-a-test-or-prototype),
[Q43](open-questions.md#settled-by-a-test-or-prototype)). For
`enter_step`: that the composer asks on every press of `enter` and of
`secondary-enter`, with the key that was pressed and the menu as it is
then, accepts the entry answered and no other, and sends only on `Send`;
that the count and the selected place are the menu's; and what a press
does during IME composition
([Q44](open-questions.md#settled-by-a-test-or-prototype)).

**Effort.** Measured, not estimated: the ledger entry gives it.

### 33. The idle settle rule

**Purpose.** A live app has no `run_until_parked`, so `kyubi-ctl` waits
for idle by polling
([testing-and-automation.md](testing-and-automation.md#waiting-for-idle)).
The app answers each `idle` poll after it drew a frame, with its busy
counter and its two revisions, and `kyubi-ctl wait idle` and the settle
of `do`, `keys` and `type` decide from those answers whether the app has
settled. That decision is over plain data, so under D15 it is the
core's, in `kyubi-core::settle`, although only the development tool
calls it. Specified and verified 2026-12-05 for milestone M6 (ledger
entry "The reveal permit and the idle settle rule"). Until then the rule
was `kyubi-ctl`'s own `settle::Settle`, with unit tests. Called since
2026-12-05 by `kyubi-ctl`'s `settle::until_idle`.

*Sketch (as verified):*

```rust
pub struct Observation { pub at_ms: u64, pub busy: u64, pub revision: u64, pub data_revision: u64 }
pub struct Settle { /* private */ }
impl Settle {
    pub fn start(quiet_ms: u64) -> (wait: Settle)
        ensures wait.quiet_ms() == quiet_ms, wait.seen() == Seq::empty();
    pub fn observe(self, seen: Observation) -> (r: (Settle, bool))
        ensures r.0.quiet_ms() == self.quiet_ms(),
                r.0.seen() == self.seen().push(seen),
                r.1 == spec_settled(self.quiet_ms(), self.seen().push(seen));
}
```

The rule is a synchronous step (D18). A wait begins with its quiet
period, takes each observation with the time it was made on the caller's
clock, and answers whether the app has settled after the observations
taken so far. `seen()` is ghost state, the whole history, and the answer
is a function of it. The *still run* of a history is its longest suffix
in which nothing was busy and neither revision differs from the last
observation's. The app has settled when the still run holds at least two
observations and its first was made at least the quiet period before the
last. The exec state keeps only the still run's revisions and the time
of its first observation.

**Properties.**

- IS-1. Never while busy. The app has not settled when something is busy
  at the last observation. A busy observation ends the still run: the
  next observation starts a new one and does not settle either.
- IS-2. Two observations a quiet period apart. When the app has settled,
  there is an observation before the last from which on nothing was busy
  and neither revision differs from the last one's, made at least the
  quiet period before the last. With a quiet period of zero the app has
  settled exactly when the last two observations agree and nothing was
  busy at either.
- IS-3. Nothing is missed. With a clock that never goes back, whenever
  such an observation exists the app has settled.
- IS-4. One observation is never enough. The app has not settled at the
  first observation, at one that shows another state than the one before
  it, or at one that follows a busy one, whatever the quiet period.
- IS-5. A clock set back is no time passed. An observation that carries
  an earlier time than the first of its still run settles only a wait
  whose quiet period is zero.
- IS-6. Determinism and totality. `start` and `observe` have no
  precondition, never panic, and the answer depends only on the quiet
  period and the observations, in order.

**Not proved.** That `kyubi-ctl` feeds every answer to an `idle` poll,
in order, with the time it read when the answer came back, and stops at
the first `true`; that the app draws a frame before it answers, raises
its busy counter around the work the interface waits for, and raises a
revision on every change of a view model or of core state, on which what
"settled" means rests; the poll interval, the timeout and the default
quiet period of 50 ms, which are `kyubi-ctl`'s; that the caller's clock
is monotonic (`kyubi-ctl` reads `Instant`).

**Effort.** Measured, not estimated: the ledger entry gives it.

### 34. Announcements

**Purpose.** `kyubi-ui` carries one announcer element, a `Status` node
whose `live` property is polite or assertive, for what a screen reader
should say without the user moving to it
([ui-and-keyboard.md](ui-and-keyboard.md#accessibility)): "Which events
are announced, how they are coalesced and rate-limited, and at which
politeness, is a `kyubi-core` decision over the focused panel's events
and the clock (D15). The element only writes what the core returns."
That decision is `kyubi-core::announce`, specified and verified
2026-12-05 for milestone M6 (ledger entry "Announcements"). Called since
2026-12-05 by `kyubi-ui`'s `workspace/announcer.rs`, whose live region
writes what a step says.

The policy is the design's:

- "New messages are announced politely only for the focused panel's
  room, coalesced ("3 new messages from Alice"), at most once every 2
  seconds."
- "Send failures and Tor connection loss for the focused panel's account
  are assertive."
- "Typing notices are not announced by default."

*Sketch (as verified):*

```rust
pub const POLITE_GAP_MS: u64 = 2000;
pub struct Focus { pub account: u64, pub room: Option<u64> }
pub enum Heard { Message { account: u64, room: u64, sender: u64 }, SendFailed { account: u64 },
                 TorLost { account: u64 }, Typing { account: u64, room: u64 } }
pub enum Announcement { Messages { count: u64, sender: Option<u64> }, SendFailed, TorLost }
pub enum Politeness { Polite, Assertive }
pub struct Announcer { /* private */ }
pub struct Stepped { pub announcer: Announcer, pub say: Option<Announcement>,
                     pub wake_in_ms: Option<u64> }
impl Announcer {
    pub fn start() -> (announcer: Announcer);
    pub fn step(self, focus: Option<Focus>, event: Option<Heard>, now_ms: u64) -> (r: Stepped)
        ensures r.announcer.waiting() == spec_step(self.waiting(), focus, event, now_ms).state,
                r.say == spec_step(self.waiting(), focus, event, now_ms).say,
                r.wake_in_ms == spec_step(self.waiting(), focus, event, now_ms).wake_in_ms;
}
pub fn politeness(announcement: Announcement) -> (how: Politeness);

// Which rows of a batch are new messages (`announce::rows`, AN-9).
pub enum RowShows { Message, Undecryptable, Other, Virtual, Typed, OtherMessageLike,
                    OtherState, UnknownMsgType }
pub enum RowOrigin { Remote, Sending, Sent, Failed }
pub struct CarriedRow { pub diff: usize, pub shows: RowShows, pub own: bool,
                        pub origin: RowOrigin, pub sender: Option<u64> }
pub fn new_messages(held: Option<usize>, batch: &[DiffKind], rows: &[CarriedRow])
    -> (heard: Vec<usize>);
```

The announcer is a synchronous step (D18). The shell steps it with each
event as it happens, and with no event when the time a step named has
passed or the focus has moved. `focus` is the focused panel's context,
or `None` when no panel with an account is focused. Accounts, rooms and
senders are the shell's interned keys. The clock is the caller's: every
step is given the time in milliseconds. A step says at most one thing.
What the announcer keeps between steps is the time of its last polite
announcement and the messages of one room that wait: how many, the
sender of the first, and whether one user sent them all. Its fields are
private, so no caller sets the time it last spoke.

**Properties.**

- AN-1. Only the focused panel's room. A step announces messages only
  while a panel that shows a room is focused, and whatever waits after a
  step waits for that panel's room and account. A message for any other
  room is taken as no event. Messages that waited for a room the focus
  has left are dropped: a step whose focus is elsewhere says nothing of
  them and keeps nothing of them. With no focused panel nothing is said
  and nothing waits.
- AN-2. At most once every two seconds. A polite announcement is made
  only when none was made before or the last was made at least
  `POLITE_GAP_MS` earlier on the caller's clock; the step that makes it
  records its time, and no other step changes that time. So in any run
  of steps from `start`, two polite announcements with none between them
  are at least `POLITE_GAP_MS` apart. A clock that went back behind the
  last one makes none due.
- AN-3. Coalescing. A message for the focused panel's room is counted in
  the step that hears it: it is in the announcement that step makes, or
  in what waits after it, one more than waited for that room before, up
  to the largest number. What waits is announced as one: its count, and
  its sender exactly when one user sent every message of it.
- AN-4. Failures are assertive and immediate. A failed send or a lost
  Tor connection of the focused panel's account is said in the step that
  hears it, whenever the last polite announcement was, and leaves that
  time and the waiting messages as they were. One of any other account
  is taken as no event. `politeness` is `Polite` for new messages alone.
- AN-5. Typing is never announced. A typing notice is taken as no event,
  whoever types and wherever, and no announcement names one.
- AN-6. The wake time. A step names a number of milliseconds exactly
  when messages wait after it, at most `POLITE_GAP_MS`. A step with no
  event at that time or later, with the focus where it was and a clock
  that did not go back, announces them.
- AN-7. One thing a step. A step says an assertive announcement, or a
  polite one, or nothing. When it says an assertive one, the waiting
  messages wait on, and the wake time it names may be zero.
- AN-8. Determinism and totality. `start`, `step` and `politeness` have
  no precondition, never panic, and their answers depend only on their
  arguments.
- AN-9. New messages (added 2026-12-05). Which rows the shell steps the
  announcer with is `new_messages`' answer over one batch of changes to
  a room's timeline: the kinds of the batch's diffs in order (the
  `DiffKind` of component 30), each row a diff carries with the place of
  its diff, and the number of rows the shell held of the timeline before
  the batch. A row is a new message exactly when the shell held at least
  one row of the timeline, the batch holds no clear and no reset
  (EF-10's refill), the row's diff is a push at the back or an append,
  and the row is a message that another user sent and the server gave:
  not the account's own, and no local echo. The answer names those rows,
  each once, in order. So history is never announced: nothing of a
  timeline's first load, nothing of a batch that replaces the list, and
  no row added at the front or in the middle, where back-pagination puts
  older messages. `new_messages` has no precondition and never panics.

Where the design did not speak, these readings were made on 2026-12-05,
for the owner to confirm. A message is judged against the focus of the
step that hears it, so messages that arrived while their room was not
focused are never announced when the focus later moves there. Messages
that wait when the focus leaves their room are dropped, and do not come
back when the focus returns. Assertive announcements are not limited in
rate and do not count towards the polite limit: three failed sends are
three announcements. "Typing notices are not announced by default" is
read as never: no setting turns them on. The sender named is a key the
shell turns into a display name, and when several users sent the waiting
messages no sender is named. For AN-9 (2026-12-05, run F7): only a row
the timeline draws as a message is a new message, so an undecryptable
event, a state event, a poll and any other row a module or the fallback
draws are not announced; and a timeline of which the shell holds no row
counts as loading, so the first message ever to arrive in an empty room
is not announced.

**Not proved.** Everything about the element (`kyubi-ui`'s
`workspace/announcer.rs`, built 2026-12-05): that it steps the announcer
with every new message, failed send and lost Tor connection, once each,
in order, with the focused panel's context and the time at that moment;
that it steps again with no event when the wake time has passed and when
the focus moves; that it writes what a step says, at the politeness
`politeness` gives, and nothing else; the text it writes from an
`Announcement`, a fixed-language sentence with a display name; that an
interned key names the account, room or sender it stands for; that the
clock is monotonic; and what a screen reader does with the node, which
is [Q131](open-questions.md#settled-by-a-test-or-prototype)'s and
[Q127](open-questions.md#settled-by-a-test-or-prototype)'s matter. For
AN-9: that the shell passes the kinds of a batch's diffs in order, every
row each diff carries, and the number of rows it held before it applied
the batch; that matrix-sdk-ui's timeline adds a newly received event by
a push at the back or an append, and brings history by a reset, a clear,
a push at the front or an insert; and that a row's kind, sender, `own`
flag and send state are its event's.

**Effort.** Measured, not estimated: the ledger entry gives it.

### 35. kyubi-ctl's decisions

**Purpose.** `kyubi-ctl` is the development tool agents drive kyubi with
([testing-and-automation.md](testing-and-automation.md#subcommands),
[D25](architecture.md#decision-records)). Most of it is I/O: it reads
flags, the environment and discovery files, asks the app and prints
JSON. Three things it decides over plain data, and under D15 they are
the core's, in `kyubi-core::ctl`, although only the development tool
calls them: which instance a call talks to, whether a `wait` condition
holds of what the app answered, and whether a dialog blocks
(`snapshot --only focus`). `kyubi-ctl` depends on `kyubi-core` already
([crate map](architecture.md#crate-map)), for the settle rule
([component 33](#33-the-idle-settle-rule)). Specified 2026-12-07 for
milestone M6 (ledger entry "kyubi-ctl's decisions"), by the
verus-specifier; the proofs are the verus-prover's (verified
2026-12-07). `kyubi-ctl` calls these functions since 2026-12-07 and
makes none of the decisions in its `main.rs` and `view.rs` itself.

A fourth decision was found while that was wired: which panel a ref
names, when `do --panel` and `snapshot --panel` resolve one. It is CT-12
(`find_panel`), specified on 2026-12-07 by the verus-specifier in the
frozen-spec commit "Freeze the spec of find_panel (CT-12)" (ledger entry
"kyubi-ctl's decisions (the panel a ref names)"). The verus-prover
proved it the same day (verified), and `kyubi-ctl`'s `find_panel` calls
it since 2026-12-07 and keeps no comparison of its own
([TODO.md](../TODO.md)).

Two more were left in `fixture login` when it learnt to find a user's
account again (2026-12-07, M6 R7-A): which listed account an earlier
login of the user made, and which account a new login made and whether
it syncs. They are CT-13 (`login_known`) and CT-14 (`login_made`),
specified on 2026-12-12 by the verus-specifier in the frozen-spec commit
"Freeze the spec of fixture login's matches (CT-13, CT-14)" (ledger
entry "kyubi-ctl's decisions (fixture login's matches)"). The
verus-prover wrote their bodies and proved them the same day (verified),
against the frozen spec. `fixture_login` asks them since 2026-12-14 (M6
task 18D), as "When `fixture login` asks" below gives, and its own
comparisons are gone.

*Sketch (as verified):*

```rust
pub enum EnvRoot { Unset, Empty, Value }
pub struct RootGiven { pub data_root: bool, pub fixture: bool, pub instance: bool,
                       pub launch: bool, pub environment: EnvRoot }
pub enum RootSource { DataRoot, Named, Environment, Scan }
pub enum RootRefusal { DataRootWithName, LaunchWithDataRoot }
pub fn root_source(given: RootGiven) -> (source: Result<RootSource, RootRefusal>)
    ensures source == spec_root_source(given);

pub struct DiscoveryFile { pub pid: u32, pub started_at: u64 }
pub fn discovery_choice(files: &[DiscoveryFile], pid: Option<u32>) -> (chosen: Option<usize>)
    ensures chosen matches Some(i) ==> spec_discovery_choice(files@, pid, files@.len()) == Some(i as int),
            chosen is None ==> spec_discovery_choice(files@, pid, files@.len()) is None;

pub enum RootSeen { NoDiscovery, Silent, Answered }
pub enum ScanChoice { Use(usize), NoInstance, AmbiguousInstance }
pub struct Scan { pub live: Vec<usize>, pub choice: ScanChoice }
pub fn scan_choice(roots: &[RootSeen]) -> (scan: Scan)
    ensures scan.live@.map_values(|i: usize| i as int) == spec_live(roots@, roots@.len()),
            match scan.choice {
                ScanChoice::Use(i) => scan.live@ == seq![i],
                ScanChoice::NoInstance => scan.live@.len() == 0,
                ScanChoice::AmbiguousInstance => scan.live@.len() >= 2,
            };

pub fn text_present(strings: &[&[u8]], wanted: &[u8]) -> (present: bool)
    ensures present == spec_text_present(strings@, wanted@);
pub fn text_gone(strings: &[&[u8]], wanted: &[u8]) -> (gone: bool)
    ensures gone == !spec_text_present(strings@, wanted@);
pub struct FocusSeen<'a> { pub group: &'a [u8], pub panel: u64, pub view: Option<&'a [u8]> }
pub enum FocusRef<'a> { Group(&'a [u8]), Panel { id: u64, view: Option<&'a [u8]> }, Other }
pub fn focus_matches(seen: FocusSeen<'_>, wanted: FocusRef<'_>) -> (matches: bool)
    ensures matches == spec_focus_matches(seen, wanted);
pub struct AccountSeen<'a> { pub reference: &'a [u8], pub state: &'a [u8] }
pub fn account_in_state(accounts: &[AccountSeen<'_>], account: &[u8], state: &[u8]) -> (found: bool)
    ensures found == spec_account_in_state(accounts@, account@, state@);
pub fn revision_reached(revision: u64, wanted: u64) -> (reached: bool)
    ensures reached <==> revision >= wanted;
pub fn text_contains(text: &[u8], pattern: &[u8]) -> (found: bool)
    ensures found == spec_contains(text@, pattern@);
pub struct ActionSeen<'a> { pub name: &'a [u8], pub available: bool }
pub fn action_available(actions: &[ActionSeen<'_>], name: &[u8]) -> (available: bool)
    ensures available == spec_action_available(actions@, name@);

pub struct NodeSeen<'a> { pub role: &'a [u8], pub in_panel: bool }
pub struct Dialogs { pub open: Vec<usize>, pub blocking: bool }
pub fn open_dialogs(nodes: &[NodeSeen<'_>]) -> (dialogs: Dialogs)
    ensures dialogs.open@.map_values(|i: usize| i as int) == spec_open_dialogs(nodes@, nodes@.len()),
            dialogs.blocking <==> dialogs.open@.len() > 0;
```

*Sketch (CT-12, as verified):*

```rust
pub struct PanelSeen<'a> { pub id: u64, pub view: &'a [u8] }
pub fn find_panel(panels: &[PanelSeen<'_>], id: u64, view: Option<&[u8]>) -> (found: Option<usize>)
    ensures found matches Some(at) ==> spec_find_panel(panels@, id, view) == Some(at as int),
            found is None ==> spec_find_panel(panels@, id, view) is None,
            found matches Some(at) ==> at < panels@.len() && panels@[at as int].id == id
                && (forall|j: int| 0 <= j < at ==> panels@[j].id != id)
                && (view matches Some(named) ==> named@ == panels@[at as int].view@),
            view is None ==> (found is Some <==> exists|j: int|
                0 <= j < panels@.len() && panels@[j].id == id);
```

*Sketch (CT-13 and CT-14, as verified; `REMOVED` and `SYNCING` stand for
the two names' bytes, which the code writes out):*

```rust
pub struct LoginSeen<'a> { pub id: &'a [u8], pub state: &'a [u8] }
pub fn login_known(accounts: &[LoginSeen<'_>], recorded: Option<&[u8]>) -> (known: Option<usize>)
    ensures known matches Some(at) ==> spec_login_known(accounts@, recorded) == Some(at as int),
            known is None ==> spec_login_known(accounts@, recorded) is None,
            recorded is None ==> known is None,
            known matches Some(at) ==> (recorded matches Some(id) && at < accounts@.len()
                && accounts@[at as int].id@ == id@ && accounts@[at as int].state@ != REMOVED
                && forall|j: int| 0 <= j < at ==>
                    !(accounts@[j].id@ == id@ && accounts@[j].state@ != REMOVED)),
            known is None ==> (recorded matches Some(id) ==> forall|j: int|
                0 <= j < accounts@.len() ==>
                    !(accounts@[j].id@ == id@ && accounts@[j].state@ != REMOVED));
pub fn login_made(accounts: &[LoginSeen<'_>], before: usize) -> (made: Option<usize>)
    ensures made matches Some(at) ==> spec_login_made(accounts@, before) == Some(at as int),
            made is None ==> spec_login_made(accounts@, before) is None,
            made is Some <==> before < accounts@.len()
                && accounts@[before as int].state@ == SYNCING,
            made matches Some(at) ==> at == before;
```

Text is given as its UTF-8 bytes and compared byte for byte, which for
two texts is the same as comparing them. A `RootGiven` holds what a call
gives that bears on its root: which of the three flags were given,
whether the subcommand is `launch`, and what `KYUBI_DATA_ROOT` holds. A
`DiscoveryFile` is one `<pid>.json` of a root's automation directory:
the process ID it records and when that instance started. A `RootSeen`
is what the scan found at one root of this worktree's fixture parent. A
`FocusSeen` is the focus as a snapshot shows it: the focused group's id,
the focused panel's number, and the view of the panel with that number
in the snapshot's layout, or none when the layout holds no such panel. A
`FocusRef` is the argument of `wait focus` as `kyubi-ctl` parsed it. A
`NodeSeen` is one node of the semantic tree: its role, and whether it
stands under a panel's node. A `PanelSeen` is one panel of the
snapshot's layout: its number and its view, by the name the snapshot
writes. A `LoginSeen` is one account of a snapshot as `fixture login`
reads it: its `acct-id` and its state, each by the bytes the snapshot
writes.

**Properties.**

- CT-1. The root's source. `root_source` says where a call's data root
  comes from, in the order
  [testing-and-automation.md](testing-and-automation.md#shape) gives:
  the directory `--data-root` names; else the root `--fixture` and
  `--instance` name under the fixture parent, which `launch` always
  takes, also when it was given neither; else `KYUBI_DATA_ROOT`, when it
  holds a value; else the scan. So a flag beats the environment
  ([D26](architecture.md#decision-records)), which beats the scan, and
  the environment changes nothing for a call that gives a flag. An unset
  variable and one set to the empty string are alike: neither names a
  root. `--data-root` with `--fixture` or `--instance` is refused, and
  so is `launch` with `--data-root`, since `launch` makes its roots
  itself; of the two refusals the first is reported when both apply.
- CT-2. The instance of a root. `discovery_choice` takes the discovery
  files of a root in the order they were listed and the call's `--pid`.
  Without `--pid` the call may use any of them; with it, only the file
  of that process. The file used is the newest of those the call may
  use, by the time its instance started, and of two equally new ones the
  one listed first. Where the call may use none, the answer is none, and
  the root holds no instance for the call. So `--pid` picks one process
  within the chosen roots and never brings in a root's other instance.
- CT-3. One, none or several. `scan_choice` takes what the scan found at
  each root: no discovery file the call may use (by CT-2), one whose
  endpoint did not answer `hello`, or one whose endpoint answered. Only
  a root that answered is live. The answer names the live roots by their
  places in the list, each once and in the order listed. One live root
  is the one the call uses; none is `NoInstance`; two or more are
  `AmbiguousInstance`, and the live roots named are its candidates. So a
  bare call never picks one of several running instances by itself.
- CT-4. `wait text` and `wait gone`. `text_present` takes every string
  of a snapshot and the text waited for. The text is present exactly
  when some string is the text: the whole string, byte for byte, not a
  part of one and not ignoring case. `text_gone` is its negation: no
  string is the text. Nothing is present in a snapshot without strings.
- CT-5. `wait focus`. `focus_matches` takes the focus a snapshot shows
  and the ref waited for. A group's ref matches exactly when the focused
  group's id is the id it gives. A panel's ref matches exactly when the
  layout holds a panel of the focused number, the ref gives that number,
  and the view the ref names, if it names one, is that panel's view. So
  a ref of another panel never matches, a full ref with the wrong view
  does not match the focused panel, and no panel's ref matches while the
  focused number names no panel of the layout. Text that is neither ref
  matches nothing.
- CT-6. `wait account`. `account_in_state` takes the accounts a snapshot
  lists, the account argument as given and the state waited for. The
  argument names a ref: itself when it begins with `acct:`, and
  otherwise `acct:` followed by it. The condition holds exactly when the
  snapshot lists an account with that ref whose state is the state
  waited for, byte for byte. The ref named always begins with `acct:`,
  and an argument and the ref it names name the same account.
- CT-7. `wait revision`. `revision_reached` holds exactly when the
  workspace's edit revision is the one waited for or a later one, so a
  wait for a revision the app has already passed returns at once.
- CT-8. `wait layout`. `text_contains` holds exactly when the pattern's
  bytes stand in the text at some place, as one run. The empty pattern
  is contained in every text, the empty text included; a text contains
  itself and every part of itself; a pattern longer than the text is
  contained in none.
- CT-9. `wait action`. `action_available` takes the app's action list
  and a name. It holds exactly when an entry of the list has that name,
  byte for byte, and says the action is available from the focused
  element. An action the list names only as unavailable is not
  available, and neither is one it does not name.
- CT-10. `blocking`. `open_dialogs` takes every node of the semantic
  tree in document order. A node is an open dialog exactly when its role
  is `dialog` or `alertdialog` and it stands under a panel. The answer
  names the open dialogs by their places, each once and in document
  order, and `blocking` is true exactly when there is one: a panel holds
  a dialog open.
- CT-11. Totality and determinism. Every function has no precondition,
  never panics, and answers from its arguments alone.
- CT-12. The panel a ref names (added 2026-12-07). `find_panel` takes
  the panels of a snapshot's layout in the order the snapshot lists
  them, each with its number and view, and a panel's ref as parsed: its
  number and the view it names, if it names one. The answer is the place
  of the panel with the ref's number, when the ref names no view or
  names that panel's view, byte for byte. It is none when no panel has
  the number, and none when the ref names another view. So a bare number
  and `panel:#<id>` find the panel of that number whatever its view; a
  full ref finds the panel its number finds or nothing, and never
  another panel; and `do --panel` and `snapshot --panel` never act on a
  panel whose view the ref gets wrong. Where a list holds two panels of
  one number the first decides. This is CT-5's rule for a panel's ref
  without the focus: where the focus a snapshot shows carries the view
  of the panel of the focused number, a panel's ref matches the focus
  (CT-5) exactly when it gives the focused number and finds a panel
  here.
- CT-13. The account an earlier login made (added 2026-12-12).
  `login_known` takes the accounts a snapshot lists, in its order, each
  with its `acct-id` and its state, and the `acct-id` an earlier
  `fixture login` of the user recorded in this root, if one did
  ([testing-and-automation.md](testing-and-automation.md#test-account-control)).
  The answer is the place of the first listed account that has the
  recorded `acct-id`, byte for byte, and is not in the state `removed`.
  It is none when nothing is recorded, when no listed account has the
  `acct-id`, and when every listed account that has it is `removed`. So
  the account is found in whatever other state it is listed, `starting`
  or `offline` as much as `syncing`: finding it does not say that it
  syncs, which is CT-6's to say. An account removed in this session is
  the user's no longer, so the login is made again, and a removed entry
  does not hide a live one listed after it. Stated a second time by the
  literal clauses of `login_known`'s `ensures` (the account found has
  the id and is not `removed`, none listed before it is such a one, and
  none is answered only when no listed account is), and by
  `lemma_ct13_cases`, which gives the answer for seven lists written
  out, the states by their bytes.
- CT-14. The account a login made (added 2026-12-12). `login_made` takes
  the accounts of a snapshot read after `fixture login` asked the app to
  add the account, and the number of accounts the snapshot before that
  request listed. The account the login made is the one at that place,
  the first past the old list, and the answer is that place exactly when
  the snapshot lists an account there whose state is `syncing`, byte for
  byte. It is none while the list has not grown, and none while the
  account there is in another state. The answer is never another place:
  an earlier account that syncs is not the new one, and neither is the
  last of several new ones. Stated a second time by the literal clauses
  of `login_made`'s `ensures` and by `lemma_ct14_cases`, six lists
  written out.

**When `fixture login` asks** (CT-13 and CT-14). It asks `login_known`
once in a call, of a snapshot read after the app settled
([component 33](#33-the-idle-settle-rule)), with the record it holds for
the user in this root. A relaunched app lists the accounts it restores
only once its window opened and counts itself busy until then; asked of
a snapshot read earlier, `login_known` finds nothing and the user is
logged in a second time. When it answers a place, `fixture login` adds
nothing and waits for that account's ref by CT-6. When it answers none,
`fixture login` keeps the number of accounts of that same snapshot, asks
the app to add the account, and asks `login_made` of every snapshot it
reads afterwards, with that number, until it answers or the time is up.
Walked by hand: a request the app refuses, or a login that fails, puts
no account in `syncing` at that place, so the wait ends by its timeout
and nothing is recorded; a number kept from an older snapshot than the
one before the request, or a second login running in the same instance,
can put another login's account at the place, so one login runs at a
time in an instance, which the harness keeps and nothing here proves.
The `acct-id` `fixture login` records is that of the account
`login_made` answered.

Where the design did not speak, these readings were made on 2026-12-07,
for the owner to confirm. Each is what `kyubi-ctl` did unless it says
otherwise.

- Of the two refusals of CT-1 the name beside `--data-root` comes first.
  `kyubi-ctl`'s argument parser refused it before `launch` was looked
  at, so the order is the same.
- CT-2's tie between two files of the same start time goes to the one
  listed first, and the order a directory lists its files in is the
  operating system's. Two instances of one root that started in the same
  millisecond are not told apart by anything else the file holds.
- CT-4 compares whole strings. A text that is part of a longer string of
  the snapshot is not present, so `wait text` waits for a message's text
  as a whole.
- CT-5 takes the ref already parsed. Splitting `group:<id>`,
  `panel:<view>#<id>`, `panel:#<id>` and a bare number, and reading the
  number, stay in `kyubi-ctl` under EX-5; whether the view a ref names
  has to match is decided here. `kyubi-ctl` read the number after the
  last `#` and the view before the first, and took any text ending in
  `#<number>` as a panel's ref without a view. Whether the ref's grammar
  should be the core's too is [Q155](open-questions.md#for-the-user).
- CT-6 is `kyubi-ctl`'s rule as it was written: a prefix `acct:` is
  added only when it is missing.
- CT-8 compares bytes, which for two UTF-8 texts finds the same places a
  comparison of characters finds. "Ignoring case" is not the core's:
  `kyubi-ctl` puts both texts in lower case first with the standard
  library's Unicode tables (EX-3), and the function compares what it is
  given.
- CT-10 changes one thing. `kyubi-ctl` listed every node with a dialog's
  role and called the snapshot blocking when there was one, also for a
  dialog outside every panel. The owner's wording is "a panel holds a
  dialog open", so a dialog node outside every panel is not listed and
  does not block. The tree `kyubi-ctl` builds has no such node today.
  The two roles are the ones its tree uses for a panel's confirmation
  and for a module's form.
- CT-12 takes the ref already parsed, as CT-5 does: the split and the
  number stay in `kyubi-ctl` under EX-5 until
  [Q155](open-questions.md#for-the-user) is answered. It is what
  `kyubi-ctl`'s `find_panel` did. Two cases the design does not speak
  of:
  - Two panels of one number. The first in the list decides, also when a
    later one has the view the ref names, so the answer is then none. A
    layout gives each panel its own number, and `kyubi-ctl` took the
    first panel it met in the snapshot's regions.
  - A ref that names the empty view. It names that view, and finds only
    a panel whose view is the empty text. `kyubi-ctl`'s parse gives no
    view for `panel:#<id>`, so no ref it reads names the empty view.

For CT-13 and CT-14 the design says that a second login of a user "finds
it by the snapshot's account `id` and only waits until it syncs"
([testing-and-automation.md](testing-and-automation.md#test-account-control)),
and [TODO.md](../TODO.md)'s item adds "in a state other than `removed`".
Where they did not speak, these readings were made on 2026-12-12 by the
verus-specifier, for the owner to confirm:

- Nothing recorded finds nothing. `login_known` does not look for the
  user by a label or by any other field, so a root whose record is lost
  logs the user in again.
- Of two listed accounts that both have the recorded `acct-id` and are
  not `removed`, the first listed is the answer. The app gives each
  account its own `acct-id`, so a snapshot lists no such two.
- Only `removed` rules an account out. An account listed as
  `signed_out`, `error` or `locked` is found, and `fixture login` then
  waits for it to sync, which ends by its timeout if it never does. The
  login is not made again for such an account: a second account of the
  same user beside one that is signed out would be the harness's doing,
  and the design gives no rule for it.
- A state is compared byte for byte with the name the snapshot writes. A
  name in other letter case, or with a space, is another state: not
  `removed` for CT-13, so the account is kept, and not `syncing` for
  CT-14, so the login is not made yet.
- CT-14 names the new account by its place, the number of accounts
  listed before the request. That holds while the app lists accounts in
  the order they were added and keeps a removed account listed, which it
  does today (see "Not proved"). A rule that named it by an `acct-id`
  the earlier snapshot did not list would not rest on the app's order;
  it is not what `fixture login` does and not what is specified.
- A new account in `starting`, `offline` or `waiting_for_tor` is not
  made yet, and neither is one in `error`: `login_made` answers none and
  `fixture login`'s timeout ends the wait. Telling a login that failed
  from one still under way is not decided here.

**Not proved.** That `kyubi-ctl` asks: until it calls these functions
its own code decides ([TODO.md](../TODO.md)). That it reports the flags,
the subcommand and the environment variable as they are. The names
`empty` and `default` it takes for a fixture or an instance that was not
given, and the path each source turns into. That it lists every
discovery file of a root that can be read, each with the process ID and
start time the file holds; a file that cannot be read or parsed is left
out. That the scan covers every root under this worktree's fixture
parent, reports a root as answered only when its endpoint answered
`hello` to the file CT-2 chose, and names the candidates in the order of
their paths. That an instance which answered is alive in any further
sense: the single-instance lock is not designed yet
([testing-and-automation.md](testing-and-automation.md#shape)). That
`kyubi-ctl` collects every string value of the unredacted snapshot's
JSON for CT-4, the keys left out, and nothing else; that the snapshot it
reads is the app's current one. The parse of a ref (EX-5), and that the
view passed for the focused panel is that of the panel with the focus's
number in the same snapshot. The lower-casing of both texts before CT-8
(EX-3), and that the text passed is the ARIA text of the layout part.
That the action list is the one the app answered for the focused
element. That the nodes passed for CT-10 are all of the tree's, in
document order, each with whether a panel's node stands above it. The
polling around a `wait`: its interval, its timeout and the order of the
two, which are `kyubi-ctl`'s. For CT-12: that `kyubi-ctl` asks, which it
does not yet; that it passes every panel of the snapshot's layout, in
the order the snapshot lists its regions and their trees, each with the
number and view the snapshot gives; the parse of the ref (EX-5); and
that `do --panel` and `snapshot --panel` act on the panel at the place
answered and on no other. For CT-13 and CT-14: that `fixture login`
asks, which it does since 2026-12-14, and at the moments "When
`fixture login` asks" gives; that it passes every account of the
snapshot, in the snapshot's order, each with the `id` and `state` the
snapshot gives; that the record it passes is the one written for this
user in this root and for no other; that the app lists accounts in the
order they were added and keeps a removed account listed in the state
`removed` (as built on 2026-12-12 `kyubi-ui` numbers them by their place
and does both); that one login runs at a time in an instance; that the
snapshot read before the request is the newest one; and the record's
file, its reading and its writing, which are I/O.

**Effort.** Measured, not estimated: the ledger entry gives it.

### 36. Timeline list

**Purpose.** A timeline panel keeps a mirror of its timeline's rows and
a GPUI `ListState` that draws them
([ui-and-keyboard.md](ui-and-keyboard.md#the-timeline)). The account's
actor sends the rows' changes as batches of `eyeball_im::VectorDiff`s.
Three things the panel would otherwise work out with index arithmetic
are decisions over plain data, and under D15 the core's, in
`kyubi-core::timeline_list`: which call on the list follows each diff,
where the selection goes on a key and where it stands once the rows have
changed, and when the panel asks its account's actor for older rows.
Which rows the selection may rest on is KS-35 of the
[key-pool policy](#3-key-pool-policy), which this component reads.
Specified on 2026-12-07 for milestone M6 by the verus-specifier, in the
frozen-spec commit "Freeze the spec of the timeline list (TL-1 to
TL-14)" (ledger entry "Timeline list"); the verus-prover proved the
selection's functions and lemmas the same day (verified). Since
2026-12-07 `kyubi-ui`'s timeline panel calls the module: it draws its
rows through a `ListState` (`workspace/timeline_list.rs`), and until
then it drew its last 50 rows in a plain column
([TODO.md](../TODO.md)).

*Sketch (as verified on 2026-12-07; `move_selection` and `answered`
changed on 2026-12-12 and are not proved in their new form, see "The
owner's answers of 2026-12-12" below):*

```rust
pub enum ListDiff { Append { count: usize }, Clear, PushFront, PushBack, PopFront, PopBack,
                    Insert { index: usize }, Set { index: usize }, Remove { index: usize },
                    Truncate { length: usize }, Reset { count: usize } }
pub enum ListCall { Splice { start: usize, end: usize, count: usize }, Replace { index: usize },
                    Reset { count: usize }, Nothing, Unfit }
pub struct ListStep { pub call: ListCall, pub len: usize }
pub fn list_call(len: usize, diff: ListDiff) -> (step: ListStep)
    ensures step.call == spec_list_call(len, diff), step.len == spec_len_after(len, diff),
            step.call is Unfit <==> !spec_fits(len, diff),
            step.call matches ListCall::Splice { start, end, count } ==> start <= end <= len
                && step.len == len - (end - start) + count;

pub struct ListRow { pub key: u64, pub kind: RowKind }
pub enum Move { Next, Prev, Oldest, Newest }
pub struct Selected { pub place: usize, pub newest: bool }
pub fn selection_place(rows: &[ListRow], selected: Option<u64>) -> (at: Option<Selected>)
    ensures at matches Some(s) ==> spec_selected_place(rows@, selected) == Some(s.place as int),
            at is None ==> spec_selected_place(rows@, selected) is None;
pub fn move_selection(rows: &[ListRow], selected: Option<u64>, step: Move) -> (to: Option<Selected>)
    ensures to matches Some(s) ==> spec_move(rows@, selected, step) == Some(s.place as int),
            to is None ==> spec_move(rows@, selected, step) is None,
            to matches Some(s) ==> spec_rests(rows@, s.place as int),
            to is None <==> forall|i: int| 0 <= i < rows@.len() ==> !spec_rests(rows@, i);
pub fn selection_after(before: &[u64], after: &[ListRow], selected: Option<u64>) -> (to: Option<Selected>)
    ensures to matches Some(s) ==> spec_selection_after(before@, after@, selected) == Some(s.place as int),
            to is None ==> spec_selection_after(before@, after@, selected) is None,
            to matches Some(s) ==> spec_rests(after@, s.place as int),
            selected is None ==> to is None;

pub const PAGE_THRESHOLD: usize = 10;
pub struct PageSeen { pub first_visible: Option<usize>, pub selected: Option<usize> }
pub enum PageOutcome { Loaded { reached_start: bool }, Failed }
pub struct PageWatch { .. }   // private: outstanding, start_reached, stale
impl PageWatch {
    pub fn idle() -> (watch: PageWatch);
    pub fn step(&mut self, seen: PageSeen) -> (ask: bool)
        ensures ask == spec_page_due(old(self)@, seen),
                final(self)@ == spec_page_step(old(self)@, seen);
    pub fn answered(&mut self, outcome: PageOutcome)
        ensures final(self)@ == spec_page_answered(old(self)@, outcome);
    pub fn replaced(&mut self)
        ensures final(self)@ == spec_page_replaced(old(self)@);
}
```

The list has one item for each row of the mirror, in the mirror's order,
oldest first, whether the row is drawn or not: the places of this
section are places in the mirror. A `ListDiff` is one `VectorDiff` by
its variant, with the place or the count it carries; the rows it carries
stay in the shell. A `ListCall` is the call the shell makes on the
`ListState`, by the names of GPUI's calls (`gpui-pre` 0.3.14,
`src/elements/list.rs`): `splice(start..end, count)`,
`splice_focusable(index..index + 1, [handle])` for `Replace`, and
`reset(count)`. A `ListRow` is one row as the selection reads it: its
stable key in its timeline, the shell's interned integer, and what it
shows, as the shell already reports it for KS-35. The selection is kept
as the key of the selected row. A `PageSeen` is what the panel shows:
the place of the first row on screen, as the list's latest scroll event
gave it (`visible_range.start`), and none before the first such event
and once the rows have changed since it; and the place of the selected
row as it is now. A `PageOutcome` is the actor's answer to a request for
older rows, with what matrix-sdk-ui's `paginate_backwards` returned
("whether we hit the start of the timeline", 0.20.0,
`timeline/pagination.rs`, read 2026-12-07).

**Properties.**

- TL-1. The call for a diff. `list_call` takes the number of rows the
  list holds and one diff, and answers the call the design's table gives
  ([Applying VectorDiffs](ui-and-keyboard.md#applying-vectordiffs)), and
  the number of rows the list holds afterwards:

  | Diff | Call (`len` rows before it) |
  |---|---|
  | `Append { count }` | `Splice { len, len, count }` |
  | `PushBack`, `PushFront` | `Splice { len, len, 1 }`, `Splice { 0, 0, 1 }` |
  | `Insert { index }` | `Splice { index, index, 1 }` |
  | `Set { index }` | `Replace { index }` |
  | `Remove { index }` | `Splice { index, index + 1, 0 }` |
  | `PopBack`, `PopFront` | `Splice { len - 1, len, 0 }`, `Splice { 0, 1, 0 }`; `Nothing` on an empty list |
  | `Truncate { length }` | `Splice { length, len, 0 }`; `Nothing` when `length` is `len` or more |
  | `Clear` | `Reset { 0 }` |
  | `Reset { count }` | `Reset { count }` |

  A set is the one call that keeps a focus handle: the row at its place
  is replaced by one row, which takes the handle the replaced row held.

- TL-2. The call leaves the list the diff leaves. For every list of
  rows, every diff that fits it and the rows the diff carries, the list
  after the call is the list eyeball-im's `apply` leaves (0.9.1,
  `vector.rs`), row for row, and its length is the length answered. A
  splice lies inside the list and puts in exactly as many rows as the
  diff carries. Every row before its range stays at its place and every
  row after it moves by the difference, so no row the diff does not name
  is measured again. So the list and the mirror hold the same rows after
  every diff, and after every batch.

- TL-3. A diff that does not fit. An insert past the end of the list, a
  set or a remove of a place the list does not hold, and a diff that
  would make the list longer than a `usize` counts are `Unfit`: no call,
  and the same number of rows. eyeball-im panics on the first three. The
  shell asks before it applies a diff to its mirror, and applies an
  unfit diff to neither the mirror nor the list. Every clear, pop,
  truncation and reset fits.

- TL-4. Where the selection rests. The selection may rest on a row
  exactly when the core's `selectable` takes what it shows (KS-35). The
  selected row is the first row of the list with the selected key on
  which the selection may rest, and `selection_place` answers its place:
  none when nothing is selected, and none when the list holds no such
  row, so a key whose row the selection may not rest on selects nothing.
  Every answer of `selection_place`, `move_selection` and
  `selection_after` is the place of a row on which the selection may
  rest, and `move_selection` answers none exactly when the list holds no
  such row.

- TL-5. `Next` and `Prev` (`j`, `k`). From the selected row, `Next` goes
  to the nearest row after it on which the selection may rest and `Prev`
  to the nearest before it, passing over no such row. At the newest such
  row `Next` stays, and at the oldest `Prev` stays: neither wraps.

- TL-6. The ends, and no selection. `Oldest` (`g g`) goes to the first
  row on which the selection may rest and `Newest` (`shift-g`) to the
  last, whatever is selected. With nothing selected, or a selection that
  names no row of the list, `Next` and `Prev` go where `Newest` goes.
  *Superseded in part, 2026-12-12 (D82):* the last sentence holds only
  while the rows on screen are unknown; TL-18 is the rule from no
  selection.

- TL-7. The newest row. Every answer says whether it is the newest row
  on which the selection may rest: `newest` is true exactly when no such
  row stands after it. The list follows its tail only while the
  selection rests there
  ([Keyboard selection](ui-and-keyboard.md#keyboard-selection-and-focusable-rows)).

- TL-8. The selected row stays selected. `selection_after` takes the
  keys of the list's rows as they were, the rows as they are, and the
  selected key. Nothing selected stays nothing. When the list still
  holds the selected row as a row the selection may rest on, the answer
  is its place, wherever it stands now: rows added before it, removed
  around it or reset under it do not move the selection off it, and a
  row replaced by one of its own key keeps it.

- TL-9. A row that is gone. When the list no longer holds the selected
  row, or holds it as a row the selection may not rest on, the selection
  goes to the nearest row that stood after it in the list as it was and
  is left in the list as it is; when no such row is left, to the nearest
  that stood before it. A row is left when the list as it is holds a row
  of its key on which the selection may rest. So a removed message gives
  the selection to the one below it, and the newest message, removed, to
  the one above.

- TL-10. Nothing new is selected. The answer of `selection_after` is the
  selected row or a row the list held before the change: a row that is
  new to the list is never selected by a change. When no row of the old
  list is left, and when the old list did not hold the selected row, the
  answer is none. So a list that is cleared selects nothing, and stays
  without a selection when rows arrive again: matrix-sdk-ui gives the
  rows of a refilled timeline new ids (below), so none of them is a row
  the old list held.

- TL-11. The trigger. `PageWatch::step` answers whether the panel asks
  its account's actor for older rows now. It asks exactly when no
  request is outstanding, the start of the timeline is not reached, and
  the first row on screen or the selected row is among the first
  `PAGE_THRESHOLD` (10) rows of the list: fewer than ten rows stand
  before it. A panel that shows neither asks for nothing.

- TL-12. One request at a time. A step that asks leaves a request
  outstanding, and while one is outstanding no step asks, whatever the
  panel shows. Only `answered` ends it, whatever the answer says. So of
  any number of steps between two answers at most one asks, and a failed
  request is asked for again only by a later step that finds the panel
  near the start.

- TL-13. The start of the timeline. Once an answer says the start is
  reached, no step asks. `replaced`, which the shell calls when a batch
  held a clear or a reset (EF-10), forgets the start: the list then
  holds the room's newest rows alone. The start counts as reached only
  by an answer that says so to a request asked for since the list was
  last replaced. An answer nobody waits for changes nothing.

- TL-14. Totality and determinism. Every function has no precondition,
  never panics, and answers from its arguments and, for the watch, its
  own state alone.

Where the design did not speak, these readings were made on 2026-12-07,
for the owner to confirm. "As built" below is the plain column of rows
the panel drew until the shell called this component on 2026-12-07; the
panel now follows each reading.

1. The list holds every row of the mirror, drawn or not, as the design's
   table has it, so a row nothing draws is an item without height.
   Places, and the ten rows of TL-11, count mirror rows. As built, the
   panel draws only the rows the selection may rest on.
2. TL-3's refusal. The design's table gives a call for every diff.
   eyeball-im's `apply` panics on an insert past the end and on a set or
   a remove out of range (imbl 7.0.2, `vector/mod.rs`, read 2026-12-07),
   and the core never panics, so those diffs get an answer of their own.
   What the panel does next is not decided here: its mirror is then out
   of step with the actor's list until a reset replaces it
   ([TODO.md](../TODO.md)).
3. A pop of an empty list and a truncation that cuts nothing are
   `Nothing`, as `apply` leaves the list alone. An append of no rows is
   a splice of none.
4. TL-6: from no selection, `Next` and `Prev` both go to the newest row.
   As built, the navigator's rule (NV-5) sends `j` to the oldest loaded
   row, which in a list that scrolls would jump to the top of the loaded
   history and ask for more. [Q158](open-questions.md#for-the-user) asks
   the owner. *Superseded in part, 2026-12-12:* the owner answered
   (D82), and TL-18 is the rule: the oldest and the newest row on
   screen. This reading now holds only while the rows on screen are
   unknown.
5. TL-9's order: the row after, then the row before. The design says the
   selection is "re-resolved after every batch" and not what replaces a
   row that is gone.
6. TL-10: a change never selects a row that is new to the list, and a
   cleared list is left without a selection. The design says a timeline
   that has focus always has a selected row; as built, a panel has none
   until `j` or `k` is pressed. Whether a panel that loses its selection
   takes the newest row by itself is
   [Q157](open-questions.md#for-the-user). Keeping the place across a
   list built again needs the rows' events, not their keys: since
   2026-12-13 the shell passes as `before` the old keys read through the
   actor's pairs of keys of one event, so a selected event the new rows
   hold stays selected and one they lack moves by TL-9 (TODO.md's item
   on a rebuilt timeline). A cleared list, and a reset without pairs,
   still leave no selection.
7. Two rows of one key: the first on which the selection may rest is the
   selected one. The actor interns a key for each of the SDK's unique
   ids, so a mirror holds no key twice.
8. TL-11's bound is "fewer than ten rows before it", for the first row
   on screen and for the selected row alike. The design's sentence names
   the first row on screen ("within 10 items of the oldest loaded
   item"); `g g` is to "select the oldest loaded event and paginate
   backwards", which the selected row's clause gives.
9. TL-12 keeps "a request is in flight" in the core, as `ReceiptWatch`
   keeps what it handed out (SA-13): the design passed the flag in. The
   shell then cannot ask twice by losing track of its own flag.
10. TL-12: a failed request is asked for again at the next step near the
    start, with no delay of the core's. A step follows a scroll event, a
    move of the selection or a batch that changed the rows, and never an
    answer alone, so a homeserver that fails is asked once more for each
    thing the user does or each batch that arrives, never by its own
    failure and never twice at once. The first row on screen counts only
    while the rows are as they were at the scroll event that gave it:
    after a batch it is none until the list scrolls again, so a page
    that put rows in front does not ask for the next one by itself. The
    selected row's place is read anew and does count, so `g g` goes on
    loading while the oldest row stays near the start. As first frozen
    on 2026-12-07 this reading had the watch stepped after an answer
    too, which would have asked again at once after every failure; the
    functions' documentation and this section were corrected the same
    day, and no specification function or `ensures` changed.
    *Superseded in part, 2026-12-12:* the owner answered
    [Q170](open-questions.md#for-the-user) (D82), and TL-19 is the rule:
    a step does follow an answer that loaded a page, and still none
    follows a failed one.
11. TL-13: an answer to a request the list was replaced under does not
    mark the start reached, and an answer nobody waits for is ignored.
12. The rows the actor loads by itself, the first screen when a timeline
    opens and again after a clear or a reset (EF-10), are not the
    watch's requests: it neither counts them as outstanding nor learns
    from them that the start is reached.
13. Only four moves are specified. The key table's half page and page
    (`ctrl-d`, `ctrl-u`) and its first unread row (`g u`) have no action
    yet and no rule here. (Since 2026-12-12 the half page and the page
    are TL-15 to TL-17, below; `g u` still has no rule, since it needs
    the read marker's row, which no specification names yet.) An action
    that selects a row by its key (`timeline::GoToPinned`,
    `timeline::SelectThreadRoot`) stores the key, and the row's place is
    `selection_place`'s.

**The paging keys** (specified 2026-12-12 by the verus-specifier under
[D77](architecture.md#decision-records), in the frozen-spec commit
"Freeze the spec of the timeline's paging keys (TL-15 to TL-17)"; ledger
entry "Timeline list (the paging keys)"). The verus-prover proved the
function and its lemmas the same day, without a change to the
specification. The Timeline key table gives four keys that reading 13
left without a rule: "`ctrl-d` / `ctrl-u`, `pagedown` / `pageup`: half a
page / a page" ([Timeline](ui-and-keyboard.md#timeline)). They move the
selection, as `j` and `k` do, and where it goes is a decision over the
same plain data and the rows on screen. No shell code calls the function
yet, and the four keys have no action.

*Sketch (as frozen):*

```rust
pub struct Screen { pub first: usize, pub end: usize }
pub enum PageMove { HalfDown, HalfUp, Down, Up }
pub fn page_selection(rows: &[ListRow], selected: Option<u64>, screen: Option<Screen>,
                      step: PageMove) -> (to: Option<Selected>)
    ensures to matches Some(s) ==> spec_page_move(rows@, selected, screen, step) == Some(s.place as int),
            to is None ==> spec_page_move(rows@, selected, screen, step) is None,
            to matches Some(s) ==> spec_rests(rows@, s.place as int),
            to is None <==> forall|i: int| 0 <= i < rows@.len() ==> !spec_rests(rows@, i),
            to matches Some(s) ==> (s.newest <==> forall|i: int|
                s.place < i < rows@.len() ==> !spec_rests(rows@, i)),
            // From the selected row at `at`, for a key that pages down:
            at <= s.place && spec_rests_between(rows@, at + 1, s.place + 1) <= stride
                && (spec_rests_between(rows@, at + 1, s.place + 1) == stride || s.newest),
            // and for one that pages up:
            s.place <= at && spec_rests_between(rows@, s.place as int, at) <= stride
                && (spec_rests_between(rows@, s.place as int, at) == stride
                    || forall|i: int| 0 <= i < s.place ==> !spec_rests(rows@, i)),
            // From no selection: where `Next` goes, or `Prev`.
            ..;
```

`stride` above is `spec_page_stride(rows@, screen, step)`. A `Screen` is
the rows on screen when the key is pressed: the places from `first` up
to `end`, the list's visible range, in the mirror's places as everywhere
in this section. `end` may lie past the end of the list, as GPUI's own
range may (below), and the range may be empty; a place the list does not
hold counts for nothing. `None` says the panel does not know the rows on
screen.

- TL-15. A page. A page is as many rows as the selection may rest on
  among the rows on screen: a row nothing draws, and one the selection
  may not rest on, are not counted. When the rows on screen are not
  known, when the range is empty and when the selection may rest on none
  of its rows, a page is one row. `Down` and `Up` (`pagedown`, `pageup`)
  move a page. `HalfDown` and `HalfUp` (`ctrl-d`, `ctrl-u`) move half a
  page, rounded down, and at least one row. *Second statement:*
  `lemma_tl15_counting_the_rows`, the count by its steps and its bounds,
  and `lemma_tl15_a_page_is_the_rows_on_screen`, in values and bounds:
  an unknown screen, an empty range, a range of rows the selection may
  not rest on, a range inside the list and one that ends past it, and
  the halves of pages of one, four, five and seven rows.
- TL-16. A paging key moves that many rows. From the selected row the
  selection goes as many rows on which it may rest as the key's stride,
  down for `Down` and `HalfDown` and up for `Up` and `HalfUp`, each step
  to the nearest such row as `Next` and `Prev` go (TL-5). Where fewer
  such rows are left, it stops at the newest or the oldest of them: no
  paging key wraps, and at the end of the list a paging key stays. The
  answer is always a row on which the selection may rest (TL-4) and says
  whether it is the newest (TL-7). *Second statement:* the function's
  two clauses that count, written over `spec_rests_between` and not over
  the steps: between the selected row and the answer stand no more rows
  the selection may rest on than the stride, and fewer only when the
  answer is the newest such row, or the oldest;
  `lemma_tl16_paging_in_values`, nine rows with the fifth selected under
  seven screens; and
  `lemma_tl16_only_rows_the_selection_may_rest_on_count`, a list with
  rows the selection may not rest on.
- TL-17. No selection, and a page of one. With nothing selected, or a
  selection that names no row of the list, a key that pages down goes
  where `Next` goes and one that pages up where `Prev` goes (TL-6),
  whatever is on screen: the first press selects a row and does not
  page. A key whose stride is one row goes where `Next` or `Prev` goes
  from any selection. A paging key answers none exactly when the list
  holds no row on which the selection may rest. *Second statement:* the
  function's last clause and `lemma_tl17_paging_beside_next_and_prev`,
  relational, against `spec_move`.
- TL-14 covers the function: no precondition, no panic, and the answer
  depends only on the arguments.

Readings chosen on 2026-12-12 where the design does not decide, for the
owner ([Q272](open-questions.md#for-the-user)). The design's whole text
on these keys is the table's row.

14. The paging keys move the selection, and the list follows it as it
    follows `j` and `k`; they do not scroll the list under a selection
    that stays. The table's rows around them all select a row. The other
    reading, a scroll that leaves the selection, would need no rule of
    the core's.
15. A page is counted in rows the selection may rest on, among the rows
    on screen at the press, and not in pixels or in mirror rows. So a
    page down from the top row on screen lands on the row just past the
    bottom one, and no row is skipped unseen. Rows differ in height, so
    a page is not a fixed number of rows.
16. Half a page is half that count, rounded down, and never less than
    one row, so the keys always move while a row is left to move to.
17. With the rows on screen unknown a page is one row. The panel can
    always read them from its list (Not proved, below), so this is the
    answer for a list not yet laid out, and it errs on the side of the
    smallest move.
18. From no selection a paging key does what `j` or `k` does and no
    more. The other reading, select and then page, would move from a row
    the user never saw selected.
19. No paging key wraps, and none asks for older rows by itself: the
    watch reads the selected row's place after the move, as after any
    move (TL-11).

The rows on screen may be stale. GPUI reports its visible range only in
a scroll event, which a list that was never scrolled has not sent, and a
range from an earlier event names places as they were before later
batches. The rule reads the range for one number, how many rows a page
is. The row the selection leaves and the row it reaches come from `rows`
and `selected` as they are, so a stale or wrong range changes how far a
key moves and never where the selection may rest: every answer satisfies
TL-4 whatever the range. The shell should give the range as the list has
it at the press.

**The owner's answers of 2026-12-12** (D82; specified the same day by
the verus-specifier under [D71](architecture.md#decision-records) and
[D77](architecture.md#decision-records), in the frozen-spec commit
"Freeze the spec change of the timeline's first move and a loaded page
(TL-18, TL-19)"; ledger entry "Timeline list (the owner's answers to
Q158 and Q170)"). This changes two proved functions, `move_selection`
and `PageWatch::answered`. The verus-prover changed their code and
proved the change the same day, without a change to the specification.
The owner answered [Q158](open-questions.md#for-the-user): "from no
selection `j` selects the oldest row on screen (the top of the view) and
`k` the newest row on screen (the bottom), so neither jumps away from
what the user sees"; and [Q170](open-questions.md#for-the-user): "the
panel steps the watch again after an answer that loaded rows, so a page
whose rows came first does not stop loading; a failed page is still not
asked for again at once".

*Sketch of the change (as frozen):*

```rust
pub fn move_selection(rows: &[ListRow], selected: Option<u64>, screen: Option<Screen>,
                      step: Move) -> (to: Option<Selected>)
    ensures /* the clauses of 2026-12-07, with `screen` passed to `spec_move`, and for
               "from no selection, to the newest row": */
            // no selection, the rows on screen unknown: the newest row
            none_selected && (step is Next || step is Prev) && screen is None
                ==> (to matches Some(s) ==> s.newest),
            // no selection, `Next`
            none_selected && step is Next ==> (screen matches Some(seen) ==> (to matches Some(s) ==>
                (seen.first <= s.place
                    && forall|i: int| seen.first <= i < s.place ==> !spec_rests(rows@, i))
                || (s.newest
                    && forall|i: int| seen.first <= i < rows@.len() ==> !spec_rests(rows@, i)))),
            // no selection, `Prev`
            none_selected && step is Prev ==> (screen matches Some(seen) ==> (to matches Some(s) ==>
                (s.place < seen.end
                    && forall|i: int| s.place < i < seen.end ==> !spec_rests(rows@, i))
                || ((forall|i: int| 0 <= i < seen.end ==> !spec_rests(rows@, i))
                    && forall|i: int| 0 <= i < s.place ==> !spec_rests(rows@, i)))),
            // a row selected, and the ends: the rows on screen are not read
            spec_selected_place(rows@, selected) is Some || step is Oldest || step is Newest
                ==> spec_move(rows@, selected, screen, step) == spec_move(rows@, selected, None, step);
impl PageWatch {
    pub fn answered(&mut self, outcome: PageOutcome) -> (again: bool)
        ensures final(self)@ == spec_page_answered(old(self)@, outcome),   // as it was
                again == spec_steps_again(old(self)@, outcome),
                again <==> old(self)@.outstanding && !(outcome is Failed),
                outcome is Failed ==> !again;
}
```

`none_selected` above is `spec_selected_place(rows@, selected) is None`.
`screen` is the `Screen` of the paging keys (TL-15): the list's visible
range when the key is pressed, or `None`.

- TL-18. From no selection, to the rows on screen (D82, in place of
  TL-6's last sentence). With nothing selected, or a selection that
  names no row of the list, `Next` (`j`) goes to the oldest row on
  screen on which the selection may rest, and `Prev` (`k`) to the newest
  such row on screen. Where the screen holds no such row, `Next` goes to
  the nearest one after the screen and `Prev` to the nearest before it;
  where there is none on that side either, `Next` goes to the newest
  such row of the list and `Prev` to the oldest. With the rows on screen
  unknown, both go where `Newest` goes, as TL-6 had it. With a row
  selected, and for `Oldest` and `Newest`, the rows on screen are not
  read: TL-5, TL-6's first sentence and TL-7 are as they were. The
  paging keys follow, since from no selection they go where `Next` and
  `Prev` go (TL-17). *Second statement:* the function's four clauses,
  written over the places and not over `spec_first_move`;
  `lemma_tl18_from_no_selection_to_the_rows_on_screen`, which is the
  owner's sentence for any screen that holds a row the selection may
  rest on; `lemma_tl18_from_no_selection_in_values`, twelve moves on
  nine rows; and
  `lemma_tl18_a_screen_of_rows_the_selection_may_not_rest_on`.
- TL-19. A loaded page steps the watch again (D82, in place of the part
  of reading 10 that had no step after an answer). `answered` says
  whether the shell steps the watch now: exactly when the answer is to
  the outstanding request and says that the page was loaded, whether or
  not it reached the start. After a failed page it says no, so a page
  that fails is still asked for again only by something the user does or
  a batch that arrives. After an answer nobody waits for it says no. The
  step is `step`, with what the panel shows then, and TL-11 to TL-13
  decide what it asks: one request at a time, and none past the start.
  *Second statement:* the function's clause over the watch's own fields
  and the outcome, and `lemma_tl19_a_loaded_page_steps_again`, which
  traces a request through each kind of answer (accepted by Verus as
  committed, with an empty body).

Readings chosen on 2026-12-12 where the answers do not decide, for the
owner ([Q274](open-questions.md#for-the-user) for 20 and 21,
[Q275](open-questions.md#for-the-user) for 22 and 23):

20. With the rows on screen unknown, `j` and `k` from no selection go to
    the newest row, the rule until now. The panel can always read the
    rows on screen from its list, so this is the answer for a list not
    yet laid out.
21. A screen that holds no row the selection may rest on: `j` goes on
    downwards to the nearest such row and `k` upwards, and only where
    that side has none does the key turn to the other side. The answer
    names "the oldest row on screen" and such a screen has none. The
    other readings are the newest row of the list, and nothing.
22. `again` is true for every loaded page that was waited for, also one
    that reached the start (the step then asks nothing, TL-13) and one
    whose list was replaced meanwhile (the step then reads the new
    list). The core does not know whether the page's rows have arrived
    yet, so it does not tell "rows before answer" from "answer before
    rows".
23. So when the answer arrives *before* its rows, the step it causes
    reads the panel as it was before the page, and asks for the next
    page at once if the panel is still near the start. A panel that
    would have been moved away from the start by the page's own rows
    then loads one page more than it needed. This is bounded: the
    request is outstanding until its answer, the batch that brings the
    rows asks nothing meanwhile (TL-12), and each further page needs an
    answer that loaded one. A page may also load events of which the
    timeline shows no row; the step then asks for the next page, with no
    pause of the core's between them, until rows arrive or the start is
    reached. For a live timeline matrix-sdk-ui's
    `live_paginate_backwards` returns only with events or at the start
    (0.20.0, `timeline/pagination.rs`, read 2026-12-12), so each such
    page moves towards the start of the room's history; that rests on
    the library, not on a proof.

Walked through, for the rule of when the shell steps: a failed page
gives `again == false`, and no step follows by the answer; a stale
answer, to a request the list was replaced under, steps, and the step
reads the replaced list with the start forgotten, as a batch's step
would; a second answer to one request finds nothing outstanding and
steps nothing.

For `move_selection` the rows on screen must be fresh, which the paging
keys did not need. There a stale range changes only how far a key moves.
Here the range's places are the answer: after a batch that put a page in
front of the list, or a message at its end, with no scroll between, the
range of the latest scroll event names other rows, and `j` from no
selection would select a row that is not on screen, which is what D82
rules out. So the panel reads the range from its list at the press
(`ListState::logical_scroll_top` for the first row, and
`bounds_for_item` against the list's own bounds for the last), and does
not pass the range of an earlier scroll event. `PageSeen`'s rule, none
once the rows have changed, is no substitute: it would send nearly every
press to reading 20's newest row. A list that was never scrolled has
sent no scroll event and is read the same way, at the press. `None` is
for a list that is not laid out, and for nothing else. The contract
cannot say any of this: it takes the range it is given.

**Not proved.** For the change of 2026-12-12: that the panel passes the
rows on screen to `move_selection`, read from the list at the press and
never taken from an earlier scroll event (it passes `None` today, which
keeps the rule of 2026-12-07); and that it steps the watch when
`answered` says so and at no answer else (it does not step after an
answer today). For `page_selection`: that the panel has an action for
each of the four keys and asks on each press, with the mirror's rows,
the selected key and the rows on screen as the list has them then; that
the range it gives is the list's (for the paging keys alone, where a
stale range changes only the stride, `gpui-pre` 0.3.14's
`ListScrollEvent::visible_range` of the latest scroll event will do;
otherwise, and for a list that has sent none, what
`ListState::logical_scroll_top` and `bounds_for_item` give at the
press), and `None` only when the list is not laid out; and that it then
does with the answer what it does with `move_selection`'s. That
`kyubi-ui` asks: it does since 2026-12-07, and its view tests of a
selection across a splice and of one request for older rows at a time
(first run by CI) are tests, not proofs. That the panel converts each
`VectorDiff` to its `ListDiff` faithfully, asks `list_call` before it
applies the diff to its mirror, with the mirror's length or the length
the last answer gave, makes the call answered and no other, and passes
the replaced row's own focus handle on `Replace`. That GPUI's `splice`,
`splice_focusable` and `reset` do what TL-2's model says of them. That
an eyeball-im stream never carries an unfit diff, and what the panel
does when one arrives. That the rows given to `move_selection` and
`selection_after` are the mirror's, each with its key and with the kind
the panel draws it by (KS-35's conversion); that `before` holds the keys
as they were before the change, and that the panel asks
`selection_after` after every batch and also when a gate or a setting
changes what its rows show without a diff. That the panel stores the key
of the row at the place answered, gives that row the focus handle,
reveals it, and pauses or resumes following the tail by `newest`. That a
row keeps its key through a `Set` and through a `Reset` of a lagging
stream, which rests on matrix-sdk-ui (0.20.0, read 2026-12-07): an item
keeps its unique id while it is in the list; an event removed and added
again in one batch of the event cache's diffs gets its id back
(`controller/state_transaction.rs`); and a clear does not reset the
counter the ids come from (`controller/metadata.rs`), so the rows of a
refilled timeline have new ids. For the watch: that the panel keeps one
watch for each timeline it shows and a new one for a timeline built
again; that it steps the watch after a scroll event, a move of the
selection and a batch that changed the rows, and (TL-19, not built yet)
after an answer for which `answered` says so, and at no other time; that
it gives the first row on screen as the list's latest scroll event gave
it and gives none once the rows have changed since, and gives the
selected row's place as it is; that it sends one request for each step
that asks and reports that request's outcome with `answered`, a failure
included, and no other request's; that it calls `replaced` for every
batch `refills_first_screen` answers for; and that `paginate_backwards`
reports the start truthfully. Whether the timeline is "at its tail" for
a read receipt (SA-2) is not decided here: it is a fact the panel reads
from the list (`ListState::is_following_tail`, or its scroll event's
`is_following_tail`), and no rule of this section derives it from the
visible range. By the arithmetic of `gpui-pre` 0.3.14's
`StateInner::visible_range` (read 2026-12-07, not run), the range's end
is one past the item its cursor stops at and can be one more than the
number of rows, so a comparison of that end with the row count would not
say it.

**Effort.** Measured, not estimated: the ledger entry gives it.

### 37. Theme contrast

**Purpose.** "A theme validator, run on load and in CI for the
built-ins, checks text tokens against their surfaces for 4.5:1 contrast
and `focus_ring`, `border`, `accent` and the account colours for 3:1
(WCAG 2.2 SC 1.4.3 and 1.4.11). Failures are diagnostics; the theme
still loads. The contrast check is a `kyubi-core` function over 8-bit
colour channels (D15). It uses an integer table for sRGB linearization,
so it needs no floating point"
([ui-and-keyboard.md](ui-and-keyboard.md#theme-files-and-tokens)). That
function is `kyubi-core::theme::contrast_findings`, specified 2026-12-07
by the verus-specifier and proved by the verus-prover the same day
(ledger entry "Theme contrast"). No shell code calls it yet:
`kyubi-ui`'s `theme.rs` still holds M1's placeholder colours under its
own names, and the built-in themes' values wait on
[Q117](open-questions.md#for-the-user).

**Account badge shapes are not specified, because the design has none.**
This document's list of decisions without a section named "account badge
shapes and theme contrast checks" together. The badge shape was a part
of the account marker in the first design ("a badge shape: circle,
square, diamond, triangle, hexagon, … assigned in registry order"); the
review pass of the design replaced it with the marker's colour and tag
([accounts-and-crypto.md](accounts-and-crypto.md#account-markers),
[ui-and-keyboard.md](ui-and-keyboard.md#account-identity-markers)), and
ui-and-keyboard.md's table of what the core decides has read "an `auto`
account marker colour" since then. That decision is MK-1 of
[component 22](#22-account-markers-and-selection-moves), verified
2026-12-01. So the entry was a leftover name, and nothing is left of it
to specify.

*Sketch (as frozen):*

```rust
pub enum Need { Text, NonText }                       // 4.5:1 and 3:1
pub enum Token { Background, Surface, SurfaceRaised, Overlay, Text, TextMuted, TextDisabled, Link,
                 FocusRing, Border, Accent, Account(usize), HintLabelText, HintLabelBackground }
pub struct ThemeColours { /* one Rgb a token, and accounts: Vec<Rgb> */ }
pub struct ContrastFinding { pub fore: Token, pub back: Token, pub need: Need }

pub fn meets(fore: Rgb, back: Rgb, need: Need) -> (ok: bool)
    ensures ok == spec_meets(fore, back, need);
pub fn contrast_findings(theme: &ThemeColours) -> (found: Vec<ContrastFinding>)
    ensures spec_findings(*theme, found@);
```

`Rgb` is the rich-text sanitizer's colour, three 8-bit sRGB channels,
and the luminance of a colour is the sanitizer's too (`spec_luminance`,
HS-7): WCAG's 0.2126 R + 0.7152 G + 0.0722 B over the channels' linear
values, from a table of the sRGB transfer function rounded to
ten-thousandths, in hundred-millionths. `ThemeColours` holds the colour
of each token the validator reads and the account colours, `account_1`
first. A finding names a pair of tokens whose colours do not reach the
contrast asked of the pair. `Token::Account(i)` is the account colour at
palette position `i`, from 0.

**Properties.**

- BC-1. The ratio. Two colours meet the need for text exactly when
  WCAG's contrast ratio, (L1 + 0.05) / (L2 + 0.05) with L1 the luminance
  of the lighter, is at least 4.5, and the need for what is not text
  exactly when it is at least 3; in integers, 2 (L1 + 0.05) >= 9 (L2 +
  0.05), and L1 + 0.05 >= 3 (L2 + 0.05). The answer is the same
  whichever colour is drawn on the other. For text it is the sanitizer's
  check (HS-7), so a message's colour and a theme's text are judged by
  one rule. A pair that meets the need for text meets the other; black
  and white meet both; no colour meets either against itself.
- BC-2. The pairs. Checked are: each of `text`, `text_muted`,
  `text_disabled` and `link` on each of `background`, `surface`,
  `surface_raised` and `overlay`, as text; each of `focus_ring`,
  `border`, `accent` and the account colours the theme gives beside each
  of those four surfaces, as what is not text; and `hint_label_text` on
  `hint_label_background`, as text. Nothing else is checked, and no pair
  at both needs.
- BC-3. Exactly the pairs that fail. A pair is in the answer exactly
  when it is checked and its two colours do not meet its need. So a
  theme without a finding meets every pair of BC-2.
- BC-4. Once, in one order. The findings come surface by surface in the
  order of BC-2, on each surface the text tokens, then the focus ring,
  the border and the accent, then the account colours by position, and
  the hint labels last. No finding comes twice, and two lists of one
  theme's findings are the same list.
- BC-5. Determinism and totality. `meets` and `contrast_findings` have
  no precondition, never panic, and their answers depend only on their
  arguments: every colour is taken, and every number of account colours.

Readings chosen on 2026-12-07 where the design does not decide, for the
owner ([Q177](open-questions.md#for-the-user)):

- "Text tokens" are the four colours of text in the token table's Text
  group. `text_disabled` is among them, as the sentence says, although
  SC 1.4.3 itself asks no contrast of inactive components.
  `code_background` is in that group and is a fill, not a colour of
  text: it is not checked.
- "Their surfaces" are the four fills of the Surfaces group, each
  against each text token. `border` and `divider` are lines, not
  surfaces.
- The tokens asked 3:1 are checked beside the same four surfaces. These
  are the "adjacent colours" of the two focus indicators
  ([Focus rules](ui-and-keyboard.md#focus-rules)): the ring is drawn in
  `focus_ring` and the focused group's frame in `accent`.
- `hint_label_text` on `hint_label_background` is checked as text: the
  two tokens are named as a pair.
- Not checked, since the design names no pair for them: `divider`,
  `selection`, `hover`, `danger`, `warning`, `success`, the Matrix
  group's tokens, text on `code_background`, and any token a design
  language adds, such as text on `accent`.
- A theme has eight account colours. The check takes however many it is
  given and checks each; that a theme gives eight is the loader's.
- The luminance table rounds to ten-thousandths, as HS-7's does, so a
  pair within about a hundredth of a ratio may be judged either way
  against WCAG's formula in floating point. `#767676` on white (4.54:1)
  passes as text and `#777777` (4.48:1) does not.

**Not proved.** That the validator runs when a theme loads and in a test
over the built-ins, converts each token's value to the colour drawn
(opaque 8-bit sRGB: a token with alpha has to be flattened onto what is
under it first, which is the shell's), and shows each finding as a
diagnostic while the theme still loads; that the tokens are drawn where
the pairs assume; that the integer table is the sRGB transfer function
(HS-7's own gap, checked by a test against the formula in floating
point); whether a high-contrast theme should be held to more than these
ratios, which the design does not ask.

**Effort.** Measured, not estimated: the ledger entry gives it.

### 38. Member order and filter

**Purpose.** The members view lists a room's joined members through the
panel's account ([ui-and-keyboard.md](ui-and-keyboard.md#views), built
2026-12-07) in the order the SDK gave them. Which members it lists under
a filter, and in which order, is a decision over plain data, so under
D15 it is the core's, in `kyubi-core::members`. The shell agent that
built the view left it for the specifier ([TODO.md](../TODO.md), "The
members view"): "inputs each member's key, display name, power level and
creator flag, and the filter text; wanted property: the order is a
permutation of the members, total and stable, and a filter keeps exactly
the members it matches", with creators first as MSC4289 asks. Specified
2026-12-07 by the verus-specifier and proved by the verus-prover the
same day, the lemmas of MB-1 and MB-2 once the specifier had amended
them with a length bound on the members (ledger entry "Member order and
filter"). The members view calls it since 2026-12-07, once for the
membership it shows ([TODO.md](../TODO.md), the members view).

Where the view's selection is once its list has changed was left in the
shell ([TODO.md](../TODO.md), "The members view's selection when its
list changes"). It is MB-8, `selection_after`, specified on 2026-12-12
by the verus-specifier in the frozen-spec commit "Freeze the spec of the
members view's selection (MB-8)" (ledger entry "Member order and filter
(the selection after a list change)"). The verus-prover wrote its body
and proved it the same day (verified), against the frozen spec; until
the view asks it, the view's own code decides.

*Sketch (as frozen):*

```rust
pub struct MemberSeen { pub creator: bool, pub power: i64, pub name: Vec<u32> }
pub fn member_order(members: &[MemberSeen], filter: &[u32]) -> (shown: Vec<usize>)
    ensures spec_shown(members@, filter@, shown@), shown@.no_duplicates();
```

*Sketch (MB-8, as verified):*

```rust
pub fn selection_after(listed: &[u64], selected: Option<u64>) -> (place: Option<usize>)
    ensures place matches Some(at) ==> spec_selection_after(listed@, selected) == Some(at as int),
            place is None ==> spec_selection_after(listed@, selected) is None,
            selected is None ==> place is None,
            place matches Some(at) ==> at < listed@.len() && selected == Some(listed@[at as int])
                && forall|j: int| 0 <= j < at ==> selected != Some(listed@[j]),
            place is None ==> forall|j: int| 0 <= j < listed@.len() ==> selected != Some(listed@[j]);
```

`listed` holds the keys of the members the view lists now, in the order
it draws them: for each place `member_order` answered, the key the shell
interned for that member. `selected` is the key of the member that was
selected before the list changed, if one was. The answer is a place in
`listed`.

`members` are the room's members as the view read them, in the order
read. `creator` says whether the member is a creator in a room version
that gives creators power above every number
([features-and-mscs.md](features-and-mscs.md#room-version-12-consequences),
MSC4289); `power` is the member's power level; `name` is the display
name with its case folded, as code points, and empty for a member who
has none. `filter` is the filter's text, folded the same way; the shell
folds both with a library (EX-3), as it does for the palette (KT-9). The
answer holds places into `members`: the members to list, the first
first.

The *rule* puts one member before another when the first is a creator
and the second is not; or neither is a creator and the first has the
higher power level; or the two are level (both creators, or neither with
one power level) and the first's name comes first. A name comes before
no name, and two names stand in the order of their code points, a name
before any longer name that starts with it.

**Properties.**

- MB-1. The filter keeps exactly the members it matches. A member's
  place is in the answer exactly when the filter's text stands somewhere
  in the member's name. The empty filter matches every member, and a
  member without a name matches the empty filter alone. The lemma states
  this for no more members than a `usize` counts (amended 2026-12-07),
  which every list `member_order` is given is, since it takes a slice.
  The answer names a member by its place as a `usize`, and a longer list
  would have places that no `usize` names.
- MB-2. A permutation. The answer holds no place twice and none that is
  no member's. Without a filter it holds every member's place, so it is
  the members in another order. The lemma states this under MB-1's bound
  (amended 2026-12-07): places of which none comes twice are at most
  `usize::MAX + 1`, so an answer cannot hold every place of a list with
  more members.
- MB-3. Creators, then power, then name. Of two listed members the later
  one is never put before the earlier one by the rule: no member who is
  no creator stands before a creator, of two who are no creators the
  earlier has the power level that is at least as high, and of two level
  members the earlier has the name that comes first or the same name.
  Stable: two members the rule does not tell apart stand in the order
  given.
- MB-4. Total. The rule orders every two members or tells them not
  apart: no member comes before itself, of two at most one comes before
  the other, the rule carries over a member in between, and it tells two
  members apart unless they are level and have the same name or both
  none.
- MB-5. One order. Two lists that meet MB-1 and MB-3 for the same
  members and filter are the same list. So the answer does not depend on
  how it is sorted.
- MB-6. A filter does not reorder. Two members a filter keeps stand
  under it in the order they stand in without it.
- MB-7. Determinism and totality. `member_order` has no precondition,
  never panics, and its answer depends only on its arguments.
- MB-8. The selection stays on its member (added 2026-12-12). Once the
  list has changed, by a new read of the members, another filter or
  another membership shown, the selection is on the member that was
  selected, at the place the new list gives it: `selection_after`
  answers the first place of `listed` that holds the selected key. When
  the new list does not hold that member the selection is dropped, and
  nothing is selected: the answer is none, and it is none only then and
  when nothing was selected. No other member is selected in its stead,
  neither a neighbour nor the first, so the order drawn before the
  change does not bear on the answer and is not an argument. The place
  answered is what the navigator's `move_selection` starts from
  ([component 22](#22-account-markers-and-selection-moves)): after a
  drop it starts from no selection, and NV-5 then gives the first member
  for a step down and the last for a step up. `selection_after` has no
  precondition and never panics. Stated a second time by the literal
  clauses of its `ensures`; by
  `lemma_mb8_the_selection_follows_its_member`, which says what taking a
  member out of the list, or putting one back, does to the selection;
  and by `lemma_mb8_cases`, seven lists written out.

**When the view asks** (MB-8). Once for every list it is about to draw
that replaces another: after a read of the members, after a change of
the filter's text and after `]` or `[` showed another membership, with
the keys of the members that list holds, in its order, and the key it
holds as selected. It keeps the key at the place answered, or holds none
when the answer is none, and asks again before every step of the
selection, to learn the place `move_selection` starts from. Walked by
hand: a read that failed or has not answered yet draws no new list, so
the view does not ask, and the selection stays on the list still drawn;
asked with an empty list in the place of one not yet read, the answer
would be none and a refresh would drop the selection. A list from an
older read that is drawn after a newer one is asked about like any
other, and the selection it drops does not come back when the member is
listed again: the answer never names a member that was not selected. The
same holds for a filter that hides the selected member and is then
cleared.

Readings chosen on 2026-12-07 where the design does not decide, for the
owner ([Q178](open-questions.md#for-the-user)):

- TODO.md offered "by power, by name, creators first" without saying how
  they combine. They combine in that standing: creators, then the power
  level from the highest, then the name.
- A creator's power level is not read. MSC4289 puts creators above every
  number, so among themselves they stand by name.
- A member without a display name stands after the named members that
  are level with it, and an empty display name is no name.
- Names are compared by code point after the shell's case folding. No
  collation by language is applied, so "é" stands after "z".
- The filter is the folded text standing anywhere in the folded name,
  not a subsequence as the palette's query is (KT-9), and it reads the
  name alone: no user ID reaches the view, so a member cannot be found
  by its ID or its server.
- The answer names members by their place, so the member's key, which
  TODO.md listed as an input, is not one: the core does not read it.
- Members the rule does not tell apart keep the order the SDK gave them,
  which may differ between two reads.

For MB-8 the design says that "the selection stays on its member while
the list changes and is dropped when the member is no longer listed"
([ui-and-keyboard.md](ui-and-keyboard.md#views)), which is what the view
does since 2026-12-07, and [TODO.md](../TODO.md) left "none, its
neighbour by the old order, or the first" for the specifier. These
readings were made on 2026-12-12, and the owner confirmed them the same
day ([Q250](open-questions.md#for-the-user)):

- Dropped means nothing is selected. The timeline list moves a selection
  whose row is gone to the nearest row that stood after it, or else
  before it (TL-9); the members view does not, because the design's
  sentence says "dropped". The list drawn before the change is therefore
  not an argument, where TODO.md listed it as an input.
- A selection that was dropped does not come back: when a filter hides
  the selected member and is cleared again, nothing is selected.
- Nothing selected stays nothing selected. A list that gains its first
  members selects none of them; the first step does (NV-5).
- A member is its key. The shell interns one key for a user of a room,
  so a list holds a key once; of a key listed twice the first place is
  the answer.
- The function answers a place and not a key, so that one call serves
  the drawing and the step.

**Not proved.** That the shell passes the members the view is to list,
with the power level the room's power levels give each (the default for
a user they do not name) and the creator flag by the room version's
rules, which is ruma's reading in the actor and not this component's;
that a power level fits an `i64`, as the canonical JSON range does; that
the names and the filter are folded by one and the same folding (EX-3),
on which "matches" rests; that the view draws the places in the order
answered and asks again when the members or the filter change. The
frozen body places each member with a pass over the list so far, which
is quadratic; MB-5 fixes the answer, so the prover may sort otherwise.
The proof of 2026-12-07 kept the frozen body. For MB-8: that the view
asks, which it does not yet, and at the moments "When the view asks"
gives; that the keys it passes are those of the members it draws, in the
order drawn, and that one user of a room has one key and two users never
share one, which is the actor's interning; that it draws the selection
at the place answered and steps from it with `move_selection`.

**Effort.** Measured, not estimated: the ledger entry gives it.

### 39. Custom-event edits and reaction rows

**Purpose.** matrix-sdk-ui folds related events onto their target for a
closed set of kinds, and a feature module cannot add one
([features-and-mscs.md](features-and-mscs.md#limits-of-the-module-path)):
an edit of a custom event is not applied, and whether the reactions of a
custom item are filled was
[Q49](open-questions.md#settled-by-a-test-or-prototype), answered by a
test on 2026-12-14: they are, for remote reactions and their redactions.
A module that needs either aggregates itself: a service keeps the events
that relate to an item, and "the aggregation itself is a `kyubi-core`
function over plain data (D15): which responses count in a poll tally,
which edit of a custom event applies, how a reaction row is grouped".
The tally is component 26; the other two are here, in
`kyubi-core::custom_event`. Specified 2026-12-07 by the verus-specifier
and proved by the verus-prover the same day, without a change to the
specification (ledger entry "Custom-event edits and reaction rows"). No
shell code calls it: no module edits a custom event or draws a reaction
row of its own yet, and the service is not built
([TODO.md](../TODO.md)).

The rules are the Matrix specification's, read on 2026-12-07 at v1.19
([Event replacements](https://spec.matrix.org/v1.19/client-server-api/#event-replacements),
[Event annotations and reactions](https://spec.matrix.org/v1.19/client-server-api/#event-annotations-and-reactions))
in the specification's source at its `v1.19` tag
(`content/client-server-api/modules/event_replacements.md` and
`event_annotations.md`):

- a replacement is valid when it and the original have "the same
  `room_id`", "the same `sender`" and "the same `type`", neither has "a
  `state_key` property", the original does "not, itself, have a
  `rel_type` of `m.replace`", and the replacement "(once decrypted, if
  appropriate)" has "an `m.new_content` property". "If any of these
  criteria are not satisfied, implementations should ignore the
  replacement event";
- "Clients should render the content of the **most recent** valid
  replacement event. The most recent event is determined by comparing
  `origin_server_ts`; if two or more replacement events have identical
  `origin_server_ts`, the event with the lexicographically largest
  `event_id` is treated as more recent";
- a redacted edit "removes that edit revision", and redacting "the
  *original* message in effect removes the message, including all
  subsequent edits";
- "If the original event was encrypted, the replacement should be too";
- of annotations: "Multiple identical annotations (i.e., with the same
  event `type` and annotation `key`) from the same user (i.e., events
  with the same `sender`) should be treated as a single annotation";
  those "sent by ignored users should be excluded from the count"; "When
  an annotation is redacted, it is removed from the count"; and
  "Implementations should ignore any annotation event which refers to an
  event which itself has an `m.relates_to` with `rel_type: m.annotation`
  or `rel_type: m.replace`".

matrix-sdk-ui 0.20.0 does otherwise for the events it aggregates itself
(read 2026-12-07 in the cargo registry:
`timeline/controller/aggregations.rs`, `resolve_edits` and `edit_item`;
matrix-sdk-common 0.20.0, `edit_validation.rs`;
`timeline/event_item/mod.rs`, `ReactionsByKeyBySender`). It takes the
edit whose event stands last in the timeline, an edit of the account's
own that is on its way first, and checks the validity of that one edit
alone: when it is invalid no edit is applied by that pass, and the valid
edit before it is not tried. What the item then shows, its own content
or an edit applied earlier, was not read. It keeps a row's keys, and the
users under a key, in the order they were first applied, and moves the
last one into the place of one that is removed. The poll tally follows
ruma so that a poll shows one result whichever of the two tallied it;
here there is nothing to agree with, since the SDK applies no edit to a
custom type, and the service has no timeline position for an event it
back-filled. So this section follows the specification's text
([Q223](open-questions.md#for-the-user),
[Q224](open-questions.md#for-the-user)).

*Sketch (as frozen):*

```rust
pub struct Stamp<'a> { pub pending: bool, pub ts: u64, pub id: &'a [u8] }
pub struct Parent { pub room: u64, pub sender: u64, pub kind: u64, pub state: bool,
                    pub replaces: bool, pub annotates: bool, pub encrypted: bool,
                    pub redacted: bool }
pub struct EditSeen<'a> { pub stamp: Stamp<'a>, pub room: u64, pub sender: u64, pub kind: u64,
                          pub state: bool, pub new_content: bool, pub encrypted: bool,
                          pub redacted: bool }
pub struct ReactionSeen<'a> { pub stamp: Stamp<'a>, pub room: u64, pub sender: u64, pub key: u64,
                              pub redacted: bool, pub ignored: bool }
pub struct ReactionGroup { pub key: u64, pub senders: Vec<usize>, pub mine: Option<usize> }

pub fn applied_edit(parent: &Parent, own: u64, edits: &[EditSeen<'_>]) -> (applied: Option<usize>)
    ensures spec_applied(*parent, own, edits@, applied);
pub fn reaction_row(parent: &Parent, own: u64, reactions: &[ReactionSeen<'_>])
    -> (row: Vec<ReactionGroup>)
    ensures spec_row(*parent, own, reactions@, row@);
```

`Parent` is the item the related events name, as the service holds it:
the room it arrived in, its sender, its type (after decryption where it
was decrypted), whether it has a `state_key`, whether its own relation
has the `rel_type` `m.replace` or `m.annotation`, whether it arrived
encrypted, and whether it is redacted. `own` is the user of the account
the service works for. An `EditSeen` is an event whose relation names
the item with `m.replace`; `new_content` says whether its content,
decrypted where it is encrypted, has an `m.new_content`, and is `false`
for an edit that could not be decrypted. A `ReactionSeen` is an
`m.reaction` event whose relation names the item with `m.annotation`;
`ignored` says whether its sender is on the account's list of ignored
users. Rooms, users, event types and reaction keys are the shell's
interned keys: two are equal exactly when the strings are.

A `Stamp` says where an event stands in time: its `origin_server_ts` and
its event ID as bytes, or `pending` for an event of the account's own
that is still on its way, queued or sent and not yet returned by the
homeserver, whose timestamp and ID are then not read. One event is
*earlier* than another when it has arrived and the other is still on its
way; or both have arrived and it has the lower timestamp, or the same
timestamp and the ID that comes first in the order of the IDs' bytes, an
ID before any longer ID that starts with it. Of two events still on
their way neither is earlier. An event ID is ASCII, and for UTF-8 the
order of the bytes is the order of the code points, which is what
"lexicographically" is read as.

`applied_edit` answers the place in `edits` of the edit whose
`m.new_content` replaces the item's content, or `None` where the item's
own content shows. `reaction_row` answers the row's groups, the first to
draw first. A group holds its key, the places in `reactions` of the
reactions it counts, one for each user and the earliest first, so that
its count is their number, and the place among them of the account's own
reaction.

**When the service asks.** Both are functions of everything the service
holds for an item, not steps of a state: it asks again whenever that
changes (an event arrives, is redacted or decrypted; an event of the
account's own is queued, returned or cancelled; the list of ignored
users changes) and passes all it holds each time. An answer names places
in the list it was given and is good for that list alone, so the service
turns each place into the event it holds there at once and keeps no
place across a change. Two runs were walked through this before it was
frozen. An edit of the account's own is queued and its send fails: while
the send queue holds it, it is given as still on its way and its content
shows; when the queue reports it cancelled, the service drops it and
asks again, and the content before it shows. A redaction of the applied
edit arrives after the row was drawn: the service marks the edit
redacted and asks again, and the place the earlier answer named is not
read again.

**Properties.**

- CE-1. A valid edit. Only a valid edit applies: one of the item's room,
  sender and type, that is no state event, has an `m.new_content` and is
  not redacted, that is encrypted where the item arrived encrypted, and
  that is the account's own where it is still on its way.
- CE-2. No edit of what cannot be edited. No edit applies to an item
  that is redacted, to a state event, or to an item that is itself an
  edit. `applied_edit` answers `None` exactly when none of the edits is
  valid.
- CE-3. The most recent valid edit. Of the valid edits the one that
  applies is the latest: no valid edit is later than it. So a valid edit
  still on its way applies before any that arrived; of edits that
  arrived the one with the latest timestamp, and of those with one
  timestamp the one with the larger event ID. Of valid edits the order
  does not tell apart, the one given last applies: of two still on their
  way that is the one queued last, and of an event given twice it is the
  later copy.
- CE-4. The order of events. "Earlier" is a total order up to events it
  does not tell apart: no event is earlier than itself, of two at most
  one is earlier, the order carries over an event in between, and so
  does being told apart. It tells two events apart unless both are still
  on their way, or both arrived with one timestamp and one ID. Event IDs
  stand in the order of their bytes, which orders every two different
  IDs.
- CE-5. One answer. Two answers that meet CE-1 to CE-3 for the same item
  and edits are the same answer, so it does not depend on how the edits
  are searched.
- CE-6. The order given decides only between edits still on their way.
  Two lists that hold the same edits, in any order and each any number
  of times, have an answer together or not at all, and their answers are
  both still on their way, or have one timestamp and one event ID. So a
  list back-filled from `/relations`, newest first, and one built as
  events arrived give the same edit, also when both sources delivered an
  event.
- CE-7. What a row counts. A reaction is counted when the item can carry
  reactions (it is not redacted, and is itself neither an edit nor an
  annotation) and the reaction is of the item's room, not redacted, not
  sent by an ignored user, and the account's own where it is still on
  its way. Every place a row holds is a counted reaction with its
  group's key, and the row of an item that carries none is empty.
- CE-8. One count for a user and key. A row has one group for each key a
  counted reaction has, and no two groups share a key. A group holds one
  place for each user with a counted reaction of its key, whatever the
  number of that user's reactions with it: no place twice, no two places
  of one user, and for every counted reaction a place of its sender's
  under its key. The place is the user's earliest such reaction, and of
  copies the order does not tell apart the one given first. No group is
  empty, and a group holds no more places than there are reactions.
- CE-9. The earliest first. Within a group no place holds a reaction
  earlier than the place before it, the first place holds the earliest
  counted reaction with the group's key, and no group's first reaction
  is earlier than that of the group before it. A reaction that is no
  earlier than any counted one moves nothing: every group keeps its
  place, its key and its places, with at most the new place after them,
  and at most one group is new, the last. So only a reaction dated
  before one already counted, or the loss of a group's first reaction,
  changes where a group stands; the order does not follow the counts.
- CE-10. The account's own reaction. A group names a place as `mine`
  exactly when a counted reaction with the group's key is the account's
  own; the place is one of the group's and holds a reaction the account
  sent.
- CE-11. One row. Two rows that meet CE-7 to CE-10 for the same item and
  reactions are the same row, group for group and place for place.
- CE-12. The order given decides nothing once all have arrived. Take two
  lists that hold the same reactions, in any order and each any number
  of times, none still on its way, in which one event ID at one
  timestamp is one user's reaction with one key. Their rows have the
  same keys in the same order, and under each key the same users in the
  same order, by reactions with the same timestamp and ID. Reactions
  still on their way stand last, in the order given, which is the order
  they were queued in.
- CE-13. Determinism and totality. `applied_edit` and `reaction_row`
  have no precondition, never panic, and their answers depend only on
  their arguments.

Readings chosen on 2026-12-07 where the design and the specification do
not decide, for the owner. For the edit
([Q223](open-questions.md#for-the-user)):

- The most recent edit is the specification's, by timestamp and then
  event ID, and not matrix-sdk-ui's, by place in the timeline. An
  invalid edit is passed over for the valid one before it, which the SDK
  does not try. A custom item's edits may so resolve differently from an
  `m.room.message`'s in the same timeline when edits arrive out of the
  order of their timestamps.
- An edit of an item that arrived encrypted counts only if it arrived
  encrypted too. The specification says "should"; matrix-sdk-common
  0.20.0 refuses it (`ReplacementNotEncrypted`), and without the rule a
  homeserver could replace what an encrypted message shows with content
  it wrote itself. A clear item takes an edit of either kind.
- An edit that could not be decrypted is no edit until it is: its
  `m.new_content` cannot be read, so an earlier valid edit, or the
  item's own content, shows meanwhile, and nothing says that a later
  edit is waiting.
- An edit of the account's own that is still on its way is the latest,
  as matrix-sdk-ui has it, and of two the one queued last, as PL-19 has
  it for a poll response. It is believed over an edit another of the
  user's devices sent meanwhile, until its echo arrives.
- The type compared is the event's type string, so an edit sent under a
  type's unstable name does not apply to an item sent under its stable
  name.
- An item that is itself an annotation can be edited: none of the six
  conditions refuses it. The specification notes that an edit cannot
  change a reaction's relation, which leaves nothing to edit in an
  `m.reaction`; a custom annotation with content of its own is another
  matter.
- Where two edits have one timestamp and one event ID the one given last
  applies. They are the same event unless the service holds an event
  twice.

For the row ([Q224](open-questions.md#for-the-user)):

- The groups stand in the order of their earliest reactions, not of
  their counts and not of arrival. `1` … `9` toggle the nth reaction of
  the selected row
  ([ui-and-keyboard.md](ui-and-keyboard.md#timelineevent)), and an order
  by count would move a group between the look and the key press when
  someone else reacts. Element Web orders by count (from recall, not
  read for this section).
- The row counts `m.reaction` events alone, and groups them by key
  alone. The specification leaves counting each event type apart to the
  implementation; no other annotation type is specified.
- An item that is redacted has no row, as matrix-sdk-ui drops a redacted
  item's aggregations. The specification does not say.
- A reaction of the account's own that is still on its way is counted,
  and stands after every reaction that arrived.
- Of one user's several reactions with one key the earliest stands for
  the user, so a copy that arrives later does not move the user within
  the group.
- Keys are compared as the strings they are: an emoji with and without a
  variation selector are two keys.
- `mine` is a place, not a flag, so that a later rule for toggling a
  reaction can name the event to redact. That rule is not in this
  section: `RowAction` and the toggle are left as they are.

**Not proved.** That the service gives every event that relates to the
item and none that relates to another, by the relation in the event's
cleartext part, which is where the specification puts it for an
encrypted event; that it gives each event once, with the facts it holds
for it now, and drops a pending event once its echo is among those held,
or the queue reports it cancelled (CE-6 and CE-12 say what a second copy
changes: nothing for an edit, and nothing for a reaction whose copies
have the same facts); that an interned key stands for one string, and
two strings have two keys; that the room of an event is the room it was
delivered in, which a sync response and `/relations` name and the
event's own JSON need not; that the timestamps are the events'
`origin_server_ts`, which the sending server chooses, so a server can
date its users' events as it likes; that `new_content` is read from the
decrypted payload of an encrypted edit and never from its cleartext
part; that `ignored` is read from the account's `m.ignored_user_list` as
it stands when the service asks; that only `m.reaction` events with a
relation that parses, a key included, are given as reactions; that an
event given as still on its way is one the account's send queue holds,
which the core checks only as far as its sender being the account's
user. That the renderer shows the `m.new_content` of the edit answered
with the item's own relation left as it is ("Applying `m.new_content`"),
draws the groups in the order answered with each group's count, and uses
a place only for the list it was computed from. A row drawn by the
fallback for an edit stays hidden under RN-5 whether or not this section
finds the edit valid. Edits of `m.room.message` events and the reactions
of the items matrix-sdk-ui fills are the SDK's and do not pass through
here. The bodies, kept as frozen, are quadratic in the number of
reactions; CE-11 fixes the answer, so a faster body would need a proof
of its own and no new property.

**Effort.** Measured, not estimated: the ledger entry gives it.

## Order of work

**Proposed.** Every function in a verified crate verifies from its first
commit, and it lands with the `ensures` that state its documented
property ([What counts as verified](#what-counts-as-verified)). There is
no stage in which exec code lands with only Verus's default checks and
gains its properties later. A component's public signatures and
`ensures` are written first, from this document, so the shell can be
designed against them. If a proof cannot be finished, the function and
its full `ensures` stay an open, failing item, recorded in `TODO.md`,
and the user is asked. The `ensures` is never weakened to land it. Every
attempt, finished or not, adds its entry to
[verification-ledger.md](verification-ledger.md) in the same commit
([The ledger](#the-ledger)).

The order says what is attempted first, not what is attempted at all:
every component is attempted, whatever the earlier ones cost (D18).

```mermaid
flowchart LR
    p0["0. Plumbing<br/>pins, CI, empty trusted.rs,<br/>erasure job (Q13)"]
    lt["1. Workspace and layout tree<br/>LT-0 to LT-55"]
    eg["2. Network decisions<br/>EG, LA, NP, RS"]
    sr["3. Settings resolver<br/>SR-0 to SR-21"]
    id["4. Identifier parsers<br/>ID-1 to ID-12"]
    ks["5. Key-pool policy<br/>KS-17 to KS-40"]
    dn["6. Device names<br/>DN-1 to DN-13"]
    lr["7. Log redactor<br/>LR-1 to LR-7"]
    sx["8. kyubi-socks<br/>SX-1 to SX-11"]
    small["9. Smaller decisions<br/>GT, SA, NT, TM, AP,<br/>RL, KT, HS, AT, AS,<br/>PL, TH, SH"]
    isl["10. Verified islands<br/>once their shell code exists"]
    p0 --> lt
    lt --> eg
    lt --> sr
    lt --> id
    sr --> ks
    id --> ks
    id --> lr
    lt --> dn
    p0 --> sx
    lt --> small
    sr --> small
    id --> small
    sx --> isl
    sr --> isl
    small --> isl
```

0. **Plumbing first.** Pins, both trusted modules (empty), the CI jobs,
   and one verified function per crate whose `ensures` states a real
   property. The erasure build answered
   [Q13](open-questions.md#settled-by-a-test-or-prototype) on 2026-11-29
   (M0); the CI job keeps checking it.
1. **The workspace and layout tree first.** It is the hardest proof in
   the core: an inductive invariant over an arena, edits that
   restructure the tree, moves between regions and link repair. The UI
   also needs it before anything else. Its ledger entry is the first,
   and its figures are the first measurement of what D15 costs, which
   the resolver, with its easier fold, would understate. They inform
   planning, not scope (D18). The risk is front-loading the hardest
   invariant onto people still learning the tool; human-written
   skeletons for the inductive invariant are the mitigation, and the
   ledger records each one.
2. **Network decisions** next, because the egress decision (D16) gates
   every network feature and is small. They must pass before any
   third-party feature or Tor routing ships.
3. **Settings resolver.** Its security properties (SR-2 and SR-11) are
   the ones R5 and R7 lean on most, and gate evaluation, the
   notification decision and the key-pool policy take its resolved
   values.
4. **Identifier parsers**, because the key-pool policy, the redactor,
   the sanitizer and the sending-account checks use their types and
   grammars.
5. **Key-pool policy**, before [D46](architecture.md#decision-records)'s
   key pool is enabled in any build. Until its proofs pass, the pool
   stays compiled out.
6. **Device-name generator and checker**, small, any time before the
   first release ([D23](architecture.md#decision-records)).
7. **Log redactor**, after the parsers.
8. **kyubi-socks**, before Tor routing ships. It is independent of the
   others and can run in parallel from step 0.
9. **The smaller decisions** (components 8 to 12, 14 to 18 and 26 to
   28), each before the shell code that would otherwise make the
   decision. Under D15 that shell code is not written first: the
   feature-module registry, the actor's send path, the notification
   poster, the startup sequence, the room-list view, the which-key
   overlay, hint mode, the timeline renderer, the attachment upload path
   and the actor's session-change handler call the core from their first
   commit. None of them leaves the core
   ([Q67](open-questions.md#for-the-user), answered).
10. **Verified islands**, each once the shell code it would replace
    exists as a sans-IO step function, starting with the candidates in
    [Verified islands](#verified-islands). A failed attempt leaves
    tested code and a ledger entry, and does not hold up the shell.

The first component is done, like every other, when every operation
verifies in the unfocused gate run with `--no-cheating`
([No-cheating mode](#no-cheating-mode)) and passes the
[API scan](#api-safety-check), its property tests pass
([below](#property-tests-in-the-shell)), and its ledger entry is written
([The ledger](#the-ledger)).

## Property tests in the shell

A proof shows the code meets its spec. A property test checks that the
spec says what was intended, which is the one bug class proofs cannot
catch ([research/verus.md](research/verus.md)). The tests run the same
exec functions the proofs cover, built with plain `cargo`.

**Proposed: tests live in the consuming shell crates**, not in
`kyubi-core`, so the verified crates keep `vstd` as their only
dependency, and so the question of how cargo-verus treats test targets
does not arise for them. `kyubi-socks` tests live in `kyubi-tor`. An
island crate is different: it sets `verify = true` and holds its own
tests, including the tests of its trusted library specifications, so how
cargo-verus treats its test targets must be settled with the rest of
[Q50](open-questions.md#settled-by-a-test-or-prototype) before the first
island lands.

| Component | Test crate | What the tests check, written independently of the spec |
|---|---|---|
| Settings resolver | `kyubi-settings` | Random layer stacks against a naive reference resolver written from configuration.md's prose; the worked examples in configuration.md as fixed cases; "a room-scope change never alters an account-only setting" as an executable check |
| Profiles in the layout (LT-44 to LT-46) | `kyubi-ui` | `admits` against the test's own table of homes, for every kind of panel; `open_within` and `transfer_within` refusing a panel of another profile's account, of an account listed twice and of one not listed, and changing nothing; a group with one such panel at each tab; `open`'s and `transfer`'s refusals passed on; random runs of opens, transfers, closes, undos, redos, reopens and jumps over two windows of one profile and one of another, after each of which no window holds a panel of another profile's account; `close_account` after a move, with nothing bringing a panel back (`tests/layout/profiles.rs`, 2026-12-07; `kyubi-ui` itself still calls plain `open`). Since 2026-12-12 (D79) the tests of `transfer_within` and the transfers of the random runs are gone with the edit, each window is made with its profile, and `open_within` is handed none. For LT-48 to LT-51 no test that does not come from the specification is built ([TODO.md](../TODO.md), by neither Verus role) |
| A background open (LT-47, LT-52) | `kyubi-ui` | Built 2026-12-13 by neither Verus role ([D77](architecture.md#decision-records)), from ui-and-keyboard.md, accounts-and-crypto.md and the answer to Q251, in `tests/layout/background.rs`: hand-drawn workspaces with the expected arrangement written out for each case of LT-47 (a tab after the active one, the centre's most recent group with focus in a dock, a zoom, a start panel out of focus replaced and a focused one refusing, an open context left as it is, one undo step); for LT-52 a workspace of each profile with rows the test writes itself; and sixty random runs of edits with a background open after each, after which focus, the focused panel, the zoom and every group's `previous_group` are what they were and the panel is where the test's own record of focus puts it. Not tested, as nothing designs it: which refusal wins when two apply, a start panel's facts, a spent counter |
| A workspace as its description (LT-53 to LT-55) | `kyubi-ui` | Not built: `describe` is specified and proved, the shell does not call it, and its test that does not come from the specification is an open item of [TODO.md](../TODO.md), by neither Verus role |
| Workspace and layout tree | `kyubi-ui` | Random edit sequences, across regions, conserve the panel set, tile each region, leave docks unchanged under centre-wide operations, leave no dangling, cyclic or self-targeting link, and keep the focused group drawn in full, checked against an independently written model; undo and redo after random edits restore the arrangement with no stale `NodeId` resolving; hand-drawn workspaces from ui-and-keyboard.md with expected `focus_move` (edge steps included) and `open` answers |
| Key-pool policy | `kyubi-matrix` | Random profiles, account states and settings against a naive reference written from accounts-and-crypto.md's prose; integration tests with two `Client`s against a mock homeserver that the coordinator asks only the returned candidates, in order, calls `get_encryption_info` before `decrypt_event`, never asks an account of another profile, drops pooled rows when the setting turns off or the decrypting account locks, asks for confirmation on reply, quote and react and never on a receipt, that a row refused for sender trust is never pooled, and that a pooled attempt makes no backup request under `encryption.backup_download` `once`, nor under `once-and-per-message` with the proposed mapping. For KS-41 (2026-12-13, `tests/pool_confirm.rs`, by neither Verus role, D77): `asks_first` over every action, both provenances and every read of `key_pool.confirm` (`ask`, `allow`, failed, nothing read), each list built through a `match` with no wildcard, against the answer to Q138 written as code; the tests fail on the frozen spec's stub and pass on the proved body. The actor test that a pin, an unpin, a report and a reply on a pooled row go out unconfirmed under `allow` waits until the actor reads the setting ([Q284](open-questions.md#for-the-user), [TODO.md](../TODO.md)). For KS-42: none yet; the test of `SessionFetch::row_seen` and `answered` written by neither Verus role (D77) is an open item of [TODO.md](../TODO.md) |
| Identifier parsers | `kyubi-matrix` | Differential testing against ruma's parsers on random and corpus inputs, with disagreements reviewed and recorded; the spec appendix's own examples. Built for Matrix links (2026-12-05, `tests/matrix_uri.rs`): the appendix's twelve examples, the reason each refusal gets, `format` read back, and percent-decoded bytes accepted exactly when the standard library calls them UTF-8. Built for the `matrix.to` writer (2026-12-05, `tests/matrix_to.rs`): links to users, aliases, rooms and events with every list of routing servers, each compared with the text ruma's `MatrixToUri` writes and read back by both parsers. Built for ID-15 (2026-12-07, the same file): the same identifiers and routing servers written by `format`, each compared with the text ruma's `MatrixUri` writes and read back by both parsers; an action written after the routing servers; `=`, `+` and `!` as themselves, an IPv6 routing server as it stands, and `%` as `%25` where ruma leaves it. Built for the parsers (2026-12-07, `tests/uri_differential.rs`, compiled locally and first run in CI): `parse_link` against ruma's `MatrixUri::parse` and `MatrixToUri::parse` on the specification's examples, which both read alike; on 4,000 links generated with a fixed seed from identifiers, routing servers and actions in the forms both read (percent-encoding chosen byte by byte, the drafts' type names, an authority, a fragment), which both must accept and read as built; and on four mutants of each (one or two characters inserted, deleted or replaced), which both must read alike wherever both accept them, but for an action kyubi drops. Mutants one parser alone accepts are counted, not checked one by one. The disagreements found by reading both parsers' source are recorded in section 4, each with an example the test holds to its recorded answer |
| Device names | `kyubi-matrix` | Every output over many index pairs is in the reviewed word lists; typed names built from a seeded MXID, host name and user name in mixed case are flagged. For DN-9 to DN-13, by neither Verus role ([D77](architecture.md#decision-records)): `typed_name::`, the empty name, each `White_Space` character alone and mixed, invisible characters outside it, 64 and 65 bytes in characters of one to four bytes, a flagged name with no confirmation, its own and another's, and the name sent byte for byte. The test of `rename_step`'s call waits for the call ([Q261](open-questions.md#for-the-user)) |
| Log redactor | `kyubi` (the binary's log setup) | A corpus of realistic log values with seeded identifiers and tokens; a recording sink showing that every value of every JSON Lines record (fields, span fields, message) passed through the redactor and every name came out unchanged; nothing seeded survives in any value; placeholders stay readable; no event or field name in the registry matches component 4's grammars. Not built for LR-9 (where an opaque ID's span ends, 2026-12-12): values with a `!` or a `$` before a space, each control byte, the end of the value and a visible byte, opaque IDs of every length to 255 bytes and beyond, and room IDs with a domain whose localpart holds a space, each against spans worked out with the standard library's searches; an open item of [TODO.md](../TODO.md) for neither Verus role |
| kyubi-socks | `kyubi-tor` | Handshake bytes recorded from reqwest's SOCKS5 client as fixtures; random and truncated inputs; a fuzz target on `feed` |
| Gate evaluation | `kyubi-feature-api` | Server fact tables (spec version only, stable flag only, unstable flag only, a flag advertised `false`, a Tor account) against the flowchart in features-and-mscs.md |
| Sending-account checks | `kyubi-matrix`; `kyubi-ui` and the actor once the wiring exists | Built: every focus state and every send command of a small universe against references written from the prose of ui-and-keyboard.md's focus rules and accounts-and-crypto.md's send rules, with the thread of D61; for SA-9 to SA-12 (2026-12-05), every command under every outcome of reading `composer.confirm_send` in a session that has and has not confirmed a send, the run of a `first-in-session` session, and every outcome of reading a privacy setting under both kinds of permit with a notice on nowhere, in the room and in another; for SA-13 and SA-14, in `kyubi-ui` (`receipts::tests`), a watch stepped through new rows, a refocus, a reactivation, a draft typed, emptied and left for another account's room, and permits not taken; for SA-15 (2026-12-06, changed 2026-12-07 for D70), a run of sends that arrive in turn with none answered, where the first one waits throughout and every later one was refused once, and a send after the answer is held. With the wiring ([TODO.md](../TODO.md)): the focus scenarios as a `kyubi-ui` view test, and an actor test that a mismatched or relation-crossing send is refused |
| Notification decision | `kyubi-matrix` | Scenario tables from accounts-and-crypto.md: muted accounts, own-account senders, a shared event seen by two accounts, encrypted rooms under each content level; thread replies under each `threads.notify` and subscription; the badge total with a muted account and at the largest count. For NT-16 to NT-20 (2026-12-06; NT-16 again on 2026-12-07 for D69, against the rule written over 128-bit numbers, with the edges at exactly five minutes and at both ends of the clock): every pair of a session's start and an event's time from a table of the edges, with the same answer after further steps; a timed "do not disturb" over a grid of times and lengths against 128-bit arithmetic; an account's count and the badge total against 128-bit sums over lists that reach the largest count; both delivery functions on every input; the mute under each outcome of a read, for the notification and for the badge; and an actor test that an event dated more than five minutes before the session's start is not reported, and one dated exactly five minutes before it is. For NT-21 to NT-24 (2026-12-13, by neither Verus role, D77): the NT-2 table with `notifications.show_encrypted_text` on and off, the room named or not under `notifications.show_room` with an empty name among them, two accounts that agree on both settings, each setting read as a value and failed, and the room's name in what is posted, against the answer to Q136 written as code, failing on the frozen spec's bodies and passing on the proved ones; the cases that rest on a reading of [Q265](open-questions.md#for-the-user) wait ([TODO.md](../TODO.md)); the tables of NT-2 and NT-11 run with `notifications.show_encrypted_text` off, where NT-21 is the rule they were written for |
| Timing schedule | `kyubi`, `kyubi-net` (the gate delay) | Many seeds: every delay in bounds, every account once, gaps respected; every second of the gate delay's bounds reached. Built for the schedules and the phase (2026-12-05, `kyubi-net`'s `tests/timing.rs`), against a reference written from the timing table |
| Appearance resolution | `kyubi-ui` | All six combinations of setting and OS appearance |
| Network decisions | `kyubi-net`, `kyubi-ui` (links) | Every row of the egress inventory under every network policy, transport and stage, with and without a user action; a client built only from the permit's route; homeserver and proxy URL tables, onion and loopback cases included; a link table (`matrix:`, `matrix.to`, `https`, `mailto`, `magnet`, `file:`, UNC, unknown schemes, mixed case) under every policy; recorded helper event sequences (crash, crash loop, port change, a helper that cannot be started) with the expected commands; leases taken in every phase, each sent before its gate opens; policy lists for `helper_needed`. For EG-21 and EG-22 (2026-12-07, `kyubi-net`'s `tests/slots.rs`): held slots over two accounts and nine spellings of hosts under both Tor policies against a search over canonical hosts, no isolated slot under a permit of another route, a run that opens when told and ends with one slot for each pair, and every scheme under every transport against the design's sentence; for EG-23 and EG-24 (`kyubi-matrix`'s `tests/media.rs`): every reading of the preview setting under every encryption state, and every combination of a media item's facts against the design's sentences written as code; for EG-25 to EG-27 (2026-12-12) no test that does not come from the specification is built ([TODO.md](../TODO.md), by neither Verus role), and `tests/media.rs` passes every item as the account's own server's. For NP-9 (2026-12-07, `kyubi-matrix`'s `tests/policy.rs`): every policy, default policy, value of `network.require_tor`, system and value of the detection setting, for an `https` and an onion homeserver, against NP-5 read off the system in force; with detection off, the same answer as on a plain system |
| Room list | `kyubi-matrix`, `kyubi-ui` (the kept tab over batches) | One account's lists (two top-level spaces, a subspace, a room in two spaces, rooms the account left) against a naive reading of the actor's tab filter; the tab order and the kept tab; the candidates for a space edit under every combination of membership, power level and creator flags, and a permit only for an offered account; for RL-16, every kind of last change after nothing, a clear or an append, for three tabs and three lists of spaces, and in `kyubi-ui` (`nav_tab::tests`) the SDK's clear and append applied to the mirror of an account's spaces in one batch and in two, with the space kept, gone, and the last one gone; for RL-20 (`room_list::rl20_`), that the strip holds exactly when the navigator waits, and over every run of up to three batches from nine, applied to a plain list, that the strip is the list as it stood after the last batch that settled it and that the tab browsed is always one of the strip's tabs; for RL-21 and RL-22 (2026-12-13, `tests/space_parent.rs`, by neither Verus role, D77), `parent_offered` and `space_add_permit` over eleven reports of the child room (none, another account's, not joined, below, at and above the level, creators with and without unlimited power) and both choices of the add dialog, against the answer to Q146 written as code, failing on the frozen spec's stubs and passing on the proved bodies; a child room with no level for `m.space.parent`, and whether an add that asks for a parent it may not send is refused whole, are left to [Q285](open-questions.md#for-the-user), and the actor test of one event or two waits until the actor sends them itself ([TODO.md](../TODO.md)) |
| Keyboard tools | `kyubi-ui` | For the reserved chords (`conflict_tests::kt20_`, 2026-12-13, by neither Verus role): the design's five examples, each reserved on its system (`ctrl-space` on each) and found at the first keystroke of a binding whatever follows. Not written ([TODO.md](../TODO.md), "The chords the OS reserves"): the other rows of KT-20's table, the examples on the other systems and each row with one modifier more, until [Q273](open-questions.md#for-the-user) is answered; each row as a keystroke GPUI parses and every default binding of kyubi's on every system, with the loader's call. For the conflict findings (2026-12-07, `conflict_tests`): one probe of every keymap of up to two bindings from four layers and two actions, with every list of up to two matches at two depths, handled and not, pending or not, with and without a longer binding, under five facts of stack and sequence, against the table's rows written with the standard library's searches; samples of keymaps of three bindings with three matches and of two probes together; the severities against the table's two columns; and the design's situations (a module over a default at one depth, a deeper binding, kyubi's binding over the component library's, a user binding over each layer, a prefix, a key and a sequence in text, a binding in no stack). Recorded GPUI binding sets for which-key; random target counts and alphabets for hint labels, with every narrowing path. Built for hint mode (2026-12-05, `hint_tests`): fourteen target counts under five alphabets with the label length worked out apart, reading order against a sort, and every label typed letter by letter. Not built for KT-19 (hint rows, 2026-12-12): random targets with heights against rows grouped apart from the core's definition, by merging overlapping extents, with the cases of Q263 (a chain, touching edges, no height); an open item of [TODO.md](../TODO.md) for neither Verus role. `hint_tests` gives its targets a height less than the distance of its rows, so its sort by top and left is the row order too |
| Rich-text sanitizer | `kyubi-ui` | A corpus of real and hostile `formatted_body` HTML through the actual parser; the spec's examples; fuzzed node trees. Built for the fuzzing (2026-12-06, the `formatted_body` target, [testing-and-automation.md](testing-and-automation.md)). Built for the corpus (2026-12-13, `kyubi_ui::html::corpus`, compiled locally and first run in CI): 28 synthetic bodies in the shapes clients send (a reply fallback, Matrix links, the five link schemes, lists and a table, unbalanced markup) and the shapes HTML sanitizers are attacked with (`javascript:` targets in mixed case, split by an entity and behind a space; `data:`, `vbscript:`, `file:` and protocol-relative targets; an unknown `matrix:` link; event handlers; script, style, frames, objects and forms; markup in entities and comments; links in SVG and `MathML`; remote images; messages past the nesting, span and text limits, one in two-byte characters), and the fuzzer's 12 seeds, each through html5ever and `sanitize` under a plain and a high-contrast theme. Each result is checked against HS-1 to HS-8 restated over the output (kept schemes, `mxc://` images only, depth, spans, text, character boundaries, and the kept text equal to the text outside `mx-reply`, `script` and `style`, or a start of it when shortened) and, for the 28, against the links, images and text the design keeps and whether it is shortened; colours and spoilers have tests of their own. The spec's examples are the hand-built token lists of `rich_text_tests`, not run through the parser |
| Attachment decisions | `kyubi-media` | Every sniffed type gives a name in the reviewed set; original names seeded with dates, languages and counters never appear in `body` or `filename` unless kept; generated text is identical under every UI language; a corpus of photos, videos and documents with known metadata, through the real parsers, where no permit is issued for an unclean or unparsable item without a confirmation. Built for AT-9 to AT-17 (2026-12-07, `tests/processing.rs`): every combination of the action's inputs against the design's sentences written as code, with an unprocessed item's action compared with what `attachment_permit` answers; every JPEG marker code against the markers by name; PNG and WebP types and GIF blocks kept, dropped and misspelt; the `VP8X` flags for every byte; every list of up to five verdicts against a walk that stops at the first end; every orientation value against the `image` crate's `Orientation::from_exif`; and the eight blocks read back by `image`'s `Orientation::from_exif_chunk` and recognised, and not once a byte changes. Built for the processing step (2026-12-07, `tests/pipeline.rs`): synthetic JPEG, PNG, GIF, WebP, WAV, PDF, ZIP, text, WebM and TIFF files through the real parsers and the step, among them a JPEG with EXIF, a comment and trailing bytes stripped under original quality whose re-parse is clean, whose orientation block `image` reads, and which gets the permit under `refuse`, and a TIFF that no decoder takes and the step refuses. Built for the corpus (2026-12-07, `tests/corpus.rs`): 20 files written by real tools, not by kyubi (ffmpeg encoded them; ExifTool, Python's zipfile and the shell added made-up metadata, as `scripts/media-corpus.sh` records): a camera photo with a place, the device, its serial number, the owner, times, the software, a thumbnail, XMP and a comment; a motion photo with its video appended; ffmpeg's own JPEG and PNG; a screenshot PNG with text chunks and EXIF; still and animated WebP; an animated GIF with a comment; MP4 and QuickTime video with a place and the device; WebM; MP3, FLAC, Ogg, M4A and WAV with tags; a PDF with an incremental update adding its Info and XMP; a ZIP with times and comments; plain text; and a TIFF. The expectations come from what the script wrote: each file's parse as given finds each kind of thing the script put in it; under every combination of the settings, no file with metadata sent as it is gets a permit without a confirmation, a file whose parse failed (WebM, TIFF) gets none at all, a confirmation of every finding gets one exactly under `ask`, and a still image's re-encode stops with `Undecided`; a strip leaves none of the strings the script wrote; and the stripped camera photo carries kyubi's orientation block and gets the permit under `refuse`. The fixtures are made-up data, not photos of anyone's. Built for AT-18 and AT-19 (2026-12-07, `tests/saved.rs`): 347 offered names (plain, blank, each shell-interpreted extension in three spellings behind dots and spaces and after another extension) under every sniffed type and none, against the rule written with the standard library's string functions, with each answer checked not to be a name the shell interprets. Built for AT-20, AT-21, AT-23 and AT-32 by neither Verus role ([D77](architecture.md#decision-records); 2026-12-13, `tests/reencode.rs`), from steps 5 and 6 of privacy-and-security.md's Images and D85: every width and height up to 40 under every bound up to 40, read and not, with and without original quality, against the nearest whole number worked out in exact fractions; sides around 16,384 and around the largest; the design's cases; and both formats with the type each is sent as. Not yet through the real decoder and encoder, which waits on `kyubi-media`'s call and on Q305 and Q306 ([TODO.md](../TODO.md)). Built for AT-24 and AT-25 by neither Verus role (D77; 2026-12-13, `tests/found.rs`): the JFIF headers `image`'s and ffmpeg's encoders write, and the header's layout from the JFIF specification written out by hand, against `jpeg_benign`, beside a header holding a thumbnail and JFXX, EXIF, XMP, ICC, IPTC and comment segments; the corpus's camera and motion photos, files of known PNG, WebP and GIF parts and every list of up to five verdicts, their findings listed by hand, against `found_places`; and the parts `kept_places` names, which hold none. Not yet: a camera's own JFIF header, which the corpus lacks, and the cases that rest on Q297 ([TODO.md](../TODO.md)). Built for AT-26 to AT-29 by neither Verus role (D77; 2026-12-13, `tests/cleaned.rs`), from Microsoft's naming page and the owner's answer to Q162: each added extension in three spellings; paths, both separators, every C0 control character, DEL and the C1 controls; names behind an override or an isolate, answered exactly; each reserved device name in three spellings, bare and with one extension; names of 239 to 300 bytes with one-, two- and four-byte characters at the cut; each answer checked for what it may not hold, and created as a file in a folder of its own on Windows. Not yet: the exact saved names, stream names (the colon) and device names before a second extension, which wait on Q296 ([TODO.md](../TODO.md)) |
| Cross-verifying own accounts (KV-9 to KV-12) | `kyubi-matrix` | The default and an unread setting permitting nothing; a pair listed in either order and at any place; all sixteen pairs of policies with and without the second confirmation; one account, one user, and the order of the reasons; equal keys, an absent key beside every other, keys of five other lengths, and a difference at each of the 32 bytes (`tests/cross_verify.rs`, 2026-12-07; nothing cross-verifies yet). Open: the key query and the signing call taking their permits |
| The marker position (MK-2, MK-3) | `kyubi-ui` | Every registry of accounts with orders below 12 (4,096 of them, each list out of order): the position against the rank in a sorted copy, the same for the list reversed, colours of accounts fewer than eight positions apart differing; registries without a gap up to 40 accounts against `marker_colour`; every removal from every registry of orders below 10; the orders 0 and 8 as neighbours (`tests/core/markers.rs`, 2026-12-07; awaiting Q191); `Marker::new` giving the orders 0 and 8 two colours (`kyubi-ui`'s `accounts.rs`, 2026-12-07) |
| Account removal (ST-13 to ST-17) | `kyubi-matrix` | Each of the four removals run to its end against the order of the design's numbered list; a second removal refused while one runs; a ticket of another run, account or step changing nothing; a failure at every step of every plan ending the run there; every combination of the key-loss facts (`tests/removal.rs`, 2026-12-07). Each effect path taking its ticket and refusing another step's or another account's handle; a removal deleting the account's secrets, directories, settings and entry and nothing of another account, whose `order` stays; a removal run again over what is gone; a built client's directories deleted once it is dropped (`tests/removal_effects.rs`, 2026-12-07, M6 R6-A) |
| Account state | `kyubi-matrix` | Every state under every step against tables written from the prose; every run of four events from every state for AS-4 and AS-8; the states entered from `Starting`; the actor's `StateCell` driven through soft and hard rejections from every state the actor enters, publishing the core's answer each time (`tests/account_state.rs`, 2026-12-05); for AS-9 to AS-15, every state under every edge against tables written from the States diagram, and every run of four edges from every state: only an unlock, a resume or a login starts an account, a signed-out account leaves by a login alone, a paused one by a resume, a rejected token or a stop, and no account under another policy than `tor` waits for Tor (`tests/account_edges.rs`, 2026-12-07); the restore at application start takes `at_restore`, `after_bridge` and `after_server_check`, with every entry listed in the state `at_restore` gives it, a paused entry's keys unread, and a `tor` account that holds no lease waiting for Tor once its delay passed (`tests/restore.rs`, 2026-12-07); no actor takes the other edges yet. Open: a running actor against a mock server whose `UnknownToken`, soft and hard, stops sync and sending |
| Pending invites | `kyubi-matrix` | Random runs of the four inputs against a naive model written from accounts-and-crypto.md's prose: no send without a user input, without history only after a reported failure, no key for two invites; an actor test with a share made to fail that nothing is sent until a choice, that each choice sends once, and that an unknown key and a second outcome do nothing |
| Verification actions | `kyubi-matrix`, `kyubi-ui` (the panel) | Every pair of a request state and a SAS state against the table; an actor test that a command its step does not take reaches no SDK call, `Cancel` after a finished SAS included; the SDK's own flow driven to each state, checking that every action the table allows there is one the SDK call acts on. For KV-13 to KV-16, written by neither Verus role ([D77](architecture.md#decision-records)): `kyubi-matrix`'s `own_accounts::` tests, every account and other user of four IDs against every list of up to three and a list not read, and every step, action and party against the table, with an actor test that a request to another account of the profile is refused with no key query sent. `verify_direct_room::` (2026-12-13): a request to a user who shares no direct room makes no room and sends nothing, and one with a direct room is sent into it. Open: an actor test that a flow with such an account takes `Cancel` alone, and the wait of D47 once the core decides it ([TODO.md](../TODO.md)) |
| Poll tally | `kyubi-feature-polls` | Random end events and responses against ruma's `compile_poll_results`, the function matrix-sdk tallies unstable polls with, leaving out timestamps of 0; the cases MSC3381 names: a changed vote, a vote withdrawn with an empty selection, a spoiled vote, a vote after the end, an end by a user who may not end the poll, a second end; for the ballot a toggle sends, random polls, counted selections and answers against a model written with sets, and against the core's own tally: every answer of the ballot, and no other, counts the voter; toggling twice gives the ballot back; the draft check on each of its bounds, and in `kyubi-matrix` an actor test that a draft the core refuses is not sent; for a vote (2026-12-06), random polls, ends, responses, queued responses and back-fill states against a model of the tally's count for one user written apart, a second toggle before the echo that keeps the first answer, and in `kyubi-matrix` actor tests that a vote after a failed back-fill sends nothing, that a second toggle starts from the response still on its way, and that it starts from the tally again once the echo is held; for the back-fill watch (2026-12-07, in `kyubi-matrix`'s `tests/poll_backfill.rs`), every run of up to six steps from ten (ends under the running number, the one before and the one after, waits for the failure count and its neighbours, a vote) and 4,000 runs of sixty steps from a fixed generator, each step against a record of the run kept apart and against PL-20, PL-21 and PL-24; five retries and then only a vote; every second of the first wait's bounds; and the runs the stepping rule was walked through; in the actor (2026-12-07, `kyubi-matrix`'s `tests/polls.rs`), a failed back-fill asked again only after the core's wait (30 to 60 seconds after the first failure, released by the test) and a vote that then goes through, a vote on a failed poll that asks again at once and the next vote that goes through, a wait of a dropped watch that asks nothing of the next watch of the same poll, and a response the room's send queue held before the actor watched it that the next vote starts from; and in `polls.rs`'s unit tests the store's notes, reports and watches in the orders the tasks can bring them: a report before its note, a cancellation before its note, an echo matched by its transaction alone, an echo before the note, the queue's held responses before later notes, the bound on reports no note matched, and a dropped watch's end, wait and events reaching nothing; for a back-fill on the return of sync (2026-12-13, `kyubi-matrix`'s `tests/poll_return.rs`, by neither Verus role, D77), `sync_returned` over every pair of sync states, the list built through a `match` with no wildcard, a failed poll asked for again once after a return, also with its five retries spent, and 4,000 runs of sixty steps of ends, failure waits, votes, returns and return waits from a fixed generator, counting the back-fills each kind asked for against the answer to Q179 written as code, failing on the frozen spec's stubs and passing on the proved bodies; the cases that rest on a reading of [Q286](open-questions.md#for-the-user) are left out, and the actor test with a mock server waits until the actor steps the watch on a return ([TODO.md](../TODO.md)) |
| Thread rules | `kyubi-feature-threads` | Tables of subscription state, participation, mention, counts and `threads.notify` written from features-and-mscs.md's prose; random thread sets against a naive sum; a module test that no thread reply notifies when the push rules say none |
| Space hierarchy paging | `kyubi-feature-spaces` | A module test that no page of a hierarchy is requested without a permit, and that a space two accounts have joined is paged through the panel's account alone, before and after "browse as". For SH-9 to SH-13 (2026-12-06, in `kyubi-matrix`'s `tests/room_list.rs`): every state of a list's paging; every sequence of up to four rows of three rooms in three lists against a search written apart; every way to nest five expansions made one after another, for every target, against a fixed point and against the chain of each expansion's parents; the three cases of a collapse, of a removal and of an expansion. For SH-14 and SH-15 (2026-12-07, the same file): every selection over every number of rows up to eight against a count of the rows after it, and the largest numbers; `Open` and `Join` for every membership and both kinds of row against a table written from the rule's sentence |
| Registry duplicates | `kyubi-feature-api` | Random lists of keys against a naive first-seen map; the registry test of features-and-mscs.md's "Adding a module" over the linked modules; a renderer key held twice refused under both values of `debug_build`; a slash command and a default binding registered twice, refused in a debug build and dropped in a release build, and one keystroke in two contexts kept |
| Timeline filter | `kyubi-matrix` (the deny table), `kyubi-feature-api` | The pin test: every message-like type of ruma's enum is classified, and every name of `protocol_deny_list` is one ruma knows; tables of events (claimed, declared by an inactive module, an aggregation, denied, unknown) against the classification in features-and-mscs.md; a timeline test that an unknown message-like event reaches the fallback and a denied one makes no item; for the rebuild rule, a module whose item the fallback admits anyway against one whose state type only its claim admits, under each change of the gates |
| Renderer choice and fallback row | `kyubi-feature-api`, `kyubi-ui` | Every shape and holder against the matching order in features-and-mscs.md; every row of the fallback's table under each value of `timeline.unsupported_events`, with mixed lists of representations |
| Data root and the automation gate (the reveal decision) | `kyubi-automation` | A permit only when every held homeserver is on the allowlist, none for one account outside it, an empty allowlist or the platform's own directories; text shown only under a permit for text and a log value only under one for log fields, with a permit for another thing showing neither |
| The idle settle rule | `kyubi-ctl` | Fixed runs of observations: one observation never settles; a revision bump and a busy observation restart the quiet period; a quiet period of zero still takes two observations that agree; a clock set back counts as no time |
| The composer's draft (mentions and `escape`) | `kyubi-ui` | In `composer_tests`: every edit of up to two new bytes, as text and as a mention, on every mention list of every draft of up to six bytes, against a draft written as cells marked with their mention, where the rule is a splice of the cells; that no mention is cut and an edit around mentions is carried out as given; the design's cases; each fault, the first first; every composer state against the Composer table's order; and over every state a step can leave, that the fourth press of `escape` at the latest leaves the composer |
| The composer's draft (`enter`) | `kyubi-ui` | In `composer_tests` (`sl12_`, 2026-12-13, by neither Verus role): both keys with no menu and with every menu of up to three entries and every selection, a place past the end included, against the Composer table's rows read from ui-and-keyboard.md: `secondary-enter` always sends and `enter` accepts each selected entry the menu holds. `enter` on a menu with no selected entry or with a place past its end waits on [Q271](open-questions.md#for-the-user) ([TODO.md](../TODO.md), "The composer's `enter`") |
| Announcements | `kyubi-ui` | Random runs of steps on a clock that never goes back against a model that keeps the waiting senders as a list: what each step says, a wake time exactly while messages wait, polite announcements two seconds apart; the same run without its typing notices says the same; what waits is said at the wake time; the design's example, three messages from one sender |
| kyubi-ctl's decisions | `kyubi-ctl` | In `tests/decisions.rs`, each against a rule written apart from its specification: every combination of the root flags and the three states of `KYUBI_DATA_ROOT`; every list of up to four discovery files of two processes and three start times, under no `--pid`, each process's and a third's; every list of up to five scanned roots; whole strings against parts and other case for `wait text` and `gone`; the focus cases over two panels and three views; account arguments with and without `acct:`; revisions at both ends of the range; every text of up to five bytes against every pattern of up to three by a search over the text's windows; the action list; and every list of up to three nodes of six roles, under a panel and not; for CT-12 (`ct12_`), every list of up to three panels of two numbers and three views against every ref, by the standard library's search, and its tie to `wait focus`. For CT-13 and CT-14 (`ct13_`, `ct14_`, 2026-12-13, by neither Verus role, [D77](architecture.md#decision-records)): every list of up to three accounts of two `acct-id`s and three states against the recorded id, the other id and no record, and against every count from 0 to 4, by the standard library's search, from testing-and-automation.md and the comparisons `fixture login` makes today |
| Timeline list | `kyubi-matrix` | In `tests/timeline_list.rs`: every run of up to three `VectorDiff`s, places past the end included, on lists of up to three rows, where the core's call carried out on a plain list must leave what eyeball-im's own `apply` leaves in the mirror, and the core refuses exactly the diffs `apply` panics on; the design's table row by row; the selected row's place and every move on every list of up to five rows against a rule over the places the selection may rest on; the selection after a change, for every list of up to three rows over five keys against a rule written with the standard library's searches, and through eyeball-im's diffs for the cases the panel meets; and every run of up to five events of the back-pagination watch against a history of the run kept apart from the watch. Not written for the paging keys ([TODO.md](../TODO.md), "The timeline's paging keys"): every key on every list of up to six rows, every selection and every range of rows on screen, ranges that are empty or end past the list included, against a rule that walks the rows one press of `j` or `k` at a time, by an agent that has not read `spec_page_move`; it waits on [Q272](open-questions.md#for-the-user), on whose readings every expected value rests but two: an empty list, and a list with one row the selection may rest on, that row selected. Built for the second (`tl15_to_tl17_`, 2026-12-13, by neither Verus role): every list of up to six rows with one such row, under every key and every range of rows on screen or none, where the selection stays on that row. Not written for D82 ([TODO.md](../TODO.md), "The owner's answers to Q158 and Q170"): `j` and `k` from no selection for every list of up to six rows and every range of rows on screen against the owner's sentence, and runs of the watch in which each loaded answer is followed by a step and no failed one is, by an agent that has not read `spec_first_move` or `spec_steps_again`; the tests of 2026-12-07 pass no rows on screen and so still test the rule of that date |
| Theme contrast | `kyubi-ui` | In `contrast_tests`: the answer for both needs against WCAG 2.2's formula in floating point, over every pair of 270 colours and every pair of greys, a pair within a hundredth of a ratio left open; the usual examples at 4.5:1 and 3:1; the design's sentence written as a table, which a theme of one colour fails whole, in order, for 0, 1, 8 and 11 account colours, and a theme of black on white passes; and one foreground, one surface or the hint labels' background changed, which fails exactly the table's pairs for it |
| Member order and filter | `kyubi-ui` | In `member_order_tests`, against a rule written apart with the standard library, a stable sort by a key and a search over the name's windows: every list of up to two members of forty-eight kinds (both creator flags, four power levels, six names, one empty) and a sample of the lists of three, under six filters; that a filter keeps each member it matches once and no other, and that the list without a filter is a permutation; the rule's cases, the smallest and largest power level included; and that the list under a filter is the list without one with the dropped places taken out. For MB-8 (`mb8_`, 2026-12-13, by neither Verus role, [D77](architecture.md#decision-records)): every list of up to four keys out of three against no selection, each key and a key never listed, by the standard library's search, and the design's cases with the answer to Q250 |
| Custom-event edits and reaction rows | `kyubi-feature-api` | In `tests/it/custom_event.rs`, against rules written apart with the standard library (for the edit, a filter and the greatest by a key of arrival, timestamp and ID bytes; for the row, a sort, a map of each user's first reaction under a key, and a grouping): every list of up to two edits of forty-eight kinds (six stamps, valid and with each condition failing alone) and a sample of the lists of three, under six kinds of event and both as its sender and as another user; each condition alone; a clear edit of an encrypted event; the timestamp and then the ID, an ID that another starts with included; a redacted edit giving way; an edit still on its way; every arrangement of a list and the list given twice, for CE-6; every list of up to two reactions of a hundred and twenty kinds and 4,000 longer ones from a fixed generator, under four kinds of event; one count for a user and key; the earliest group first; a later reaction added to every such list, for CE-9; the account's own place; and arrangements, a reversal and a doubling of the lists CE-12 speaks of (2026-12-07; nothing calls the module yet) |

Each trusted library specification of a verified island is exercised the
same way, by a property test in the island's crate that calls the real
library function and checks the assumed postcondition
([Verified islands](#verified-islands)).

Each test names the property IDs it exercises. When a test and a proof
disagree about intent, the spec is wrong: fix the spec, re-prove, and
add the case as a fixed test.

How the unverified shell itself is tested (GPUI view tests, account
actors against a mock homeserver, the Tor helper, end-to-end runs and CI
automation) is designed in
[testing-and-automation.md](testing-and-automation.md), which is being
written. This document covers only the tests that check the core's specs
against their intent.

## CI

**Proposed** job layout. Each verification job runs on Linux x86_64 and
Windows x86_64 (both first-tier in Verus's `INSTALL.md`, per
[research/verus.md](research/verus.md)).

| Job | Runs | Fails when |
|---|---|---|
| `verus-verify` | For the root workspace and for `tor/`: download the pinned zip, check SHA-256, put it on `PATH`, then the unfocused `cargo verus verify` with `--no-cheating`, then `scripts/verus-api-check.py` | Any proof fails, any assumption appears outside `trusted.rs`, or the API scan finds a public exec function with a `requires`, an `impl Trait` return, or a public trait inside `verus!` |
| `verus-fmt` | `cargo verus fmt --check` in both workspaces, with verusfmt 0.7.4 on `PATH` | Formatting differs |
| `erasure` | Plain `cargo build` and `cargo test` of both workspaces on the same 1.100.0 toolchain, no Verus on `PATH` | Ghost code is not erased, or a shell crate cannot link the core ([Q13](open-questions.md#settled-by-a-test-or-prototype)) |
| `pins` | A script that compares `rust-toolchain.toml`, both `vstd` pins, both lockfiles and the CI release name with the release's toolchain manifest | Any pin disagrees |
| `trust-audit` | A grep over every crate that sets `verify = true` (the two verified crates and any island crate) for `assume`, `admit`, `external_body`, `assume_specification`, `external_type_specification`, `axiom`, `#[verus::trusted]`, `#[verifier::external]` and `cfg(verus_only)` outside their allowed places | One appears elsewhere (a second check behind `--no-cheating`); a diff to `trusted.rs` also needs the user's review |
| `verus-times` | `--time` output saved as an artifact | Never fails; reviewers compare it across pull requests |

*Unchecked sketch* of the `verus-verify` steps (POSIX shell, Linux; the
Windows job uses the same commands under PowerShell with
`Get-FileHash`):

```sh
V=0.2026.11.22.1ce6a59
curl -fsSLO "https://github.com/verus-lang/verus/releases/download/release/$V/verus-$V-x86-linux.zip"
echo "c955d5958877f4f907cce80aa996d4239a481984829d82e325938c7bf242b0db  verus-$V-x86-linux.zip" | sha256sum -c -
unzip -q "verus-$V-x86-linux.zip" -d "$RUNNER_TEMP/verus"
export PATH="$RUNNER_TEMP/verus/<unpacked directory>:$PATH"
rustup toolchain install 1.100.0  # the channel in rust-toolchain.toml
cargo verus verify --workspace --fwd-verus-args-to roots --check-toolchain -- --no-cheating
cargo verus verify --manifest-path tor/Cargo.toml --workspace --fwd-verus-args-to roots --check-toolchain -- --no-cheating
uv run --no-project python scripts/verus-api-check.py
```

The argument split (cargo options before `--`, Verus options after) and
the `--fwd-verus-args-to` values `all`, `roots` and `deps` are from
[cargo_verus.md][cargo-verus-guide]; `--check-toolchain` checks that the
Verus and `vstd` versions match
([research/verus.md](research/verus.md)). `--fwd-verus-args-to roots` is
there because of the `--is-vstd` conflict described under
[No-cheating mode](#no-cheating-mode). With `--workspace`, the roots are
every member, but cargo-verus attaches Verus arguments only to packages
with `verify = true`.

`cargo verus verify --workspace` runs the whole root workspace graph,
GPUI and matrix-sdk included, through the Verus compiler wrapper, which
compiles unverified crates with the pinned rustc
([research/verus.md](research/verus.md)). It works but is slow: a cold
run took 23 minutes on the development machine on 2026-11-29, against
about a minute for `-p kyubi-core`, which compiles only `vstd` and its
dependencies. CI therefore runs `just verify`, the `-p` form for
`kyubi-core`, `kyubi-socks` and, since 2026-12-07, the island crates
`kyubi-settings` and `kyubi-media`, and `just verify-heavy`, the same
form for `kyubi-matrix` and `kyubi-tor`
([Verified islands](#verified-islands))
([Q50](open-questions.md#settled-by-a-test-or-prototype)).

**Windows.** Rust's MSVC target needs the MSVC linker, and Git for
Windows puts its coreutils `link` on `PATH`, where it can shadow
`link.exe` (seen on the development machine,
[research/verus.md](research/verus.md)). The Windows jobs run their
cargo steps under PowerShell rather than Git Bash, or put the MSVC tools
directory ahead of Git's `/usr/bin` on `PATH`, and print which `link`
resolves before building. Developers on Windows need the MSVC C++ build
tools; the development machine has the Visual Studio 2022 Build Tools
with the C++ workload, installed under
[Q3](open-questions.md#for-the-user).

## Proof maintenance

**Proposed** rules for humans and coding agents working on the verified
crates.

1. **Never weaken a spec to pass a proof.** Do not remove or weaken an
   `ensures`, add or strengthen a `requires`, or change a spec
   function's meaning to make verification succeed. If a property is
   wrong, say so in the pull request, change the spec deliberately, and
   update the property list in this document in the same change.
   Reviewers diff every `spec fn`, `requires` and `ensures` against the
   base branch.
2. **Do not change exec behaviour silently.** A proof fix that changes
   what exec code does says so in the commit message.
3. **Keep the rlimit low.** The default is 10, roughly 2 seconds
   ([reference-attributes.md][attrs]). The global `--rlimit` is never
   raised in CI. A function may carry `#[verifier::rlimit(n)]` with `n`
   at most 30 and a comment saying why; above that, the proof is
   restructured. The guide's LLM chapter warns that some models set
   limits like 2000 and wait for hours
   ([llmforverusproof.md][llm-guide]).
4. **Restructure before raising limits.** The order when a proof times
   out: profile the quantifier triggers, add intermediate `assert`s,
   split the proof into lemmas
   ([breaking_proofs_into_pieces.md][split-proofs]), and only then
   consider the rlimit.
5. **Isolate flaky functions.** `#[verifier::spinoff_prover]` "Runs the
   verification of the given proof or exec function in a fresh SMT
   solver instance" ([reference-attributes.md][attrs]). That reduces
   instability from unrelated facts and lets slow functions verify in
   parallel, at some setup cost ([spinoff_prover.md][spinoff]).
6. **One lemma at a time.** Agents prove one function or lemma per task,
   then trim the proof once it verifies; LLM proofs run 2 to 3 times
   longer than needed ([llmforverusproof.md][llm-guide]). Inductive
   invariants, opaque specs and relational properties get a
   human-written skeleton first.
7. **Read vstd, do not guess.** Look up lemma names in `vstd` at the
   pinned commit; use `*final(x)` and `*old(x)` in postconditions, never
   a bare `*x`; use the iterator API from `docs/migration-iterators.md`;
   restate preconditions inside loop invariants, since loops are
   isolated by default ([research/verus.md](research/verus.md)).
8. **Keep verification fast.** The whole of `kyubi-core` should verify
   in under a minute on a CI runner. A pull request that adds more than
   10 seconds explains why.
9. **Iterate focused, finish unfocused.** Focused runs
   (`--verify-module`, `--verify-function`) are for iteration and cannot
   take `--no-cheating`. Work is done only when the unfocused gate run
   passes ([No-cheating mode](#no-cheating-mode)).
10. **Review against the property, not the proof.** Every review of a
    verified crate applies
    [What counts as verified](#what-counts-as-verified): each public
    exec function's `ensures` states its documented property, none is
    trivially true, and any change to `trusted.rs` has the user's
    review.
11. **Record every attempt.** Work on a component or an island,
    finished, failed or abandoned, adds its entry to
    [verification-ledger.md](verification-ledger.md) in the same commit.
    Human help and failures are recorded as plainly as successes
    ([D18](architecture.md#decision-records)).

Rules 12 to 17 are decided by D31 (2026-11-29,
[Q32](open-questions.md#for-the-user)); a departure from them is a
defect.

12. **Loop isolation stays on.** `loop_isolation` keeps its default,
    `true`, and each loop invariant restates what the body needs.
13. **Every loop and recursion terminates provably.** Never add
    `#[verifier::exec_allows_no_decreases_clause]`; totality is a
    property of every component.
14. **Current mutable-reference style.** Never add
    `#[verifier::deprecated_postcondition_mut_ref_style(true)]`.
15. **Module order.** Spec model, then exec types with `View` and type
    invariant, then exec functions, then property lemmas.
16. **Closed public specs.** Public spec functions are `closed` unless
    another module must unfold them.
17. **No specs on public traits.** No public trait in a verified crate
    carries a spec; behaviour that varies goes in an enum the code
    matches on.

## Expected scale

Published Verus projects, as reported by their authors
([research/verus.md](research/verus.md)):

| System | Trusted lines | Proof lines | Exec lines | Proof/code | Verification time |
|---|---|---|---|---|---|
| IronKV port (SOSP'24) | 1,613 | 4,509 | 1,533 | 2.9 | 41 s on 1 core, 18 s on 8 |
| Node Replication (SOSP'24) | 369 | 5,237 | 736 | 7.1 | 17 s, 9 s |
| Page table (SOSP'24) | 1,117 | 5,329 | 400 | 13.3 | 63 s, 34 s |
| Mimalloc (SOSP'24) | 282 | 13,703 | 3,178 | 4.3 | 262 s, 55 s |
| Persistent log (SOSP'24) | 1,284 | 2,913 | 739 | 3.9 | 12 s, 6 s |
| Atmosphere (SOSP'25) | | about 20,100 | about 6,000 | 3.32 | 3m29s on 1 thread, 1m7s on 8 |

Atmosphere took under 2.5 person-years in total, about 1.5 of them on
verification. Its flat page table reached 4.3:1 against 13.3:1 for a
recursive one, which is the reason
[D8](architecture.md#decision-records)'s layout tree is an arena.

kyubi's estimate, from the component sections:

| Component | Exec lines | Proof lines | Weeks |
|---|---|---|---|
| Workspace and layout tree | 1,400 to 2,100 | 4,800 to 9,500 | 9 to 14 |
| Settings resolver | 650 to 1,050 | 2,500 to 4,800 | 5 to 7 |
| Key-pool policy | 150 to 300 | 400 to 1,000 | 1 to 2 |
| Identifier parsers | 500 to 800 | 1,500 to 3,000 | 3 to 5 |
| Device names and checker | 100 to 200 | 300 to 700 | 1 to 2 |
| Log redactor | 300 to 500 | 1,000 to 2,500 | 3 to 4 |
| kyubi-socks | 200 to 300 | 600 to 1,500 | 2 to 3 |
| Gate evaluation | 200 to 350 | 400 to 1,000 | 1 to 2 |
| Sending-account checks | 100 to 200 | 300 to 700 | 1 to 2 |
| Notification decision | 150 to 300 | 400 to 1,000 | 1 to 2 |
| Timing schedule | 80 to 150 | 250 to 600 | 1 |
| Appearance resolution | 20 to 50 | 50 to 100 | 0.2 |
| Network decisions | 380 to 700 | 1,050 to 2,400 | 2 to 4 |
| Room list | 150 to 250 | 400 to 900 | 1 to 2 |
| Keyboard tools | 150 to 250 | 400 to 900 | 1 to 2 |
| Rich-text sanitizer | 300 to 500 | 900 to 2,000 | 2 to 3 |
| Attachment decisions | 150 to 300 | 450 to 1,000 | 1 to 2 |
| Account state | 10 to 30 | 30 to 80 | 0.2 |
| **Total** | **about 5,100 to 8,400** | **about 16,100 to 34,500** | **about 36 to 58** |

That is roughly 0.85 to 1.4 times Atmosphere's exec size, at a similar
ratio, for roughly 8 to 13 person-months of verification work. The
totals leave out the decisions listed under
[Decisions without a section yet](#decisions-without-a-section-yet) and
the verified islands, which have no estimate until their sections exist.
The trusted modules of the two verified crates are expected to stay
empty. These figures are estimates for planning, not measurements and
not budgets (D18); the ledger records the measured figures beside them
([The ledger](#the-ledger)).

## Open questions

The questions this design depends on, all held in
[open-questions.md](open-questions.md):

- For the user: [Q16](open-questions.md#for-the-user) (folding a room
  two accounts joined; RL-2), [Q121](open-questions.md#for-the-user)
  (the key request a pooled decryption can still queue; KS-17 to KS-40's
  "Not proved"), [Q31](open-questions.md#for-the-user) (the space order
  behind SR-6).
- Answered by the user: [Q67](open-questions.md#for-the-user) (how far
  D15 reaches), answered on 2026-11-29: as far as Verus can express,
  recorded as R8 and D18
  ([Reach of verification](#reach-of-verification-d18)).
  [Q19](open-questions.md#for-the-user) (calls on proxy accounts; EG-6),
  answered on 2026-12-03: never, recorded as D48, which tightens EG-6.
  [Q68](open-questions.md#for-the-user) (the `m.tz` write gate),
  answered on 2026-12-03: the opt-in setting stays, so there is no gate.
  [Q1](open-questions.md#for-the-user) (the reading of "sharing session
  keys" the key-pool policy implements), answered on 2026-11-29: yes, as
  accounts-and-crypto.md designs it.
  [Q21](open-questions.md#for-the-user) (the shape of a key-share
  opt-in), answered on 2026-12-02: no opt-in; the key pool of D46, which
  superseded KS-0 to KS-16. [Q3](open-questions.md#for-the-user)
  (installing the toolchain, the Verus release and the MSVC build
  tools), answered on 2026-11-29: installed, as
  [dependencies.md](dependencies.md#installed-on-the-development-machine)
  records.
- Settled by a test:
  [Q10](open-questions.md#settled-by-a-test-or-prototype) (pooled
  results under strict trust; KS-22) and
  [Q34](open-questions.md#settled-by-a-test-or-prototype) (re-decryption
  across the pool; KS-27);
  [Q9](open-questions.md#settled-by-a-test-or-prototype) no longer
  arises under D46,
  [Q12](open-questions.md#settled-by-a-test-or-prototype) (device names
  under OAuth), [Q14](open-questions.md#settled-by-a-test-or-prototype)
  (onion homeservers; NP-1),
  [Q43](open-questions.md#settled-by-a-test-or-prototype) (pending input
  in GPUI; KT-1),
  [Q50](open-questions.md#settled-by-a-test-or-prototype) (island crates
  that depend on matrix-sdk, arti or GPUI, and the release build;
  verifying through the whole graph was answered 2026-11-29),
  [Q58](open-questions.md#settled-by-a-test-or-prototype) (testing the
  appearance glue),
  [Q76](open-questions.md#settled-by-a-test-or-prototype),
  [Q77](open-questions.md#settled-by-a-test-or-prototype) and
  [Q78](open-questions.md#settled-by-a-test-or-prototype) (egress the
  core's decision cannot see).
- No longer needed under D46:
  [Q15](open-questions.md#waiting-on-upstream) (an in-memory key export
  and import API) and [Q61](open-questions.md#waiting-on-upstream)
  (forgetting imported sessions).

Two questions this document raised earlier are answered in
[configuration.md](configuration.md): a condition block may set only
settings whose max scope is `room`, and policy pins the result for every
merge kind, with policy files holding plain values only (SR-2, SR-4).

<!-- Upstream references. Verus links point at the release commit unless noted. -->

[release-api]: https://api.github.com/repos/verus-lang/verus/releases/tags/release/0.2026.11.22.1ce6a59
[verus-toolchain]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/rust-toolchain.toml
[manifest]: https://github.com/verus-lang/verus/blob/507b5da448e5566e2dc1471ce0fbdab08d8af31b/source/cargo-verus/toolchain-manifests/0.2026.11.22.1ce6a59.toml
[vstd-crate]: https://crates.io/api/v1/crates/vstd
[vstd-toml]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vstd/Cargo.toml
[vstd-string]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vstd/string.rs
[get-z3]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/tools/get-z3.sh
[verusfmt-crate]: https://crates.io/api/v1/crates/verusfmt
[rustup-overrides]: https://rust-lang.github.io/rustup/overrides.html
[cargo-lints]: https://doc.rust-lang.org/cargo/reference/workspaces.html#the-lints-table
[cargo-verus-guide]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/cargo_verus.md
[cargo-verus-md]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/CARGO-VERUS.md
[metadata-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/cargo-verus/src/metadata.rs
[subcommands-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/cargo-verus/src/subcommands.rs
[config-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/rust_verify/src/config.rs
[well-formed-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vir/src/well_formed.rs
[safe-api-rs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vir/src/safe_api.rs
[safe-api-tests]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/rust_verify_test/tests/safe_api.rs
[safe-api-guide]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/calling-verified-from-unverified.md
[tcb]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/tcb.md
[erasure]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/erasure.md
[features]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/features.md
[type-inv-ref]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/reference-type-invariants.md
[mut-ref]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/migration-mut-ref.md
[attrs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/reference-attributes.md
[spinoff]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/spinoff_prover.md
[split-proofs]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/breaking_proofs_into_pieces.md
[llm-guide]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/llmforverusproof.md
[spec-server-name]: https://spec.matrix.org/v1.19/appendices/#server-name
[spec-user-ids]: https://spec.matrix.org/v1.19/appendices/#user-identifiers
[spec-historical]: https://spec.matrix.org/v1.19/appendices/#historical-user-ids
[spec-room-ids]: https://spec.matrix.org/v1.19/appendices/#room-ids
[spec-aliases]: https://spec.matrix.org/v1.19/appendices/#room-aliases
[spec-event-ids]: https://spec.matrix.org/v1.19/appendices/#event-ids
[spec-matrix-uri]: https://spec.matrix.org/v1.19/appendices/#matrix-uri-scheme
[spec-mxc]: https://spec.matrix.org/v1.19/client-server-api/#matrix-content-mxc-uris
[spec-devices]: https://spec.matrix.org/v1.19/client-server-api/#device-management
[rfc1928]: https://www.rfc-editor.org/rfc/rfc1928
[rfc1929]: https://www.rfc-editor.org/rfc/rfc1929
[rfc3629]: https://www.rfc-editor.org/rfc/rfc3629#section-1
[vstd-hash]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/vstd/std_specs/hash.rs
[rust-to-vir-expr]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/rust_verify/src/rust_to_vir_expr.rs
[spec-msgtypes]: https://spec.matrix.org/v1.19/client-server-api/#mroommessage-msgtypes
[line-count]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/tools/line_count/README.md
[cuv-guide]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/calling-unverified-from-verified.md
[assume-spec]: https://github.com/verus-lang/verus/blob/1ce6a59bd72713cf486a7660097fe5ac57519617/source/docs/guide/src/reference-assume-specification.md
