// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a kyubi program asks of the operating system for itself, before it
//! holds a secret (D632;
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#crash-dumps)).

/// Which of kyubi's programs asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    /// `kyubi`, which has windows.
    App,
    /// `kyubi-tor`, which speaks to nothing but `kyubi` and the network.
    Helper,
}

/// What the operating system granted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hardened {
    /// A crash leaves no copy of the memory on the disk.
    pub no_dumps: bool,
    /// The user's other programs cannot read the memory.
    pub closed_to_others: bool,
    /// No library is loaded from another machine. Asked for on Windows alone,
    /// and `false` elsewhere.
    pub no_foreign_libraries: bool,
}

/// Asks the operating system to keep this process's memory to itself, and
/// says what it granted. To be called once, before any thread is started and
/// any secret read. Programs started afterwards inherit the limit on core
/// dumps, on Unix, and nothing else.
///
/// It has to come first: whoever opened `/proc/<pid>/mem` before it goes on
/// reading there. On Linux the desktop portal then refuses this process, whose
/// `/proc/<pid>/root` it cannot open (`open_flatpak_info` in
/// xdg-desktop-portal 1.20.3), so kyubi has another process connect it to the
/// message bus (D990).
#[must_use]
pub fn harden_process(program: Program) -> Hardened {
    #[cfg(unix)]
    {
        use crate::unix;
        // Both programs may ask all of it here.
        let (Program::App | Program::Helper) = program;
        Hardened {
            no_dumps: unix::no_core_dumps().is_ok(),
            closed_to_others: unix::refuse_others().is_ok(),
            no_foreign_libraries: false,
        }
    }
    #[cfg(windows)]
    {
        use crate::windows;
        // The confined processes have no right to ask for themselves (D850,
        // D851).
        let others: &[&str] = match program {
            Program::App => &["kyubi-decoder.exe", "kyubi-player.exe"],
            Program::Helper => &[],
        };
        Hardened {
            no_dumps: windows::no_crash_reports(others).is_ok(),
            closed_to_others: windows::refuse_others().is_ok(),
            no_foreign_libraries: windows::no_foreign_libraries().is_ok(),
        }
    }
}
