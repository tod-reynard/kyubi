// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The recorder from a thread that is stuck, or panics, to the text of the
//! report. Expected values come from D1160's text.

use std::pin::pin;
use std::task::{Context, Poll, Waker};

use kyubi_core::log_file::LogEnd;
use kyubi_matrix::storage::FileStore;
use kyubi_ui::logs::{FieldValue, LogText, Record};
use kyubi_ui::reports::Reports as _;

use super::*;

/// A harness root, whose keys are in the fixture store.
struct Root {
    dir: PathBuf,
    ring: LogRing,
}

impl Root {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("kyubi-reports-{name}-{}", std::process::id()));
        let _before = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("data")).expect("a root");
        fs::write(dir.join("harness.json"), "{\"homeservers\":[]}").expect("a harness file");
        let ring = LogRing::default();
        ring.push(Record {
            seq: 0,
            time_ms: 1_767_225_600_250,
            level: "info",
            target: "kyubi::a_module".to_owned(),
            name: "an.event".to_owned(),
            spans: vec![("acct".to_owned(), FieldValue::text("acct-seeded"))],
            fields: vec![(
                "user".to_owned(),
                FieldValue::Str(LogText::with_clear(
                    "<mxid::0a1b2c3d>",
                    zeroize::Zeroizing::new("@qz:example.org".to_owned()),
                )),
            )],
        });
        Self { dir, ring }
    }

    fn state_key(&self) -> StateKey {
        let store = FileStore::at(&self.dir.join("data").join("fixture-secrets"));
        match StateKey::read(&store).expect("the store is read") {
            Some(key) => key,
            None => StateKey::create(&store).expect("a state key"),
        }
    }

    /// A recorder that the calling thread is the window of, ready to write.
    fn start(&self) -> Recording {
        let recording =
            Recording::start(self.ring.clone(), &self.dir.join("cache")).expect("threads");
        recording.recorder.unlocked(&self.state_key());
        recording.recorder.set_wanted(true);
        recording
    }

    fn files(&self) -> Vec<String> {
        let listed = log_files::list(&self.dir.join("cache").join(FOLDER)).expect("listed");
        listed
            .iter()
            .map(|name| name.to_str().expect("text").to_owned())
            .collect()
    }

    /// What `kyubi reports` with `words` prints.
    fn printed(&self, words: &[&str]) -> String {
        let mut all: Vec<OsString> = words.iter().map(OsString::from).collect();
        all.extend(["--data-root".into(), self.dir.clone().into_os_string()]);
        let mut out = Vec::new();
        command::parse(&mut all.into_iter())
            .and_then(|command| command::print(command, &mut out))
            .expect("it prints");
        String::from_utf8(out).expect("text")
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _removed = fs::remove_dir_all(&self.dir);
    }
}

fn notices(recording: &mut Recording) -> Vec<Notice> {
    let mut all = Vec::new();
    while let Some(Ok(notice)) = recording
        .notices
        .as_mut()
        .map(channel::UnboundedReceiver::try_recv)
    {
        all.push(notice);
    }
    all
}

/// Where the window hangs.
#[inline(never)]
fn the_window_is_stuck_here(time: Duration) {
    let until = Instant::now() + time;
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        std::thread::park_timeout(left);
    }
    std::hint::black_box(time);
}

/// D1160: a window that answers nothing for more than five seconds leaves one
/// report with the function it was in, and one that answers leaves none.
#[test]
fn a_stuck_window_leaves_a_report() {
    let root = Root::new("stuck");
    let mut recording = root.start();
    let mut window = pin!(recording.watch().expect("a thread"));
    let mut look = || {
        let polled = window
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()));
        assert_eq!(polled, Poll::Pending);
    };
    let answering = |time: Duration, look: &mut dyn FnMut()| {
        let until = Instant::now() + time;
        while Instant::now() < until {
            look();
            std::thread::park_timeout(Duration::from_millis(50));
        }
    };
    answering(Duration::from_millis(1_500), &mut look);
    assert_eq!(root.files(), [] as [String; 0]);
    the_window_is_stuck_here(Duration::from_millis(7_500));
    answering(Duration::from_millis(1_500), &mut look);
    recording.end_within(Duration::from_secs(60));

    let files = root.files();
    let [name] = files.as_slice() else {
        panic!("one report: {files:?}");
    };
    assert!(name.ends_with(".new.kylog"), "the user was not told of it");
    let text = root.printed(&[name]);
    assert!(text.starts_with("Kyubi did not respond\n"), "{text}");
    assert!(text.contains("the_window_is_stuck_here"), "{text}");
    assert!(text.contains("an.event kyubi::a_module"), "{text}");
    assert!(
        text.contains("at least 6 seconds\n") || text.contains("at least 7 seconds\n"),
        "{text}"
    );
    for secret in ["mxid", "@qz", "acct-seeded", "user"] {
        assert!(!text.contains(secret), "{secret}: {text}");
    }
    let told = notices(&mut recording);
    assert!(
        matches!(told.as_slice(), [Notice::Froze { seconds: 6..=7 }]),
        "{told:?}"
    );

    // On the disk nothing of it can be read.
    let raw = fs::read(root.dir.join("cache").join(FOLDER).join(name)).expect("read");
    for word in [&b"stuck"[..], b"an.event", b"freeze", b"linux", b"windows"] {
        assert!(!raw.windows(word.len()).any(|at| at == word));
    }
}

/// The process has one hook, which one test at a time has.
static HOOK: Mutex<()> = Mutex::new(());

fn panic_caught(run: impl FnOnce() + std::panic::UnwindSafe) {
    assert!(std::panic::catch_unwind(run).is_err());
}

fn this_fails(what: Option<&str>) {
    match what {
        Some(what) => panic!("no room {what}"),
        None => panic!("a fixed text"),
    }
}

/// D1160, FZ-5: a panic is written before the thread goes on, with its message
/// only where that quotes nothing, and each place once.
#[test]
fn a_panic_leaves_a_report() {
    let _mine = held(&HOOK);
    let root = Root::new("panic");
    let mut recording = root.start();
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    recording.hook_panics();
    panic_caught(|| this_fails(None));
    let first = root.files();
    panic_caught(|| this_fails(None));
    panic_caught(|| this_fails(Some("!qz:example.org")));
    std::panic::set_hook(before);
    recording.end_within(Duration::from_secs(60));

    assert_eq!(first.len(), 1, "written before the thread went on");
    let files = root.files();
    assert_eq!(files.len(), 2, "each place once: {files:?}");
    let texts: Vec<String> = files.iter().map(|name| root.printed(&[name])).collect();
    assert!(
        texts[0].starts_with("A part of Kyubi failed\n"),
        "{}",
        texts[0]
    );
    assert!(texts[0].contains("Message: a fixed text\n"), "{}", texts[0]);
    // A build for macOS names it without its module, and one without line tables
    // without its file.
    assert!(
        texts[0].contains("this_fails\n") || texts[0].contains("this_fails ("),
        "{}",
        texts[0]
    );
    assert!(texts[0].contains("an.event"), "{}", texts[0]);
    assert!(texts[1].contains("Message: left out"), "{}", texts[1]);
    assert!(!texts[1].contains("example.org") && !texts[1].contains("no room"));
    assert_eq!(notices(&mut recording), [Notice::Panicked; 2]);
}

/// Without a key, and with the setting off, nothing reaches the disk.
#[test]
fn nothing_is_written_unasked_or_without_a_key() {
    let _mine = held(&HOOK);
    let root = Root::new("off");
    for (key, wanted) in [(false, true), (true, false)] {
        let mut recording =
            Recording::start(root.ring.clone(), &root.dir.join("cache")).expect("threads");
        if key {
            recording.recorder.unlocked(&root.state_key());
        }
        recording.recorder.set_wanted(wanted);
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        recording.hook_panics();
        panic_caught(|| panic!("a fixed text"));
        std::panic::set_hook(before);
        recording.end_within(Duration::from_secs(60));
        assert!(!root.dir.join("cache").exists(), "{key} {wanted}");
        assert_eq!(notices(&mut recording), [] as [Notice; 0]);
    }
}

/// The user is told of a report once, and can read and delete it then under
/// the name it had before.
#[test]
fn reports_are_told_of_once_and_deleted() {
    let root = Root::new("told");
    let mut recording = root.start();
    let to_writer = held(&recording.recorder.0.to_writer)
        .clone()
        .expect("a writer");
    for told in [
        Told::Silent {
            first: true,
            after_ms: 5_000,
            calls: Looked::Nothing,
        },
        Told::Over { ms: 6_400 },
        Told::Silent {
            first: true,
            after_ms: 5_000,
            calls: Looked::JustOver,
        },
    ] {
        to_writer.send(told).expect("sent");
    }
    drop(to_writer);
    let recorder = recording.recorder();
    recording.end_within(Duration::from_secs(60));
    assert_eq!(root.files().len(), 2);
    assert_eq!(recorder.all(), None, "the key is gone with the recorder");
    recorder.unlocked(&root.state_key());

    // The one that still lasts is neither shown nor told of.
    let all = recorder.all().expect("read");
    let [over] = all.as_slice() else {
        panic!("one: {all:?}");
    };
    assert_eq!(over.kind, ReportKind::Freeze { seconds: Some(6) });
    assert!(
        over.text.contains("How long: at least 6 seconds\n"),
        "{}",
        over.text
    );
    assert!(over.text.contains("not known: it could not be looked at"));
    recorder.told();
    assert_eq!(untold(&recorder.0.folder).len(), 1);

    assert!(recorder.left().is_empty(), "it is of this run");

    // To the next run it is one that did not end.
    std::thread::park_timeout(Duration::from_millis(20));
    let next = root.start();
    let reader = next.recorder();
    assert_eq!(reader.all().expect("read").len(), 2);
    assert_eq!(reader.left(), [ReportKind::Freeze { seconds: None }]);

    assert!(reader.delete(&over.name));
    assert!(!root.files().contains(&over.name));
    assert!(!reader.delete("../data/fixture-secrets") || root.dir.join("data").exists());
    reader.told();
    assert_eq!(untold(&reader.0.folder), [] as [OsString; 0]);
    assert_eq!(reader.all().expect("read").len(), 1);
}

/// Two reports within a second have two names, also where the user was told of
/// the first before the second began.
#[test]
fn reports_of_one_second_are_two() {
    let root = Root::new("second");
    let mut recording = root.start();
    let recorder = recording.recorder();
    let to_writer = held(&recorder.0.to_writer).clone().expect("a writer");
    for n in 1..=3 {
        let first = Told::Silent {
            first: true,
            after_ms: 5_000,
            calls: Looked::Nothing,
        };
        to_writer.send(first).expect("sent");
        to_writer.send(Told::Over { ms: 6_400 }).expect("sent");
        while notices(&mut recording).is_empty() {
            std::thread::park_timeout(Duration::from_millis(1));
        }
        recorder.told();
        assert!(untold(&recorder.0.folder).is_empty(), "{:?}", root.files());
        let names: HashSet<String> = recorder
            .all()
            .expect("read")
            .into_iter()
            .map(|report| report.name)
            .collect();
        assert_eq!(names.len(), n, "{names:?}");
    }
    drop(to_writer);
    recording.end_within(Duration::from_secs(60));
}

/// FZ-5: a place has its report once one is written, not once it panicked: not
/// while there is no key, nor where the disk refused.
#[test]
fn a_panic_without_a_report_leaves_its_place_open() {
    fn fails() {
        panic!("a fixed text");
    }
    let _mine = held(&HOOK);
    let root = Root::new("again");
    let mut recording =
        Recording::start(root.ring.clone(), &root.dir.join("cache")).expect("threads");
    recording.recorder.set_wanted(true);
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    recording.hook_panics();
    panic_caught(fails);
    recording.recorder.unlocked(&root.state_key());
    // A file is where the folder should be.
    let folder = root.dir.join("cache").join(FOLDER);
    fs::create_dir_all(root.dir.join("cache")).expect("a folder");
    fs::write(&folder, "").expect("a file");
    for _ in 0..7 {
        panic_caught(fails);
    }
    fs::remove_file(&folder).expect("removed");
    panic_caught(fails);
    panic_caught(fails);
    std::panic::set_hook(before);
    recording.end_within(Duration::from_secs(60));
    assert_eq!(root.files().len(), 1, "{:?}", root.files());
    assert_eq!(notices(&mut recording), [Notice::Panicked]);
}

/// What a report says, in full, from lines as they stand in the file.
#[test]
fn a_report_reads_as_text() {
    let lines = [
        r#"{"what":"freeze","about":{"at_ms":1767225605000,"version":"1.2.3","system":"windows","processor":"x86_64"}}"#,
        r#"{"what":"records","records":[{"time_ms":1767225604250,"level":"warn","target":"kyubi::x","name":"room.loaded"}]}"#,
        r#"{"what":"stack","after_ms":5000,"calls":[{"module":"ntdll.dll","offset":4660},{"module":"kyubi.exe","offset":255},null]}"#,
        r#"{"what":"names","after_ms":5000,"from":0,"calls":[[{"name":"NtWait","file":null,"line":null}]]}"#,
        r#"{"what":"names","after_ms":5000,"from":1,"calls":[[{"name":"kyubi::inner","file":"a.rs","line":3},{"name":"kyubi::outer","file":"b.rs","line":4}],[]]}"#,
        r#"{"what":"something_later","x":1}"#,
        r#"{"what":"stack","after_ms":10000,"calls":[{"module":"ntdll.dll","offset":4660},{"module":"kyubi.exe","offset":255},null]}"#,
    ];
    let known: Vec<Line> = lines
        .iter()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    assert_eq!(known.len(), 6);
    let report = file::report("a".to_owned(), &known, LogEnd::NotClosed).expect("a report");
    assert_eq!(report.kind, ReportKind::Freeze { seconds: None });
    assert_eq!(report.at_ms, Some(1_767_225_605_000));
    let expected = "Kyubi did not respond
When it was noticed: 2026-01-01 00:00:05 UTC
How long: at least 10 seconds; then Kyubi ended, or was ended, without answering
Kyubi 1.2.3 on windows (x86_64)

What the window was doing after 5 seconds, the last call first
  0  ntdll.dll+0x1234
       NtWait
  1  kyubi.exe+0xff
       kyubi::inner (a.rs:3)
       kyubi::outer (b.rs:4)
  2  ?

The last log events, without their values
  00:00:04.250 warn  room.loaded kyubi::x

What the window was doing after 10 seconds, the last call first
  the same as before
";
    assert_eq!(report.text, expected);
}

/// The names of both systems' paths lose their folders.
#[test]
fn a_source_file_has_no_folder() {
    assert_eq!(file_name("crates/kyubi/src/a.rs"), "a.rs");
    assert_eq!(file_name(r"C:\Users\someone\b.rs"), "b.rs");
    assert_eq!(file_name("c.rs"), "c.rs");
}

#[test]
fn what_an_earlier_run_left_is_said_once() {
    let freeze = ReportKind::Freeze { seconds: None };
    assert_eq!(earlier(&[]), None);
    assert_eq!(earlier(&[ReportKind::Unreadable]), None);
    assert!(earlier(&[ReportKind::Panic]).is_some_and(|text| text.contains("failed")));
    assert!(earlier(&[ReportKind::Panic, freeze]).is_some_and(|text| text.contains("respond")));
}
