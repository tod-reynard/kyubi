// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whether a file is on this computer (D1007). Off Windows a folder `far`
//! stands for another computer, since what is asked of links is the same.

use super::*;

/// The settings of a user, beside a folder that stands for another computer.
/// It goes with the test.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("kyubi-here-{name}-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("far")).expect("created");
        std::fs::create_dir_all(dir.join("config/themes/mine")).expect("created");
        Self(dir.canonicalize().expect("there"))
    }

    fn at(&self, path: &str) -> PathBuf {
        self.0.join(path)
    }

    fn is_far(&self, path: &Path) -> bool {
        path.starts_with(self.at("far"))
    }

    fn leads_away(&self, path: &str) -> bool {
        away_from(&self.at(path), &self.at("config"), &|path| {
            self.is_far(path)
        })
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _gone = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
mod links {
    use std::os::unix::fs::symlink;

    use super::*;

    impl Dir {
        fn link(&self, at: &str, to: &str) {
            let at = self.at(at);
            std::fs::create_dir_all(at.parent().expect("a directory")).expect("created");
            symlink(to, at).expect("a link");
        }
    }

    /// A path that names another computer, or reaches one through a link to
    /// a file, to a folder or to another link, leads away. One that names
    /// nothing, or goes through links that stay, does not.
    #[test]
    fn a_link_is_read_and_not_followed() {
        let dir = Dir::new("links");
        let far = dir.at("far").to_str().expect("a path").to_owned();
        dir.link("home/file.png", &format!("{far}/a.png"));
        dir.link("home/folder", &far);
        dir.link("home/chain", "folder/deeper");
        dir.link("home/up", "../far");
        dir.link("home/near", "real");
        dir.link("home/round", "round");
        std::fs::create_dir_all(dir.at("home/real")).expect("created");
        for away in [
            "far/a.png",
            "home/../far/a.png",
            "home/file.png",
            "home/folder/a.png",
            "home/chain/a.png",
            "home/up/a.png",
            "home/near/../folder/a.png",
            "home/round/a.png",
        ] {
            assert!(dir.leads_away(away), "{away}");
        }
        for here in [
            "home/a.png",
            "home/near/a.png",
            "home/folder/../a.png",
            "nowhere/a.png",
        ] {
            assert!(!dir.leads_away(here), "{here}");
        }
    }

    /// The folder of the themes may itself be on another computer, since the
    /// user put it there, and a theme in it still can't leave it.
    #[test]
    fn the_users_own_folder_of_themes_may_be_a_link() {
        let dir = Dir::new("own");
        std::fs::remove_dir_all(dir.at("config/themes")).expect("removed");
        std::fs::create_dir_all(dir.at("far/themes/mine")).expect("created");
        dir.link("config/themes", "../far/themes");
        dir.link("far/themes/mine/images", "../../other");
        assert!(!dir.leads_away("config/themes/mine/theme.toml"));
        assert!(dir.leads_away("config/themes/mine/images/a.png"));
        assert!(dir.leads_away("config/themes/../../far/a.png"));
    }

    /// A link to another computer anywhere among what Kyubi reads of a theme
    /// is found.
    #[test]
    fn a_theme_with_a_link_away_is_found() {
        for (at, stays) in [
            ("theme.toml", false),
            ("icons", false),
            ("icons/send.svg", false),
            ("images", false),
            ("images/sky.png", false),
            ("fonts", false),
            ("fonts/house", false),
            ("fonts/house/a.ttf", false),
            ("notes/a.txt", true),
        ] {
            let dir = Dir::new("theme");
            let theme = dir.at("config/themes/mine");
            let read = |dir: &Dir| {
                let away =
                    |path: &Path| away_from(path, &dir.at("config"), &|path| dir.is_far(path));
                super::super::stays(&theme, &away)
            };
            assert!(read(&dir), "{at}");
            let far = dir.at("far").to_str().expect("a path").to_owned();
            dir.link(&format!("config/themes/mine/{at}"), &far);
            assert_eq!(read(&dir), stays, "{at}");
        }
    }

    /// Off Windows no path names a computer that the user has not mounted.
    #[test]
    fn nothing_is_refused_here() {
        assert!(!leads_away(
            Path::new("//host/share/a.png"),
            Path::new("/config")
        ));
    }
}

#[cfg(windows)]
mod windows {
    use std::os::windows::fs::symlink_dir;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::schema::FileFormat;
    use crate::theme::{
        NewTheme, SaveError, names_in_themes, own_themes, read_font, read_picture, save_theme,
        theme_dirs,
    };
    use crate::watch::Watcher;

    /// Only a path from the root of a drive is this computer's. Every way to
    /// write a share is refused, and so are devices and relative paths.
    #[test]
    fn a_share_is_known_however_it_is_written() {
        for far in [
            r"\\host\share\a.png",
            "//host/share/a.png",
            r"\/host/share\a.png",
            r"\\host@SSL\DavWWWRoot\a.png",
            r"\\host",
            r"\\?\UNC\host\share\a.png",
            r"\\?\unc\host\share\a.png",
            r"//?/UNC/host/share/a.png",
            r"\\.\UNC\host\share\a.png",
            r"\\.\pipe\a",
            r"\\?\GLOBALROOT\Device\Mup\host\share\a.png",
            r"\??\UNC\host\share\a.png",
            r"\a.png",
            r"C:a.png",
            "a.png",
            "",
        ] {
            assert!(is_far(Path::new(far)), "{far}");
            assert!(leads_away(Path::new(far), Path::new(r"C:\config")), "{far}");
        }
        for here in [
            r"C:\a.png",
            "c:/pictures/a.png",
            r"\\?\C:\a.png",
            r"\\?\Volume{26a21bda-a627-11d7-9931-806e6f6e6963}\a.png",
        ] {
            assert!(!is_far(Path::new(here)), "{here}");
        }
    }

    /// A picture on another computer is refused at once: Windows would look
    /// for the computer for seconds.
    #[test]
    fn a_picture_on_a_share_is_not_asked_for() {
        let dir = Dir::new("share");
        let began = Instant::now();
        let read = read_picture(&Path::new(FAR).join("a.png"), &dir.0);
        assert_eq!(
            read,
            Err("the file is not on a drive of this computer; copy it to one first")
        );
        assert!(began.elapsed() < SOON);
        assert!(dir.leads_away("far/a.png"));
        assert!(!dir.leads_away("a.png"));
        assert!(theme_stays(
            &dir.at("config/themes/mine"),
            &dir.at("config")
        ));
    }

    /// An address that no computer has (RFC 5737): Windows waits for its
    /// answer for seconds.
    const FAR: &str = r"\\192.0.2.1\share";

    /// Longer than anything here takes, and shorter than that wait.
    const SOON: Duration = Duration::from_millis(500);

    impl Dir {
        fn link(&self, at: &str, to: &str) {
            let at = self.at(at);
            std::fs::create_dir_all(at.parent().expect("a directory")).expect("created");
            symlink_dir(to, at).expect("a link, which needs developer mode or an administrator");
        }
    }

    /// A theme with a link to another computer is neither listed nor watched
    /// nor saved to, and none of that asks for the computer.
    #[test]
    fn a_theme_with_a_link_to_a_share_is_left_alone() {
        for at in [
            "",
            "/theme.toml",
            "/icons/send.svg",
            "/images",
            "/images/background.png",
            "/fonts/house",
            "/fonts/house/a.ttf",
        ] {
            let dir = Dir::new("share-link");
            let config = dir.at("config");
            let listed = !at.is_empty() && at != "/theme.toml";
            if at.is_empty() {
                std::fs::remove_dir(dir.at("config/themes/mine")).expect("removed");
            } else if listed {
                std::fs::write(dir.at("config/themes/mine/theme.toml"), "").expect("written");
            }
            let own = || own_themes(&config).expect("listed").len();
            assert_eq!(own(), usize::from(listed), "{at}");
            dir.link(&format!("config/themes/mine{at}"), FAR);

            let began = Instant::now();
            assert_eq!(own(), 0, "{at}");
            let mine = dir.at("config/themes/mine");
            let watched = theme_dirs(&config);
            assert!(!watched.iter().any(|dir| dir.starts_with(&mine)), "{at}");
            assert!(
                read_font(&mine.join("fonts/house"), &config).is_err(),
                "{at}"
            );
            let new = NewTheme {
                name: "Mine",
                extends: None,
                format: FileFormat::Toml,
            };
            let saved = save_theme(&config, "mine", new, &[], &[]);
            assert!(matches!(saved, Err(SaveError::Away(_))), "{at}");
            assert_eq!(names_in_themes(&config), ["mine"], "{at}");
            assert!(began.elapsed() < SOON, "{at}");
        }
    }

    /// What a link names is read as strictly as a path, and a path that
    /// Windows would write otherwise for the opening is refused.
    #[test]
    fn what_could_be_read_two_ways_is_refused() {
        let dir = Dir::new("two-ways");
        dir.link("root", r"\folder");
        dir.link("near", "far");
        assert!(dir.leads_away("root/a.png"));
        assert!(!dir.leads_away("home/a.png"));
        for name in ["a.png.", "a.png ", "folder./a.png", "folder /a.png"] {
            assert!(dir.leads_away(name), "{name}");
            assert!(dir.leads_away(&format!("config/themes/{name}")), "{name}");
        }
    }

    /// A link that appears in a watched folder is heard of without a look at
    /// what it names.
    #[test]
    fn a_new_link_to_a_share_is_heard_of_and_not_followed() {
        let dir = Dir::new("heard");
        let (tell, told) = std::sync::mpsc::channel();
        let _watch = Watcher::new(&[dir.at("config/themes")], move |changed| {
            let _gone = tell.send(changed);
        })
        .expect("watched");
        dir.link("config/themes/other", FAR);
        told.recv_timeout(SOON).expect("heard of");
    }
}
