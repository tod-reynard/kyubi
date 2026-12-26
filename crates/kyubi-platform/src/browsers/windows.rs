// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The browsers of Windows, from the registry
//! ([Registering an Application to a URI Scheme and the Start menu's clients](https://learn.microsoft.com/en-us/windows/win32/shell/start-menu-reg)):
//! each has a key of its own under `Software\Clients\StartMenuInternet`, the
//! user's or the computer's.

use std::path::PathBuf;

use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE};

use super::{Arg, FoundBrowser, IconAt, family, is_program, tor_browser_of, unpacked_in};

const CLIENTS: &str = r"Software\Clients\StartMenuInternet";
const CHOICE: &str =
    r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice";

/// The program of a command line: what its quotes hold, or everything up to
/// the `.exe`.
fn program(command: &str) -> Option<PathBuf> {
    let command = command.trim();
    if let Some(rest) = command.strip_prefix('"') {
        return rest.split_once('"').map(|(path, _)| path.into());
    }
    let end = command.to_ascii_lowercase().find(".exe")? + ".exe".len();
    command.get(..end).map(PathBuf::from)
}

/// The program a registered command line starts, where there is one. A batch
/// file is none: the system has a shell read its arguments, the address
/// among them.
fn started_by(command: &str) -> Option<PathBuf> {
    program(command).filter(|program| is_program(program))
}

/// The file and the number of a `DefaultIcon`.
fn icon(value: &str) -> IconAt {
    let (path, number) = match value.rsplit_once(',') {
        Some((path, number)) => (path, number.trim().parse().unwrap_or(0)),
        None => (value, 0),
    };
    IconAt::Resource(path.trim().trim_matches('"').into(), number)
}

pub(super) fn registered() -> Vec<FoundBrowser> {
    let choice = CURRENT_USER
        .open(CHOICE)
        .and_then(|key| key.get_string("ProgId"))
        .ok();
    let mut found: Vec<FoundBrowser> = Vec::new();
    for root in [CURRENT_USER, LOCAL_MACHINE] {
        let Ok(clients) = root.open(CLIENTS) else {
            continue;
        };
        let Ok(names) = clients.keys() else {
            continue;
        };
        for id in names {
            if found.iter().all(|browser| browser.id != id)
                && let Ok(client) = clients.open(&id)
                && let Some(browser) = browser(id, &client, choice.as_deref())
            {
                found.push(browser);
            }
        }
    }
    found
}

fn browser(id: String, client: &Key, choice: Option<&str>) -> Option<FoundBrowser> {
    let of = |path: &str, name: &str| client.open(path).and_then(|key| key.get_string(name));
    let program = started_by(&of(r"shell\open\command", "").ok()?)?;
    // Internet Explorer's entry is still there and starts Edge.
    let stem = program.file_stem()?.to_str()?.to_owned();
    if stem.eq_ignore_ascii_case("iexplore") {
        return None;
    }
    let name = client
        .get_string("")
        .ok()
        .filter(|name| !name.is_empty() && !name.starts_with('@'))
        .unwrap_or_else(|| id.clone());
    let handler = of(r"Capabilities\URLAssociations", "https").ok();
    let system = handler.is_some() && handler.as_deref() == choice;
    // Tor Browser leaves no entry, but a copy of it could.
    if let Some(tor) = tor_browser_of(&program) {
        return Some(FoundBrowser { system, ..tor });
    }
    Some(FoundBrowser {
        name,
        system,
        args: vec![Arg::Private, Arg::Address],
        family: family(&[&stem, &id]),
        icon: Some(
            of("DefaultIcon", "")
                .map_or_else(|_| IconAt::Resource(program.clone(), 0), |v| icon(&v)),
        ),
        id,
        program,
    })
}

/// Where Tor Browser's installer offers to put it, and where people move it.
pub(super) fn tor_places() -> Vec<PathBuf> {
    let folder = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let mut parents = Vec::new();
    for desk in ["OneDrive", "USERPROFILE"] {
        parents.extend(folder(desk).map(|f| f.join("Desktop")));
    }
    if let Some(home) = folder("USERPROFILE") {
        parents.push(home.join("Downloads"));
        parents.push(home);
    }
    if let Some(local) = folder("LOCALAPPDATA") {
        parents.push(local.join("Programs"));
        parents.push(local);
    }
    parents.extend(folder("ProgramFiles"));
    parents.extend(folder("ProgramFiles(x86)"));
    parents.push(r"C:\".into());
    unpacked_in(parents)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_read_from_its_command_line() {
        for (command, expected) in [
            (r#""C:\A b\web.exe" -x"#, Some(r"C:\A b\web.exe")),
            (r"C:\A b\web.exe", Some(r"C:\A b\web.exe")),
            (r"C:\A b\WEB.EXE -x", Some(r"C:\A b\WEB.EXE")),
            (r#""C:\open"#, None),
            ("web", None),
        ] {
            assert_eq!(program(command), expected.map(PathBuf::from), "{command}");
        }
    }

    /// An address goes to no batch file, whose arguments a shell reads.
    #[test]
    fn only_a_program_is_started() {
        let folder = std::env::temp_dir().join(format!("kyubi-programs-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let at = |name: &str| {
            let path = folder.join(name);
            std::fs::write(&path, "").unwrap();
            started_by(&format!("\"{}\" -x", path.display())).is_some()
        };
        let seen = ["web.exe", "web.bat", "web.cmd", "web"].map(at);
        let gone = started_by(&format!("\"{}\"", folder.join("gone.exe").display()));
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(seen, [true, false, false, false]);
        assert_eq!(gone, None);
    }

    #[test]
    fn an_icon_has_a_number() {
        assert_eq!(
            icon(r"C:\web.exe,-3"),
            IconAt::Resource(r"C:\web.exe".into(), -3)
        );
        assert_eq!(
            icon(r"C:\web.exe"),
            IconAt::Resource(r"C:\web.exe".into(), 0)
        );
    }
}
