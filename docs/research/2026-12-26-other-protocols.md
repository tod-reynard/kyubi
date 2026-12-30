# Chat protocols beside Matrix, and how other clients held several of them (research, 2026-12-26)

> Research record made on 2026-12-26 by a research agent, for the
> question whether kyubi should speak IRC, XMPP or another protocol, and
> whether each could be an app of its own inside kyubi's window. It is
> kept as frozen evidence and is not maintained: where it and the design
> docs disagree, the design docs decide. The proposal that rests on it
> is [Protocols as inner apps](../plans/protocol-apps.md). It extends
> [prior-art.md](prior-art.md), which looked at Matrix clients.

Labels: **[R]** read on 2026-12-26 in the linked source or in the
crate's own source; **[C]** from the crates.io or PyPI API that day;
**[M]** measured in kyubi's tree at `16c91da`; **[S]** seen only in a
search result or in a tool's summary of the page; **[I]** inferred.
Nothing here was compiled against kyubi, and no library was run.

## Summary

1. **An app per protocol is the shape the evidence supports.** The
   sharpest account of a failed multi-protocol client comes from a
   co-founder of Telepathy, and it blames the common chat model and the
   process border around it. What survived (libpurple, WeeChat) let each
   protocol bring its own behaviour and interface.
2. **The same person advises against multi-protocol clients at all.** A
   client for one protocol can always fit it better. An inner app
   answers most of that, but the maintenance argument stays: Pidgin has
   one or two developers a month.
3. **Kyubi's shell is less tied to Matrix than its crate graph says.**
   Of 221 non-test files in `kyubi-ui`, 144 name `kyubi_matrix`, but the
   most used item is a wrapped number (`RoomKey`). The layout, settings,
   keys and palette logic in `kyubi-core` is neutral already. Message
   rows and commands are Matrix-shaped through and through.
4. **IRC is the cheapest protocol to add and the one kyubi's likely
   users meet most** in free-software projects. It has no end-to-end
   encryption and, on the large networks, no history without a bouncer.
5. **XMPP has a good Rust library for everything but OMEMO.** The only
   Rust OMEMO found is a 0.0.3 with 144 downloads and no audit. Its
   rules for sessions and keys are the kind Verus can prove, so a
   library of kyubi's own is
   [an option](#an-omemo-library-with-proved-rules).
6. **Delta Chat is the encrypted protocol that is readiest to embed**:
   its core is Rust and ships as a program that speaks JSON-RPC over
   standard input and output, with a proxy per profile.
7. **Nostr's chats are only partly compatible with each other.** One key
   works everywhere, the conversations do not. NIP-17 is the shared
   private message, NIP-29 the shared (unencrypted) group, and Marmot
   the encrypted group with two implementations that were made to work
   together in September 2026.
8. **Signal, Discord, WhatsApp, Slack and Telegram are out**, each for
   rules or product conditions a privacy client cannot meet. Session is
   worth a look after its second protocol version ships.

## Which protocols matter

### The large picture

| Protocol | End-to-end encryption | Other clients | Rust today | Tor and several accounts | Fit for kyubi |
|---|---|---|---|---|---|
| IRC | none | the norm | sans-I/O libraries exist, all young; the established one opens its own socket | possible; Libera asks for a registered account and key login; per-host limits | **first** |
| Delta Chat (chatmail) | on by default, no forward secrecy yet | welcomed | the core itself | proxy per profile | **candidate for second** |
| XMPP | OMEMO, optional | the norm | good, except OMEMO | possible; DNS lookups need care | candidate, blocked by OMEMO |
| Nostr | NIP-17 without forward secrecy; Marmot (MLS) | the norm | strongest library of all; Marmot alpha | proxy or own transport | watch |
| SimpleX | on by default, forward secrecy | allowed | core is Haskell; client crates talk to it | SOCKS, profiles, incognito | watch |
| Session | no forward secrecy until protocol v2 | not checked | none found | own onion network | after v2 |
| Signal | the reference | not guaranteed, asked not to | unofficial, not on crates.io | phone number per account | no |
| Telegram | off by default | allowed under conditions that forbid kyubi's privacy controls | good | possible | no |
| Zulip, Mattermost | none | open API | dead crate; one maintained crate | possible | no |
| Tox, Briar, Mumble | yes; yes; not chat first | yes | none; none; not checked | see below | no |
| Discord, WhatsApp, Slack | varies | against the rules or without an API | not checked | no | no |

### IRC

**Use.** Libera.Chat had 31,217 people online at the end of September
2026 and OFTC 15,121 (up 7.8 % in the month); the 135 networks tracked
averaged about 259,884, like for like 0.8 % fewer than the month before
([erkstats][erk]) **[R]**. LWN's comparison of open alternatives to
Discord (20 February 2026) keeps IRC for projects whose people don't
want a Discord-like place, and its readers name missed messages as the
main weakness, which bouncers fix ([LWN][lwn]) **[R]**.

**Matrix no longer covers it.** The official bridge between Matrix and
Libera.Chat has been off since 5 August 2023 and was wound down
([matrix.org][mxbridge], [Libera][lbridge]) **[R]**. Libera allows
bridges run by others, but not two bridges in a row ([guide][lmatrix])
**[R]**. Heisenbridge, a bouncer-like bridge for one's own homeserver,
had its last release on 4 October 2025 (1.15.4, MIT) **[C]**.

**What the protocol gives.** Stable IRCv3 extensions cover SASL, server
time, message tags and IDs, batches, echoes of one's own messages,
labelled responses and accounts. History, redaction, read markers,
multi-line messages and reactions are still drafts ([IRCv3][ircv3])
**[R]**. The IRCv3 table of networks shows what that means in practice
([networks][ircnets]) **[R]**:

| Network | Message IDs | Server time | Client tags | History | Redaction |
|---|---|---|---|---|---|
| Libera.Chat | yes | yes | filtered (typing, no replies) | no | no |
| hackint | yes | yes | filtered (typing, no replies) | no | no |
| Rizon, EsperNet | no | no | no | no | no |
| ergo.chat | yes | yes | yes | yes | no |

So a client on Libera has no edits, no replies, no reactions, no
deletion and no history from the server. An interface that offers those
and then refuses them would be wrong for most of its use.

**Bouncers.** soju stores messages, serves them through `chathistory`,
has full-text search and file uploads, and offers its networks to a
client through `soju.im/bouncer-networks` ([manual][soju]) **[R]**. The
text of that extension could not be read (the mirrors ask for a browser
check).

**Tor and several accounts.** Libera accepts Tor only at its onion
service, with an account registered beforehand without Tor, and only
with SASL `EXTERNAL` or `ECDSA-NIST256P-CHALLENGE`, not a password
([guide][lconnect]) **[R]**. OFTC allows Tor and reserves the right to
block new connections during abuse ([OFTC][oftctor]) **[R]**. OFTC
limits connections per host and says two or three clients are fine
([limits][oftclim]) **[R]**; accounts kept apart from each other but
sharing an address would show it there.

**Privacy.** Without a cloak, other people in a channel see the address
or host name one connects from. Libera gives verified accounts
registered after March 2024 a generic cloak by itself ([cloaks][cloaks])
**[R]**. Nickname, user name and real name are sent at every connection,
and CTCP and DCC can reveal the client and the address **[I]**.

### XMPP

**Use.** No sound number was found; the ones in circulation call
themselves rough estimates. LWN calls it good for groups of friends,
with mature tools, and less useful for a project that wants new
contributors ([LWN][lwn]) **[R]**. Whonix's page on chat names Dino and
Gajim ([Whonix][whonix]) **[R]**.

**State of the standards.** Message archives (XEP-0313) are a Draft,
1.1.3 of 2025. The list a client should meet, Compliance Suites 2023
(XEP-0479), is still Experimental, and so is OMEMO (XEP-0384, 0.9.1 of 6
April 2026) **[R]**. Clients are mostly on OMEMO's older namespace,
which differs from the current text **[I]**; a grant pays for bringing
Converse.js to the newer one ([XMPP newsletter][xnews]) **[R]**. A new
client would need the old one first.

**DNS.** An XMPP server is found through SRV records. Gajim leaked those
lookups past Tor ([8538][gaj1], [9573][gaj2]) **[R]**. Kyubi would need
the host typed in, XEP-0156 over HTTPS, or SRV lookups through the
account's own route.

### Delta Chat and chatmail

A messenger over e-mail servers, now mostly its own relays ("chatmail").
Encryption is OpenPGP and on by default; unencrypted e-mail is being
dropped ([help][dchelp], [November 2026][dcnov]) **[R]**. There is no
forward secrecy yet; a second version of Autocrypt is planned for it
**[R]**. Other clients are expected: the project calls Delta Chat the
best known of several chatmail clients **[R]**. Profiles are separate
and each may have its own SOCKS5 proxy with user name and password,
which is what separates Tor circuits ([forum][dctor]) **[R]**.
Peer-to-peer connections for its in-chat apps and for calls would show
the address and need switching off **[I]**. Relays were blocked in
Russia in June 2026 ([report][dcru]) **[R]**. No number of users was
found.

`deltachat-rpc-server` 2.73.0 (21 December 2026) is one program of 26 MB
on x86-64 Linux, under MPL-2.0, that speaks JSON-RPC 2.0 over standard
input and output **[R]**, read in the published wheel. Whether a profile
with a dead proxy ever connects without it was not tested, and must be
before kyubi trusts it with D6.

### Nostr: which chats work with each other

Nostr is a format for signed messages passed through servers called
relays. An account is a key pair, and the same key logs in to every
client. That is the part that works everywhere. Chats are a set of
separate standards on top, and two clients talk only if they implement
the same one:

| Standard | What it is | State | Encrypted | Who has it |
|---|---|---|---|---|
| NIP-04 | direct messages | "unrecommended", replaced by NIP-17 ([list][nips]) **[R]** | text only; relays see who writes to whom | old clients |
| NIP-17 | private messages, one to about ten people | draft, the current standard ([NIP-17][n17]) **[R]** | yes; no forward secrecy | Damus, Amethyst, Primal, 0xchat, Coracle by [OpenSats][osats] **[R]** |
| NIP-28 | public channels | "unrecommended", try NIP-29 **[R]** | no | old clients |
| NIP-29 | groups kept and moderated by one relay | draft, changed through July 2026 ([NIP-29][n29]) **[R]** | no | Flotilla, Chachi, 0xchat, Nostrord by [Nostrord][nostrord]; Amethyst since July 2026 ([Compass][nc29]) **[R]** |
| NIP-EE | encrypted groups with MLS | "unrecommended", replaced by Marmot **[R]** | yes | none new |
| Marmot | encrypted groups with MLS (RFC 9420) | its own project; v2 adopted in 2026 | yes, with forward secrecy | White Noise, Amethyst, Scramble and others on v2; Sonar and Whistle on v1 ([list][marmots], checked by it 2026-10-01) **[S]** |

- **NIP-17 is the one to rely on for private messages**, with a catch in
  the standard itself. A sender may publish only to the relays that the
  recipient listed for messages, and shouldn't try where there is no
  such list **[R]**. In a long-running issue about messages that were
  never delivered or read, developers of several clients report just
  that, and one that direct messages work for them "13% of the time"
  (April 2025; [nostrability 169][nab]) **[S]**. Support has grown
  since, and no newer measurement was found.
- **NIP-29 works between clients, and a group depends on its relay.**
  The relay sees everything and decides who may write. The nearest thing
  in kyubi's world is an IRC server with history.
- **Marmot v1 and v2 don't work with each other**; the project's own
  list says they "are not interchangeable" **[S]**. Within v2 there are
  two independent implementations, MDK (Rust; White Noise) and Quartz
  (Kotlin; Amethyst). A change merged in Amethyst in September 2026 was
  tested against White Noise for joining, messages and images
  ([4073][am4073]) **[S]**. Reports of 30 September and 28 October 2026
  still list repairs and features that nobody checked across clients
  ([Compass][nc0930], [Compass][nc1028]) **[R]**.
- **Marmot's library was audited once.** The report of 20 March 2026
  lists 43 issues, among them impersonation of members and missing
  checks of administrators, and marks nearly all resolved
  ([Least Authority][mdkaudit]) **[R]**. That was before v2, so the
  audit does not cover what clients run now **[I]**.
- **The newest `mdk-core` on crates.io is 0.8.0 of 4 May 2026**, and
  calls itself alpha **[C]**, **[R]**, while MDK 0.22.0 came out on 6
  December 2026 ([Compass][nc1209]) **[R]**. Following it means a git
  dependency.

`nostr-sdk` 0.45.8 (26 December 2026, MIT) has 661,000 downloads in 90
days, takes a proxy, and has a `WebSocketTransport` trait through which
kyubi could hand in its own connections **[C]**, **[R]**. As a library
it is in better shape than anything found for IRC or XMPP. Nostr itself
is mostly a public social network, and no figure was found for how many
people chat on it.

### SimpleX

Has no user identifiers at all, double-ratchet encryption, SOCKS,
several profiles and an incognito mode ([guide][sxprof]) **[R]**. The
core is Haskell. `simploxide-client` 0.14.0 (31 July 2026) drives the
official core over a WebSocket or by linking it **[C]**; `smp-rs` 0.99.3
is an independent implementation of the lower protocol **[C]**. Groups
are held by their members' devices **[I]**. Its licence is AGPL-3.0 by
the crates' metadata **[C]**; D21 permits that. A sensible later
candidate, as a separate process.

### Session

Session came close to closing in spring 2026 for lack of money
([report][sessclose]) **[R]**, and on 16 December 2026 announced funding
by the Interfold Foundation ([blog][sessblog]) **[R]**. Messages have no
forward secrecy today. Its update of 13 October 2026 says that protocol
v2, which brings it, is implemented for one-to-one messages in the
shared library, while device groups are in progress, the move of
existing accounts is still being designed, and an invite-only alpha is
being considered; it names no release date ([update][sessv2]) **[R]**.
No Rust library was found. Look again when v2 is in the released apps.

### Ruled out

- **Signal.** The terms forbid using the service in "unauthorized
  manners" and don't mention other clients ([terms][sigterms]) **[R]**.
  In 2016 its founder asked LibreSignal not to use the servers or the
  name ([Wikipedia][sigwiki]) **[R]**; in 2025, after a leak at a maker
  of modified versions, the foundation said it "cannot guarantee" the
  security of unofficial versions ([heise][heise]) **[R]**. The Rust
  libraries (`presage`, `libsignal-service-rs`) are not on crates.io,
  and an account needs a phone number. Kyubi could stop working any day
  without anyone having done wrong.
- **Telegram.** Its terms allow other clients, and also forbid hiding
  that one is typing or online or has read something, and demand that
  sponsored messages are shown ([terms][tgterms]) **[R]**. That
  contradicts what kyubi's receipt and typing settings are for. Ordinary
  chats are not end-to-end encrypted.
- **Discord, WhatsApp, Slack.** WhatsApp's terms forbid access through
  unauthorized or automated means ([terms][waterms]) **[R]**. Slack
  gives its API to businesses, for apps rather than clients
  ([terms][slackterms]) **[R]**. Discord's help page on automated user
  accounts could not be read (browser check); that it terminates
  accounts used through other programs is widely reported **[S]**.
- **Zulip and Mattermost.** Open APIs, no end-to-end encryption. Zulip's
  topics need their own interface, and its Rust crate is from 2020
  **[C]**. These are tools of one organisation, which has a client.
- **Tox.** Peer to peer, never audited by a competent third party
  ([Wikipedia][toxwiki]) **[R]**, and contacts learn one's address
  without Tor **[I]**.
- **Briar.** Built for phones that meet without a server; the part a
  desktop could use is a Java program **[R]**.
- **Mumble.** Voice first. It is an alternative to kyubi's calls, if to
  anything.

## How other clients held several protocols

### Telepathy, and the case against

Telepathy put each protocol in a process of its own and defined one
common interface over D-Bus for all of them. The project's own account
lists what that was for (robustness, licences, privileges) and what it
cost: a round trip for each call, "an excessive amount of D-Bus traffic"
in the first design, and concepts forced to fit, such as contact lists
as channels ([AOSA][aosa]) **[R]**.

Robert McQueen, who co-founded it, wrote on GNOME's list on 5 September
2017 ([message][mcq]) **[R]**:

- "Most of the original goals underlying the Telepathy architecture
  turned out to be false."
- "You lose a huge amount by not being able to have your protocol code
  in the same process as the UI, unless you write an API which basically
  *is* your protocol, or an API which is the UI."
- The indirection "was, in the end, what made Telepathy so slow,
  expensive and frustrating to develop". One feature such as read
  receipts had to be carried through a long row of components.
- Polari, GNOME's IRC client, lacks IRC functions because of Telepathy
  underneath, "so it plateaus".
- libpurple stayed in use because plugins could bring their own
  interface along with their protocol.
- His advice: "don't write multi-protocol messengers or gateways unless
  you have a hugely compelling reason", since one can always "write a
  better client by ejecting the other protocols and showing the
  semantics of that system correctly to the user".

By 2015 Telepathy's libraries were unmaintained ([KDE list][ktp])
**[R]**.

### Pidgin, Adium and Miranda NG

- **Pidgin.** The report of February 2026 has Pidgin 3 before its first
  alpha, one or two developers a month, more than a thousand open issues
  and talk of burnout. It took the *common* settings out of the account
  editor, because they weren't common, and now has one library per
  protocol: Ibis for IRCv3, Xeme for XMPP ([report][pidgin]) **[R]**.
- **Adium** took libpurple from Pidgin and fell behind on its security
  fixes, with "only a handful of developers left" in January 2015
  ([list][adium]) **[R]**.
- **Miranda NG** forked in 2012 because a change in the core took over a
  year to reach the scattered plugins. It keeps the core and every
  plugin in one repository, and a build is compatible only with itself
  ([wiki][miranda]) **[R]**.

### Thunderbird, WeeChat, Beeper

- **Thunderbird** has a common account and conversation interface that
  each protocol implements ([docs][tbchat]) **[R]**. Its Matrix support
  is the weak client that [prior-art.md](prior-art.md) describes.
- **WeeChat** has a neutral core of buffers and windows. IRC itself is a
  plugin, and other protocols come from others **[S]**.
- **Beeper** began with bridges in its cloud and in July 2025 moved the
  connections onto the user's device, so that encrypted networks stay
  encrypted end to end ([Beeper][beeper]) **[R]**. Its interface
  describes each account by a list of what it can do ([docs][beeperapi])
  **[R]**. It has a company behind it; the fight over iMessage shows
  what a protocol owner can do to a client that isn't wanted.
- **Trillian**: nothing usable was found.

### Apps inside an app

- **VS Code** runs extensions in a host process so that they cannot slow
  or crash the window ([docs][vscext]) **[R]**. Its newer Agent Host
  holds several agent runtimes in one process behind a narrow protocol:
  immutable state, reducers, a snapshot followed by ordered changes, and
  an adapter for each runtime ([docs][vscagent]) **[R]**. That is close
  to how kyubi's account actors already send row diffs to a view (D18).
- **Zed** extensions are WebAssembly and cannot hand over interface
  elements ([Zed][zedext]) **[R]**. That limit is about code by others.
  Inner apps compiled into kyubi don't have it, and
  [plugin-system.md](../plans/plugin-system.md) is about the other case.

### What follows

| Lesson | From |
|---|---|
| Share the frame, not the conversation: no common message, room or contact | McQueen, Pidgin's settings, Polari |
| Don't put a process border where the protocol's meaning would cross it | Telepathy |
| If a helper process is wanted, send it bytes and take back a snapshot and ordered changes | VS Code's Agent Host, kyubi's D18 |
| Keep every protocol in one repository, built and landed together | Miranda NG |
| Count maintainers before protocols | Pidgin, Adium |
| Let each app say what it can do, and show nothing it can't | Beeper, the IRC table above |

## Kyubi's own code

Measured at `16c91da` on 2026-12-26 **[M]**.

**By dependency.** These crates don't reach matrix-sdk or ruma:
`kyubi-core`, `kyubi-net`, `kyubi-settings`, `kyubi-media`,
`kyubi-platform`, `kyubi-sqlite`, `gpui_tokio`,
`kyubi-automation-proto`. These do: `kyubi-matrix` (80,666 lines),
`kyubi-feature-api` (3,770), `kyubi-ui` (256,056 with tests),
`kyubi-automation` and every `kyubi-feature-*`.

**In `kyubi-ui`.** Without tests it has 221 files and 162,478 lines. 144
files, with 77 % of the lines, name `kyubi_matrix` directly. Following
modules that use other modules, about 200 files reach it. An earlier
count of about 250 of 362 files included tests. What those 144 files
name:

| Item | Files | What it is |
|---|---|---|
| `rows::RoomKey` | 83 | a `u64` in a struct |
| `actor::Command` | 68 | an enum of 101 requests to an account, all of them Matrix |
| `rows::RowKey` | 34 | an identifier |
| `TimelineRow` | 29 | a Matrix message row |
| `DraftText` | 18 | the text of a composer |
| `Tab` | 17 | a panel's tab |
| `RowContent` | 15 | what a Matrix row shows |
| `AcctId` | 13 | an identifier |
| `AccountHandle` | 11 | the trait a view reaches its account through |

Ten files (6,107 lines, among them the inbox, drag and drop, the window
frame and the settings panel) use only the identifiers. Moving those to
a crate without Matrix is a small, mechanical first cut. `Command` and
`TimelineRow` are the real coupling, and they are Matrix's own business.

**In `kyubi-core`.** The layout knows a panel as a context number and a
few facts (role, accounts, whether it is one per room) and has no Matrix
in it. Settings, keys, Vim, command, palette, switcher, saved layouts,
themes, timing, profiles, storage, lock and taskbar are neutral or
nearly so. Rooms, spaces, threads, moderation, identities, verification
and the key pool are Matrix's. `egress` names its destinations
`Homeserver` and `OtherHomeserver`; the rules proved over them don't
depend on Matrix otherwise.

**The existing seams.**

- `FeatureModule` (D10) contributes event types, renderers, actions,
  keys, settings, slash commands and services, registered with
  `inventory`. Its signatures are ruma and `kyubi_matrix` types, so it
  extends Matrix and can't host another protocol. The way it registers
  is worth copying.
- `AccountHandle` keeps views from the SDK. It hands out Matrix commands
  and events, so it is a pattern and not an interface to share.

**The navigator.** Its logic is more neutral than its names. The core's
tree (`room_tree::tree_rows`, `room_order::ordered_rows`) takes numbers,
a list of children for each group and the folds, and gives rows. Its
tabs are `Outside`, `Direct` and `Space(u64)`. The five navigator files
of `kyubi-ui` (3,401 lines) ask an account for three things: to browse a
tab, to watch a space's setting and to change one. What does assume
Matrix's spaces:

| Assumption | Where | Holds elsewhere? |
|---|---|---|
| a group is itself a room: one key for both, a name and picture from its state, and messages of its own | `RoomEntry::space`, `SpaceTab` | Nostr's subgroups yes; an IRC network almost, by its server messages; a relay no |
| a room may stand in several groups, and groups may form a loop | `tree_rows` | no, but a plain tree is the easy case of it |
| "Rooms outside spaces" is a tab | `Tab::Outside`, `pinned_title` | the tab yes, the words no |
| direct rooms come from `m.direct` | `RoomEntry::direct` | the flag yes, from another source |
| settings follow one chain of parents, chosen by `m.space.parent`, its `canonical` mark, power levels and the lowest room ID, and trusted only where pinned | `settings::chain`, [configuration.md](../configuration.md#the-space-chain) | no |
| the order of spaces may be shared through Matrix account data | `navigator.share_space_order` (D940) | no |
| browsing a space's hierarchy, creating, joining and editing spaces | `kyubi_core::space`, `kyubi-feature-spaces`, the *Create or join* button | no |

What other protocols have in the place of spaces:

| Protocol | Groups of rooms | Nested | Source |
|---|---|---|---|
| Matrix | spaces | yes, in several at once | |
| IRC | networks, where one login at a bouncer covers several | no | [soju][soju] **[R]** |
| Nostr, NIP-29 | relays, and groups with a `parent` and ordered `child` tags, each group with one parent and all within one relay | yes | [NIP-29][n29] **[R]** |
| Nostr, NIP-17 and Marmot | none | | **[I]** |
| XMPP | XEP-0503, server-side spaces: Experimental, 0.3.0 of 3 May 2026. Otherwise only the service a room lives on | not described | [XEP-0503][x503] **[R]** |
| Delta Chat | none; chats can be pinned and archived | | [help][dchelp] **[R]** |
| SimpleX, Session | none known | | not checked |

**The network.** `kyubi-net` builds `reqwest` clients and nothing else.
There is no function that turns an `EgressPermit` into a TLS stream,
which IRC and XMPP need. `kyubi-tor`'s SOCKS bridge takes any host and
port, by its source; a connection to an IRC port was not tried.

**Storage.** Accounts lie under `accounts/<acct-id>/`, the registry is
sealed, and the SQLite pages are encrypted (D630). One process links one
SQLite (D761). A library that brings its own can't be linked in; a
helper program can.

## Rust libraries

All dates and numbers from crates.io on 2026-12-26 **[C]**; the notes on
each from its source **[R]**. "90 days" is recent downloads.

### For IRC

| Crate | Version, date | Licence | 90 days | Notes |
|---|---|---|---|---|
| `irc` | 1.1.0, 2025-03-24 | MPL-2.0 | 41,700 | Opens its own `TcpStream`; SOCKS5 behind a feature; can't be handed a stream. Knows SASL `PLAIN` and `EXTERNAL`. Unknown extensions arrive as raw text |
| `obby-client`, `obby-proto` | 0.4.0, 2026-11-27 | GPL-3.0-or-later | 307 in all | Sans-I/O: bytes in, bytes and events out, time passed in. 17,320 lines, 409 tests, no `unsafe`. Holds channels, members and history; has `chathistory`, read markers, SCRAM. First published 2026-09-07, for one project |
| `irsty-proto` | 0.1.0, 2026-11-07 | Apache-2.0 | one release | Sans-I/O, forbids `unsafe`, 4,760 lines, 97 tests, no history model |
| `ircv3_parse` | 4.0.0, 2026-03-03 | MIT or Apache-2.0 | not noted | Parser only |
| `vinezombie` | 0.3.1, 2024 | EUPL-1.2 | not noted | 218 uses of `unsafe` |

By D842 a small crate that few people use is likely better as kyubi's
own verified code. An IRC message is one line with tags, a source, a
command and parameters, and the state a client keeps (channels, members,
modes, capabilities, SASL steps) is plain data over plain input, which
is what `kyubi-core` is for (D15, D18). `obby-client` has the shape
kyubi wants and a licence it may use, so it can serve as the reference
and as the other side in tests.

Halloy (2026.10.1), a desktop client in Rust, lists about 35
capabilities, among them `chathistory`, redaction, reactions, read
markers and soju's networks ([Halloy][halloy]) **[R]**. A dedicated IRC
client written in Rust exists, is free, and will stay ahead of an inner
app for a long time.

### For XMPP

| Crate | Version, date | Licence | Notes |
|---|---|---|---|
| `tokio-xmpp` | 6.0.0, 2026-06-11 | MPL-2.0 | A `ServerConnector` trait takes kyubi's own connection. Resumes streams. Its own DNS code can be left out |
| `xmpp-parsers` | 0.23.0 | MPL-2.0 | 26,415 lines, 753 tests, more than 80 extensions: group chat, archives, uploads, corrections, reactions, SASL2. No retraction or moderation found |
| `xmpp` | 0.7.0 | MPL-2.0 | The high-level client. Calls itself very much unfinished; 2,301 lines, 2 tests |
| `jid`, `sasl` | 0.12.4; 0.5.2 | MPL-2.0 | Addresses; login |
| `dziber-omemo` | 0.0.3, 2026-06-14 | BSD-2-Clause | OMEMO's old namespace on `vodozemac`. 3,610 lines, 37 tests, 144 downloads, one author, no audit |

XMPP would use what matrix-sdk gives Matrix today only up to the
parsers. Sessions, group chats, archives, device lists and encryption
would be kyubi's to write. A client that says OMEMO needs a library that
somebody has reviewed. The Prose project has an XMPP core in Rust
(0.1.111, November 2025) that isn't on crates.io and couldn't be read
that day.

### An OMEMO library with proved rules

Could kyubi write the missing library, with its rules proved in Verus?

**What OMEMO consists of.** The current text, XEP-0384 0.9.1
(`urn:xmpp:omemo:2`), takes X3DH for the first message to a device and
the Double Ratchet after it, with HKDF and HMAC over SHA-256,
AES-256-CBC and protobuf messages ([XEP-0384][x384]) **[R]**. Around
that stand rules about state: a one-time key that was used is replaced,
message keys that were skipped are kept up to a limit of about 1,000 and
not for ever, a new session takes the old one's place, and nothing is
encrypted to a device that isn't trusted. The older version, which most
clients speak, uses the namespace `eu.siacs.conversations.axolotl`,
Signal's own message format of that time and AES-128-GCM for the text. A
library that is to reach people needs both.

**What others have proved**, all read on 2026-12-26:

- Signal's newest ratchet part, SPQR, has three separate layers of
  evidence: a model of the protocol in ProVerif, primitives from the
  verified library libcrux, and the Rust code translated to F\* and
  checked for panics and some of its correctness. Its authors say that
  the proofs cover only the core of the new code
  ([Cryspen, October 2025][spqr]) **[R]**.
- A paper of 16 December 2026 proves security properties of a compiled
  `libsignal` in Lean, down to Arm machine code: about 4.0 million lines
  of proofs that a machine wrote, on about 15,000 lines of specification
  that people reviewed and as many that describe the processor and
  Linux. It covers sessions between two parties, not several devices,
  and leaves out timing ([arXiv 2612.26424][sigmc]) **[R]**.
- The first formal analysis of the Double Ratchet with all its features,
  messages out of order included, found three attacks that weaken
  forward secrecy, two in the main implementation and one in the
  specification. All are fixed ([ePrint 2026/727][dr727]) **[R]**, its
  abstract only. A proof that code follows its specification can't find
  an attack that is in the specification.
- Owl's compiler turns a protocol that was proved secret into a verified
  Rust library; WireGuard and HPKE were done that way ([OwlC][owlc])
  **[R]**. It is the nearest thing to a bridge between Verus code and a
  proof of secrecy.

The one audit of OMEMO that was found is of 2016 and of the first
version, with a brief look at Conversations' code
([Radically Open Security][omaudit]) **[R]**. Its main conclusion is
about devices, not about the ratchet: one malicious device that a user
accepts breaks the authentication of all messages.

**What exists to build on:**

| Route | State on 2026-12-26 | For and against |
|---|---|---|
| `libsignal` | Rust, AGPL-3.0-only, 0.110.0; not on crates.io | The most examined code there is. Its README says that use outside Signal isn't supported ([mirror of the README][lsreadme]) **[R]**. Whether it still opens the X3DH sessions OMEMO needs, now that Signal has moved to PQXDH, was not checked. It has nothing of OMEMO's own layer: device lists, bundles, the text's encryption |
| `libomemo-c` | C, 0.5.1, GPL-3.0-or-later; Dino uses it | Made for OMEMO and in use. C code that reads what strangers send, so it belongs in a process of its own **[I]**. Its source was not read |
| `vodozemac` | 0.12.0 of 2 December 2026, Apache-2.0; audited in 2022 | Kyubi has it already, for Matrix. It speaks Olm, a sibling of Signal's protocol with another first message, so `dziber-omemo` carries a ratchet module of its own beside it **[C]** |
| Primitives for a library of kyubi's own | `libcrux-curve25519` and `libcrux-hkdf` 0.0.11, `libcrux-aesgcm` 0.0.8; `x25519-dalek` 3.0.0, `aes` 0.9.4, `hmac` 0.13.0; `xeddsa` 1.1.0 | libcrux is verified and calls itself not ready for production; the others are widely used and not verified. Verified AES-CBC was not looked for |
| Tests | `twomemo` 2.1.0 (MIT) and `oldmemo` 2.1.0 (AGPL-3.0-only), both of 29 January 2026 | Python implementations of the two versions, to exchange messages with |

**What Verus would and wouldn't show** **[I]**. It can prove how the
state moves: no message key used twice, a limit on skipped keys, a key
gone from the state once it is used, parsers that accept exactly the
format, and a text encrypted to exactly the devices the user trusts. It
can't show by itself that the protocol keeps secrets, that the
primitives are right, that a deleted key has left memory, or that timing
gives nothing away.

**Size** **[I]**. `dziber-omemo` has 3,610 lines for the older version
alone, 1,520 of them the ratchet. Both versions would be about 3,000 to
5,000 lines, and by `kyubi-core`'s own ratio (1,381 public functions
beside 9,361 of specification and proof) several times that in Verus.
This is a guess from two numbers, not an estimate from a design.

### For Nostr and Delta Chat

Covered above. In short: `nostr-sdk` is maintained and takes kyubi's own
transport, `mdk-core` on crates.io is seven months behind its project,
and chatmail's core isn't on crates.io and is meant to be run as a
program.

**Coop** ([repository][coop]) is the closest relative found: a Nostr
message client in Rust on GPUI and gpui-component, GPL-3.0-or-later, so
kyubi's own toolkit and licence. It isn't a Marmot client. Marmot's list
of clients doesn't name it ([list][marmots], as of 2 October 2026)
**[S]**, a stored copy of its manifest, of unknown age, has no MLS crate
**[S]**, and its developer and later reports describe the desktop and
mobile versions as NIP-17 ([2024][coop24], [Compass, July 2026][coopm])
**[S]**.

Under D21 its code may be reused with its notices. For an inner Nostr
app its screens and its use of `nostr-sdk` would be worth reading first.
Its connections couldn't be taken as they are, since kyubi opens every
connection itself (D20) **[I]**. Its current source, its GPUI version
and its upkeep were not checked: GitHub's pages couldn't be read that
day. The newest desktop release seen named elsewhere is 0.2.11, of
autumn 2025.

## Security

**Plain text beside encrypted rooms.** With IRC in the window, text
typed in the wrong panel can go to a public, logged channel. Kyubi has
guards for the wrong account within Matrix (D350, D351), and none for a
wrong protocol. Pasting, forwarding, broadcasting and quoting between
apps are the paths to close.

**A process for each protocol.** It protects the Matrix keys from a
fault in another protocol's parser. That matters for C or unproven code
and for large foreign cores. A parser of kyubi's own in the verified
core, without `unsafe`, has far less to contain. Telepathy's experience
says where the border may go: under the protocol's state and never
between that state and its interface.

**Profiles.** D134 keeps accounts of different profiles apart and
promises nothing within one. An IRC account and a Matrix account that
connect together from one address can be linked by whoever sees both. In
one profile, that is what the user chose.

**What has to be reviewed anew.** A new constructor for connections
(D16, D20, D6), a parser for hostile input, IRC's own leaks (user name,
real name, CTCP replies, DCC, the client's version, D23), files that
only exist as links to third parties, and stored logs of public
channels.

**What carries over.** The proofs about routes, layout, settings, keys,
profiles, storage and the lock hold for any account they are asked
about. The proofs about rooms, receipts, key sharing and moderation say
nothing about another protocol.

## The other ways

| Way | For | Against |
|---|---|---|
| An inner app in kyubi | one window, inbox, switcher and keymap; routes and profiles that are proved once | kyubi's releases carry every protocol; its interface has to be split first |
| Separate apps on shared crates | each can be small and fail alone | the same split is needed, then released as crates with a promise of stability; the user gets several windows, inboxes and settings; packages and updates times three |
| A bridge | nothing to build in kyubi | needs one's own homeserver; the bridge reads everything; the official Libera bridge failed under abuse; a native client fits IRC better |
| Not doing it | all effort goes to Matrix before and after the first release | kyubi's users keep a second program open, which works today: Halloy, Dino, Gajim |

The split of the shell comes first in both of the first two rows, so
starting inside kyubi doesn't close the door to separate apps.

## Not checked

- Whether chatmail's core or `nostr-sdk` ever connects past a proxy that
  is down.
- `kyubi-tor` with a port other than 443.
- Text of soju's network extension; Halloy's source; Prose's source;
  `libomemo-c`; Session's rules for other clients.
- Coop's current source, GPUI version and upkeep.
- Whether `libsignal` still opens X3DH sessions, and which OMEMO version
  each client speaks today.
- Reliable numbers of users for XMPP, Delta Chat, SimpleX and Nostr
  chat. The order above rests on fit and effort, and on IRC's numbers
  alone where use is concerned.

[adium]: https://lists.adium.im/pipermail/devel/2015-January/018707.html
[am4073]: https://github.com/vitorpamplona/amethyst/pull/4073
[aosa]: https://aosabook.org/en/v1/telepathy.html
[beeper]: https://blog.beeper.com/2025/07/16/the-new-beeper/
[beeperapi]: https://developers.beeper.com/desktop-api-reference/resources/bridges/
[cloaks]: https://libera.chat/guides/cloaks
[coop]: https://github.com/lumehq/coop
[coop24]: https://nostr.com/nevent1qqspuqynpmkft3yydegac9vczegx5hfttskjjrvu06p4szs43q8mj3szyqfxzqalmhyd7fttdc9tl4ln097gphxya2y00shc0h2pqs3qknt977uxxqj
[coopm]: https://nostrcompass.org/en/newsletters/2026-07-15-newsletter/
[dchelp]: https://delta.chat/en/help
[dcnov]: https://delta.chat/en/2026-11-07-pin-messages-and-multi-relay-onboarding
[dcru]: https://riposte.levelflow.org/2026/07/deltachat/
[dctor]: https://support.delta.chat/t/kernel-level-tor-isolation/3790/3
[dr727]: https://eprint.iacr.org/2026/727
[erk]: https://erkstats.info/motd/state-of-irc-september-2026
[gaj1]: https://dev.gajim.org/gajim/gajim/issues/8538
[gaj2]: https://dev.gajim.org/gajim/gajim/issues/9573
[halloy]: https://halloy.chat/
[heise]: https://heise.de/-10373325
[ircnets]: https://ircv3.net/support/networks
[ircv3]: https://ircv3.net/irc/
[ktp]: https://mail.kde.org/pipermail/kde-telepathy/2015-December/012972.html
[lbridge]: https://libera.chat/news/matrix-bridge-disabled-retrospective
[lconnect]: https://libera.chat/guides/connect
[lmatrix]: https://libera.chat/guides/matrix
[lsreadme]: https://git.tjdev.de/mirror/libsignal/src/branch/main/README.md
[lwn]: https://lwn.net/Articles/1058319/
[marmots]: https://github.com/marmot-protocol/awesome-marmot
[mcq]: https://lists.gnome.org/archives/desktop-devel-list/2017-September/msg00047.html
[mdkaudit]: https://leastauthority.com/wp-content/uploads/2026/03/Least-Authority-White-Noise-MDK-Final-Audit-Report.pdf
[miranda]: https://wiki.miranda-ng.org/Miranda_NG:About
[mxbridge]: https://matrix.org/blog/2023/11/28/shutting-down-bridge-to-libera-chat/
[n17]: https://nips.nostr.com/17
[n29]: https://nips.nostr.com/29
[nab]: https://github.com/nostrability/nostrability/issues/169
[nc0930]: https://nostrcompass.org/en/newsletters/2026-09-30-newsletter/
[nc1028]: https://nostrcompass.org/en/newsletters/2026-10-28-newsletter/
[nc1209]: https://nostrcompass.org/en/newsletters/2026-12-09-newsletter/
[nc29]: https://nostrcompass.org/en/newsletters/2026-07-29-newsletter/
[nips]: https://nips.nostr.com/
[nostrord]: https://nostrord.com/blog/introducing-nostrord.html
[oftclim]: https://oftc.net/LimitExceptions/
[oftctor]: https://oftc.net/Tor
[omaudit]: https://conversations.im/omemo/audit.pdf
[osats]: https://opensats.org/topics/private-dms
[owlc]: https://www.usenix.org/system/files/usenixsecurity25-singh.pdf
[pidgin]: https://discourse.imfreedom.org/t/state-of-the-bird-february-2026/364
[sessblog]: https://getsession.org/blog
[sessclose]: https://cyberinsider.com/session-avoids-shutdown-as-community-donations-save-the-project/
[sessv2]: https://getsession.org/blog/session-protocol-v2-update
[sigmc]: https://arxiv.org/html/2612.26424v1
[sigterms]: https://signal.org/legal/
[sigwiki]: https://en.wikipedia.org/wiki/Signal_(software)
[slackterms]: https://slack.com/terms-of-service/api
[soju]: https://soju.im/doc/soju.1.html
[spqr]: https://cryspen.com/post/signal-spqr-verification/
[sxprof]: https://simplex.chat/docs/guide/chat-profiles.html
[tbchat]: https://developer.thunderbird.net/thunderbird-development/codebase-overview/chat
[tgterms]: https://core.telegram.org/api/terms
[toxwiki]: https://en.wikipedia.org/wiki/Tox_(protocol)
[vscagent]: https://code.visualstudio.com/docs/agents/concepts/agent-host
[vscext]: https://code.visualstudio.com/api/advanced-topics/extension-host
[waterms]: https://www.whatsapp.com/legal/terms-of-service
[whonix]: https://www.whonix.org/wiki/Chat
[x384]: https://xmpp.org/extensions/xep-0384.html
[x503]: https://xmpp.org/extensions/xep-0503.html
[xnews]: https://xmpp.org/2025/11/the-xmpp-newsletter-october-2025/
[zedext]: https://zed.dev/blog/zed-decoded-extensions
