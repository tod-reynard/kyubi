# Notifications and the inbox

Written on **2026-12-31** from the owner's notes of that day, and
**proposed**. The rule behind all of it is accepted and built as
[D1145](../architecture.md#decision-records): what notifies at a room's
level has a number everywhere and is in the inbox; anything else unread
has a dot and is not. This plan is what is left. Each step lands by
itself, in this order.

*Built on 2027-01-01 and 2027-01-02*, as
[D1240 to D1249](../architecture.md#decision-records) say. What each
section below says of the code is as it was before, and where a record
differs from this plan, the record holds. The questions at the end have
their answers.

Facts about the code were read in the sources that day. Nothing here was
tried in the running app.

## 1. Check the numbers against the levels

The rule is one, but it is applied in several places. Before building on
it, make sure that they agree.

- Property test over random rooms, levels, counts, spaces and accounts:
  the number of a room, NL-6's count and the inbox agree. A room without
  a number has only read messages or entries that stand (IB-37) in the
  inbox. The space, tab and account numbers are the sums. This is the
  check that would have found B1431.
- **The account rail has no dot for "something is unread".** Its number
  is the sum of its rooms' (`Workspace::quiet_counts`), but the dot at a
  chip's corner means an open tab. Add an unread mark that cannot be
  taken for that one. The taskbar needs the same choice (question 1).
- **Muted accounts and rooms.** `counted_highlights` and `badge_total`
  leave out what is muted for a while (QT-7), and `total_marks` does not
  (D340). Say in D1145 which of the two holds for the account's number,
  and make the space's follow it.
- **Rooms that several accounts are in** count once on the taskbar
  (`profile_total`), and once for each account in the profile switcher
  (`Workspace::badge`). Give the switcher the taskbar's total.
- **Before an account has told its levels**, a moment after a start, the
  inbox goes by the homeserver's push rules and the numbers by
  `mentions`. Let both wait, or use one of the two.
- **Threads.** The room's count leaves thread replies out where the
  client keeps threads apart, and the inbox lists those that notify. So
  a room can have an entry and no number. Add the threads' counts
  (`room_badge` takes them, the shell passes none).
- **What `all` counts too much.** Notices and messages of senders muted
  by a push rule are counted and never notify (D830). See whether
  matrix-sdk's cached events are enough to leave them out.

Done when the property test runs in CI and each point above is fixed or
has a Q-number.

## 2. Say how far back Kyubi has looked

After a start, sliding sync brings a room's newest event and counts and
not the messages in between. Kyubi looks through at most 50 rooms with 3
requests each (`LOOK_ROOMS`, `LOOK_REQUESTS`). So the owner's guess is
right: for the other rooms it does not know.

- **One line at the end of the Messages tab** in place of a row for each
  room: "12 rooms were not checked further back", with a button "Check
  them". It looks through them by `Command::LookFurther`, one room at a
  time in the account's one lane of requests, as a background task that
  can be stopped.
- **The row under a room goes where nothing is missing**: where as many
  unread messages that notify are held as its account counts. Where some
  are missing it says how many: "3 older messages not loaded".
- **A heading without messages** shows the room's latest message today
  (`inbox_latest`), which may be one that does not notify. Show the row
  above and nothing else.
- Core: `spec_further` gets the number that is missing in place of a
  yes, and a function gives the rooms that the last line covers.
- The pull stays within D11 and D16: the same request that scrolling up
  makes, only from the account's own homeserver.

Done when no row in the inbox says "may", and the line's number is
tested.

## 3. Tabs: Messages, Invites, Requests, Removals

- Rename "Notifications" to "Messages". The action's argument
  `notifications` stays valid as another name for `messages`, so that
  nobody's key bindings break.
- A fourth tab for what others did to the account: removed from a room,
  banned, and the bans from rooms it was never in, which are a folded
  line at the end of the first tab today (`Line::Bans`). Deletions of
  the user's own messages by others (IB-35 onwards) could go there too
  (question 2).
- Each tab keeps its number, and the button in the status bar their sum.
  The bans from unknown rooms stay out of the numbers.
- Core: `Tab`, `View` and the step between them (IB-25, IB-26), and
  which tab an entry is of. Glossary, `kyubi-ctl` names, key bindings
  and the page of the docs change in the same commit.

## 4. Notifications for invitations and requests

Requests to join already post one that names nobody (D742). Invitations
post none. Two settings, max scope `account` for the first and `room`
for the second:

| Setting | Values | Default |
|---|---|---|
| `notifications.messages.invites` | `all`, `known` (somebody the account shares a direct chat with), `none` | question 3 |
| `notifications.messages.requests` | `on`, `off` | `on`, as today |

- An invitation's sender chooses the room's name and their own, and
  anybody can send one. So its notification says "You were invited to a
  room" at the `generic` content level, and names only at the levels
  that show a sender. The setting never changes what the tab lists or
  its number, only the desktop notification.
- Quiet hours, mutes and "do not disturb" hold as for messages: the same
  decision in `kyubi_core::notify`, with another kind of event.
- Several invitations within a short time make one notification, so that
  a spammer cannot fill the screen.

## 5. One message, several accounts

What is there: one event has one entry in the inbox and one record in
the notifier, under the account that received it first or that it
mentions (IB-2), and since D1145 it pops up once. What is missing is
reading it. A receipt covers the messages of its own account alone
(IB-3), so a message read in account A still counts in B.

### What the user sees

- The entry has the faces of all the accounts that received it. Opening
  it uses the first; its menu has "Open as…" for the others.
- **Reading it in one account dismisses it in all accounts of the
  profile**: its entry, its desktop notification and its part of each
  number.
- "Mark read" does the same. "Mark read for one account only" is in the
  menu, as an action with a palette entry (D25).

### What the homeservers learn

Kyubi can count a message as read without telling anybody:
`kyubi_core::kept_read` (D522) already does it for accounts that send no
receipts. Sending B's receipt because A has read tells B's homeserver
when the user reads. If both accounts are on one homeserver, two
receipts at the same moment tie them together, private ones included
(`m.read.private` is private from the room, not from the server). That
is what D11 and D134 guard against. So the default is local alone.

`notifications.messages.read_together`, max scope `profile`:

| Value | In the other accounts |
|---|---|
| `off` | nothing: each account is read by itself |
| `local` (proposed default) | counted as read on this computer; no receipt is sent |
| `private` | also a private receipt, after a random delay from the core's schedule (D11) |

- `private` says in its description what it gives away. An account whose
  `privacy.activity.read_receipts` sends none sends none here either.
- With `local`, other clients of B still show the message as unread. A
  receipt that B sends later, when the user does open the room in it,
  covers it as usual.

### How it is built

- The profile's numbers already say that two accounts hold the same
  event (`SharedEvent`). The core gets a step "account A read up to
  event E in room R", which answers for each other account in R up to
  which event it now counts as read, and whether a receipt goes out.
- **Two accounts may hold different events**: one joined later, or lacks
  a key, or ignores the sender. B counts as read only as far as an event
  that it holds itself and that is no later in its own order than E.
  Never by timestamps, which a sender chooses.
- Threads by their own receipts, as in IB-3. A room marked as unread by
  the user in B stays so.
- What is kept as read in B is stored with B, as `kept_read` does it.
  Nothing is written that names A.
- Only accounts of the profile that is active, never across profiles
  (D134).
- A property test of its own: random accounts, joins and receipts; no
  account's position ever goes back, no account sends a receipt under
  `off` and `local`, and no message is read in B that A has not read.
- It touches receipts and what leaves the machine, so it gets the review
  of D90 before it lands.

## Questions for the owner

They became [Q1431 to Q1435](../open-questions.md#for-the-user) on
2027-01-01, in this order, with their answers there.

1. Should the taskbar show anything for unread messages that do not
   notify? *Recommended:* no; its number alone, or it is never quiet.
2. Do deletions of your messages by others belong on the Removals tab,
   or stay beside messages? *Recommended:* on the Removals tab.
3. Which invitations notify by default? *Recommended:* `known`, since
   anybody can send an invitation.
4. Is `local` the right default for reading in one account what others
   have too? *Recommended:* yes.
5. Should a room's number in account B go down at once, or only the
   inbox entry go? *Recommended:* both, so that the two never disagree.
