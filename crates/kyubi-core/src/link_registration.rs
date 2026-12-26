// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What is written into the system, and taken back, so that it hands `matrix:` and
//! `kyubi:` links to Kyubi.
//!
//! Component 141 of [verification.md](../../../docs/verification.md),
//! properties KL-18 to KL-20 and KL-22 (D712).
//!
//! The system has three things. One entry describes the program, with its
//! command, and both schemes share it: `kyubi-links.desktop`, or `Kyubi.Link`
//! and what leads to it. Each scheme has a list of the programs that the user
//! can choose from, on which Kyubi is or is not. And each scheme has the program
//! that opens it now. [`register_program`] decides about the first,
//! [`register_scheme`] about the other two. [`whose`] says of what the system has in
//! each place whether it is Kyubi's, from what stands there; where it is another
//! program's, or may be, no answer touches it. What is written is
//! [`crate::link_command`]'s and [`crate::link_list`]'s.
//!
//! On Windows a program can be on a list without a change of what opens the links. On
//! Linux it cannot: where the user has chosen no default, the first of the user's list
//! opens them, before every program that is only named by its own desktop file. So
//! there Kyubi puts itself nowhere while another program is named for the scheme.
use crate::dirs::RootSource;
#[cfg(verus_only)]
use crate::link_command::spec_is_command;
use crate::link_command::{LinkSystem, is_link_command};
#[cfg(verus_only)]
use crate::link_list::{DESKTOP_FILE, spec_others};
#[cfg(verus_only)]
use crate::outside_link::spec_takes_part;
use crate::outside_link::takes_part;
use vstd::prelude::*;

verus! {

/// KL-22. A place in the system where Kyubi writes. Of all but the last the name is
/// Kyubi's alone.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EntryName {
    /// `Classes\Kyubi.Link`, which holds the command.
    KyubiLink,
    /// A value of `Kyubi\Capabilities`.
    Capabilities,
    /// The value `Kyubi` of `RegisteredApplications`.
    RegisteredApplication,
    /// `kyubi-links.desktop`.
    DesktopFile,
    /// The user's `Classes\kyubi` or `Classes\matrix`, which any program that opens
    /// the scheme's links writes.
    SchemeClass,
}

/// KL-22. What stands in such a place.
#[derive(Clone, Copy)]
pub enum Held<'a> {
    /// Nothing: the place does not exist.
    Missing,
    /// This text: the command, for the two that hold one; else the value, or the
    /// file's whole text.
    Text {
        /// The text.
        text: &'a str,
    },
    /// Something whose text is not known: it has no command, or could not be read.
    Unknown,
    /// A file that is a link to another file, which is somebody else's to change.
    Symlink,
}

/// What stands in a place, as a spec value.
pub ghost enum HeldModel {
    /// Nothing.
    Missing,
    /// This text.
    Text {
        /// The text.
        text: Seq<char>,
    },
    /// Something whose text is not known.
    Unknown,
    /// A file that is a link to another file.
    Symlink,
}

impl View for Held<'_> {
    type V = HeldModel;

    open spec fn view(&self) -> HeldModel {
        match self {
            Held::Missing => HeldModel::Missing,
            Held::Text { text } => HeldModel::Text { text: text@ },
            Held::Unknown => HeldModel::Unknown,
            Held::Symlink => HeldModel::Symlink,
        }
    }
}

/// KL-18, KL-22. Whose is what the system has in one place.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// Nobody's: there is nothing.
    Missing,
    /// This program's, as it would write it.
    Right,
    /// Kyubi's, but not as this program would write it, such as one with the path of a
    /// Kyubi that was moved.
    Differs,
    /// Another program's, or not known to be Kyubi's.
    Other,
}

/// KL-18. The Kyubi that would register, and whether it can.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Registrar {
    /// The system it runs on.
    pub system: LinkSystem,
    /// Where its directories come from.
    pub source: RootSource,
    /// Whether it is an automation session.
    pub automation: bool,
    /// Whether the system's entries are the user's to change. Not where the user's
    /// `mimeapps.list` is a link to another file, cannot be read, or is not UTF-8: such
    /// a list is never written back. Of a `kyubi-links.desktop` that is not Kyubi's to
    /// change the program's entry says so.
    pub changeable: bool,
    /// Whether its command can be written ([`crate::link_command::link_command`]).
    /// Where not, it does as if its settings were off.
    pub command: bool,
}

/// KL-18. What to do with one of the system's entries.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Nothing.
    Keep,
    /// Write Kyubi's, as this program writes it.
    Write,
    /// Remove Kyubi's.
    Remove,
}

/// KL-18. What to do for one scheme.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SchemeSteps {
    /// With Kyubi's place among the programs that the user can choose from.
    pub choice: Step,
    /// With what opens the scheme's links.
    pub opener: Step,
    /// Whether the settings say that these links are another program's, though the user
    /// has turned them on for Kyubi; on Linux with how to choose Kyubi.
    pub other_opens: bool,
}

/// KL-22. A text that may not be there.
pub open spec fn spec_known(text: Option<&str>) -> Option<Seq<char>> {
    match text {
        Some(text) => Some(text@),
        None => None,
    }
}

/// KL-22. Whether what stands under a name is Kyubi's by the name.
pub closed spec fn spec_by_name(name: EntryName) -> bool {
    match name {
        EntryName::KyubiLink => true,
        EntryName::Capabilities => true,
        EntryName::RegisteredApplication => true,
        EntryName::DesktopFile => true,
        EntryName::SchemeClass => false,
    }
}

/// KL-22. Whose an entry is.
pub closed spec fn spec_whose(
    name: EntryName,
    held: HeldModel,
    ours: Option<Seq<char>>,
    before: Option<Seq<char>>,
) -> Entry {
    match held {
        HeldModel::Missing => Entry::Missing,
        HeldModel::Symlink => Entry::Other,
        HeldModel::Unknown => if spec_by_name(name) {
            Entry::Differs
        } else {
            Entry::Other
        },
        HeldModel::Text { text } => if spec_by_name(name) {
            if ours == Some(text) {
                Entry::Right
            } else {
                Entry::Differs
            }
        } else if text.len() == 0 {
            Entry::Other
        } else if ours == Some(text) {
            Entry::Right
        } else if before == Some(text) && spec_is_command(text) {
            Entry::Differs
        } else {
            Entry::Other
        },
    }
}

/// KL-18. Whether this Kyubi may change what the system has: it takes part (KL-21), and
/// the entries can be changed.
pub closed spec fn spec_may(who: Registrar) -> bool {
    spec_takes_part(who.source, who.automation) && who.changeable
}

/// KL-18. What to do with an entry of a Kyubi that may change it. `on` says whether it
/// should be there, and `free` whether Kyubi may write one where there is none.
pub closed spec fn spec_step(on: bool, entry: Entry, free: bool) -> Step {
    match entry {
        Entry::Missing => if on && free {
            Step::Write
        } else {
            Step::Keep
        },
        Entry::Right => if on {
            Step::Keep
        } else {
            Step::Remove
        },
        Entry::Differs => if on {
            Step::Write
        } else {
            Step::Remove
        },
        Entry::Other => Step::Keep,
    }
}

/// KL-18. What to do for one scheme. Nothing where the entry that describes the
/// program, to which both others lead, is somebody else's.
pub closed spec fn spec_register_scheme(
    who: Registrar,
    wanted: bool,
    program: Entry,
    choice: Entry,
    opener: Entry,
    another: bool,
) -> SchemeSteps {
    let on = wanted && who.command;
    if !spec_may(who) || program is Other {
        SchemeSteps { choice: Step::Keep, opener: Step::Keep, other_opens: false }
    } else {
        SchemeSteps {
            choice: spec_step(on, choice, who.system is Windows || !another),
            opener: spec_step(on, opener, !another),
            other_opens: on && (opener is Other || another && (who.system is Windows
                || opener is Missing)),
        }
    }
}

/// KL-18. What to do with the entry that describes the program.
pub closed spec fn spec_register_program(
    who: Registrar,
    matrix: bool,
    kyubi: bool,
    entry: Entry,
) -> Step {
    if spec_may(who) {
        spec_step((matrix || kyubi) && who.command, entry, true)
    } else {
        Step::Keep
    }
}

/// KL-19. An entry after a step.
pub open spec fn spec_after(entry: Entry, step: Step) -> Entry {
    match step {
        Step::Keep => entry,
        Step::Write => Entry::Right,
        Step::Remove => Entry::Missing,
    }
}

/// KL-19. What makes a program open a scheme's links after a run of answers done, each
/// for the Kyubi that asked, whether the setting is on, and the program's entry then,
/// the first one first. `another` says whether another program would open them all the
/// while.
pub closed spec fn spec_opener_run(
    opener: Entry,
    another: bool,
    changes: Seq<(Registrar, bool, Entry)>,
) -> Entry
    decreases changes.len(),
{
    if changes.len() == 0 {
        opener
    } else {
        let before = spec_opener_run(opener, another, changes.drop_last());
        let (who, wanted, program) = changes.last();
        spec_after(
            before,
            spec_register_scheme(who, wanted, program, Entry::Missing, before, another).opener,
        )
    }
}

/// KL-19. The programs that a Linux system has for a scheme, by the files that name
/// them, in the order in which the
/// [specification](https://specifications.freedesktop.org/mime-apps/latest/) and `GLib`
/// look for the one that opens a link: every default before every association, and in
/// each the files in their order.
pub ghost struct LinuxPrograms {
    /// The defaults of the files before the user's list, such as a desktop's own.
    pub defaults_before: Seq<Seq<char>>,
    /// The defaults of the user's list.
    pub defaults: Seq<Seq<char>>,
    /// The defaults of the files after it.
    pub defaults_after: Seq<Seq<char>>,
    /// The programs that the user's list adds.
    pub added: Seq<Seq<char>>,
    /// The programs that other lists add, and those whose own desktop files name the
    /// scheme.
    pub rest: Seq<Seq<char>>,
}

impl LinuxPrograms {
    /// All of them, in that order.
    pub open spec fn all(self) -> Seq<Seq<char>> {
        self.defaults_before + self.defaults + self.defaults_after + self.added + self.rest
    }
}

/// KL-19. The first program that is there. `there` says which are: a list can name one
/// that is gone.
pub open spec fn spec_first_there(
    programs: Seq<Seq<char>>,
    there: spec_fn(Seq<char>) -> bool,
) -> Option<Seq<char>>
    decreases programs.len(),
{
    if programs.len() == 0 {
        None
    } else if there(programs[0]) {
        Some(programs[0])
    } else {
        spec_first_there(programs.skip(1), there)
    }
}

/// KL-19. Whose Kyubi's place in a list is, as [`crate::link_list::listed`] says it.
pub open spec fn spec_listed(programs: Seq<Seq<char>>) -> Entry {
    if programs.contains(DESKTOP_FILE@) {
        Entry::Right
    } else {
        Entry::Missing
    }
}

/// KL-19. A list after a step, as [`crate::link_list::put_in`] and
/// [`crate::link_list::take_out`] do it.
pub open spec fn spec_list_after(programs: Seq<Seq<char>>, step: Step) -> Seq<Seq<char>> {
    match step {
        Step::Keep => programs,
        Step::Write => programs.push(DESKTOP_FILE@),
        Step::Remove => spec_others(programs),
    }
}

/// KL-19. What a Linux system has after a Kyubi has asked and done the answer. Another
/// program is named where one of all is not Kyubi's.
pub closed spec fn spec_linux_after(
    programs: LinuxPrograms,
    who: Registrar,
    wanted: bool,
    program: Entry,
) -> LinuxPrograms {
    let steps = spec_register_scheme(
        Registrar { system: LinkSystem::Linux, ..who },
        wanted,
        program,
        spec_listed(programs.added),
        spec_listed(programs.defaults),
        exists|k: int|
            0 <= k < programs.all().len() && #[trigger] programs.all()[k] != DESKTOP_FILE@,
    );
    LinuxPrograms {
        defaults: spec_list_after(programs.defaults, steps.opener),
        added: spec_list_after(programs.added, steps.choice),
        ..programs
    }
}

/// Says whose is what the system has in one place, from the place's `name`, what
/// stands there, what this program would write there, and the command that
/// `Classes\Kyubi.Link` had `before` any step was taken in this start or change of a
/// setting, which only [`EntryName::SchemeClass`] looks at. `ours` is nothing where
/// this program's command cannot be written. For [`EntryName::DesktopFile`] it is the
/// text of [`crate::link_command::link_desktop_file`], and for the two that hold a
/// command that of [`crate::link_command::link_command`].
///
/// - KL-22: a file that is a link to another file is somebody else's, whatever its
///   name. Under a name of Kyubi's own everything else is Kyubi's, and right where it is
///   what this program would write. In the user's `Classes\kyubi` and
///   `Classes\matrix` only the command counts: right where it is this program's, and
///   Kyubi's where it is the one that `Classes\Kyubi.Link` had before and is one that a
///   Kyubi writes (KL-23). All else there is somebody else's, also where there is no
///   command, an empty one, or one that cannot be read, and where only a letter's case
///   differs.
/// - KL-20: the function has no precondition and never panics.
pub fn whose(name: EntryName, held: Held<'_>, ours: Option<&str>, before: Option<&str>) -> (entry:
    Entry)
    ensures
        entry == spec_whose(name, held@, spec_known(ours), spec_known(before)),
        // KL-22, a second time.
        entry is Missing <==> held is Missing,
        entry is Right <==> held@ is Text && ours is Some && held@->text == ours->0@ && (
        name is SchemeClass ==> held@->text.len() > 0),
        entry is Other <==> held is Symlink || name is SchemeClass && !(held is Missing) && !(
        held@ is Text && held@->text.len() > 0 && ((ours is Some && held@->text == ours->0@) || (
        before is Some && held@->text == before->0@ && spec_is_command(before->0@)))),
{
    match held {
        Held::Missing => Entry::Missing,
        Held::Symlink => Entry::Other,
        Held::Unknown => if by_name(name) {
            Entry::Differs
        } else {
            Entry::Other
        },
        Held::Text { text } => {
            let right = is_text(ours, text);
            if by_name(name) {
                if right {
                    Entry::Right
                } else {
                    Entry::Differs
                }
            } else if text.is_empty() {
                Entry::Other
            } else if right {
                Entry::Right
            } else if is_text(before, text) && is_link_command(text) {
                Entry::Differs
            } else {
                Entry::Other
            }
        },
    }
}

// KL-22. Whether what stands under a name is Kyubi's by the name.
fn by_name(name: EntryName) -> (is: bool)
    ensures
        is == spec_by_name(name),
{
    !matches!(name, EntryName::SchemeClass)
}

// Whether a text that may not be there is this one.
fn is_text(known: Option<&str>, text: &str) -> (is: bool)
    ensures
        is <==> spec_known(known) == Some(text@),
{
    match known {
        Some(known) => *known == *text,
        None => false,
    }
}

/// Says what to do for one scheme, `matrix:` or `kyubi:`, at the start and when its
/// setting changes, from `who` asks and whether the setting is on (`wanted`). `program`
/// is the entry that describes the program and to which the other two lead, as [`whose`]
/// says it: of `kyubi-links.desktop`, or of `Classes\Kyubi.Link`. It may be asked before
/// [`register_program`]'s step or after it, which makes no difference here. `choice` is
/// Kyubi's place among the programs that the user can choose from. `opener` is the place
/// where Kyubi writes that it opens the links: the user's class of the scheme on
/// Windows, and on Linux Kyubi's own mention among the defaults of the user's list.
/// `another` says on Windows whether another program would open such a link now, by
/// whatever key, whoever chose it; and on Linux whether another program is named for
/// the scheme, by whatever file, there or not
/// ([`crate::link_list::another_in_list`], [`crate::link_list::another_in_desktop_file`]).
/// The shell writes the program's entry ([`register_program`]) before these and removes
/// it after them.
///
/// - KL-18: what belongs to another program is never written over or removed. Where
///   this Kyubi takes no part, or the entries cannot be changed, nothing is done. Nor is
///   anything done, with the setting on or off, where the program's entry is another's,
///   such as a `kyubi-links.desktop` that is a link to another file: what would lead
///   there starts something that Kyubi does not know. On Windows that never is, since
///   `Classes\Kyubi.Link` is Kyubi's by its name and is no file (KL-22). A Kyubi whose
///   command cannot be written does what it does with the setting off. With the setting
///   on, what opens the links is written where there is nothing and `another` is no, and
///   so is, on Linux, Kyubi's place among the programs; on Windows that is written
///   wherever it is missing. An own entry that differs is written anew. With the setting
///   off, both are removed where they are Kyubi's, whatever `another` is. What is as it
///   should be is not written again, and stays when another program comes later.
/// - KL-20: the function has no precondition and never panics.
pub fn register_scheme(
    who: Registrar,
    wanted: bool,
    program: Entry,
    choice: Entry,
    opener: Entry,
    another: bool,
) -> (steps: SchemeSteps)
    ensures
        steps == spec_register_scheme(who, wanted, program, choice, opener, another),
        // What follows is said by the answer.
        !(who.source is PlatformDefaults) || who.automation || !who.changeable
            ==> steps.choice is Keep && steps.opener is Keep && !steps.other_opens,
        program is Other ==> steps.choice is Keep && steps.opener is Keep && !steps.other_opens,
        choice is Other ==> steps.choice is Keep,
        opener is Other ==> steps.opener is Keep,
        opener is Missing && another ==> steps.opener is Keep,
        who.system is Linux && choice is Missing && another ==> steps.choice is Keep,
        !who.command ==> !(steps.choice is Write) && !(steps.opener is Write) && !steps.other_opens,
        who.source is PlatformDefaults && !who.automation && who.changeable && !(program is Other)
            ==> {
            &&& steps.choice is Write <==> wanted && who.command && (choice is Differs
                || choice is Missing && (who.system is Windows || !another))
            &&& steps.choice is Remove <==> !(wanted && who.command) && (choice is Right
                || choice is Differs)
            &&& steps.opener is Write <==> wanted && who.command && (opener is Differs
                || opener is Missing && !another)
            &&& steps.opener is Remove <==> !(wanted && who.command) && (opener is Right
                || opener is Differs)
            &&& steps.other_opens <==> wanted && who.command && match who.system {
                LinkSystem::Windows => another || opener is Other,
                LinkSystem::Linux => opener is Other || opener is Missing && another,
            }
        },
{
    if !may(who) || matches!(program, Entry::Other) {
        return SchemeSteps { choice: Step::Keep, opener: Step::Keep, other_opens: false };
    }
    let on = wanted && who.command;
    let windows = matches!(who.system, LinkSystem::Windows);
    let in_the_way = another && (windows || matches!(opener, Entry::Missing));
    SchemeSteps {
        choice: step(on, choice, windows || !another),
        opener: step(on, opener, !another),
        other_opens: on && (matches!(opener, Entry::Other) || in_the_way),
    }
}

// KL-18. Whether this Kyubi may change what the system has.
fn may(who: Registrar) -> (may: bool)
    ensures
        may == spec_may(who),
{
    takes_part(who.source, who.automation) && who.changeable
}

// KL-18. What to do with an entry of a Kyubi that may change it. `on` says whether it
// should be there, and `free` whether Kyubi may write one where there is none.
fn step(on: bool, entry: Entry, free: bool) -> (step: Step)
    ensures
        step == spec_step(on, entry, free),
{
    match entry {
        Entry::Missing => if on && free {
            Step::Write
        } else {
            Step::Keep
        },
        Entry::Right => if on {
            Step::Keep
        } else {
            Step::Remove
        },
        Entry::Differs => if on {
            Step::Write
        } else {
            Step::Remove
        },
        Entry::Other => Step::Keep,
    }
}

/// Says what to do with an entry that describes the program and that both schemes
/// lead to, from the two settings, `matrix` and `kyubi`, and whose the system has
/// there. On Windows `Classes\Kyubi.Link` and the value of `RegisteredApplications` are
/// asked about one by one.
///
/// - KL-18: where this Kyubi may change the entries, it is written where a setting is
///   on, its command can be written, and it is missing or differs; and removed where it
///   is Kyubi's and both settings are off or its command cannot be written. So one
///   setting that is turned off leaves the entry to the other. Another program that is
///   named for the scheme changes nothing about it: the entry names no scheme, and the
///   user can only choose Kyubi where it is there.
/// - KL-20: the function has no precondition and never panics.
pub fn register_program(who: Registrar, matrix: bool, kyubi: bool, entry: Entry) -> (step: Step)
    ensures
        step == spec_register_program(who, matrix, kyubi, entry),
        // What follows is said by the answer.
        !(who.source is PlatformDefaults) || who.automation || !who.changeable ==> step is Keep,
        step is Write <==> who.source is PlatformDefaults && !who.automation && who.changeable
            && who.command && (matrix || kyubi) && (entry is Missing || entry is Differs),
        step is Remove <==> who.source is PlatformDefaults && !who.automation && who.changeable && (
        !who.command || !matrix && !kyubi) && (entry is Right || entry is Differs),
{
    if may(who) {
        step((matrix || kyubi) && who.command, entry, true)
    } else {
        Step::Keep
    }
}

/// KL-19. Doing what the answer says is enough: asked again with the same setting,
/// nothing is left to do, so no start writes what an earlier one wrote.
pub proof fn lemma_kl19_the_second_time_does_nothing(
    who: Registrar,
    matrix: bool,
    kyubi: bool,
    program: Entry,
    choice: Entry,
    opener: Entry,
    another: bool,
)
    ensures
        ({
            let steps = spec_register_scheme(who, matrix, program, choice, opener, another);
            let again = spec_register_scheme(
                who,
                matrix,
                spec_after(program, spec_register_program(who, matrix, kyubi, program)),
                spec_after(choice, steps.choice),
                spec_after(opener, steps.opener),
                another,
            );
            again.choice is Keep && again.opener is Keep && again.other_opens == steps.other_opens
        }),
        spec_register_program(
            who,
            matrix,
            kyubi,
            spec_after(program, spec_register_program(who, matrix, kyubi, program)),
        ) is Keep,
{
}

/// KL-19. After any number of starts and changes of the setting, another program's
/// entry is still there; and where Kyubi has none and another program opens the
/// scheme's links by whatever file or key, Kyubi still has none. On Windows this is what
/// opens the links, since Kyubi's place among the programs takes nothing from another.
pub proof fn lemma_kl19_another_entry_stays(another: bool, changes: Seq<(Registrar, bool, Entry)>)
    ensures
        spec_opener_run(Entry::Other, another, changes) is Other,
        spec_opener_run(Entry::Missing, true, changes) is Missing,
    decreases changes.len(),
{
    if changes.len() > 0 {
        lemma_kl19_another_entry_stays(another, changes.drop_last());
    }
}

/// KL-19. On Linux, whatever the files name, whichever of the programs are there, whosever
/// `kyubi-links.desktop` is, and whatever Kyubi asks with whatever setting: where another
/// program opens the links, the same one opens them once the answer is done. That holds
/// of each step from every state, so of any number of them, whatever others change in
/// between. All other programs stay in every list, in their order. And where another one
/// is named and Kyubi is not, also one that is gone, nothing is written at all. Nor is it
/// where `kyubi-links.desktop` is somebody else's.
pub proof fn lemma_kl19_another_program_stays(
    programs: LinuxPrograms,
    there: spec_fn(Seq<char>) -> bool,
    who: Registrar,
    wanted: bool,
    program: Entry,
)
    ensures
        ({
            let after = spec_linux_after(programs, who, wanted, program);
            &&& (spec_first_there(programs.all(), there) is Some && spec_first_there(
                programs.all(),
                there,
            ) != Some(DESKTOP_FILE@) ==> spec_first_there(after.all(), there) == spec_first_there(
                programs.all(),
                there,
            ))
            &&& spec_others(after.defaults) == spec_others(programs.defaults)
            &&& spec_others(after.added) == spec_others(programs.added)
            &&& after.defaults_before == programs.defaults_before
            &&& after.defaults_after == programs.defaults_after
            &&& after.rest == programs.rest
            &&& programs.all().len() > 0 && !programs.all().contains(DESKTOP_FILE@) ==> after
                == programs
            &&& program is Other ==> after == programs
        }),
{
    let after = spec_linux_after(programs, who, wanted, program);
    let all = programs.all();
    let another = exists|k: int| 0 <= k < all.len() && #[trigger] all[k] != DESKTOP_FILE@;
    kyubi_alone_changes(programs.defaults);
    kyubi_alone_changes(programs.added);
    if spec_first_there(all, there) is Some && spec_first_there(all, there) != Some(DESKTOP_FILE@) {
        first_is_one_of_them(all, there);
        assert(another);
        let a = programs.defaults_before;
        let ab = a + programs.defaults;
        let abc = ab + programs.defaults_after;
        let abcd = abc + programs.added;
        first_of_two(a, programs.defaults, there);
        first_of_two(ab, programs.defaults_after, there);
        first_of_two(abc, programs.added, there);
        first_of_two(abcd, programs.rest, there);
        let ab2 = a + after.defaults;
        let abc2 = ab2 + programs.defaults_after;
        let abcd2 = abc2 + after.added;
        first_of_two(a, after.defaults, there);
        first_of_two(ab2, programs.defaults_after, there);
        first_of_two(abc2, after.added, there);
        first_of_two(abcd2, programs.rest, there);
        first_without_kyubi(programs.defaults, there);
        first_without_kyubi(programs.added, there);
    }
    if all.len() > 0 && !all.contains(DESKTOP_FILE@) {
        assert(all[0] != DESKTOP_FILE@);
        assert(another);
        let before = programs.defaults_before.len() as int;
        assert forall|k: int| 0 <= k < programs.defaults.len() implies programs.defaults[k]
            != DESKTOP_FILE@ by {
            assert(all[before + k] == programs.defaults[k]);
        }
        let added = before + programs.defaults.len() + programs.defaults_after.len();
        assert forall|k: int| 0 <= k < programs.added.len() implies programs.added[k]
            != DESKTOP_FILE@ by {
            assert(all[added + k] == programs.added[k]);
        }
    }
}

/// What a step does to a list, but for Kyubi's name: nothing.
proof fn kyubi_alone_changes(names: Seq<Seq<char>>)
    ensures
        spec_others(names.push(DESKTOP_FILE@)) == spec_others(names),
        spec_others(spec_others(names)) == spec_others(names),
    decreases names.len(),
{
    reveal(Seq::filter);
    assert(names.push(DESKTOP_FILE@).drop_last() =~= names);
    if names.len() > 0 {
        kyubi_alone_changes(names.drop_last());
        let short = spec_others(names.drop_last());
        if names.last() != DESKTOP_FILE@ {
            assert(short.push(names.last()).drop_last() =~= short);
        }
    }
}

/// The first of them that is there is one of them.
proof fn first_is_one_of_them(names: Seq<Seq<char>>, there: spec_fn(Seq<char>) -> bool)
    ensures
        spec_first_there(names, there) matches Some(first) ==> exists|k: int|
            0 <= k < names.len() && #[trigger] names[k] == first,
    decreases names.len(),
{
    if names.len() > 0 {
        if there(names[0]) {
            assert(names[0] == spec_first_there(names, there)->0);
        } else {
            first_is_one_of_them(names.skip(1), there);
            if spec_first_there(names, there) is Some {
                let k = choose|k: int|
                    0 <= k < names.skip(1).len() && #[trigger] names.skip(1)[k] == spec_first_there(
                        names,
                        there,
                    )->0;
                assert(names[k + 1] == names.skip(1)[k]);
            }
        }
    }
}

/// The first of two lists that follow each other is the first of the one, or else of the
/// other.
proof fn first_of_two(one: Seq<Seq<char>>, two: Seq<Seq<char>>, there: spec_fn(Seq<char>) -> bool)
    ensures
        spec_first_there(one + two, there) == if spec_first_there(one, there) is Some {
            spec_first_there(one, there)
        } else {
            spec_first_there(two, there)
        },
    decreases one.len(),
{
    if one.len() == 0 {
        assert(one + two =~= two);
    } else {
        assert((one + two)[0] == one[0]);
        assert((one + two).skip(1) =~= one.skip(1) + two);
        first_of_two(one.skip(1), two, there);
    }
}

/// Without Kyubi the first is the same, where it was not Kyubi.
proof fn first_without_kyubi(names: Seq<Seq<char>>, there: spec_fn(Seq<char>) -> bool)
    ensures
        spec_first_there(names, there) != Some(DESKTOP_FILE@) ==> spec_first_there(
            spec_others(names),
            there,
        ) == spec_first_there(names, there),
    decreases names.len(),
{
    reveal(Seq::filter);
    if names.len() > 0 {
        let short = names.drop_last();
        let last = seq![names.last()];
        assert(names =~= short + last);
        first_of_two(short, last, there);
        first_without_kyubi(short, there);
        first_of_two(spec_others(short), last, there);
        assert(spec_others(short).push(names.last()) =~= spec_others(short) + last);
        assert(last.skip(1) =~= Seq::empty());
        assert(spec_first_there(last.skip(1), there) is None);
    }
}

/// KL-19. Turned on and off again, the setting leaves the system as it was before
/// Kyubi first registered: nothing of Kyubi's anywhere, and what makes another program
/// open the links as it was. While it is on, Kyubi opens the links where nothing did,
/// and is among the programs there, and on Windows also where another one opens them.
pub proof fn lemma_kl19_off_after_on_gives_back(who: Registrar, opener: Entry, another: bool)
    requires
        spec_may(who) && who.command,
        opener is Missing || opener is Other,
    ensures
        ({
            let none = Entry::Missing;
            let program = spec_after(none, spec_register_program(who, true, false, none));
            let on = spec_register_scheme(who, true, none, none, opener, another);
            let chosen = spec_after(Entry::Missing, on.choice);
            let opens = spec_after(opener, on.opener);
            let off = spec_register_scheme(who, false, program, chosen, opens, another);
            &&& chosen == if who.system is Windows || !another {
                Entry::Right
            } else {
                Entry::Missing
            }
            &&& opens == if opener is Missing && !another {
                Entry::Right
            } else {
                opener
            }
            &&& spec_after(chosen, off.choice) is Missing
            &&& spec_after(opens, off.opener) == opener
        }),
        ({
            let written = spec_after(
                Entry::Missing,
                spec_register_program(who, true, false, Entry::Missing),
            );
            written is Right && spec_after(
                written,
                spec_register_program(who, false, false, written),
            ) is Missing
        }),
{
}

/// KL-19. With a setting off, or a command that cannot be written, nothing of Kyubi's is
/// left for its scheme, whatever was there, also where another program opens the links;
/// and what leads to the program's entry finds it there: where Kyubi is among a scheme's
/// programs or is what opens its links once all is done, that entry is as this program
/// writes it. Where that entry is somebody else's, all stays as it was. So nothing is
/// ever written that leads to an entry which is not as this program writes it.
pub proof fn lemma_kl19_nothing_leads_nowhere(
    who: Registrar,
    matrix: bool,
    kyubi: bool,
    program: Entry,
    choice: Entry,
    opener: Entry,
    another: bool,
)
    requires
        spec_may(who),
        !(choice is Other),
    ensures
        ({
            let steps = spec_register_scheme(who, matrix, program, choice, opener, another);
            let chosen = spec_after(choice, steps.choice);
            let opens = spec_after(opener, steps.opener);
            let entry = spec_after(program, spec_register_program(who, matrix, kyubi, program));
            let on = matrix && who.command;
            &&& program is Other ==> chosen == choice && opens == opener && entry is Other
            &&& steps.choice is Write || steps.opener is Write ==> entry is Right
            &&& !(program is Other) ==> {
                &&& !on ==> chosen is Missing && (opens is Missing || opens is Other)
                &&& on ==> !(chosen is Differs) && !(opens is Differs) && (opens is Missing
                    ==> another)
                &&& on ==> (chosen is Missing ==> who.system is Linux && another
                    && choice is Missing)
                &&& chosen is Right || opens is Right ==> entry is Right
                &&& !who.command ==> entry is Missing
            }
            // The other scheme's setting is worth the same.
            &&& spec_register_program(who, matrix, kyubi, program) == spec_register_program(
                who,
                kyubi,
                matrix,
                program,
            )
        }),
{
}

/// KL-22, in values, for four commands: this program's, the one of a Kyubi that was
/// moved here, another program's, and one that is not Kyubi's though
/// `Classes\Kyubi.Link` had it. Of the scheme's class the command decides; under
/// Kyubi's names the name does; a file that is a link to another one is never Kyubi's;
/// and a moved Kyubi knows its own class only by what `Classes\Kyubi.Link` had before it
/// was written anew.
pub proof fn lemma_kl22_whose_in_values(ours: Seq<char>, moved: Seq<char>, foreign: Seq<char>)
    requires
        ours.len() > 0 && moved.len() > 0 && foreign.len() > 0,
        spec_is_command(ours) && spec_is_command(moved) && !spec_is_command(foreign),
        ours != moved && ours != foreign && moved != foreign,
    ensures
        ({
            let text = |text: Seq<char>| HeldModel::Text { text };
            let class = |held: HeldModel, before: Option<Seq<char>>|
                spec_whose(EntryName::SchemeClass, held, Some(ours), before);
            let named = |name: EntryName, held: HeldModel|
                spec_whose(name, held, Some(ours), Some(moved));
            &&& class(HeldModel::Missing, Some(moved)) is Missing
            &&& class(text(ours), Some(moved)) is Right
            &&& class(text(ours), None) is Right
            &&& class(text(moved), Some(moved)) is Differs
            &&& class(text(moved), Some(ours)) is Other
            &&& class(text(moved), None) is Other
            &&& class(text(foreign), Some(moved)) is Other
            &&& class(text(foreign), Some(foreign)) is Other
            &&& class(HeldModel::Unknown, Some(moved)) is Other
            &&& class(HeldModel::Symlink, Some(moved)) is Other
            &&& class(text(Seq::empty()), Some(Seq::empty())) is Other
            &&& spec_whose(EntryName::SchemeClass, text(moved), None, Some(moved)) is Differs
            &&& spec_whose(EntryName::SchemeClass, text(foreign), None, None) is Other
            &&& named(EntryName::KyubiLink, HeldModel::Missing) is Missing
            &&& named(EntryName::KyubiLink, text(ours)) is Right
            &&& named(EntryName::KyubiLink, text(moved)) is Differs
            &&& named(EntryName::KyubiLink, HeldModel::Unknown) is Differs
            &&& named(EntryName::Capabilities, text(foreign)) is Differs
            &&& named(EntryName::RegisteredApplication, text(foreign)) is Differs
            &&& named(EntryName::DesktopFile, text(foreign)) is Differs
            &&& named(EntryName::DesktopFile, HeldModel::Symlink) is Other
            &&& named(EntryName::KyubiLink, HeldModel::Symlink) is Other
        }),
{
}

/// KL-18, in values: the cases of D712, each as the setting, Kyubi's place among the
/// programs, what is in the place that opens the links, and `another`, first for Windows
/// and then for Linux, with a program's entry that is as it should be; then with one that
/// is somebody else's; then Kyubis that may not register or cannot write their command,
/// and the program's entry.
pub proof fn lemma_kl18_registrations_in_values()
    ensures
        ({
            let who = Registrar {
                system: LinkSystem::Windows,
                source: RootSource::PlatformDefaults,
                automation: false,
                changeable: true,
                command: true,
            };
            let linux = Registrar { system: LinkSystem::Linux, ..who };
            let steps = |choice: Step, opener: Step, other_opens: bool|
                SchemeSteps { choice, opener, other_opens };
            let on = |choice: Entry, opener: Entry, another: bool|
                spec_register_scheme(who, true, Entry::Right, choice, opener, another);
            let on_linux = |choice: Entry, opener: Entry, another: bool|
                spec_register_scheme(linux, true, Entry::Right, choice, opener, another);
            let off = |choice: Entry, opener: Entry, another: bool|
                spec_register_scheme(who, false, Entry::Right, choice, opener, another);
            let nothing = steps(Step::Keep, Step::Keep, false);
            let removed = steps(Step::Remove, Step::Remove, false);
            // On, where nobody opens them; where another program does by a file of its
            // own, or by the user's class, first and at every later start; and after
            // Kyubi was moved.
            &&& on(Entry::Missing, Entry::Missing, false) == steps(Step::Write, Step::Write, false)
            &&& on(Entry::Missing, Entry::Missing, true) == steps(Step::Write, Step::Keep, true)
            &&& on(Entry::Missing, Entry::Other, true) == steps(Step::Write, Step::Keep, true)
            &&& on(Entry::Right, Entry::Missing, true) == steps(Step::Keep, Step::Keep, true)
            &&& on(Entry::Right, Entry::Other, true) == steps(Step::Keep, Step::Keep, true)
            &&& on(Entry::Right, Entry::Right, false) == nothing
            &&& on(Entry::Differs, Entry::Differs, false) == steps(Step::Write, Step::Write, false)
            &&& on(Entry::Differs, Entry::Other, true) == steps(
                Step::Write,
                Step::Keep,
                true,
            )
            // The user chose another program since, or that one is gone.
            &&& on(Entry::Right, Entry::Right, true) == steps(Step::Keep, Step::Keep, true)
            &&& on(Entry::Right, Entry::Missing, false) == steps(
                Step::Keep,
                Step::Write,
                false,
            )
            // Somebody's class that opens nothing, as after a removal, is left alone.
            &&& on(Entry::Right, Entry::Other, false) == steps(
                Step::Keep,
                Step::Keep,
                true,
            )
            // On Linux: nobody is named; another program is, and Kyubi is put nowhere;
            // it comes later, and what is Kyubi's stays; the user chose it since, or
            // chose Kyubi by hand while it is named.
            &&& on_linux(Entry::Missing, Entry::Missing, false) == steps(
                Step::Write,
                Step::Write,
                false,
            )
            &&& on_linux(Entry::Missing, Entry::Missing, true) == steps(
                Step::Keep,
                Step::Keep,
                true,
            )
            &&& on_linux(Entry::Right, Entry::Right, true) == nothing
            &&& on_linux(Entry::Right, Entry::Missing, true) == steps(Step::Keep, Step::Keep, true)
            &&& on_linux(Entry::Missing, Entry::Right, true) == nothing
            &&& on_linux(Entry::Right, Entry::Missing, false) == steps(
                Step::Keep,
                Step::Write,
                false,
            )
            &&& spec_register_scheme(linux, false, Entry::Right, Entry::Right, Entry::Right, true)
                == removed
            // At the first start there is no `kyubi-links.desktop` yet, or one of a Kyubi
            // that was moved. One that is a link to another file keeps both lists as they
            // are, whether Kyubi is on them or not.
            &&& forall|program: Entry|
                #![trigger spec_register_program(linux, true, true, program)]
                program is Missing || program is Differs ==> spec_register_scheme(
                    linux,
                    true,
                    program,
                    Entry::Missing,
                    Entry::Missing,
                    false,
                ) == steps(Step::Write, Step::Write, false)
            &&& forall|wanted: bool, place: Entry, another: bool| #[trigger]
                spec_register_scheme(linux, wanted, Entry::Other, place, place, another)
                    == nothing
                // Off, as at the first start; after both were Kyubi's; where another
                // program opens them; and after Kyubi was moved.
            &&& off(Entry::Missing, Entry::Missing, false) == nothing
            &&& off(Entry::Missing, Entry::Other, true) == nothing
            &&& off(Entry::Right, Entry::Right, false) == removed
            &&& off(Entry::Right, Entry::Right, true) == removed
            &&& off(Entry::Right, Entry::Other, true) == steps(Step::Remove, Step::Keep, false)
            &&& off(Entry::Differs, Entry::Differs, false)
                == removed
            // Another data directory, an automation session, and a list that is a link.
            &&& forall|other: Registrar, wanted: bool|
                other == (Registrar { source: RootSource::Flag, ..who }) || other == (Registrar {
                    source: RootSource::Environment,
                    ..who
                }) || other == (Registrar { automation: true, ..who }) || other == (Registrar {
                    changeable: false,
                    ..linux
                }) ==> #[trigger] spec_register_scheme(
                    other,
                    wanted,
                    Entry::Differs,
                    Entry::Differs,
                    Entry::Differs,
                    false,
                ) == nothing && spec_register_program(
                    other,
                    wanted,
                    wanted,
                    Entry::Differs,
                ) is Keep
                // A path that cannot be quoted: nothing is written, what is Kyubi's from
                // another path is removed with the setting on too, and all else stays.
            &&& forall|unquoted: Registrar, wanted: bool|
                unquoted == (Registrar { command: false, ..who }) ==> {
                    &&& #[trigger] spec_register_scheme(
                        unquoted,
                        wanted,
                        Entry::Missing,
                        Entry::Missing,
                        Entry::Missing,
                        false,
                    ) == nothing
                    &&& spec_register_scheme(
                        unquoted,
                        wanted,
                        Entry::Differs,
                        Entry::Differs,
                        Entry::Differs,
                        true,
                    ) == removed
                    &&& spec_register_scheme(
                        unquoted,
                        wanted,
                        Entry::Differs,
                        Entry::Differs,
                        Entry::Other,
                        true,
                    ) == steps(Step::Remove, Step::Keep, false)
                    &&& spec_register_program(unquoted, wanted, false, Entry::Missing) is Keep
                    &&& spec_register_program(unquoted, wanted, true, Entry::Differs) is Remove
                    &&& spec_register_program(
                        unquoted,
                        wanted,
                        true,
                        Entry::Other,
                    ) is Keep
                    // On Linux the user's list has only Kyubi's name, with no path.
                    &&& spec_register_scheme(
                        Registrar { command: false, ..linux },
                        wanted,
                        Entry::Right,
                        Entry::Right,
                        Entry::Right,
                        false,
                    ) == removed
                }
                // Both off, one on, the other on; and moved.
            &&& spec_register_program(who, false, false, Entry::Missing) is Keep
            &&& spec_register_program(who, false, false, Entry::Right) is Remove
            &&& spec_register_program(who, true, false, Entry::Missing) is Write
            &&& spec_register_program(who, false, true, Entry::Right) is Keep
            &&& spec_register_program(who, true, true, Entry::Differs) is Write
            &&& spec_register_program(linux, true, true, Entry::Other) is Keep
        }),
{
}

} // verus!
