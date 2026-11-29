# Windows

Windows is the first development platform: TODO.md's workspace item is
done only when the builds and checks pass for both workspaces on
Windows. On 2026-11-28 the development machine had Rust 1.90.0 as its
default toolchain and no MSVC Build Tools; installing them waits on the
user (Q3). *Observed* facts were seen on that machine that day;
*inferred* ones were not tested.

## Contents

- [Toolchain and linker](#toolchain-and-linker)
- [Native build dependencies](#native-build-dependencies)
- [Build speed: Dev Drive and antivirus](#build-speed-dev-drive-and-antivirus)
- [Line endings and encodings](#line-endings-and-encodings)
- [Shells](#shells)
- [Paths](#paths)
- [Processes and the console](#processes-and-the-console)
- [Platform calls](#platform-calls)

## Toolchain and linker

- The target is `x86_64-pc-windows-msvc`. The Verus release's
  `version.json` names `1.100.0-x86_64-pc-windows-msvc`
  ([research/verus.md](../../../../docs/research/verus.md#1-installation)).
  `aarch64-pc-windows-msvc` has been Tier 1 since 1.91.
- **MSVC is required.** The rustup book asks for the "Desktop
  Development with C++" workload, or at least "MSVC v143 - VS 2022 C++
  x64/x86 build tools" and a Windows 11 SDK. The Build Tools edition
  alone "requires you already have a license". Installing waits on the
  user (Q3).
- **Git's `link` shadows MSVC's `link.exe`** (*observed*). In Git Bash,
  `which -a link` lists `/usr/bin/link`, coreutils' `link`, not a
  linker. With no Build Tools installed, a build reached it and failed
  at the link step. With them installed, rustc normally finds MSVC's
  linker through the Visual Studio installation rather than `PATH`
  (*inferred*). If a build still reaches `/usr/bin/link`, run cargo from
  PowerShell or a developer prompt, where `where.exe link` lists MSVC's
  first. Verus on Windows: the same advice
  ([research/verus.md](../../../../docs/research/verus.md#11-pitfalls-for-an-agent-skill-file)).
- lld became the default linker in 1.90 only on
  `x86_64-unknown-linux-gnu`. MSVC targets still use `link.exe`.
- `rustup show` in the repository confirms the pinned toolchain. An
  inherited `RUSTUP_TOOLCHAIN` from an editor overrides
  `rust-toolchain.toml`.

## Native build dependencies

- **aws-lc-rs**, through matrix-sdk 0.20's default `rustls-aws-lc-rs`.
  On `x86_64-pc-windows-msvc` the non-FIPS build needs a C compiler and
  NASM, or no NASM with `AWS_LC_SYS_PREBUILT_NASM=1` or the
  `prebuilt-nasm` feature. CMake, Go and Ninja are needed only for FIPS;
  aarch64 needs clang-cl
  ([aws-lc-rs Windows requirements](https://aws.github.io/aws-lc-rs/requirements/windows.html),
  read 2026-11-28, current guide rather than the locked version).
- Set that variable in the build environment (a CI step, or `[env]` in
  `.cargo/config.toml`), never with `std::env::set_var`.
- `ring` from crates.io ships precompiled objects for x86 and x64
  Windows and needs only the VS Build Tools (its `BUILDING.md`); it is
  the fallback provider, not proposed
  ([docs/dependencies.md](../../../../docs/dependencies.md#tls-one-crypto-provider)).
- `libsqlite3-sys` builds bundled SQLite from C with the same compiler.

## Build speed: Dev Drive and antivirus

- A **Dev Drive** (ReFS with Defender's performance mode) needs Windows
  11 build 22621.2338 or later and at least 50 GB. Microsoft's page
  recommends putting `CARGO_HOME` on it, along with repositories and
  build output. Since 1.91, `build.build-dir` can point intermediates
  there too.
- A Defender exclusion is the alternative; it needs admin rights.
- Changing either is the user's decision; describe it, do not do it.

## Line endings and encodings

The repository pins LF: `.gitattributes` is `* text=auto eol=lf`.

- Rust does not translate newlines: `std::fs::write` and `writeln!`
  write exactly `\n`. The risk is in tools and scripts.
- **PowerShell writes CRLF.** `Set-Content` and `Out-File` join lines
  with the platform newline. Windows PowerShell 5.1 also defaults
  `Out-File` to UTF-16LE; PowerShell 7 defaults to UTF-8 without a BOM.
  Write repository files with an editor tool, or as bytes with explicit
  `\n`.
- **A patch script reads once and writes once per file,** with each
  replacement a no-op when already applied, so a rerun after a partial
  failure does not double-apply.
- Git converts CRLF to LF when staging a text file, but the working copy
  keeps CRLF until checked out again, and everything reading it
  meanwhile (tests, fixtures, snapshots, `include_str!`) sees `\r\n`.
- rustfmt's `newline_style = "Unix"` fixes `.rs` files
  ([style.md](style.md#rustfmt)); Tombi's `line-ending = "lf"` fixes
  TOML. Nothing fixes snapshot or fixture files: after a script rewrites
  files, `rg -l '\r$'` finds CRLF lines.
- Fixtures and insta snapshots are byte comparisons. A CRLF fixture
  passes locally against a CRLF expectation and fails on CI.

## Shells

Agents here have both Git Bash and PowerShell 7. They differ in ways
that fail silently:

| Concern | Git Bash | PowerShell 7 |
|---|---|---|
| Linker on `PATH` | `/usr/bin/link` first | MSVC's, once the Build Tools are installed |
| Environment variable for one command | `CARGO_BUILD_WARNINGS=deny cargo clippy` | `$env:CARGO_BUILD_WARNINGS = 'deny'; cargo clippy` (persists for the session) |
| Discard stderr | `2>/dev/null` | `2>$null` |
| Chaining | `&&`, `\|\|` | `&&`, `\|\|` (PowerShell 7 only) |
| Multi-line strings | heredoc, which collapses backslash escapes meant for source | single-quoted here-string `@'...'@`, closing `'@` at column 0 |

- Never trim the output of a command whose exit status gates a commit.
  `cargo test | Select-Object -Last 20 && git commit` gates on the
  pipe's last command, not on `cargo test`.
- A `cd` in one shell call may persist into the next. Run cargo with
  `--manifest-path` (`-m`) or from an absolute directory, and confirm
  which workspace a test run covered: a filter that matches nothing
  exits 0.
- Arguments can be damaged on their way to a native program (a review's
  run on 2026-11-29, pwsh 7.6, Windows PowerShell 5.1, Git 2.56, just
  1.59.0). MSYS bash, both Git Bash and the `sh` just runs recipes in,
  rewrites an argument that starts with `/` into a path under the Git
  installation (`/me waves` became `C:/.../me waves`);
  `MSYS_NO_PATHCONV=1`, or `MSYS2_ARG_CONV_EXCL='*'`, turns that off. A
  just recipe that interpolates its arguments into `sh` re-splits and
  unquotes them; use `[positional-arguments]` and `"$@"`. Windows
  PowerShell 5.1 strips the inner quotes of a JSON argument, which pwsh
  7.6 passes intact. Pass JSON and text through a file or stdin when a
  tool accepts them, as `kyubi-ctl` is designed to
  ([testing-and-automation.md](../../../../docs/testing-and-automation.md#subcommands)).
- Both PowerShells decode a native program's stdout with
  `[Console]::OutputEncoding`, which was IBM437 on the same machine, so
  captured UTF-8 turns into mojibake without an error. Prefer tools that
  print ASCII-only JSON, or set
  `[Console]::OutputEncoding = [Text.UTF8Encoding]::new()` first.
- just uses `sh` from Git for Windows unless told otherwise; the
  justfile's current recipes rely on it. A PowerShell recipe uses the
  conditional `[windows] set shell := [...]` form, because
  `set windows-shell` was deprecated in just 1.56.0
  ([tooling.md](tooling.md#the-local-pipeline)).

## Paths

- Build paths with `Path::join`, never string formatting or `/`
  literals. Directory roots come from `kyubi-core`'s directory decision
  (D26), which takes `directories`' `ProjectDirs` as the platform
  defaults beside `--data-root` and, in development builds only,
  `KYUBI_DATA_ROOT` as its inputs (architecture, on-disk layout).
- `std::fs::canonicalize` returns extended-length syntax (`\\?\C:\...`)
  on Windows, which other programs may reject. Do not canonicalize a
  path that is shown to the user, compared with a non-canonical path, or
  passed to another process.
- Long paths: classic Win32 APIs stop at 260 characters unless long-path
  support is enabled. Deep `target/` and registry paths can approach it.
  If a failure appears, keep the checkout near the drive root and set
  `git config core.longpaths true` (*inferred* risk; none seen).
- File names kyubi creates use `acct-id`s and fixed names (D23), so they
  are ASCII and never reserved names such as `CON` or `NUL`.
- `fs-mistrust`, which arti uses, accepts every permission and owner on
  Windows. Kyubi sets and checks ACLs on its own data directory
  ([file permissions](../../../../docs/privacy-and-security.md#file-permissions)).

## Processes and the console

- The GUI spawns `kyubi-tor` and reads its stdout (D5). Spawn it with
  `tokio::process::Command` ([async.md](async.md#silent-failures)),
  whose `creation_flags` (Windows only, a safe API) is set to
  `CREATE_NO_WINDOW`, so no console flashes up. Secrets go over the
  child's stdin, never arguments or environment.
- The `kyubi` binary uses `#![windows_subsystem = "windows"]` in release
  builds (**proposed**). Its stdout and stderr then go nowhere, so
  `main` reports errors itself
  ([errors-and-api.md](errors-and-api.md#reporting)).
- `kyubi-tor` stays a console program: its stdout is the bootstrap
  protocol.

## Platform calls

The Win32 calls in the design, each `unsafe` and on the exception list
in [security.md](security.md#the-unsafe-policy):

| Call | Purpose | Design |
|---|---|---|
| `WerAddExcludedApplication(<exe>, FALSE)` | Keep both executables out of Windows Error Reporting for the current user | [crash dumps](../../../../docs/privacy-and-security.md#crash-dumps) |
| `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)` | Best-effort exclusion from screen capture | [screen capture](../../../../docs/privacy-and-security.md#screen-capture) |
| An owner-only ACL set and checked on kyubi's directories | `fs-mistrust` checks nothing on Windows | [file permissions](../../../../docs/privacy-and-security.md#file-permissions) |
| Clipboard writes with the registered formats `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory` (0) and `CanUploadToCloudClipboard` (0) | Keep copied secrets out of clipboard history and cloud sync | [clipboard](../../../../docs/privacy-and-security.md#clipboard) |

How kyubi obtains the native window handle from GPUI is still open.
Which binding crate provides the calls is not chosen
([security.md](security.md#the-unsafe-policy)); record the choice in
docs/dependencies.md.
