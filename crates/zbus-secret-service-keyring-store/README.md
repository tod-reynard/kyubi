# zbus-secret-service-keyring-store (vendored)

The Secret Service as a credential store of `keyring-core`, over a
connection that kyubi gives it (D990 in
[docs/architecture.md](../../docs/architecture.md#decision-records)).

- **Origin:** `zbus-secret-service-keyring-store` 1.0.1 from crates.io,
  whose `.cargo_vcs_info.json` names
  `open-source-cooperative/zbus-secret-service-keyring-store` commit
  `a97612aa64dd0148ad2504b3a9d4d82ca94e070b`.
- **Licence:** MIT or Apache-2.0, as upstream (`LICENSE-MIT`,
  `LICENSE-APACHE`).
- **Local changes:** `Store::over` in `src/store.rs` and `Service::over`
  in `src/service.rs`. The crate is empty on systems without a Secret
  Service. Upstream's tests and examples are left out.
- **How it takes effect:** `[patch.crates-io]` in the root `Cargo.toml`.
- **Re-vendoring:** copy `src/` again and add the two functions. It goes
  once upstream has one like them
  ([docs/upstream.toml](../../docs/upstream.toml)).
