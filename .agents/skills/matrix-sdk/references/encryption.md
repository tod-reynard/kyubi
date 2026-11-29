# Encryption, verification and key sharing

The SDK side of each account's end-to-end encryption, and of moving room
keys between two local accounts. The design and its status are in
[accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#encryption-per-account);
that document decides. Source paths are relative to
`https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/`,
read on 2026-11-28. Snippets are adapted from that source and have
**not been compiled**.

Decision IDs (D4, D12, ...) refer to
[architecture.md](../../../../docs/architecture.md#decision-records) and
Q-numbers to
[open-questions.md](../../../../docs/open-questions.md).

## Contents

- [Settings fixed at build](#settings-fixed-at-build)
- [Cross-signing](#cross-signing)
- [Recovery and key backup](#recovery-and-key-backup)
- [Verification flows](#verification-flows)
- [Shields and provenance](#shields-and-provenance)
- [MSC4268: history sharing on invite](#msc4268-history-sharing-on-invite)
- [Key export and import between own accounts](#key-export-and-import-between-own-accounts)
- [What not to do](#what-not-to-do)

## Settings fixed at build

| Input | Type and path | SDK default | kyubi default |
|---|---|---|---|
| `with_encryption_settings` | `matrix_sdk::encryption::EncryptionSettings` (`matrix-sdk/src/encryption/mod.rs` L265): `auto_enable_cross_signing`, `backup_download_strategy`, `auto_enable_backups` | all off, `BackupDownloadStrategy::Manual` | `true`, `AfterDecryptionFailure`, `true` |
| `with_room_key_recipient_strategy` | `matrix_sdk_base::crypto::CollectStrategy` (`matrix-sdk-crypto/src/session_manager/group_sessions/share_strategy.rs`): `AllDevices` (`#[default]`, L52), `ErrorOnVerifiedUserProblem` (L72), `IdentityBasedStrategy` (L85), `OnlyTrustedDevices` (L102) | `AllDevices` | `IdentityBasedStrategy` |
| `with_decryption_settings` | `matrix_sdk_base::crypto::DecryptionSettings { sender_device_trust_requirement: TrustRequirement }` (`matrix-sdk-crypto/src/lib.rs` L156); `Untrusted`, `CrossSignedOrLegacy`, `CrossSigned` | `Untrusted` (builder L177–179) | `CrossSignedOrLegacy` |
| `with_enable_share_history_on_invite` | `bool` | `true` | `true` (D12) |

The kyubi defaults implement MSC4153 (a recommendation since spec v1.18)
and map to the settings `encryption.send_to` and
`encryption.receive_from`, which are `tighten-only`
([accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#excluding-insecure-devices-msc4153)).
They are builder inputs only, so a change rebuilds the account's
`Client`.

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
| `reset_identity()` | L435 | `Option<IdentityResetHandle>`; `auth_type()` L783 says password or OAuth, `reset(auth)` L789 |
| `is_last_device()` | L564 | check before remove, sign-out-everywhere or reset |

Show the recovery key once, with the clipboard protections in
[privacy-and-security.md](../../../../docs/privacy-and-security.md#clipboard),
and never store it.

`client.encryption().backups()` (L2037), in `encryption/backups/mod.rs`:
`state_stream()` L385, `are_enabled()` L400, `exists_on_server()` L430,
`download_room_keys_for_room(&room_id)` L471. `import_room_keys` leaves
imported sessions `backed_up = false` and then calls
`maybe_trigger_backup` (`encryption/mod.rs` L1946). Imported keys are
therefore uploaded to the target account's backup whenever its backups
are enabled, and no public call suppresses that (read from source,
untested;
[Q9](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
The design treats the upload as given
([accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#key-backup-of-shared-keys-q9)).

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
        actor_tx.send(AccountEvent::VerificationRequest(req.flow_id().to_owned()));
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
  account the user chose.

UI rules: a request for account A opens a verification panel in A's
context with A's account marker; requests for several accounts may be
open at once. On a desktop without a camera, offer "show QR" and SAS.
Driving SAS on both sides between two *own local accounts* is a
separate, off-by-default design
([accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#cross-verifying-own-accounts-optional-off)).

## Shields and provenance

- `EventTimelineItem::get_shield(strict)`
  (`matrix-sdk-ui/src/timeline/event_item/mod.rs` L444) returns
  `TimelineEventShieldState::{Red { code }, Grey { code }, None}`
  (L930–946). `None` for unencrypted rooms and local echoes.
- `TimelineEventShieldStateCode` (L966–979):
  `AuthenticityNotGuaranteed`, `UnknownDevice`, `UnsignedDevice`,
  `UnverifiedIdentity`, `VerificationViolation`, `MismatchedSender`,
  `SentInClear`.
- `strict` comes from `encryption.strict_shields`; in strict mode an
  insecure source is red, not grey.
- These accessors live on the SDK item. The actor reads them when it
  converts the item and stores the shield state in the `TimelineRow`;
  views read the row.
- `EventTimelineItem::forwarder()` / `forwarder_profile()` (L336, L344)
  name the user who forwarded the key, set for MSC4268 bundles.
- kyubi's key-share badge sits beside the SDK shield and never replaces
  it.

## MSC4268: history sharing on invite

MSC4268 is in spec v1.19
([research/prior-art.md](../../../../docs/research/prior-art.md)). The
SDK runs it inside `Room::invite_user_by_id`
(`matrix-sdk/src/room/mod.rs` L2140–2148) when share-history-on-invite
is on, *before* sending the invite. `share_room_history`
(`matrix-sdk/src/room/shared_room_history.rs` L39):

1. Returns `Ok` without sharing if the inviter has no cross-signing
   identity, or if the room's current history visibility is `joined` or
   `invited`.
2. Downloads the room's keys from backup if not yet done.
3. Builds the bundle of `shared_history` sessions; returns `Ok` if it is
   empty.
4. Uploads it as an encrypted file, queries and claims keys for the
   invitee's devices, and sends the pointer as Olm to-device messages
   using the account's recipient strategy.

Any error in steps 2–4 propagates with `?` and
**the invite is not sent**. The actor reports it as an invite failure
with its cause. There is no per-call way to invite without sharing: the
only switch is the builder input. What kyubi offers after a failed share
is open
([Q70](../../../../docs/open-questions.md#for-the-user)).

The receiver accepts a bundle only after accepting that invite, while
joined, from the inviter, within one day, and from an
at-least-TOFU-trusted device (`should_accept_key_bundle`,
`shared_room_history.rs` L149;
[accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#route-1-msc4268-history-sharing-on-invite)).
`Client::get_pending_key_bundle_details_for_room`
(`matrix-sdk/src/client/mod.rs` L4462) reports a bundle waiting for
acceptance.

## Key export and import between own accounts

Route 2 of D12. Run only with a permit from `kyubi-core::key_share`; the
steps are in
[accounts-and-crypto.md, Executing a share](../../../../docs/accounts-and-crypto.md#executing-a-share).
The key-share coordinator in `kyubi-matrix` gathers each actor's facts
(membership, history visibility, withheld codes, backup state), asks
`kyubi-core` to `decide`, and gets a permit or a refusal with reasons.
The export and import calls take the permit by value. Nothing in
`kyubi-matrix` decides whether a session may move.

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
  there is no in-memory path
  ([Q15](../../../../docs/open-questions.md#waiting-on-upstream)).
- The export predicate is the only filter. It converts each
  `InboundGroupSession` into the core's plain `SessionFact` and returns
  the permit's answer: `|s| permit.admit(&SessionFact::from_sdk(s))`
  ([accounts-and-crypto.md, The permit](../../../../docs/accounts-and-crypto.md#the-permit-a-capability-token)).
  The rules (the permit's room, `shared_history` only, no blocking
  withheld code) are the core's, not the closure's.
- The file is written with the process's default permissions. Create it
  in the target account's owner-only `keyshare/tmp/` with a fresh random
  passphrase, and delete it after import.
- Imported sessions get `imported: true`, `backed_up: false` and
  `SenderData::legacy()`, and `Device::is_owner_of_session` is false for
  them forever (`matrix-sdk-crypto/src/identities/device.rs` L187–212):
  the shield stays `AuthenticityNotGuaranteed`.
- Under `TrustRequirement::CrossSigned` imported keys do not decrypt;
  under `CrossSignedOrLegacy` they are expected to, which is untested
  ([Q10](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
- `room_keys_received_stream()` (L1981) fires after import; the event
  cache's redecryptor listens to it. Whether that re-decrypts events
  already in B's open timelines without a reload, and older events on
  back-pagination, is
  [Q34](../../../../docs/open-questions.md#settled-by-a-test-or-prototype).
- Imported sessions are uploaded to B's backup when B has backups on
  ([Recovery and key backup](#recovery-and-key-backup), Q9).
- There is no public call to delete an imported session, so turning a
  share off cannot take keys back
  ([Q61](../../../../docs/open-questions.md#waiting-on-upstream)).

## What not to do

- Do not send `m.forwarded_room_key` or key requests between own
  accounts. The SDK refuses both directions across users
  (`matrix-sdk-crypto/src/gossiping/machine.rs` `should_share_key` L749,
  `should_accept_forward` L1122), and the to-device traffic would link
  the accounts on both homeservers.
- Do not reach for `olm_machine_for_testing` (L1119) outside tests; it
  exists only with the `testing` feature.
- Do not hide, recolour or suppress an SDK shield to make shared keys
  look normal.
- Do not share keys for a Tor account unless the key-share policy
  permits it for that pair; the policy's defaults are in
  [accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#tor-accounts).
