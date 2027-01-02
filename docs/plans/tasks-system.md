# Plan: everything slow runs through Tasks

Status: **accepted in outline** (2027-01-01,
[D1360 to D1364](../architecture.md#decision-records)). It continues
[D680 to D684](../architecture.md#decision-records), which built the
list, and replaces the [plan of 2026-12-08](background-tasks-view.md)
where the two differ. What is done of it is under
[Order of work](#order-of-work).

## The idea

Tasks is a part of Kyubi in its own right, not a view that a feature may
report to. Whatever may take time is handed to it as a job. The system
starts the job, gives it its turn at the homeserver, pauses it, cancels
it, cuts it off with its account, notes what became of each step, and
decides whether the user sees a line for it. The feature says what the
job does, what its steps are and how one step is carried out.

## Where it stands (read in the code, 2027-01-01)

- `kyubi-core::tasks` (component 138) decides what a step may become,
  what a task offers, how long a pause is and what is listed.
- `Stop`, `Stopper` and `Turns` (`account/steer.rs`) pause and cancel
  between two requests. An account's bulk requests went one at a time,
  first come, first served, before step 1 below.
- Thirteen places in `kyubi-ui` call `Workspace::begin_task`, each with
  a loop of its own that hears the steps and must not forget
  `task_gone`. Nothing notices a feature that does not call it.
- Uploads, the key backup, the removal of an account and the start of
  Tor are not in it. Kyubi has no export or import of key files yet.
- What is listed when is in constants: five seconds, two steps, twenty
  rooms marked read, fifty that ended.

## The parts

### 1. A line for each account, with ranks

Each account has a **line** of its own for what goes to its homeserver
(component 229). Accounts share none, so one account's requests never
wait for another's, and no timing of one says anything about the other
(D134).

| Rank | What | Rule |
|---|---|---|
| **awaited** | what the user waits for on screen: opening a room, older messages, a search | never stands in the line: it goes at once, whatever else is under way |
| **asked** | commands on many people, rooms, settings or messages | one at a time, in the order they asked, two commands step by step in turns |
| **behind** | what Kyubi does by itself: old messages, member lists, sharing history ahead | only while nothing awaited and nothing asked is under way or stands in the line, nor was half a second ago |

- The half second keeps a fetch from slipping in between two steps of a
  command, which would make the command twice as slow.
- A pause that the homeserver asks for holds for *asked* and *behind*.
  It does not hold up what is awaited, which the SDK paces by itself.
- A paused job leaves the line, so it holds up nobody.
- Files that are fetched to be saved go in a second line of the same
  account, several at once: a large one neither holds up a ban nor waits
  for one.
- Messages and the files in them stay in their room's send queue and out
  of the line: one that waits there for a network would otherwise stop
  all that goes on behind.

### 2. Jobs

`Workspace::run_job` takes what the job does, its account, its rank, its
steps and the code that carries it out. That code gets a `Doing`: it
asks it before each step and tells it what came of it. When the code
ends, in whatever way, the system ends the task: what has no answer is
cut off. `begin_task`, `task_gone` and the making of a `Stopper` become
private to the system.

**Special rules stay with the feature.** They are in the code that
carries a step out, and the system does not know them:

- a ban looks at the room again after a pause (D681);
- messages keep the order of their room's send queue, and one that may
  still go out by itself is never offered again (D231);
- a command that a quit cut off asks before it goes on (D682), and the
  fetching of old messages goes on by itself (D683);
- the steps of an account's removal keep their order (ST-13).

### 3. What is listed is a setting

The system alone decides it, from the kind of job, its steps, its size
and how long it has gone on. The values of today are the defaults.

| Setting | Default | Meaning |
|---|---|---|
| `interface.tasks.list_after_seconds` | 5 s | a job that is not listed at once comes on the list after this long |
| `interface.tasks.list_bulk_from` | 2 | a command on this many people, rooms, settings or messages is listed at once, and stays until it is cleared |
| `interface.tasks.list_marked_read_from` | 20 | the same for rooms that are marked read (D1082) |
| `interface.tasks.list_files_from_mb` | 0 MB | a smaller file is never listed |
| `interface.tasks.keep_ended` | 50 | how many jobs that ended stay |

They hold for a profile, whose list it is. Whatever they say, a command
on several things that ended with something not done, or was cut off, is
listed: a setting about clutter must not hide a failure.

### 4. Nothing slow goes past it

Two checks, and neither can raise a false alarm, since both look at what
the code says and not at how long something took:

- **Every command of an account says how it waits.** `Command::pace` is
  a `match` without a catch-all: answered on this computer, awaited, for
  what is on screen, a job, a step of one, or not in Tasks yet (D1364).
  A new command does not compile before somebody has said which. A job's
  command carries the `Stop` that only Tasks hands out.
- **Only the system makes a `Stopper`.** The inventory test fails for
  one that is made elsewhere, and lists the exceptions.

What is awaited and turns out to be slow is the part no such check can
see. A later step measures it while Kyubi runs, and lists it after
`interface.tasks.list_after_seconds` like any other.

## Order of work

Each lands by itself.

1. [x] The line (component 229), under the commands, the fetching of old
       messages and the sharing of history ahead as they are
       (2027-01-02: `account/steer.rs`; loading older messages, a place
       in a room, a thread and a search are awaited). The second line,
       for files, comes with the downloads in step 5.
2. [x] The settings of the list (component 138, amended).
3. [x] `run_job`, and the commands on it: people, rooms, messages, a
       room's settings, several rooms, marking read, sharing ahead
       (2027-01-02: `workspace/tasks/job.rs`). What is only checked
       before a command, and a request or two that somebody waits for,
       take what steers them from `unlisted` and aren't listed.
4. [ ] `Command::pace` and the check for who steers a job (the second:
       2027-01-02, `only_tasks_steers_a_job`; the first is written and
       lands by itself).
5. [ ] What is not in Tasks yet. Uploads, with how far they are, and a
       space that is left with its rooms are (2027-01-02:
       `tasks/uploads.rs`, `leave_space_and`). So are the removal of an
       account, the start of Tor, the setting up of recovery, the keys
       that a recovery key fetches (D1368) and the check of older photos
       (`tasks/watched.rs`, D1366), and a file that is fetched to be
       forwarded. Files that are fetched have four places of their own
       in each account, which are the second line of D1361
       (`account/downloads.rs`). Left: a file that is saved, a room's
       images and a message to several rooms get `run_job`, so that the
       end of their code ends them.
6. [x] The fetching of member lists and of old messages. The first is a
       job (2027-01-02, D1270: `workspace/network_map/members.rs`), and
       the second takes its turns in the line, behind the rest
       (`Turns::behind`).
7. [x] What is awaited and turns out to be slow: messages, a search
       further back and a join (2027-01-02: `account/waits.rs`,
       `tasks/waits.rs`, D1367).

## Not planned

- **One queue for all accounts.** Two accounts whose requests wait for
  each other can be told to belong together.
- **Going on by itself after a restart** for commands. D682 stands.
- **Percentages that nobody knows.** matrix-sdk 0.20 tells how much of
  an upload is sent, and of a download nothing before it is whole.
