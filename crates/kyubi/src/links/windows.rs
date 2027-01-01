// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What Windows is told of the links that Kyubi opens
//! ([D712](../../../../docs/architecture.md#decision-records)), all of it
//! under the user's own `Software` key:
//!
//! - `Classes\Kyubi.Link` holds the command;
//! - `Kyubi\Capabilities` names the schemes, and `RegisteredApplications`
//!   leads there, so that the user can choose Kyubi in the system's settings;
//! - `Classes\matrix` and `Classes\kyubi` are what opens such a link where
//!   the user has chosen nothing. Each is written only where nobody has it.
//!
//! The core says whose each entry is and what to do with it
//! (`kyubi_core::link_registration`, `link_command`).

use std::io;

use kyubi_core::link_command::{LinkSystem, link_command};
use kyubi_core::link_registration::{
    Entry, EntryName, Held, Registrar, Step, register_program, register_scheme, whose,
};
use kyubi_platform::LinkOpener;
use kyubi_ui::link_types::{LinkType, LinkTypes};
use windows_registry::Key;

use super::{Told, Wants};

/// The key with the command.
const LINK: &str = r"Classes\Kyubi.Link";
/// Its name, which a scheme of [`ASSOCIATIONS`] leads to.
const LINK_NAME: &str = "Kyubi.Link";
/// Where the command stands in a key of `Classes`.
const COMMAND: &str = r"shell\open\command";
/// What Kyubi says of itself.
const CAPABILITIES: &str = r"Kyubi\Capabilities";
/// The schemes in it.
const ASSOCIATIONS: &str = r"Kyubi\Capabilities\URLAssociations";
/// The programs that the user can choose from, and Kyubi's value there.
const REGISTERED: &str = "RegisteredApplications";
const REGISTERED_NAME: &str = "Kyubi";
/// What that value says.
const REGISTERED_TEXT: &str = r"Software\Kyubi\Capabilities";
/// What marks a key of `Classes` as a scheme.
const IS_SCHEME: &str = "URL Protocol";

/// What the user chose for a scheme in the system's settings, which only the
/// system writes.
const CHOICES: &str = r"Microsoft\Windows\Shell\Associations\UrlAssociations";

/// `ERROR_FILE_NOT_FOUND`, as the registry gives it.
const NOT_THERE: i32 = 0x8007_0002_u32.cast_signed();

/// What stands in one place.
enum Found {
    Nothing,
    Text(String),
    Unknown,
}

impl Found {
    fn held(&self) -> Held<'_> {
        match self {
            Self::Nothing => Held::Missing,
            Self::Text(text) => Held::Text { text },
            Self::Unknown => Held::Unknown,
        }
    }

    /// The text of value `name` of key `path`.
    fn value(software: &Key, path: &str, name: &str) -> Self {
        match software.open(path).and_then(|key| key.get_string(name)) {
            Ok(text) => Self::Text(text),
            Err(e) if e.code().0 == NOT_THERE => Self::Nothing,
            Err(_) => Self::Unknown,
        }
    }

    /// The command of `class`, a key of `Classes`. A key without one is
    /// somebody's all the same.
    fn command(software: &Key, class: &str) -> Self {
        match software.open(class) {
            Err(e) if e.code().0 == NOT_THERE => Self::Nothing,
            Err(_) => Self::Unknown,
            Ok(_) => match Self::value(software, &format!(r"{class}\{COMMAND}"), "") {
                Self::Nothing => Self::Unknown,
                found => found,
            },
        }
    }
}

/// Whether `class` has what marks it as a scheme.
fn is_marked(software: &Key, class: &str) -> bool {
    matches!(Found::value(software, class, IS_SCHEME), Found::Text(_))
}

/// Whether the user chose another program for `scheme` in the system's
/// settings: also one without a command, such as one from the system's store.
fn chose_another(software: &Key, scheme: &str) -> bool {
    match Found::value(
        software,
        &format!(r"{CHOICES}\{scheme}\UserChoice"),
        "ProgId",
    ) {
        Found::Nothing => false,
        Found::Text(chosen) => chosen != LINK_NAME,
        Found::Unknown => true,
    }
}

/// Makes a class that opens links with `command`. The command is written
/// first, since it is what says whose the key is.
fn write_class(software: &Key, class: &str, title: &str, command: &str) -> io::Result<()> {
    software
        .create(format!(r"{class}\{COMMAND}"))?
        .set_string("", command)?;
    let key = software.create(class)?;
    key.set_string("", title)?;
    key.set_string(IS_SCHEME, "")?;
    Ok(())
}

/// Removes a key and all below it, where it is there.
fn remove_key(software: &Key, path: &str) -> io::Result<()> {
    match software.remove_tree(path) {
        Err(e) if e.code().0 != NOT_THERE => Err(e.into()),
        _ => Ok(()),
    }
}

/// Removes value `name` of key `path`, where it is there.
fn remove_value(software: &Key, path: &str, name: &str) -> io::Result<()> {
    let key = match software.options().read().write().open(path) {
        Ok(key) => key,
        Err(e) if e.code().0 == NOT_THERE => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    match key.remove_value(name) {
        Err(e) if e.code().0 != NOT_THERE => Err(e.into()),
        _ => Ok(()),
    }
}

/// One scheme: its name, its key of `Classes`, and what that is called.
struct Scheme {
    name: &'static str,
    class: &'static str,
    title: &'static str,
}

const MATRIX: Scheme = Scheme {
    name: "matrix",
    class: r"Classes\matrix",
    title: "URL:Matrix link",
};
const KYUBI: Scheme = Scheme {
    name: "kyubi",
    class: r"Classes\kyubi",
    title: "URL:Kyubi link",
};

/// What a pass does, in its order.
struct Pass<'a> {
    software: &'a Key,
    who: Registrar,
    /// This program's command.
    command: Option<&'a str>,
    /// The one that `Kyubi.Link` had before this pass.
    before: Option<&'a str>,
    /// Whose `Kyubi.Link` is.
    link: Entry,
    /// What opens a scheme's links now, whoever chose it.
    opener: &'a dyn Fn(&str) -> LinkOpener,
    changed: bool,
}

impl Pass<'_> {
    /// Brings one scheme to `wanted`, and says what came of it.
    fn scheme(&mut self, scheme: &Scheme, wanted: bool) -> io::Result<LinkType> {
        let software = self.software;
        let choice = Found::value(software, ASSOCIATIONS, scheme.name);
        let choice = whose(
            EntryName::Capabilities,
            choice.held(),
            Some(LINK_NAME),
            None,
        );
        let class = Found::command(software, scheme.class);
        // Without its mark a class is not as this program writes it, though
        // the command is its own: a pass was cut short there.
        let (ours, before) = if is_marked(software, scheme.class) {
            (self.command, self.before)
        } else {
            (None, self.command)
        };
        let class = whose(EntryName::SchemeClass, class.held(), ours, before);
        let another = match (self.opener)(scheme.name) {
            LinkOpener::Nobody => false,
            LinkOpener::Command(opens) => {
                Some(opens.as_str()) != self.command && Some(opens.as_str()) != self.before
            }
            LinkOpener::Unknown => true,
        } || chose_another(software, scheme.name);
        let steps = register_scheme(self.who, wanted, self.link, choice, class, another);
        match steps.choice {
            Step::Keep => {}
            Step::Write => software
                .create(ASSOCIATIONS)?
                .set_string(scheme.name, LINK_NAME)?,
            Step::Remove => remove_value(software, ASSOCIATIONS, scheme.name)?,
        }
        match (steps.opener, self.command) {
            (Step::Write, Some(command)) => {
                write_class(software, scheme.class, scheme.title, command)?;
            }
            (Step::Remove, _) => remove_key(software, scheme.class)?,
            _ => {}
        }
        self.changed |= steps.choice != Step::Keep || steps.opener != Step::Keep;
        Ok(if !wanted {
            LinkType::Off
        } else if self.command.is_none() {
            LinkType::NoCommand
        } else if steps.other_opens {
            LinkType::Another
        } else {
            LinkType::Opens
        })
    }
}

/// Makes what is under `software` agree with `wants`, for the Kyubi whose
/// program is `program`, and says what came of it. `opener` says which
/// command opens a scheme's links now.
pub(super) fn register(
    software: &Key,
    program: Option<&str>,
    wants: Wants,
    opener: &dyn Fn(&str) -> LinkOpener,
) -> Told {
    let command = program.and_then(|path| link_command(LinkSystem::Windows, path));
    let command = command.as_deref();
    let found = Found::command(software, LINK);
    let before = match &found {
        Found::Text(text) => Some(text.as_str()),
        _ => None,
    };
    let mut pass = Pass {
        software,
        who: Registrar {
            command: command.is_some(),
            ..wants.who
        },
        command,
        before,
        link: whose(
            EntryName::KyubiLink,
            found.held(),
            command.filter(|_| is_marked(software, LINK)),
            None,
        ),
        opener,
        changed: false,
    };
    let mut types = LinkTypes::default();
    let done = all(&mut pass, wants, &mut types);
    Told {
        types,
        changed: pass.changed,
        done,
    }
}

/// The whole of a pass: what the schemes lead to is there before they do, and
/// goes after them.
fn all(pass: &mut Pass<'_>, wants: Wants, types: &mut LinkTypes) -> io::Result<()> {
    let (software, who) = (pass.software, pass.who);
    let listed = Found::value(software, REGISTERED, REGISTERED_NAME);
    let listed = whose(
        EntryName::RegisteredApplication,
        listed.held(),
        Some(REGISTERED_TEXT),
        None,
    );
    let link = register_program(who, wants.matrix, wants.kyubi, pass.link);
    let listed = register_program(who, wants.matrix, wants.kyubi, listed);
    pass.changed |= link != Step::Keep || listed != Step::Keep;
    if let (Step::Write, Some(command)) = (link, pass.command) {
        write_class(software, LINK, "Kyubi", command)?;
    }
    if listed == Step::Write {
        let about = software.create(CAPABILITIES)?;
        about.set_string("ApplicationName", "Kyubi")?;
        about.set_string("ApplicationDescription", "A Matrix client")?;
    }
    types.matrix = pass.scheme(&MATRIX, wants.matrix)?;
    types.kyubi = pass.scheme(&KYUBI, wants.kyubi)?;
    match listed {
        Step::Keep => {}
        Step::Write => software
            .create(REGISTERED)?
            .set_string(REGISTERED_NAME, REGISTERED_TEXT)?,
        Step::Remove => {
            remove_value(software, REGISTERED, REGISTERED_NAME)?;
            remove_key(software, CAPABILITIES)?;
        }
    }
    if link == Step::Remove {
        remove_key(software, LINK)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use kyubi_core::dirs::RootSource;
    use windows_registry::CURRENT_USER;

    use super::*;

    const PROGRAM: &str = r"C:\Program Files\Kyubi\kyubi.exe";
    const RUNS: &str = r#""C:\Program Files\Kyubi\kyubi.exe" --open-link "%1""#;

    /// A key of a test's own in place of the user's `Software`.
    struct Scratch(String, Key);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = format!(r"Software\KyubiTest-{}-{name}", std::process::id());
            let key = CURRENT_USER.create(&path).expect("a key");
            Self(path, key)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _gone = CURRENT_USER.remove_tree(&self.0);
        }
    }

    fn wants(matrix: bool, kyubi: bool) -> Wants {
        Wants {
            matrix,
            kyubi,
            who: Registrar {
                system: LinkSystem::Windows,
                source: RootSource::PlatformDefaults,
                automation: false,
                changeable: true,
                command: true,
            },
        }
    }

    /// Every key and value below `key`, one a line.
    fn dump(key: &Key, at: &str, out: &mut Vec<String>) {
        for (name, value) in key.values().expect("the values") {
            let text = String::try_from(value).unwrap_or_default();
            out.push(format!("{at}[{name}]={text}"));
        }
        for name in key.keys().expect("the keys") {
            let below = key.open(&name).expect("a key");
            out.push(format!(r"{at}{name}\"));
            dump(&below, &format!(r"{at}{name}\"), out);
        }
    }

    fn all_of(scratch: &Scratch) -> Vec<String> {
        let mut out = Vec::new();
        dump(&scratch.1, "", &mut out);
        out
    }

    /// As Windows does where the user has chosen nothing: the class's command.
    fn by_class(scratch: &Scratch) -> impl Fn(&str) -> LinkOpener + '_ {
        |scheme| match Found::command(&scratch.1, &format!(r"Classes\{scheme}")) {
            Found::Text(text) => LinkOpener::Command(text),
            _ => LinkOpener::Nobody,
        }
    }

    fn run(scratch: &Scratch, program: &str, matrix: bool, kyubi: bool) -> (LinkTypes, bool) {
        let opener = by_class(scratch);
        let told = register(&scratch.1, Some(program), wants(matrix, kyubi), &opener);
        told.done.expect("it is written");
        (told.types, told.changed)
    }

    /// Turned on, Windows finds the command under every name; turned off,
    /// nothing of it is left, and what was there before is.
    #[test]
    fn what_is_turned_on_is_taken_back() {
        let scratch = Scratch::new("back");
        let theirs = scratch.1.create(r"Classes\other").expect("a key");
        theirs.set_string("", "theirs").expect("a value");
        scratch
            .1
            .create(REGISTERED)
            .and_then(|key| key.set_string("Other", "theirs"))
            .expect("a value");
        let before = all_of(&scratch);
        assert_eq!(
            run(&scratch, PROGRAM, false, false),
            (LinkTypes::default(), false)
        );
        assert_eq!(all_of(&scratch), before, "off, nothing is touched");

        let both = LinkTypes {
            matrix: LinkType::Opens,
            kyubi: LinkType::Opens,
        };
        assert_eq!(run(&scratch, PROGRAM, true, true), (both, true));
        let now = all_of(&scratch);
        for class in ["Kyubi.Link", "matrix", "kyubi"] {
            for line in [
                format!(r"Classes\{class}\shell\open\command\[]={RUNS}"),
                format!(r"Classes\{class}\[URL Protocol]="),
            ] {
                assert!(now.contains(&line), "{line} in {now:#?}");
            }
        }
        for line in [
            r"Kyubi\Capabilities\URLAssociations\[matrix]=Kyubi.Link",
            r"Kyubi\Capabilities\URLAssociations\[kyubi]=Kyubi.Link",
            r"RegisteredApplications\[Kyubi]=Software\Kyubi\Capabilities",
        ] {
            assert!(now.iter().any(|have| have == line), "{line} in {now:#?}");
        }
        assert_eq!(run(&scratch, PROGRAM, true, true), (both, false));

        assert!(run(&scratch, PROGRAM, false, true).1);
        assert!(matches!(Found::command(&scratch.1, LINK), Found::Text(_)));
        assert!(run(&scratch, PROGRAM, false, false).1);
        let mut left = all_of(&scratch);
        left.retain(|line| line != r"Kyubi\");
        assert_eq!(left, before);
    }

    /// A Kyubi that was moved knows its own entries, and writes them anew.
    #[test]
    fn a_moved_program_is_written_anew() {
        let scratch = Scratch::new("moved");
        assert!(run(&scratch, PROGRAM, true, true).1);
        let (types, changed) = run(&scratch, r"D:\kyubi.exe", true, true);
        assert_eq!((types.matrix, changed), (LinkType::Opens, true));
        let now = all_of(&scratch);
        assert!(!now.iter().any(|line| line.contains("Program Files")));
        assert!(run(&scratch, r"E:\kyubi.exe", false, false).1);
        assert!(!all_of(&scratch).iter().any(|line| line.contains("open")));
    }

    /// Another program's class stays, whether it opens the links or not, and
    /// Kyubi is among those the user can choose.
    #[test]
    fn another_program_keeps_its_links() {
        let scratch = Scratch::new("another");
        write_class(&scratch.1, MATRIX.class, "theirs", "theirs %1").expect("their class");
        scratch
            .1
            .create(KYUBI.class)
            .expect("one without a command");
        let (types, _) = run(&scratch, PROGRAM, true, true);
        assert_eq!(types.matrix, LinkType::Another);
        assert_eq!(types.kyubi, LinkType::Another);
        let now = all_of(&scratch);
        assert!(now.contains(&r"Classes\matrix\shell\open\command\[]=theirs %1".to_owned()));
        assert!(
            now.contains(&r"Kyubi\Capabilities\URLAssociations\[matrix]=Kyubi.Link".to_owned())
        );
        assert!(run(&scratch, PROGRAM, false, false).1);
        let left = all_of(&scratch);
        assert!(left.contains(&r"Classes\matrix\shell\open\command\[]=theirs %1".to_owned()));
        assert!(left.contains(&r"Classes\kyubi\".to_owned()));
    }

    /// The user chose another program in the system's settings: no class is
    /// made that says otherwise.
    #[test]
    fn what_the_user_chose_goes_before_a_class() {
        let scratch = Scratch::new("chosen");
        let asked = RefCell::new(Vec::new());
        let opener = |scheme: &str| {
            asked.borrow_mut().push(scheme.to_owned());
            LinkOpener::Command("theirs".to_owned())
        };
        let told = register(&scratch.1, Some(PROGRAM), wants(true, false), &opener);
        told.done.expect("it is written");
        assert_eq!(told.types.matrix, LinkType::Another);
        let classes = |scratch: &Scratch| {
            let all = all_of(scratch);
            all.iter().any(|line| line.starts_with(r"Classes\matrix"))
        };
        assert!(!classes(&scratch));
        assert_eq!(*asked.borrow(), ["matrix", "kyubi"]);

        // The system does not say which, or says only the program's name.
        let told = register(&scratch.1, Some(PROGRAM), wants(true, false), &|_| {
            LinkOpener::Unknown
        });
        assert_eq!(told.types.matrix, LinkType::Another);
        assert!(!classes(&scratch));
        let choice = scratch
            .1
            .create(format!(r"{CHOICES}\matrix\UserChoice"))
            .expect("a key");
        choice.set_string("ProgId", "AppX1").expect("a value");
        let (types, _) = run(&scratch, PROGRAM, true, false);
        assert_eq!(types.matrix, LinkType::Another);
        assert!(!classes(&scratch));
        choice.set_string("ProgId", LINK_NAME).expect("a value");
        let (types, _) = run(&scratch, PROGRAM, true, false);
        assert_eq!(types.matrix, LinkType::Opens);
    }

    /// A class that a pass left without its mark is none that opens links, so
    /// the next pass writes it anew.
    #[test]
    fn a_class_without_its_mark_is_written_anew() {
        let scratch = Scratch::new("mark");
        assert!(run(&scratch, PROGRAM, true, true).1);
        let whole = all_of(&scratch);
        for class in [LINK, MATRIX.class] {
            remove_value(&scratch.1, class, IS_SCHEME).expect("it was there");
            assert_ne!(all_of(&scratch), whole);
            let (types, changed) = run(&scratch, PROGRAM, true, true);
            assert_eq!((types.matrix, changed), (LinkType::Opens, true));
            assert_eq!(all_of(&scratch), whole);
        }
    }

    /// Without a command nothing is registered, and what was goes.
    #[test]
    fn a_path_that_cannot_be_written_registers_nothing() {
        let scratch = Scratch::new("path");
        assert!(run(&scratch, PROGRAM, true, true).1);
        let (types, changed) = run(&scratch, r"C:\100%\kyubi.exe", true, true);
        assert_eq!((types.matrix, changed), (LinkType::NoCommand, true));
        assert!(!all_of(&scratch).iter().any(|line| line.contains("open")));
    }
}
