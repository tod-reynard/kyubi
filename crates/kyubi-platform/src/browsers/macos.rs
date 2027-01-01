// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The browsers of macOS: the applications the system would open an `https`
//! link with. A link is handed over by `open`, which starts the application
//! or gives it to the one that runs.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSBundle, NSString, NSURL};

use super::{Arg, BrowserIcon, Family, FoundBrowser, IconAt, IconFormat, family};

fn path_of(url: &NSURL) -> Option<PathBuf> {
    url.path().map(|path| PathBuf::from(path.to_string()))
}

pub(super) fn registered() -> Vec<FoundBrowser> {
    let workspace = NSWorkspace::sharedWorkspace();
    let Some(link) = NSURL::URLWithString(&NSString::from_str("https://www.example.org/")) else {
        return Vec::new();
    };
    let default = workspace
        .URLForApplicationToOpenURL(&link)
        .and_then(|url| path_of(&url));
    workspace
        .URLsForApplicationsToOpenURL(&link)
        .to_vec()
        .into_iter()
        .filter_map(|url| {
            let path = path_of(&url)?;
            if let Some(tor) = super::tor_browser(&path) {
                return Some(tor);
            }
            let id = NSBundle::bundleWithURL(&url)?
                .bundleIdentifier()?
                .to_string();
            let mut browser = application(&path, id, false)?;
            browser.system = default.as_ref() == Some(&path);
            Some(browser)
        })
        .collect()
}

/// The application at `path`. With an argument for a private window it is
/// started anew, since `open` gives arguments to no application that runs;
/// the browser then hands the link to the one that does.
pub(super) fn application(path: &Path, id: String, tor: bool) -> Option<FoundBrowser> {
    let name = path.file_stem()?.to_str()?.to_owned();
    let family = if tor {
        Family::Tor
    } else {
        family(&[&id, &name.replace(' ', "-")])
    };
    let inside = path.join("Contents/MacOS");
    let own = NSBundle::bundleWithPath(&NSString::from_str(path.to_str()?))
        .and_then(|bundle| bundle.executablePath())
        .map(|p| PathBuf::from(p.to_string()))
        .filter(|p| p.starts_with(&inside));
    let (program, args) = match (family, own) {
        (Family::Flag(_), Some(own)) => (own, vec![Arg::Private, Arg::Address]),
        _ => (
            PathBuf::from("/usr/bin/open"),
            vec![
                Arg::Text("-a".into()),
                Arg::Text(OsString::from(path)),
                Arg::Address,
            ],
        ),
    };
    path.is_dir().then(|| FoundBrowser {
        id,
        name,
        system: false,
        program,
        args,
        family,
        icon: Some(IconAt::Application(path.to_owned())),
    })
}

pub(super) fn icon_of(path: &Path) -> Option<BrowserIcon> {
    let workspace = NSWorkspace::sharedWorkspace();
    let icon = workspace.iconForFile(&NSString::from_str(path.to_str()?));
    let bytes = icon.TIFFRepresentation()?.to_vec();
    Some(BrowserIcon::Encoded {
        format: IconFormat::Tiff,
        bytes,
    })
}

pub(super) fn tor_places() -> Vec<PathBuf> {
    let home = std::env::home_dir().map(|home| home.join("Applications"));
    [Some(PathBuf::from("/Applications")), home]
        .into_iter()
        .flatten()
        .map(|folder| folder.join("Tor Browser.app"))
        .collect()
}
