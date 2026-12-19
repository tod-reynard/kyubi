# Fable's second look: component 9, sending-account checks

Auditor: verus-auditor, `claude-fable-5-2`, 2026-12-19. Worktree a
worktree, branch `t3/verified-core-spec-audit-fixes` at `7dae3bd38`.
Read only: nothing was compiled, run or changed, so no wrong body was
put through the gate. Claims about matrix-sdk come from the locked
0.20.0 sources in the cargo registry.

## What was audited, and what came before

- Spec: `crates/kyubi-core/src/send.rs` (SA-1 to SA-15), every public
  exec function, spec function, lemma and both type invariants. The file
  has not changed since `23d923286` (2026-12-07), so it is the text
  batch M read on 2026-12-16.
- Design: `docs/ui-and-keyboard.md` (Focus rules),
  `docs/accounts-and-crypto.md` (Never sending from the wrong account,
  No side effects across accounts, Acting on a pooled message),
  `docs/privacy-and-security.md` (read receipts, typing, egress row 44),
  D11, D61, D70, D99 and the glossary's "focus" in
  `docs/architecture.md`.
- Callers: `crates/kyubi-ui/src/workspace/receipts.rs`, `send_as.rs`,
  `threads.rs`, `row_actions.rs`;
  `crates/kyubi-matrix/src/account/receipts.rs`, `send_as.rs`,
  `actor.rs`; `crates/kyubi-feature-polls/src/lib.rs`.
- Before: batch M (`docs/audits/2026-12-16-core-specs/M.md`, Opus 5.5)
  reported "`send.rs` has no finding" and dropped four points as "the
  design is silent". The ledger holds no Fable audit of component 9
  since 2026-12-16, so this covers the whole component.

Result: no WRONG in the core's statements. Each public contract is
pinned by equality to a spec function and stated a second time in the
`ensures` or an SA lemma; an always-refusing or constant body fails
every one. What I found is at the edges the spec leaves to the shell:
one WEAK, two DOUBT for the owner, one wrong order in the shell, and
notes.

## Findings

### HS9-1. DOUBT. One step makes two accounts send in the same instant

- **Clause:** `spec_watch_step`, `send.rs:222-251` (`stop_typing` and
  `read`/`typing` are answered together), `ReceiptWatch::step`
  `send.rs:1044-1067`; carried out at
  `crates/kyubi-ui/src/workspace/receipts.rs:191-204`.
- **Design:** "No user action fans out to several accounts in the same
  instant unless the user explicitly asks for it, and then with jitter.
  Reason: two accounts that act together can be linked by colluding
  homeservers even when Tor keeps their circuits apart."
  (`docs/architecture.md:451-456`, D11). Against it: "A typing notice is
  sent only while that panel's composer has focus and a non-empty
  draft." (`docs/ui-and-keyboard.md:2933-2934`).
- **Input:** `watch = { read: None, typing: Some((X, A)) }`; the user
  clicks account Y's timeline, so
  `focus = { panel: Some((Y, B, None)), composer_focused: false, draft_nonempty: false, at_tail: true, window_active: true }`,
  `newest = Some(5)`, `draft_changed = false`.
- **Spec gives:** `stop_typing = Some(X)` and `read = true` in the one
  step. The shell sends `StopTyping` to X's actor and the read permit to
  Y's actor in the same frame: X's `PUT /typing` (false) and Y's
  `POST /receipt` leave within milliseconds of each other. SA-14's own
  text orders the two ("ended before the new permit is handed over") but
  puts no time between them.
- **Design wants:** unclear. The focus rule wants X's notice to end when
  its composer loses focus; D11 wants no two accounts acting together.
  Letting X's notice lapse would send nothing from X (the SDK's notice
  times out by itself after 4 s, `TYPING_NOTICE_TIMEOUT`, matrix-sdk
  0.20.0 `src/room/mod.rs:230`); a seeded delay from the timing schedule
  is the other way. Note also that the stop is a typing request from an
  account that no longer has the focused panel, with no permit
  (`ReceiptCommand::StopTyping`).
- **Limits:** X's request leaves only where `privacy.typing.send` is
  `true` for the room (off by default) and within 4 s of X's last typing
  request (`Room::typing_notice`, lines 2212-2236). Y's receipt leaves
  only if it moves Y's receipt on.
- **Question for the owner:** when focus goes from one account's
  composer to another account's panel, is the first account's notice
  ended at once, left to lapse, or ended after a jittered wait?
- **Confidence:** high on the behaviour; medium that the owner wants it
  changed. Not recorded in `TODO.md` or `docs/open-questions.md`.

### HS9-2. WEAK. Nothing checks that the actor that spends a receipt permit is the account it names

- **Clause:** `ReceiptPermit::account`, `send.rs:399` (returns the
  layout's `AcctRef`); `receipt_public`, `send.rs:1150`, and
  `typing_step`, `send.rs:1172`, take no actor. Compare `send_check`,
  `send.rs:810`, which takes `actor` and refuses `NotOwnAccount`.
- **Design:** "Receipts and typing notices go only from the focused
  panel's account." (D11, `docs/architecture.md:451`), and for sends:
  "The rules below are layered, so that no single bug sends from the
  wrong account." (`docs/accounts-and-crypto.md:926-927`).
- **Input:** a permit
  `{ account: AcctRef(1), room: 7, thread: None, kind: Read }` reaches
  the actor of the account at index 1 instead of index 0 (say
  `index_of`, `kyubi-ui/src/workspace/receipts.rs:112-114`, loses its
  `checked_sub(1)`).
- **Spec gives:** nothing to stop it. The actor's `Receipts::command`
  (`kyubi-matrix/src/account/receipts.rs:136-168`) reads the permit's
  kind, room and thread and never its account; it could not compare it
  anyway, since an actor knows its `acct-id` and not its `AcctRef`. Room
  keys are per account (`Keys`, `rows.rs:683-686`), so room 7 is another
  room in the second account: if a timeline of it is open there, that
  account sends a read receipt or a typing notice for a room that has no
  focus.
- **Design wants:** the one property the component is for. For sends the
  core checks the actor and the shell checks again (`SendChecks::own`);
  for receipts the whole rule rests on one unverified line of
  `kyubi-ui`. "Not proved" does say so ("hands a receipt permit to the
  actor of the account it names"), so the section is honest; the
  weakness is that the permit's type makes a second check impossible.
- **Confidence:** high on the facts; medium that it is worth a change
  (today's shell routes correctly). Not recorded as a `TODO.md` item or
  Q.

### HS9-3. DOUBT. A read receipt goes out while the user cannot see the timeline

- **Clause:** `FocusFacts`, `send.rs:338-351`, and `spec_condition`,
  `send.rs:75-80`: a read receipt needs `at_tail && window_active` and
  nothing else.
- **Design:** "So the focus frame is always on screen, and a timeline
  'at its tail' is one the user can see when a read receipt is sent"
  (`docs/ui-and-keyboard.md:2959-2961`), and "Overlays (palette,
  switcher, hint mode, dialogs, the media viewer) trap GPUI focus while
  open ... They never change the workspace's `focus` field"
  (`docs/ui-and-keyboard.md:2973-2977`).
- **Inputs:**
  1. The media viewer, the settings dialog or the palette is open over a
     focused timeline at its tail. `focused_context`
     (`receipts.rs:124-162`) reads the layout's focus, which overlays do
     not change, so `panel = Some(..)`, `at_tail`, `window_active` all
     hold. Each new message gives a new `newest`, a read permit, and a
     receipt, for rows the overlay covers.
  2. The user leaves the machine with the window active and the panel at
     its tail. Every message that arrives is marked read for as long as
     the window stays active. Whether the window counts as active under
     a locked screen was not checked (GPUI's `is_window_active`;
     inference).
- **Spec gives:** a permit in both. **Design wants:** silent. Its two
  conditions are met, but the sentence that explains them ("one the user
  can see") is not.
- **Question for the owner:** should an open overlay that covers the
  panel, or a user who has been idle for some time, hold back automatic
  read receipts? Either needs a new fact in `FocusFacts`.
- **Confidence:** high on input 1 (by reading); medium on input 2. Not
  recorded.

### HS9-4. DOUBT. A read permit does not say what was read

- **Clause:** `spec_read_after`, `send.rs:193-202`, and `ReadMark`,
  `send.rs:526-534` ("or none for a panel without rows");
  `ReceiptPermit`, `send.rs:364-373`, holds a context and a kind only.
- **Design:** D61's reason: "which thread a receipt marks read is part
  of what the receipt says about the user; proving that it is the thread
  on screen keeps that inside the core"
  (`docs/architecture.md:1854-1857`).
- **Inputs:**
  1. `focus.panel = Some(ctx)`, `at_tail`, `window_active`,
     `newest = None`, `watch.read = None`: the step hands out a read
     permit for a panel that shows no row (a timeline whose rows have
     not reached the window yet; `ListState` follows its tail when
     empty, `timeline_list.rs:399-402`).
  2. `newest = Some(e3)` while the actor's timeline already holds e4 and
     e5: the actor calls `Timeline::mark_as_read`
     (`account/receipts.rs:187-201`), which marks the SDK's latest event
     (`latest_event_id`, matrix-sdk-ui 0.20.0
     `timeline/mod.rs:1101-1103`), not the row the window reported.
- **Spec gives:** a permit that is good for whatever is latest in the
  actor's timeline when it is spent. **Design wants:** silent; D61's
  reasoning for the thread applies to the event as well. The gap is a
  few frames wide while the panel stays focused at its tail, so the
  exposure is small: the server learns "read" slightly early, or for
  rows that arrive as focus leaves.
- **Question for the owner:** should a read permit name the newest row
  the window showed (and none be issued for a panel without rows), so
  that the actor marks that row and no later one?
- **Confidence:** high on the behaviour; low that it matters in
  practice. Not recorded.

### HS9-5. WRONG (shell), minor. The send-as check is asked before the key-pool confirmation, not after

- **Clause:** `SendSession::check`, `send.rs:935-993` (SA-6: "the user
  is never asked to confirm a send that would be refused"; SA-12), as
  called at `crates/kyubi-matrix/src/account/actor.rs:1957-1966` and
  `1981-1990`, before `act_on_row` asks `needs_confirmation` at
  `actor.rs:3096-3124`. `module_send_permit` (`actor.rs:2781-2794`) has
  the same order.
- **Design:** "Whether an action needs the confirmation is the key-pool
  policy's answer, which the action path asks before the send-as check."
  (`docs/accounts-and-crypto.md:2066-2068`).
- **Input:** a room with `composer.confirm_send = first-in-session`; the
  user sets a reply target on a row that the pool decrypts afterwards,
  so the command carries `confirmed: false` for the pooled row. The user
  sends, is asked "Send as ...?", confirms.
- **Gives:** `check` answers `Permit` and the session counts as
  confirmed; then `act_on_row` refuses with `NeedsConfirmation`. The
  user confirmed a send that was refused, and under `first-in-session`
  no later send of the session asks.
- **Wants:** the key-pool answer first, so a send that it refuses never
  reaches the send-as confirmation.
- **Known in part:** the second half is the recorded reading "a
  confirmed send that then fails still counts" (`TODO.md`, the readings
  of section 9). The order itself is not recorded.
- **Confidence:** high on the order; medium-low on how often a row turns
  pooled between the reply target and the send.

### HS9-6. NOTE (shell). SA-5's relation and SA-6's "names the account" cannot refuse as they are called

- **Clause:** `spec_same_context`, `send.rs:97-102`;
  `spec_carries_confirmation`, `send.rs:116-118`.
- **Design:** "The send-as check refuses a relation whose target event
  belongs to another context." (`docs/accounts-and-crypto.md:939-940`).
- **Fact:** every caller builds the relation's context from the
  command's own account and room, not from the target row:
  `row_actions.rs:488-491` and `527-530`, `threads.rs:1837`,
  `kyubi-feature-polls/src/lib.rs:277-280` and `321-324`
  (`Target { acct: send_as.acct, room }`). `confirmed_for` is always
  `confirmed.then_some(<the command's own account>)`
  (`send_as.rs:146-149`, `threads.rs:1833-1836`, polls
  `lib.rs:442-445`). So `CrossContext` is never answered, and a
  confirmation never names another account.
- **Why it is not a leak:** the actor finds the row in the timeline of
  the permit's own room (`actor.rs:3102-3112`), so a target from another
  room or account is `NoSuchRow`. The mechanism holds rule 2; the core's
  check adds no second layer today. The spec is right;
  `SendFacts.relation` is documented as "the context of its target
  event" and is given the panel's.
- **Confidence:** high.

### HS9-7. NOTE. Stale sentences in the section and in the design

- `docs/verification.md:7596-7597`: "the thread panel's and the polls'
  sends do not ask it yet". They do since 2026-12-05 (`TODO.md`, done
  item "Wire the send-as check into every send path").
- `docs/verification.md:7612`: "No shell code asks `hold_send` yet". The
  same section's "Not proved" says `kyubi-ui` asks it since 2026-12-07,
  and it does (`workspace/send_as.rs:114-121`).
- `docs/verification.md:7889-7891`: `threads::MarkRead` "does not ask
  `receipt_public` yet". It does (`workspace/threads.rs:1722`); what is
  wrong there is the scope it reads at, which is S-1 (open `TODO.md`
  item "A public read receipt is sent where the room's settings say not
  to").
- `docs/verification.md:7891-7895`: Q135 is given as open. The owner
  answered it on 2026-12-12 (no permit for a deliberate mark-read).
- `docs/accounts-and-crypto.md:1048`: "Nothing calls it yet" of
  `receipt_permit`, called since 2026-12-05.
- `TODO.md`'s list of section 9's readings for the owner names four of
  the seven readings of 2026-12-05 and none of the three made with D70
  on 2026-12-07 (the refused send is handed back; who sent it is not
  read; a send after the answer is held).

## The five questions

1. **Permits what the design rules out, or the reverse?** Not in the
   core's statements. HS9-1 is two design sentences pulling apart.
2. **Trivial or wrong bodies.** None passes. `receipt_permit`,
   `send_check`, `SendSession::check`, `ReceiptWatch::step`,
   `receipt_public`, `typing_step` and `hold_send` are each fixed in
   both directions; `step` pins the permit's context and kind as well as
   whether one is handed out.
3. **Stated twice.** Yes: SA-1 to SA-6 and SA-9 to SA-15 each have an
   `ensures` over the plain inputs or an SA lemma that opens the closed
   spec function. `spec_typing_here` has only a one-way clause of its
   own, but SA-14's first clause fixes it.
4. **"Not proved" and the readings.** Honest, and HS9-2 is in it. Stale
   in four places (HS9-7). HS9-1, HS9-3 and HS9-4 are readings the owner
   has not been asked.
5. **The caller.** `receipts.rs` reports the facts as they are and
   carries the answer out in order; the account list only grows, so an
   `AcctRef` keeps naming one account. `main.rs:806` always gives the
   actors a settings route, so `ConfirmRead::Absent` and
   `PrivacyRead::Absent` arise only in tests, as the section says. HS9-5
   and HS9-6 are the two places where the call is not what the design or
   the spec's wording assumes.

## Considered and dropped

- A typing permit is issued in an inactive window (SA-2 has no
  `window_active` for typing): batch M dropped it as design-silent. The
  glossary calls focus "the one panel that receives keystrokes"
  (`docs/architecture.md:295`), which an inactive window's panel does
  not, so the design leans against it; but a permit is handed out only
  on a draft change, and the notice lapses after 4 s. No leak found.
- Two windows give two focus states, so SA-3's "one account" is per
  window: only one window opens today (`kyubi-ui/src/lib.rs:116`);
  `workspace::NewWindow` is designed, and the owner should look again
  when it is built.
- `first-in-session` is one flag per account while the setting resolves
  per room, so a confirmation in room B covers room A: the design says
  the confirmation "names the account" and is silent on rooms.
- A confirmation names the account and not the send or the room, so the
  core cannot tell which send was confirmed: the design asks only that
  it name the account; D70's "the send it names and no other" is the
  panel's, and `send_confirm_continue` takes the panel's own waiting
  send.
- `ConfirmRead::Absent` goes by `never`, and a confirmation counts
  before the send succeeds: recorded readings (`TODO.md`, readings of
  section 9); batch M dropped both.
- A read receipt that fails, or whose timeline is not open in the actor
  (`NotOpen`), is not asked again until a new row, refocus or
  reactivation: it under-sends; batch M dropped it.
- A permit is spent later than it was issued (a busy actor), after focus
  has moved: inherent in a token; the typing stop follows it in the same
  channel, and a read receipt is one request.
- A refocus or a reactivation asks for the same receipt again: the SDK
  sends none that does not move the receipt on (`should_send_receipt`).
- Opening a room whose restored draft fires the composer's change event
  turns a typing notice on without a keystroke: the design's letter
  (focus and a non-empty draft) allows it.
- `typing_step` given a read permit ends the notice that is on: the
  shell calls it for typing permits only.
- `receipt_permit` stays public beside `ReceiptWatch::step`: no shell
  code outside tests calls it.
- `ReceiptWatch::step` does not say its permit was issued under the
  step's focus: ghost, and the handing-out is fixed by the step's focus
  (batch M dropped it too).
- Pins, reports and redactions take no send-as permit: the design names
  message, reply, quote, edit and reaction; silent on the rest.
- The design is silent on whether the watch's stop needs a permit, and
  on what "session" means when an actor restarts (it asks again, the
  safe side).

Files with no finding in their own text: `send.rs` (the findings above
are about what its inputs leave out and how it is called).
