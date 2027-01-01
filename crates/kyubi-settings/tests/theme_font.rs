// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fonts a theme brings (D1006): which folders are one, and what the
//! user's answer about one is kept under.

use std::path::{Path, PathBuf};

use kyubi_settings::theme::{own_themes, read_font, theme_dirs};

/// A configuration directory with one theme, which goes with the test.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("kyubi-{name}-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&dir);
        let dir = Self(dir);
        dir.put("theme.toml", b"name = \"Mine\"\n");
        dir
    }

    fn put(&self, file: &str, bytes: &[u8]) {
        let path = self.0.join("themes/mine").join(file);
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("created");
        std::fs::write(path, bytes).expect("written");
    }

    fn font(&self, name: &str) -> PathBuf {
        self.0.join("themes/mine/fonts").join(name)
    }

    /// The names of the theme's fonts.
    fn names(&self) -> Vec<String> {
        let themes = own_themes(&self.0).expect("read");
        let own = themes.into_iter().next().expect("a theme");
        own.fonts.into_iter().map(|font| font.name).collect()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _gone = std::fs::remove_dir_all(&self.0);
    }
}

fn digest(folder: &Path) -> String {
    let config = folder.ancestors().nth(4).expect("the settings");
    read_font(folder, config).expect("one font").digest
}

/// A font is a folder of a plain name. A name with a space, as Kyubi's own
/// fonts have, is none, and neither is a file.
#[test]
fn a_font_is_a_folder_of_a_plain_name() {
    let dir = Dir::new("font-names");
    assert_eq!(dir.names(), Vec::<String>::new());
    dir.put("fonts/inter/a.ttf", b"a");
    dir.put("fonts/JetBrains-Mono_2.0/a.ttf", b"a");
    dir.put("fonts/Source Sans 3/a.ttf", b"a");
    dir.put("fonts/.hidden/a.ttf", b"a");
    dir.put("fonts/loose.ttf", b"a");
    assert_eq!(dir.names(), ["JetBrains-Mono_2.0", "inter"]);
}

/// What the answer is kept under goes by the files' bytes: not by their
/// names, nor by what else lies in the folder, and by nothing else of them.
#[test]
fn the_digest_is_of_the_bytes() {
    let dir = Dir::new("font-digest");
    dir.put("fonts/one/a.ttf", b"regular");
    dir.put("fonts/one/b.otf", b"bold");
    dir.put("fonts/two/2.TTF", b"regular");
    dir.put("fonts/two/1.woff2", b"bold");
    dir.put("fonts/two/OFL.txt", b"the licence");
    let one = digest(&dir.font("one"));
    assert_eq!(one, digest(&dir.font("two")));
    // SHA-256 of the two digests, the smaller first, worked out with
    // `hashlib` in Python.
    assert_eq!(
        one,
        "125a537f39d1da515e5dec77c892761786d5298bff30aa0807d96a987543a3e4"
    );
    dir.put("fonts/two/3.woff", b"italic");
    assert_ne!(one, digest(&dir.font("two")));
    // The same bytes in one file are other files.
    dir.put("fonts/three/a.ttf", b"regularbold");
    assert_ne!(one, digest(&dir.font("three")));
}

/// A folder without a font, with too many files or with too large ones isn't
/// read (FT-1).
#[test]
fn a_folder_that_is_no_font_says_so() {
    let dir = Dir::new("font-limits");
    dir.put("fonts/none/OFL.txt", b"the licence");
    read_font(&dir.font("none"), &dir.0).expect_err("no file");
    read_font(&dir.font("nowhere"), &dir.0).expect_err("no folder");
    for n in 0..16 {
        dir.put(&format!("fonts/many/{n}.ttf"), b"a");
    }
    read_font(&dir.font("many"), &dir.0).expect("sixteen files");
    dir.put("fonts/many/16.ttf", b"a");
    read_font(&dir.font("many"), &dir.0).expect_err("seventeen");
    dir.put("fonts/large/a.ttf", b"");
    let large = std::fs::File::create(dir.font("large").join("a.ttf")).expect("made");
    large.set_len(32 * 1024 * 1024 + 1).expect("lengthened");
    read_font(&dir.font("large"), &dir.0).expect_err("more than 32 MiB");
}

/// A link that leads out of the theme brings nothing in.
#[cfg(unix)]
#[test]
fn a_link_out_of_the_theme_is_no_font() {
    let dir = Dir::new("font-links");
    dir.put("fonts/inter/a.ttf", b"a");
    let outside = std::env::temp_dir();
    std::os::unix::fs::symlink(&outside, dir.font("outside")).expect("linked");
    assert_eq!(dir.names(), ["inter"]);
    let file = dir.0.join("secret.ttf");
    std::fs::write(&file, b"not the theme's").expect("written");
    std::os::unix::fs::symlink(&file, dir.font("inter").join("b.ttf")).expect("linked");
    read_font(&dir.font("inter"), &dir.0).expect_err("a file from elsewhere");
}

/// The folders in which a change is one of a theme: a font's own among them,
/// but none that isn't there or no font could be in.
#[test]
fn a_watch_covers_every_folder_of_a_theme() {
    let dir = Dir::new("theme-folders");
    dir.put("fonts/house/a.ttf", b"a");
    dir.put("fonts/.hidden/a.ttf", b"a");
    dir.put("images/sky.png", b"a");
    dir.put("other/note.txt", b"a");
    let of = |inside: &str| dir.0.join("themes").join(inside);
    let mut watched = theme_dirs(&dir.0);
    watched.sort();
    let mut folders = [
        dir.0.join("themes"),
        of("mine"),
        of("mine/fonts"),
        of("mine/fonts/house"),
        of("mine/images"),
    ];
    folders.sort();
    assert_eq!(watched, folders);
}
