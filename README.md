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
  with schema validation;
- views arranged freely in docks and a tiling centre, as in Zed, VS Code
  or vim, linked so they still behave as one chat client;
- built to be written by AI coding agents: testing and verification they
  can run themselves, including driving the live app;
- an experiment in how far formal verification reaches in a practical
  application, with every attempt recorded.

The repository holds the design and, since milestone M0, an empty Cargo
workspace with its checks (`just check`):

| Path | What it is |
|---|---|
| [docs/](docs/README.md) | The design record; start here |
| [docs/open-questions.md](docs/open-questions.md) | Every open question |
| [TODO.md](TODO.md) | Planned work |
| [AGENTS.md](AGENTS.md) | How agents (and people) work in this repository |
| [.agents/skills/](.agents/skills/) | Skills for coding agents: rust, verus, gpui, matrix-sdk |
| [LICENSE](LICENSE) | GPL-3.0 |

The name is *kyūbi*, Japanese for "nine tails". There is an unrelated
commercial Windows desktop app called Kyubi (kyubi.dev). The name was
kept knowing that.

Copyright The Kyubi contributors. Kyubi is free software under the GNU
General Public License, version 3 or later ([LICENSE](LICENSE)).
