# Moving to matrix-sdk 0.21

What a bump from matrix-sdk 0.20.1 to 0.21.0 changes in kyubi, so that
it can be one short piece of work. Written 2026-12-23 from the
changelogs and the sources of both versions (`matrix-sdk`, `-base`,
`-crypto`, `-ui`, `-sqlite`). **Nothing was compiled**: 0.21.0 came out
on 2026-12-17 at 06:26 UTC, and Cargo refuses it here until it is seven
days old. `matrix-sdk-crypto` has no changelog, so its source was
compared.

## Done on 2027-01-01

The bump is made ([D1172](../architecture.md#decision-records)). The
rest of this page is the plan as it was written. Where the work came out
otherwise:

- **Pings** go out on every route, Tor too. The answer may take 30 s,
  and 60 s over Tor, since the SDK's 5 s cut a slow upload
  ([D1170](../architecture.md#decision-records)). They keep no circuit
  in use: the client's pool closes an unused connection all the same.
- **Old databases are not converted.** The copy is encrypted, as a test
  showed, but the SDK's way of putting it in place can lose the database
  ([D1171](../architecture.md#decision-records)).
- **The identity reset** needed no change in the core. Its
  `check_answer` takes from the store whether the server took the keys,
  so neither answer of `auth` counts as done by itself.
- **The page of a thread that stays empty** is still worked around in
  `account/threads.rs`. 0.21 skips empty chunks that come from the
  store; the thread's answer from the homeserver with nothing new and no
  gap is the same as before.
- **Invitations** have no time now. The navigator goes by the order the
  SDK gives its room list, so nothing bunches or moves there. The
  switcher and the inbox put an invitation after what has a time where
  two are otherwise equal.
- **The login with a code from another device** is a piece of work of
  its own ([TODO.md](../../TODO.md)).

## What has to change

| Where | Change in 0.21 | What to do |
|---|---|---|
| `Cargo.toml`, `crates/libsqlite3-sys` | matrix-sdk-sqlite takes rusqlite 0.43 and libsqlite3-sys 0.40 | Move the patched copy to 0.40.0, or Cargo leaves the patch out. SQLite stays 3.54.1, and `sqlite3mc-src` 208.0.0 is of that version. `kyubi-sqlite` takes rusqlite 0.43 |
| `account/avatars.rs` | both methods of `MediaFetcher` have a `progress` argument | Take it; a download can report to it |
| `account/readers.rs` | `RoomMembersUpdate::Partial` has the fields `user_ids` and `power_levels_changed` | Match them |
| `account/identity_reset.rs` | `CrossSigningResetHandle::auth` returns `bool`; `false` means that this call reset nothing | `Ok(false)` must not count as done. Which `CheckEnd` it is, the core decides (IR-4) |
| `kyubi-e2e-peer` | `SlidingSyncMode::Selective` has one range | `add_range` becomes `range` |
| `kyubi-e2e`, `tests/wire.rs` | the test pins the SDK's version | Name 0.21.0; the line it reads the User-Agent from is the same |

`Media::get_media_content` returns a type that can be awaited, which
kyubi's calls should take as they are. ruma stays 0.18 and Rust 1.96 is
still enough. vodozemac goes from 0.11 to 0.12: only two tests of
`kyubi-matrix` name its types.

## What a homeserver would see

- **HTTP/2 pings.** The SDK's own HTTP client now sends a ping every 10
  s, also on an idle connection, and drops the connection after 5 s
  without an answer. Kyubi builds its client in `kyubi-net`, so it gets
  none of this by itself. To go on looking like a plain SDK client
  ([D23](../architecture.md#decision-records)) it has to send the same
  pings. That also ends the wait of minutes on a connection that died
  with a network change. Over Tor the pings may keep a circuit in use
  that would otherwise rest, so the bump decides about Tor accounts on
  its own, with a D-record.
- No other new request was found in what kyubi uses, though not every
  changed file was read for it: the wire tier has to confirm it. The
  stable sliding sync request is in `Client::has_encrypted_rooms`, which
  kyubi does not call, and dehydrated devices are behind a feature that
  is off.

## What can go

- **`login_with_device_code`** is there, so
  [Q64](../open-questions.md#waiting-on-upstream) can be answered and a
  login through a browser on another device built.
- **The second source of member changes** (`MemberChanges` in
  `account/readers.rs`). `room_member_updates_sender` now reports member
  events from sliding sync too, and changes of a member's profile. Its
  channel holds ten, so keep the task that empties it.
- **The reason for kyubi's own identity reset.** The SDK's
  `Recovery::reset_identity` now deletes the backup only after the
  server took the new keys. Kyubi's own stays, since the core decides
  its steps and it can be stopped; its comment has to say so.
- **Declining an invitation with kyubi's own requests** (B753). 0.20.1
  keeps the event cache of a room it has forgotten, which can stop an
  account's sync after an invitation is declined; 0.21 fixes it. The
  TODO.md item "Decline an invitation through the SDK again" says what
  to undo.
- **The page of a thread that stays empty** (`account/threads.rs`): a
  page back now skips empty chunks from the store. See whether the
  thread's own `paginate_backwards` is enough.

## What it brings

- The timeline no longer shows events twice after one of its tasks fell
  behind the event cache.
- An edit of a message that is still being sent keeps its extra content.
- An invitation has no made-up time any more, so invitations no longer
  bunch at the time of login. Look at how the navigator sorts them.
- New databases give the space of deleted data back to the disk.
  Existing ones do so only after
  `SqliteStoreConfig::convert_to_incremental_auto_vacuum(true)`, which
  writes each file once more next to the original, as `<name>-vacuum`.
  That name is not registered in `kyubi-sqlite`, so it should get the
  directory's key. **Untested**: before turning it on, or calling the
  stores' `optimize`, a test has to hold that the copy is encrypted.
- Calls kyubi has of its own or could use: `Client::report_user`,
  `Client::get_mutual_rooms`, `Client::fetch_presence`, progress of
  downloads, and `Client::find_expired_events` for rooms whose messages
  expire.

## What stays as it is

Read in 0.21.0, and still missing, each with its entry in
[upstream.toml](../upstream.toml): stable polls (`sdk-stable-polls`),
history shared by someone new (`sdk-history-bundle`), a backup
downloaded in parts (`sdk-backup-download`), the repeats of a deletion
(`sdk-redaction-retry`), account data that cannot be read
(`sdk-raw-account-data`), a second look at devices after the first sync
(`sdk-first-key-query`), `Room::leave` (`sdk-leave-room`), a stop of the
sync that always returns (`sdk-sync-stop`) and a key for the databases
(`sdk-sqlite-page-key`).

## Checks

Besides the usual ones: the e2ee and wire tiers, the tests of
`kyubi-sqlite` and of the identity reset, a start on databases that
0.20.1 wrote, and one run over the private Tor network.
