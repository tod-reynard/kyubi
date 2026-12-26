# ashpd (vendored)

The calls of the desktop portal that GPUI and kyubi make, over a
connection that kyubi opens (D990 in
[docs/architecture.md](../../docs/architecture.md#decision-records)).

- **Origin:** `ashpd` 0.13.13 from crates.io, whose
  `.cargo_vcs_info.json` names `bilelmoussaoui/ashpd` commit
  `a849791fb9e48efbd32a9c980eb769e1250162a2`, folder `client/`.
- **Licence:** MIT, as upstream (`LICENSE`).
- **Local changes:** `set_connector` in `src/lib.rs`, which
  `Proxy::connection` in `src/proxy.rs` asks. The crate is empty on
  systems without a portal. The modules of features that nobody here
  asks for are left out (every other portal, `backend`, `documents`,
  `flatpak`), and so are upstream's tests. The files are formatted by
  this repository's rustfmt.
- **How it takes effect:** `[patch.crates-io]` in the root `Cargo.toml`,
  so GPUI's calls go through it too.
- **Re-vendoring:** when GPUI moves to another `ashpd`, copy `src/`
  again, take the same modules out and add the function. It goes once
  upstream has one like it
  ([docs/upstream.toml](../../docs/upstream.toml)).
