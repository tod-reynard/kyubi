# libsqlite3-sys (vendored)

The SQLite bindings `rusqlite` and matrix-sdk use, built over a SQLite
that can encrypt its pages (D630, D631 in
[docs/architecture.md](../../docs/architecture.md#decision-records)).

- **Origin:** `libsqlite3-sys` 0.40.0 from crates.io, whose
  `.cargo_vcs_info.json` names `rusqlite/rusqlite` commit
  `812d63147ebea21c9c3de4db9e556f2e4e9f8161`. `src/error.rs`,
  `sqlite3/bindgen_bundled_version.rs` and `LICENSE` are byte for byte
  upstream's; `src/lib.rs` has one declaration more.
- **Licence:** MIT, as upstream (`LICENSE`). The C code comes from the
  `sqlite3mc-src` crate: SQLite is in the public domain, SQLite3
  Multiple Ciphers is MIT.
- **Local changes:** `build.rs` compiles the SQLite3 Multiple Ciphers
  amalgamation instead of upstream's `sqlite3.c`, with upstream's
  options and kyubi's (`KYUBI` in that file); it refuses to link a
  system SQLite. `src/lib.rs` declares `sqlite3_key_v2`. The bindings
  are upstream's for SQLite 3.54.1, the version the amalgamation is made
  from; a later 3.x would only add to that interface. The manifest has
  only the features this SQLite can have, and lint levels of its own.
- **How it takes effect:** `[patch.crates-io]` in the root `Cargo.toml`.
  `tor/` keeps its own SQLite (D5).
- **Re-vendoring:** a bump of `rusqlite` or matrix-sdk that moves
  `libsqlite3-sys` copies the four files again at the new version. A new
  `sqlite3mc-src` is compared with the release zip of the same version
  from `utelle/SQLite3MultipleCiphers`, in the same commit as the bump.
