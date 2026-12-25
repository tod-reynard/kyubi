// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Log files on a real disk. Expected values come from the layout in the
//! module's documentation and from D635's text.

use std::path::PathBuf;

use super::*;
use crate::storage::{AcctId, SecretName, SecretStore as _};

struct TempFile(PathBuf);

impl TempFile {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("kyubi-log-{}", AcctId::new_random())))
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _removed = std::fs::remove_file(&self.0);
    }
}

fn key(byte: u8) -> LogKey {
    LogKey(SecretKey::copied(&[byte; 32]))
}

fn lines(range: std::ops::Range<usize>) -> Vec<String> {
    range.map(|n| format!("{{\"n\":{n}}}")).collect()
}

/// Three frames of one line, and the last one unless `open`.
fn written(open: bool) -> TempFile {
    let file = TempFile::new();
    let mut writer = LogWriter::begin(&file.0, &key(1)).expect("begun");
    for n in 0..3 {
        writer.add(&lines(n..n + 1)).expect("added");
    }
    let length = std::fs::metadata(&file.0).expect("there").len();
    assert_eq!(writer.written(), length, "the length it says");
    if !open {
        writer.close().expect("closed");
    }
    file
}

/// All that is read before the end or an error, and that.
fn read_all(path: &Path, key: &LogKey) -> (String, Result<LogEnd, LogReadError>) {
    let mut text = String::new();
    let end = read(path, key, |part| text.push_str(part));
    (text, end)
}

const WHOLE: &str = "{\"n\":0}\n{\"n\":1}\n{\"n\":2}\n";
/// A frame with one of the lines above.
const FRAME: usize = HEAD_LEN + "{\"n\":0}\n".len() + 16;

#[test]
fn what_is_written_is_read() {
    let file = written(false);
    let (text, end) = read_all(&file.0, &key(1));
    assert_eq!(text, WHOLE);
    assert!(matches!(end, Ok(LogEnd::Closed)), "{end:?}");
    assert_eq!(kind(&file.0).expect("looked"), LogFileKind::Known);

    let bytes = std::fs::read(&file.0).expect("read");
    assert_eq!(&bytes[..8], b"KYL1\x01\x01\0\0");
    assert_eq!(bytes.len(), HEADER_LEN + 3 * FRAME + HEAD_LEN + 16);
    assert!(!bytes.windows(4).any(|w| w == b"\"n\":"), "no plain text");
}

/// A run that crashed, and a disk that kept part of a frame.
#[test]
fn a_file_without_its_end_is_read_as_far_as_it_goes() {
    let file = written(true);
    let (text, end) = read_all(&file.0, &key(1));
    assert_eq!(text, WHOLE);
    assert!(matches!(end, Ok(LogEnd::NotClosed)), "{end:?}");

    let whole = std::fs::read(&file.0).expect("read");
    for cut in 1..FRAME {
        std::fs::write(&file.0, &whole[..whole.len() - cut]).expect("cut");
        let (text, end) = read_all(&file.0, &key(1));
        assert_eq!(text, "{\"n\":0}\n{\"n\":1}\n");
        assert!(matches!(end, Ok(LogEnd::CutShort)), "{cut}: {end:?}");
    }
}

/// Every byte counts: one changed anywhere gives an error, and nothing after
/// it is read.
#[test]
fn a_changed_file_is_refused() {
    let file = written(false);
    let whole = std::fs::read(&file.0).expect("read");
    for at in 0..whole.len() {
        let mut changed = whole.clone();
        changed[at] ^= 1;
        std::fs::write(&file.0, &changed).expect("changed");
        let (text, end) = read_all(&file.0, &key(1));
        // A length that grew past the file's end reads as a cut.
        let fine = matches!(end, Err(_) | Ok(LogEnd::CutShort));
        assert!(fine, "byte {at}: {end:?}");
        assert!(WHOLE.starts_with(&text), "byte {at}: {text}");
    }
}

#[test]
fn frames_do_not_move() {
    let file = written(false);
    let whole = std::fs::read(&file.0).expect("read");
    let (a, b) = (HEADER_LEN, HEADER_LEN + FRAME);
    let mut swapped = whole.clone();
    swapped[a..b].copy_from_slice(&whole[b..b + FRAME]);
    swapped[b..b + FRAME].copy_from_slice(&whole[a..b]);
    std::fs::write(&file.0, &swapped).expect("swapped");
    let (text, end) = read_all(&file.0, &key(1));
    assert_eq!(text, "");
    assert!(
        matches!(end, Err(LogReadError::Refused(FrameRefusal::Number))),
        "{end:?}"
    );

    // The same frame of another file, with the number that is due.
    let other = written(false);
    let mut mixed = std::fs::read(&other.0).expect("read");
    mixed[a..b].copy_from_slice(&whole[a..b]);
    std::fs::write(&other.0, &mixed).expect("mixed");
    let (_, end) = read_all(&other.0, &key(1));
    assert!(matches!(end, Err(LogReadError::Closed)), "{end:?}");

    let mut longer = whole.clone();
    longer.extend_from_slice(&whole[a..b]);
    std::fs::write(&file.0, &longer).expect("longer");
    let (_, end) = read_all(&file.0, &key(1));
    assert!(
        matches!(end, Err(LogReadError::Refused(FrameRefusal::AfterTheLast))),
        "{end:?}"
    );
}

#[test]
fn another_installations_key_opens_nothing() {
    let file = written(false);
    let (text, end) = read_all(&file.0, &key(2));
    assert_eq!(text, "");
    assert!(matches!(end, Err(LogReadError::Closed)), "{end:?}");
}

/// Much at once is spread over frames, and no line is cut.
#[test]
fn a_flood_of_lines_takes_several_frames() {
    let file = TempFile::new();
    let mut writer = LogWriter::begin(&file.0, &key(1)).expect("begun");
    let flood: Vec<String> = (0..9).map(|n| format!("{n}").repeat(100_000)).collect();
    writer.add(&flood).expect("added");
    writer.add(&[]).expect("nothing to add");
    writer.close().expect("closed");
    let mut frames = 0;
    let mut text = String::new();
    let end = read(&file.0, &key(1), |part| {
        frames += 1;
        assert!(part.ends_with('\n'));
        text.push_str(part);
    });
    assert!(matches!(end, Ok(LogEnd::Closed)), "{end:?}");
    assert_eq!(text.lines().collect::<Vec<_>>(), flood);
    assert!(frames > 1);
}

/// The log's key comes from the state key and is not it.
#[test]
fn the_log_key_follows_the_state_key() {
    let dir = std::env::temp_dir().join(format!("kyubi-log-key-{}", AcctId::new_random()));
    let store = crate::storage::FileStore::new(&dir).expect("a store");
    let state = StateKey::create(&store).expect("a state key");
    let raw = store.get(SecretName::StateKey).expect("read").expect("it");
    assert_eq!(*LogKey::of(&state).0, *LogKey::of(&state).0);
    assert_ne!(LogKey::of(&state).0.as_slice(), raw.as_slice());
    std::fs::remove_dir_all(dir).expect("removed");
}
