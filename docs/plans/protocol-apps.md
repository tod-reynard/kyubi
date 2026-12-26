# Plan: other protocols as apps inside kyubi, IRC first

Status: **proposed** (written 2026-12-26, nothing built). Work would
start after the first release. It rests on the research record
[Chat protocols beside Matrix](../research/2026-12-26-other-protocols.md),
which holds the sources. The two choices that code would depend on are
[D1070 and D1071](../architecture.md#decision-records), both
**proposed**; the questions are
[Q1320 to Q1327](../open-questions.md#for-the-user). Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans).

## In short

- **Each protocol becomes an app inside kyubi's window.** Matrix is the
  first one, IRC the second. Each has its own rooms, timeline, composer
  and rules. They share the window: panels, tabs, keys, settings,
  profiles, network routes, the navigator, the inbox, the switcher and
  automation.
- **The navigator and its rail stay shared.** The rail shows the groups
  an account has: spaces on Matrix, networks on IRC. What a group means
  belongs to the protocol.
- **There is no common chat model.** No shared message, room, member or
  contact type. That is what earlier multi-protocol clients broke on.
- **The first test is small and can be thrown away:** one IRC channel in
  one panel, read and write, over one connection. It shows what the
  split of the shell will cost before anybody pays for it.
- **The large cost is that split, and IRC only the reason for it.** 144
  of the 221 source files of `kyubi-ui` name the Matrix crate today.
- **A second protocol is chosen when IRC is in use.** Delta Chat leads
  today, XMPP needs an OMEMO library first, which
  [kyubi could write with proved rules](#an-omemo-library-of-kyubis-own),
  and Nostr for Marmot to settle.

## Should kyubi do this at all?

The strongest advice found is against it. A founder of Telepathy, after
ten years of it, says to write a client for one protocol: a common layer
always takes something away, and a border between a protocol and its
interface makes every feature slow to build. Pidgin shows the third
problem. It is stuck on one or two developers a month.

The first two don't reach this design. Each app shows its protocol as it
is, and no process border runs through a protocol's meaning. The third
stays: every app is code that somebody maintains, and a dedicated client
such as Halloy will be the better IRC client.

So the case rests on what a dedicated client can't give: the IRC
channels of a project beside its Matrix rooms, in one inbox and one
switcher, under the same keys, with the routes, profiles and Tor rules
that are already proved. If that isn't worth the split to the user, the
right answer is not to build it and to name good IRC clients in the
documentation.

| Way | What it costs | Verdict |
|---|---|---|
| **Apps inside kyubi** | the split of the shell, then each app | **recommended**, with a stop after step 2 |
| Separate programs on shared crates | the same split, plus stable crate interfaces, packages and updates for each | possible later from the same split |
| Bridges | no work in kyubi; needs one's own homeserver, and the bridge reads everything | already possible, worth a page in the documentation |
| Not doing it | nothing | right, if one window isn't worth the split |

## What is shared and what isn't

The rule: **the shell may ask an app where to go and how loudly to call.
It never asks what a message is.**

| Part of the window | The app gives | The shell decides |
|---|---|---|
| Panels, tabs, splits, docks | a title, an icon, a view, and a token to open it again | everything else, as today: `kyubi-core`'s layout knows only a context's number |
| Account rail | the account's name, picture and state | order, pins, profile |
| Navigator ([below](#the-navigator-and-the-rail)) | its groups, its rooms, which room is in which group, and what *New* offers | the rail, the tree, folding, sorting, filtering, marks, pins |
| Inbox and switcher | entries: a name, the account, unread and mention counts, a time, a token | merging, order, matching, reading marks sent back to the app |
| Search | an answer to text in given places, as entries with a snippet | which accounts are asked (those of the profile, D892) |
| Notifications | an entry and the reason (mention, message) | levels, quiet hours, what text may show |
| Profiles (D134) | nothing | when an account connects, and that profiles stay apart |
| Settings, keys, palette, slash commands | groups, actions and commands under its own name | files, scopes, conflicts, the editor |
| Automation (D25) | named actions, and a snapshot of each panel | the protocol of `kyubi-ctl` |
| Network | a request for a route to its server | the permit (D16), then the connection |
| Storage | its own files under the account's folder | encryption and the lock (D630) |

What stays with the app alone: message rows, the composer's abilities,
threads, reactions, edits, members, roles, encryption, files, drafts,
and every dialog about them. An app doesn't show what its protocol or
the server in front of it can't do. There is no greyed-out *Edit* on
IRC.

Some code will be written twice: a list of messages that follows its
end, unread lines, a composer with completion. Where the second copy
turns out equal to the first, the piece moves into a crate of parts that
an app *may* use (`kyubi-chat-parts`). It moves after both exist, and an
app that needs something else doesn't use it.

## The navigator and the rail

The rail and the list beside it stay one piece of the shell. The core
code that makes the tree works on numbers and lists of children already,
and nothing in it is particular to Matrix except names
([measured](../research/2026-12-26-other-protocols.md#kyubis-own-code)).
Moving the rail into the Matrix app would mean a second navigator for
IRC, with its own folding, sorting, marks and keys, to show nearly the
same thing.

| Protocol | On the rail | In the list |
|---|---|---|
| Matrix | spaces | rooms and nested spaces, a room under each space it is in |
| IRC, straight to one network | no group | channels |
| IRC through a bouncer | networks | channels |
| Nostr relay groups | relays | groups, nested where a relay nests them |
| XMPP | server-side spaces, once that extension is in use; until then no group | rooms |
| Delta Chat, SimpleX, Marmot | no group | chats |

**What the shell keeps:** the rail with its order and pins, the *Rooms*
and *Direct messages* tabs, the tree with its folds, sorting, preview
rows, the filter, unread marks and their sums, and every key and mouse
gesture for them.

**What goes to the Matrix app:** how a space's children are found and
which are trusted, the chain of spaces that settings follow, creating,
joining, editing and browsing spaces, a space's own messages, and
sharing the order of spaces through the account.

**What changes in the shell:**

- *Space* becomes *group* in the shell's code. On screen each app names
  its own: "Spaces", "Networks", "Relays".
- *Rooms outside spaces* is called so only for an account with groups,
  and *Rooms* (IRC: *Channels*) otherwise.
- An account without groups keeps the rail with its two fixed tabs. If
  the rail came and went with the account, the list would jump sideways
  at each switch. It goes only where an app has one kind of chat and so
  one tab.
- An app says whether a group can be opened. A Matrix space opens its
  own messages, an IRC network its server messages, a relay nothing.
- A group may carry settings if the app gives a chain of groups for a
  room and says whether it may be trusted. The rule with
  `m.space.parent` and pins stays Matrix's way to work that out. For IRC
  the chain is the one network, and trusted, since the user added it.

Whether this is right shows in step 3. The test is that the navigator's
files name neither Matrix nor IRC, and that no question of the kind "is
this account Matrix?" is left in them.

## The seam

A new crate, `kyubi-app-api`, that depends on `kyubi-core` and GPUI and
on no protocol. `kyubi-feature-api` stays what it is, Matrix's own way
to hold optional features (D10); it becomes part of the Matrix app.

```rust
/// One protocol. Registered with `inventory`, like a feature module.
trait ProtocolApp {
    fn id(&self) -> AppId;
    fn register(&self, to: &mut Registries); // actions, keys, settings, commands
    fn start(&self, account: AcctId, services: Services) -> Box<dyn RunningAccount>;
    fn open(&self, token: PlaceToken, cx: &mut App) -> Result<OpenPanel, OpenError>;
}

/// One account that runs. The only thing the shell holds of it.
trait RunningAccount {
    fn entries(&self) -> watch::Receiver<Arc<[Entry]>>; // navigator, inbox, switcher
    fn groups(&self) -> watch::Receiver<Arc<[Group]>>; // the rail; each lists its children
    fn mark_read(&self, token: PlaceToken);
    fn search(&self, query: SearchQuery) -> Receiver<SearchHit>;
    fn privacy(&self) -> PrivacyFacts; // encrypted or not, what the server sees
    fn stop(self: Box<Self>, deadline: Duration);
}
```

This is a sketch to argue about. Step 2 writes the real one from what
the first panel needed. `PlaceToken` is opaque to the shell and holds no
identifier of a protocol, so that saved layouts, logs and automation
stay free of them.

**Everything is compiled in** and lives in this repository, landed
together, with no promise of stability to the outside. Third-party code
is the subject of [plugin-system.md](plugin-system.md) and isn't
affected.

**One process or several.** An app whose parsing is kyubi's own verified
or safe Rust runs in kyubi's process. A foreign core (chatmail, SimpleX,
anything in C) runs in a process of its own. The border then lies under
the app's state: bytes and method calls go in, a snapshot and ordered
changes come out, and the app's interface stays in the window's process
([Q1325](../open-questions.md#for-the-user)).

## The IRC app

**Connections.** One IRC account is one connection to a server or a
bouncer: host, port, nickname, login. With soju, one account can show
its networks as groups on the rail. TLS always, except to a `.onion`
host. Logins: SASL `SCRAM-SHA-256`, `PLAIN`, `EXTERNAL` and
`ECDSA-NIST256P-CHALLENGE`, the last two because Libera.Chat asks for
one of them over Tor.

**What one sees.** A channel's panel has the topic, the members, and
lines in the theme's fonts. Joins and parts fold into one line. Mentions
of the nickname and the user's own words notify. A line at the top says
where history ends and why ("this server keeps none"). Replies,
reactions, typing and deletion show only where the server offers them.

**History.** Kept by kyubi in the account's sealed store, since most
networks keep none ([Q1324](../open-questions.md#for-the-user)), and
fetched with `chathistory` where a bouncer or server has it. Joining the
two without gaps or doubles is a decision for the core.

**What is never sent.** The user name and real name sent at login are
the nickname unless the user fills them in. No answer to CTCP `VERSION`,
`TIME`, `CLIENTINFO` or `FINGER` (D23), no DCC, no ident server. Links
aren't fetched, and pictures behind links aren't shown, because any such
fetch goes to a third party (D16).

**Tor.** The account's route holds for every connection and fails closed
(D6). For Libera, the add-account dialog says that the account has to be
registered without Tor first, and offers to make the key that the onion
service asks for.

**Not in the first version.** Channel administration beyond topic, kick
and ban; soju's file uploads; server operator commands; scripts; several
servers for one network with failover.

## Security

- **A second constructor for connections (D1071, proposed).**
  `kyubi-net` gets one function that takes an `EgressPermit` and gives
  back a TLS stream over the permitted route. No other crate opens a
  socket. `egress::Destination::Homeserver` becomes "the account's own
  server", with its rules unchanged. The leak harness runs an IRC
  session under each network policy before the first landing.
- **Hostile input.** The IRC parser and the state machine live in
  `kyubi-core`, `verus!` from the start. A fuzz target covers the bytes
  before them.
- **Plain text beside encrypted rooms**
  ([Q1323](../open-questions.md#for-the-user)). An IRC composer always
  says "Public, not encrypted" or "Not encrypted" in its frame, in words
  and not only by colour. Text copied in one app asks before it is
  pasted or forwarded into another, the way D351 asks between accounts.
  `/broadcast` (D132) stays within Matrix.
- **Linking accounts** ([Q1322](../open-questions.md#for-the-user)). One
  profile may hold accounts of several protocols. The dialog that adds
  an IRC account says that people in a channel can see the address it
  connects from unless the network hides it, and offers a new profile.
- **Keys.** The key pool (D46), verification and recovery stay inside
  the Matrix app. No type of theirs is in `kyubi-app-api`, and a check
  in CI holds that.

## Verified core

New components, each with its frozen spec first (D71):

| Component | Property in words |
|---|---|
| IRC line parser and writer | any bytes give a message or an error; what is written holds one line and no more, so text can't smuggle in a command; writing and reading back gives the same message |
| Capabilities and login | a password never goes out before TLS stands; a refused or stripped login ends the connection and never goes on without one, where the account asks for one |
| Channel state | members and modes after any order of messages; a nickname change never merges two people |
| History | joining stored, live and fetched lines loses none and doubles none that carry an ID; without IDs, the rule is written down and tested |
| Entries | the inbox never mixes profiles, and marking read goes only to the entry's own account |

The proofs about routes, layout, settings, keys, profiles and the lock
are used as they are. `egress` is proved again after its destination is
renamed.

## Steps

Each step ends in something that works, and the plan can stop after any
of them. The sizes are guesses, made to compare the steps, from the
measured size of kyubi's parts and of the IRC libraries read.

| Step | What | Size | Done when |
|---|---|---|---|
| 1 | **Neutral identifiers.** Move `RoomKey`, `RowKey`, `UserKey`, `ThreadKey` and `AcctId` out of `kyubi-matrix` into a crate without Matrix. A script counts the files of `kyubi-ui` that name `kyubi_matrix`, and CI refuses a rise | small: about 85 files, imports only | the count is in CI; nothing the user sees has changed |
| 2 | **One IRC channel in one panel**, behind `labs.irc`: connect directly or over Tor, log in, join, read, write. No navigator, no inbox. Opened from the palette | medium: a core component of 1,000 to 2,000 lines of code, plus its proofs; the stream constructor; one view | a scripted session against a local IRC server passes, the leak harness is green, and a note lists each place where the shell had to be told about IRC |
| — | **Stop and look.** Is IRC in this window worth steps 3 and 4? | | the user says so (Q1320) |
| 3 | **Split the shell.** `kyubi-app-api` from step 2's note. Matrix becomes its first app: navigator, inbox, switcher, search, notifications and commands go through it one at a time | **the largest**: `kyubi-ui` is 162,000 lines without tests. Most of it moves as it stands into a crate of the Matrix app | `kyubi-ui` doesn't depend on `kyubi-matrix`; every existing test passes; start-up and scrolling are no slower |
| 4 | **The IRC app**: accounts, navigator, stored history, inbox, search, bouncers, settings, automation | large: an estimated 10,000 to 20,000 lines, before proofs and tests | the walk with the mouse alone and with the keyboard alone (D200) passes; it's used daily for a month on Libera and OFTC |
| 5 | **Take it out of `labs`** after a review of the network code, and documentation | small | the egress inventory, the privacy dashboard and the user documentation cover IRC |
| 6 | **Choose the second protocol** by the table below | | a plan of its own |

Proofs are the part most easily underestimated: `kyubi-core` has 1,381
public functions and 9,361 specification and proof functions
(2026-12-26).

Step 1 is worth doing without the rest. It makes `kyubi-ui` build
against less and shows where Matrix sits in the shell. Steps 2 and 3 are
in this order because an interface drawn from Matrix alone would come
out Matrix-shaped, as `kyubi-feature-api` did.

Step 3 touches nearly every view, so it needs a stretch in which few
other features are in flight. That is the best reason to keep it until
after the first release.

## The second protocol

Not decided here ([Q1321](../open-questions.md#for-the-user)). What each
would need, as of 2026-12-26:

| Candidate | For | What has to be true first |
|---|---|---|
| **Delta Chat** | encrypted by default; its core is Rust and runs as a program with a JSON-RPC interface; MPL-2.0; a proxy for each profile; other clients are welcome | tests show that it never connects past a dead proxy; its peer-to-peer parts can be switched off; its database is encrypted, or can be |
| **XMPP** | federated rooms like Matrix's; a good library that takes kyubi's own connection | an OMEMO library in Rust that somebody has reviewed: somebody else's, or [kyubi's own](#an-omemo-library-of-kyubis-own). Without one, kyubi would offer unencrypted private messages |
| **Nostr** | the best kept library of all; private messages (NIP-17) and relay groups (NIP-29) work between several clients | Marmot, the encrypted groups, stays compatible for half a year, and its current version is on crates.io and audited. NIP-17 alone gives no forward secrecy, and messages still get lost where a recipient names no relays |
| **SimpleX** | no identifiers, forward secrecy, Tor | its Haskell core runs as a helper program on all three systems |

Delta Chat would also test the seam best: a foreign core, a helper
process, encryption that isn't Matrix's. Signal, Telegram, Discord,
WhatsApp, Slack, Zulip, Mattermost, Tox, Briar and Mumble are ruled out
in the research record, and Session waits for its second protocol
version.

### An OMEMO library of kyubi's own

**Proposed as an option, not planned work**
([Q1327](../open-questions.md#for-the-user)). No trustworthy OMEMO
library for Rust was found, and most of what such a library must get
right is rules about state, which is what Verus proves well. It would be
a crate of its own, without I/O, that other clients could use too. The
sources are in
[the research record](../research/2026-12-26-other-protocols.md#an-omemo-library-with-proved-rules).

| Verus would prove | Something else has to show |
|---|---|
| no message key is used twice, and the ratchet only moves forward | that the protocol keeps secrets: published analyses of the Double Ratchet, and a model of what OMEMO adds |
| skipped keys stay under a limit, and a used key leaves the state | that the bytes of a deleted key have left memory: a wiping type, and review |
| a one-time key serves one session and is then replaced | that the primitives are right: verified or widely reviewed crates, never kyubi's own |
| the parsers never panic and accept exactly the format | that other clients read the format the same way: test vectors, and exchanges with Conversations and Dino |
| a text is encrypted to exactly the devices the user trusts, and never sent plain instead | that timing gives nothing away: constant-time primitives, and review |

The proofs would follow a specification, and the specification can be
wrong. An analysis of 2026 found an attack in the Double Ratchet's own
text, so the library starts from the corrected one.

[D842](../architecture.md#decision-records) doesn't forbid this. It
keeps kyubi from writing Matrix's cryptography, and it prefers kyubi's
own verified code to a small crate that few people use. Its caution
carries over to the primitives, so those stay with other projects.

**Compared with building on `libsignal`.** Its licence, AGPL-3.0, is
allowed by [D21](../architecture.md#decision-records), and it has the
strongest evidence of all: a paper of December 2026 proves security
properties of its compiled code. But that covers sessions between two
devices and not OMEMO's several, Signal doesn't support use by others,
it isn't on crates.io, and it may no longer open the older kind of
session OMEMO needs. OMEMO's own layer (device lists, trust, key
bundles, the text's encryption) would be kyubi's to write either way,
and the one audit of OMEMO drew its main conclusion there.

So the order would be:

1. Specify and prove OMEMO's own layer, which every route needs.
2. Try `libsignal` for the sessions below it, in a throwaway test. If it
   opens them, compare the upkeep of a git dependency with that of a
   ratchet of kyubi's own.
3. If it doesn't, write the ratchet too, with its specification frozen
   first ([D71](../architecture.md#decision-records)).
4. Test against the vectors and both clients, in OMEMO's older version
   and its current one. Most clients speak the older one.
5. Have somebody outside the project review it before anybody relies on
   it. Until then it stays behind a switch in labs that says so.

**Size:** a guess of 3,000 to 5,000 lines of code for both versions, and
several times that in specifications and proofs, beside the XMPP app
itself and the cost of a review. That makes XMPP possible, not cheap.
Delta Chat stays the smaller second protocol, since its encryption comes
with its core.

## What the user decides

| Question | Recommended |
|---|---|
| [Q1320](../open-questions.md#for-the-user): build this, and in which shape? | apps inside kyubi, after the first release, with a real stop after step 2 |
| [Q1321](../open-questions.md#for-the-user): which protocols? | IRC first; the second when IRC is in use, Delta Chat leading |
| [Q1322](../open-questions.md#for-the-user): may one profile mix protocols? | yes, with a word about what links them |
| [Q1323](../open-questions.md#for-the-user): how is plain text kept apart from encrypted? | words in the composer's frame, and a question before text crosses |
| [Q1324](../open-questions.md#for-the-user): does kyubi keep IRC history on disk? | yes, sealed, for 90 days, to be changed for each account |
| [Q1325](../open-questions.md#for-the-user): one process or several? | IRC in kyubi's, foreign cores in their own |
| [Q1326](../open-questions.md#for-the-user): is the space rail shared or Matrix's own? | shared, as groups; what a space means stays with Matrix |
| [Q1327](../open-questions.md#for-the-user): write an OMEMO library with proved rules? | yes if XMPP is wanted, after IRC, with its own layer first |

None of them has to be answered before the first release.
