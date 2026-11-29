# Kyubi

A desktop Matrix client, being designed:

- written in Rust, with its decision-making core formally verified with
  [Verus](https://github.com/verus-lang/verus);
- a [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui)
  interface of tiling panels, driven entirely from the keyboard; the
  mouse is optional;
- light and dark themes that follow the system by default;
- several Matrix accounts online and usable at the same time, not a
  switcher;
- privacy first: no identifying device names, optional built-in Tor
  routing per account, private receipts, and no telemetry;
- threads, spaces and modern MSCs, each added as a self-contained
  feature module;
- configuration in the style of VS Code, with profiles and scopes down
  to a single room, editable in the UI or in JSONC, YAML or TOML files
  with schema validation.

The repository holds the design only so far. Start at
[docs/README.md](docs/README.md).

The name is *kyūbi*, Japanese for "nine tails". There is an unrelated
commercial Windows desktop app called Kyubi (kyubi.dev). The name was
kept knowing that.

Kyubi is free software under the GNU General Public License, version 3
or later ([LICENSE](LICENSE)).
