// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi-core::ctl` from the shell
//! ([verification.md](../../../docs/verification.md#property-tests-in-the-shell)):
//! which instance a call uses, the `wait` conditions, the open dialogs and
//! the panel a ref names, CT-1 to CT-10 and CT-12, and fixture login's
//! matches, CT-13 and CT-14 (written by neither Verus role, D77), each
//! against a rule written here apart from its specification, over every
//! input of a small universe.

use kyubi_core::ctl::{
    AccountSeen, ActionSeen, DiscoveryFile, EnvRoot, FocusRef, FocusSeen, LoginSeen, NodeSeen,
    PanelSeen, RootGiven, RootRefusal, RootSeen, RootSource, ScanChoice, account_in_state,
    action_available, discovery_choice, find_panel, focus_matches, login_known, login_made,
    open_dialogs, revision_reached, root_source, scan_choice, text_contains, text_gone,
    text_present,
};

const BOOLS: [bool; 2] = [false, true];

/// Every list of up to `max` items of `alphabet`, the empty one first.
fn lists<T: Copy>(alphabet: &[T], max: usize) -> Vec<Vec<T>> {
    let mut all: Vec<Vec<T>> = vec![Vec::new()];
    let mut last: Vec<Vec<T>> = vec![Vec::new()];
    for _ in 0..max {
        let mut next = Vec::new();
        for list in &last {
            for item in alphabet {
                let mut longer = list.clone();
                longer.push(*item);
                next.push(longer);
            }
        }
        all.extend(next.iter().cloned());
        last = next;
    }
    all
}

/// CT-1: the source of a call's root is the first that applies of
/// `--data-root`, a named root (which `launch` always takes), a
/// `KYUBI_DATA_ROOT` with a value, and the scan; and `--data-root` beside a
/// name or `launch` is refused, the name first. Every combination of the
/// four flags and the three states of the variable.
#[test]
fn ct1_a_flag_beats_the_environment_which_beats_the_scan() {
    for data_root in BOOLS {
        for fixture in BOOLS {
            for instance in BOOLS {
                for launch in BOOLS {
                    for environment in [EnvRoot::Unset, EnvRoot::Empty, EnvRoot::Value] {
                        let given = RootGiven {
                            data_root,
                            fixture,
                            instance,
                            launch,
                            environment,
                        };
                        let sources = [
                            (data_root, RootSource::DataRoot),
                            (fixture || instance || launch, RootSource::Named),
                            (environment == EnvRoot::Value, RootSource::Environment),
                            (true, RootSource::Scan),
                        ];
                        let first = sources
                            .iter()
                            .find(|(applies, _)| *applies)
                            .map(|(_, source)| *source);
                        let refused = data_root && (fixture || instance || launch);
                        match root_source(given) {
                            Ok(source) => {
                                assert!(!refused, "{given:?}");
                                assert_eq!(Some(source), first, "{given:?}");
                            }
                            Err(refusal) => {
                                assert!(refused, "{given:?}");
                                let expected = if fixture || instance {
                                    RootRefusal::DataRootWithName
                                } else {
                                    RootRefusal::LaunchWithDataRoot
                                };
                                assert_eq!(refusal, expected, "{given:?}");
                            }
                        }
                    }
                }
            }
        }
    }
    // The cases the design names, spelled out.
    let bare = RootGiven {
        data_root: false,
        fixture: false,
        instance: false,
        launch: false,
        environment: EnvRoot::Unset,
    };
    assert_eq!(root_source(bare), Ok(RootSource::Scan));
    let empty = RootGiven {
        environment: EnvRoot::Empty,
        ..bare
    };
    assert_eq!(root_source(empty), Ok(RootSource::Scan));
    let shell = RootGiven {
        environment: EnvRoot::Value,
        ..bare
    };
    assert_eq!(root_source(shell), Ok(RootSource::Environment));
    let flag = RootGiven {
        instance: true,
        ..shell
    };
    assert_eq!(root_source(flag), Ok(RootSource::Named));
    let launch = RootGiven {
        launch: true,
        ..shell
    };
    assert_eq!(root_source(launch), Ok(RootSource::Named));
}

/// CT-2: the discovery file used is the newest of those the call may use,
/// the first listed of the newest, and none when it may use none. Every
/// list of up to four files of two processes and three start times, with no
/// `--pid`, each process's, and a third's.
#[test]
fn ct2_the_newest_file_of_the_process_is_used() {
    let mut alphabet = Vec::new();
    for pid in [1_u32, 2] {
        for started_at in [5_u64, 6, 7] {
            alphabet.push(DiscoveryFile { pid, started_at });
        }
    }
    for files in lists(&alphabet, 4) {
        for pid in [None, Some(1_u32), Some(2), Some(3)] {
            let mut expected: Option<usize> = None;
            for (place, file) in files.iter().enumerate() {
                if pid.is_some_and(|wanted| file.pid != wanted) {
                    continue;
                }
                let newer = expected.is_none_or(|best| file.started_at > files[best].started_at);
                if newer {
                    expected = Some(place);
                }
            }
            // The same answer, read as a property: nothing usable is newer,
            // and nothing usable before it is as new.
            if let Some(best) = expected {
                for (place, file) in files.iter().enumerate() {
                    if pid.is_none_or(|wanted| file.pid == wanted) {
                        assert!(file.started_at <= files[best].started_at);
                        assert!(place >= best || file.started_at < files[best].started_at);
                    }
                }
            }
            assert_eq!(discovery_choice(&files, pid), expected, "{files:?} {pid:?}");
        }
    }
    // `--pid` never brings in another process's instance, however new.
    let files = [
        DiscoveryFile {
            pid: 1,
            started_at: 5,
        },
        DiscoveryFile {
            pid: 2,
            started_at: 9,
        },
    ];
    assert_eq!(discovery_choice(&files, None), Some(1));
    assert_eq!(discovery_choice(&files, Some(1)), Some(0));
    assert_eq!(discovery_choice(&files, Some(7)), None);
    assert_eq!(discovery_choice(&[], None), None);
}

/// CT-3: one root that answered is used, none is `NoInstance`, several are
/// `AmbiguousInstance` with every one of them named as a candidate. Every
/// list of up to five roots.
#[test]
fn ct3_one_live_root_is_used_none_and_several_are_refused() {
    let seen = [RootSeen::NoDiscovery, RootSeen::Silent, RootSeen::Answered];
    for roots in lists(&seen, 5) {
        let live: Vec<usize> = roots
            .iter()
            .enumerate()
            .filter(|(_, root)| **root == RootSeen::Answered)
            .map(|(place, _)| place)
            .collect();
        let expected = match live.as_slice() {
            [] => ScanChoice::NoInstance,
            [only] => ScanChoice::Use(*only),
            _ => ScanChoice::AmbiguousInstance,
        };
        let scan = scan_choice(&roots);
        assert_eq!(scan.live, live, "{roots:?}");
        assert_eq!(scan.choice, expected, "{roots:?}");
    }
}

/// CT-4: a text is present exactly when some string of the snapshot is the
/// whole of it, and gone exactly when none is.
#[test]
fn ct4_wait_text_compares_whole_strings() {
    let strings: [&[u8]; 4] = [b"hello", b"general", b"", b"Hello there"];
    for wanted in [
        b"hello".as_slice(),
        b"general",
        b"",
        b"Hello there",
        b"Hello",
        b"hell",
        b"HELLO",
        b"there",
        b"hello ",
        b"x",
    ] {
        let expected = strings.contains(&wanted);
        assert_eq!(text_present(&strings, wanted), expected, "{wanted:?}");
        assert_eq!(text_gone(&strings, wanted), !expected, "{wanted:?}");
    }
    // Nothing is present in a snapshot without strings.
    assert!(!text_present(&[], b"hello"));
    assert!(text_gone(&[], b"hello"));
    assert!(!text_present(&[], b""));
}

/// CT-5: a group's ref matches only the focused group; a panel's ref only
/// the focused panel while the layout holds it, and with a view only a panel
/// of that view; other text nothing.
#[test]
fn ct5_wait_focus_matches_only_the_focused_group_or_panel() {
    let seen = FocusSeen {
        group: b"3",
        panel: 2,
        view: Some(b"timeline"),
    };
    assert!(focus_matches(seen, FocusRef::Group(b"3")));
    assert!(!focus_matches(seen, FocusRef::Group(b"2")));
    assert!(!focus_matches(seen, FocusRef::Group(b"")));
    assert!(!focus_matches(seen, FocusRef::Other));
    let panel = |id, view| FocusRef::Panel { id, view };
    assert!(focus_matches(seen, panel(2, None)));
    assert!(focus_matches(seen, panel(2, Some(b"timeline"))));
    assert!(!focus_matches(seen, panel(2, Some(b"navigator"))));
    assert!(!focus_matches(seen, panel(3, None)));
    assert!(!focus_matches(seen, panel(3, Some(b"timeline"))));
    // The focus names a panel the layout does not hold: no ref matches it.
    let lost = FocusSeen { view: None, ..seen };
    assert!(!focus_matches(lost, panel(2, None)));
    assert!(!focus_matches(lost, panel(2, Some(b"timeline"))));
    assert!(focus_matches(lost, FocusRef::Group(b"3")));
    // Every case of a small universe against the rule in one sentence.
    let views: [Option<&[u8]>; 3] = [None, Some(b"timeline"), Some(b"navigator")];
    for focused in [1_u64, 2] {
        for shown in views {
            for id in [1_u64, 2] {
                for named in views {
                    let seen = FocusSeen {
                        group: b"g",
                        panel: focused,
                        view: shown,
                    };
                    let expected =
                        shown.is_some() && id == focused && (named.is_none() || named == shown);
                    assert_eq!(
                        focus_matches(seen, panel(id, named)),
                        expected,
                        "{focused} {shown:?} {id} {named:?}"
                    );
                }
            }
        }
    }
}

/// The ref an account argument names, written with the standard library.
fn named_ref(account: &[u8]) -> Vec<u8> {
    if account.starts_with(b"acct:") {
        account.to_vec()
    } else {
        [b"acct:".as_slice(), account].concat()
    }
}

/// CT-6: an account is in a state exactly when the snapshot lists the ref
/// the argument names with that state; an argument without `acct:` names
/// the ref with it.
#[test]
fn ct6_wait_account_names_a_ref_with_or_without_its_prefix() {
    let accounts = [
        AccountSeen {
            reference: b"acct:1",
            state: b"ready",
        },
        AccountSeen {
            reference: b"acct:2",
            state: b"syncing",
        },
        AccountSeen {
            reference: b"acct:acct",
            state: b"ready",
        },
        AccountSeen {
            reference: b"acct:",
            state: b"error",
        },
    ];
    let arguments: [&[u8]; 12] = [
        b"acct:1",
        b"1",
        b"acct:2",
        b"2",
        b"acct:3",
        b"3",
        b"acct",
        b"acct:acct",
        b"",
        b"acct:",
        b"ACCT:1",
        b"cct:1",
    ];
    let states: [&[u8]; 5] = [b"ready", b"syncing", b"error", b"", b"Ready"];
    for account in arguments {
        for state in states {
            let named = named_ref(account);
            let expected = accounts
                .iter()
                .any(|seen| seen.reference == named.as_slice() && seen.state == state);
            assert_eq!(
                account_in_state(&accounts, account, state),
                expected,
                "{account:?} {state:?}"
            );
        }
    }
    assert!(account_in_state(&accounts, b"1", b"ready"));
    assert!(account_in_state(&accounts, b"acct:1", b"ready"));
    assert!(!account_in_state(&accounts, b"1", b"syncing"));
    assert!(!account_in_state(&[], b"1", b"ready"));
}

/// CT-7: a revision is reached when it is the one waited for or a later
/// one.
#[test]
fn ct7_wait_revision_is_at_least() {
    let numbers = [0_u64, 1, 2, 7, u64::MAX - 1, u64::MAX];
    for revision in numbers {
        for wanted in numbers {
            assert_eq!(
                revision_reached(revision, wanted),
                u128::from(revision) + 1 > u128::from(wanted),
                "{revision} {wanted}"
            );
        }
    }
}

/// CT-8: a text contains a pattern exactly when the pattern stands in it
/// as one run. Every text of up to five bytes and every pattern of up to
/// three over two letters, against a search over the text's windows.
#[test]
fn ct8_wait_layout_finds_the_pattern_as_one_run() {
    let letters = *b"ab";
    let patterns = lists(&letters, 3);
    for text in lists(&letters, 5) {
        for pattern in &patterns {
            let expected = pattern.is_empty()
                || text
                    .windows(pattern.len())
                    .any(|window| window == pattern.as_slice());
            assert_eq!(
                text_contains(&text, pattern),
                expected,
                "{text:?} {pattern:?}"
            );
        }
    }
    assert!(text_contains(b"", b""));
    assert!(text_contains(
        b"- panel \"general\" [ref=panel:timeline#2]",
        b"timeline#2"
    ));
    assert!(!text_contains(b"- panel \"general\"", b"General"));
    assert!(!text_contains(b"ab", b"abc"));
    assert!(text_contains(b"abc", b"abc"));
    assert!(text_contains(b"xabc", b"abc"));
    assert!(!text_contains(b"axbc", b"abc"));
}

/// CT-9: an action is available exactly when the list names it in an entry
/// that says so.
#[test]
fn ct9_wait_action_needs_a_listed_available_action() {
    let actions = [
        ActionSeen {
            name: b"timeline::Send",
            available: true,
        },
        ActionSeen {
            name: b"spaces::Join",
            available: false,
        },
        ActionSeen {
            name: b"twice",
            available: false,
        },
        ActionSeen {
            name: b"twice",
            available: true,
        },
    ];
    for name in [
        b"timeline::Send".as_slice(),
        b"spaces::Join",
        b"twice",
        b"timeline::send",
        b"timeline",
        b"",
    ] {
        let expected = actions
            .iter()
            .any(|action| action.name == name && action.available);
        assert_eq!(action_available(&actions, name), expected, "{name:?}");
    }
    assert!(action_available(&actions, b"timeline::Send"));
    assert!(!action_available(&actions, b"spaces::Join"));
    assert!(action_available(&actions, b"twice"));
    assert!(!action_available(&[], b"timeline::Send"));
}

/// CT-10: the open dialogs are the nodes with the role `dialog` or
/// `alertdialog` that stand under a panel, in document order, and the
/// snapshot blocks exactly when there is one. Every list of up to three
/// nodes of six roles, under a panel and not.
#[test]
fn ct10_a_dialog_under_a_panel_blocks() {
    let roles: [&[u8]; 6] = [
        b"dialog",
        b"alertdialog",
        b"panel",
        b"dialogs",
        b"Dialog",
        b"",
    ];
    let mut alphabet = Vec::new();
    for role in roles {
        for in_panel in BOOLS {
            alphabet.push(NodeSeen { role, in_panel });
        }
    }
    for nodes in lists(&alphabet, 3) {
        let open: Vec<usize> = nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| {
                node.in_panel && [b"dialog".as_slice(), b"alertdialog"].contains(&node.role)
            })
            .map(|(place, _)| place)
            .collect();
        let dialogs = open_dialogs(&nodes);
        assert_eq!(dialogs.open, open);
        assert_eq!(dialogs.blocking, !open.is_empty());
    }
    let none: [usize; 0] = [];
    assert_eq!(open_dialogs(&[]).open, none);
    assert!(!open_dialogs(&[]).blocking);
    // A dialog outside every panel is not listed and does not block.
    let outside = [NodeSeen {
        role: b"alertdialog",
        in_panel: false,
    }];
    assert!(!open_dialogs(&outside).blocking);
}

/// CT-12: a panel's ref finds the first panel of its number, when it names
/// no view or that panel's view, and nothing otherwise. Every list of up to
/// three panels of two numbers and three views, against every ref, by the
/// standard library's search; and CT-5 is the same rule with the focus.
#[test]
fn ct12_a_ref_finds_the_panel_of_its_number_and_view() {
    let views: [&[u8]; 3] = [b"timeline", b"navigator", b""];
    let mut alphabet = Vec::new();
    for id in [1_u64, 2] {
        for view in views {
            alphabet.push(PanelSeen { id, view });
        }
    }
    let named: [Option<&[u8]>; 4] = [None, Some(b"timeline"), Some(b"navigator"), Some(b"")];
    for panels in lists(&alphabet, 3) {
        for id in [1_u64, 2, 3] {
            for view in named {
                let numbered = panels.iter().position(|panel| panel.id == id);
                let expected =
                    numbered.filter(|place| view.is_none_or(|named| named == panels[*place].view));
                assert_eq!(find_panel(&panels, id, view), expected, "{id} {view:?}");
                // `wait focus` on the same ref, for a focus on each number.
                for focused in [1_u64, 2, 3] {
                    let seen = FocusSeen {
                        group: b"g",
                        panel: focused,
                        view: panels
                            .iter()
                            .find(|panel| panel.id == focused)
                            .map(|panel| panel.view),
                    };
                    assert_eq!(
                        focus_matches(seen, FocusRef::Panel { id, view }),
                        id == focused && expected.is_some(),
                        "{focused} {id} {view:?}"
                    );
                }
            }
        }
    }
    // A bare number finds its panel whatever the view; a full ref with the
    // wrong view finds nothing, also when a later panel has that view.
    let layout = [
        PanelSeen {
            id: 1,
            view: b"navigator",
        },
        PanelSeen {
            id: 2,
            view: b"timeline",
        },
    ];
    assert_eq!(find_panel(&layout, 2, None), Some(1));
    assert_eq!(find_panel(&layout, 2, Some(b"timeline")), Some(1));
    assert_eq!(find_panel(&layout, 1, Some(b"timeline")), None);
    assert_eq!(find_panel(&layout, 3, None), None);
    assert_eq!(find_panel(&[], 1, None), None);
}

/// The two `acct-id`s and three states the CT-13 and CT-14 tests list
/// accounts of: every pair of them.
fn login_alphabet() -> Vec<LoginSeen<'static>> {
    let ids: [&[u8]; 2] = [b"acct-1", b"acct-2"];
    let states: [&[u8]; 3] = [b"removed", b"starting", b"syncing"];
    let mut alphabet = Vec::new();
    for id in ids {
        for state in states {
            alphabet.push(LoginSeen { id, state });
        }
    }
    alphabet
}

/// CT-13, written by neither Verus role (D77) from testing-and-automation.md
/// ("a second `fixture login` of the same user ... finds it by the
/// snapshot's account `id`") and the TODO.md item (the account whose `id` is
/// the recorded `acct-id` and whose state is not `removed`): every list of up
/// to three accounts of two `acct-id`s and three states, against the
/// recorded id, the other id and no record, by the standard library's
/// search. The search is the one `fixture_login` made before the core had
/// the rule.
#[test]
fn ct13_a_second_login_finds_the_users_account_unless_removed() {
    let records: [Option<&[u8]>; 3] = [Some(b"acct-1"), Some(b"acct-2"), None];
    let mut found = 0;
    for accounts in lists(&login_alphabet(), 3) {
        for recorded in records {
            let expected = recorded.and_then(|id| {
                accounts
                    .iter()
                    .position(|account| account.id == id && account.state != b"removed")
            });
            found += usize::from(expected.is_some());
            assert_eq!(
                login_known(&accounts, recorded),
                expected,
                "{recorded:?} {}",
                accounts.len()
            );
        }
    }
    assert!(found > 0);
    // The cases by hand: a removed account of the id is passed over for a
    // later one, any other state is found, and an id of another length or
    // case is another id.
    let removed_then_starting = [
        LoginSeen {
            id: b"acct-1",
            state: b"removed",
        },
        LoginSeen {
            id: b"acct-1",
            state: b"starting",
        },
    ];
    assert_eq!(
        login_known(&removed_then_starting, Some(b"acct-1")),
        Some(1)
    );
    assert_eq!(
        login_known(&removed_then_starting[..1], Some(b"acct-1")),
        None
    );
    assert_eq!(login_known(&removed_then_starting, Some(b"acct-")), None);
    assert_eq!(login_known(&removed_then_starting, Some(b"ACCT-1")), None);
    assert_eq!(login_known(&removed_then_starting, Some(b"acct-12")), None);
    assert_eq!(login_known(&removed_then_starting, None), None);
    assert_eq!(login_known(&[], Some(b"acct-1")), None);
}

/// CT-14, written by neither Verus role (D77) from testing-and-automation.md
/// (`fixture login` "adds a fixture user as a kyubi account ... then waits
/// until the account syncs") and the TODO.md item (whether the new account
/// syncs, `state == "syncing"`): the account the request added is the first
/// past the accounts listed before it, as `fixture_login` read it before the
/// core had the rule, and the login is made exactly when that account is
/// listed and syncing. The same lists as CT-13's against every count from 0
/// to 4.
#[test]
fn ct14_the_login_is_made_when_the_new_account_syncs() {
    let mut made = 0;
    for accounts in lists(&login_alphabet(), 3) {
        for before in 0..=4 {
            let expected = accounts
                .get(before)
                .filter(|account| account.state == b"syncing")
                .map(|_| before);
            made += usize::from(expected.is_some());
            assert_eq!(
                login_made(&accounts, before),
                expected,
                "{before} {}",
                accounts.len()
            );
        }
    }
    assert!(made > 0);
    // The cases by hand: a list that has not grown, an account added but
    // still starting, and an earlier account that syncs, which is not the
    // new one.
    let syncing = LoginSeen {
        id: b"acct-1",
        state: b"syncing",
    };
    let starting = LoginSeen {
        id: b"acct-2",
        state: b"starting",
    };
    assert_eq!(login_made(&[syncing], 1), None);
    assert_eq!(login_made(&[syncing, starting], 1), None);
    assert_eq!(login_made(&[starting, syncing], 1), Some(1));
    assert_eq!(login_made(&[syncing], 0), Some(0));
    assert_eq!(login_made(&[], 0), None);
    assert_eq!(login_made(&[syncing], usize::MAX), None);
}
