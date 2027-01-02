// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The picture behind the window as a theme has it (D1004): a theme names
//! only files of its own, and saving one takes a copy that tells nothing of
//! where the picture came from.

use std::path::{Path, PathBuf};

use kyubi_settings::schema::FileFormat;
use kyubi_settings::theme::{
    Change, MAX_PICTURE_BYTES, NO_PICTURE, NewTheme, PICTURE, SaveError, own_themes, read_picture,
    save_theme,
};
use serde_json::json;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nand the rest";
const JPEG: &[u8] = b"\xff\xd8\xffand the rest";
const WEBP: &[u8] = b"RIFF\x04\x00\x00\x00WEBPand the rest";

/// An empty directory that goes with the test.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("kyubi-{name}-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("created");
        Self(dir)
    }

    fn put(&self, file: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(file).components().collect::<PathBuf>();
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("created");
        std::fs::write(&path, bytes).expect("written");
        path
    }

    /// The picture of the one theme there is, and what is wrong with it.
    fn picture(&self) -> (Option<String>, Option<String>) {
        let themes = own_themes(&self.0).expect("read");
        let own = themes.first().expect("a theme");
        let theme = own.read.theme.as_ref().expect("it is read");
        let value = theme.settings.get(PICTURE);
        let value = value.map(|value| value.as_str().expect("a text").to_owned());
        (value, own.picture_mistake.clone())
    }

    /// Saves `path` as the picture of the theme.
    fn save(&self, path: &str) -> Result<(), SaveError> {
        let new = NewTheme {
            name: "Mine",
            extends: None,
            format: FileFormat::Toml,
        };
        let change = [Change::Setting(PICTURE, Some(json!(path)))];
        save_theme(&self.0, "mine", new, &change, &[]).map(|_| ())
    }

    fn images(&self) -> Vec<String> {
        let files = std::fs::read_dir(self.0.join("themes/mine/images")).expect("a directory");
        let mut names: Vec<String> = files
            .map(|file| file.expect("a file").file_name().to_string_lossy().into())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

fn text(path: &Path) -> String {
    path.to_str().expect("a path as text").to_owned()
}

/// A theme may come from a stranger: it can name a file of its own images
/// folder and no other on the computer.
#[test]
fn a_theme_names_only_its_own_pictures() {
    let dir = Dir::new("picture-names");
    let outside = dir.put("outside.png", PNG);
    let own = dir.put("themes/mine/images/sky.png", PNG);
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, dir.0.join("themes/mine/images/link.png"))
        .expect("a link");
    let named = |name: &str| {
        let file = format!("name = \"Mine\"\n[window]\npicture = {}\n", json!(name));
        dir.put("themes/mine/theme.toml", file.as_bytes());
        dir.picture()
    };
    assert_eq!(named("sky.png"), (Some(text(&own)), None));
    assert_eq!(named(NO_PICTURE), (Some(NO_PICTURE.to_owned()), None));
    for bad in [
        "gone.png",
        "../sky.png",
        "images/sky.png",
        "..",
        ".sky.png",
        "C:sky.png",
        "\\\\host\\share\\sky.png",
        #[cfg(unix)]
        "link.png",
        &text(&outside),
        &text(&own),
    ] {
        let (value, said) = named(bad);
        assert_eq!(value, None, "{bad}");
        let said = said.expect(bad);
        assert!(said.starts_with("window.picture: "), "{said}");
    }
}

/// Saving copies the picture under a name of Kyubi's own, once: a copy of
/// another kind that nothing names any more goes.
#[test]
fn saving_a_theme_takes_the_picture_along() {
    let dir = Dir::new("picture-saved");
    let saved = |name: &str, bytes: &[u8]| {
        dir.save(&text(&dir.put(name, bytes))).expect("saved");
        let shown = dir.picture().0.expect("a picture");
        assert_eq!(std::fs::read(&shown).expect("read"), bytes);
        let file = std::fs::read_to_string(dir.0.join("themes/mine/theme.toml")).expect("read");
        assert!(
            !file.contains("holiday") && !file.contains("album"),
            "{file}"
        );
        dir.images()
    };
    assert_eq!(saved("album/holiday.png", PNG), ["background.png"]);
    assert_eq!(saved("album/holiday.png", JPEG), ["background.jpg"]);
    assert_eq!(saved("album/holiday", WEBP), ["background.webp"]);
    // Its own picture stays where it is.
    let own = dir.picture().0.expect("a picture");
    dir.save(&own).expect("saved");
    assert_eq!(dir.images(), ["background.webp"]);
    dir.save(NO_PICTURE).expect("saved");
    assert_eq!(dir.picture(), (Some(NO_PICTURE.to_owned()), None));
}

/// What is no picture by its first bytes is not copied, and a file is read
/// up to a limit.
#[test]
fn a_file_that_is_no_picture_is_refused() {
    let dir = Dir::new("picture-refused");
    let page = dir.put("page.png", b"<svg/>");
    let large = dir.put("large.png", PNG);
    let file = std::fs::File::options().write(true).open(&large);
    file.and_then(|file| file.set_len(MAX_PICTURE_BYTES + 1))
        .expect("made larger");
    for bad in [
        text(&page),
        text(&large),
        text(&dir.0),
        text(&dir.0.join("gone.png")),
        "holiday.png".to_owned(),
    ] {
        assert!(
            matches!(dir.save(&bad), Err(SaveError::Picture(_))),
            "{bad}"
        );
    }
    assert!(!dir.0.join("themes/mine/theme.toml").exists());
    assert_eq!(
        read_picture(&large, &dir.0),
        Err("the file is larger than 32 MiB")
    );
}
