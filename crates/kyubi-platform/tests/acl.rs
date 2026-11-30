// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The owner-only ACL on Windows, and the property the automation discovery
//! file relies on: a file created inside the directory inherits only the
//! directory's entries (testing-and-automation.md, Transport, discovery and
//! the token).

#![cfg(windows)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use kyubi_platform::{AceKind, AclFacts, Trustee, read_acl, set_owner_only};

const OBJECT_INHERIT: u8 = 0x1;
const CONTAINER_INHERIT: u8 = 0x2;
const INHERITED: u8 = 0x10;
const FILE_ALL_ACCESS: u32 = 0x001F_01FF;

fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "kyubi-platform-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    std::fs::create_dir_all(&dir).expect("the scratch directory should be created");
    dir
}

fn trustees(facts: &AclFacts) -> BTreeSet<String> {
    facts
        .aces
        .iter()
        .map(|a| format!("{:?}", a.trustee))
        .collect()
}

fn expected() -> BTreeSet<String> {
    [
        Trustee::CurrentUser,
        Trustee::System,
        Trustee::Administrators,
    ]
    .iter()
    .map(|t| format!("{t:?}"))
    .collect()
}

#[test]
fn owner_only_directory_is_protected_and_files_inside_inherit_only_its_entries() {
    let dir = scratch_dir("acl");
    set_owner_only(&dir).expect("setting the ACL should succeed");

    let facts = read_acl(&dir).expect("the directory's ACL should be readable");
    assert!(facts.dacl_present);
    assert!(facts.protected, "the DACL must not inherit from the parent");
    assert_eq!(facts.aces.len(), 3, "{facts:?}");
    assert_eq!(trustees(&facts), expected());
    for ace in &facts.aces {
        assert_eq!(ace.kind, AceKind::Allow);
        assert_eq!(ace.mask, FILE_ALL_ACCESS);
        assert_eq!(ace.flags, OBJECT_INHERIT | CONTAINER_INHERIT, "{ace:?}");
    }

    let file = dir.join("discovery.json");
    std::fs::write(&file, b"{}").expect("a file should be created inside");
    let facts = read_acl(&file).expect("the file's ACL should be readable");
    assert!(facts.dacl_present);
    assert!(!facts.protected);
    assert_eq!(trustees(&facts), expected(), "{facts:?}");
    for ace in &facts.aces {
        assert_eq!(ace.kind, AceKind::Allow);
        assert_eq!(ace.flags, INHERITED, "{ace:?}");
    }

    std::fs::remove_dir_all(&dir).expect("the scratch directory should be removed");
}
