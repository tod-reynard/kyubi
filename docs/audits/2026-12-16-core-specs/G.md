# Batch G: components 8, 29, 30, 31

Checkout b8a11795. No build, test or proof was run; every finding comes
from reading.

## Coverage

- `gate.rs`: `resolve`, `identifier_use`
- `gate/wiring.rs`: `flag_value`, `room_ready`, `SettingsMemo::unasked`,
  `SettingsMemo::lookup_due`, `SettingsMemo::after_lookup`,
  `gate_change`, `status_counts`, `ready_step`, `refresh_due`
- `gate/install.rs`: `browser_installs`
- `gate/answers.rs`: `answer_kept`
- `gate/rooms.rs`: `rooms_dropped`
- `registry.rs`: `check_registry`, `outcome`
- `registry/declaration.rs`: `sound`, `check_declaration`,
  `flag_as_read`
- `registry/contexts.rs`: `check_contexts`, `contexts_outcome`
- `timeline.rs`: `protocol_denied`, `protocol_deny_list`, `claim_set`,
  `admits`, `refills_first_screen`, `rebuild_due`
- `renderer.rs`: `renderer_key`, `render_with`, `fallback_row`,
  `fallback_kind`, `unsupported_events`
- `renderer/text.rs`: `formatted_text`, `spoiler_text`, `toggle_taken`
- `renderer/source.rs`: `source_shown`

Not covered: none of the public functions. Not read: long proof bodies.

No finding in `gate/answers.rs`, `gate/rooms.rs`, `registry.rs`,
`renderer/source.rs`.

## Findings

### G-1. WRONG: a `Hidden` declaration cancels another module's aggregation or item

- Function: `claim_set`, `crates/kyubi-core/src/timeline.rs:521`
  (`spec_module_denied` :110, `spec_claimed` :64; EF-1 to EF-3). It
  reaches `admits` (:713) and `rebuild_due` (:1096).
- Design, `docs/features-and-mscs.md`, deny table: "every
  `EventRole::Aggregation` type a compiled module declares, active or
  not", handled as "never an item". Same file, startup check: "A type a
  module only reads (`EventRole::Hidden`) is not passed: two modules may
  read the same state."
- The spec lets the first entry of a type decide its role, because "its
  first registration decides, as the registry check keeps it (RG-2)".
  The registry check never sees `Hidden` entries, so it keeps both, and
  nothing is reported. The shell does pass `Hidden` entries
  (`Modules::event_table`, `crates/kyubi-feature-api/src/registry.rs`).
- Input: table
  `[(MessageLike, "x", Hidden, module 0), (MessageLike, "x", Aggregation, module 1)]`,
  any gates, event `(MessageLike, "x")`. The spec requires
  `admits == true`, so the aggregation is drawn as an unsupported event.
  The design wants `false`. Likewise, table
  `[(State, "y", Hidden, module 0), (State, "y", Item, module 1)]` with
  module 1 active: the spec says "y" is not claimed; the design claims
  it.
- Module order is by ID, so a new module can change this for an old one.
- Reach: not with this release's modules, whose `Hidden` types are all
  state types no other module declares.
- Wrong body: none (the committed body shows it).
- Confidence: high on the spec, medium on weight.
- Known: no

### G-2. WRONG: a fallback row after a parse failure keeps its spoilers masked for good

- Function: `spoiler_text`, `crates/kyubi-core/src/renderer/text.rs:278`
  (`spec_spoiler_text` :201; RN-14), and so `toggle_taken` (RN-15).
- Design, `docs/features-and-mscs.md`, generic fallback: on a timeline
  panel, `timeline::ToggleSpoilers` "reveals the spoilers of the
  representation the fallback shows"; only "a row the fallback shows by
  `body`, or a module's renderer draws, has none to reveal".
  `docs/ui-and-keyboard.md`: `g h` "also reveals the spoilers of a row
  the generic fallback draws from a formatted `m.text`".
- Input: timeline panel,
  `Fallback { reason: ParseFailed, row: Text(0) }`, kind `Html`, kept
  text with a spoiler. The spec requires `None`, so the toggle is
  refused, while RN-12 shows the text masked. The design wants
  `Representation(0)`. With reason `Inactive` and the same row the spec
  does give `Representation(0)`.
- Shell: `fallback_html` in `crates/kyubi-ui/src/workspace/rich_rows.rs`
  behaves the same way today and does not call the core.
- Wrong body: none.
- Confidence: high.
- Known: Q326, first reading, and TODO.md "Which rows take
  `timeline::ToggleSpoilers`". Q326 calls it a reading the design does
  not state; the sentences above do state it.

### G-3. WRONG (shell): `on_ready` can run before the first sync response

- Function: `ready_step`, `crates/kyubi-core/src/gate/wiring.rs:417`
  (GT-12), called by `maybe_ready`, `crates/kyubi-ui/src/features.rs`.
- Design, `docs/features-and-mscs.md`, Account lifecycle hooks:
  "`on_ready` fires after session restore, the first gate resolution and
  the first sync response."
- The spec's fact is "its sync is running". The shell passes
  `state == AccountState::Syncing`, which `after_sync` gives for
  `SyncReport::Running`. matrix-sdk-ui 0.20.0 sets `State::Running` in
  `SyncServiceInner::start`, right after spawning its tasks, before any
  response.
- Input: server facts arrived, sync service just started, no response
  yet, hooks not run. `ready_step(false, true, true)` runs the hooks;
  the design wants them held. A server that never answers the first sync
  still gets them.
- `maybe_ready`'s own comment says "a first sync response".
- Reach: no module overrides `on_ready` in this release.
- Wrong body: none (the fact is wrong, not the body).
- Confidence: high on the fact, low on weight today.
- Known: no. TODO.md's closed item on the gate glue says only that
  `on_ready` runs once.

### G-4. WEAK: the declaration check accepts a default or merge kind that the gate rules out

- Function: `check_declaration`,
  `crates/kyubi-core/src/registry/declaration.rs:350` (`spec_faults`
  :64; RG-10).
- Design, `docs/features-and-mscs.md`, Flag tier: "That the written
  default and merge kind agree with the module's gate (its maturity, its
  transport and any third-party egress) is a check over plain data, so
  it is `kyubi-core`'s: `registry::check_declaration`". The table gives
  `Spec` and `Accepted` the default "on". "the merge kind is `replace`.
  Modules whose `Gate::transport` is not `HttpOnly`, or that publish
  data about the user (location, calls), use `tighten-only`."
- Inputs the spec calls sound:
  1. `Spec`, `HttpOnly`, one `Homeserver`/`Tcp` entry, flag off,
     `Replace`. The design's default is on.
  2. The same with the flag on and `TightenOnly`. The design says
     `replace`.
  3. A location module that publishes through the homeserver only, with
     `Replace`. The design says `tighten-only`. The declaration has no
     field that says a module publishes data about the user, so the core
     cannot see this one.
- The check catches only the unsafe direction for 1 and 2, which costs a
  user a missing feature, not privacy. Case 3 is the unsafe one: an
  untrusted space could turn the module on.
- Wrong body: none (the committed body accepts all three).
- Confidence: high for 1 and 3, medium for 2.
- Known: no. TODO.md's closed item "The flag consistency check" calls
  the check done.

### G-5. DOUBT: what draws an edit of a custom event whose module is active

- Function: `render_with`, `crates/kyubi-core/src/renderer.rs:328`
  (`spec_render_with` :75; RN-2), with `fallback_row`'s RN-5.
- Design, `docs/features-and-mscs.md`, Limits: an edit of a custom type
  "is admitted as a separate item ... The renderer stage hides such
  items". Adding a module, step 7, puts it on the module instead: "Hide
  relation-only rows." Generic fallback: "A row the fallback hides is
  not there to select."
- Input: an `m.poll.start` event with `rel_type` `m.replace`, `polls`
  active. `render_with` is not told that the event replaces another and
  answers `Renderer`. With `polls` inactive, `fallback_row` hides the
  same event.
- Effect in the shell: the polls renderer answers `Rendered::Hidden`, a
  zero-height row, but `row_kind` in
  `crates/kyubi-ui/src/workspace/row_actions.rs` already took the row as
  `Module`, which the core's `selectable` (KS-35) accepts. `j` and `k`
  can then rest on a row the user cannot see. A module that forgets step
  7 draws the edit as a second event.
- For the owner: should the core hide an event that replaces another
  before it asks for a renderer?
- Wrong body: none.
- Confidence: medium.
- Known: no

### G-6. DOUBT (shell): a failed `/capabilities` request leaves a module active

- Function: `resolve`, `crates/kyubi-core/src/gate.rs:788`
  (`spec_capability_blocks` :199; GT-1), fed by `server_facts`,
  `crates/kyubi-matrix/src/account/facts.rs`.
- Design, `docs/features-and-mscs.md`, Server tier: a module with a
  `capability` "is then inactive if the capability is present and
  disabled." It does not say what a failed reading means.
- Input: a gate with a capability the server has disabled, flag on, tier
  `Spec`, and a `/capabilities` request that failed. The shell leaves
  the list empty, so the spec requires `active`. The doc comment of
  `server_facts` says the opposite: "the gate then sees nothing
  advertised for it, and a module that needs it stays inactive."
- The core has no input for "not read", unlike the flag, where GT-8
  reads an unresolved value as off.
- Reach: no module of this release names a capability.
- Wrong body: none.
- Confidence: high that comment and spec disagree, medium that the owner
  wants it closed.
- Known: in part. TODO.md "A capability at its spec default reads as not
  advertised" is about a key the SDK leaves out of a good answer, not
  about a failed request.

### G-7. DOUBT: a module may read a message-like type as `Hidden`, and the fallback draws it

- Function: `admits`, `crates/kyubi-core/src/timeline.rs:713`
  (`spec_admits` :124; EF-4).
- Design, `docs/features-and-mscs.md`, Event types: `Hidden` is "read by
  the module (state, account data), not rendered". Filter: the fallback
  admits every event no module claims, except SDK aggregations and the
  deny list, and the deny list does not name `Hidden` types.
- Input: table `[(MessageLike, "x", Hidden, module 0)]`, module 0
  active, event `(MessageLike, "x")`. The spec requires
  `admits == true`, so it is drawn as "unsupported: x" though a module
  handles it. "Not rendered" wants it left out; the filter text wants it
  in.
- The design's bracket may mean that `Hidden` is for state and account
  data only. Then a message-like `Hidden` entry should be refused at
  startup, and nothing checks that.
- Reach: none today. G-1 is about two entries; this is about one.
- Wrong body: none.
- Confidence: medium.
- Known: no

### G-8. DOUBT: which actions of its own module a space browser installs

- Function: `browser_installs`,
  `crates/kyubi-core/src/gate/install.rs:55` (GT-16).
- The design says two things. `docs/features-and-mscs.md`, Actions and
  palette entries: space browsers and the navigator "take only the
  spaces module's actions meant for them (`ActionEntry::meant_for`, the
  entry's `when` predicate against the panel's key context)". Same file,
  Spaces: "on space browsers (every action, through the browser's
  account)".
- Input: `own_module` true, `meant_for` false, active. The spec requires
  `true`, as the second sentence does; the first wants `false`.
- No effect today: every `spaces::` entry's `when` names `SpaceBrowser`.
  The shell's `browser_keeps` has the same reading and does not call the
  core. One of the two sentences should change.
- Wrong body: none.
- Confidence: high that the texts disagree.
- Known: Q323, first reading. Q323 quotes only the first sentence, not
  the one that says "every action".

### G-9. DOUBT: egress to another homeserver or through the operating system does not force the flag off

- Function: `check_declaration`,
  `crates/kyubi-core/src/registry/declaration.rs:350` (`spec_sensitive`
  :58; RG-10).
- Design, `docs/features-and-mscs.md`, Flag tier: "A module that
  contacts any host other than the account's own homeserver is an
  exception to the maturity table. Its flag defaults to off whatever its
  maturity". The check is described in the same section as reading "any
  third-party egress", which is narrower.
- Input: `Spec`, `HttpOnly`, one entry of class `OperatingSystem` ("The
  operating system, fetching on kyubi's behalf"), flag on, `Replace`.
  The spec calls it sound. By the first sentence, a fetch the operating
  system makes for kyubi from another host needs the flag off.
- `OtherHomeserver` is reached through the account's own homeserver, so
  the sentence probably does not mean it, but it does not say so.
- Wrong body: none.
- Confidence: medium for `OperatingSystem`, low for `OtherHomeserver`.
- Known: no

### G-10. WEAK: a third-party switch may be any setting

- Function: `check_declaration`,
  `crates/kyubi-core/src/registry/declaration.rs:350`
  (`DeclaredSwitch::OtherSetting`; RG-9).
- Design, `docs/features-and-mscs.md`, Egress needs: the switch "is the
  module's flag (`features.gifs`) or a key under its `<id>.` prefix
  (`location.map_tiles`)".
- Input: module `gifs`, one `ThirdParty` entry whose switch is
  `timeline.unsupported_events`. The shell maps every key but the flag
  to `OtherSetting`, and the spec calls the declaration sound. The
  design does not allow that key. EG-3 would then test a setting that
  has nothing to do with the path.
- Wrong body: none (the input type cannot tell the two apart).
- Confidence: high on the gap, low on weight: a reviewer sees the key.
- Known: no

### G-11. DOUBT: a release build starts with a fragment that names an unknown key context

- Functions: `check_contexts`, `contexts_outcome`,
  `crates/kyubi-core/src/registry/contexts.rs:458` and :638 (RG-15,
  RG-16).
- Design: `docs/ui-and-keyboard.md` says only that "a startup check of
  the contexts and groups modules declare is a TODO.md item". It states
  no outcome.
- Input: a module binding in the context `TimeLine && !Inptu`. A release
  build reports it and starts. The misspelt negation is always true, so
  if the first name is right the binding can fire while the user types.
- Nothing calls the check yet.
- Wrong body: none.
- Confidence: medium.
- Known: Q327, last reading

## Considered and dropped

- GT-1, a `ClientOnly` module with no stable version is `Unstable`: the
  design says so.
- GT-2, the tier order: matches "Order" in the Server tier section.
- GT-3, proxy accounts: calls are blocked there by a derived policy
  value, not by this check.
- GT-4, the tier is given even when an earlier check failed: it is for
  diagnostics, and the design does not forbid it.
- GT-6, the gate has no membership fact and an unlisted send level means
  "may not send": design silent on both; the second fails closed.
- GT-7, what each tier sends and receives: matches the table.
- GT-10, a failed lookup is made again only at the next event of the
  room or the settings: design silent.
- GT-13, a path from Error to Syncing through another phase: `Idle`
  leaves `Error` in place (AS-5), so the refresh is asked for.
- GT-14 and GT-17, the order of dropping a room and a late answer after
  it is watched again: design silent; a late answer for a room watched
  again is the same room's.
- RG-6, RG-7, RG-11, outcomes of duplicates: match the design.
- RG-9, `webview_undeclared`: the contract pins it through
  `spec_faults`, which is enough.
- RG-12, an unreadable flag counts as on and `replace`: it can only add
  faults.
- EF-3, the protocol table: compared name by name with the design's, and
  equal; it also holds the unstable names of `m.call.notify` and
  `m.encrypted`.
- EF-5, a claim by an active module wins over the protocol table: design
  silent on a module that claims a protocol type.
- EF-10, a clear or a reset asks for a refill: matches the comment on
  the SDK's behaviour; the design does not state it.
- EF-11, a rebuild is asked for by a claimed state type, though the SDK
  shows all state events: one rebuild too many, no wrong row.
- Redacted reactions, which term 3 admits: `event_handler.rs` of the SDK
  drops them whatever the filter says.
- RN-4, an unknown state event that also says `m.replace` is a stub: the
  design puts state first.
- RN-7, `stub` and `hide` leave the stub of an unknown state event as it
  is: the design lets the setting govern the first four rows only.
- RN-11, a room value with an unknown word counts as `show` and beats
  the account's value: design silent.
- RN-12, every representation that is not `text/plain` is read as HTML,
  and a placeholder stands in before the parse: the design says both.
- `docs/features-and-mscs.md` says the startup check does not call
  `check_declaration` yet; the shell does, and TODO.md has it as done.
  Stale text, not a spec fault.
- RN-13 (Q324), a held row without a source shows nothing though the
  panel took one: design silent; for the owner.
