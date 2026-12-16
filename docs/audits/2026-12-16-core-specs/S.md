# Batch S: settings resolver, appearance, log filter source, capture exclusion

Checkout 62a688f1. Nothing was built, run or changed there. No finding
needs a wrong body: the exec functions ensure equality with their spec
functions, so every finding is about what the spec function says or what
the shell passes, and values settle it.

## Covered

Every public exec function, its spec functions and its shell callers:

| File | Functions |
|---|---|
| `settings/chain.rs` | `SpaceChain::{none, len, is_empty, space, how, room, pinned_through}`, `space_chain` |
| `settings/layer.rs` | `block_applies`, `permits`, `Layer::duplicate` |
| `settings/stack.rs` | `LayerStack::{new, len, is_empty, layer, trust}` |
| `settings/fold.rs` | spec functions only |
| `settings/resolve.rs` | `resolve`, `inspect` |
| `settings/value.rs`, `order.rs` | `Value::{same, duplicate, is_empty_set}`, the orders, meet, union, deep merge |
| `settings/derived.rs` | `derived_policy` |
| `settings/media.rs` | `homeserver_previews`, `homeserver_invite_avatars`, `effective_autoload` |
| `settings/profile.rs` | `profile_chain`, `pick_profile` |
| `settings/edit.rs` | `expected_after`, `edited` |
| `settings/sync.rs` | `may_upload`, `sync_merge`, `padded_size` |
| `settings/seqs.rs`, `paths.rs`, `props.rs`, `settings.rs` | helpers, lemma statements, re-exports |
| `appearance.rs` | `resolve` |
| `logs.rs` | `choose_filter` |
| `capture.rs` | `capture_exclusion` |

Not covered: the proof bodies of lemmas. `homeserver_previews`,
`homeserver_invite_avatars`, `effective_autoload`, `pick_profile` and
the sync functions have no shell caller yet, so only their contracts
were judged.

No finding in `chain.rs`, `stack.rs`, `derived.rs`, `edit.rs`,
`paths.rs`, `props.rs`, `logs.rs`, `capture.rs`, or in the spec of
`appearance.rs`.

## Findings

### S-1. WRONG, shell. Marking a thread read ignores the room's own receipt setting

- **Where.** `Workspace::mark_read`,
  `crates/kyubi-ui/src/workspace/threads.rs:1637`. It resolves
  `privacy.receipts.public` with `Place::Account` and sends the answer
  as `ThreadCommand::MarkRead { public }`; the actor's `mark_read`
  (`crates/kyubi-matrix/src/account/threads.rs:933`) uses it unchanged.
  The command field's own comment (line 363) says "for the room".
- **Design.** `configuration.md:1067`: "`privacy.receipts.public` |
  **`false`**, `true` | room | replace | ordered". `architecture.md`,
  D54: "A setting whose max scope is `room` … resolves for a room only
  with the room's inputs: its ID, its condition facts and its space
  graph." `implementation/matrix-sdk.md:326`:
  "`ReceiptType::ReadPrivate` unless the setting resolves true for
  (account, room)".
- **Input.** The account file says `privacy.receipts.public = true` and
  room R's table says `false`. The user marks a thread in R read.
- **Given.** `resolve` gets no room layer and no room facts, so it
  answers `true` and a public `m.read` receipt goes to R's members and
  their servers. A `[dm]`, `[encrypted]` or `[public]` block or a space
  table that says `false` is ignored the same way.
- **Wanted.** `false`, so `m.read.private`. The automatic receipt for
  the same room (`account/receipts.rs:187`) does resolve for the room
  and sends a private one.
- **Confidence.** High. **Wrong body.** None.
- **Known.** No. TODO.md's moved decision of 2026-12-05
  (`threads::MarkRead` asks SA-9's `receipt_public`) is about who
  decides over the read value, and Q135 about the permit; neither names
  the scope the value is read at. (`verification.md:6109` still says the
  call is missing, which is stale.)

### S-2. WRONG, shell. A `[thread]` block never applies

- **Where.** `block_applies` (`settings/layer.rs:721`) is right, but no
  caller ever passes `Facts { thread: true, .. }`. `read_inputs`
  (`crates/kyubi-matrix/src/account/room_settings.rs`, from line 173)
  and `no_room_facts` (`crates/kyubi-settings/src/store.rs:252`) both
  fix `thread: false`. `read_inputs` also serves the automatic receipt
  of a thread timeline (`account/receipts.rs:187` and `:246`).
- **Design.** `configuration.md`, the initial set: "`[thread]` | The
  lookup is for a thread panel | the panel's own kind | no | trusted".
  `verification.md` SR-18: "`block_applies` evaluates each condition of
  the initial set from the context's facts as that table defines it."
- **Input.** The account file says `privacy.receipts.public = true` and
  `"[thread]": { "privacy.receipts.public": false }`. A thread panel is
  read to its end.
- **Given.** The block is inactive, the value is `true`, and the
  thread's receipt is public.
- **Wanted.** The block holds, so `false` and a private receipt. The
  settings files accept `[thread]`
  (`kyubi-settings/src/convert.rs:184`).
- **Confidence.** High. **Wrong body.** None.
- **Known.** No.

### S-3. WRONG. The profile `default` may extend another

- **Where.** `climb` and `spec_profile_chain` (`settings/profile.rs:65`,
  `:89`), so `profile_chain` (`:262`).
- **Design.** `configuration.md:458`: "A profile without `extends` sits
  directly on the application scope. `default` may not have `extends`."
- **Input.** `profiles/default` has `extends = "private"`, `private` is
  declared with no base, and the active profile is `default`.
- **Given.** The spec requires `[private, default]`. With
  `work extends default` it requires `[private, default, work]`.
- **Wanted.** `[default]` and `[default, work]`.
- **Shell.** Nothing stops it. `kyubi-settings/src/read.rs:259` accepts
  `extends` in every profile file without looking at its name, and
  `store.rs:1019` passes it on. SR-16 does not mention the rule, so the
  property section has the same gap. Every window on `default`, or on a
  profile that extends it, then takes the values of `private`. Profile
  layers are trusted, so loosening ones count.
- **Confidence.** High. **Wrong body.** None; the proved body does it.
- **Known.** Partly. TODO.md, open item "The settings store over the
  core's layer model", lists "the rule that `default` has no `extends`"
  as left. It treats it as a diagnostic that waits on the core saying
  whether the chain was cut; it does not say that the proved chain
  follows the key.

### S-4. WRONG, shell. `appearance.mode` has no effect

- **Where.** `appearance::resolve` (`appearance.rs:60`) is right. Both
  callers pass the constant `AppearanceMode::System`:
  `crates/kyubi-ui/src/workspace.rs:446`, whose comment says the setting
  "is `system` until settings exist", and
  `crates/kyubi-ui/src/lib.rs:81`.
- **Design.** `verification.md` AP-1: "`light` and `dark` return
  themselves whatever the OS says". `ui-and-keyboard.md`, Following the
  OS: "the setting `system | light | dark` and the OS appearance
  `light | dark` in, the theme mode out".
- **Input.** `appearance.mode = "dark"` on a light OS.
- **Given.** The light theme. The setting is registered
  (`kyubi-settings/src/groups.rs:58`) and the settings editor offers it,
  but no shell code reads it.
- **Wanted.** The dark theme.
- **Confidence.** High. **Wrong body.** None.
- **Known.** No. TODO.md's done item "A GPUI shell" covers only
  following the OS, and the open theme items do not name the setting.

### S-5. WRONG. `inspect` names a layer that did not give the value

- **Where.** `tstep` (`settings/fold.rs:242`; the `Meet` branch keeps
  `winner: t.winner`) and `active_role` (`:300`), so `inspect`
  (`settings/resolve.rs:382`).
- **Design.** `verification.md` SR-8: "Its `winner` names the layer
  whose value was returned (for `replace` and `tighten-only`)".
  `configuration.md:1716`: "layer the value came from; None means
  default".
- **Input 1.** Worked example 1: `privacy.url_previews.client_fetch`,
  application `true`, profile `private` `false`, account `true`.
  **Given:** value `false`, winner the application layer, whose value is
  `true`; the profile is `Met { tightened: true }`. **Wanted:** winner
  the profile.
- **Input 2.** Worked example 3: `privacy.media.autoload`, default
  `joined`, only the account's `[public]` block says `never`. **Given:**
  value `never` and no winner, which by the design means the default,
  and the default is `joined`. **Wanted:** winner the `[public]` block.
- **What the user sees.** `kyubi-ui/src/settings_editor.rs:485` writes
  `origin` from the winner, so the row says the value comes from the
  application file, or from "default", when it does not.
- **`clamped_by`.** Two sentences differ here. SR-3 puts a layer whose
  looser value was not applied into `clamped_by`; SR-8 and
  `configuration.md:1717` put only "the layers whose meet changed the
  result" there. In input 1 the account layer is clamped under SR-3 and
  not under SR-8. The spec records both facts apart, but the editor
  shows either as "limited by". That part is a doubt for the owner.
- **Confidence.** High for `winner`, medium for `clamped_by`.
  **Wrong body.** None; the proved body does it.
- **Known.** No.

### S-6. DOUBT, shell. A fact that could not be read skips a tightening block

- **Where.** `Facts` (`settings/layer.rs:428`) has two-valued `direct`
  and `encrypted`; `cond_holds` (`:82`). `account/room_settings.rs:181`
  passes `room.is_direct().await.unwrap_or(false)` and
  `room.encryption_state().is_encrypted()`, which is `false` for
  matrix-sdk 0.20.0's `EncryptionState::Unknown`.
- **Design.** `configuration.md` handles the unknown case for one
  condition only: `[public]` holds when the join rule "is unknown". It
  is silent for `[dm]` and `[encrypted]`.
- **Input.** Account `privacy.receipts.public = true` with
  `"[encrypted]": { "privacy.receipts.public": false }`, and a receipt
  in a room whose encryption state is not yet known.
- **Given.** The block does not hold and the receipt is public.
- **Wanted.** Not stated. `[dm]` and `[encrypted]` are untrusted, so a
  block on a security-ordered setting can only tighten it, and treating
  unknown as holding would be the safe side. For a setting with no order
  neither side is safe.
- **Confidence.** High on the behaviour, medium that it matters: how
  often the SDK reports `Unknown` at that moment was not measured.
  **Wrong body.** None.
- **Known.** No. Q265 settles the unknown case for notifications alone
  (NT-21 to NT-24), not for condition blocks.

### S-7. DOUBT. A session or command-line value can loosen a `tighten-only` setting

- **Where.** `step_kind` (`settings/fold.rs:153`): the first trusted
  layer is the anchor, whatever its scope. `spec_permits`
  (`settings/layer.rs:279`) lets it through.
- **Design.** It says both. `configuration.md:305`, session: "A
  tighten-only setting can only be tightened here, like any layer after
  the first", and the fold's notes: "**Session** is trusted. It replaces
  `replace` settings and only tightens `tighten-only` ones." The
  pseudo-code and "The first trusted layer that defines a tighten-only
  setting sets it, even to a less safe value than the default" make a
  session layer the anchor when no file sets the key.
- **Input.** `--set encryption.receive_from=any-device` with no file
  setting it; the default is stricter.
- **Given.** `any-device`.
- **Wanted.** By the session sentences, the default.
- **Reach.** No registered `tighten-only` setting has `session = true`,
  so today only the command line gets there.
- **Confidence.** Medium. **Wrong body.** None.
- **Known.** No.

### S-8. WEAK. `pick_profile` cannot answer for a window opened from another

- **Where.** `spec_pick_profile` (`settings/profile.rs:98`),
  `pick_profile` (`:349`).
- **Design.** `configuration.md:508`: "`kyubi-core` picks the profile
  from them. A new window opened from an existing one inherits that
  window's profile."
- **Input.** A window is opened from one that shows `work`; it is not
  the first, nothing is saved for it, and `window.default_profile` is
  unset.
- **Given.** `BuiltIn`, so `default`. The function has no argument for
  the opening window and SR-16 does not mention it.
- **Wanted.** `work`.
- **Reach.** No shell caller yet. A caller could handle the case before
  asking, but that puts the decision outside the core (D15).
- **Confidence.** Medium. **Wrong body.** None; the input is missing.
- **Known.** No. TODO.md lists "each window's profile" as shell work,
  without this rule.

### S-9. DOUBT. A homeserver media setting changed in kyubi may not take effect

- **Where.** `first_present` (`settings/media.rs:23`), so
  `homeserver_previews` and `homeserver_invite_avatars`.
- **Design.** `verification.md` SR-19: "the stable event type read
  before the unstable one". `configuration.md`, on matrix-sdk 0.20.0:
  "Its setters write only the unstable type"; kyubi edits through them.
  The design states both and not what follows from them.
- **Input.** Another client wrote the stable global event with
  `media_previews: on`. The user sets `off` in kyubi, which writes the
  unstable event.
- **Given.** `On`: the choice is stored and never read.
- **Wanted.** Not stated; a user would expect `Off`.
- **Reach.** No shell caller yet.
- **Confidence.** Medium. The SDK source was read, not run.
  **Wrong body.** None.
- **Known.** No. TODO.md, "Previews and media ask the core first", is
  the item that would build the caller.

### S-10. DOUBT. A room's leftover event can turn invite avatars back on

- **Where.** `homeserver_invite_avatars` (`settings/media.rs:198`).
- **Design.** `configuration.md:1895` gives it "max scope account" and
  also "the spec's rule (room event, then global, then `on`)". Spec
  main, media preview configuration, says that where room account data
  is not available, "such as for rooms the user has been invited to but
  has not joined, clients MUST use the global account data event alone".
- **Input.** Room account data from an earlier membership says
  `invite_avatars: on`, the global event says `off`, and the user is
  invited again.
- **Given.** `On`.
- **Wanted.** `Off`, by the account scope and by the spec's rule for
  invites. The contract does not tell the caller to pass no room event.
- **Reach.** No shell caller yet. The default `joined` for autoload
  still holds the avatar back.
- **Confidence.** Low-medium. **Wrong body.** None.
- **Known.** No. The same TODO.md item would build the caller.

### S-11. WRONG. The same set in another order counts as limited, and as a sync conflict

- **Where.** `tstep` (`settings/fold.rs:242`) compares
  `next.acc != step.value` on lists; `spec_sync_merge`
  (`settings/sync.rs:50`) compares values the same way.
- **Design.** `verification.md` SR-8: "`clamped_by` names exactly the
  layers whose meet changed the result". SR-17: a conflict when both
  sides differ from the base and from each other.
- **Input.** A subset-ordered setting with `[a, b]` so far and an
  untrusted layer saying `[b, a]`. For sync: base `[a]`, local `[a, b]`,
  remote `[b, a]`.
- **Given.** The layer is `Met { clamped: true }`, shown as "limited
  by"; the sync merge reports a conflict.
- **Wanted.** Neither: the sets are equal. The effective value is right
  in both cases.
- **Confidence.** Low-medium; it touches display and prompts only.
  **Wrong body.** None.
- **Known.** No.

### S-12. DOUBT. A policy file may set a setting stored on the homeserver

- **Where.** `spec_permits` (`settings/layer.rs:279`): the `Policy` rule
  comes before the `on_homeserver` rule.
- **Design.** It says both. `configuration.md:1844`: "Settings with
  `storage = homeserver(...)` have no file layers. A file key for one
  gets the `stored-on-homeserver` diagnostic." `verification.md:2919`:
  "The `default` layer and policy layers are never `Never`."
- **Input.** `policy.toml` says `notifications.level = "mute"`.
- **Given.** `Any`, so the key is locked and shown as managed, while the
  value on the homeserver stays as it is.
- **Wanted.** By the first sentence, refused with the diagnostic.
- **Reach.** No `homeserver(...)` setting is registered yet.
- **Confidence.** Low. **Wrong body.** None.
- **Known.** No.

## Considered and dropped

Design silent, for the owner:

- A trusted conditional default, such as a `[favourite]` block at
  default scope, anchors a `tighten-only` key, so the user cannot loosen
  it in favourites. It follows the fold, but no text says it is meant.
- `RUST_LOG` in a development build beats a policy value of
  `log.filter`, and an empty `RUST_LOG` counts as set.
- A settings file that does not parse reads as the next lower layer's
  value for `capture_exclusion`, not as `Failed`, so the fail-safe
  branch is not reached. It follows the per-key fault tolerance of
  `configuration.md`; the section on capture does not mention it.
- A sync conflict is also reported for `restricted` and never-synced
  keys. It is SR-17's wording; the shell must not offer "take remote"
  there.

Judged fine:

- The fold against `configuration.md`'s pseudo-code: the same branches
  in the same order, the anchor flag included.
- A body that refuses or returns a constant: excluded by the equalities.
- A security-ordered `union` or `deep-merge` setting read as `replace`,
  and `tighten-only` without an order: the registry forbids both.
- A value of the wrong shape counts as the least safe: meet drops it.
- A pin to a space that is no candidate falls through to a canonical
  parent, which is untrusted: it fails safe.
- The cap of 8 counts the context's own space: the design caps the
  chain's length.
- Byte order for room IDs: the lowest ID by the Matrix spec's order.
- Loops of spaces, a removed child (no `via`), the sender's level in an
  unjoined parent and room version 12 creators: the shell's conversion
  gives the core what it assumes.
- Other `Place::Account` lookups in `kyubi-ui` (markers, the account's
  mute, `require_tor`, feature flags): each is an account-scope use.
  Notification settings for an event are resolved for the room by the
  actor.
- `derived_policy`: every network policy is covered.
- `padded_size(0)` is 0: the smallest multiple at least the length.
- A layer that tightens a value a later layer tightens further still
  counts as tightened: the wording allows it.
- The capture context is `default` until windows pick profiles; only one
  window exists, and the code says so.
