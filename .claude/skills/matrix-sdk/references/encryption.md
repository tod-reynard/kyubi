# Encryption, verification and key sharing

The SDK side of each account's end-to-end encryption, and of moving room
keys between two local accounts in a multi-account client. Source paths
are relative to
`https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/`,
read on 2026-11-28. Snippets are adapted from that source and have
**not been compiled**.

## Contents

- [Settings fixed at build](#settings-fixed-at-build)
- [Cross-signing](#cross-signing)
- [Recovery and key backup](#recovery-and-key-backup)
- [Verification flows](#verification-flows)
- [Shields and provenance](#shields-and-provenance)
- [MSC4268: history sharing on invite](#msc4268-history-sharing-on-invite)
- [Key export and import between local accounts](#key-export-and-import-between-local-accounts)
- [What not to do](#what-not-to-do)

## Settings fixed at build

| Input | Type and path | SDK default | Recommended |
|---|---|---|---|
| `with_encryption_settings` | `matrix_sdk::encryption::EncryptionSettings` (`matrix-sdk/src/encryption/mod.rs` L265): `auto_enable_cross_signing`, `backup_download_strategy`, `auto_enable_backups` | all off, `BackupDownloadStrategy::Manual` | `true`, `AfterDecryptionFailure`, `true` |
| `with_room_key_recipient_strategy` | `matrix_sdk_base::crypto::CollectStrategy` (`matrix-sdk-crypto/src/session_manager/group_sessions/share_strategy.rs`): `AllDevices` (`#[default]`, L52), `ErrorOnVerifiedUserProblem` (L72), `IdentityBasedStrategy` (L85), `OnlyTrustedDevices` (L102) | `AllDevices` | `IdentityBasedStrategy` |
| `with_decryption_settings` | `matrix_sdk_base::crypto::DecryptionSettings { sender_device_trust_requirement: TrustRequirement }` (`matrix-sdk-crypto/src/lib.rs` L156); `Untrusted`, `CrossSignedOrLegacy`, `CrossSigned` | `Untrusted` (builder L177–179) | `CrossSignedOrLegacy` |
| `with_enable_share_history_on_invite` | `bool` | `true` | `true` if the product wants MSC4268 |

The recommended values implement MSC4153 (excluding insecure devices, a
recommendation since spec v1.18). If users may change them, allow only
tightening. They are builder inputs only, so a change rebuilds the
account's `Client`.

## Cross-signing

- `client.encryption().cross_signing_status().await`
  (`encryption/mod.rs` L1220) returns `Option<CrossSigningStatus>`.
- `bootstrap_cross_signing_if_needed(auth_data: Option<AuthData>)`
  (L1798) and `bootstrap_cross_signing(auth_data)` (L1625). With
  `auto_enable_cross_signing` the SDK bootstraps at password login. When
  the server answers with a UIA challenge, retry with `AuthData`
  (password, or `m.oauth` for OAuth accounts).
- Every account has its own identity. Never copy cross-signing keys,
  secret storage or recovery keys between accounts.

## Recovery and key backup

`client.encryption().recovery()` (`encryption/mod.rs` L2042), in
`encryption/recovery/mod.rs`:

| Call | Line | Note |
|---|---|---|
| `state()` / `state_stream()` | L144 / L176 | `RecoveryState::{Unknown, Enabled, Disabled, Incomplete}` |
| `enable()` | L235 | a future; `.wait_for_backups_to_upload()`, `.with_passphrase(..)`; resolves to the recovery key `String` (`recovery/futures.rs` L93–94) |
| `recover(&key)` | L487 | imports cross-signing secrets and the backup key from secret storage |
| `reset_key()` | L359 | new recovery key |
| `reset_identity()` | L435 | `Option<IdentityResetHandle>`; `auth_type()` L783 says password or OAuth, `reset(auth)` L789. In 0.20 it deletes the backup and recovery before the server took the new keys, so a cancelled reset loses them; since 0.21.0 after |
| `is_last_device()` | L564 | check before remove, sign-out-everywhere or reset |

Show the recovery key once and never store it. Mark a clipboard copy as
sensitive so clipboard history and cloud sync skip it (on Windows, the
[clipboard formats](https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-formats)
`ExcludeClipboardContentFromMonitorProcessing`,
`CanIncludeInClipboardHistory` and `CanUploadToCloudClipboard`), and
clear it after a delay if it is still the current content.

`client.encryption().backups()` (L2037), in `encryption/backups/mod.rs`:
`state_stream()` L385, `are_enabled()` L400, `exists_on_server()` L430,
`download_room_keys_for_room(&room_id)` L471. `import_room_keys` passes
no backup version, leaves imported sessions `backed_up = false` and then
calls `maybe_trigger_backup` (`encryption/mod.rs` L1946). Imported keys
are therefore uploaded to the target account's backup whenever its
backups are enabled, and no public call suppresses that (read from
source, untested against a server). Design as if the upload happens.

## Verification flows

Incoming requests arrive as events. The SDK's example registers two
handlers (`examples/emoji_verification/src/main.rs` L128–150, from the
repository root of the tag):

```rust
// Adapted from the emoji_verification example. Not compiled.
client.add_event_handler(|ev: ToDeviceKeyVerificationRequestEvent, client: Client| async move {
    if let Some(req) = client.encryption()
        .get_verification_request(&ev.sender, &ev.content.transaction_id).await   // L1299
    {
        owner_tx.send(AccountEvent::VerificationRequest(req.flow_id().to_owned()));
    }
});
// In-room requests: an OriginalSyncRoomMessageEvent whose msgtype is
// VerificationRequest; the flow ID is the event ID.
```

`VerificationRequest` (`encryption/verification/requests.rs`):
`accept()` L147, `accept_with_methods(..)` L161, `start_sas()` L198,
`generate_qr_code()` L171, `scan_qr_code(data)` L188, `cancel()` L206,
`changes()` L249 (stream of `VerificationRequestState`),
`is_self_verification()` L124.

`SasVerification` (`encryption/verification/sas.rs`): `accept()` L32,
`emoji()` L155 (seven), `decimals()` L160, `confirm()` L81, `mismatch()`
L97, `cancel()` L106, `changes()` L321 (stream of `SasState`).

Starting a request:

- Own device: `Device::request_verification()`
  (`encryption/identities/devices.rs` L141), from
  `client.encryption().get_device(..)` (L1343).
- Another user: `UserIdentity::request_verification()`
  (`encryption/identities/users.rs` L187). It uses a DM room with that
  user, creating one if needed, so start it only from a context whose
  account the user chose. The spec (v1.19, Key verification framework)
  says two users should verify in a room. To-device works too in the
  crypto crate, but clients may not offer it.

Traps when verifying another user in a room, checked at 0.20.0 (in the
crate's `src/` unless named):

- **Verification events count only from sync.** The verification machine
  sees an in-room event only when it arrives decrypted in a sync
  response (matrix-sdk-base `response_processors/verification.rs`,
  `e2ee/decrypt.rs` L53). Events read later through `/messages` or
  decrypted late never reach it.
- **The room list drops them.** `RoomListService`'s list asks for one
  event per room (`DEFAULT_LIST_TIMELINE_LIMIT` = 1, matrix-sdk-ui
  `room_list_service/mod.rs` L119). When the other side sends two events
  back to back, such as its MAC and its done, the first is lost and the
  flow stalls. While a flow runs, subscribe to its room with
  `set_room_subscriptions`, which asks for 20 and replaces the whole
  subscription set (L497).
- **A request into a new DM can go unseen.** The request goes out while
  the other user is only invited. If their server's sync after the join
  holds only the join (seen on tuwunel v2.1.0), their SDK never sees it.
- **`m.direct` comes back with a later sync.** Joining a DM invite
  uploads `m.direct` (`client/mod.rs` L2039–2062, `Account::mark_as_dm`,
  `account.rs` L1114), but `get_dm_room` sees it only after a later
  sync. A request sent right after the join opens a second DM.
- **Identities.** The SAS MAC carries the sender's master key only when
  its own identity is verified (`sas/helpers.rs` L298 in
  matrix-sdk-crypto). The other user's identity must be in the store
  when the SAS starts (`verification/mod.rs` L140), so fetch it with
  `request_user_identity` first. On success the SDK signs it with the
  user-signing key (`verification/mod.rs` L548–575). `is_verified()`
  turns true once a key query returns that signature.
- **Unknown devices.** An incoming request from a device the store does
  not know is dropped for good (`verification/machine.rs`,
  `receive_any_event`). Query the sender's keys first.

UI recommendations for several accounts: a request for account A opens
in A's context and is marked as A's; requests for several accounts may
be open at once. On a desktop without a camera, offer "show QR" and SAS.
Cross-verifying two of the user's own local accounts links them on both
homeservers; if offered at all, keep it off by default.

## Shields and provenance

- `EventTimelineItem::get_shield(strict)`
  (`matrix-sdk-ui/src/timeline/event_item/mod.rs` L444) returns
  `TimelineEventShieldState::{Red { code }, Grey { code }, None}`
  (L930–946). `None` for unencrypted rooms and local echoes.
- `TimelineEventShieldStateCode` (L966–979):
  `AuthenticityNotGuaranteed`, `UnknownDevice`, `UnsignedDevice`,
  `UnverifiedIdentity`, `VerificationViolation`, `MismatchedSender`,
  `SentInClear`.
- `strict` is a user or project setting; in strict mode an insecure
  source is red, not grey.
- These accessors live on the SDK item. Read them when converting the
  item into the UI's row type and store the shield state in the row;
  views read the row.
- `EventTimelineItem::forwarder()` / `forwarder_profile()` (L336, L344)
  name the user who forwarded the key, set for MSC4268 bundles
  (`EncryptionInfo::forwarder` underneath).
- A project's own provenance badge (for keys copied between local
  accounts, say) sits beside the SDK shield and never replaces it.

## MSC4268: history sharing on invite

MSC4268 is in spec v1.19
([MSC4268](https://github.com/matrix-org/matrix-spec-proposals/pull/4268);
identifiers `m.room_key_bundle` and `shared_history`, unstable
`io.element.msc4268.room_key_bundle` and
`org.matrix.msc3061.shared_history`). The SDK runs it inside
`Room::invite_user_by_id` (`matrix-sdk/src/room/mod.rs` L2140–2148) when
share-history-on-invite is on, *before* sending the invite.
`share_room_history` (`matrix-sdk/src/room/shared_room_history.rs` L39):

1. Returns `Ok` without sharing if the inviter has no cross-signing
   identity, or if the room's current history visibility is `joined` or
   `invited`.
2. Downloads the room's keys from backup if not yet done.
3. Builds the bundle of `shared_history` sessions (the others are listed
   as withheld); returns `Ok` if it is empty.
4. Uploads it as an encrypted file to the inviter's media repository,
   queries and claims keys for the invitee's devices, and sends the
   pointer as Olm to-device messages using the account's recipient
   strategy.

Any error in steps 2–4 propagates with `?` and
**the invite is not sent**. Report it as an invite failure. The share
and the invite request return the same `matrix_sdk::Error`, so an HTTP
error does not say which of them failed. `invite_user_by_id` has no
per-call switch: it shares whenever the builder input is on, a
`pub(crate)` field with no setter. To invite without sharing, send the
request it sends after the share, then reload the members as it does
(`room/mod.rs` L2139–2156):

```rust
// The invite without its MSC4268 share. Checked against matrix-sdk 0.20.0.
use matrix_sdk::ruma::api::client::membership::invite_user::v3::{
    InvitationRecipient, InviteUserId, Request,
};
let recipient = InvitationRecipient::UserId(InviteUserId::new(user_id.to_owned()));
client.send(Request::new(room.room_id().to_owned(), recipient)).await?;
room.mark_members_missing(); // matrix-sdk-base, through Room's Deref
```

Decide what the UI offers after a failed share: retry only, or also this
invite without history.

**Exclude-insecure-devices mode drops bundles from unknown inviters.**
Under `TrustRequirement::CrossSignedOrLegacy` or `CrossSigned`, the
invitee checks the to-device bundle's sender device against the trust
requirement like any to-device event other than room keys and
verification (`is_from_verified_device_or_allowed_type`,
matrix-sdk-crypto `olm/account.rs`). If the invitee has not fetched the
inviter's identity, the device in the event's `sender_device_keys`
cannot be shown cross-signed, and the event is dropped with
`UnverifiedSenderDevice`. The bundle goes out before the invite, so the
invite cannot make the invitee fetch it first. Observed against tuwunel
on 2026-12-02: the share went out, the invitee logged the drop, and it
read no history. The bundle was accepted once the invitee had sent in an
encrypted room it shares with the inviter, which made it fetch the
inviter's keys.

The receiver accepts a bundle only if all of these hold
(`should_accept_key_bundle`, `shared_room_history.rs` L149; the one-day
window, L194): this client is the one that accepted the invite; the
invitee is now joined; the bundle's sender is the inviter; the bundle
arrives within one day of accepting; and the inviter's device is at
least trusted on first use.
`Client::get_pending_key_bundle_details_for_room`
(`matrix-sdk/src/client/mod.rs` L4462) reports a bundle waiting for
acceptance.

## Key export and import between local accounts

A multi-account client may copy Megolm room keys from account A to
account B locally, as an alternative to MSC4268. If the project has a
key-share policy, run the copy only with its permit: gather each
account's facts (membership, history visibility, withheld codes, backup
state), ask the policy, and pass the permit by value to the export and
import calls. Nothing in the SDK glue should decide whether a session
may move.

```rust
// Signatures, matrix-sdk/src/encryption/mod.rs L1866 and L1927.
pub async fn export_room_keys(
    &self,
    path: PathBuf,
    passphrase: &str,
    predicate: impl FnMut(&matrix_sdk_base::crypto::olm::InboundGroupSession) -> bool,
) -> Result<()>;

pub async fn import_room_keys(
    &self,
    path: PathBuf,
    passphrase: &str,
) -> Result<RoomKeyImportResult, RoomKeyImportError>;
```

Mechanics that constrain the code:

- `Client::olm_machine()` is `pub(crate)` (`encryption/mod.rs` L637), so
  there is no in-memory path in 0.20; only the file-based calls above.
- The export predicate is the only filter. Convert each
  `InboundGroupSession` into plain facts and return the policy's answer,
  for example `|s| permit.admit(&SessionFact::from_sdk(s))`. Typical
  rules: only the permitted room, `shared_history` sessions only, no
  blocking withheld code.
- The file is written with the process's default permissions. Create it
  in an owner-only temporary directory belonging to the target account,
  with a fresh random passphrase, and delete it after import.
- Imported sessions get `imported: true`, `backed_up: false` and
  `SenderData::legacy()`, and `Device::is_owner_of_session` is false for
  them forever (`matrix-sdk-crypto/src/identities/device.rs` L187–212):
  the shield stays `AuthenticityNotGuaranteed`.
- Under `TrustRequirement::CrossSigned` imported keys do not decrypt;
  under `CrossSignedOrLegacy` they are expected to after sender-data
  recalculation, which is untested.
- `room_keys_received_stream()` (L1981) fires after import; the event
  cache's redecryptor listens to it. Whether that re-decrypts events
  already in B's open timelines without a reload, and older events on
  back-pagination, is untested.
- Imported sessions are uploaded to B's backup when B has backups on
  ([Recovery and key backup](#recovery-and-key-backup)).
- There is no public call to delete an imported session, so turning a
  share off cannot take keys back.

## What not to do

- Do not send `m.forwarded_room_key` or key requests between own
  accounts. The SDK refuses both directions across users
  (`matrix-sdk-crypto/src/gossiping/machine.rs` `should_share_key` L749,
  `should_accept_forward` L1122), and the to-device traffic would link
  the accounts on both homeservers.
- Do not reach for `olm_machine_for_testing` (L1119) outside tests; it
  exists only with the `testing` feature.
- Do not hide, recolour or suppress an SDK shield to make copied keys
  look normal.
- Do not copy keys for an account behind Tor unless the policy permits
  it for that pair: with backups on, the target's homeserver learns
  session IDs the source's homeserver also holds, which links the two
  accounts.
