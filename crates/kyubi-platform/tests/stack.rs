// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Looking at the stack of a thread that is stuck (D1160).

use std::hint::black_box;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use kyubi_platform::stack::{self, Watched};

/// A thread that is stuck in `inside`, and the way to let it go.
struct Stuck {
    watched: Watched,
    free: Sender<()>,
    thread: JoinHandle<u64>,
}

/// Starts a thread, has it call `inside` and waits until it has.
fn stuck(inside: fn(&Receiver<()>, &Sender<()>) -> u64) -> Stuck {
    let (say, hear) = channel();
    let (free, freed) = channel();
    let (arrived, arrival) = channel();
    let thread = std::thread::spawn(move || {
        say.send(stack::watch_this_thread().expect("the thread can be looked at"))
            .expect("the test listens");
        inside(&freed, &arrived)
    });
    let watched = hear.recv().expect("the thread says who it is");
    arrival.recv().expect("the thread gets there");
    Stuck {
        watched,
        free,
        thread,
    }
}

/// The functions of all calls of a thread, innermost first.
fn functions(calls: &[usize]) -> Vec<String> {
    calls
        .iter()
        .flat_map(|&call| stack::names(call))
        .map(|named| named.function)
        .collect()
}

/// Whether `function` is the one called `name`. A build for macOS names the
/// functions of kyubi's own crates without their modules.
fn is(function: &str, name: &str) -> bool {
    function
        .strip_suffix(name)
        .is_some_and(|before| before.is_empty() || before.ends_with("::"))
}

#[inline(never)]
fn waits_for_an_answer(freed: &Receiver<()>, arrived: &Sender<()>) -> u64 {
    arrived.send(()).expect("the test listens");
    let _freed = freed.recv();
    black_box(1)
}

#[inline(never)]
fn counts_without_end(freed: &Receiver<()>, arrived: &Sender<()>) -> u64 {
    arrived.send(()).expect("the test listens");
    let mut count = 0;
    while freed.try_recv().is_err() {
        for _ in 0..10_000 {
            count = black_box(count + 1);
        }
    }
    count
}

#[inline(never)]
fn goes_deep(left: u32, freed: &Receiver<()>, arrived: &Sender<()>) -> u64 {
    if left == 0 {
        return waits_for_an_answer(freed, arrived);
    }
    black_box(goes_deep(black_box(left - 1), freed, arrived) + 1)
}

#[test]
fn a_waiting_thread_says_what_it_waits_in() {
    let stuck = stuck(|freed, arrived| black_box(waits_for_an_answer(freed, arrived) + 1));
    let calls = stuck.watched.calls().expect("the thread answers");
    let names = functions(&calls);
    assert!(
        names
            .iter()
            .any(|function| is(function, "waits_for_an_answer")),
        "{names:#?}"
    );
    // Neither the handler nor what walks the stack is the thread's. Further
    // out Windows may name any function whose code is the same.
    assert!(
        !names
            .iter()
            .take_while(|function| !is(function, "waits_for_an_answer"))
            .any(|function| function.contains("kyubi_platform")
                || is(function, "answer")
                || function.starts_with("backtrace::")),
        "{names:#?}"
    );
    // The innermost call is the system's, which does the waiting, once.
    let places: Vec<_> = calls.iter().map(|&call| stack::place(call)).collect();
    let own = std::env::current_exe().expect("the test's own file");
    let own = own.file_name().expect("a name").to_string_lossy();
    assert!(
        places
            .first()
            .and_then(Option::as_ref)
            .is_some_and(|place| place.module != own),
        "{places:#?}"
    );
    assert_ne!(calls.first(), calls.get(1), "{places:#?}");
    for (call, place) in calls.iter().zip(&places).take(6) {
        eprintln!("LOOK {call:#x} {place:?} {:?}", functions(&[*call]));
    } // TEMPORARY
    stuck.free.send(()).expect("the thread waits");
    assert_eq!(stuck.thread.join().expect("the thread ends well"), 2);
}

#[test]
fn a_busy_thread_says_what_it_does_and_goes_on() {
    let stuck = stuck(counts_without_end);
    for _ in 0..50 {
        let calls = stuck.watched.calls().expect("the thread answers");
        assert!(calls.len() > 1, "{calls:?}");
    }
    let calls = stuck.watched.calls().expect("the thread answers");
    let functions = functions(&calls);
    assert!(
        functions
            .iter()
            .any(|function| is(function, "counts_without_end")),
        "{functions:#?}"
    );
    stuck.free.send(()).expect("the thread listens");
    assert!(stuck.thread.join().expect("the thread ends well") > 0);
}

#[test]
fn a_deep_stack_is_told_from_its_inner_end() {
    let stuck = stuck(|freed, arrived| goes_deep(2_000, freed, arrived));
    let calls = stuck.watched.calls().expect("the thread answers");
    assert_eq!(calls.len(), stack::MOST_CALLS);
    let functions = functions(&calls);
    assert!(
        functions
            .iter()
            .any(|function| is(function, "waits_for_an_answer")),
        "{functions:#?}"
    );
    stuck.free.send(()).expect("the thread waits");
    assert_eq!(stuck.thread.join().expect("the thread ends well"), 2_001);
}

#[test]
fn a_thread_that_is_over_is_an_error() {
    let watched = std::thread::spawn(stack::watch_this_thread)
        .join()
        .expect("the thread ends well")
        .expect("the thread can be looked at");
    let asked = Instant::now();
    watched
        .calls()
        .expect_err("a thread that is over has no calls");
    assert!(asked.elapsed() < Duration::from_secs(5));
}

/// The lock that a stopped thread may hold: many threads ask the heap for
/// memory all the time, and so does the one that is looked at.
#[test]
fn a_thread_that_holds_the_heaps_lock_stops_nobody() {
    fn allocates(freed: &Receiver<()>, arrived: &Sender<()>) -> u64 {
        arrived.send(()).expect("the test listens");
        let mut count = 0;
        while freed.try_recv().is_err() {
            let made: Vec<Vec<u8>> = (1..200).map(|size| vec![1; size * 64]).collect();
            count += black_box(made).len() as u64;
        }
        count
    }
    let stuck = stuck(allocates);
    for _ in 0..300 {
        let calls = stuck.watched.calls().expect("the thread answers");
        assert!(calls.len() > 1, "{calls:?}");
    }
    stuck.free.send(()).expect("the thread listens");
    assert!(stuck.thread.join().expect("the thread ends well") > 0);
}

#[test]
fn a_place_is_a_file_name_and_an_offset() {
    let calls = stack::calls_here();
    let own = calls
        .iter()
        .find(|&&call| {
            stack::names(call).iter().any(|named| {
                named
                    .function
                    .ends_with("a_place_is_a_file_name_and_an_offset")
            })
        })
        .copied()
        .expect("this test is among its own calls");
    let place = stack::place(own).expect("the test's own file");
    assert!(
        !place.module.contains(['/', '\\']) && !place.module.is_empty(),
        "{place:?}"
    );
    assert!(place.offset > 0 && place.offset < own);
    // Some builds leave the line tables out.
    for named in stack::names(own) {
        if let Some(file) = named.file {
            assert_eq!(file, "stack.rs");
            assert!(named.line.is_some());
        }
    }
    assert_eq!(stack::place(1), None);
}

/// A server that the system is told to ask for symbols is not asked: names come
/// from the program's own file and the symbols beside it (D16, D20).
#[cfg(windows)]
#[test]
#[expect(unsafe_code, reason = "asks dbghelp where it looks")]
fn the_systems_symbol_servers_are_not_asked() {
    use windows::Win32::System::Diagnostics::Debug::SymGetSearchPathW;
    use windows::Win32::System::Threading::GetCurrentProcess;

    const NAME: &str = "stack::the_systems_symbol_servers_are_not_asked";
    const INSIDE: &str = "KYUBI_TEST_INSIDE";
    if std::env::var_os(INSIDE).is_none() {
        let own = std::env::current_exe().expect("the test's own file");
        let inner = std::process::Command::new(own)
            .args(["--exact", NAME, "--nocapture"])
            .env(INSIDE, "1")
            .env_remove("RUST_BACKTRACE")
            .env(
                "_NT_SYMBOL_PATH",
                r"srv*C:\nowhere*https://symbols.invalid/a",
            )
            .env("_NT_ALT_SYMBOL_PATH", r"\\symbols.invalid\b")
            .output()
            .expect("it runs");
        let said = String::from_utf8_lossy(&inner.stdout);
        assert!(
            inner.status.success() && said.contains("1 passed"),
            "{said}"
        );
        return;
    }
    let calls = stack::calls_here();
    let names = functions(&calls);
    assert!(
        names.iter().any(|name| name.ends_with("are_not_asked")),
        "{names:#?}"
    );
    let own = std::env::current_exe().expect("the test's own file");
    let own = own.file_name().expect("a name").to_string_lossy();
    let others: Vec<usize> = calls
        .into_iter()
        .filter(|&call| stack::place(call).is_some_and(|place| place.module != own))
        .collect();
    assert!(!others.is_empty(), "the system started this thread");
    assert!(functions(&others).is_empty(), "no other file is read");
    let mut path = [0; 8192];
    // SAFETY: takes nothing, and hands out a constant.
    let process = unsafe { GetCurrentProcess() };
    // SAFETY: the buffer is writable, and nothing else asks for names here.
    unsafe { SymGetSearchPathW(process, &mut path) }.expect("a path");
    let path = String::from_utf16_lossy(&path);
    assert!(!path.contains("symbols.invalid"), "{path}");
    assert!(!path.contains("srv*"), "{path}");
}
