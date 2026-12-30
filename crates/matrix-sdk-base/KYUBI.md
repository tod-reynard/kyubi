# matrix-sdk-base (vendored)

The layer of matrix-rust-sdk that takes in a sync and keeps what a room
is, with one step switched off, so that only Kyubi decides what an
encrypted state event says (D1095 in
[docs/architecture.md](../../docs/architecture.md#decision-records)).

- **Origin:** `matrix-sdk-base` 0.20.1 from crates.io, whose
  `.cargo_vcs_info.json` names `matrix-org/matrix-rust-sdk` commit
  `055c87000efdc164df188bed3395ac65df9819f9`, path
  `crates/matrix-sdk-base`. `src/`, `README.md` and `Cargo.toml` are
  byte for byte the published crate's but for the lines below. To see
  that: `diff -r` with the unpacked crate.
- **Licence:** Apache-2.0, as upstream (`LICENSE`, its text).
- **Local changes:** in `src/response_processors/state_events.rs` the
  arm for `StateEventType::RoomEncrypted` is never taken (`KYUBI` marks
  it), so such an event is stored as it came, as it is without the
  feature `experimental-encrypted-state-events`. The manifest doesn't
  name its authors. `rustfmt.toml` keeps our formatter out.
- **How it takes effect:** `[patch.crates-io]` in the root `Cargo.toml`.
  The crate is no member of the workspace, so that upstream's manifest
  can stay as it is; our lint and tests don't run on it.
- **A new version of matrix-sdk:** unpack the new crate over this one,
  mark the arm again, and run the tests of
  `crates/kyubi-matrix/tests/encrypted_state.rs`.
- **Leaving it:** when Kyubi can have the SDK encrypt state without
  having it read state (`sdk-encrypted-state` in `docs/upstream.toml`).
