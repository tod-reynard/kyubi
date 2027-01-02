# matrix-sdk-crypto (vendored)

The Matrix encryption library matrix-sdk uses, with seven small changes.
Six make the block of a device and of a person hold (D444 and D1301 in
[docs/architecture.md](../../docs/architecture.md#decision-records)),
and one keeps the keys of a room that was left out of the key backup
from going there after all (D1421).

- **Origin:** `matrix-sdk-crypto` 0.21.0 from crates.io, whose
  `.cargo_vcs_info.json` names `matrix-org/matrix-rust-sdk` commit
  `4ce4c515b1787025136c77560eba33748c002984`. `.cargo/mermaid.html` and
  every file under `src/` but the ten named below are byte for byte
  upstream's, except that Git keeps `src/olm/signing/mod.rs` with LF
  line ends throughout.
- **Licence:** Apache-2.0, as upstream. The changes are under the same
  licence.
- **Local changes:** each is marked `Kyubi (D444)`, `Kyubi (D1301)` or
  `Kyubi (D1421)`.
  - `src/session_manager/group_sessions/share_strategy.rs`:
    `IdentityBasedStrategy` withholds keys from a blocked device.
  - `src/gossiping/machine.rs`: a blocked device is given no key it asks
    for.
  - `src/verification/mod.rs`: a verification does not lift a block.
  - `src/identities/manager.rs`: a blocked device the homeserver no
    longer lists is kept.
  - `src/store/crypto_store_wrapper.rs` and `src/identities/device.rs`:
    only `Device::set_local_trust` sets or lifts the block of one
    device. Anything else that saves a device read it some time before,
    and keeps the block, or the lack of one, that is stored by then.
  - `src/store/crypto_store_wrapper.rs` and `src/identities/user.rs`,
    with a re-export in `src/identities/mod.rs` and `src/lib.rs`:
    `UserIdentity::person_blocks` keeps the blocked people. It sets or
    lifts the block of each of their devices, and one that is new to the
    store starts blocked.
  - `src/backups/mod.rs`: `BackupMachine::backup` makes a batch of room
    keys anew each time. Upstream's keeps one that could not be sent and
    gives it out again as it was, with keys that the store would no
    longer hand out. One task uploads at a time, so nothing waits for
    the former one.
- **Left as it is:** `rustfmt.toml` keeps kyubi's formatter off the
  copy.
- **The manifest** has upstream's dependencies and the features that
  need no crate kyubi has no other use for. The dependencies of
  upstream's tests are left out, and those tests are not built here;
  `crates/kyubi-matrix/tests/device_block.rs` holds the changes to their
  promise, and `crates/kyubi-matrix/src/account/backup_rooms_tests.rs`
  that of the backup. The root workspace excludes the copy, so that no
  check of the workspace compiles them.
- **How it takes effect:** `[patch.crates-io]` in the root `Cargo.toml`.
- **Re-vendoring:** with each new matrix-sdk version, copy the crate
  again and make the same seven changes, unless upstream has them.
