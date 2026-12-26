# Plan: acting on several rooms and spaces at once

Status: **accepted** 2026-12-26 from the mockup, as D1020. Steps 1, 3
and 4 below are built, with marking read, opening each in a tab and
selecting the rooms of a space. The banned servers, "put back what was
there" and the other acts of the menu (sending a message, inviting,
adding to a space and taking out of one) are not (TODO.md, "What acting
on several rooms still lacks"). The owner asked on that day for more
bulk operations. This plan covers rooms and spaces: selecting several in
the navigator, leaving them, and changing their settings together.
Selecting messages and members is separate work and shares the way of
selecting. Open questions: Q1280 to Q1282 in
[open-questions.md](../open-questions.md#for-the-user).

The screens are in [workspace.html](../design/mockups/workspace.html),
under "Several rooms" (`?scene=rooms&step=manage`; the other steps are
in
[docs/design](../design/README.md#mockups-and-rendered-scenes)).

## Problem

Whoever is in many rooms, or runs many, does the same thing room by
room. Leaving ten rooms takes ten questions. Closing ten rooms to
strangers means opening ten "Manage" views, and it is easy to miss one.

The hard part is that selected rooms rarely agree. A form that shows one
value for ten rooms lies about nine of them, and one that shows a blank
leaves unclear whether saving will write the blank. The page must
therefore never let somebody change a room without having seen what it
had before.

## Rules

1. **Nothing changes that was not touched.** A setting the user did not
   edit is not written, whatever the rooms have.
2. **Different values are shown as different.** No value is shown as if
   it were everybody's.
3. **Nothing is saved without the list of changes**: which room, from
   what, to what.
4. **What was agreed to is what is done.** If a room's value is no
   longer the one on the list, that room is left alone.
5. **What cannot be done is said before, not after**: missing power, a
   room that is so already, a setting a space does not have.

## Selecting

- A checkbox stands in the empty column before a row. It shows when the
  pointer is on the row, and on every row once one is ticked. The tiles
  of the space rail have it in their corner.
- A plain click opens the room, as always. Only the box, `ctrl`-click
  and `shift`-click (a range) tick.
- Keys are those of every list that can be ticked: `x` (or `space`
  without Vim keys) ticks and stays, `shift-j` and `shift-k` extend,
  `ctrl-a` ticks all shown, `escape` clears. Filtering and then `ctrl-a`
  is the way to take all rooms whose name matches.
- A ticked space means the space itself. Its rooms are ticked only by
  "Select the rooms in this space" in its menu, so that nobody leaves
  forty rooms by ticking one line (Q1280).
- The selection belongs to one account (D11, D134). It stays when the
  user looks at another space or filters, and the bar says how many of
  the ticked are not in the list now.
- A bar at the foot of the navigator says "5 rooms and 1 space selected"
  and has *Manage*, *Settings*, *Leave…* and a menu: mark as read,
  notifications, send a message to them, invite somebody to them, add to
  a space, take out of this space, open each in a tab. A right click on
  a ticked row has the same.

Which rows are ticked, and whom an act takes, is decided by
`kyubi_core::ticks` (component 174), which the message and member lists
use too.

## Leaving

The question lists every room and space with a box to leave it out. It
says beside a room what cannot be taken back: coming back takes a new
invitation, or nobody else there is an admin. An optional reason goes to
all. The rooms are then left one after another as a background task with
progress, pause and cancel. This is the question `/leave` already asks
for several rooms.

Leaving a space does not leave its rooms, and the question says so.

## The page for several rooms

*Manage* and *Settings* open one page in the centre, with two tabs that
are never on one screen (D471):

- **For everyone in them**: the rooms' Matrix state, which everyone in
  them sees.
- **For you alone**: Kyubi's own settings for these rooms, on this
  computer.

The rooms are named at the top and each can be taken out. The list is
fixed when the page opens: ticking another room later does not add it.

Each setting says one of two things:

- *The same in all 6*, with that value chosen.
- *Not the same in all*, with **Leave them as they are** chosen. It
  opens into which room has what, and each value says which rooms have
  it now.

An edited setting is marked and says what it does: "Changes 4 rooms, and
not CI Gate: that takes an admin." *Undo* takes the edit back.

Some settings need a rule of their own:

| Setting | With several rooms |
|---|---|
| Name, picture, address | Not here: they are each room's own |
| Topic | Only after "Write one for all…", since it replaces every topic |
| Encryption | Can be turned on, never off |
| Permissions | One line for each right. Only that right changes; the rest of the room's levels stay |
| Banned servers | In a later step (D1021). Entries are added to each room's list or taken out of it; a list is never replaced |
| Kyubi's settings | "Usual" takes the room's own value away, so that the space's or the account's counts again |
| What only rooms have | Says for which spaces it does not count |

A value set on a space in Kyubi's settings also counts for the rooms in
it that have none of their own. The list of changes says so.

## The list of changes

*Review changes…* always comes before anything is saved, for Matrix
state and for Kyubi's settings (Q1281). It can be read by setting or by
room. Each line is a room, its value now and its new value, with a tick
that leaves that one change out. Under them stand the rooms that are so
already and those that cannot be changed, with the reason. The button
counts: "Make 7 changes in 4 rooms".

Warnings that the "Manage" view gives for one room (cannot be undone,
anyone can join, anyone can read) stand at the lines they are about.

After that:

- **Kyubi's settings** change at once. Nothing is sent.
- **Matrix state** goes out one request after another as a background
  task with progress, pause and cancel. The same list then shows what
  became of each line. Changes to one state event of a room, such as two
  permissions, go in one request.

Just before each request the room's value is read again. If it is not
the one on the list, the room is left alone and the line says so. Matrix
has no write that depends on the old value, so somebody's change in the
moment between that reading and the write can still be overwritten; the
reading makes the window short, it does not close it.

## Core and shell

Component 175, `kyubi_core::several_rooms`, decides over plain data:

- the state of a line: same, different, edited, and the count of each
  value;
- the plan from old values, power, edits and what was left out;
- what is sent just before a request: the room's next change, its
  permissions last and all in one, or nothing more in that room because
  one of the values it was shown with is another one (D1021).

Its properties are the five rules above. In particular: a room and
setting appears among the requests only if the user edited that setting,
did not leave the line out, may change it, and the value read last is
the one shown. Judging one edit stays with `kyubi_core::moderation`, and
the running of the task with `kyubi_core::tasks`.

The shell reads and writes through the one actor of the account, as the
"Manage" view does. Nothing new is sent to anybody: these are the
requests that view already sends, one room at a time.

## Actions

Every step has an action with a key, a palette entry and `kyubi-ctl do`
(D25): tick, extend, tick all, clear, select a space's rooms, leave,
manage, settings, review, make the changes. Snapshots name rooms by
their place in the list.

## Order of work

1. Selecting in the navigator, the bar, and leaving. Needs
   `kyubi_core::ticks` and the background tasks view on `master`.
2. The other acts of the bar's menu that exist for one room already.
3. The page for Kyubi's settings: local, so a mistake costs little.
4. The page for Matrix state, with the background task.
5. "Put back what was there" after a run (Q1282).

## Not in this plan

- Rooms of several accounts in one selection: D11 and D134 keep an act
  to one account.
- Presets that are applied to rooms later on.
