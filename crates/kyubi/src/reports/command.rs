// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi reports`: lists the reports of freezes and panics, or prints one
//! (D1160).

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;

use kyubi_ui::reports::ReportKind;

use super::{FOLDER, file};
use crate::{authenticate, build_kind, choose_dirs, log_files, refuse};

/// `kyubi reports [<file>]`.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Command {
    data_root: Option<PathBuf>,
    /// The report to print; without one, the reports there are.
    file: Option<PathBuf>,
    from: authenticate::KeySource,
}

/// Parses what follows `reports`.
pub(crate) fn parse(it: &mut impl Iterator<Item = OsString>) -> Result<Command, String> {
    let mut command = Command::default();
    while let Some(arg) = it.next() {
        match arg.to_str() {
            Some("--data-root") => {
                let dir = it.next().ok_or("--data-root needs a directory")?;
                command.data_root = Some(PathBuf::from(dir));
            }
            Some(option) if option.starts_with("--") => {
                if !command.from.take(option, it)? {
                    return Err(
                        "reports takes a file, --data-root <dir>, --key-file <path> and \
                         --passphrase-fd <n>"
                            .to_owned(),
                    );
                }
            }
            _ if command.file.is_none() => command.file = Some(PathBuf::from(arg)),
            _ => return Err("reports takes one file".to_owned()),
        }
    }
    Ok(command)
}

/// Runs `kyubi reports`.
pub(crate) fn run(command: Command) -> ExitCode {
    let out = io::stdout();
    match print(command, &mut out.lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => refuse(&reason),
    }
}

/// What one `kyubi reports` prints, on `out`.
pub(super) fn print(command: Command, out: &mut impl io::Write) -> Result<(), String> {
    let (source, dirs) = choose_dirs(build_kind(), command.data_root)?;
    let folder = dirs.cache.join(FOLDER);
    let Some(path) = command.file else {
        return log_files::print_names(&folder, out)
            .map_err(|e| format!("the reports were not read: {e}"));
    };
    let path = log_files::chosen(&folder, path);
    std::fs::metadata(&path).map_err(|e| format!("the report could not be read: {e}"))?;
    let key = log_files::key(source, &dirs, &command.from)?;
    let report = file::read(&path, String::new(), &key);
    if report.kind == ReportKind::Unreadable {
        return Err(report.text);
    }
    // A reader that has seen enough closes the pipe.
    let _closed = out.write_all(report.text.as_bytes());
    Ok(())
}
