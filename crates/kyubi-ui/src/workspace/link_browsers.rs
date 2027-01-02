// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The browsers a link can go to (D900, D901): what `kyubi-platform` found
//! on this computer, with their icons, in the order of `general.links.browsers`.
//!
//! They are looked for off the interface's thread, when a link or the
//! settings first need them, and again when the user asks for it, when the
//! settings name a program that was not looked at, or when the last look is
//! old. The core knows a browser by a number, which this file gives each
//! name once and never again to another: a panel that was drawn before a
//! new look cannot open something else than it showed.

#[cfg(test)]
use std::io;
use std::path::Path;
use std::rc::Rc;
#[cfg(test)]
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use gpui::{
    AnyElement, App, Global, IntoElement as _, ParentElement as _, RenderImage, Styled as _,
    SvgRenderer, Task, div,
};
use image::RgbaImage;
use kyubi_core::link_browser::{Browser, Running};
use kyubi_platform::{
    BrowserIcon, FoundBrowser, IconFormat, TorRunning, browser_at, find_browsers,
};
use kyubi_settings::groups::LinkBrowser;

use crate::assets::{Icon, icon};
use crate::picture::{Cut, Picture, pictured};
use crate::theme::{Tokens, scaled};

/// How old a look may be before a link has the browsers looked for again.
const OLD: Duration = Duration::from_mins(10);

/// The side icons are kept at: twice the largest they are drawn at, on a
/// display scaled to 200 %.
const ICON_SIDE: u32 = 128;

/// A program a link can be handed to, which `link_opener::hand_over` alone
/// starts.
#[derive(Clone)]
pub(super) enum Program {
    /// One of this computer's browsers.
    Found(FoundBrowser),
    /// One a view test keeps the addresses of.
    #[cfg(test)]
    Fake(Arc<Fake>),
}

/// A browser of the view tests.
#[cfg(test)]
#[derive(Default)]
pub(super) struct Fake {
    /// The addresses it was started with, and whether in a private window.
    pub(super) opened: std::sync::Mutex<Vec<(String, bool)>>,
    /// Whether it runs without taking links, as a Tor Browser may.
    pub(super) deaf: std::sync::atomic::AtomicBool,
    /// Whether it does not start.
    pub(super) broken: std::sync::atomic::AtomicBool,
}

impl Program {
    /// What is known of a Tor Browser that may already run.
    pub(super) fn running(&self, started: Option<SystemTime>) -> Running {
        match self {
            Self::Found(browser) => match browser.running(started) {
                TorRunning::No => Running::No,
                TorRunning::TakesLinks => Running::TakesLinks,
                TorRunning::TakesNone => Running::TakesNone,
                TorRunning::Unknown => Running::Unknown,
            },
            #[cfg(test)]
            Self::Fake(fake) if fake.deaf.load(std::sync::atomic::Ordering::Relaxed) => {
                Running::TakesNone
            }
            #[cfg(test)]
            Self::Fake(_) => Running::No,
        }
    }
}

#[cfg(test)]
impl Fake {
    /// Keeps `address`, as a browser would open it.
    pub(super) fn open(&self, address: &str, private: bool) -> io::Result<()> {
        if self.broken.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(io::ErrorKind::NotFound.into());
        }
        let mut opened = self.opened.lock().unwrap_or_else(PoisonError::into_inner);
        opened.push((address.to_owned(), private));
        Ok(())
    }
}

/// One browser, as links and the settings show it.
pub(crate) struct Known {
    /// The name the settings know it by. It may be a path, which can name
    /// the user, so no log has it, and no snapshot but as a value of the
    /// setting that names it.
    pub(crate) id: String,
    /// Its name for a reader.
    pub(crate) name: String,
    /// Whether it is Tor Browser, known by its files (D901).
    pub(crate) tor: bool,
    /// Whether every window it opens is private.
    pub(crate) always_private: bool,
    /// Whether Kyubi can have it open a private window.
    pub(crate) takes_private: bool,
    /// Whether it is the one the system opens links with.
    pub(crate) system: bool,
    /// Its icon.
    pub(crate) icon: Option<Rc<Picture>>,
    /// What starts it.
    pub(super) program: Program,
}

impl Known {
    fn of(browser: FoundBrowser, icon: Option<RgbaImage>) -> Self {
        Self {
            id: browser.id.clone(),
            name: browser.name.clone(),
            tor: browser.is_tor(),
            always_private: browser.always_private(),
            takes_private: browser.takes_private(),
            system: browser.system,
            icon: icon.map(|pixels| Rc::new(Picture::new(pixels))),
            program: Program::Found(browser),
        }
    }
}

/// One browser as the user has it: found, in its place of `general.links.browsers`.
#[derive(Clone)]
pub(crate) struct Listed {
    /// The core's number for it.
    pub(crate) key: u64,
    /// Whether a panel offers it.
    pub(crate) shown: bool,
    /// Whether links go to a private window of it.
    pub(crate) private: bool,
    /// The browser.
    pub(crate) known: Rc<Known>,
}

/// One line of the settings' list of browsers.
#[derive(Clone)]
pub(crate) struct Arranged {
    /// Its entry, as `general.links.browsers` has it or would.
    pub(crate) entry: LinkBrowser,
    /// Whether the setting has it.
    pub(crate) listed: bool,
    /// The browser; none where it is not on this computer.
    pub(crate) known: Option<Rc<Known>>,
}

/// The browsers `listed` as the core reads them.
pub(super) fn for_core(listed: &[Listed]) -> Vec<Browser> {
    listed
        .iter()
        .map(|one| Browser {
            key: one.key,
            tor: one.known.tor,
            shown: one.shown,
        })
        .collect()
}

/// What a look found, off the interface's thread.
type Look = Vec<(FoundBrowser, Option<RgbaImage>)>;

/// The browsers found, for every window.
#[derive(Default)]
pub(crate) struct LinkBrowsers {
    /// The names given a number, which is their place here.
    names: Vec<String>,
    found: Vec<Rc<Known>>,
    /// When they were last looked for, and which programs named by path
    /// were looked at.
    looked: Option<(Instant, Vec<String>)>,
    /// When Kyubi last started its Tor Browser.
    tor_started: Option<SystemTime>,
    /// What the next look of a view test waits for.
    #[cfg(test)]
    pub(super) wait: Option<futures_channel::oneshot::Receiver<()>>,
}

impl Global for LinkBrowsers {}

/// The programs that `list` names by their path.
fn paths(list: &[LinkBrowser]) -> Vec<String> {
    list.iter()
        .filter(|entry| Path::new(&entry.browser).is_absolute())
        .map(|entry| entry.browser.clone())
        .collect()
}

impl LinkBrowsers {
    /// The number of the browser called `id`, whether it is there or not.
    pub(super) fn key(&mut self, id: &str) -> u64 {
        let at = self.names.iter().position(|name| name == id);
        let at = at.unwrap_or_else(|| {
            self.names.push(id.to_owned());
            self.names.len() - 1
        });
        at as u64
    }

    /// Whether the browsers for `list` were looked for.
    pub(super) fn knows(&self, list: &[LinkBrowser]) -> bool {
        self.looked
            .as_ref()
            .is_some_and(|(_, seen)| *seen == paths(list))
    }

    /// Whether they are known by a look that is not old.
    fn fresh(&self, list: &[LinkBrowser]) -> bool {
        self.knows(list)
            && self
                .looked
                .as_ref()
                .is_some_and(|(at, _)| at.elapsed() < OLD)
    }

    /// How many were found.
    pub(super) fn count(&self) -> usize {
        self.found.len()
    }

    /// The names of those found: for the settings, and for a reader.
    pub(crate) fn names(&self) -> Vec<(String, String)> {
        let names = self.found.iter();
        names
            .map(|known| (known.id.clone(), known.name.clone()))
            .collect()
    }

    /// The entries of `list`, those not found among them; the browsers it
    /// does not name follow, shown.
    pub(crate) fn arranged(&self, list: &[LinkBrowser]) -> Vec<Arranged> {
        let find = |id: &str| self.found.iter().find(|known| known.id == id);
        let mut all: Vec<Arranged> = Vec::new();
        for entry in list {
            if !all.iter().any(|one| one.entry.browser == entry.browser) {
                all.push(Arranged {
                    entry: entry.clone(),
                    listed: true,
                    known: find(&entry.browser).map(Rc::clone),
                });
            }
        }
        for known in &self.found {
            if !all.iter().any(|one| one.entry.browser == known.id) {
                all.push(Arranged {
                    entry: LinkBrowser {
                        browser: known.id.clone(),
                        show: true,
                        private: false,
                    },
                    listed: false,
                    known: Some(Rc::clone(known)),
                });
            }
        }
        all
    }

    /// The browsers found, in the order of `list`.
    pub(super) fn listed(&mut self, list: &[LinkBrowser]) -> Vec<Listed> {
        let all = self.arranged(list).into_iter();
        all.filter_map(|one| {
            let known = one.known?;
            Some(Listed {
                key: self.key(&known.id),
                shown: one.entry.show,
                private: one.entry.private,
                known,
            })
        })
        .collect()
    }

    /// When Kyubi last started its Tor Browser.
    pub(super) fn tor_started(&self) -> Option<SystemTime> {
        self.tor_started
    }

    /// Notes that Kyubi just started its Tor Browser.
    pub(super) fn note_tor(&mut self) {
        self.tor_started = Some(SystemTime::now());
    }

    fn take(&mut self, look: Look, seen: Vec<String>) {
        self.found = look
            .into_iter()
            .map(|(browser, icon)| Rc::new(Known::of(browser, icon)))
            .collect();
        self.looked = Some((Instant::now(), seen));
    }

    /// Has the next look of a view test wait, as the first one does.
    #[cfg(test)]
    pub(super) fn look_waits(&mut self) -> futures_channel::oneshot::Sender<()> {
        let (done, wait) = futures_channel::oneshot::channel();
        self.looked = None;
        self.wait = Some(wait);
        done
    }

    /// The browsers of a view test.
    #[cfg(test)]
    pub(super) fn with(found: Vec<Known>) -> Self {
        Self {
            found: found.into_iter().map(Rc::new).collect(),
            looked: Some((Instant::now(), Vec::new())),
            ..Self::default()
        }
    }
}

/// The names of the program at `path`, for the settings and for a reader, if
/// it can be started. Reads files, so not for the interface's thread.
pub(super) fn program_at(path: &Path) -> Option<(String, String)> {
    browser_at(path).map(|found| (found.id, found.name))
}

/// The icon of a browser, `side` design pixels wide; a globe where it has
/// none.
pub(crate) fn browser_icon(known: Option<&Known>, side: f32, t: &Tokens) -> AnyElement {
    let drawn = match known.and_then(|known| known.icon.as_ref()) {
        Some(picture) => pictured(Rc::clone(picture), Cut::Square)
            .size_full()
            .into_any_element(),
        None => icon(Icon::Globe, side * 0.8)
            .text_color(t.text_muted)
            .into_any_element(),
    };
    div()
        .flex_none()
        .size(scaled(side))
        .flex()
        .items_center()
        .justify_center()
        .child(drawn)
        .into_any_element()
}

/// Looks for the browsers that a link needs, unless they are known; `None`
/// where they are. With `again` they are looked for in any case.
pub(crate) fn look(list: &[LinkBrowser], again: bool, cx: &mut App) -> Option<Task<()>> {
    let browsers = cx.default_global::<LinkBrowsers>();
    if !again && browsers.fresh(list) {
        return None;
    }
    #[cfg(test)]
    if let Some(wait) = browsers.wait.take() {
        let seen = paths(list);
        return Some(cx.spawn(async move |cx| {
            let _ended = wait.await;
            cx.update_global::<LinkBrowsers, _>(|browsers, _| {
                browsers.looked = Some((Instant::now(), seen));
            });
        }));
    }
    if cfg!(test) {
        // A test has the browsers it gives, never the computer's.
        browsers.looked = Some((Instant::now(), paths(list)));
        return again.then(|| Task::ready(()));
    }
    let seen = paths(list);
    let (svg, by_path) = (cx.svg_renderer(), seen.clone());
    let found = cx
        .background_executor()
        .spawn(async move { found(&by_path, &svg) });
    Some(cx.spawn(async move |cx| {
        let look = found.await;
        cx.update_global::<LinkBrowsers, _>(|browsers, _| browsers.take(look, seen));
    }))
}

/// The browsers of this computer and those at `by_path`, with their icons.
fn found(by_path: &[String], svg: &SvgRenderer) -> Look {
    let mut all = find_browsers();
    for path in by_path {
        if !all.iter().any(|one| one.id == *path) {
            all.extend(browser_at(Path::new(path)));
        }
    }
    all.into_iter()
        .map(|browser| {
            let icon = browser.icon().and_then(|icon| pixels(icon, svg));
            (browser, icon)
        })
        .collect()
}

/// The pixels of `icon`, or none where it cannot be read.
fn pixels(icon: BrowserIcon, svg: &SvgRenderer) -> Option<RgbaImage> {
    #![allow(
        clippy::disallowed_methods,
        reason = "the icon of a program installed on this computer, nothing received (D841)"
    )]
    match icon {
        BrowserIcon::Encoded { format, bytes } => match format {
            IconFormat::Png => kyubi_media::sized::picture(&bytes, ICON_SIDE).ok(),
            IconFormat::Svg => drawn(&bytes, svg),
            IconFormat::Tiff => tiff(&bytes),
        },
        BrowserIcon::Bgra {
            width,
            height,
            pixels,
        } => rgba(width, height, pixels),
    }
}

/// What the system of macOS draws of an application.
#[cfg(target_os = "macos")]
fn tiff(bytes: &[u8]) -> Option<RgbaImage> {
    #![allow(
        clippy::disallowed_methods,
        reason = "the icon of a program installed on this computer, nothing received (D841)"
    )]
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Tiff).ok()?;
    let image = image.into_rgba8();
    let (width, height) = image.dimensions();
    let most = width.max(height).max(1);
    let side = |length: u32| (length.saturating_mul(ICON_SIDE) / most).max(1);
    Some(if most > ICON_SIDE {
        kyubi_media::sized::cover(&image, side(width), side(height))
    } else {
        image
    })
}

/// No other system gives an icon in this form.
#[cfg(not(target_os = "macos"))]
fn tiff(_: &[u8]) -> Option<RgbaImage> {
    None
}

/// Straight RGBA from the straight BGRA in `pixels`.
fn rgba(width: u32, height: u32, mut pixels: Vec<u8>) -> Option<RgbaImage> {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    RgbaImage::from_raw(width, height, pixels)
}

/// An SVG icon drawn so that its longer side is [`ICON_SIDE`].
fn drawn(bytes: &[u8], svg: &SvgRenderer) -> Option<RgbaImage> {
    let size = |image: &RenderImage| {
        let size = image.size(0);
        let side = |length: gpui::DevicePixels| u32::try_from(length.0).ok();
        Some((side(size.width)?, side(size.height)?))
    };
    let own = svg.render_single_frame(bytes, 1.).ok()?;
    let (width, height) = size(&own)?;
    let most = f32::from(u16::try_from(width.max(height)).ok()?.max(1));
    #[expect(clippy::cast_precision_loss, reason = "128 is exact")]
    let times = ICON_SIDE as f32 / most;
    let image = svg.render_single_frame(bytes, times).ok()?;
    let (width, height) = size(&image)?;
    rgba(width, height, image.as_bytes(0)?.to_vec())
}
