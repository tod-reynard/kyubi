# Windows

Windows is the first development platform: TODO.md's workspace item is
done only when the builds and checks pass "for both workspaces on
Windows". On 2026-11-28 the development machine had Rust 1.90.0 as its
default toolchain and no MSVC Build Tools; installing them waits on the
user (Q3). Facts marked *observed* were seen on that machine that day;
*inferred* ones were not tested.

## Contents

- [Toolchain and linker](#toolchain-and-linker)
- [Native build dependencies](#native-build-dependencies)
- [Line endings and encodings](#line-endings-and-encodings)
- [Shells](#shells)
- [Paths](#paths)
- [Processes and the console](#processes-and-the-console)
- [Platform calls](#platform-calls)

## Toolchain and linker

- The target is `x86_64-pc-windows-msvc`. The Verus release's
  `version.json` names the toolchain `1.100.0-x86_64-pc-windows-msvc`
  ([research/verus.md](../../../../docs/research/verus.md#1-installation)).
- The MSVC C++ Build Tools are required. Without them no MSVC-target
  crate links (Q3).
- **Git's `link` shadows MSVC's `link.exe`** (*observed*). In Git Bash,
  `which -a link` lists `/usr/bin/link`, which is coreutils `link`, not
  a linker. With no Build Tools installed, a test build reached that
  binary and failed at the link step. With the Build Tools installed,
  rustc normally locates MSVC's `link.exe` through the Visual Studio
  installation rather than `PATH` (*inferred*). If a build still reaches
  `/usr/bin/link`, run cargo from PowerShell or a Visual Studio
  developer prompt, where `where.exe link` should list MSVC's linker
  first.
- Verus on Windows: use PowerShell, or put MSVC's `link.exe` ahead of
  Git's on `PATH`
  ([research/verus.md](../../../../docs/research/verus.md#11-pitfalls-for-an-agent-skill-file)).
- `rustup show` in the repository confirms the pinned toolchain is
  active. An inherited `RUSTUP_TOOLCHAIN` from an editor or another tool
  overrides `rust-toolchain.toml`.

## Native build dependencies

- **aws-lc-rs**, through matrix-sdk 0.20's default `rustls-aws-lc-rs`
  feature. For `x86_64-pc-windows-msvc` the non-FIPS build needs a C
  compiler and NASM; CMake is needed only for FIPS builds. Prebuilt NASM
  objects replace NASM when `AWS_LC_SYS_PREBUILT_NASM=1` is set or the
  `prebuilt-nasm` feature is on, and no NASM is found
  ([aws-lc-rs Windows requirements](https://aws.github.io/aws-lc-rs/requirements/windows.html),
  read 2026-11-28 at the guide's current version, not at the version
  kyubi will lock).
- Prefer the environment variable in the build environment (a CI step,
  or `[env]` in `.cargo/config.toml`, proposed) over code. Never set it
  with `std::env::set_var`, which is `unsafe` in edition 2024.
- `libsqlite3-sys` builds SQLite from C when bundled; it needs the same
  C compiler.

## Line endings and encodings

The repository pins LF: `.gitattributes` is `* text=auto eol=lf`, and
the working tree is checked out with LF regardless of `core.autocrlf`.

- Rust does not translate newlines: `std::fs::write` and `writeln!`
  write exactly `\n`. Code kyubi ships is safe; the risk is in tools and
  scripts.
- **PowerShell writes CRLF.** `Set-Content` and `Out-File` join lines
  with the platform newline. Windows PowerShell 5.1 also defaults to
  UTF-16LE for `Out-File` and the ANSI code page for `Set-Content`;
  PowerShell 7 defaults to UTF-8 without a BOM. Write repository files
  with an editor tool, or as bytes with explicit `\n`.
- **A patch script reads once and writes once per file.** One read, all
  replacements, one write; make each replacement a no-op when already
  applied, so a rerun after a partial failure does not double-apply.
- With `text=auto eol=lf`, Git converts CRLF to LF when a text file is
  staged, so a commit normally stays LF. The working copy keeps the CRLF
  until it is checked out again, and everything that reads it meanwhile
  (tests, fixtures, snapshot comparisons, `include_str!`) sees `\r\n`.
  Files Git classifies as binary are not converted at all.
- rustfmt's `newline_style = "Unix"`
  ([code-style.md](code-style.md#formatting)) converts CRLF in `.rs`
  files; nothing converts it in TOML, Markdown or snapshot files. After
  a script rewrites files, `rg -l '\r$'` finds any CRLF lines.
- Test fixtures and insta snapshots are byte comparisons. A fixture
  saved with CRLF passes locally against a CRLF expectation and fails on
  CI, or the other way round.

## Shells

Agents on this machine have both Git Bash and PowerShell 7. They differ
in ways that fail silently:

| Concern | Git Bash | PowerShell 7 |
|---|---|---|
| Linker on `PATH` | `/usr/bin/link` first | MSVC's, once the Build Tools are installed |
| Environment variable for one command | `VAR=x cargo ...` | `$env:VAR = 'x'; cargo ...` (persists for the session) |
| Discard stderr | `2>/dev/null` | `2>$null` |
| Chaining | `&&`, `\|\|` | `&&`, `\|\|` (PowerShell 7 only) |
| Multi-line strings | heredoc; it collapses backslash escapes meant for source | single-quoted here-string `@'...'@`, closing `'@` at column 0 |

- Never trim the output of a command whose exit status gates a commit.
  `cargo test | Select-Object -Last 20 && git commit` gates on the
  pipe's last command, not on `cargo test`.
- A `cd` in one shell call may persist into the next. Run cargo with
  `--manifest-path` or from an absolute directory, and confirm which
  workspace a test run covered: a filter that matches nothing exits 0.
- Commands for `tor/` run in `tor/`; cargo from the root does not see
  that workspace.

## Paths

- Build paths with `Path::join`, never with string formatting or `/`
  literals. Directory roots come from the `directories` crate's
  `ProjectDirs` (architecture.md, on-disk layout).
- `std::fs::canonicalize` returns extended-length syntax (`\\?\C:\...`)
  on Windows, to which "you can only join backslash-delimited paths",
  and which other programs may reject
  ([std docs](https://doc.rust-lang.org/std/fs/fn.canonicalize.html)).
  Do not canonicalize a path that is shown to the user, compared with a
  non-canonical path, or passed to another process.
- Long paths: classic Win32 APIs limit paths to 260 characters unless
  long-path support is enabled. Deep `target/` trees and registry source
  paths can approach it. No failure has been seen yet (*inferred* risk);
  if one appears, keep the checkout near the drive root and enable Git's
  `core.longpaths` before restructuring anything.
- File names kyubi creates use `acct-id`s and fixed names (D7), so they
  are ASCII and never hit reserved names such as `CON` or `NUL`.
- **Permissions.** `fs-mistrust`, which arti uses, accepts every
  permission and owner on Windows. kyubi sets and checks ACLs on its own
  data directory
  ([privacy-and-security.md, file permissions](../../../../docs/privacy-and-security.md#file-permissions)).

## Processes and the console

- The GUI spawns `kyubi-tor` and reads its stdout (D5). Proposed: spawn
  it with `std::os::windows::process::CommandExt::creation_flags` set to
  `CREATE_NO_WINDOW`, a safe API, so no console window flashes up.
  Secrets go over the child's stdin, never in arguments or environment.
- Proposed: the `kyubi` binary uses `#![windows_subsystem = "windows"]`
  in release builds, so no console opens with the window. Its stdout and
  stderr are then not attached to anything; diagnostics already go to
  the in-memory log, not the console ([logging.md](logging.md)).
- `kyubi-tor`'s own subsystem stays `console`, because its stdout is the
  bootstrap protocol.

## Platform calls

The Win32 calls in the design, each `unsafe` and on the exception list
in
[code-style.md](code-style.md#the-unsafe-policy):

| Call | Purpose | Design |
|---|---|---|
| `WerAddExcludedApplication(<exe>, FALSE)` | Keep both executables out of Windows Error Reporting for the current user | [privacy-and-security.md, crash dumps](../../../../docs/privacy-and-security.md#crash-dumps) |
| `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)` | Best-effort exclusion from screen capture | [privacy-and-security.md, screen capture](../../../../docs/privacy-and-security.md#screen-capture) |
| An owner-only ACL (current user, SYSTEM, Administrators) set and checked on kyubi's directories | `fs-mistrust` checks nothing on Windows | [privacy-and-security.md, file permissions](../../../../docs/privacy-and-security.md#file-permissions) |
| Clipboard writes with the registered formats `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory` (0) and `CanUploadToCloudClipboard` (0) | Keep copied secrets out of clipboard history and cloud sync; GPUI's `ClipboardItem` cannot add a custom format as read on Zed `main` | [privacy-and-security.md, clipboard](../../../../docs/privacy-and-security.md#clipboard) |

Which binding crate provides them (`windows` or `windows-sys`) is not
chosen yet (see open-questions.md); record the choice in
docs/dependencies.md.
