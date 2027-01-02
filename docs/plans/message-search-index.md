# Plan: search over all past messages

Status: **accepted in outline** on 2026-12-25 as
[D890](../architecture.md#decision-records); what is marked *proposed*
is not decided yet. Of the five steps under [Work](#work) three are
built: the index (2026-12-25,
[D891](../architecture.md#decision-records)), the search over all
accounts ([D892](../architecture.md#decision-records)) and the fetching
of old messages ([D893](../architecture.md#decision-records), both
2026-12-26). Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans). It
replaces the part of [D360](../architecture.md#decision-records) that
keeps no index. Mockups:
[the search](../design/mockups/workspace-search-dark.png),
[the question asked once](../design/mockups/workspace-search-ask-dark.png)
and [the settings](../design/mockups/workspace-search-setup-dark.png),
all from [workspace.html](../design/mockups/workspace.html) with
`?scene=search`, `&search=ask` and `&search=setup`.

Facts and measurements are of 2026-12-25 unless another date is given.

## In short

Kyubi fetches each room's history in the background, keeps the text in
an encrypted index on this computer, and searches every account of the
active profile at once. An index of 1,000,000 messages needs roughly 200
to 300 MB, and most words are found in it in under 0.1 seconds. Finding
messages by meaning is worth adding later, as an option that runs on
this computer.

## What the owner asked for and decided

Asked on 2026-12-25: all past messages fetched and indexed for a fast
local search, encrypted rooms included; the data encrypted on disk;
controls per room for whether and how much to fetch; limits on disk
space and age; embeddings only if local first, and with a cloud model
only by informed consent; a search across all accounts of the active
profile.

Decided the same day:

- **Kyubi asks once per profile**, at the first search, how far back to
  fetch. Nothing old is fetched before the answer.
- **Fetching runs in the
  [background tasks view](background-tasks-view.md)**. That is where its
  progress is seen and where it is paused, continued and cancelled.

## What the user sees

- **A third scope, All accounts**, beside this room and this account. A
  message that two of the accounts can see is listed once, with both
  account marks. `account:`, `in:`, `before:` and `after:` narrow a
  search, beside today's `from:` and `has:`.
- **What the search covers is said honestly:** how many messages were
  looked through, back to when nothing is missing, how many messages
  have no key yet, and how many rooms are not searched.
- **While old messages are fetched**, the panel says so in one button,
  which opens the task.

## Fetching old messages

- **One task per account** in the background tasks view, with the rooms
  as its steps ("back to 2025-03"). A pause holds over a restart, and
  fetching otherwise goes on by itself after one. Cancelling keeps what
  was fetched and sets the account to "only what arrives". A room the
  server refuses is a finished step that says so. Other errors are tried
  again without asking.
- **Order** *(proposed)*. Every room gets its last month, then every
  room the month before, so recent history is complete early. Within a
  month direct messages and encrypted rooms go first, then the rooms
  with the newest messages.
- **Pace** *(proposed)*. One request at a time per account, up to 100
  events each, 3 to 5 seconds apart, and slower when the server is slow
  or says so. That is about 90,000 events an hour, so a million take
  about 11 hours.
- **It gives way** while the user opens a room or loads older messages.
- **Gaps.** Kyubi notes every place where a room's history may lack
  something, those that a sync after some time offline left included.
  They are fetched too, and the panel never claims a stretch it lacks.
- **Messages without a key** are kept in encrypted form and indexed when
  the key arrives.
- **It does not go through matrix-sdk's event cache,** which would put
  every page into the open room's timeline and keep it a second time
  ([D893](../architecture.md#decision-records)).
- **Media is not fetched.** File names and captions are searched.
- **What the server learns:** that this device downloads the history of
  its rooms, which is what scrolling back tells it (egress row 1). It
  never learns a search. An account over Tor fetches over its own route.

## Rooms that several accounts are in

*Proposed* (2026-12-26, narrowed 2026-12-27 as
[D895](../architecture.md#decision-records)). The owner asked whether an
index per account is wasteful, since accounts of one profile are often
in the same rooms. It is, most of all in fetching. So such a room is
fetched once in a profile, and the databases stay one per account:

- **One account fetches a room's old messages** and keeps them in its
  own index. A search as any other account of the profile that is in the
  room asks that index too, for this room alone. What it finds there is
  shown as its own: it could have fetched the same. New messages go into
  each account's index, as they do now: every account receives them
  anyway, and fetches what its own syncs leave out.
- **Who fetches:** the account whose settings reach furthest back for
  the room, and of several the one that has come furthest already. An
  account for which that one would keep less, or would leave somebody
  out, fetches for itself.
- **Only what all may read is fetched once:** rooms that are not
  encrypted and whose
  [history visibility](https://spec.matrix.org/v1.19/client-server-api/#room-history-visibility)
  is `shared` or `world_readable`, now and wherever their known history
  says. Under `invited` and `joined` it depends on when each account
  came and went, and in an encrypted room on the keys it holds, so there
  each account fetches for itself.
- **Each account's settings and people hold for its own search.** A room
  that is `off` for an account is not in its search, whoever fetched it,
  and people it ignores are left out.
- **When the fetching account is disabled or removed, moves to another
  profile or leaves the room,** another one that is in it fetches the
  room again. What the first one had goes with it, or, where it is only
  disabled, is there again with it.
- **Tor makes no difference.** Each account asks its own homeserver over
  its own route, and none is told what another one has.
- **What is not noticed:** a homeserver that leaves messages out, or
  changes one, does so for every account that relies on it. Without this
  rule only its own account would be misled.

Two things can come later. Encrypted rooms could be fetched once too,
where the fetching account tries a message that it has no key for with
the other accounts of the key pool
([D46](../architecture.md#decision-records)). And the index of a
disabled account could be opened without its client, so that no other
one has to fetch its rooms again.

One store for the whole profile was weighed against this. It would also
keep new messages once, about 290 MB for each million, and would not
lose anything when an account is paused. But removing an account or
moving it would mean sorting its messages out of a file it shares, two
accounts' copies that differ would have to be told apart in every row,
one damaged file would cost every account its index, and the store would
need a key of its own beside the accounts'
([D630](../architecture.md#decision-records)).

## The index

- **One SQLite database per account**, encrypted page by page like the
  others ([D630](../architecture.md#decision-records)), under the key
  derived from that account's store key, in the account's cache
  directory. Its name says nothing about the account. No library is
  added: the full-text module FTS5 is compiled into kyubi's SQLite
  already.
- **It finds parts of words**, as the search does today
  ([D361](../architecture.md#decision-records)), so Japanese and pieces
  of links work. The index holds every run of three letters. It only
  proposes candidates; the core's rules (MS-1 to MS-11) still decide
  what is found.
- **Deleting is real.** A message deleted in the room leaves the index,
  and its remains are overwritten. The latest edit replaces the text. A
  message that the room's own retention rule has expired goes too, which
  [Element's index misses](https://github.com/element-hq/element-web/issues/35313).
- **Accounts stay apart**
  ([D11, D134](../architecture.md#decision-records)). Each account
  searches its own index, and the panel puts the answers together. No
  index is filled from another account, and other profiles are never
  searched.

Measured with 800,000 public IRC messages and 200,000 Japanese
sentences, 57 MB of text, with SQLite 3.54.1 and SQLite3 Multiple
Ciphers on 4 cores of a 2.3 GHz Xeon:

| Way to store it | Size | Common word | Two-letter word such as 東京 |
|---|---|---|---|
| Encrypted text, no index | 114 MB | 200 ms | 199 ms |
| **Runs of three letters, compact (chosen)** | **190 MB** | **10 ms** | **267 ms** |
| Runs of three letters, full | 297 MB | 3 ms | not found |
| Whole words | 168 MB | 2 ms | 2 of 550 found |

The index as built needs more, since it also keeps each event's ID, its
sender and the edits: 1,000,000 made-up messages of 3 to 16 words, in
200 rooms, took 290 MB and 34 seconds to put in (29,000 a second), with
an optimised build, encrypted pages and the same machine. Over all rooms
a word that no message has was ruled out in 67 to 88 ms, of which 59 ms
went into counting what was looked through, and the worst case, a word
in three quarters of all messages, took 0.7 seconds. In one room it was
at most 0.22 seconds. A new message costs 0.5 ms, its mark on the disk
included.

The search before the index was not timed on an account this large. It
decrypted and parsed every stored event each time, so it is expected to
have been much slower than any row here.

## Settings

| Setting | Values | Scopes | Default |
|---|---|---|---|
| `messages.search.history`, how far back to fetch | everything, 5 years, 1 year, 90 days, `arriving`, `off` | profile, account, room | asked once per profile |
| `messages.search.delete_after` | 30 days, 90 days, 1 year, 5 years, never | profile, account, room | never |
| `messages.search.max_disk` | a size | profile | 1 GB, about 3.5 million messages |
| `search.meaning` | off, on this computer | profile, account, room | off |

The names, values and defaults are *proposed*.

- **`off` for a room** also deletes what the index holds of it. A room's
  settings stay in the sealed file (D146), so nothing on disk names the
  room.
- **When space runs out**, the oldest messages leave first, and fetching
  stops short of them so that they are not fetched again.
- **The limit is per profile**, since the databases of an inactive
  profile are closed and accounts of two profiles must not affect each
  other (D134).
- **Forgetting a room** deletes its part of the index. Leaving one keeps
  it, since its history can still be read.

## Finding by meaning

*Proposed*, as the last step, and only if word search leaves a need for
it.

**Pages save space, not computing time.** The work grows with the amount
of text. Pages only save the few tokens that each message adds, and long
pages were slower on a processor. Messages per second, on the same
machine with ONNX Runtime 1.32.0:

| Model | Download | Singly | Pages of 4 | Pages of 16 | 1,000,000 messages, singly |
|---|---|---|---|---|---|
| multilingual-e5-small (MIT) | 118 MB | 620 | 595 | 382 | 27 minutes |
| granite-embedding-97m-r2 (Apache-2.0) | 98 MB | 186 | 220 | 171 | 1.5 hours |
| pplx-embed-context 0.6b (MIT) | 706 MB | 12 | 13 | 13 | about 23 hours |

**Embedding pages and refining while searching works.** On
[LoCoMo](https://arxiv.org/abs/2402.17753), 5 long synthetic
conversations with 2,760 messages and 760 questions, with
multilingual-e5-small:

| Method | Right message in the first 10 | Vectors kept |
|---|---|---|
| Words only (BM25) | 54% | none |
| One vector per message | 66% | 2,760 |
| **One per page, then the messages of the 10 best pages embedded while searching (proposed)** | **66%** | **276** |
| One pass per page, one vector per message ([late chunking](https://arxiv.org/html/2409.04701v3)) | 65% | 2,760 |
| Late chunking and words together | 68% | 2,760 |

The model matters more than the method. On 2 of the conversations, 788
messages and 231 questions:

| Model | One vector per message | Page, then its messages | Late chunking |
|---|---|---|---|
| Words only, for comparison | 55% | | |
| granite-embedding-97m-r2 | 58% | 52% | 20%, not made for it |
| multilingual-e5-small | 65% | 66% | 61% |
| pplx-embed-context 0.6b | 77% | 73% | **83%** |

- **Space.** Page vectors of a million messages take roughly 25 to 40 MB
  against 384 MB for one per message, few enough to compare with all of
  them. No vector database is needed.
- **Limits of the test.** The conversations are synthetic, English and
  asked in full questions. Real chat is shorter and messier. Granite's
  authors measure their model ahead of multilingual-e5-small on a
  multilingual benchmark
  ([60.3 against 50.9](https://huggingface.co/blog/ibm-granite/granite-embedding-multilingual-r2)),
  so the model needs a test on real chat.
- **Published work agrees** (abstracts read only). Scoring single turns
  beats averaging a session, and adding word search helps further
  ([arXiv:2606.04194](https://arxiv.org/abs/2606.04194)). An agent with
  plain word search over the raw chat log did better than the elaborate
  memory systems it was compared with
  ([arXiv:2608.12888](https://arxiv.org/abs/2608.12888)).
- **Where it runs.** In the helper process without network access that
  the [AI agent plan](ai-agent.md) describes. What is found by meaning
  has its own section below the exact results.

**Cloud models are left out of the first version.** One would receive
the text of every message it embeds, what others wrote in encrypted
rooms included, and later every search. A change of model means sending
the whole history again. Vectors protect nothing: 92% of texts of 32
tokens were recovered exactly from their embeddings
([arXiv:2310.06816](https://arxiv.org/abs/2310.06816)). If it is wanted
later, it needs a provider the user sets up, consent that names what is
sent, a switch per room that starts off, and a separate switch before
any encrypted room can be chosen (D16).

## What the verified core decides

[Component 157](../verification.md#157-the-message-index),
`kyubi-core::message_index`, decides what an event changes in the index,
whatever order events arrive in, which edits count and which rooms are
read again after a crash.
[Component 103](../verification.md#103-message-search) decides which
runs of letters a query is looked up by, so that the index never hides a
message the search would find. Both are proved.
[Component 187](../verification.md#187-fetching-old-messages),
`kyubi-core::history`, decides which stretches are complete, what is
fetched next and when, and whether a room's text may be stored. It is
proved (2026-12-26).
[Component 191](../verification.md#191-letting-go-of-old-messages),
`kyubi-core::history::limits`, decides what is deleted for its age or to
make room, and when a room is fetched anew. It is proved (2026-12-27).

## Prior art

The current source of
[Sable-next](https://git.sable.moe/SableClient/Sable-next) (commit
01df5ca, AGPL-3.0) has nearly the same design: an encrypted SQLite
database with FTS5, 3 seconds between requests, encrypted rooms and
direct messages first, and the oldest messages dropped at 512 MB. No
code was taken from it.

- **Different here:** all accounts at once, controls per room, an age
  limit, and parts of words. Sable splits text into words with the
  system's word lists.
- **It fetches up to 50,000 events a session**, slower after 20,000.
  Kyubi goes on to the chosen depth.
- **It can copy the index between the user's own verified devices**,
  which saves a full fetch on a new computer. That is a possible later
  addition, with a privacy review of its own.
- **It may ask the homeserver's search** where there is no local index.
  Kyubi does not, since the server would learn the words.

## Work

1. **The index**, filled with what kyubi holds and receives, and used by
   today's search. No new request to any server. *Built 2026-12-25.*
2. **All accounts at once**, with the new filters
   ([D892](../architecture.md#decision-records)). *Built 2026-12-26.*
3. **Fetching old messages**, with the question, the settings, the space
   and age limits, and the task
   ([D893](../architecture.md#decision-records)). *Built 2026-12-26:*
   the fetching, the question and two of the settings; fetching stops at
   the space limit. *Built 2026-12-27:* deleting by age and to make room
   ([D894](../architecture.md#decision-records)). Left: fetching a room
   once for all accounts that are in it.
4. **A measurement on the owner's accounts**: size, time, and how often
   words alone fail.
5. **Finding by meaning**, with page vectors.
