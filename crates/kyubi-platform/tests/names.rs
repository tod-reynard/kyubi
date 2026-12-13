// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The machine's host name and the OS user name, as the device rename's
//! check reads them (TODO.md, "The device rename: what is left"). The
//! names are the machine's, so the tests check their shape and never print
//! them: no assertion message holds a name.

/// What every name read must look like: not empty, no NUL, no line break
/// and no white space at either end.
fn well_formed(name: &str) -> bool {
    !name.is_empty() && !name.contains(['\0', '\n', '\r']) && name.trim() == name
}

/// The host name reads, and is one plain line.
#[test]
fn the_host_name_reads() {
    let name = kyubi_platform::host_name();
    assert!(name.is_ok(), "the host name could not be read");
    assert!(
        name.is_ok_and(|n| well_formed(&n)),
        "the host name is not one plain line"
    );
}

/// The OS user name reads, is one plain line, and is the same on a second
/// read.
#[test]
fn the_user_name_reads() {
    let first = kyubi_platform::user_name().ok();
    let second = kyubi_platform::user_name().ok();
    assert!(first.is_some(), "the user name could not be read");
    assert!(
        first.as_deref().is_some_and(well_formed),
        "the user name is not one plain line"
    );
    assert!(first == second, "two reads of the user name differ");
}
