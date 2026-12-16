# Batch M: sending-account checks (9), notification decision (10), timing schedule (11)

Checkout 62a688f1. Read only: no cargo, Verus or `just` was run, and no
running app or notification daemon was observed. Claims about GPUI,
notify-rust and matrix-sdk come from their locked sources in the cargo
registry.

## Coverage

Every public function of the four files, each with its shell callers:

- `send.rs`: `receipt_permit`, `send_check`,
  `ReceiptPermit::{account, room, thread, kind}`,
  `SendPermit::{account, room}`,
  `SendSession::{unconfirmed, check, confirmed}`,
  `ReceiptWatch::{idle, step, read_not_taken, typing_not_taken}`,
  `receipt_public`, `typing_step`, `hold_send`, and the SA lemmas.
- `notify.rs`: `decide_notification`, `badge_total`, `account_counts`,
  `dnd_holds`, `delivery_for`, `delivery_of`, and the NT lemmas.
- `notify/report.rs`: `NotifySession::{start, step}`,
  `counts_as_encrypted`, `settings_as_read`, `muted_as_read`,
  `muted_for_badge`, `thread_rules_apply`, `posted_text`, and the
  lemmas.
- `timing.rs`: `delay_in`, `gate_open_delay`, `phase_in`,
  `startup_schedule`, `fan_out_schedule`, and the TM lemmas.

Not covered: none.

By file: `send.rs` has no finding. `notify.rs` has M-5 and M-6, and its
callers M-2, M-3 and M-8. `notify/report.rs` has no finding in its
contracts, and its callers M-1 and M-4. `timing.rs` has M-7.

No finding is WEAK. Every public exec function is pinned by equality to
a spec function, or by `startup_ok` / `fan_out_ok`, which the TM-4
lemmas show to have one answer. An always-refuse or constant body fails
each of them. So there is no wrong body to run; every "Wrong body" below
is "none".

## Findings

Most serious first, except that M-8, which is already recorded, is last.

### M-1. WRONG (shell). A message's text reaches the Linux notification daemon as markup

- **Function:** `posted_text`,
  `crates/kyubi-core/src/notify/report.rs:661` (NT-15 fixes the body as
  the sender's name, `": "` and the text, byte for byte). Posted by
  `Notifier::post`, `crates/kyubi-ui/src/workspace/notifier.rs:87`.
- **Design:** "The OS is never handed a URL to fetch."
  (docs/privacy-and-security.md:1621).
- **Input:** Linux, `notifications.content = full`, an unencrypted room,
  a message whose body is `<a href="https://x.example/">Sign in</a>` or
  `<img src="...">`. At `sender`, a display name that holds the tags
  does the same.
- **Gives / wants:** the body is passed on unescaped. gpui-pre-linux
  0.3.14 (`src/linux/system_notifications.rs`) calls
  `.body(&notification.body)`, and notify-rust 4.19.0 sends it as is.
  The Desktop Notifications specification 1.3, section 4, lets a server
  read the body as markup, with `<a href>` and `<img src>` among the
  tags
  (<https://specifications.freedesktop.org/notification/latest-single/>).
  So another user can put a link with a label of their choice, or an
  image reference, into a system notification. The design wants text.
  Ordinary text such as `a < b & c` may also be dropped or malformed.
- **Limits:** the specification says an image must be a local file, so a
  conforming daemon does not fetch a remote one. What each daemon does
  was not tested. Windows (`SetInnerText`) and macOS (`setBody`) take
  plain text. The default, `generic`, shows neither text nor sender.
- **Wrong body:** none. The contract speaks of text and never says the
  receiver may parse it. Either the shell escapes the body on Linux, or
  the core takes "the body is markup" as a fact and escapes.
- **Confidence:** high that the raw string is sent; medium on what a
  given daemon renders.
- **Known:** no.

### M-2. WRONG (shell). On Linux a `Merge` is shown beside the first notification

- **Function:** `decide_notification`,
  `crates/kyubi-core/src/notify.rs:893` (NT-4's `Merge`), carried out by
  `Notifier::post`, `crates/kyubi-ui/src/workspace/notifier.rs:87`.
- **Design:** "When two local accounts receive the same event (same
  event ID in a shared room), kyubi shows one notification with both
  markers." (docs/accounts-and-crypto.md:907).
- **Input:** Linux, accounts A and B in one room, one message. A's facts
  arrive first, then B's.
- **Gives / wants:** the core answers `Show`, then `Merge`, and the
  shell posts both under one tag. gpui-pre-linux 0.3.14 uses the tag
  only to route responses: it sets no replaces-ID, and its `dismiss`
  does nothing. The user sees two notifications for one message. If A is
  at `full` and B at `generic`, the merge is cut to `generic` but A's
  earlier one, with the text, stays up. The design wants one.
  docs/verification.md:6591 lists "the shell shows a `Merge` in place of
  the earlier notification and not beside it" as assumed; on Linux the
  assumption is false.
- **Wrong body:** none.
- **Confidence:** high (from the source).
- **Known:** no. TODO.md's Done item "Desktop notifications: what is
  left" says the notifier "replaces the event's notification on a
  `Merge`", with no exception for Linux.

### M-3. WRONG (shell). The list of own accounts leaves out accounts that have not started

- **Function:** `decide_notification`,
  `crates/kyubi-core/src/notify.rs:893`, argument `own` (NT-3). Fed from
  `ProfileIds::own`, which only `add_own` fills
  (`crates/kyubi-matrix/src/account/notify.rs:157`, called at `:409`
  when an account's notification task starts).
- **Design:** "Events sent by another local account's user ID do not
  notify by default (`notifications.from_own_accounts: false`)."
  (docs/accounts-and-crypto.md:910).
- **Input:** accounts A and B share a room. B has not started: it waits
  out its start delay (up to 30 s), or its start failed, or it has been
  paused since launch. B's user writes from a phone.
- **Gives / wants:** `own` lacks B's user, so A shows a notification.
  The design wants none. The list also never forgets: after B is
  removed, messages from B's user stay silent until kyubi restarts.
- **Note:** the manager already has the right list. `OwnUsers` records
  an account's user before its start delay and forgets it on removal
  (`crates/kyubi-matrix/src/account/manager.rs:637` and `:502`). The
  notification path does not read it.
- **Wrong body:** none.
- **Confidence:** high.
- **Known:** no. Near: Q258 (2) asks what a locked account, whose user
  ID cannot be read, means for verification, not for notifications.

### M-4. WRONG (shell). Thread replies that are not `m.room.message` skip the thread rule

- **Function:** `thread_rules_apply`,
  `crates/kyubi-core/src/notify/report.rs:626`, argument `in_thread`
  (NT-9). Fed by `read`,
  `crates/kyubi-matrix/src/account/notify.rs:479`, through `:674`.
- **Design:** "A thread reply notifies only when the user is subscribed
  or mentioned." (docs/features-and-mscs.md:1828).
- **Input:** an encrypted room with `threads.notify = subscribed`, a
  thread the user is not subscribed to, and a reply in it that does not
  decrypt. Its `m.thread` relation is in clear on the `m.room.encrypted`
  event. A sticker or a poll start in the thread does the same.
- **Gives / wants:** `read` takes the thread root from
  `AnySyncMessageLikeEvent::RoomMessage` alone; every other event gets
  `thread_root: None`. So `in_thread` is false, the thread rule is not
  asked, and the event notifies if the push rules flag it, which the
  default rule `.m.rule.encrypted` does. The design wants silence.
- **Wrong body:** none.
- **Confidence:** high.
- **Known:** no. TODO.md's "Desktop notifications for thread replies"
  records the thread rule as built and does not name these events.

### M-5. DOUBT. At `full`, an event with no message text posts an empty text

- **Function:** `spec_notification`,
  `crates/kyubi-core/src/notify.rs:304` (NT-2, NT-21), through
  `decide_notification` at `:893`.
- **Design:** "The answer's `text` is the event's message text where the
  body is shown and the fixed text otherwise" (docs/verification.md,
  NT-2). No document says what an event without message text shows.
- **Input:** content `full`, an undecryptable message, a sticker or a
  poll start from "Ana". The shell passes `body = ""`
  (`crates/kyubi-matrix/src/account/notify.rs:490`).
- **Gives / wants:** text `""`, so the notification reads `Ana: `. At
  `sender`, a level that reveals less, the same event reads
  `Ana: New message`. An empty room name has its own case (NT-22); an
  empty body has none. Probably wanted: the fixed text when the body is
  empty.
- **Question for the owner:** should an event with no message text show
  "New message" at `full`?
- **Wrong body:** none.
- **Confidence:** high on the behaviour; the rule is the owner's.
- **Known:** no.

### M-6. DOUBT. A merged notification takes the room's encryption from the last event alone

- **Function:** `spec_notification`,
  `crates/kyubi-core/src/notify.rs:304` (NT-4, NT-21). `Shown` keeps
  each account's settings but not whether its event counted as
  encrypted.
- **Design:** "A notification that names several accounts (NT-4) is cut
  to the lowest of their levels, so it reveals no more than any of them
  allows." (docs/verification.md:6292, NT-2).
- **Input:** one unencrypted room and one event; both accounts at `full`
  with `encrypted_text` off. A's client does not know the room's state
  yet, so it counts as encrypted (NT-11). B reports the room as not
  encrypted.
- **Gives / wants:** A's `Show` carries "New message". B's `Merge` has
  `ev.encrypted == false`, so it shows the text under both accounts'
  names. A alone would not have shown it. The design wants no more than
  A allows. `lemma_nt2_merge_respects_every_account` (`:1545`) does not
  see it, since its clause on encrypted text assumes `ev.encrypted`.
- **Limits:** it needs two accounts that disagree about one room, which
  docs/verification.md:6591 lists as assumed not to happen. NT-11's
  unknown state is how it can. It cannot arise until M-8 is done, since
  `encrypted_text` is always on today.
- **Wrong body:** none.
- **Confidence:** medium-low that it matters.
- **Known:** no. Near: Q265, which asks other readings of NT-21 to
  NT-24.

### M-7. DOUBT. Accounts can start in the same instant, because start delays are whole seconds

- **Function:** `startup_schedule`,
  `crates/kyubi-core/src/timing.rs:589`, carried out at
  `crates/kyubi-matrix/src/account/manager.rs:697`
  (`begun + Duration::from_secs(step.wait)`).
- **Design:** "Accounts start syncing after independent random delays."
  and "two accounts that act together can be linked by colluding
  homeservers even when Tor keeps their circuits apart"
  (docs/architecture.md:448, D11).
- **Input:** `startup_delay_max_secs = 30`, two accounts whose seeds
  both draw 12.
- **Gives / wants:** both get `wait = 12` and the same deadline, so
  their timers fire together. Two accounts tie about 1 launch in 31;
  among five accounts some pair ties in about 29 % of launches.
  Independent delays in a finer unit would make a tie this close rare.
- **Against it:** docs/verification.md:6779 accepts this openly: "two
  accounts may start in the same second". But equal waits from one
  origin give the same instant, which is closer than the same second.
- **Question for the owner:** should start delays be in milliseconds, or
  be kept apart?
- **Wrong body:** none.
- **Confidence:** high on the behaviour; the rule is the owner's.
- **Known:** in part. Q120 asks it of `gate_open_delay` for Tor gates,
  not of application start.

### M-8. WRONG (shell). `show_encrypted_text` and `show_room` are never read

- **Function:** `settings_as_read`
  (`crates/kyubi-core/src/notify/report.rs`, NT-23), given
  `SettingRead::Absent` for both at
  `crates/kyubi-matrix/src/account/notify.rs:592`; and
  `decide_notification`, given `room_name: ""` at
  `crates/kyubi-ui/src/workspace/notifier.rs:113`.
- **Design:** the answer to Q136 (D78) makes both a setting:
  `notifications.show_encrypted_text` (default `true`) and
  `notifications.show_room` (default `false`). Meanwhile
  docs/privacy-and-security.md:1603 still promises "more only where
  `notifications.content` allows it, and never an encrypted room's
  text".
- **Input:** content `full`, a message in an encrypted room.
- **Gives / wants:** the text goes to the operating system, and the user
  has no setting to stop it short of lowering `notifications.content`.
  The egress review the code ships under says it never does.
- **Wrong body:** none.
- **Confidence:** high.
- **Known:** yes. TODO.md, "The owner's answers of 2026-12-12 in the
  core and the shell" (near line 3112). That item wants the egress
  review made again "before the shell passes the setting", but the
  absent setting already reads as `true`, so the text is shown before
  that review.

## Considered and dropped

Contracts:

- `ReceiptWatch::step` does not say its permit was issued under the
  present focus: that field is ghost, and the type invariant covers it.
- `fan_out_schedule` with equal or inverted bounds gives a fixed gap: it
  has no caller, its bounds are constants, and "Not proved" says so.
- `fan_out_schedule` draws order and gap from one seed: each is still
  fixed by its seed and in bounds, and nothing calls it.
- `decide_notification` takes "do not disturb" as one value for the
  process, though accounts-and-crypto.md speaks of accounts: D66 and
  configuration.md settle it as the session toggle.
- An event up to five minutes older than the session start notifies: D69
  decided it.

Callers:

- Sending paths (text, reply, reaction, attachment, poll, thread) each
  go through `SendSession::check`, and permits are passed by value:
  right.
- The unthreaded receipt covers thread replies the main timeline shows:
  the egress inventory (row 44) and D61 say so.
- `threads::MarkRead` reads the receipt setting beside `receipt_public`:
  already noted in verification.md and TODO.md.
- NT-10's "first sync done" fact: matrix-sdk-ui 0.20.0 sets the state
  after a successful response, so the fact is right.
- An event and a state that reach the notification task out of order
  could only hold an event back; "Not proved" lists it.
- Two windows of one profile could each post: only one window opens
  today.
- Timers of several accounts may tick together after the machine wakes:
  they send nothing today.

The design is silent:

- A typing notice while the window is inactive but the composer has
  focus. The rule names only focus and draft.
- A read receipt whose request failed is not tried again until a new row
  or a new focus.
- `composer.confirm_send` absent reads as `never`, and a confirmation
  counts before the send has succeeded.
- The title is empty when no account label is shown and no room is
  named.
- A merged notification opens the first account's context even where
  only the second's label is shown.
- A failed read of `threads.notify` silences events outside threads too.
  It fails closed.

Stale text, no behaviour:

- The comment on `counts_as_encrypted` (`notify/report.rs:424`) still
  says an encrypted room carries no message text at any level; NT-21
  replaced that.
- A "stub (D77)" comment is left in the proved body of
  `decide_notification`.
- docs/verification.md calls NT-22 "not proved yet" in one place and
  proved in the section's introduction.
