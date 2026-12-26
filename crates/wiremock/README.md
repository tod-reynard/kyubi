# wiremock (vendored)

The mock HTTP server under matrix-sdk's `MatrixMockServer`, changed so
that a test cannot hang as it drops a server or a guard (D337 in
[docs/architecture.md](../../docs/architecture.md#decision-records)). It
is compiled for tests alone and is in no program kyubi ships.

- **Origin:** `wiremock` 0.6.5 from crates.io, whose
  `.cargo_vcs_info.json` names `LukeMathWalker/wiremock-rs` commit
  `6b193047bf2c5626da5dc5f3a23b58ab9bd3f130`. `src/` and the licences
  are byte for byte upstream's but for the lines below.
- **Licence:** MIT or Apache-2.0, as upstream (`LICENSE-MIT`,
  `LICENSE-APACHE`).
- **Local changes:** `Drop` of `MockServer`
  (`src/mock_server/exposed_server.rs`) and of `MockGuard`
  (`src/mock_server/bare_server.rs`) wait for their locks with
  `tokio::task::unconstrained` (`KYUBI` in those files). The pool of
  servers (`src/mock_server/pool.rs`) stands in a `std::sync::LazyLock`
  where upstream has `once_cell`'s `Lazy`, which `cargo deny` refuses in
  a crate of the workspace. The manifest leaves out upstream's tests and
  what they need.
- **How it takes effect:** `[patch.crates-io]` in the root `Cargo.toml`.
- **Leaving it:** a release of wiremock that does not wait for its locks
  in a poll without budget; `docs/upstream.toml` watches for one
  (`wiremock-drop`). The test `mock_server::a_drop_needs_no_budget` of
  `kyubi-matrix` shows whether it holds.
