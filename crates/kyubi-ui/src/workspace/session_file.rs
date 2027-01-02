// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The file form of the windows' saved layouts, the plaintext of
//! `<data>/session/windows.enc` (D110;
//! [ui-and-keyboard.md, Persistence](../../../../docs/ui-and-keyboard.md#persistence)),
//! and its converters to and from the core's [`LayoutDesc`].
//!
//! The form is nested, not an arena, so a file is readable once opened: a
//! region holds its tree, a split its children with their weights, a tab
//! group its panels. A panel is named by its view's name and its context,
//! by `acct-id` and by Matrix ID, which exist only inside the sealed file.
//! Marks, links, focus and the focus history name panels and nodes by path:
//! the region, the child indices from its root, and a panel's tab index.
//!
//! Parsing is total: bytes that are not a file of this form are an error,
//! never a panic, and the error carries no part of the input. Converting a
//! parsed file into a description is total too: a path that names nothing
//! becomes an index the core's loader refuses, and every decision about
//! what is well formed, and what a load keeps or drops, is the core's
//! `restore_session_within` (D15). The source is included by the
//! `session_file` fuzz target, so it depends on `kyubi-core`, `serde` and
//! `serde_json` alone.
//!
//! A panel's entry keeps what this build does not read: its unknown fields
//! are kept with it ([`Extra`]) and written back, and each entry names its
//! role, so that a view this build does not have still carries the marks
//! and links that name it.
//!
//! The file holds one window for each profile, named by the profile (D118).
//! A window reads the entry of its own profile and writes over that entry
//! alone; the other profiles' entries are kept as they were read and
//! written back unchanged ([`parse_profile`], [`Windows`]). Of two
//! entries of one profile the first is read, and the later ones are not
//! written back: no window could ever read them. An entry of the profile
//! that is not of the form is an error, which still carries the other
//! profiles' entries, so a save that follows writes them back
//! ([`Unparsed`]). Beside its layout, an entry holds what is open in it
//! that is not the layout tree's (D118): each timeline panel's member list
//! or its threads ([`PanelFile::sidebar`]) and each account's navigator ([`NavFile`]);
//! and the window's state and bounds (D121, [`GeometryFile`]); and the
//! layouts the profile keeps under a name ([`SavedLayouts`], D480), which are
//! read apart from it, so that an entry that is not of the form still gives
//! the ones that are ([`Windows::layouts`]); and, read so too, what was
//! dismissed on its privacy dashboard ([`Dismissals`], D593), and the commands
//! on several people or rooms that had not ended ([`KeptTasks`], D682) and the
//! networks marked as home there ([`Homes`], D982), and the words the user
//! added to their dictionary ([`OwnWords`], D1385).

use std::collections::{BTreeSet, HashMap};

use kyubi_core::address_facts::HomeNetworks;
use kyubi_core::layout::{
    Axis, ContextKey, LayoutDesc, LinkDesc, NodeDesc, NodeRef, PanelAccounts, PanelDesc,
    PanelFacts, PanelRef, PanelRole, Region, RegionDesc, Visibility, normalize_weights,
};
use kyubi_core::moderation::Act;
use kyubi_core::privacy_audit::{Kind, Mark, Severity};
use kyubi_core::room_sidebar::SidebarList;
use kyubi_core::tasks::Item;
use serde::{Deserialize, Serialize};

/// The form's version; a file of another is not read.
pub(crate) const VERSION: u32 = 1;

/// The windows' saved layouts: one entry per profile (D118).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct WindowsFile {
    /// [`VERSION`].
    pub(crate) version: u32,
    /// The windows.
    pub(crate) windows: Vec<WindowFile>,
}

/// One window's layout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct WindowFile {
    /// The window's profile, by name; none for the default profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) profile: Option<String>,
    /// Its four regions.
    pub(crate) regions: RegionsFile,
    /// Its links.
    #[serde(default)]
    pub(crate) links: LinksFile,
    /// The focused node.
    pub(crate) focus: NodePath,
    /// The focus history, most recent first; none for the loader's
    /// default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) mru: Option<Vec<NodePath>>,
    /// The navigator of each account of the window, by `acct-id` (D118).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) navigator: Vec<NavFile>,
    /// The window's state and restored bounds (D121); none in a file
    /// written before them, or by a window that never had them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) window: Option<GeometryFile>,
    /// The layouts its profile keeps under a name (D480).
    #[serde(default, skip_serializing_if = "SavedLayouts::is_empty")]
    pub(crate) layouts: SavedLayouts,
    /// What the user dismissed on its privacy dashboard (D593).
    #[serde(default, skip_serializing_if = "Dismissals::is_empty")]
    pub(crate) dismissed: Dismissals,
    /// The browser a link was opened in last, by its name in the settings
    /// (D900).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) link_browser: Option<String>,
    /// The background tasks that had not ended, or were cut off (D682).
    #[serde(default, skip_serializing_if = "KeptTasks::is_empty")]
    pub(crate) tasks: KeptTasks,
    /// The networks the user marked as their home network there (D982).
    #[serde(default, skip_serializing_if = "Homes::is_empty")]
    pub(crate) homes: Homes,
    /// The words the user added to the dictionary of the profile (D1385).
    #[serde(default, skip_serializing_if = "OwnWords::is_empty")]
    pub(crate) own_words: OwnWords,
}

/// One layout kept under a name (D480), in the form of a window's own. Its
/// name is the user's text and its panels name contexts, so its `Debug` shows
/// neither.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LayoutFile {
    /// What the user calls it.
    pub(crate) name: String,
    /// Whether it has its rooms; without them it is an arrangement alone.
    pub(crate) rooms: bool,
    /// Its four regions.
    pub(crate) regions: RegionsFile,
    /// Its links.
    #[serde(default)]
    pub(crate) links: LinksFile,
    /// The focused node.
    pub(crate) focus: NodePath,
    /// The focus history, as a window has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) mru: Option<Vec<NodePath>>,
}

impl std::fmt::Debug for LayoutFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LayoutFile")
            .field("rooms", &self.rooms)
            .finish_non_exhaustive()
    }
}

impl LayoutFile {
    /// The layout of `window`, under `name`: what is open in the window that
    /// is no layout's (its navigator, its place) is left out.
    pub(crate) fn of(window: WindowFile, name: String, rooms: bool) -> Self {
        Self {
            name,
            rooms,
            regions: window.regions,
            links: window.links,
            focus: window.focus,
            mru: window.mru,
        }
    }

    /// The window it opens as.
    pub(crate) fn window(self) -> WindowFile {
        WindowFile {
            profile: None,
            regions: self.regions,
            links: self.links,
            focus: self.focus,
            mru: self.mru,
            navigator: Vec::new(),
            window: None,
            layouts: SavedLayouts::default(),
            dismissed: Dismissals::default(),
            link_browser: None,
            tasks: KeptTasks::default(),
            homes: Homes::default(),
            own_words: OwnWords::default(),
        }
    }

    /// Its panels, region by region.
    pub(crate) fn panels(&self) -> Vec<&PanelFile> {
        fn under<'a>(node: &'a NodeFile, all: &mut Vec<&'a PanelFile>) {
            match node {
                NodeFile::Split(split) => {
                    for child in &split.children {
                        under(&child.node, all);
                    }
                }
                NodeFile::Tabs(tabs) => all.extend(&tabs.panels),
            }
        }
        let regions = &self.regions;
        let mut all = Vec::new();
        for region in [
            &regions.centre,
            &regions.left,
            &regions.right,
            &regions.bottom,
        ] {
            if let Some(root) = &region.root {
                under(root, &mut all);
            }
        }
        all
    }
}

/// The findings of the privacy dashboard that a profile's user dismissed
/// (D593), each as the core's mark of it. A mark names accounts, devices and
/// addresses by hashes alone; its `Debug` shows how many there are.
#[derive(Clone, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub(crate) struct Dismissals(Vec<DismissedFile>);

impl std::fmt::Debug for Dismissals {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Dismissals({})", self.0.len())
    }
}

impl<'de> Deserialize<'de> for Dismissals {
    /// One that this build cannot read is left out, and its finding is
    /// listed again: that errs on the side of telling.
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        readable(d).map(Self)
    }
}

/// Those of a list that this build can read; none of anything but a list,
/// which must not cost the window its layout.
fn readable<'de, T, D>(d: D) -> Result<Vec<T>, D::Error>
where
    T: serde::de::DeserializeOwned,
    D: serde::Deserializer<'de>,
{
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::Array(all) => {
            let all = all.into_iter();
            all.filter_map(|one| T::deserialize(one).ok()).collect()
        }
        _ => Vec::new(),
    })
}

impl Dismissals {
    /// Whether there is nothing to write.
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The file form of `marks`.
    pub(crate) fn of(marks: &[Mark]) -> Self {
        Self(
            marks
                .iter()
                .map(|mark| DismissedFile {
                    kind: mark.kind.into(),
                    severity: mark.severity.into(),
                    subject: mark.subject,
                    accounts: mark.accounts.clone(),
                    room_accounts: mark.room_accounts.clone(),
                    count: mark.count,
                    others: mark.others,
                    name: mark.name,
                    stale: mark.stale,
                    unsigned: mark.unsigned,
                })
                .collect(),
        )
    }

    /// The core's marks.
    pub(crate) fn marks(self) -> Vec<Mark> {
        let all = self.0.into_iter();
        all.map(|mark| Mark {
            kind: mark.kind.into(),
            severity: mark.severity.into(),
            subject: mark.subject,
            accounts: mark.accounts,
            room_accounts: mark.room_accounts,
            count: mark.count,
            others: mark.others,
            name: mark.name,
            stale: mark.stale,
            unsigned: mark.unsigned,
        })
        .collect()
    }
}

/// The networks a profile's user marked as their home network (D982), by
/// their numbers. They say who sells the user their connection, so the
/// `Debug` form shows how many there are.
#[derive(Clone, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub(crate) struct Homes(Vec<u32>);

impl std::fmt::Debug for Homes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Homes({})", self.0.len())
    }
}

impl<'de> Deserialize<'de> for Homes {
    /// What is no network's number is left out, and must not cost the window
    /// its layout.
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let read = serde_json::Value::deserialize(d)?;
        let all = read.as_array().into_iter().flatten();
        let numbers = all.filter_map(|number| u32::try_from(number.as_u64()?).ok());
        Ok(Self(numbers.collect()))
    }
}

impl Homes {
    /// Whether there is nothing to write.
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The file form of `homes`.
    pub(crate) fn of(homes: &HomeNetworks) -> Self {
        Self(homes.numbers().to_vec())
    }

    /// The core's list, which takes each number once and no more than it may
    /// hold.
    pub(crate) fn networks(&self) -> HomeNetworks {
        HomeNetworks::restored(&self.0)
    }
}

/// The words a profile's user added to their dictionary (D1385), each once
/// and in the order of the alphabet. They may be names of people and places,
/// so the `Debug` form shows how many there are.
#[derive(Clone, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub(crate) struct OwnWords(BTreeSet<String>);

impl std::fmt::Debug for OwnWords {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "OwnWords({})", self.0.len())
    }
}

impl<'de> Deserialize<'de> for OwnWords {
    /// What is no word is left out, and must not cost the window its layout.
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let read = serde_json::Value::deserialize(d)?;
        let all = read.as_array().into_iter().flatten();
        Ok(Self::of(all.filter_map(serde_json::Value::as_str)))
    }
}

impl OwnWords {
    /// The most words kept.
    const MOST: usize = 10_000;

    /// The most characters of a word.
    const LONGEST: usize = 100;

    /// Whether there is nothing to write.
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The words in `lines`, one or several in each.
    pub(crate) fn of<'a>(lines: impl IntoIterator<Item = &'a str>) -> Self {
        let mut own = Self::default();
        for word in lines.into_iter().flat_map(str::split_whitespace) {
            own.add(word);
        }
        own
    }

    /// Adds `word`. One that is too long, or that finds the list full, is not
    /// added. Says whether the list has it now.
    pub(crate) fn add(&mut self, word: &str) -> bool {
        let word = Self::plain(word);
        let fits = !word.is_empty()
            && word.chars().count() <= Self::LONGEST
            && !word.contains(|c: char| c.is_whitespace() || c.is_control());
        if fits && self.0.len() < Self::MOST {
            self.0.insert(word);
            return true;
        }
        self.0.contains(&word)
    }

    /// What becomes of this list once somebody who was shown `shown` leaves
    /// `left` of it: what they added is in it, what they took away is not, and
    /// what was added elsewhere meanwhile stays.
    pub(crate) fn edited(&self, shown: &Self, left: &Self) -> Self {
        let here = self.0.iter();
        let stays = here.filter(|word| !shown.0.contains(*word) || left.0.contains(*word));
        let added = left.0.iter().filter(|word| !shown.0.contains(*word));
        Self::of(stays.chain(added).map(String::as_str))
    }

    /// Whether the list has `word` as it is written, with whichever
    /// apostrophe.
    pub(crate) fn has(&self, word: &str) -> bool {
        self.0.contains(&Self::plain(word))
    }

    /// The words, one a line.
    pub(crate) fn lines(&self) -> String {
        let words: Vec<&str> = self.0.iter().map(String::as_str).collect();
        words.join("\n")
    }

    /// `word` with the apostrophe of a keyboard.
    fn plain(word: &str) -> String {
        word.replace(['\u{2019}', '\u{2bc}'], "'")
    }
}

/// One dismissed finding: [`Mark`] in the file.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct DismissedFile {
    kind: KindFile,
    severity: SeverityFile,
    #[serde(default)]
    subject: u64,
    accounts: Vec<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    room_accounts: Vec<u64>,
    #[serde(default)]
    count: u32,
    #[serde(default)]
    others: u32,
    #[serde(default)]
    name: bool,
    #[serde(default)]
    stale: bool,
    #[serde(default)]
    unsigned: bool,
}

/// An enum of the core as the file names it, with both conversions.
macro_rules! named_in_file {
    ($(#[$doc:meta])* $file:ident, $core:ident { $($case:ident),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum $file {
            $($case),+
        }

        impl From<$core> for $file {
            fn from(of: $core) -> Self {
                match of {
                    $($core::$case => Self::$case),+
                }
            }
        }

        impl From<$file> for $core {
            fn from(of: $file) -> Self {
                match of {
                    $($file::$case => Self::$case),+
                }
            }
        }
    };
}

named_in_file! {
    /// Which finding was dismissed.
    KindFile, Kind {
        Address, Name, Server, SharedRooms, RoomsElsewhere, KeyPool, Device,
        TimeZone, Bound, PlainChats, Pictures, HomeNetwork, Relaxed,
        NoPassphrase,
    }
}

named_in_file! {
    /// How serious it was.
    SeverityFile, Severity { High, Medium, Info }
}

/// The commands on several people or rooms that had not ended when they were
/// written, or that were cut off (D682). They name people and rooms, so their
/// `Debug` shows how many there are.
#[derive(Clone, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub(crate) struct KeptTasks(pub(crate) Vec<TaskFile>);

impl std::fmt::Debug for KeptTasks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "KeptTasks({})", self.0.len())
    }
}

impl<'de> Deserialize<'de> for KeptTasks {
    /// One that this build cannot read is left out: it could not ask about
    /// it.
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        readable(d).map(Self)
    }
}

impl KeptTasks {
    /// Whether there is nothing to write.
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// One such command.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TaskFile {
    /// The account it acts as, by `acct-id`.
    pub(crate) account: String,
    /// What it does.
    pub(crate) act: ActFile,
    /// The reason that was given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) reason: Option<String>,
    /// Whether its people came from a pattern.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) pattern: bool,
    /// Whether it invites without the room's history.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) unshared: bool,
    /// Whether it answers requests to join, and so passes over whoever has
    /// stopped asking.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) answers: bool,
    /// Its people or rooms, in order.
    pub(crate) steps: Vec<StepFile>,
}

/// What a kept command does: to people, then to rooms.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ActFile {
    Invite,
    Remove,
    Ban,
    Unban,
    /// Gives this power level.
    SetLevel(i64),
    Join,
    Leave,
    /// Changes the topic to this.
    Topic(String),
    /// Changes the name to this.
    Name(String),
}

impl From<Act> for ActFile {
    fn from(act: Act) -> Self {
        match act {
            Act::Invite => Self::Invite,
            Act::Remove => Self::Remove,
            Act::Ban => Self::Ban,
            Act::Unban => Self::Unban,
            Act::SetLevel(level) => Self::SetLevel(level),
        }
    }
}

/// One person or room of a kept command.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StepFile {
    /// How it stood.
    #[serde(with = "ItemFile")]
    pub(crate) item: Item,
    /// The room, by its ID, or by its address as it was typed.
    pub(crate) room: Id,
    /// The link that names the room, where the account may not have it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) link: Option<String>,
    /// The person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) user: Option<Id>,
    /// What the person, or else the room, was called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) name: Option<String>,
    /// Why it was not done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) why: Option<String>,
}

/// [`Item`] in the file.
#[derive(Serialize, Deserialize)]
#[serde(remote = "Item", rename_all = "snake_case")]
enum ItemFile {
    Waiting,
    Out,
    Done,
    Refused,
    Failed,
    Unclear,
    NotSent,
}

/// The layouts a profile keeps, each as it was read or last saved, so that
/// one this build cannot read is written back as it was (D480). They are
/// numbered in the order they were saved, among those that have a name; an
/// entry without one is only written back. Its values name contexts, so its
/// `Debug` shows how many there are.
#[derive(Clone, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub(crate) struct SavedLayouts(Vec<serde_json::Value>);

impl std::fmt::Debug for SavedLayouts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SavedLayouts({})", self.0.len())
    }
}

impl<'de> Deserialize<'de> for SavedLayouts {
    /// Anything but a list is no layouts: no build writes it, and it must
    /// not cost the window its own layout.
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match serde_json::Value::deserialize(d)? {
            serde_json::Value::Array(all) => Self(all),
            _ => Self::default(),
        })
    }
}

/// The name a kept layout has, if it has one.
fn layout_name(entry: &serde_json::Value) -> Option<&str> {
    entry.get("name").and_then(serde_json::Value::as_str)
}

/// Whether anything in `value` names an account that is `gone`: any text or
/// key in it, since a later version may name accounts under other keys.
fn names_gone(value: &serde_json::Value, gone: &dyn Fn(&str) -> bool) -> bool {
    match value {
        serde_json::Value::String(text) => gone(text),
        serde_json::Value::Array(all) => all.iter().any(|v| names_gone(v, gone)),
        serde_json::Value::Object(fields) => {
            let mut fields = fields.iter();
            fields.any(|(key, v)| gone(key) || names_gone(v, gone))
        }
        _ => false,
    }
}

impl SavedLayouts {
    /// Whether there is nothing to write.
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The names, in order.
    pub(crate) fn names(&self) -> Vec<String> {
        let names = self.0.iter().filter_map(layout_name);
        names.map(str::to_owned).collect()
    }

    /// The place in the list of the layout numbered `at`.
    fn place(&self, at: usize) -> Option<usize> {
        let named = self.0.iter().enumerate();
        named
            .filter(|(_, entry)| layout_name(entry).is_some())
            .nth(at)
            .map(|(place, _)| place)
    }

    /// The layout numbered `at`; none when this build cannot read it.
    pub(crate) fn layout(&self, at: usize) -> Option<LayoutFile> {
        let entry = self.0.get(self.place(at)?)?;
        LayoutFile::deserialize(entry).ok()
    }

    /// Adds `layout` after the others.
    ///
    /// # Errors
    ///
    /// [`ParseError::Form`] if serialization fails, which it does not for
    /// this form.
    pub(crate) fn add(&mut self, layout: &LayoutFile) -> Result<(), ParseError> {
        self.0
            .push(serde_json::to_value(layout).map_err(|_json| ParseError::Form)?);
        Ok(())
    }

    /// Puts `layout` in the place of the one numbered `at`.
    ///
    /// # Errors
    ///
    /// As [`Self::add`], and when there is no layout numbered `at`.
    pub(crate) fn replace(&mut self, at: usize, layout: &LayoutFile) -> Result<(), ParseError> {
        let value = serde_json::to_value(layout).map_err(|_json| ParseError::Form)?;
        let place = self.place(at).ok_or(ParseError::Form)?;
        let entry = self.0.get_mut(place).ok_or(ParseError::Form)?;
        *entry = value;
        Ok(())
    }

    /// Gives the layout numbered `at` the name `name`, and leaves the rest of
    /// it as it was read. Whether there is such a layout.
    pub(crate) fn rename(&mut self, at: usize, name: &str) -> bool {
        let place = self.place(at);
        let entry = place.and_then(|place| self.0.get_mut(place));
        let Some(fields) = entry.and_then(serde_json::Value::as_object_mut) else {
            return false;
        };
        fields.insert("name".to_owned(), serde_json::Value::from(name));
        true
    }

    /// Deletes the layout numbered `at`. Whether there is such a layout.
    pub(crate) fn remove(&mut self, at: usize) -> bool {
        let place = self.place(at);
        if let Some(place) = place {
            self.0.remove(place);
        }
        place.is_some()
    }

    /// Takes the panels of the accounts that are `gone` out of every layout
    /// that has any. `without` gives a layout without them; where it cannot,
    /// or this build cannot read the layout, the name alone stays, and a
    /// layout without a name goes. Whether anything changed.
    pub(crate) fn drop_accounts(
        &mut self,
        gone: &dyn Fn(&str) -> bool,
        without: &dyn Fn(LayoutFile) -> Option<LayoutFile>,
    ) -> bool {
        let mut changed = false;
        self.0.retain_mut(|entry| {
            if !names_gone(entry, gone) {
                return true;
            }
            changed = true;
            let Some(name) = layout_name(entry).map(str::to_owned) else {
                return false;
            };
            let left = LayoutFile::deserialize(&*entry)
                .ok()
                .and_then(without)
                .and_then(|layout| serde_json::to_value(layout).ok())
                .filter(|value| !names_gone(value, gone));
            *entry = left.unwrap_or_else(|| serde_json::json!({ "name": name }));
            true
        });
        changed
    }
}

/// A window's state, and the bounds it has when windowed, in whole logical
/// pixels (D121). A maximized or full-screen window keeps the bounds it
/// returns to. Its `Debug` prints the state alone: the bounds and the
/// display are never logged (D22).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct GeometryFile {
    /// Windowed, maximized or full screen.
    pub(crate) state: WindowStateFile,
    /// The left edge.
    pub(crate) x: i32,
    /// The top edge.
    pub(crate) y: i32,
    /// The width.
    pub(crate) width: u32,
    /// The height.
    pub(crate) height: u32,
    /// The display the window was on, by the stable name the platform
    /// gives it, where it gives one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) display: Option<String>,
}

impl std::fmt::Debug for GeometryFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "GeometryFile({:?})", self.state)
    }
}

/// A window's state, as the file names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WindowStateFile {
    /// Windowed.
    Windowed,
    /// Maximized.
    Maximized,
    /// Full screen.
    FullScreen,
}

/// What the navigator keeps of one account (D118): the spaces folded in
/// its tree, and, for the account the navigator browsed, the space it
/// browsed. Spaces are named by room ID, which only the sealed file holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct NavFile {
    /// The account, by `acct-id`.
    pub(crate) account: String,
    /// The folded spaces.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) folded: Vec<Id>,
    /// Whether the navigator browsed this account.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) browsed: bool,
    /// Whether it browsed the tab of direct messages (D176).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) direct: bool,
    /// The space tab it browsed; none for a pinned tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) space: Option<Id>,
}

/// The four regions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RegionsFile {
    /// The centre.
    pub(crate) centre: RegionFile,
    /// The left dock.
    pub(crate) left: RegionFile,
    /// The right dock.
    pub(crate) right: RegionFile,
    /// The bottom dock.
    pub(crate) bottom: RegionFile,
}

/// One region: a dock's visibility and size, and its tree; a dock with no
/// tree is empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RegionFile {
    /// Whether it is drawn.
    pub(crate) visibility: VisibilityFile,
    /// Its size, in em for a side dock and in lines for the bottom one.
    pub(crate) size: u32,
    /// Its tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) root: Option<NodeFile>,
}

/// A region's visibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum VisibilityFile {
    /// Drawn.
    Shown,
    /// Not drawn.
    Hidden,
    /// Drawn while focused.
    AutoHide,
}

/// A node of a tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NodeFile {
    /// A split.
    Split(SplitFile),
    /// A tab group.
    Tabs(TabsFile),
}

/// A split and its children.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SplitFile {
    /// Its axis.
    pub(crate) axis: AxisFile,
    /// Its children, each with its weight.
    pub(crate) children: Vec<ChildFile>,
}

/// A split's axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AxisFile {
    /// Children side by side.
    Horizontal,
    /// Children one above the other.
    Vertical,
}

/// One child of a split.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ChildFile {
    /// Its weight.
    pub(crate) weight: u32,
    /// The child.
    pub(crate) node: NodeFile,
}

/// A tab group and its panels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TabsFile {
    /// The active tab's index.
    pub(crate) active: usize,
    /// Whether the group is collapsed to its tab bar.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) collapsed: bool,
    /// Its panels, in tab order.
    pub(crate) panels: Vec<PanelFile>,
}

/// A panel: its view, its role, its context, and its mark.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PanelFile {
    /// The view's name, as snapshots name it.
    pub(crate) view: String,
    /// The role the core gives its view; what a build that does not have
    /// the view loads it with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) role: Option<RoleFile>,
    /// The account its context names, by `acct-id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) account: Option<String>,
    /// The room its context names, by room ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) room: Option<Id>,
    /// The thread its context names, by its root's event ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) thread: Option<Id>,
    /// The person its context names, by user ID (D440).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) user: Option<Id>,
    /// For a thread panel, the timeline it was opened from, which the next
    /// thread opened there replaces it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) opened_by: Option<PanelPath>,
    /// For a preview, the navigation panel whose preview it is (D110).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) preview_of: Option<PanelPath>,
    /// For a timeline panel, whether its member list is shown at its side
    /// (D118).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) members: bool,
    /// For a timeline panel, whether its threads are shown there instead
    /// (D610). The members win in a file that says both.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) threads: bool,
    /// Whether it is a pinned tab (D963).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) pinned: bool,
    /// The fields this build does not read, written back as they were.
    #[serde(flatten)]
    pub(crate) rest: Extra,
}

impl PanelFile {
    /// The list a timeline panel has at its side.
    pub(crate) const fn sidebar(&self) -> Option<SidebarList> {
        if self.members {
            Some(SidebarList::Members)
        } else if self.threads {
            Some(SidebarList::Threads)
        } else {
            None
        }
    }

    /// Notes that a timeline panel has `list` at its side.
    pub(crate) fn set_sidebar(&mut self, list: Option<SidebarList>) {
        self.members = list == Some(SidebarList::Members);
        self.threads = list == Some(SidebarList::Threads);
    }
}

/// A panel's role, as the file names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RoleFile {
    /// The centre's start panel.
    Start,
    /// A view that lists things to open.
    Navigation,
    /// A room or thread timeline.
    Timeline,
    /// Any other view.
    Other,
}

impl RoleFile {
    /// The file's name for `role`.
    #[must_use]
    pub(crate) fn of(role: PanelRole) -> Self {
        match role {
            PanelRole::Start => Self::Start,
            PanelRole::Navigation => Self::Navigation,
            PanelRole::Timeline => Self::Timeline,
            PanelRole::Other => Self::Other,
        }
    }

    /// The role it names.
    #[must_use]
    pub(crate) fn role(self) -> PanelRole {
        match self {
            Self::Start => PanelRole::Start,
            Self::Navigation => PanelRole::Navigation,
            Self::Timeline => PanelRole::Timeline,
            Self::Other => PanelRole::Other,
        }
    }
}

/// The fields of an entry this build does not read, kept so that a save
/// writes them back. They may name a context, so `Debug` prints their
/// number only.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Extra(pub(crate) serde_json::Map<String, serde_json::Value>);

impl std::fmt::Debug for Extra {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Extra({} fields)", self.0.len())
    }
}

/// A room ID or event ID, which only the sealed file holds. Its `Debug`
/// prints none.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Id(pub(crate) String);

impl std::fmt::Debug for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Id(..)")
    }
}

/// A region, by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RegionName {
    /// The centre.
    Centre,
    /// The left dock.
    Left,
    /// The right dock.
    Right,
    /// The bottom dock.
    Bottom,
}

/// A node, by its region and the child indices from the region's root:
/// `["centre", []]` is the centre's root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct NodePath(pub(crate) RegionName, pub(crate) Vec<usize>);

/// A panel, by its region, the child indices to its tab group and its tab
/// index: `["left", [1], 0]`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) struct PanelPath(
    pub(crate) RegionName,
    pub(crate) Vec<usize>,
    pub(crate) usize,
);

/// A window's links.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LinksFile {
    /// Filter links.
    #[serde(default)]
    pub(crate) filters: Vec<FilterFile>,
    /// Target links; none means every navigation panel uses the default.
    #[serde(default)]
    pub(crate) targets: Vec<TargetFile>,
}

/// A navigation panel whose selection filters another panel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FilterFile {
    /// The driving navigation panel.
    pub(crate) driver: PanelPath,
    /// The filtered panel.
    pub(crate) driven: PanelPath,
}

/// A panel whose opens land in a tab group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TargetFile {
    /// The navigation panel or timeline.
    pub(crate) from: PanelPath,
    /// The node its opens land in.
    pub(crate) to: NodePath,
}

/// The file did not parse. It names no part of the input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ParseError {
    /// It is not JSON of this form.
    Form,
    /// It is of another version.
    Version,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Form => "the saved layouts are not of the expected form",
            Self::Version => "the saved layouts are of another version",
        })
    }
}

impl std::error::Error for ParseError {}

/// A file whose entry of the window's profile did not parse: why, and the
/// other profiles' entries as they were read, which a save writes back
/// around the window's new entry (none when the file itself is not of the
/// form). Its entries may name contexts, so its `Debug` shows only the
/// error and how many there are.
pub(crate) struct Unparsed {
    /// Why it did not parse.
    pub(crate) error: ParseError,
    /// The other profiles' entries, with the place of the one that did not
    /// parse.
    pub(crate) others: OtherWindows,
}

impl std::fmt::Debug for Unparsed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Unparsed")
            .field("error", &self.error)
            .field("others", &self.others.windows.len())
            .finish()
    }
}

impl From<ParseError> for Unparsed {
    /// A file with no entry read: nothing to write back.
    fn from(error: ParseError) -> Self {
        Self {
            error,
            others: OtherWindows::default(),
        }
    }
}

/// A description that does not make a file: a node or panel index out of
/// range, or a node reached twice. `Layout::describe` never gives one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ShapeError;

/// The name of the default profile, as the registry names it
/// (`kyubi_matrix::storage::DEFAULT_PROFILE`; a test pins the two equal).
/// An entry that names no profile is the default profile's.
pub(crate) const DEFAULT_PROFILE: &str = "default";

/// Whether an entry's `profile` names profile `profile`, none being the
/// default.
#[must_use]
pub(crate) fn names_profile(entry: Option<&str>, profile: Option<&str>) -> bool {
    entry.unwrap_or(DEFAULT_PROFILE) == profile.unwrap_or(DEFAULT_PROFILE)
}

/// Parses the plaintext of the file, every window read: the tests' form;
/// a start reads its profile's window alone ([`parse_profile`]).
///
/// # Errors
///
/// [`ParseError::Form`] for bytes that are not a file of this form,
/// [`ParseError::Version`] for one of another version.
#[cfg(test)]
pub(crate) fn parse(bytes: &[u8]) -> Result<WindowsFile, ParseError> {
    let file: WindowsFile = serde_json::from_slice(bytes).map_err(|_json| ParseError::Form)?;
    if file.version != VERSION {
        return Err(ParseError::Version);
    }
    Ok(file)
}

/// Writes the file's plaintext, every window from its form: the tests'
/// form; a save writes with [`Windows`].
///
/// # Errors
///
/// [`ParseError::Form`] if serialization fails, which it does not for this
/// form.
#[cfg(test)]
pub(crate) fn write(file: &WindowsFile) -> Result<Vec<u8>, ParseError> {
    serde_json::to_vec(file).map_err(|_json| ParseError::Form)
}

/// The file with its windows left unread: what a start reads first.
#[derive(Deserialize)]
struct RawWindows {
    version: u32,
    windows: Vec<serde_json::Value>,
}

/// Of an entry, only the profile it names.
#[derive(Deserialize)]
struct RawProfile {
    #[serde(default)]
    profile: Option<String>,
}

/// Whether an entry is of profile `profile`. One whose profile cannot be
/// read (not an object, or a profile that is not a string) names no
/// profile, and is written back as read.
fn entry_names(entry: &serde_json::Value, profile: Option<&str>) -> bool {
    entry.is_object()
        && RawProfile::deserialize(entry)
            .is_ok_and(|named| names_profile(named.profile.as_deref(), profile))
}

/// The file's windows other than one profile's, as they were read, and
/// where that profile's entry stands among them. Its values may name
/// contexts, so it has no `Debug`.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct OtherWindows {
    /// The other entries, in the file's order.
    windows: Vec<serde_json::Value>,
    /// Where the profile's own entry goes: where it was read, or at the
    /// end for a profile that had none.
    at: usize,
    /// How many later entries of the same profile were left out.
    duplicates: usize,
}

impl OtherWindows {
    /// Splits `windows` into the first entry of `profile`, parsed, and the
    /// others as they are. A later entry of the same profile is left out,
    /// and counted.
    ///
    /// # Errors
    ///
    /// [`Unparsed`], of [`ParseError::Form`] and with the others, when the
    /// profile's entry is not a window of this form.
    pub(crate) fn split(
        windows: Vec<serde_json::Value>,
        profile: Option<&str>,
    ) -> Result<(Option<WindowFile>, Self), Unparsed> {
        let mut own = None;
        let mut others = Self::default();
        for entry in windows {
            let names = entry_names(&entry, profile);
            if !names {
                others.windows.push(entry);
            } else if own.is_none() {
                others.at = others.windows.len();
                own = Some(entry);
            } else {
                others.duplicates += 1;
            }
        }
        if own.is_none() {
            others.at = others.windows.len();
        }
        match own.map(serde_json::from_value).transpose() {
            Ok(own) => Ok((own, others)),
            Err(_json) => Err(Unparsed {
                error: ParseError::Form,
                others,
            }),
        }
    }

    /// Every entry, with `own` in its place among the others.
    ///
    /// # Errors
    ///
    /// [`ParseError::Form`] if serialization fails, which it does not for
    /// this form.
    pub(crate) fn joined(&self, own: &WindowFile) -> Result<Vec<serde_json::Value>, ParseError> {
        let own = serde_json::to_value(own).map_err(|_json| ParseError::Form)?;
        let at = self.at.min(self.windows.len());
        let mut all = Vec::with_capacity(self.windows.len() + 1);
        all.extend(self.windows.iter().take(at).cloned());
        all.push(own);
        all.extend(self.windows.iter().skip(at).cloned());
        Ok(all)
    }

    /// How many later entries of the profile were left out: the next save
    /// does not write them back.
    #[must_use]
    pub(crate) const fn duplicates(&self) -> usize {
        self.duplicates
    }
}

/// Parses the plaintext's entry of profile `profile`, none being the
/// default, and keeps the other profiles' entries as they are. The entry
/// is `None` for a file with none of that profile.
///
/// # Errors
///
/// [`Unparsed`]: of [`ParseError::Form`] for bytes that are not a file of
/// this form, with no entries, or for an entry of the profile that is not,
/// with the other profiles' entries; of [`ParseError::Version`] for a file
/// of another version, with none.
pub(crate) fn parse_profile(
    bytes: &[u8],
    profile: Option<&str>,
) -> Result<(Option<WindowFile>, OtherWindows), Unparsed> {
    let raw: RawWindows = serde_json::from_slice(bytes).map_err(|_json| ParseError::Form)?;
    if raw.version != VERSION {
        return Err(ParseError::Version.into());
    }
    OtherWindows::split(raw.windows, profile)
}

/// Which profile the window showed last, as the file says it: what a start
/// with `application.start_profile = "last"` activates (D241).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum LastShown {
    /// The file says nothing of it: no build that records it has written
    /// it.
    #[default]
    Unrecorded,
    /// The last session ended with no profile active, or what the file says
    /// cannot be read.
    Nobody,
    /// This profile, by name.
    Profile(String),
}

/// The file as one process holds it between its reads and its writes: every
/// profile's entry as it was read or last saved, and the profile shown last.
/// Each profile's workspace saves its own entry into it (D240), so a save of
/// one never writes back what another's was before. Its values may name
/// contexts, so it has no `Debug`.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Windows {
    /// The entries, in the file's order.
    windows: Vec<serde_json::Value>,
    /// The profile shown last.
    pub(crate) last: LastShown,
}

/// The file's record of the profile shown last, whatever its form.
#[derive(Deserialize)]
struct RawLast {
    #[serde(default, deserialize_with = "present")]
    last: Option<serde_json::Value>,
}

/// A field that is there, `null` included.
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<serde_json::Value>, D::Error> {
    serde_json::Value::deserialize(d).map(Some)
}

impl Windows {
    /// The file `bytes` holds. One that is not of the form, or of another
    /// version, holds no entry, as [`parse_profile`] reads it; its record of
    /// the profile shown last then names nobody, since there may have been
    /// one.
    pub(crate) fn parse(bytes: &[u8]) -> Self {
        let raw = serde_json::from_slice::<RawWindows>(bytes)
            .ok()
            .filter(|raw| raw.version == VERSION);
        let Some(raw) = raw else {
            return Self {
                windows: Vec::new(),
                last: LastShown::Nobody,
            };
        };
        let last = serde_json::from_slice::<RawLast>(bytes).map_or(LastShown::Nobody, |raw| {
            match raw.last {
                None => LastShown::Unrecorded,
                Some(serde_json::Value::String(name)) => LastShown::Profile(name),
                Some(_) => LastShown::Nobody,
            }
        });
        Self {
            windows: raw.windows,
            last,
        }
    }

    /// Puts `own` in its profile's place, any later entry of that profile
    /// left out ([`OtherWindows`]).
    ///
    /// # Errors
    ///
    /// [`ParseError::Form`] if serialization fails, which it does not for
    /// this form.
    pub(crate) fn put(&mut self, own: &WindowFile) -> Result<(), ParseError> {
        let others = match OtherWindows::split(self.windows.clone(), own.profile.as_deref()) {
            Ok((_, others)) => others,
            Err(unparsed) => unparsed.others,
        };
        self.windows = others.joined(own)?;
        Ok(())
    }

    /// The window's geometry the entry of profile `profile` holds, if there
    /// is such an entry and it can be read (D121).
    pub(crate) fn geometry(&self, profile: Option<&str>) -> Option<GeometryFile> {
        OtherWindows::split(self.windows.clone(), profile)
            .ok()
            .and_then(|(own, _)| own)
            .and_then(|own| own.window)
    }

    /// The layouts that profile `profile` keeps (D480), from its first entry
    /// even when the rest of it is not of the form.
    pub(crate) fn layouts(&self, profile: Option<&str>) -> SavedLayouts {
        let own = self.windows.iter().find(|e| entry_names(e, profile));
        own.and_then(|entry| entry.get("layouts"))
            .and_then(|layouts| SavedLayouts::deserialize(layouts).ok())
            .unwrap_or_default()
    }

    /// Puts a copy of profile `from`'s entry under the name `to`, as it is but
    /// for the name, in the place of any entry `to` had (D243). Answers
    /// whether there was one to copy. Neither is the default profile.
    pub(crate) fn copy(&mut self, from: &str, to: &str) -> bool {
        let Some(mut entry) = self
            .windows
            .iter()
            .find(|e| entry_names(e, Some(from)))
            .cloned()
        else {
            return false;
        };
        if let Some(fields) = entry.as_object_mut() {
            fields.insert("profile".to_owned(), to.into());
        }
        self.windows.retain(|e| !entry_names(e, Some(to)));
        self.windows.push(entry);
        true
    }

    /// Takes every entry of profile `name`, which is not the default one,
    /// out. Answers whether there was one.
    pub(crate) fn drop_entry(&mut self, name: &str) -> bool {
        let before = self.windows.len();
        self.windows.retain(|e| !entry_names(e, Some(name)));
        self.windows.len() != before
    }

    /// What profile `profile` has dismissed on its privacy dashboard (D593),
    /// read as [`Self::layouts`] is.
    pub(crate) fn dismissed(&self, profile: Option<&str>) -> Vec<Mark> {
        let own = self.windows.iter().find(|e| entry_names(e, profile));
        own.and_then(|entry| entry.get("dismissed"))
            .and_then(|marks| Dismissals::deserialize(marks).ok())
            .unwrap_or_default()
            .marks()
    }

    /// The browser that profile `profile` opened a link in last (D900), read
    /// as [`Self::layouts`] is.
    pub(crate) fn link_browser(&self, profile: Option<&str>) -> Option<String> {
        let own = self.windows.iter().find(|e| entry_names(e, profile))?;
        Some(own.get("link_browser")?.as_str()?.to_owned())
    }

    /// The commands that profile `profile` had not ended (D682), read as
    /// [`Self::layouts`] is.
    pub(crate) fn tasks(&self, profile: Option<&str>) -> KeptTasks {
        let own = self.windows.iter().find(|e| entry_names(e, profile));
        own.and_then(|entry| entry.get("tasks"))
            .and_then(|tasks| KeptTasks::deserialize(tasks).ok())
            .unwrap_or_default()
    }

    /// The networks that profile `profile` has marked as home (D982), read as
    /// [`Self::layouts`] is.
    pub(crate) fn homes(&self, profile: Option<&str>) -> HomeNetworks {
        let own = self.windows.iter().find(|e| entry_names(e, profile));
        own.and_then(|entry| entry.get("homes"))
            .and_then(|homes| Homes::deserialize(homes).ok())
            .unwrap_or_default()
            .networks()
    }

    /// The words that the user of profile `profile` added to their dictionary
    /// (D1385), read as [`Self::layouts`] is.
    pub(crate) fn own_words(&self, profile: Option<&str>) -> OwnWords {
        let own = self.windows.iter().find(|e| entry_names(e, profile));
        own.and_then(|entry| entry.get("own_words"))
            .and_then(|words| OwnWords::deserialize(words).ok())
            .unwrap_or_default()
    }

    /// The names of the profiles that have an entry, the default's as
    /// [`DEFAULT_PROFILE`].
    pub(crate) fn profiles(&self) -> Vec<String> {
        self.windows
            .iter()
            .filter(|entry| entry.is_object())
            .filter_map(|entry| RawProfile::deserialize(entry).ok())
            .map(|named| named.profile.unwrap_or_else(|| DEFAULT_PROFILE.to_owned()))
            .collect()
    }

    /// The plaintext of the file.
    ///
    /// # Errors
    ///
    /// [`ParseError::Form`] if serialization fails, which it does not for
    /// this form.
    pub(crate) fn bytes(&self) -> Result<Vec<u8>, ParseError> {
        let mut file = serde_json::json!({ "version": VERSION, "windows": self.windows });
        let last = match &self.last {
            LastShown::Unrecorded => None,
            LastShown::Nobody => Some(serde_json::Value::Null),
            LastShown::Profile(name) => Some(serde_json::Value::String(name.clone())),
        };
        if let (Some(last), Some(file)) = (last, file.as_object_mut()) {
            file.insert("last".to_owned(), last);
        }
        serde_json::to_vec(&file).map_err(|_json| ParseError::Form)
    }
}

/// How a window's panels and their contexts are named. The shell
/// implements it; the converters only walk the shapes.
pub(crate) trait Contexts {
    /// What the file says of a panel with `facts`: its view, account, room
    /// and thread. Its marks are left for the converter to fill in.
    fn name(&mut self, facts: &PanelFacts) -> PanelFile;

    /// The facts of the panel the file names, or the facts of one the core
    /// is to drop, when its account is not here (D110): the converter then
    /// lists it as unavailable. `used_as` is the role the window's marks
    /// and links need the panel to have ([`roles_by_use`]), for a view
    /// whose own role is not known.
    fn facts(&mut self, panel: &PanelFile, used_as: Option<PanelRole>) -> Loaded;
}

/// What the shell makes of a panel of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Loaded {
    /// A panel of this window, with its facts.
    Shown(PanelFacts),
    /// A panel the core is to drop, with the facts it loads with until
    /// then ([`unavailable_facts`]).
    Unavailable(PanelFacts),
}

/// The facts given to a panel listed as unavailable, which the core's
/// loader drops: context 0, which no view interns, and no account, with
/// the role and `per_room` of its view, so that a mark or a link that names
/// it holds until the drop (`desc_wf`), and the drop repairs it as `close`
/// would.
#[must_use]
pub(crate) fn unavailable_facts(role: PanelRole, per_room: bool) -> PanelFacts {
    PanelFacts {
        context: ContextKey::new(0),
        role,
        accounts: PanelAccounts::NoAccount,
        per_room,
    }
}

/// The role each panel of `w` that a mark or a link names must have for
/// the mark or link to hold, by its path: the panel a preview was opened
/// from is a navigation panel, the one a thread panel was opened from a
/// timeline, a filter's driver a navigation panel, and a target link's
/// source a navigation panel unless something else needs it to be a
/// timeline. What a build that does not have a view, and whose file did
/// not name its role, loads it with.
#[must_use]
pub(crate) fn roles_by_use(w: &WindowFile) -> HashMap<PanelPath, PanelRole> {
    let mut used: HashMap<PanelPath, PanelRole> = HashMap::new();
    let mut need = |path: &PanelPath, role: PanelRole| {
        used.entry(path.clone()).or_insert(role);
    };
    for region in [
        &w.regions.centre,
        &w.regions.left,
        &w.regions.right,
        &w.regions.bottom,
    ] {
        if let Some(root) = &region.root {
            marks_in(root, &mut need);
        }
    }
    for filter in &w.links.filters {
        need(&filter.driver, PanelRole::Navigation);
    }
    for target in &w.links.targets {
        need(&target.from, PanelRole::Navigation);
    }
    used
}

/// Calls `need` with the opener of every mark under `node`.
fn marks_in(node: &NodeFile, need: &mut impl FnMut(&PanelPath, PanelRole)) {
    match node {
        NodeFile::Split(split) => {
            for child in &split.children {
                marks_in(&child.node, need);
            }
        }
        NodeFile::Tabs(tabs) => {
            for panel in &tabs.panels {
                if let Some(opener) = &panel.opened_by {
                    need(opener, PanelRole::Timeline);
                }
                if let Some(opener) = &panel.preview_of {
                    need(opener, PanelRole::Navigation);
                }
            }
        }
    }
}

const REGIONS: [Region; 4] = [Region::Centre, Region::Left, Region::Right, Region::Bottom];

fn region_name(r: Region) -> RegionName {
    match r {
        Region::Centre => RegionName::Centre,
        Region::Left => RegionName::Left,
        Region::Right => RegionName::Right,
        Region::Bottom => RegionName::Bottom,
    }
}

fn region_of(r: RegionName) -> Region {
    match r {
        RegionName::Centre => Region::Centre,
        RegionName::Left => Region::Left,
        RegionName::Right => Region::Right,
        RegionName::Bottom => Region::Bottom,
    }
}

fn visibility_file(v: Visibility) -> VisibilityFile {
    match v {
        Visibility::Shown => VisibilityFile::Shown,
        Visibility::Hidden => VisibilityFile::Hidden,
        Visibility::AutoHide => VisibilityFile::AutoHide,
    }
}

fn visibility_of(v: VisibilityFile) -> Visibility {
    match v {
        VisibilityFile::Shown => Visibility::Shown,
        VisibilityFile::Hidden => Visibility::Hidden,
        VisibilityFile::AutoHide => Visibility::AutoHide,
    }
}

fn region_desc(d: &LayoutDesc, r: Region) -> &RegionDesc {
    match r {
        Region::Centre => &d.centre,
        Region::Left => &d.left,
        Region::Right => &d.right,
        Region::Bottom => &d.bottom,
    }
}

/// Where each node and panel of a description sits in the nested form.
#[derive(Default)]
struct Paths {
    nodes: HashMap<(RegionName, usize), Vec<usize>>,
    panels: HashMap<(RegionName, usize), (Vec<usize>, usize)>,
}

impl Paths {
    fn node(&self, n: NodeRef) -> Result<NodePath, ShapeError> {
        let r = region_name(n.region);
        let path = self.nodes.get(&(r, n.index)).ok_or(ShapeError)?;
        Ok(NodePath(r, path.clone()))
    }

    fn panel(&self, p: PanelRef) -> Result<PanelPath, ShapeError> {
        let r = region_name(p.region);
        let (path, tab) = self.panels.get(&(r, p.index)).ok_or(ShapeError)?;
        Ok(PanelPath(r, path.clone(), *tab))
    }
}

/// Writes a description as a window of the file, with `profile` its
/// profile's name. Each panel is named by `contexts`; its marks are
/// written as paths.
///
/// # Errors
///
/// [`ShapeError`] for a description whose indices do not make a tree.
pub(crate) fn to_file(
    d: &LayoutDesc,
    profile: Option<String>,
    contexts: &mut dyn Contexts,
) -> Result<WindowFile, ShapeError> {
    let mut paths = Paths::default();
    // The paths first: a mark may name a panel of a later region.
    for r in REGIONS {
        let rd = region_desc(d, r);
        if let Some(root) = rd.root {
            let mut seen = vec![false; rd.nodes.len()];
            locate(rd, region_name(r), root, Vec::new(), &mut seen, &mut paths)?;
        }
    }
    let mut regions = Vec::with_capacity(4);
    for r in REGIONS {
        let rd = region_desc(d, r);
        let root = match rd.root {
            Some(root) => Some(nest(rd, root, 0, &paths, contexts)?),
            None => None,
        };
        regions.push(RegionFile {
            visibility: visibility_file(rd.visibility),
            size: rd.size,
            root,
        });
    }
    let mut regions = regions.into_iter();
    let mut next = || regions.next().ok_or(ShapeError);
    let regions = RegionsFile {
        centre: next()?,
        left: next()?,
        right: next()?,
        bottom: next()?,
    };
    let mut links = LinksFile::default();
    for link in &d.links {
        match *link {
            LinkDesc::Filter { from, to } => links.filters.push(FilterFile {
                driver: paths.panel(from)?,
                driven: paths.panel(to)?,
            }),
            LinkDesc::Target { from, to } => links.targets.push(TargetFile {
                from: paths.panel(from)?,
                to: paths.node(to)?,
            }),
        }
    }
    let mru = match &d.mru {
        Some(mru) => Some(
            mru.iter()
                .map(|n| paths.node(*n))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        None => None,
    };
    Ok(WindowFile {
        profile,
        regions,
        links,
        focus: paths.node(d.focus)?,
        mru,
        navigator: Vec::new(),
        window: None,
        layouts: SavedLayouts::default(),
        dismissed: Dismissals::default(),
        link_browser: None,
        tasks: KeptTasks::default(),
        homes: Homes::default(),
        own_words: OwnWords::default(),
    })
}

/// Records the path of node `n` of `rd` and of everything under it.
fn locate(
    rd: &RegionDesc,
    r: RegionName,
    n: usize,
    path: Vec<usize>,
    seen: &mut [bool],
    paths: &mut Paths,
) -> Result<(), ShapeError> {
    let visited = seen.get_mut(n).ok_or(ShapeError)?;
    if *visited {
        return Err(ShapeError);
    }
    *visited = true;
    match rd.nodes.get(n).ok_or(ShapeError)? {
        NodeDesc::Split { children, .. } => {
            for (i, child) in children.iter().enumerate() {
                let mut under = path.clone();
                under.push(i);
                locate(rd, r, *child, under, seen, paths)?;
            }
        }
        NodeDesc::Tabs { panels, .. } => {
            for (tab, panel) in panels.iter().enumerate() {
                if *panel >= rd.panels.len() {
                    return Err(ShapeError);
                }
                paths.panels.insert((r, *panel), (path.clone(), tab));
            }
        }
    }
    paths.nodes.insert((r, n), path);
    Ok(())
}

/// The nested form of node `n` of `rd`, which [`locate`] walked already.
fn nest(
    rd: &RegionDesc,
    n: usize,
    depth: usize,
    paths: &Paths,
    contexts: &mut dyn Contexts,
) -> Result<NodeFile, ShapeError> {
    if depth > rd.nodes.len() {
        return Err(ShapeError);
    }
    match rd.nodes.get(n).ok_or(ShapeError)? {
        NodeDesc::Split {
            axis,
            children,
            weights,
            ..
        } => {
            if children.len() != weights.len() {
                return Err(ShapeError);
            }
            let children = children
                .iter()
                .zip(weights)
                .map(|(child, weight)| {
                    Ok(ChildFile {
                        weight: *weight,
                        node: nest(rd, *child, depth + 1, paths, contexts)?,
                    })
                })
                .collect::<Result<Vec<_>, ShapeError>>()?;
            Ok(NodeFile::Split(SplitFile {
                axis: match axis {
                    Axis::Horizontal => AxisFile::Horizontal,
                    Axis::Vertical => AxisFile::Vertical,
                },
                children,
            }))
        }
        NodeDesc::Tabs {
            panels,
            active,
            collapsed,
            ..
        } => {
            let panels = panels
                .iter()
                .map(|p| {
                    let panel = rd.panels.get(*p).ok_or(ShapeError)?;
                    let mut named = contexts.name(&panel.facts);
                    named.role = Some(RoleFile::of(panel.facts.role));
                    named.opened_by = panel.thread_of.map(|t| paths.panel(t)).transpose()?;
                    named.preview_of = panel.preview_of.map(|v| paths.panel(v)).transpose()?;
                    Ok(named)
                })
                .collect::<Result<Vec<_>, ShapeError>>()?;
            Ok(NodeFile::Tabs(TabsFile {
                active: *active,
                collapsed: *collapsed,
                panels,
            }))
        }
    }
}

/// A window of the file as a description for the core's loader, and the
/// panels of it that cannot be shown here, which the loader drops. Total:
/// a path that names no node or panel becomes an index past the end of its
/// region's table, which the loader refuses; nothing is repaired here.
pub(crate) fn to_desc(w: &WindowFile, contexts: &mut dyn Contexts) -> (LayoutDesc, Vec<PanelRef>) {
    let mut tables = Tables::default();
    let used = roles_by_use(w);
    let regions = [
        (RegionName::Centre, &w.regions.centre),
        (RegionName::Left, &w.regions.left),
        (RegionName::Right, &w.regions.right),
        (RegionName::Bottom, &w.regions.bottom),
    ];
    let mut built: Vec<RegionDesc> = Vec::with_capacity(4);
    let mut marks: Vec<(RegionName, usize, &PanelFile)> = Vec::new();
    let mut unavailable = Vec::new();
    for (r, file) in regions {
        let mut rd = RegionDesc {
            nodes: Vec::new(),
            root: None,
            panels: Vec::new(),
            size: file.size,
            visibility: visibility_of(file.visibility),
        };
        if let Some(root) = &file.root {
            let mut walk = Walk {
                region: r,
                rd: &mut rd,
                tables: &mut tables,
                marks: &mut marks,
                unavailable: &mut unavailable,
                contexts: &mut *contexts,
                used: &used,
            };
            rd_root(&mut walk, root);
        }
        built.push(rd);
    }
    // The marks name panels of any region, so they are set once every
    // region's table is built.
    for (r, index, panel) in marks {
        let at = match r {
            RegionName::Centre => 0,
            RegionName::Left => 1,
            RegionName::Right => 2,
            RegionName::Bottom => 3,
        };
        if let Some(desc) = built.get_mut(at).and_then(|rd| rd.panels.get_mut(index)) {
            desc.thread_of = panel.opened_by.as_ref().map(|p| tables.panel(p));
            desc.preview_of = panel.preview_of.as_ref().map(|p| tables.panel(p));
        }
    }
    let links = w
        .links
        .filters
        .iter()
        .map(|f| LinkDesc::Filter {
            from: tables.panel(&f.driver),
            to: tables.panel(&f.driven),
        })
        .chain(w.links.targets.iter().map(|t| LinkDesc::Target {
            from: tables.panel(&t.from),
            to: tables.node(&t.to),
        }))
        .collect();
    let mru = w
        .mru
        .as_ref()
        .map(|mru| mru.iter().map(|n| tables.node(n)).collect());
    let focus = tables.node(&w.focus);
    let mut built = built.into_iter();
    let mut next = || {
        built.next().unwrap_or_else(|| RegionDesc {
            nodes: Vec::new(),
            root: None,
            panels: Vec::new(),
            size: 0,
            visibility: Visibility::Hidden,
        })
    };
    let desc = LayoutDesc {
        centre: next(),
        left: next(),
        right: next(),
        bottom: next(),
        links,
        focus,
        mru,
    };
    (desc, unavailable)
}

/// The table indices of the nodes and panels of the file, by path.
#[derive(Default)]
struct Tables {
    nodes: HashMap<(RegionName, Vec<usize>), usize>,
    panels: HashMap<(RegionName, Vec<usize>, usize), usize>,
}

impl Tables {
    fn node(&self, n: &NodePath) -> NodeRef {
        NodeRef {
            region: region_of(n.0),
            index: self
                .nodes
                .get(&(n.0, n.1.clone()))
                .copied()
                .unwrap_or(usize::MAX),
        }
    }

    fn panel(&self, p: &PanelPath) -> PanelRef {
        PanelRef {
            region: region_of(p.0),
            index: self
                .panels
                .get(&(p.0, p.1.clone(), p.2))
                .copied()
                .unwrap_or(usize::MAX),
        }
    }
}

/// One region's walk from file to description.
struct Walk<'a, 'f> {
    region: RegionName,
    rd: &'a mut RegionDesc,
    tables: &'a mut Tables,
    marks: &'a mut Vec<(RegionName, usize, &'f PanelFile)>,
    unavailable: &'a mut Vec<PanelRef>,
    contexts: &'a mut dyn Contexts,
    used: &'a HashMap<PanelPath, PanelRole>,
}

fn rd_root<'f>(walk: &mut Walk<'_, 'f>, root: &'f NodeFile) {
    let index = node(walk, root, None, 0, &mut Vec::new());
    walk.rd.root = Some(index);
}

/// Adds `n` and everything under it to the region's tables, parent
/// first, and answers its index. `path` is its path, and is the same
/// again on return.
fn node<'f>(
    walk: &mut Walk<'_, 'f>,
    n: &'f NodeFile,
    parent: Option<usize>,
    depth: usize,
    path: &mut Vec<usize>,
) -> usize {
    let index = walk.rd.nodes.len();
    // A depth past what a `u8` holds is past the core's limit too, and
    // refused there.
    let depth8 = u8::try_from(depth).unwrap_or(u8::MAX);
    walk.tables.nodes.insert((walk.region, path.clone()), index);
    match n {
        NodeFile::Split(split) => {
            walk.rd.nodes.push(NodeDesc::Split {
                parent,
                depth: depth8,
                axis: match split.axis {
                    AxisFile::Horizontal => Axis::Horizontal,
                    AxisFile::Vertical => Axis::Vertical,
                },
                children: Vec::new(),
                weights: Vec::new(),
            });
            let mut children = Vec::with_capacity(split.children.len());
            let mut weights = Vec::with_capacity(split.children.len());
            for (i, child) in split.children.iter().enumerate() {
                path.push(i);
                children.push(node(walk, &child.node, Some(index), depth + 1, path));
                path.pop();
                weights.push(child.weight);
            }
            if let Some(NodeDesc::Split {
                children: c,
                weights: w,
                ..
            }) = walk.rd.nodes.get_mut(index)
            {
                *c = children;
                // A hand-edited file may write any positive weights; the core
                // scales them to its total, and a file kyubi wrote is unchanged.
                *w = normalize_weights(&weights).unwrap_or(weights);
            }
        }
        NodeFile::Tabs(tabs) => {
            let mut panels = Vec::with_capacity(tabs.panels.len());
            for (tab, panel) in tabs.panels.iter().enumerate() {
                let at = walk.rd.panels.len();
                let used_as = walk
                    .used
                    .get(&PanelPath(walk.region, path.clone(), tab))
                    .copied();
                let facts = match walk.contexts.facts(panel, used_as) {
                    Loaded::Shown(facts) => facts,
                    Loaded::Unavailable(facts) => {
                        walk.unavailable.push(PanelRef {
                            region: region_of(walk.region),
                            index: at,
                        });
                        facts
                    }
                };
                walk.rd.panels.push(PanelDesc {
                    facts,
                    group: index,
                    thread_of: None,
                    preview_of: None,
                });
                walk.tables
                    .panels
                    .insert((walk.region, path.clone(), tab), at);
                walk.marks.push((walk.region, at, panel));
                panels.push(at);
            }
            walk.rd.nodes.push(NodeDesc::Tabs {
                parent,
                depth: depth8,
                panels,
                active: tabs.active,
                collapsed: tabs.collapsed,
            });
        }
    }
    index
}
