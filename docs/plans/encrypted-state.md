# Encrypted room state

How Kyubi supports
[MSC4362](https://github.com/matrix-org/matrix-spec-proposals/pull/4362),
in which the name, topic and picture of an encrypted room are encrypted
as its messages are. Asked for by the owner on 2026-12-26, who chose to
build all of it, off by default. The decisions are
[D1090 to D1094](../architecture.md#decision-records), the rules are
[verification.md §185](../verification.md#185-encrypted-room-state).

The proposal is an open draft. Checked on 2026-12-26 in the sources of
matrix-sdk 0.20.1 and against a local tuwunel 2.1.0 with four accounts;
what was not tested is listed at the end.

## What it is

A state event is sent with the type `m.room.encrypted` and the state key
`<type>:<state key>`, and its content is encrypted with the room's
message keys. A room says so with
`io.element.msc4362.encrypt_state_events` in its `m.room.encryption`.
Eight types stay readable, because homeservers need them: create,
member, join rules, power levels, third-party invites, history
visibility, guest access and encryption. A client must prefer an
encrypted value to a plain one of the same state.

**What the homeserver still sees:** which state changed (the type and
the state key are in the clear), who changed it and when, the members
with their names and pictures, the roles, who can join, and the room's
address.

## Who else has it

| Client | State on 2026-12-26 |
|---|---|
| Whisker | At creation only, with the same flag; the creator sends the name and topic again when somebody joins |
| Element Web | Had it as a labs flag and removed it in 1.12.37 (December 2026), "due to lack of progress" |
| matrix-js-sdk, matrix-rust-sdk | An option, and a Cargo feature |
| Sable | None |

People with a client that lacks it see a room named after its members.

## What is built, in this order

Built so far (2026-12-26): reading, sending, the choice for a new room
and in Manage, `/resendstate` with its button, and sending again after
the user's own invitation. Since 2027-01-01 the timeline says what an
encrypted change changed (D1098). Left:
`encryption.resend_state_on_join`, the words for somebody who has no key
to a name, and a timeline without the repeats.

1. **Reading**, always on (D1090, D1091). Kyubi asks its homeserver for
   the encrypted state of the rooms that say they have it, since the
   SDK's room list doesn't, and keeps it in the account's encrypted
   store. It decrypts it as it does a message, asks the key backup for a
   missing key, and looks again whenever a key comes. The room list, the
   room's header, room info, Manage, search and notifications then show
   the encrypted name, topic and picture.
2. **Sending** in rooms that have it on (D1092): nothing but the types
   that a homeserver acts on or knows anyway leaves in the clear,
   whichever part of Kyubi sends it.
3. **Turning it on** (D1093), with `labs.encrypted_state`: a checkbox
   when a room is created, and a row in Manage for a room that exists.
4. **New members** (D1094): `/resendstate`, the same as a button in
   Manage, and the inviter's Kyubi after an invitation.

## Rooms that exist

The room gets a new `m.room.encryption` with the flag, and Kyubi sends
its present state again, encrypted. The question before it says:

- the homeserver keeps the old name, topic and picture for good;
- it can't be turned off again;
- which clients won't show the name;
- in a room anybody can join, or that a space's members can join: who
  joins without an invitation reads nothing until somebody sends the
  state again;
- the types and times of changes stay visible.

A client that already treats the room as encrypted may refuse changed
encryption settings: matrix-js-sdk's crypto does so with the algorithm
and the rotation, so those two stay as they were.

## New members

Encrypted state is sent once, with the key of that day. Whoever gets
that key reads it:

| How somebody comes in | What they read |
|---|---|
| Invited with the shared history (MSC4268) | All of it: the keys go with the invitation (tested) |
| Invited, history from the invitation on | What was sent again after the invitation |
| History from the join on | What was sent again after the join |
| Joined by themselves | What was sent again after the join (tested) |
| Offered the history later (`/sharehistory`) | All of it, once the keys are taken in (tested) |

- **The inviter sends it again.** Right after the user's own invitation
  Kyubi sends the state again, also where the history was shared, since
  matrix-sdk doesn't say which keys went along. In a room whose history
  starts with the join, that waits for the user's next message there
  after the join.
- **Never by itself.** An answer to somebody's join would tell everybody
  that the user is online. So Kyubi sends state only while the user does
  something in the room themself. `encryption.resend_state_on_join`, off
  by default, is for those who want it at once.
- **`/resendstate`** sends all the state the account can read and may
  change, as it is, and says which it could not. It reads the newest
  values from the homeserver first, so an old name never replaces a
  newer one, and makes sure that Kyubi knows the room's members, who
  else get no key.
- **Before they accept**, the invited person sees no encrypted name. On
  tuwunel 2.1.0 (tried 2026-12-26) the invitation has the room's
  encryption setting with the flag and no `m.room.encrypted` event, and
  the room goes by the inviter's name. Kyubi's page for the invitation
  says why.
- **Somebody without the key** sees why: "The name is encrypted, and
  nobody has sent you its key. Ask a moderator to send it again."

**Later, and only by choice.** Any member who may change the state could
send it again after a join: each waits a different short time and leaves
it if somebody else has, and one that comes online catches up. It
doesn't depend on the room's creator, who may be offline or one of
several, but it shows that its user is online, so it would have to be
turned on.

## Invitations

An invitation carries only plain state, so it shows the inviter and says
that the room's name is encrypted. A room that was turned on later shows
its last plain name there, marked as such. Kyubi doesn't put the name in
the invitation in the clear.

## Pictures

The picture's file is on the media server apart from its address. An
encrypted address of a plain file hides little, and no client reads an
encrypted one, so the picture of such a room isn't changed from Kyubi
until there is a form others read
([Q1330](../open-questions.md#for-the-user)).

## Risks

- **The proposal may change or be dropped.** The flag has an unstable
  name. If matrix-sdk removes its feature, Kyubi goes on reading, which
  needs none, and stops sending.
- **State and messages share a key.** Who gets the key of the name can
  read the messages encrypted with it, and the other way round. So Kyubi
  never hands on a key for a name alone. It sends the value again.
- **Who may change a name is checked more loosely.** Homeservers check
  the level that `m.room.encrypted` takes, not that of the type inside.
  Where a room asks more for its name than for other state, a member
  between the two levels can set an encrypted name that counts over the
  plain one. The same holds for a state key that is somebody else's user
  ID, which homeservers refuse in plain state. Kyubi's settings for a
  room should ask as much for `m.room.encrypted` as for the name.
- **An old value can come back.** A homeserver can present an earlier
  encrypted name as the present one, as it can with plain state.

## Not tested yet

A join through a space, histories that start with the invitation or the
join, Whisker reading Kyubi's state and the reverse, pictures, and
Synapse.
