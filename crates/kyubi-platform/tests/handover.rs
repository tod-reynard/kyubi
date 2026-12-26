// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a second start gives to the kyubi that runs (D711), over the real
//! socket or pipe.

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use kyubi_platform::{MeetingPlace, Taking, hand_over, make_private_dir, take_handed};

/// The most that is taken in these tests.
const MOST: usize = 64;

/// A place of this test's own.
fn place(name: &str) -> MeetingPlace {
    let dir = std::env::temp_dir().join(format!("kyubi-hand-{name}-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&dir);
    make_private_dir(&dir).expect("a folder of the user's own");
    MeetingPlace {
        folders: vec![dir],
        name: format!("test{}{name}", std::process::id()),
    }
}

/// Takes at `place` whatever does not start with `no`, and hands on all.
fn taking(place: &MeetingPlace) -> (Taking, Receiver<Vec<u8>>) {
    let (heard, given) = channel();
    let taking = take_handed(place, MOST, move |bytes: &[u8]| {
        heard.send(bytes.to_vec()).is_ok() && !bytes.starts_with(b"no")
    });
    (taking.expect("the place is free"), given)
}

/// As `hand_over`, trying again while the one before is still being let go,
/// as a start does.
fn give(place: &MeetingPlace, bytes: &[u8]) -> std::io::Result<()> {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        match hand_over(place, bytes) {
            Err(e) if cfg!(windows) && e.raw_os_error() == Some(231) && Instant::now() < end => {
                std::thread::park_timeout(Duration::from_millis(10));
            }
            done => return done,
        }
    }
}

#[test]
fn what_is_given_arrives_whole_and_is_answered() {
    let place = place("whole");
    let (_taking, given) = taking(&place);
    let longest = [b'x'; MOST];
    for bytes in [b"one".as_slice(), b"two", &longest] {
        give(&place, bytes).expect("it is taken");
        assert_eq!(given.recv().expect("it arrived"), bytes);
    }
}

#[test]
fn what_is_not_taken_is_told() {
    let place = place("told");
    let (_taking, given) = taking(&place);
    let refused = give(&place, b"no").expect_err("it was not taken");
    assert_eq!(refused.kind(), std::io::ErrorKind::ConnectionAborted);
    assert_eq!(given.recv().expect("it was read"), b"no");
}

/// One byte too many, and nothing of it is taken; the next is.
#[test]
fn what_is_too_long_is_dropped() {
    let place = place("long");
    let (_taking, given) = taking(&place);
    give(&place, &[b'x'; MOST + 1]).expect_err("it is too long");
    give(&place, b"next").expect("the next one is taken");
    assert_eq!(given.recv().expect("it arrived"), b"next");
}

#[test]
fn where_none_runs_nothing_is_met() {
    let place = place("none");
    give(&place, b"one").expect_err("nobody is there");
    let (taking, given) = taking(&place);
    give(&place, b"two").expect("somebody is now");
    drop(taking);
    give(&place, b"three").expect_err("and is gone again");
    assert_eq!(given.try_iter().collect::<Vec<_>>(), [b"two"]);
}

/// A kyubi that ends leaves its place to the next one at once, however
/// often, and also with a start at it that says nothing.
#[test]
fn a_place_is_free_again_at_once() {
    let place = place("again");
    for round in 0..20u8 {
        let (taking, given) = taking(&place);
        give(&place, &[round]).expect("it is taken");
        assert_eq!(given.recv().expect("it arrived"), [round]);
        drop(taking);
    }
}

/// Two kyubis have two places, and a name that is taken is not shared.
#[test]
fn each_place_is_its_own() {
    let (here, there) = (place("here"), place("there"));
    let (_here, given_here) = taking(&here);
    let (_there, given_there) = taking(&there);
    give(&there, b"there").expect("it is taken");
    assert_eq!(given_there.recv().expect("it arrived"), b"there");
    given_here.try_recv().expect_err("nothing came here");
}

#[cfg(windows)]
#[test]
fn a_name_that_is_taken_is_not_shared() {
    let place = place("taken");
    let (_taking, _given) = taking(&place);
    take_handed(&place, MOST, |_| true).expect_err("the name is taken");
}

#[cfg(unix)]
mod unix {
    use std::io::{Read as _, Write as _};
    use std::os::unix::fs::PermissionsExt as _;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::Path;

    use super::*;

    fn socket(place: &MeetingPlace) -> std::path::PathBuf {
        place.folders[0].join(format!("kyubi-{}.sock", place.name))
    }

    /// One that says nothing is let go after its time, and those that wait
    /// meanwhile are served.
    #[test]
    fn one_that_says_nothing_does_not_stay() {
        let place = place("silent");
        let (_taking, given) = taking(&place);
        let mut silent = UnixStream::connect(socket(&place)).expect("it listens");
        silent.write_all(b"half").expect("it is read");
        let start = Instant::now();
        give(&place, b"next").expect("the next one is served");
        assert!(start.elapsed() >= Duration::from_secs(1), "one at a time");
        assert_eq!(given.try_iter().collect::<Vec<_>>(), [b"next"]);
        let mut answer = Vec::new();
        let _read = silent.read_to_end(&mut answer);
        assert!(answer.is_empty(), "the silent one was told nothing");
    }

    /// A crash leaves the socket behind, which the next kyubi takes away.
    /// What is no socket it leaves alone.
    #[test]
    fn only_a_socket_left_behind_is_removed() {
        let place = place("left");
        drop(UnixListener::bind(socket(&place)).expect("a socket is left"));
        give(&place, b"one").expect_err("nobody listens there");
        let (taking, _given) = taking(&place);
        give(&place, b"two").expect("the place is taken over");
        drop(taking);
        assert!(!socket(&place).exists(), "and is left clean");
        std::fs::write(socket(&place), "kept").expect("a file");
        take_handed(&place, MOST, |_| true).expect_err("the place is not free");
        assert_eq!(std::fs::read(socket(&place)).expect("it is there"), b"kept");
    }

    fn open_to_others(dir: &Path) {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o711)).expect("its mode");
    }

    /// A folder that others can enter is used by neither end, and the next
    /// one is.
    #[test]
    fn a_folder_open_to_others_is_passed_over() {
        let (open, closed) = (place("open"), place("closed"));
        open_to_others(&open.folders[0]);
        take_handed(&open, MOST, |_| true).expect_err("others can enter it");
        let both = MeetingPlace {
            folders: [open.folders.clone(), closed.folders].concat(),
            name: open.name.clone(),
        };
        // Somebody waits in the open one.
        let trap = UnixListener::bind(socket(&open)).expect("a socket");
        trap.set_nonblocking(true).expect("its mode");
        let (_taking, given) = taking(&both);
        give(&both, b"one").expect("it is taken");
        assert_eq!(given.recv().expect("it arrived"), b"one");
        trap.accept().expect_err("nobody came to the trap");
    }

    /// A path too long for a socket's address is passed over by both ends.
    #[test]
    fn a_path_too_long_is_passed_over() {
        let mut place = place("path");
        let deep = place.folders[0].join("d".repeat(120));
        make_private_dir(&deep).expect("a deep folder");
        place.folders.insert(0, deep);
        let (_taking, given) = taking(&place);
        give(&place, b"one").expect("it is taken");
        assert_eq!(given.recv().expect("it arrived"), b"one");
    }
}
