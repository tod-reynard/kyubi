# matrix-sdk-crypto (vendored)

The Matrix encryption library matrix-sdk uses, with six small changes
that make the block of a device and of a person hold (D444 and D1301 in
[docs/architecture.md](../../docs/architecture.md#decision-records)).

- **Origin:** `matrix-sdk-crypto` 0.21.0 from crates.io, whose
  `.cargo_vcs_info.json` names `matrix-org/matrix-rust-sdk` commit
  `4ce4c515b1787025136c77560eba33748c002984`. `.cargo/mermaid.html` and
  every file under `src/` but the nine named below are byte for byte
  upstream's, except that Git keeps `src/olm/signing/mod.rs` with LF
  line ends throughout.
- **Licence:** Apache-2.0, as upstream. The changes are under the same
  licence.
- **Local changes:** each is marked `Kyubi (D444)` or `Kyubi (D1301)`.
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
- **Left as it is:** `rustfmt.toml` keeps kyubi's formatter off the
  copy.
- **The manifest** has upstream's dependencies and the features that
  need no crate kyubi has no other use for. The dependencies of
  upstream's tests are left out, and those tests are not built here;
  `crates/kyubi-matrix/tests/device_block.rs` holds the changes to their
  promise. The root workspace excludes the copy, so that no check of the
  workspace compiles them.
- **How it takes effect:** `[patch.crates-io]` in the root `Cargo.toml`.
- **Re-vendoring:** with each new matrix-sdk version, copy the crate
  again and make the same six changes, unless upstream has them.
