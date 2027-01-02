// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The files built into the program: the interface typefaces and the
//! icons. Nothing is read from disk or fetched
//! ([design-language.md](../../docs/design-language.md)).
//!
//! The typefaces are Source Sans 3 and Source Code Pro, unmodified from
//! their upstream releases (OFL-1.1; docs/dependencies.md, Bundled fonts),
//! and the four emoji faces `appearance.icons.emoji` may choose (D133, D212):
//! Twemoji (CC-BY-4.0) and Noto (OFL-1.1), built as COLRv0 fonts from their
//! projects' SVGs by `scripts/build-twemoji-font.sh` and
//! `scripts/build-noto-font.sh`, and OpenMoji's (CC-BY-SA-4.0) and
//! Blobmoji2's (OFL-1.1) own COLRv0 fonts, all fitted by
//! `scripts/fit-emoji-font.py` (D211).
//! A last face of kyubi's own draws nothing and keeps a custom emoji's place
//! in a line (D510).
//! The icons are Lucide's (D210; ISC, some MIT; docs/dependencies.md,
//! Bundled icons), beside kyubi's own mark. They are drawn as masks in the
//! colour the view gives them.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::sync::{PoisonError, RwLock};

use gpui::{App, AssetSource, SharedString, Styled, Svg, rems, svg};
use kyubi_matrix::log_events;
use kyubi_settings::groups::IconStroke;
use kyubi_settings::theme::ThemeIcon;

/// The family name of the bundled sans-serif face.
pub const SANS: &str = "Source Sans 3";
/// The family name of the bundled monospace face, the default font of code
/// and of Matrix identifiers (D123, D1009): it tells look-alike characters
/// apart and gives every character one width, which `tests::the_monospace_face_tells_look_alike_characters_apart` checks.
pub const MONO: &str = "Source Code Pro";
/// The family name of the bundled Twemoji face (D133).
pub const TWEMOJI: &str = "Twemoji";
/// The family name of the bundled OpenMoji face (D133).
pub const OPENMOJI: &str = "OpenMoji";
/// The family name of the bundled Noto emoji face (D212): not Google's own
/// name for it, which is the system's face on Linux.
pub const NOTO: &str = "Kyubi Noto Emoji";
/// The family name of the bundled Blobmoji2 face (D212).
pub const BLOBMOJI: &str = "Blobmoji2";

/// The family name of the face that keeps a custom emoji's place in a line
/// (D510), built by `scripts/build-blank-font.py`: it draws nothing.
pub const BLANK: &str = "Kyubi Blank";

/// The emoji faces' files: Twemoji and OpenMoji (D133), then Noto and
/// Blobmoji2 (D212).
const EMOJI_FACES: [&[u8]; 4] = [
    include_bytes!("../assets/fonts/Twemoji.ttf"),
    include_bytes!("../assets/fonts/OpenMoji.ttf"),
    include_bytes!("../assets/fonts/KyubiNotoEmoji.ttf"),
    include_bytes!("../assets/fonts/Blobmoji2.ttf"),
];

/// The monospace face's files, regular and semibold.
const MONO_FACES: [&[u8]; 2] = [
    include_bytes!("../assets/fonts/SourceCodePro-Regular.ttf"),
    include_bytes!("../assets/fonts/SourceCodePro-Semibold.ttf"),
];

/// The family names kyubi asks the text system for, each a bundled face.
/// Each must resolve under this name on every system; DirectWrite reads a
/// style that is not a weight, width or slope into the family (B93), which
/// the `kyubi` crate's `faces` test checks on Windows.
pub const FAMILIES: [&str; 7] = [SANS, MONO, TWEMOJI, OPENMOJI, NOTO, BLOBMOJI, BLANK];
/// The family names of the bundled emoji faces, in the order of their files.
pub const EMOJI_FAMILIES: [&str; 4] = [TWEMOJI, OPENMOJI, NOTO, BLOBMOJI];

/// The bundled faces.
pub const FONTS: [&[u8]; 12] = [
    include_bytes!("../assets/fonts/SourceSans3-Regular.ttf"),
    include_bytes!("../assets/fonts/SourceSans3-It.ttf"),
    include_bytes!("../assets/fonts/SourceSans3-Semibold.ttf"),
    include_bytes!("../assets/fonts/SourceSans3-SemiboldIt.ttf"),
    include_bytes!("../assets/fonts/SourceSans3-Bold.ttf"),
    MONO_FACES[0],
    MONO_FACES[1],
    EMOJI_FACES[0],
    EMOJI_FACES[1],
    EMOJI_FACES[2],
    EMOJI_FACES[3],
    include_bytes!("../assets/fonts/KyubiBlank.ttf"),
];

/// Declares the icons: a variant, and the file it is drawn from, in
/// `assets/icons`. A file in `lucide/` is Lucide's own, unmodified and under
/// Lucide's name for it.
macro_rules! icons {
    ($($(#[$doc:meta])* $name:ident => $file:literal,)*) => {
        /// An icon kyubi draws.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Icon {
            $($(#[$doc])* $name,)*
        }

        impl Icon {
            /// Every icon.
            const ALL: &'static [Self] = &[$(Self::$name,)*];

            /// The asset path GPUI asks [`Assets`] for.
            pub const fn path(self) -> &'static str {
                match self {
                    $(Self::$name => concat!("kyubi/", $file, ".svg"),)*
                }
            }
        }

        /// The icon files, by asset path.
        const ICONS: &[(&str, &[u8])] = &[
            $((
                concat!("kyubi/", $file, ".svg"),
                include_bytes!(concat!("../assets/icons/", $file, ".svg")),
            ),)*
        ];
    };
}

icons! {
    /// The kamon mark: the nine-tails monochrome mark
    /// (`docs/design/brand/kyubi-icon-mono.svg`).
    Kamon => "kamon",
    /// A bell: a reply notifies the person it answers.
    Bell => "lucide/bell",
    /// A bell struck through: notifications are held back.
    BellOff => "lucide/bell-off",
    /// A ringing bell: every message notifies (D507).
    BellRing => "lucide/bell-ring",
    /// A magnifier.
    Search => "lucide/search",
    /// A closed padlock: encrypted.
    Lock => "lucide/lock",
    /// An open padlock: not encrypted.
    Unlock => "lucide/lock-open",
    /// A plain shield.
    Shield => "lucide/shield",
    /// A shield with a check mark.
    ShieldCheck => "lucide/shield-check",
    /// A shield with an exclamation mark and, at its corner, room for the key
    /// below, which is drawn over it in its own colour (D1430).
    ShieldWithKey => "shield-with-key",
    /// The key at the corner of the shield above.
    KeyOfShield => "key-of-shield",
    /// A shield with an exclamation mark.
    ShieldWarning => "lucide/shield-alert",
    /// Several people: the member sidebar.
    Members => "lucide/users",
    /// An envelope: people who are invited.
    Invited => "lucide/mail",
    /// A raised hand: people who ask to join (D740).
    Asking => "lucide/hand",
    /// An arrow out of a door: people who left.
    Left => "lucide/log-out",
    /// A circle struck through: people who are banned.
    Banned => "lucide/ban",
    /// A frame divided left and right.
    SplitRight => "lucide/columns-2",
    /// A frame divided top and bottom.
    SplitDown => "lucide/rows-2",
    /// The left dock.
    Sidebar => "lucide/panel-left",
    /// The bottom dock.
    BottomPanel => "lucide/panel-bottom",
    /// Two speech bubbles: a thread.
    Thread => "lucide/messages-square",
    /// An arrow back to the left: reply.
    Reply => "lucide/reply",
    /// A smiling face with a plus sign: react.
    React => "lucide/face-slightly-smiling-plus",
    /// A square with a peeling corner and a face: stickers.
    Sticker => "lucide/sticker",
    /// Two angle brackets and a slash: the source.
    Source => "lucide/code-xml",
    /// A pin: pinned messages.
    Pin => "lucide/pin",
    /// A pin struck through: take a message's pin off.
    Unpin => "lucide/pin-off",
    Newest => "lucide/arrow-down",
    /// An arrow up: to the first unread message (D520).
    Unread => "lucide/arrow-up",
    /// An at sign: to the next mention (D521).
    Mention => "lucide/at-sign",
    /// An anchor: keep a preview's tab open.
    Keep => "lucide/anchor",
    /// A key: a row decrypted with another account's keys (D46, D138).
    Key => "lucide/key-round",
    /// A loudspeaker with waves: the sound is on.
    SoundOn => "lucide/volume-2",
    /// A loudspeaker with a cross: the sound is off.
    SoundOff => "lucide/volume-x",
    /// An eye: a room the account only reads (D350).
    Eye => "lucide/eye",
    /// An eye struck through: hide what is shown (D591).
    EyeOff => "lucide/eye-off",
    /// A pencil: an edited message (D138).
    Pencil => "lucide/pencil",
    /// A clock face: a message being sent (D138).
    Clock => "lucide/clock",
    /// A clock with an arrow that turns back: a message that arrived late
    /// (D701).
    Late => "lucide/history",
    /// A gear: the settings.
    Settings => "lucide/settings",
    /// A sun: the light look.
    Sun => "lucide/sun",
    /// A moon: the dark look.
    Moon => "lucide/moon",
    /// A disc half filled: high contrast.
    Contrast => "lucide/contrast",
    /// A pipette: point at a colour.
    Pipette => "lucide/pipette",
    /// A check mark: a ticked box.
    Check => "lucide/check",
    /// An arrow that turns back: put a setting back.
    Reset => "lucide/undo-2",
    /// Two arrows in a circle: ask for it again.
    Refresh => "lucide/refresh-cw",
    /// A flag: report.
    Report => "lucide/flag",
    /// A tray: the inbox (D430).
    Inbox => "lucide/inbox",
    /// A list with check marks: the background tasks.
    Tasks => "lucide/list-checks",
    /// Two bars: pause.
    Pause => "lucide/pause",
    /// A triangle to the right: go on.
    Play => "lucide/play",
    /// A scroll with lines on it: the log.
    Log => "lucide/scroll-text",
    /// A crosshair: reveal the focused room.
    Crosshair => "lucide/locate-fixed",
    /// A plus sign.
    Plus => "lucide/plus",
    /// An arrow down beside lines that get shorter: the order of a list.
    Sort => "lucide/arrow-down-wide-narrow",
    /// Lines close together: one line for each room.
    RowsCompact => "lucide/list",
    /// Two pictures, each beside two lines: a room's latest message under
    /// its name.
    RowsPreview => "lucide/layout-list",
    /// Unfolded.
    ChevronDown => "lucide/chevron-down",
    /// Toward the top: move up in a list.
    ChevronUp => "lucide/chevron-up",
    /// Folded.
    ChevronRight => "lucide/chevron-right",
    /// The one before.
    ChevronLeft => "lucide/chevron-left",
    /// An arrow to the left: back to where one was.
    Back => "lucide/arrow-left",
    /// An arrow to the right: forward again.
    Forward => "lucide/arrow-right",
    /// A minus sign.
    Minus => "lucide/minus",
    /// An arrow down into a tray: save a file.
    Download => "lucide/download",
    /// A disk: save over what was kept.
    Save => "lucide/save",
    /// A waste bin: delete.
    Trash => "lucide/trash-2",
    /// A sheet with a folded corner: a file.
    File => "lucide/file",
    /// A paper clip.
    Attach => "lucide/paperclip",
    /// Bars of unequal length: a poll.
    Poll => "lucide/chart-bar-decreasing",
    /// Two columns of dots: the handle a row is dragged by.
    Grip => "lucide/grip-vertical",
    /// A paper plane: send.
    Send => "lucide/send-horizontal",
    /// A house: the rooms outside any space.
    Home => "lucide/house",
    /// A speech bubble: a direct chat.
    Chat => "lucide/message-circle",
    /// A panel with an arrow out of it: show names.
    Expand => "lucide/panel-left-open",
    /// A panel with an arrow into it: show icons only.
    Collapse => "lucide/panel-left-close",
    /// Two sheets, one over the other: copy.
    Copy => "lucide/copy",
    /// The letter i in a circle: what a room is.
    Info => "lucide/info",
    /// A globe: a room that is not encrypted.
    Globe => "lucide/globe",
    /// A warning triangle.
    Warning => "lucide/triangle-alert",
    /// Three dots in a row: what there is no room for.
    More => "lucide/ellipsis",
    /// A cross.
    Close => "lucide/x",
    /// Minimize the window.
    Minimize => "lucide/minus",
    /// Maximize the window.
    Maximize => "lucide/square",
    /// Restore the window's size.
    Restore => "lucide/copy",
}

impl Icon {
    /// The name of its file, by which a theme brings one of its own.
    fn name(self) -> &'static str {
        let path = self.path();
        let file = path.rsplit_once('/').map_or(path, |(_, file)| file);
        file.trim_end_matches(".svg")
    }

    /// Whether it is Kyubi's own in every theme: its mark, and what says
    /// that something is encrypted, verified or neither (D885).
    const fn is_kept(self) -> bool {
        matches!(
            self,
            Self::Kamon
                | Self::Lock
                | Self::Unlock
                | Self::Shield
                | Self::ShieldCheck
                | Self::ShieldWarning
                | Self::ShieldWithKey
                | Self::KeyOfShield
                | Self::Key
        )
    }

    /// The icons a theme can bring, by their names.
    pub(crate) fn themed() -> impl Iterator<Item = (&'static str, Self)> {
        Self::ALL
            .iter()
            .filter(|icon| !icon.is_kept())
            .map(|icon| (icon.name(), *icon))
    }

    /// Whether `name` is an icon that no theme can bring.
    pub(crate) fn keeps(name: &str) -> bool {
        Self::ALL.iter().any(|i| i.is_kept() && i.name() == name)
    }
}

/// The icons gpui-component's title bar asks for by its own paths
/// (gpui-component 1.0.0, `title_bar.rs`), answered with kyubi's.
const COMPONENT_ICONS: [(&str, Icon); 4] = [
    ("icons/window-minimize.svg", Icon::Minimize),
    ("icons/window-maximize.svg", Icon::Maximize),
    ("icons/window-restore.svg", Icon::Restore),
    ("icons/window-close.svg", Icon::Close),
];

/// The stroke Lucide's files are drawn with, on their grid of 24 units.
const LUCIDE_STROKE: &str = "stroke-width=\"2\"";

/// The stroke kyubi draws them with unless `appearance.icons.stroke` says
/// otherwise, in percent of Lucide's (D600, D601): Lucide's own. The
/// setting's default, which a test compares.
const DEFAULT_STROKE: u32 = 100;

thread_local! {
    /// `appearance.icons.stroke`, in percent, as last recorded. Icons are
    /// drawn in many places that have no window at hand, so one value serves
    /// them all, on the one thread that draws.
    static ICON_STROKE: Cell<u32> = const { Cell::new(DEFAULT_STROKE) };
}

/// Records `appearance.icons.stroke`, which the next frame draws with.
pub(crate) fn set_icon_stroke(stroke: IconStroke) {
    ICON_STROKE.set(stroke.get());
}

/// The theme's icons, by the paths GPUI asks for them with.
static THEME_ICONS: RwLock<BTreeMap<SharedString, ThemeIcon>> = RwLock::new(BTreeMap::new());

thread_local! {
    /// The path of the theme's icon in the place of a bundled one's.
    static THEME_PATHS: RefCell<HashMap<&'static str, SharedString>> = RefCell::default();
}

/// Draws the theme's `icons` in the place of the bundled ones from the next
/// frame on.
pub(crate) fn set_theme_icons(icons: &[(Icon, &ThemeIcon)]) {
    let mut files = BTreeMap::new();
    let mut paths = HashMap::new();
    for (icon, theirs) in icons {
        // GPUI keeps a drawn icon by its path, so another file has another.
        let mut hasher = DefaultHasher::new();
        theirs.svg(100).hash(&mut hasher);
        let path: SharedString = format!("theme/{}-{:x}.svg", icon.name(), hasher.finish()).into();
        files.insert(path.clone(), (*theirs).clone());
        paths.insert(icon.path(), path);
    }
    *THEME_ICONS.write().unwrap_or_else(PoisonError::into_inner) = files;
    THEME_PATHS.set(paths);
}

/// The asset path of `icon` in the thickness last recorded. GPUI keeps a
/// drawn icon by its path and size and asks for its file once, so the
/// thickness is part of the path: `kyubi/lucide/pin.svg#100`.
pub(crate) fn icon_path(icon: Icon) -> SharedString {
    let stroke = ICON_STROKE.get();
    let themed = THEME_PATHS.with_borrow(|paths| paths.get(icon.path()).cloned());
    let path = themed.unwrap_or_else(|| icon.path().into());
    format!("{path}#{stroke}").into()
}

/// An icon's `file` as GPUI is given it: one whose lines are as thick as
/// Lucide's with them `stroke` percent as thick, any other as it is.
fn drawn(file: &'static [u8], stroke: u32) -> Cow<'static, [u8]> {
    match str::from_utf8(file) {
        Ok(svg) if svg.contains(LUCIDE_STROKE) => {
            // Lucide's stroke is 2, so a percent of it is two hundredths.
            let width = format!("stroke-width=\"{}.{:02}\"", stroke / 50, stroke % 50 * 2);
            Cow::Owned(svg.replacen(LUCIDE_STROKE, &width, 1).into_bytes())
        }
        _ => Cow::Borrowed(file),
    }
}

/// `icon`, `size` pixels wide and high at the default text size, in the
/// text colour given to it with `text_color`.
pub fn icon(icon: Icon, size: f32) -> Svg {
    svg()
        .path(icon_path(icon))
        .size(rems(size / 16.))
        .flex_shrink_0()
}

/// The bundled icons, as GPUI loads them, by the paths `icon_path` makes.
/// A path without a thickness gives the usual one, and an unknown path has
/// no asset.
#[derive(Clone, Copy, Debug)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        let path = COMPONENT_ICONS
            .iter()
            .find(|(theirs, _)| *theirs == path)
            .map_or(path, |(_, ours)| ours.path());
        // `icon_path` puts the thickness behind the file's name.
        let (path, stroke) = path
            .rsplit_once('#')
            .and_then(|(path, stroke)| Some((path, stroke.parse().ok()?)))
            .unwrap_or((path, DEFAULT_STROKE));
        if path.starts_with("theme/") {
            let icons = THEME_ICONS.read().unwrap_or_else(PoisonError::into_inner);
            let icon = icons.get(path).map(|icon| icon.svg(stroke).into_bytes());
            return Ok(icon.map(Cow::Owned));
        }
        Ok(ICONS
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, file)| drawn(file, stroke)))
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| SharedString::from(*name))
            .collect())
    }
}

/// Registers the bundled typefaces. Without them the platform's default
/// faces are drawn, so a failure is reported and is not fatal.
pub(crate) fn add_fonts(cx: &App) {
    let fonts = FONTS.iter().map(|bytes| Cow::Borrowed(*bytes)).collect();
    if cx.text_system().add_fonts(fonts).is_err() {
        tracing::warn!(
            name: log_events::UI_FONTS_NOT_LOADED,
            count = FONTS.len()
        );
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{
        Assets, COMPONENT_ICONS, DEFAULT_STROKE, EMOJI_FACES, EMOJI_FAMILIES, ICONS, Icon,
        IconStroke, LUCIDE_STROKE, MONO_FACES, drawn, icon_path, set_icon_stroke,
    };
    use gpui::AssetSource as _;
    use skrifa::Tag;
    use skrifa::outline::{DrawSettings, OutlinePen};
    use skrifa::prelude::{FontRef, LocationRef, MetadataProvider as _, Size};
    use skrifa::string::StringId;

    /// The characters a look-alike Matrix ID swaps for one another, each
    /// set of which the monospace face must draw as glyphs of their own
    /// (D123). Pairs of letters for one, such as `rn` for `m` and `vv` for
    /// `w`, show as a change of length in a face of one width.
    const CONFUSABLE: [&str; 4] = ["0Oo", "1lI|", "5S", "2Z"];

    /// A glyph's outline as the commands that draw it, each a tag and the
    /// bits of its coordinates, so two outlines compare exactly.
    #[derive(Debug, Default, PartialEq, Eq)]
    struct Outline(Vec<u32>);

    impl Outline {
        fn push(&mut self, tag: u8, at: &[f32]) {
            self.0.push(u32::from(tag));
            self.0.extend(at.iter().map(|v| v.to_bits()));
        }
    }

    impl OutlinePen for Outline {
        fn move_to(&mut self, x: f32, y: f32) {
            self.push(b'M', &[x, y]);
        }

        fn line_to(&mut self, x: f32, y: f32) {
            self.push(b'L', &[x, y]);
        }

        fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
            self.push(b'Q', &[cx0, cy0, x, y]);
        }

        fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
            self.push(b'C', &[cx0, cy0, cx1, cy1, x, y]);
        }

        fn close(&mut self) {
            self.push(b'Z', &[]);
        }
    }

    /// D123: each file of the bundled monospace face says it is monospaced
    /// and gives every printable ASCII character, all that a user ID or a
    /// server name holds, one advance; and it draws each character of a
    /// set of look-alikes as a glyph of its own with an outline of its own.
    /// A face that fails is reported, never let through by a weaker check.
    #[test]
    fn the_monospace_face_tells_look_alike_characters_apart() {
        for (at, bytes) in MONO_FACES.iter().enumerate() {
            let face = FontRef::new(bytes).expect("the face parses");
            let (size, location) = (Size::unscaled(), LocationRef::default());
            assert!(
                face.metrics(size, location).is_monospace,
                "face {at} says it is monospaced"
            );
            let (charmap, metrics) = (face.charmap(), face.glyph_metrics(size, location));
            let outlines = face.outline_glyphs();
            // Advances in font units, compared by their bits.
            let advances: BTreeSet<u32> = (' '..='~')
                .map(|c| {
                    let glyph = charmap.map(c).expect("every ASCII character is drawn");
                    metrics.advance_width(glyph).expect("an advance").to_bits()
                })
                .collect();
            assert_eq!(advances.len(), 1, "face {at} has advances {advances:?}");
            for set in CONFUSABLE {
                let drawn: Vec<_> = set
                    .chars()
                    .map(|c| {
                        let glyph = charmap.map(c).expect("a confusable is drawn");
                        let mut outline = Outline::default();
                        outlines
                            .get(glyph)
                            .expect("an outline")
                            .draw(DrawSettings::unhinted(size, location), &mut outline)
                            .expect("the outline draws");
                        (c, glyph, outline)
                    })
                    .collect();
                for (i, (a, glyph_a, outline_a)) in drawn.iter().enumerate() {
                    for (b, glyph_b, outline_b) in drawn.iter().skip(i + 1) {
                        assert_ne!(glyph_a, glyph_b, "face {at}: {a} and {b} share a glyph");
                        assert_ne!(outline_a, outline_b, "face {at}: {a} and {b} look alike");
                    }
                }
            }
        }
    }

    /// D133: each bundled emoji face parses, has the family name kyubi asks
    /// GPUI for, is a colour font with a `COLR` table, and draws the heart,
    /// every regional indicator and the variation selector.
    #[test]
    fn the_emoji_faces_load_with_their_names_and_colours() {
        for (bytes, family) in EMOJI_FACES.iter().zip(EMOJI_FAMILIES) {
            let face = FontRef::new(bytes).expect("the face parses");
            let named = face
                .localized_strings(StringId::FAMILY_NAME)
                .english_or_first()
                .map(|name| name.to_string());
            assert_eq!(named.as_deref(), Some(family), "the face's family name");
            assert!(
                face.table_data(Tag::new(b"COLR")).is_some(),
                "{family} has colour layers"
            );
            let charmap = face.charmap();
            for c in ['\u{2764}', '\u{fe0f}', '\u{1f600}']
                .into_iter()
                .chain('\u{1f1e6}'..='\u{1f1ff}')
            {
                assert!(
                    charmap.map(c).is_some(),
                    "{family} draws U+{:04X}",
                    u32::from(c)
                );
            }
        }
    }

    /// D210: every icon but the mark is a Lucide file, or one made from it
    /// for a mark of two (D1430), whose one stroke
    /// width is the one kyubi replaces, and is given to GPUI with the one
    /// asked for (D600).
    #[test]
    fn the_lucide_icons_have_one_stroke() {
        for (path, file) in ICONS {
            if *path == Icon::Kamon.path() {
                continue;
            }
            let ours = [Icon::ShieldWithKey.path(), Icon::KeyOfShield.path()];
            assert!(
                path.starts_with("kyubi/lucide/") || ours.contains(path),
                "{path}"
            );
            let count = |svg: &[u8], stroke: &str| {
                let svg = str::from_utf8(svg).expect("UTF-8");
                (
                    svg.matches("stroke-width").count(),
                    svg.matches(stroke).count(),
                )
            };
            assert_eq!(count(file, LUCIDE_STROKE), (1, 1), "{path}");
            for (stroke, width) in [
                (50, "stroke-width=\"1.00\""),
                (DEFAULT_STROKE, "stroke-width=\"2.00\""),
                (120, "stroke-width=\"2.40\""),
                (133, "stroke-width=\"2.66\""),
                (200, "stroke-width=\"4.00\""),
            ] {
                assert_eq!(count(&drawn(file, stroke), width), (1, 1), "{path}");
            }
        }
    }

    /// D600: an icon's path changes with its thickness, or GPUI would go on
    /// drawing the one it kept, and names the file in that thickness. The
    /// mark has no lines to make thicker and stays as it is.
    #[test]
    fn an_icons_path_has_its_thickness() {
        assert_eq!(IconStroke::default().get(), DEFAULT_STROKE);
        let load = |icon: Icon| {
            let path = icon_path(icon);
            let file = Assets.load(&path).expect("no error").expect("an icon");
            (path, file)
        };
        let stroke = |percent: u32| IconStroke::try_from(percent).expect("within its bounds");
        set_icon_stroke(stroke(100));
        let (thin, mark) = (load(Icon::Pin), load(Icon::Kamon));
        set_icon_stroke(stroke(150));
        let (thick, same) = (load(Icon::Pin), load(Icon::Kamon));
        set_icon_stroke(IconStroke::default());
        assert_ne!(thin.0, thick.0);
        let has = |file: &[u8], width: &str| str::from_utf8(file).expect("UTF-8").contains(width);
        assert!(has(&thin.1, "stroke-width=\"2.00\""));
        assert!(has(&thick.1, "stroke-width=\"3.00\""));
        assert_eq!(mark.1, same.1);
    }

    /// B168: a reaction's key is drawn in a box that cuts what is outside
    /// it, one line high. No emoji of either face reaches out of it: the
    /// ink of every colour glyph stands inside the line as GPUI places it,
    /// with the face's ascent and descent centred in the line's height, and
    /// inside its advance and the box's padding.
    #[test]
    fn no_emoji_is_cut_in_a_reaction() {
        use crate::emoji::{REACTION_LINE, REACTION_PAD, REACTION_TEXT};
        use skrifa::raw::TableProvider as _;
        for (bytes, family) in EMOJI_FACES.iter().zip(EMOJI_FAMILIES) {
            let face = FontRef::new(bytes).expect("the face parses");
            // Sizes in the text size of a reaction.
            let (size, location) = (Size::new(1.), LocationRef::default());
            let line = face.metrics(size, location);
            let metrics = face.glyph_metrics(size, location);
            let above = f32::midpoint(REACTION_LINE, line.ascent + line.descent);
            let below = REACTION_LINE - above;
            let beside = REACTION_PAD / REACTION_TEXT;
            let colr = face.colr().expect("colour layers");
            let mut seen = 0_usize;
            for glyph in (0..metrics.glyph_count()).map(skrifa::GlyphId::new) {
                let Some(layers) = colr.v0_base_glyph(glyph).expect("base glyphs") else {
                    continue;
                };
                seen += 1;
                let advance = metrics.advance_width(glyph).expect("an advance");
                for layer in layers {
                    let (part, _) = colr.v0_layer(layer).expect("a layer");
                    let ink = metrics.bounds(part.into()).expect("bounds");
                    assert!(
                        ink.y_max <= above && -ink.y_min <= below,
                        "{family} glyph {glyph}: {ink:?} in {above} over {below}"
                    );
                    assert!(
                        ink.x_min >= -beside && ink.x_max <= advance + beside,
                        "{family} glyph {glyph}: {ink:?} in {advance}"
                    );
                }
            }
            assert!(seen > 3000, "{family} has {seen} emoji");
        }
    }

    /// D510: the face that keeps a custom emoji's place has the name kyubi
    /// asks for, is as wide there as Twemoji's emoji, draws nothing, and has
    /// the letter m, without which GPUI on Linux leaves a face out.
    #[test]
    fn the_blank_face_keeps_an_emoji_s_place() {
        let place = crate::emoji::PLACE.chars().next().expect("a character");
        let wide = |bytes: &[u8], c: char| {
            let face = FontRef::new(bytes).expect("the face parses");
            let glyph = face.charmap().map(c).expect("a glyph");
            let metrics = face.glyph_metrics(Size::new(1.), LocationRef::default());
            let inked = metrics
                .bounds(glyph)
                .is_some_and(|ink| ink.x_max > ink.x_min);
            (metrics.advance_width(glyph).expect("an advance"), inked)
        };
        let blank = super::FONTS.last().expect("the face");
        let (advance, inked) = wide(blank, place);
        let (emoji, _) = wide(EMOJI_FACES[0], '\u{1f600}');
        assert!((advance - emoji).abs() < 0.01, "{advance} for {emoji}");
        assert!(!inked && !wide(blank, 'm').1);
        let face = FontRef::new(blank).expect("the face parses");
        let named = face.localized_strings(StringId::FAMILY_NAME);
        let named = named.english_or_first().map(|name| name.to_string());
        assert_eq!(named.as_deref(), Some(super::BLANK));
    }

    /// B166: the bundled faces draw the flags of England, Scotland and
    /// Wales from their private code points, each a glyph of its own.
    #[test]
    fn the_flags_spelled_in_tags_have_private_code_points() {
        for bytes in EMOJI_FACES {
            let charmap = FontRef::new(bytes).expect("the face parses").charmap();
            let flags: BTreeSet<_> = crate::emoji::TAG_FLAGS
                .iter()
                .map(|(_, private)| charmap.map(*private).expect("a glyph").to_u32())
                .collect();
            assert_eq!(flags.len(), crate::emoji::TAG_FLAGS.len());
        }
    }

    /// Every icon, and every path gpui-component's title bar asks for, is
    /// built in; any other path has no asset and no error.
    #[test]
    fn the_icons_load() {
        let load = |path: &str| Assets.load(path).expect("no error");
        for icon in Icon::ALL {
            let bytes = load(icon.path()).expect("a built-in icon");
            assert!(bytes.windows(4).any(|w| w == b"<svg"), "{icon:?}");
        }
        for (theirs, ours) in COMPONENT_ICONS {
            assert_eq!(load(theirs), load(ours.path()), "{theirs}");
        }
        assert!(load("icons/none.svg").is_none());
        assert_eq!(
            Assets.list("kyubi/").expect("a list").len(),
            Icon::ALL.len()
        );
    }
}
