# Batch K report: key-pool policy (3), device names (5)

Checkout 62a688f1. Nothing was built or run. Line numbers are of that
commit.

## Coverage

`crates/kyubi-core/src/key_pool.rs`, every public function:
`AcctId::new`, `raw`; `PoolMember::new`; `PoolFacts::new`, `requester`,
`enabled`, `member_count`; `ProfileFacts::new`, `enabled`,
`member_count`; `KeyPoolPermit::requester`, `decrypter`, `room`;
`SeenRows::empty`, `sight`, `count`; `RowAsk::begin`, `next`, `named`,
`listed`; `ActorRecord::no_actor`, `seated`, `token_rejected`, `state`,
`step`; `pool_eligible`, `candidates`, `permit`, `show_pooled`,
`needs_confirmation`, `asks_first`, `download_plan`,
`backup_fetch_allowed`; `SessionFetch::unasked`, `row_seen`, `answered`;
`retry_targets`, `retry_all`, `turned_on_targets`, `keeps_result`,
`row_standing`, `row_pending`, `row_provenance`, `pool_enabled`,
`pool_switch`, `selectable`, `availability`, `rows_kept_at_stop`.

`crates/kyubi-core/src/device_name.rs`: `generate`, `check_typed`.

`crates/kyubi-core/src/device_name/typed.rs`: `typed_permit`,
`NamePermit::name`.

Callers read: `kyubi-matrix` `key_pool.rs`, and the parts of
`account/{actor,pins,reporting,threads,focused,rows,device}.rs` that
call these functions; `kyubi-ui`
`workspace/{row_actions,account_manager,pins}` in part;
`kyubi-platform`'s `host_name` and `user_name`.

Nothing public was left out. The private tables were covered by a text
comparison: the 512 words of the spec tables equal the golden file in
order, and the exec tables hold the same 512 words; that each exec entry
sits at its index is the proof's. Lemma statements were read wherever a
second statement is claimed for a property; their proofs were not.

Every exec contract in the three files determines its answer (for
`check_typed` and `typed_permit` too), so no finding below is a loose
`ensures`. They are rules that miss an input, or right rules fed the
wrong fact. Hence "Wrong body: none" throughout.

## Findings

### K-1. WRONG, shell. A result that arrives after the pool is turned off is shown, and stays

- **Where:** `kyubi-matrix/src/key_pool.rs:959` (`settle`) and `:877`
  (`ask_row`). Core side: `AskStep::Ask`
  (`kyubi-core/src/key_pool.rs:1599`) and verification.md §3 ("For KS-37
  to KS-40") tell the coordinator to record "what comes back through
  `show_pooled`" and name no check that the decrypter is still a
  candidate. `show_pooled` (`:2476`) has no such argument.
- **Design:** "`key_pool.enabled` resolved to `false` for the profile:
  no account is asked, and rows already shown from the pool revert to
  undecryptable at once, because their plaintext is dropped from
  memory." (accounts-and-crypto.md, "When the pool is off, or an account
  is not available"). "So no result stays while the pool is off"
  (KS-32).
- **Input:** A and B in one profile, pool on. B's row E waits; the
  request is with A's decryption server. The user turns
  `key_pool.enabled` off. `set_enabled` steps to `TurnedOff` and
  `recheck` runs: E holds `Nothing`, so nothing is dropped. A answers
  `Decrypted`. `settle` finds both accounts running and `show_pooled`
  true, and stores `Held::Shown`.
- **Gives:** `row_standing(true, Shown)` is `Pooled`: E's plaintext is
  shown with the pool off. `next` then ends the ask as `NotWaiting`. No
  later read of the same setting checks it (`pool_switch` is
  `Unchanged`), so it stays until some account stops or loses its token.
- **Same hole:** the server rejects A's token while A decrypts. A's
  `running` entry is still there, so A's result is recorded although A
  is no candidate (KS-36).
- **Design wants:** the result dropped. `keeps_result`, asked under the
  lock in `settle`, would answer it.
- **Confidence:** high, by reading. The window is one local decryption,
  longer when A's server has requests queued.
- **Wrong body:** none.
- **Known:** no.

### K-2. WRONG. A row whose first sight was in an event panel is never asked for again in the run

- **Where:** `SeenRows::sight`, `kyubi-core/src/key_pool.rs:1417`
  (`spec_sight`, `:457`; KS-30), with the asker at
  `kyubi-matrix/src/key_pool.rs:795`.
- **Design:** "When an account's timeline holds an event it cannot
  decrypt, kyubi asks the other signed-in accounts of the same profile
  to decrypt it locally" (architecture.md, D46). The reading beside
  KS-30 says the reverse for this case: "A row that the pool did not
  take at its first sight, or that the account's event cache did not
  hold as undecryptable then, is not looked at again in that run."
- **Input:** B opens an old event E from a link. The event panel's
  timeline is event-focused (`account/focused.rs:192`) and reports E to
  the asker. `sight(E)` is `true` and E counts as seen. `utd_of` looks E
  up with `RoomEventCache::find_event`, which reads the room's linked
  chunk and the store. matrix-sdk 0.20.0's event-focused cache "doesn't
  persist anything in the store"
  (`event_cache/caches/event_focused/mod.rs`), so the lookup gives
  `None`, the reason is `Other`, and the row is not pooled. B then pages
  the room's timeline back to E, which the room cache now holds as
  `MissingMegolmSession`. `sight(E)` is `false`.
- **Gives:** E is never asked for in this run, though A holds its key.
  It never becomes a pending row, so `retry_targets`, `retry_all` and
  `turned_on_targets` cannot name it either. In the event panel itself
  no event that only that cache holds is ever pooled.
- **Design wants:** E asked for. The event panel is meant to carry
  pooled rows ("as on the timeline (D46)", ui-and-keyboard.md).
- **Two parts:** the spec spends the first sight before eligibility is
  known, and the shell reads the event from a cache that does not hold
  it.
- **Confidence:** medium-high. It rests on reading the SDK and the
  shell; no run shows it.
- **Wrong body:** none; the contract fixes the behaviour.
- **Known:** no for the defect. TODO.md (pins item, "the key pool: the
  focused timeline's rows are marked from the account's seat") records
  that the actor's marking there has no test.

### K-3. WEAK. A row the account itself refuses for sender trust can still be shown from the pool

- **Where:** `row_standing`, `row_pending`, `row_provenance`
  (`kyubi-core/src/key_pool.rs:2890`, `:2918`, `:2977`) and `PendingRow`
  (`:1355`). The only fact they take of the account's own client is
  `own_undecryptable`. `pool_eligible` (`:2364`) is asked once, at the
  first sight.
- **Design:** "A row R refused itself, above all
  `SenderIdentityNotTrusted`, is never pooled, so another account's
  laxer view of the sender cannot override R's refusal"
  (accounts-and-crypto.md, "Which accounts are asked").
- **Input:** both accounts on `cross-signed-or-legacy`. R once verified
  the sender, whose identity has since changed; C never did. E reaches R
  before its key: reason `MissingSession`, eligible. C decrypts it and
  reports `UnverifiedIdentity`, so `show_pooled` is `true`. R then
  receives the key. R's own client now refuses E as
  `SenderIdentityNotTrusted(VerificationViolation)`.
- **Gives:** `own_undecryptable` is still `true` and the result is
  `Shown`, so the row stays `Pooled`. A row still waiting keeps being
  asked for.
- **Why the shell cannot see it either:** when a retry fails, the SDK's
  redecryptor returns nothing and leaves the stored reason as it was
  (`event_cache/redecryptor.rs`, `decrypt_event`). The cache goes on
  saying `MissingMegolmSession`, so after a restart `pool_eligible` can
  be fed that stale reason at the first sight too.
- **Design wants:** the pool's result gone once R refuses the row.
- **Confidence:** medium-high on the spec and the SDK reading; medium on
  how often it happens.
- **Wrong body:** none.
- **Known:** no.

### K-4. WRONG, shell. A pooled event that is not a message disappears from the timeline

- **Where:** `kyubi-matrix/src/key_pool.rs:1047`
  (`PooledContent::Other`) and `account/rows.rs:862`
  (`RowContent::Other`), then `selectable`
  (`kyubi-core/src/key_pool.rs:3023`) through `row_actions.rs:175`
  (`is_listed`), which `workspace.rs:2809` uses to choose the rows a
  timeline panel draws.
- **Design:** "The row shows the decrypted content with a badge"
  (accounts-and-crypto.md, "What a pooled row shows").
- **Input:** a poll start or a sticker B cannot decrypt and A can.
  Before the pool answers the row is `Undecryptable`: drawn and
  selectable.
- **Gives:** afterwards it is `RowContent::Other`, so `RowKind::Other`,
  and `selectable` is `false`: neither content, nor badge, nor the
  undecryptable notice. The same event decrypted by B itself is
  dispatched to its module or the fallback and drawn.
- **The core's rule is right for what it names.** `RowKind::Other` is
  documented as "membership, state". The shell passes it for a pooled
  event of any kind.
- **Confidence:** high by reading: `workspace.rs:2809` gives a row that
  is not listed no place, and `render_timeline_row` draws "nothing for a
  row it does not draw".
- **Wrong body:** none.
- **Known:** no.

### K-5. DOUBT, shell. The host name is checked with its domain, so the bare name passes

- **Where:** `check_typed` (`kyubi-core/src/device_name.rs:2502`), fed
  by `local_names` (`kyubi-matrix/src/account/device.rs`) from
  `gethostname` (`kyubi-platform/src/unix.rs:26`).
- **Design:** "It flags the name if it contains any string from a
  caller-supplied list: the MXID localpart, the server name, the OS host
  name and the OS user name" (privacy-and-security.md).
- **Input:** a Mac or Linux machine whose `gethostname` gives
  `quentins-mbp.local`, with the OS user `qx`. The user types
  `Quentins-MBP`.
- **Gives:** `Clear`. The entry must occur in the name, and
  `quentins-mbp.local` does not occur in `Quentins-MBP`. The computer's
  name is published without a warning. Windows asks for the host label
  alone and is not affected.
- **Design:** silent on which form of the host name is meant. The
  purpose points to the first label being checked as well.
- **Confidence:** high on the rule's answer. That `gethostname` returns
  a dotted name on some machines is from general knowledge, not checked
  here.
- **Wrong body:** none.
- **Known:** no. TODO.md's device-rename item records the source
  (`gethostname`) and not this.

### K-6. WRONG, shell. Unpinning a pooled event from the pinned list does not ask

- **Where:** `kyubi-matrix/src/account/pins.rs:324` (`event_of`, the
  branch for a list entry).
- **Design:** "Unpinning a pooled row and reporting its sender ask
  first" (architecture.md, D80); "the actor refuses one that needs the
  confirmation and comes without it" (features-and-mscs.md).
- **Input:** E is pinned, and the room's timeline shows it to B through
  A's keys. B selects E in the pinned list and unpins it.
- **Gives:** the branch returns the event without asking
  `needs_confirmation`, though the seat holds `Shown` for E. The comment
  in `kyubi-ui`'s `pins.rs` ("the actor asks the core again either way")
  is not true of this branch.
- **Counterweight:** the list entry itself shows as undecryptable, so
  one can say it is no pooled row. The room still sees B act on it.
- **Confidence:** high on the behaviour, medium that the owner wants it
  to ask.
- **Wrong body:** none.
- **Known:** yes, as a recorded behaviour and not as an open question:
  TODO.md, pins item, "An entry of the pinned-events list is unpinned
  without the question, since the list's rows carry no key-pool mark".

### K-7. WRONG, shell. A thread reply can ask about a root the account decrypted itself

- **Where:** `kyubi-matrix/src/account/threads.rs:910`
  (`root_provenance`), feeding `row_provenance`.
- **Design:** "An action on a row R decrypted itself never asks."
  (accounts-and-crypto.md, "Acting on a pooled message").
- **Input:** the pool showed the root, then R's own client decrypted it.
  `Ask::Decrypted` sets the row's own flag and leaves `Held::Shown`
  (`key_pool.rs:839`). The reply is sent while the root is loaded in
  neither the thread's nor the room's timeline.
- **Gives:** `found` is `None`, so the code passes
  `own_undecryptable = true`; `mark` still gives `Shown`; the answer is
  `Pooled` and the reply asks. The pool holds the true flag in its `Row`
  and is not asked for it. It fails on the asking side.
- **Confidence:** high by reading; low severity.
- **Wrong body:** none.
- **Known:** partly. TODO.md (threads item, S6a) records the guess for
  the owner and says it "never holds back a reply to the account's own
  root", which this input contradicts.

### K-8. WEAK, shell. `RowAsk::next` cannot see the account's own decryption during an ask

- **Where:** `kyubi-matrix/src/key_pool.rs:795` (`asker`) and `:877`.
- **Design:** `next` is "given what the row holds now" (KS-37), and an
  ask "also ends when the account's own client has decrypted the row
  meanwhile" (verification.md §3).
- **Input:** B's row is being asked of A, with C next. B's own client
  decrypts it, and the forwarding task sends `Ask::Decrypted`.
- **Gives:** the one asker task is inside `ask_row`, so the note waits
  in its queue and `own_undecryptable` is still `true` at the next step.
  C is asked too, and a result may be stored for a row B shows itself.
  The row is drawn correctly. The cost is needless decryptions, one of
  which can queue the key request of Q121, and plaintext kept for
  nothing.
- **Confidence:** high by reading; low severity.
- **Wrong body:** none.
- **Known:** no for the defect. TODO.md ("Tests for the key pool's
  rejected-token and own-decryption paths") records that no test shows a
  row that stops waiting.

### K-9. DOUBT. A failed backup fetch uses up the turn of every row seen meanwhile

- **Where:** `SessionFetch::row_seen`, `kyubi-core/src/key_pool.rs:2600`
  (`spec_row_fetch`, `:347`; KS-42).
- **Design:** the setting "also fetches a missing key per message, a
  request at the moment the account shows the message"
  (configuration.md, `encryption.backup_download`). It says nothing of a
  fetch that fails.
- **Input:** `once-and-per-message`. A page of 50 rows of one session
  opens while the network is down. Row 1 fetches; rows 2 to 50 are first
  seen while it is in flight. The fetch ends as `Failed`.
- **Gives:** none of the 50 fetches again in the run, whether the
  network returns or the user reopens the room. Only a row of that
  session not seen before does. `Failed` is treated as `NotInBackup`,
  though only the second is an answer from the server.
- **Confidence:** high on the behaviour; the wish is the owner's.
- **Wrong body:** none.
- **Known:** Q308. Nothing calls `row_seen` yet.

### K-10. DOUBT. What a typed name is refused for

- **Where:** `typed_permit`, `device_name/typed.rs` (`spec_too_long`,
  `spec_blank`; DN-10, DN-11).
- **Design:** "Kyubi never sends an empty name, which would itself be
  distinctive" (D23). The 64 bytes are stated for the generator only.
- **Input and answer:** a name of U+200B alone gets the permit and looks
  empty to everyone who reads it. A name of 33 Cyrillic letters (66
  bytes) is refused, confirmed or not.
- **Confidence:** high on the answers; the design does not settle
  either.
- **Wrong body:** none.
- **Known:** Q261, both parts. The shell does not ask `typed_permit`
  yet.

## Considered and dropped

- `sdk_accepts` against matrix-sdk-crypto 0.20.0: every arm agrees, and
  `Reported` covers every level.
- `show_pooled` hides a legacy session R would accept: the design says
  the rule is conservative there.
- The sender check is C's view and not R's: stated and accepted in the
  design. K-3 is the case where R has given its own answer.
- `asks_first` (KS-41) is called by nothing, so `allow` has no effect
  yet: recorded in TODO.md. The function matches D80.
- The wording "reacting" when a reaction is taken back: the shell asks
  for both. The design is silent.
- Voting on a pooled poll, editing or redacting a pooled row: the design
  names none of them and `RowAction` has none. A pooled poll is not
  drawn today (K-4), so nobody can vote on one; if K-4 is fixed, the
  owner has to say whether a vote asks.
- Moving an account to another profile: `KeyPool::register` would change
  the profile without checking the results it holds. The only callers I
  found run at start and when an account is added, so no move reaches
  it.
- `ActorState` has no locked or paused value: the design says such
  accounts have no running client, so `Stopped` covers them.
- A rejected token is cleared by a stop alone. I did not trace whether
  signing in again always restarts the actor.
- A key that A receives between its seat being taken and its key stream
  being subscribed could be missed. The window is the start of two
  tasks; not traced further.
- `FactsError::ListedTwice` asks nobody: the safe end, and the registry
  holds each account once.
- `candidate_list` does not state "each once" itself; `candidates` and
  `begin` do, and the strict order implies it.
- `lemma_ks20`'s carve-out for an account moved into the profile follows
  from KS-17.
- `generate` can give a word that is someone's OS user name (`frank`,
  `robin`). The rename runs a generated name through `check_typed`,
  which flags it.
- The word list has no duplicate and no word that names kyubi or a
  Matrix client. Its review by hand is the owner's, as TODO.md says.
- Case folding is ASCII only: the design says so.
- A host or user name that cannot be read flags nothing: the design is
  silent, and TODO.md records it as fail-open.
- `NamePermit` names no account, so a permit checked against one
  account's list could be spent on another's device. One function does
  both today, and the design is silent.
- The dialog's confirmation compares the text itself today, correctly.
  `typed_permit` will take that over.
- `row_seen` stops after `KeyReturned`, and a row the pool shows still
  fetches: readings 7 and 11 of Q308.

`device_name.rs` itself has no finding against its contracts; K-5 is
about what it is fed.
