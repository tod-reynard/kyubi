# Batch V: account state (18), pending invites (24), verification actions (25)

Read at b8a11795. Nothing was built or run. No finding needs a wrong
body: every contract pins its function to one answer, so a body that
differs fails the gate. The findings are about the answer itself, or
about what the shell feeds in.

## Functions covered

- `account_state.rs`: `at_start`, `after_unknown_token`, `after_sync`,
  `after_stop`, `sync_phase`, and the lemma statements of AS-1 to AS-8.
- `account_state/edges.rs`: `at_restore`, `after_unlock`,
  `after_bridge`, `after_pause`, `after_resume`, `after_server_check`,
  `sign_in_again`, `after_sign_in`, and the lemma statements of AS-9 to
  AS-15.
- `invite.rs`: `PendingInvites::empty`, `get`, `next_key`, `step`, the
  private helpers' contracts, and the lemma statements of IV-1 to IV-10.
- `key_verification.rs`: `ActionSet::has`, `ActionSet::is_empty`,
  `flow_step`, `allowed`, `permits`, and the lemma statements of KV-1 to
  KV-8.
- `key_verification/cross.rs`: `cross_query_permit`,
  `cross_sign_permit`, both permits' accessors, and the lemma statements
  of KV-9 to KV-12.
- `key_verification/own.rs`: `party`, `request_permit`,
  `RequestPermit::other`, `allowed_with`, `permits_with`, and the lemma
  statements of KV-13 to KV-16.

Not covered: none. Proof bodies were skimmed only. `gate::refresh_due`
and `poll::sync_returned` were read only as users of `sync_phase`.

Callers read: `kyubi-matrix` `account/actor.rs`, `actor/state.rs`,
`manager.rs`, `crypto.rs`, `own_users.rs`, `room.rs`; `kyubi-ui`
`workspace/verification.rs`, `workspace/invites.rs`. "SDK" below is
matrix-sdk, matrix-sdk-ui and matrix-sdk-crypto 0.20.0 in the cargo
registry.

## Findings

### V-1. WRONG: a sync report takes a Tor account out of "waiting for Tor" while its bridge is down, and `Ready` then does not start it

- Where: `after_sync`, `crates/kyubi-core/src/account_state.rs:280`,
  with `after_bridge`, `account_state/edges.rs:309`.
- Design: "It closes every Tor account's connect gate at once and marks
  those accounts 'waiting for Tor'" and "If the helper or the external
  Tor is unreachable, requests fail. ... The UI shows 'waiting for Tor'
  for each affected account" (privacy-and-security.md, Restart step 1
  and Fail-closed rule 3). After the helper restarts, "sync resumes and
  the message is sent once" (testing-and-automation.md, "Tor helper
  killed mid-request"). The summary row of verification.md says a `tor`
  account whose bridge is down "is in no state that reaches the
  network".
- Input: a `tor` account in `Syncing`; the helper dies.
  1. `after_bridge(Syncing, Tor, Down)` is `WaitingForTor`.
  2. The gate now refuses connections, so the sync service ends on an
     error: `after_sync(WaitingForTor, Error)` is `Error`.
  3. `after_bridge(Error, Tor, Ready)` is `Error`.
- The spec gives `Error` for the whole outage and after it. No step
  answers `Starting`, so the stepping rule never has the actor start
  sync again. The design wants "waiting for Tor", then syncing.
- This is the ordinary order of events, not a race: closing the gate is
  what makes sync fail. verification.md admits only a late `Running`
  report as the run "not closed by the rule". The report does not carry
  the gate, and `after_sync` has no input for it or for the policy.
- Not live yet: nothing reports a bridge at run time.
- Wrong body: none (the values settle it).
- Confidence: high on the values, medium-high that the SDK's report
  comes after `Down`.
- Known: in part. Q192 (4) asks about the display (`Offline` while the
  bridge is down), and TODO.md's announcer item repeats it. That `Ready`
  then leaves the account in `Error` is not recorded; TODO.md "timed
  delays" covers restarts after an error in general. The false sentence
  in the summary row is not recorded.

### V-2. WRONG (shell): two session changes in quick succession end the task that reports a rejected token

- Where: `crates/kyubi-matrix/src/account/actor.rs:1187`,
  `while let Ok(change) = changes.recv().await`, which feeds
  `after_unknown_token` (`account_state.rs:234`).
- Design: "`TokensRefreshed`: write the new `Client::session()` to the
  keyring at once. A lost refresh token signs the account out" and "With
  `soft_logout` true the account moves to `SoftLoggedOut` ... Otherwise
  it moves to `SignedOut`" (accounts-and-crypto.md, Token refresh).
- The SDK's channel is `broadcast::Sender::new(1)`
  (`authentication/mod.rs:125`). When a second change is sent before the
  first is read, tokio's `recv` returns `Err(Lagged)` and stays
  subscribed. The loop treats that as the end.
- Input: the server revokes the token. The room list sync, the
  encryption sync and a send each broadcast `UnknownToken`
  (`client/futures.rs:113-135`), so two may arrive before the task runs.
  The window is widest after `TokensRefreshed`, while the task awaits
  the keyring write. The SDK's own send-queue test
  (`..._is_unwedged_on_lag`) sends exactly that pair.
- Result: the core is never asked. The account shows `Error` from the
  sync report, not signed out; the key pool is not told; and every later
  refreshed token goes unwritten for the rest of the run.
- AS-1 to AS-4 are right. They are not reached.
- Wrong body: none (shell).
- Confidence: high on the mechanism, medium on how often it happens.
- Known: no.

### V-3. WRONG: stopping a paused account's actor loses the pause, and a resume then does nothing

- Where: `after_stop`, `account_state.rs:326`, with `after_pause` and
  `after_resume`, `account_state/edges.rs:358` and `:386`.
- Design: "Paused --> Starting: user resumes" (accounts-and-crypto.md,
  States), and "A paused account sends nothing at all: no sync, no
  receipts, no presence, no backup uploads" (same section), for which
  verification.md expects "that a paused account's actor is stopped".
- Input: the user pauses a syncing account. `after_pause(Syncing)` is
  `Paused`. The actor is stopped because of it, and its shutdown always
  ends in `after_stop` (`actor.rs:2092`): `after_stop(Paused)` is
  `Stopped`. The user resumes: `after_resume(Stopped, true)` is
  `Stopped`.
- The account reads "stopped" instead of "paused", and the resume has no
  effect until the user pauses a second time. The order the stepping
  rule asks for ("in the order the actor learns of the events") is the
  one that fails; only stop before pause works, and nothing says so.
- `Unsupported` is lost the same way, against D13's "shows a clear
  'server not supported' state", if a running actor learns it.
- Not live yet: pause is not built.
- Wrong body: none (the values settle it).
- Confidence: high on the values, medium that the shell would step in
  this order.
- Known: no. Q192 (2) asks about starting a stopped account by a pause
  and a resume, not about a pause that the stop overwrites.

### V-4. WRONG (shell): a network outage reaches the core as `Error`, so `Offline` is never entered

- Where: `SyncReport`, `account_state.rs` (the enum and
  `spec_after_sync:80`); `report_of`,
  `crates/kyubi-matrix/src/account/actor/state.rs:58`.
- Design: "Syncing --> Offline: network error", and "An account is in
  `Error` when its sync stopped on an error that is no network error"
  (accounts-and-crypto.md, States).
- The SDK sets `State::Offline` only when the service was built
  `with_offline_mode` (`sync_service.rs:83` and `:328`). Kyubi builds it
  without (`actor.rs`, `SyncService::builder(client).build()`; D73: "not
  used"). Any failure is then `State::Error(error)`, and `report_of`
  drops the error.
- Input: the network goes away. The SDK reports `Error(..)`, the core
  gets `SyncReport::Error`, and the answer is `Error`. The design wants
  `Offline`.
- What rests on it: `poll::sync_returned` ("`now` is `Syncing` and
  `last` is `Offline`", `poll/retry.rs:555`) can never hold once it is
  wired; and section 18's reading that a `tor-external` account's "sync
  reports `Offline`" when its endpoint is down is false.
- The core's doc for `SyncReport::Offline` describes a report this build
  cannot send. Either the shell needs to say which errors are network
  errors, or the input needs that fact.
- Wrong body: none (shell).
- Confidence: high.
- Known: no. Q72 and D73 record that offline mode is not used, but not
  that this makes `Offline` unreachable.

### V-5. DOUBT: the cross-signing comparison accepts a key that both sides got from a server

- Where: `cross_sign_permit`, `key_verification/cross.rs:368`.
- Design: "kyubi compares that identity's `master_key()` with the master
  key that B's own client holds for itself. Only if they are equal does
  it continue" (accounts-and-crypto.md, Cross-verifying own accounts).
  It does not say whether B's client must have verified that key.
- The SDK fills a client's own identity from its `/keys/query` response
  (`identities/manager.rs:603`) and keeps `is_verified()` apart, which
  is false until the user verifies or recovers
  (`identities/user.rs:1157`).
- Input: B is logged in and its device not verified. B's homeserver
  serves a false master key K' for B, to B and over federation to A.
  `fetched` and `held` are both K', so the spec gives a permit and A
  signs K'. A then shows whoever holds K' as a verified B. With A and B
  on one homeserver, that server alone can do it.
- The comparison proves something only when `held` comes from B's
  private keys or a verified identity. The same document has the SDK add
  a master key to the SAS MAC only "when its own identity is verified".
  The contract has no input for it, and section 25's "Not proved" list
  does not name it.
- Not live yet: nothing cross-verifies.
- Wrong body: none (an input is missing).
- Confidence: high on what the SDK holds, medium that the owner wants
  the extra condition.
- Known: no. Q194 lists four other readings.

### V-6. WRONG: a `tor-external` account never shows "waiting for Tor"

- Where: `spec_waits_for_bridge`, `account_state/edges.rs:70`;
  `after_bridge`, `:309`.
- Design: "If the helper **or the external Tor** is unreachable,
  requests fail. Nothing retries outside the proxy. The UI shows
  'waiting for Tor' for each affected account" (privacy-and-security.md,
  Fail-closed rule 3, which that section calls decided by D6; emphasis
  added).
- Input: `after_bridge(Syncing, TorExternal, Down)` is `Syncing`, and no
  other function gives `WaitingForTor`. With the user's Tor stopped the
  account reads `Error` (V-4).
- The spec's reason, that kyubi does not supervise the user's Tor, says
  why the fact is hard to get. It does not change the rule.
- Wrong body: none (the values settle it).
- Confidence: high that the two disagree; the owner may prefer to change
  the design.
- Known: Q192 (4), and Q315 (2) for the announcer. Neither quotes the
  rule the reading departs from.

### V-7. WRONG (shell): the list of own accounts is given as read when some accounts are missing from it

- Where: `actor.rs:2403` (`own_users`), `:2410` (`party`) and `:2423`
  (`request_permit`), which feed `party` (`own.rs:151`) and
  `request_permit`.
- Design: "kyubi never uses it between its own accounts"
  (accounts-and-crypto.md). verification.md §25: "The list counts as not
  read while the user ID of one of its accounts cannot be read", and the
  list is to hold an account "in every state in which kyubi can read its
  user ID (paused, signed out, not yet started)".
- Input: accounts A and B in one profile, B locked, or paused since
  kyubi started. A asks B's user to verify. The shell passes
  `Some([A])`, the core answers `Other`, the permit is issued, and A's
  homeserver gets the key query and, where a direct room exists, the
  request. With the fact the spec assumes (`None`) it is refused.
- The accounts of other profiles are left out as well.
- Also: an actor started without a list passes `Some([])`, not `None`
  (`map_or_default`), so the missing list fails open. Only tests start
  one that way today.
- Wrong body: none (shell).
- Confidence: high.
- Known: Q258 (1) and (2), and TODO.md "Refuse interactive verification
  between own accounts", which says the shell chose this on purpose. The
  empty list for an actor without one is not recorded.

### V-8. DOUBT (shell): a verification request can send an invite that no `UserInvite` asked for

- Where: `actor.rs:2360`, then the SDK's
  `UserIdentity::request_verification`; against component 24's `step`.
- Design: "When the MSC4268 history share that runs before an invite
  fails, kyubi shows the failure with two named actions ... It does
  nothing without the user's choice" (D46), and "Only once the other
  user has joined ... does kyubi send the verification request into that
  room" (D47).
- The SDK's `get_dm_room` matches on `m.direct` alone under its default
  definition, so it also finds a direct room the other user has left.
  `request_verification` then calls `room.invite_user_by_id`, which
  shares the room's history first, and sends the request at once
  (`identities/users.rs`, `request_verification_impl`).
- Input: the other user left the direct room; the user asks to verify
  them. They are invited, with the history shared, without an invite
  command. The invite is in no `PendingInvites`. A failed share is
  answered as a failed verification request, with neither choice, and
  the request is sent before they join.
- D47 speaks only of there being no direct room, so whether a left one
  counts is the owner's.
- Wrong body: none (shell).
- Confidence: medium-high, from source only.
- Known: in part. Q313 (4) asks about a direct room the other user has
  only been invited to. The invite with its history share is not
  recorded.

### V-9. WRONG (shell): the verification panel offers actions the actor refuses in a flow with an own account

- Where: `crates/kyubi-ui/src/workspace/verification.rs:220` (`allowed`)
  and `:720` (`permits`), where KV-15 gives `allowed_with` and
  `permits_with` (`own.rs:240`).
- Design: the panel "offers, and draws as the selected flow's 'Actions',
  only what the core's `allowed` gives for the flow's step"
  (ui-and-keyboard.md), and "the panel asks `allowed_with`"
  (verification.md §25).
- Input: a request from another account of the profile. The panel offers
  `Accept`; the actor answers `NotAllowed`. Nothing is sent, so the harm
  is a misleading offer with no reason given.
- Wrong body: none (shell).
- Confidence: high.
- Known: TODO.md, "Refuse interactive verification between own accounts"
  ("Still open: the panel's `allowed_with`"), and Q259 (2).

### V-10. DOUBT: an account the server administrator locked has no state

- Where: `AccountState` and `SyncReport`, `account_state.rs`.
- Outside fact: servers "MUST return a 401 ... with an `M_USER_LOCKED`
  error code and `soft_logout` set to true", and clients "SHOULD retain
  session information ... and inform the user that their account has
  been locked", and "continue to make rate-limited requests to `/sync`"
  (Matrix spec v1.19, Account locking, since v1.12).
- ruma has `ErrorKind::UserLocked`, and the SDK broadcasts only
  `UnknownToken`. The account therefore ends in `Error`, with nothing to
  tell the user and nothing that tries again.
- That it is not `SoftLoggedOut` is right, since a login cannot help
  until the lock is lifted. The design never mentions the lock. The name
  `Locked` is taken by the keyring.
- Wrong body: none (an input and a state are missing).
- Confidence: high on the facts; whether kyubi wants it is the owner's.
- Known: no.

### V-11. DOUBT: "the emoji differ" is sent as an ordinary cancellation

- Where: `FlowAction`, `key_verification.rs`; the shell's
  `CancelVerification`, `actor.rs:1723`.
- Design: "`x` | `verification::Cancel`: cancel, for example because the
  emoji differ" (ui-and-keyboard.md).
- Outside fact: the spec has a code of its own, "`m.mismatched_sas`: The
  SAS did not match", next to "`m.user`: The user cancelled the
  verification", and for strings that do not match asks for "an
  appropriate `m.key.verification.cancel` message". The SDK offers
  `SasVerification::mismatch()`. Kyubi calls `request.cancel()`, which
  sends `m.user`.
- Input: at `Emoji { shown: true }` the emoji differ, the sign of an
  intercepted verification. The other side is told only that kyubi's
  user cancelled.
- Wrong body: none (an action is missing).
- Confidence: high on the facts, low on how much it matters.
- Known: no as a question. Section 25's "Not proved" says the table has
  no such action, without the spec's code.

### V-12. DOUBT (shell): a permit for the account's own user is issued, and the actor then refuses for want of a direct room

- Where: `actor.rs:2360`, after `request_permit` (`own.rs`).
- Design: "two devices of one user verify each other as before"
  (verification.md §25, KV-13), and KV-14 issues the permit for
  `SameUser`.
- For the own user the SDK sends to-device requests and uses no room
  (`CryptoUserIdentity::Own` in `request_verification_impl`). The check
  for a direct room comes first and applies to everyone.
- Input: the user selects their own entry in a members view and asks to
  verify. The permit is issued, the key query leaves, and the answer is
  "no direct chat is shared with that user yet".
- The design describes only incoming requests for own devices, so
  whether kyubi starts one is open.
- Wrong body: none (shell).
- Confidence: medium-high, from source only.
- Known: no.

## Files without a finding in their specification

- `invite.rs`: none. `step` is fixed for every input and phase, the open
  clauses say the same as `spec_step`, and the actor feeds one `Outcome`
  for each `Send`. V-8 is an invite that goes round it.
- `key_verification.rs` (KV-1 to KV-8): none but the missing action of
  V-11. The table and the precedence agree with the SDK source.
- `own.rs` (KV-13 to KV-16): none. V-7 and V-9 are its callers'.

## Considered and dropped

- A soft rejection of an account whose keys were never read, then a
  login with the same device, would keep a store that cannot be opened.
  Such an account has no client, so no rejection reaches it.
- A rejection of the old token that arrives after a new login signs the
  account out again: `after_unknown_token` cannot tell the tokens apart.
  Signing in again is not built, and a new client has its own channel.
- A login for a `Locked` account replaces its store even when the
  keyring is only locked for now, which costs keys an unlock would have
  kept. accounts-and-crypto.md, Restoring at startup, says exactly that.
- A soft sign-out answered with another device is refused, which leaves
  only the account's removal. Q192 (1).
- `Stopped` and `Unsupported` have no edge out but a pause and a resume.
  Q192 (2).
- A failed restore ends `Stopped`. Q227.
- `sync_phase` maps `WaitingForTor` to `Starting`, so facts are not read
  again after a Tor outage. The design asks for it "after the sync loop
  recovers from an error", and no error was reported. It matters only if
  V-1 is fixed.
- The actor does not stop sending when signed out: TODO.md, and section
  18's "Not proved".
- `Outcome { ok: false }` covers an invite request that timed out after
  the server took it, so "was not sent" can be untrue. A second invite
  does no harm, and section 24 leaves `ok` to the shell.
- A failed share and a failed invite request are one failure, so the
  notice does not give the cause D46's design asks for. The SDK returns
  one error, and the design's "Built" paragraph accepts it.
- Nothing dismisses a failed invite, and two invites of one user to one
  room are two entries. The design is silent; section 24 says so.
- A flow whose SAS is done beside a cancelled request reads `Cancelled`.
  The SDK marks the request done before the SAS on the same event, so
  the pair was not found to arise.
- `Confirm` is refused when only decimals were agreed. The design speaks
  of emoji alone.
- `Cancel` in a flow with an own account sends into the shared room.
  Q259.
- The pair's order, `tor-external` as Tor, two accounts of one user, and
  a pair across profiles in `cross_query_permit`: Q194.
- The query permit does not expire between the query and the comparison,
  so a pair taken off the list meanwhile is still signed. The stepping
  rule asks for the list only before the query; the design names the
  pair's entry as an input of the comparison and is met through the
  permit.

The design is silent on: dismissing a failed invite, a server-side
account lock (V-10), trust in the held master key (V-5), a direct room
the other user left (V-8), and starting a verification of one's own
device (V-12).
