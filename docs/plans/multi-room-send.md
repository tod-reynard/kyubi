# Plan: sending one message to several rooms

Status: **accepted** as [D132](../architecture.md#decision-records) on
2026-12-21, with the owner's answers to
[Q402 to Q410](../open-questions.md#for-the-user). Built on 2026-12-22,
and files on 2026-12-23; where the build differs,
[D230 to D232](../architecture.md#decision-records) and
[ui-and-keyboard.md](../ui-and-keyboard.md#sending-to-several-rooms) say
how. The draft record and questions below are kept as they were written;
architecture.md and open-questions.md hold the recorded forms. D132 and
Q402 to Q410 were free on every branch of `origin` and of the owner's
clone that day (the highest taken were D130 and Q400).

Terminology follows the glossary in
[architecture.md](../architecture.md#glossary): a **panel** (what the
owner's request calls a tab), a **tab group** (a pane), the **centre**
and the **docks**, the **navigator** with its **account rail**,
**space tabs** and **room tree**, and a **context**, here always
(account, room).

## What the owner asked

On 2026-12-21 the owner asked for a way to send one message to several
rooms at once, started by a slash command. The rooms might be every
panel of a tab group, every panel in the window, the panel each tab
group shows, or a selection made in a dialog over every room the user
can post in. That dialog should make it easy to select by relationship:
a tree of account, space, subspaces and rooms with a checkbox on each
parent, and perhaps nodes for the open panels too. Sending through more
than one account should ask first, configurably and on by default, since
the same message from two accounts shows they belong to one person.

The plan takes all four of the owner's ways of choosing rooms and makes
them one thing: a picker whose tree holds both the workspace's relations
(this tab group, what is shown, everything open) and the accounts'
spaces, so each way is one key or one checkbox in the same dialog.

## What already constrains it

- **D11, timing.** "No user action fans out to several accounts in the
  same instant unless the user explicitly asks for it, and then with
  jitter." AGENTS.md: "deliberate multi-account actions take per-account
  jitter from the core's schedule". The schedule is
  `kyubi_core::timing::fan_out_schedule`
  ([verification.md §11](../verification.md#11-timing-schedule),
  verified 2026-12-05), whose bounds are open as
  [Q378](../open-questions.md#for-the-user); the shells use one to five
  seconds until it is answered. The owner set this aside for a broadcast
  ([Q408](#q408-how-far-apart-do-the-accounts-and-rooms-go)), since the
  same text links the accounts whatever the timing; D132 records the
  exception.
- **D37, profiles.** A window shows only its profile's accounts, so "all
  accounts" in the picker means the window's profile.
- **D38, the acting account is never in doubt.** Every room entry and
  every composer names its account. The picker must too, on every row.
- **The send-as check**
  ([verification.md §9](../verification.md#9-sending-account-checks),
  verified). A send goes only through the account bound to its context,
  with a `SendPermit` from `send_check`, and a relation to an event of
  another context is refused (`CrossContext`).
  `writing.composer.confirm_send` (`never`, `first-in-session`,
  `always`; room scope) asks before a send where the user set it.
- **D70, one held send.** While a panel holds a send behind a
  confirmation, a second send that would also wait is refused.
- **D15 and D18.** Which rooms a relation names, what a checkbox does,
  whether to confirm, and in what order and at what pace the sends go
  are decisions over plain data, so they go in `kyubi-core`. The shell's
  loop that waits and sends is a sans-IO step.
- **D23.** Nothing on the wire names kyubi. A broadcast is one ordinary
  message per room; no event type, field or account data marks it.
- **D25.** Every click in the picker is a named action with a key, a
  palette entry and `kyubi-ctl do` support, and the picker implements
  `Snapshot` without Matrix identifiers.
- **D10.** A feature that is not part of the core client is a feature
  module with a flag; its views that need `kyubi-ui`'s components are
  hosted there, as the space browser is.
- **Slash commands** come only from feature modules today
  ([features-and-mscs.md](../features-and-mscs.md#composer-slash-commands);
  `kyubi-ui`'s `workspace/slash.rs`). The text after the name, newlines
  included, reaches the command's `parse` (SL-3).
- **Dialogs and pickers are overlays, not panels**
  ([ui-and-keyboard.md](../ui-and-keyboard.md#views)): they take GPUI
  focus, restore it on close and never change the workspace's focus.
- **The room tree** (`kyubi_core::room_tree`,
  [verification.md §41](../verification.md#41-room-tree), verified
  2026-12-16) already turns an account's spaces and their children,
  cycles included, into rows, and its `presence` says whether a panel is
  on screen.

## Proposal

### How it starts

- **`/broadcast <text>`** in any timeline or thread composer opens the
  picker with `<text>` as the message (the name is the owner's answer to
  [Q402](#q402-what-is-the-command-called)). The text is everything
  after the name, so a broadcast can have several lines. With no text
  and no attachment the command is refused with its usage, as other
  commands are.
- **`broadcast::Open`** opens the picker with the composer's whole draft
  as the message, so a message already written can go to several rooms
  without retyping. It is bound in `Composer` to `secondary-shift-enter`
  in every preset ("send to several rooms"), a chord no preset binds in
  `keymap.rs` on 2026-12-21. The palette lists it as "Send to several
  rooms…".
- **Flags skip the picker**
  ([Q403](#q403-may-a-broadcast-ever-skip-the-picker), answered).
  `/broadcast --group <text>` sends to the composer's tab group,
  `--shown` to what every tab group shows, and `--open` to every panel
  of the window; flags combine as a union, and `--` ends them so a
  message may begin with two dashes. The flag words fit the user-visible
  terms [Q346](../open-questions.md#for-the-user) settled on 2026-12-23,
  so they stay. A flag skips the picker and nothing else: a relation's
  barred targets are left out and counted in the status line, an empty
  result is refused, and more than one account still asks first unless
  `writing.several_rooms.confirm_accounts` is `allow`. Reading the flags
  is a rule over the arguments, so it is the core's (BR-13), and the
  command's `parse` only calls it.
- **Without a flag the picker opens.** It is where the user sees which
  accounts will act, so it is the review step even when no confirmation
  follows.

The composer keeps its draft, its mentions and its attachments until the
run starts; cancelling the picker leaves them as they were.

### The picker

An overlay over the window, like the palette, with a filter field at the
top, a tree below it and a summary line at the bottom. Its key context
is `BroadcastPicker`, with the filter's input inside it.

**The tree** has two kinds of top-level node:

1. **This window**, the workspace's relations, for the composer's panel:
   - **This tab group**: every timeline and thread panel of the tab
     group the composer's panel is in.
   - **Shown**: the active panel of every tab group on screen, in the
     centre and in the docks that are shown (the room tree's `presence`
     is `Visible`), where it is a timeline or a thread.
   - **Open**: every timeline and thread panel of the window, under one
     child node per tab group, named as the group's tab bar names it
     ("Centre, group 2", "Left dock").
2. **One node per account of the profile**, in the rail's order, each
   named by its user ID with its marker (D96):
   - one node per top-level space, in the space rail's order, each with
     its subspaces and rooms as the room tree lists them, unfolded;
   - **Rooms outside spaces**;
   - **Direct messages**;
   - beneath a room, one leaf for each of its threads that a thread
     panel of the window shows, and no other thread
     ([Q409](#q409-what-does-a-thread-panel-count-as), answered).

Every leaf is a target: one (account, room), or one (account, room,
thread root) for an open thread. A room that the tree lists in several
places, under two spaces or under a space and "Shown", is one target, so
its checkbox has one state wherever it appears. A space node is never a
target itself: checking it checks the rooms beneath it, and the
subspaces' rooms too, at any depth. A space that contains itself or a
parent is cut where the room tree already cuts it.

**Checkboxes** have three states on a parent: all of the eligible
targets beneath it are checked, some are, or none are. Toggling a parent
whose eligible targets are all checked unchecks them all; toggling any
other parent checks all of them. A target that cannot receive (below) is
shown dimmed with its reason and is never checked.

**What starts checked** is the composer's own place, its room or in a
thread panel its thread, and nothing else, by default
([Q404](#q404-what-starts-checked), answered);
`writing.several_rooms.preselect` can make it the tab group, what is
shown or everything open.

**The filter** narrows the tree to the rooms whose names match, by
`kyubi_core::keys::rank` over the case-folded names as the palette and
the room picker of D63 do, keeping each match's parents so the account
and space stay visible. `broadcast::ToggleMatches` checks every eligible
match, or unchecks them when all are checked.

**The summary line** says how many rooms through how many accounts, and
names each account with its count ("9 rooms through 2 accounts:
`@me:example.org` 6, `@alt:example.net` 3"). When the targets span more
than one account it adds the warning the confirmation repeats.

**Keys**, after fzf's multi-select (`tab` is `toggle+down` and
`shift-tab` `toggle+up` in its default bindings, `man/man1/fzf.1` on
2026-12-21) and the palette's own:

| Keys | Action |
|---|---|
| `up` / `down` | move between rows (`broadcast::SelectPrev`, `SelectNext`) |
| `tab` / `shift-tab` | toggle the row and move down / up (`broadcast::Toggle`) |
| `left` / `right` with an empty filter | fold / unfold the row (`broadcast::Fold`, `Unfold`) |
| `alt-g` / `alt-d` / `alt-o` | check this tab group / what is displayed / everything open (`broadcast::CheckRelation {relation}`) |
| `alt-a` | check or uncheck every filter match (`broadcast::ToggleMatches`) |
| `alt-c` | uncheck everything (`broadcast::Clear`) |
| `secondary-enter` | send, or ask first (`broadcast::Send`) |
| `escape` | close without sending (`broadcast::Cancel`) |

The `alt` keys are bound in `BroadcastPicker`, deeper than the
workspace's, and win inside the picker as the other dialogs' `alt` keys
do ([ui-and-keyboard.md](../ui-and-keyboard.md#default-keymap)); none of
the five is a letter of D119's panel keys. Plain `enter` does nothing,
so a broadcast never goes out from the key that sends one message.

### Which rooms can receive

A target is eligible when, from the account's local state alone:

- the account has joined the room (an invite is not listed);
- the room is not a space and has no tombstone;
- the account may send the event type the server will see: the
  `m.room.encrypted` level in an encrypted room and the `m.room.message`
  level otherwise, as the auth rules compare "the event type's required
  power level" with the sender's (rule 7 of
  `content/rooms/fragments/v8-auth-rules.md` in `matrix-spec`, read
  2026-12-21). This is the room tier's existing "may the user send this
  type" (GT-6,
  [features-and-mscs.md](../features-and-mscs.md#room-tier)) asked for
  one more type, never an SDK helper;
- for a thread, the threads module is active for the room, as the thread
  panel itself needs;
- the account's sync is running and, for a Tor account, its route is up
  (D6): a target whose account is offline is shown with that reason.

The facts are read from the store, which already holds them for every
room in the room list: matrix-sdk-ui 0.20.0 asks for power levels,
tombstone, create, encryption and the space parent and child events in
`DEFAULT_REQUIRED_STATE` (`src/room_list_service/mod.rs`, lines 79 to
105, read 2026-12-21). So opening the picker sends nothing.

**One room through two accounts.** A room is checked through at most one
account
([Q406](#q406-may-one-room-receive-a-broadcast-through-two-accounts),
answered): the same text twice in one room is redundant, and it ties the
two users together in front of everyone there. Checking a room's row
under a second account moves the check there, and the first account's
row clears. Checking a parent leaves a room already checked through
another account where it is, and the summary line says how many rooms
were left with their first account. Where a flag picks the rooms, a room
that two of its panels show through two accounts goes through the
composer's account when that is one of them, and otherwise through the
first of them in the rail's order. Knowing that two targets are one room
uses the shared-room detection the navigator's all-accounts view already
has (RL-3).

### What is sent

- **The composer's message, once per target**, built as the composer
  builds one: `m.room.message` with `m.text`, Markdown rendered to
  `formatted_body` where the target room's resolved
  `writing.composer.markdown` says so. Each room's settings are its own,
  so two rooms may get the body with and without formatting.
- **Mentions stay mentions** ([Q407](#q407-what-happens-to-mentions),
  answered). A user mention is a `matrix.to` link and an entry in
  `m.mentions.user_ids` in every target, as the composer sends it. The
  homeserver's push rules notify a mentioned user only in rooms they are
  in, so elsewhere it is a link to them and no more. `@room` sets
  `m.mentions.room` in every target, and the summary line says how many
  rooms it notifies whole; a room where the account lacks the
  `notifications.room` power level is marked "@room will not notify
  here", and still receives the message. Built on 2026-12-23
  ([D236](../architecture.md#decision-records)).
- **Attachments go as the text does**
  ([Q410](#q410-what-else-may-a-broadcast-carry), answered). The file
  goes through `kyubi-media`'s processing and the attachment review
  once, before the picker opens, so the user confirms its findings once.
  Each target then uploads the processed file through its own account's
  client, under its own `AttachmentPermit`, with a fresh key in an
  encrypted room, as forwarding requires
  ([accounts-and-crypto.md](../accounts-and-crypto.md#never-sending-from-the-wrong-account),
  rule 3), and the draft's text goes with it as the composer sends it.
- **Threads.** A thread target gets the message as a reply in that
  thread, the relation the thread's own composer sends. Its thread root
  is in the target's own context, so the send-as check allows it.
- **No other relation.** A reply or edit target in the draft is dropped
  with a note in the picker, since it names an event of the composer's
  context, which the send-as check refuses elsewhere.
- **Polls and other module content** stay out of the first version.

### Confirmation

After `broadcast::Send` the core answers one of three things: send now,
ask first, or refuse with a reason shown in the picker.

It asks first when either holds:

- **The targets span more than one account** and
  `writing.several_rooms.confirm_accounts` is `ask`, its default
  ([Q405](#q405-how-is-sending-through-several-accounts-confirmed),
  answered), whether the rooms came from the picker or from a flag.
- **Some target's `writing.composer.confirm_send`** asks for that send,
  as the send-as check would decide it (`SendSession::check`).

The confirmation is one dialog that names every account with its marker
and user ID and its number of rooms, and says, for more than one
account, what that risks: "These accounts will post the same text at the
same time. Anyone who reads rooms of more than one of them can tell they
belong to one person, and so can their homeservers, from the text in
unencrypted rooms and from the timing and size of the messages in
encrypted ones." `ctrl-enter` confirms (`broadcast::Confirm`) and
`escape` cancels: back to the picker with the selection kept, or, for a
flag, back to the composer with the draft kept. Because the dialog names
each account, it counts as the confirmation that
`writing.composer.confirm_send` asks for each of its targets: the run
passes `confirmed_for` for them.

It refuses while another broadcast of the window's profile is running
([one run at a time](#sending-order-pace-and-failures)), while the
selection is empty.

### Sending: order, pace and failures

The core turns a confirmed selection into a **plan**, a capability token
the shell cannot build itself, and the shell runs it step by step.

- **Accounts together, with no delay**
  ([Q408](#q408-how-far-apart-do-the-accounts-and-rooms-go), answered).
  Every account of the plan starts at once and works through its own
  rooms. No `fan_out_schedule` gap is drawn: random gaps hide nothing
  when the messages carry the same text, which is the owner's reason and
  the exception to D11 that D132 records.
- **Rooms one at a time within an account.** Each send, its upload first
  when it carries a file, goes through the actor's send-as check and
  matrix-sdk's send queue, so a local echo appears in any open timeline
  of that room; the next room waits until the queue reports the event
  sent or failed. Sending one at a time keeps an account under its
  homeserver's rate limit instead of letting the queue hit it: Synapse's
  default `rc_message` allows a burst of 10 and then 0.2 messages a
  second (`config_documentation.md` on `develop`, read 2026-12-21), and
  matrix-sdk 0.20.0's send queue retries a rate-limited send three times
  (`RequestConfig::short_retry`) and then disables the room's queue
  (`src/send_queue/mod.rs`, around line 1114, read 2026-12-21). Within
  one account no gap is added: the homeserver already knows the rooms
  share a sender.
- **One run at a time.** A second broadcast in the same profile is
  refused while one runs, so the progress, the stop and the retry always
  name one run. This is D70's rule for a held send, extended to a
  running one.
- **Failures** are recorded per room and the run goes on. A room's queue
  that the SDK disabled is enabled again only by the user's retry. When
  the run ends, the status line says how many were sent, and
  `broadcast::RetryFailed` starts a new run over the failed rooms alone,
  through the same confirmation rules.
- **Stopping.** `broadcast::Stop` ends the run after each account's send
  in flight; the rooms not yet reached get nothing. Quitting the app
  does the same: a send already in matrix-sdk's queue is kept there and
  goes on at the next start, as any send does, and nothing records the
  rest.
- **Progress** shows in the status line ("Broadcast: 5 of 9 sent") and
  in a `Status` element for screen readers. The
  [background tasks view](background-tasks-view.md), when built, lists
  it too.

Nothing about the run is written to disk: which rooms one broadcast
reached is a record that ties the accounts together, and kyubi keeps it
in memory for the run's lifetime only.

### Where the decisions live

A new verified component, `kyubi-core::broadcast`, provisionally
[verification.md](../verification.md) §49 with properties `BR-1` on (the
prefix is free on 2026-12-21). The verus-specifier writes it, the
verus-auditor audits it and the verus-prover proves it (D71, D89). An
*unchecked sketch*, in the core's terms (accounts as the layout interns
them, rooms as the interned keys the views hold):

```rust
pub struct Target { pub account: AcctRef, pub room: u64, pub thread: Option<u64> }
pub enum Relation { Group, Shown, Open }
pub struct PanelFacts { pub group: u64, pub active: bool, pub shown: bool,
                        pub target: Option<Target> }   // None: neither a timeline nor a thread
pub fn relation_targets(panels: &[PanelFacts], group: u64, relation: Relation)
    -> (targets: Vec<Target>);

pub enum Barred { NotJoined, Space, Upgraded, CannotSend, NoThreads, Offline }
pub struct Selection { /* private: a set of targets */ }
pub enum Check { None, Some, All }
pub fn toggle(sel: Selection, under: &[Target], eligible: &[Target]) -> (sel: Selection);
pub fn check_state(sel: &Selection, under: &[Target], eligible: &[Target]) -> (c: Check);

pub enum Flag { Group, Shown, Open }
pub enum Flags { None, Relations(Vec<Flag>, usize), Bad }     // usize: where the text starts
pub fn read_flags(args: &[u8]) -> (f: Flags);

pub struct BroadcastPlan { /* private: each account's targets in order */ }   // token
pub enum Planned { Ready(BroadcastPlan), Ask(BroadcastPlan, Asks), Refused(Why) }
pub fn plan(sel: &Selection, same_room: &[(Target, Target)], confirm_accounts: ConfirmAccounts,
            confirm_send: &[(Target, bool)], running: bool)
    -> (p: Planned);

pub enum Heard { Sent(Target), Failed(Target), Stop }
pub enum Next { Send(Vec<Target>), Idle, Done(Tally) }   // Send: at most one per account
pub struct Run { /* private */ }
impl Run { pub fn start(plan: BroadcastPlan) -> (r: Run);
           pub fn step(&mut self, heard: Option<Heard>) -> (next: Next); }
```

The specification frozen on 2026-12-22 is
[verification.md §49](../verification.md#49-sending-to-several-rooms),
which replaces the sketch and the list below: there is no `same_room`,
since the window's room numbers compare across accounts, and a parent is
`All` when its toggle unchecks (BR-4). Its audit of the same day changed
the API again: `barred` reads the target and the event type's own level,
`plan` takes the composer's account after a flag and asks when a target
goes through another ([D230](../architecture.md#decision-records)),
refuses an account outside the profile, and a question is confirmed only
while its targets can still receive.

Properties to state, for the specifier to sharpen:

- BR-1. Relations. `Group` is exactly the timeline and thread panels of
  the given group, `Shown` exactly the active, shown ones of every
  group, `Open` exactly every timeline and thread panel; each lists a
  target once however many panels show it.
- BR-2. Toggle. Toggling changes only targets under the node: if every
  eligible one was checked, all become unchecked; otherwise all become
  checked.
- BR-3. Eligibility. No barred target is ever in a selection.
- BR-4. Parent state. `All` exactly when the node has an eligible target
  and every one is checked, `None` exactly when none is.
- BR-5. One account per room. A selection never holds one room through
  two accounts: checking a room through a second account removes it
  through the first, a parent's toggle adds no room already held through
  another account, and a flag's relation keeps the composer's account,
  else the first in the rail's order. A room's main timeline and its
  thread through one account are two targets, and both may be held.
- BR-6. Asking. The plan asks exactly when it spans more than one
  account and the setting is `ask`, or a target's
  `writing.composer.confirm_send` asks; the question names every account
  of the plan.
- BR-7. One run. A plan is refused while a run is going.
- BR-8. Coverage. A plan lists every selected target exactly once, under
  its own account.
- BR-9. One in flight per account. A run asks for no send through an
  account until that account's previous send has an outcome, and asks
  for every account's first send at once.
- BR-10. Stop. After `Stop`, a run asks for no further send.
- BR-11. Accounting. When a run is done, every target of its plan is
  sent, failed or not reached, exactly one of them, and the tally's
  counts add up to the plan's length.
- BR-12. Totality and determinism.
- BR-13. Flags. `read_flags` reads only leading `--group`, `--shown` and
  `--open`, in any order and number, up to the first other word or a
  `--`, which it skips; anything else that starts with two dashes before
  the text is `Bad`, and a draft with no leading flag is `None`, which
  opens the picker.

### The shell

- **`kyubi-feature-broadcast`**, a feature module (D10): id `broadcast`,
  no switch ([D651](../architecture.md#decision-records)), the
  `/broadcast` command, the `broadcast::` actions and their default
  bindings, and the settings below. Its gate has no server or room tier:
  it only sends what the composer sends.
- **`kyubi-ui`** hosts the picker (`workspace/broadcast.rs`), as it
  hosts the space browser for the spaces module, and runs the plan: a
  `cx.spawn` loop that asks `Run::step`, waits what it says, and sends
  through the target account's `AccountHandle`. It is the only place
  that holds the handles of several accounts at once, per profile (D37).
- **`kyubi-matrix`** gets one actor command that sends one message, with
  its attachment if any, to one room or thread under the send-as check
  and answers when the send queue reports the event sent or failed. It
  is tested against `MatrixMockServer`, including a rate-limited answer.
- **Logs** name events and counts only: `broadcast.planned` (rooms,
  accounts), `broadcast.step` (outcome), `broadcast.done` (sent, failed,
  not reached). No room, account or text, and no `acct-id` either, since
  two `acct-id`s in one log line are the link this feature guards. Event
  names are pinned in tests.
- **Automation.** The picker's snapshot gives its rows by index, kind,
  depth, check state and barred reason, and the summary's counts; a
  `kyubi-ctl` script with two fixture accounts and scripted peers sends
  a broadcast and checks each peer's room, one in flight per account,
  and the flags.
- **Kani.** The shell's conversion of send-queue updates into `Heard` is
  checked against
  [testing-and-automation.md §9](../testing-and-automation.md#9-bounded-model-checking-with-kani)'s
  criteria when it is written.
- **Review.** The change touches account separation, so the
  `shell-reviewer` reviews it once before it lands (D90).

### Settings

| Setting | Max scope | Merge kind | Default |
|---|---|---|---|
| `writing.several_rooms.confirm_accounts` | profile (safety order `ask` ⊑ `allow`) | replace | `ask` |
| `writing.several_rooms.preselect` | profile | replace | `room` (`room`, `group`, `shown` or `open`) |

### Privacy review

- **No new host and no new kind of data.** Each message and each upload
  goes to its account's own homeserver, as a message from its composer
  would; D16's egress inventory gains no destination. The
  [timing table](../accounts-and-crypto.md#timing-linkage-d11) gains a
  row: "Sending to several rooms: every account at once, one room at a
  time within each; the same text links them, so no delay is added
  (D132)."
- **What timing would and would not hide.** In unencrypted rooms the
  same text links the accounts for anyone who reads both, homeservers
  included, and no delay changes that. In encrypted rooms a homeserver
  that cannot read the text still sees two accounts send messages of
  about the same size at the same moment; gaps of a few seconds would
  blur the moment but not the size, so they would buy little there too.
  The confirmation says this in words, and it is the protection the
  owner asked for.
- **Profiles are the boundary.** A broadcast reaches only the window's
  profile (D37). The owner suggested on 2026-12-21 that accounts which
  must never be linked belong in separate profiles, with only the active
  profile connected, and that delays within a profile become an option
  rather than the main protection; that is the profile switcher's
  question ([Q347](../open-questions.md#for-the-user),
  [profile-switcher.md](profile-switcher.md)). Under that model the
  confirmation's warning would also say that accounts which must stay
  apart belong in separate profiles.
- **Nothing stored.** The run is held in memory; logs carry no
  identifier.

## Left out of the first version

- Polls and other module content.
- Reusing one upload across an account's rooms, which would save
  bandwidth on a slow route such as Tor but needs an event built by hand
  instead of the send queue's attachment send.
- Threads that no panel shows.
- Editing or redacting a broadcast everywhere afterwards, which needs a
  record of which events one broadcast made.
- Saved selections ("my announcement rooms"), which would be a named set
  of contexts kept like a named layout.

## Draft decision record

Recorded with the owner's answers as D132 in
[architecture.md](../architecture.md#decision-records) on 2026-12-21;
this is the draft it was taken from.

### D132. Sending one message to several rooms (proposed)

The owner asked on 2026-12-21 for a way to send one message to several
rooms at once, chosen by the workspace's relations or across all rooms,
asking before sending through more than one account.

- **One picker.** `/broadcast <text>`, and `broadcast::Open` from the
  composer, open an overlay whose tree holds the window's relations
  (this tab group, what is shown, everything open) and each account of
  the profile with its spaces, subspaces, rooms outside spaces and
  direct messages, with the threads open in a panel beneath their rooms.
  Every leaf is one (account, room) or one open thread; one room listed
  twice is one checkbox; a parent checks everything eligible beneath it.
  `--group`, `--shown` and `--open` send to a relation without the
  picker, never without the confirmation below.
- **Who may receive.** Only joined rooms that are not spaces and have no
  tombstone, where the account may send the type the server will see
  (`m.room.encrypted` in an encrypted room), and whose account is
  online. A room is held through one account at a time: checking it
  through another moves it, and a flag prefers the composer's account,
  then the rail's order.
- **What is sent.** The composer's message once per target, built under
  that room's settings: its mentions as mentions in every target, its
  attachment processed and reviewed once and uploaded by each target's
  account, and in a thread target as a reply in that thread. No other
  relation; no polls.
- **Asking.** More than one account asks first, by
  `writing.several_rooms.confirm_accounts` (`ask` by default); so does
  any target whose `writing.composer.confirm_send` asks. One dialog
  names every account, says how the accounts can be linked, and counts
  as the confirmation for each of their sends.
- **Order and pace.** Every account at once with no delay, which sets
  D11's jitter aside for this action: the same text links the accounts
  however the sends are timed. Rooms go one at a time within an account,
  each after the previous send's outcome, to stay under the homeserver's
  rate limit. One run at a time per profile; failures are kept and
  retried only on request; a stop or a quit ends the run after the sends
  in flight.
- **Placement.** The decisions are `kyubi-core::broadcast` (BR-1 on),
  through the specifier, auditor and prover; the command, actions and
  settings are the `broadcast` feature module's; the picker and the run
  are hosted in `kyubi-ui`; the actor sends one message at a time under
  the send-as check.
- **Nothing on the wire or on disk names it.** No kyubi event type,
  field or account data (D23), and no record of a run beyond its
  lifetime.

Reason: the owner's request and answers. One picker covers every
relation the owner named with one checkbox model, and the flags reach
the common relations in one line. The acting accounts are named on every
row and in the confirmation (D38), which is what protects them here:
D11's delays exist to hide that two accounts act together, and a
broadcast says so in its text. Every choice is the core's (D15).

## Draft questions

Recorded with their answers in
[open-questions.md](../open-questions.md#for-the-user) on 2026-12-21;
these are the drafts the owner answered.

### Q402. What is the command called?

`/broadcast` or `/announce`, as the owner suggested, or another. The
recommendation is `/broadcast`: `kyubi-core::announce` already names the
screen reader's announcer
([verification.md §34](../verification.md#34-announcements)), and
"announce" in the code would then mean two things. One name, with no
alias, keeps the registry's duplicate check (RG-11) simple.

*Answered by the owner, 2026-12-21:* `/broadcast`, as recommended.

### Q403. May a broadcast ever skip the picker?

A scope word (`/broadcast shown <text>`) could send straight to a
relation's rooms. The recommendation is no for the first version: the
picker is where the user sees which accounts act, `alt-d` and
`secondary-enter` make the shown rooms two keys away, and a scope word
would make text that begins with "shown" ambiguous.

*Answered by the owner, 2026-12-21:* flags may skip the picker but not
the confirmation for more than one account, unless that is turned off.
They are `--group`, `--shown` and `--open`, which fit the words Q346
settled on 2026-12-23.

### Q404. What starts checked?

The composer's own room (the recommendation), or one of the relations:
this tab group, what is shown, everything open. Starting from the
composer's room means a slip of `secondary-enter` sends where the user
was writing anyway; the relations are one key each. The choice becomes
`writing.several_rooms.preselect`'s default.

*Answered by the owner, 2026-12-21:* the composer's own room, as
recommended; in a thread panel, its thread (Q409).

### Q405. How is sending through several accounts confirmed?

(a) Is `writing.several_rooms.confirm_accounts` at profile scope, `ask`
by default, with `allow` skipping the dialog, right? (b) Should one
account sending to many rooms ask too, above some number of rooms? The
recommendation is (a) yes, so a machine policy or lock file can pin
`ask`, and (b) no: the picker's own send key is the review, and a count
would ask most often where nothing is linked.

*Answered by the owner, 2026-12-21:* a dialog that warns, explains the
privacy risk, and asks to confirm or cancel; (a) as recommended. (b) was
not taken up, so one account sending to many rooms does not ask.

### Q406. May one room receive a broadcast through two accounts?

Its members would see the same text from both users. The recommendation
is to refuse until one is unchecked; the alternative is to allow it
behind its own confirmation, which `allow` does not skip.

*Answered by the owner, 2026-12-21:* it is redundant, so a room goes
through one account. In the picker, checking a room through another
account moves it there; with a flag, the composer's account is kept when
it is one of them, and otherwise the first in the rail's order.

### Q407. What happens to mentions?

A mention chosen in one composer names a member of that room only. The
recommendation for the first version: a mention's display text is sent
as plain text with no `m.mentions`, and `@room` refuses the broadcast
with a reason. The alternative is to resolve each mention per room and
mention the user only where they are a member.

*Answered by the owner, 2026-12-21:* mentions stay mentions. User
mentions and `@room` go to every target as mentions; a mentioned user
who is not in a room is not notified there, since push rules run for
members only.

### Q408. How far apart do the accounts and rooms go?

Between accounts the recommendation is Q378's bounds, one to five
seconds counted from the previous account's last outcome, because the
shared text links the accounts more strongly than any gap hides, and a
longer wait only delays the message. Within one account the
recommendation is no added gap, one send in flight at a time. Should a
broadcast instead spread its accounts over minutes, as a setting?

*Answered by the owner, 2026-12-21:* no delay. The same text correlates
the accounts without any timing analysis, so every account starts at
once; within an account the rooms still go one at a time, for the rate
limit. D132 records this as an exception to D11.

### Q409. What does a thread panel count as?

A thread panel shows (account, room, thread root). In the relations it
could be left out and listed as such (the recommendation, since a reply
in a thread is a relation), counted as its room's main timeline, or sent
into its thread. The same answer decides what a thread composer's
`/broadcast` pre-selects.

*Answered by the owner, 2026-12-21:* an open thread panel is at least
offered. Each open thread is a target of its own, in the relations and
beneath its room in the tree, and receives the message as a thread
reply; a thread composer's `/broadcast` pre-selects its thread.

### Q410. What else may a broadcast carry?

Text only in the first version (the recommendation). Attachments would
be uploaded once per account through that account's client, as
forwarding requires
([accounts-and-crypto.md](../accounts-and-crypto.md#never-sending-from-the-wrong-account),
rule 3), and each needs its own `AttachmentPermit`. Polls and other
module content would need each module to say whether its content may be
broadcast. Should either come in a later version?

*Answered by the owner, 2026-12-21:* attachments broadcast as text does.
The file is processed and reviewed once and uploaded by each target's
account; polls and other module content stay out for now.

## Order of work

1. The owner reviews D132 as drafted here (all nine questions were
   answered on 2026-12-21).
2. One documentation commit: D132 with the answers, the questions with
   their answers, the timing table's row, the settings in
   configuration.md, D11's heading and AGENTS.md's D11 rule given the
   exception (done 2026-12-21); then the composer and views in
   ui-and-keyboard.md and the module in features-and-mscs.md, when the
   work starts.
3. The verus-specifier writes §49 and freezes its spec; the
   verus-auditor audits it; it lands first (D71, `--first`).
4. The verus-prover proves BR-1 to BR-13, each attempt in the ledger.
5. The actor's one-message send with its outcome, tested against
   `MatrixMockServer` with a rate-limited answer.
6. The `broadcast` module, the picker and the run in `kyubi-ui`, with
   their actions, bindings, palette entries and snapshot.
7. A `kyubi-ctl` script with two fixture accounts and scripted peers.
8. The `shell-reviewer`'s review, answered; then `just land`.

## Facts checked on 2026-12-21

- matrix-sdk 0.20.0 (the locked version), from crates.io's archive:
  `src/send_queue/mod.rs` disables a room's queue after a transient
  error, rate limits included; `src/config/request.rs` sets
  `short_retry` to three retries; `src/http_client/native.rs` waits the
  server's `retry_after`.
- matrix-sdk-ui 0.20.0: `src/room_list_service/mod.rs`'s
  `DEFAULT_REQUIRED_STATE` holds power levels, tombstone, create,
  encryption and the space parent and child events.
- Synapse, `docs/usage/configuration/config_documentation.md` on
  `develop`: `rc_message` defaults to `per_second: 0.2`,
  `burst_count: 10.0`.
- `matrix-spec` `main`, `content/rooms/fragments/v8-auth-rules.md` rule
  7: an event is rejected when its type's required power level exceeds
  the sender's. That the type is `m.room.encrypted` for an encrypted
  event follows from the event format and was not re-read today.
- fzf `master`, `man/man1/fzf.1`: `tab` is `toggle+down`, `shift-tab`
  `toggle+up`.
- Kyubi at `origin/master` `cb5db31`: the documents and code paths named
  above.
