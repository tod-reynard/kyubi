// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! VPN exits as the account manager deals with them (D1390): when a profile's
//! activation changes them, and what becomes of a login through one that is
//! somebody else's. Nothing here reaches a VPN.

use std::collections::HashMap;
use std::net::{Ipv4Addr, TcpListener};
use std::sync::Arc;
use std::time::Duration;

use kyubi_core::add_account::Left;
use kyubi_core::vpn_exits::{ExitChange, Rules};
use kyubi_matrix::account::manager::{AddFailure, LoginBy, NewLogin, RestoreInputs};
use kyubi_matrix::storage::exits::{
    ExitMark, ExitSettings, ExitSource, KeptExit, KeptList, Seeker,
};
use kyubi_matrix::storage::{AccountBook, AcctId, DEFAULT_PROFILE, NetworkPolicy};

use crate::restore::{MemoryStore, Temp, manager, run, seeds, step};

/// An exit of the user's own list at `address`.
fn exit(address: Ipv4Addr, port: u16) -> NetworkPolicy {
    NetworkPolicy::Proxy {
        url: format!("socks5h://{address}:{port}"),
        exit: Some(ExitMark {
            list: ExitSource::Own,
            name: "synthetic".to_owned(),
            country: None,
            city: None,
        }),
    }
}

/// Keeps a list of the user's own with exits at `places`.
fn keep(book: &AccountBook, places: Vec<(Ipv4Addr, u16)>) {
    let exits = places.into_iter().map(|(address, port)| KeptExit {
        address,
        port,
        name: "synthetic".to_owned(),
        country: None,
        city: None,
        up: true,
    });
    book.keep_exits(KeptList {
        source: ExitSource::Own,
        fetched: 1_800_000_000,
        exits: exits.collect(),
    })
    .expect("kept");
}

/// Rules that allow every country and prefer none.
fn any() -> Rules {
    Rules::Read {
        only: Vec::new(),
        never: Vec::new(),
        different: false,
    }
}

/// An account whose setting asks for it has another exit by the time its
/// profile's activation lists it, and keeps that one when it is connected
/// again within the run. One that asks for nothing keeps what it has.
#[test]
fn an_activation_changes_an_exit_and_a_reconnect_does_not() {
    run(async {
        let temp = Temp::new("vpn-exits");
        let store = Arc::new(MemoryStore::default());
        let book = AccountBook::open(store.as_ref(), &temp.data()).expect("book");
        let at = |last| Ipv4Addr::new(10, 0, 0, last);
        keep(&book, (1..=4).map(|last| (at(last), 1080)).collect());
        // Without keys they are locked, and connect nowhere.
        let add = |last| {
            let acct = AcctId::new_random();
            book.add(
                acct,
                "https://hs.test",
                exit(at(last), 1080),
                DEFAULT_PROFILE,
            )
            .expect("entry");
            acct
        };
        let (asks, stays) = (add(1), add(2));
        drop(book);
        let of = |change| ExitSettings {
            rules: any(),
            change,
        };
        let inputs = || RestoreInputs {
            exits: HashMap::from([
                (asks, of(ExitChange::WhenConnecting)),
                (stays, of(ExitChange::ByHand)),
            ]),
            ..RestoreInputs::default()
        };
        let manager = manager(&temp, &store, &[]);
        let activated = manager.restore_with(DEFAULT_PROFILE, inputs(), seeds(vec![1, 2, 3, 4]));
        let rows = step("the profile is activated", activated).await;
        let rows = rows.expect("the list");
        let network = |acct| manager.network_of(acct).expect("listed");
        let changed = network(asks);
        assert_ne!(changed, exit(at(1), 1080));
        assert_ne!(changed, exit(at(2), 1080));
        assert_eq!(network(stays), exit(at(2), 1080));
        let row = rows.into_iter().find(|row| row.acct == asks);
        let row = row.expect("the account");
        assert_eq!(row.network, changed, "listed with what it has now");
        let connected = manager.connect(Arc::new(row.handle), inputs(), seeds(vec![5, 6, 7]));
        let listing = step("it is connected again", connected.expect("let begin")).await;
        assert!(listing.expect("answered").is_some());
        assert_eq!(network(asks), changed);
    });
}

/// A login through an exit that another account has is refused before its
/// first request. Once nobody has it, the same login goes that way.
#[test]
fn a_login_through_an_exit_of_another_sends_nothing() {
    run(async {
        let proxy = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bound");
        proxy.set_nonblocking(true).expect("set");
        let port = proxy.local_addr().expect("bound").port();
        let exit = exit(Ipv4Addr::LOCALHOST, port);
        let temp = Temp::new("vpn-exits");
        let store = Arc::new(MemoryStore::default());
        let book = || AccountBook::open(store.as_ref(), &temp.data()).expect("book");
        let has = AcctId::new_random();
        let first = book();
        first
            .add(has, "https://hs.test", exit.clone(), DEFAULT_PROFILE)
            .expect("entry");
        keep(&first, vec![(Ipv4Addr::LOCALHOST, port)]);
        let login = || NewLogin {
            homeserver: "https://hs.test".to_owned(),
            user: "example".to_owned(),
            how: LoginBy::Password("synthetic".to_owned()),
            profile: DEFAULT_PROFILE.to_owned(),
            network: exit.clone(),
            exit_of: Some(Seeker::form()),
        };
        let asked = manager(&temp, &store, &[]).add(login());
        let refused = step("the add ends", asked.outcome).await;
        let refused = refused.expect("answered").err().expect("no account");
        assert_eq!(refused.failure(), AddFailure::ExitTaken);
        assert_eq!(refused.left, Left::Nothing);
        assert!(proxy.accept().is_err(), "nobody came");

        book().remove(has).expect("removed");
        let manager = manager(&temp, &store, &[]);
        let run = manager.add(login());
        step("the proxy is asked", async {
            while proxy.accept().is_err() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await;
        run.control.stop();
        let stopped = step("the add ends", run.outcome).await;
        let stopped = stopped.expect("answered").err().expect("no account");
        assert_eq!(stopped.failure(), AddFailure::Stopped);
        // What it held is anybody's again.
        let drawn = manager.draw_exit(ExitSource::Own, Seeker::form(), any());
        let drawn = step("an exit is drawn", drawn).await.expect("answered");
        assert!(drawn.expect("the lists are read").is_some());
    });
}
