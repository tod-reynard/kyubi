// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Lists of VPN exits as they are read. The providers' are cut down from
//! what their servers answered on 2027-01-01.

use kyubi_core::vpn_exits::{LIST_BYTES, LIST_ENTRIES};

use super::*;

/// What is kept of `exits`, one line each.
fn lines(exits: &[KeptExit]) -> Vec<String> {
    let line = |exit: &KeptExit| {
        format!(
            "{}:{} {} {} {} {}",
            exit.address,
            exit.port,
            exit.country.as_deref().unwrap_or("-"),
            exit.city.as_deref().unwrap_or("-"),
            exit.name,
            if exit.up { "up" } else { "down" }
        )
    };
    exits.iter().map(line).collect()
}

const MULLVAD: &str = r#"[
  {"online": true, "hostname": "jp-tyo-wg-socks5-001.relays.mullvad.net",
   "ipv4_address": "10.124.0.7", "ipv6_address": "fc00:bbbb:bbbb:bb01::7",
   "location": {"city": "Tokyo", "code": "jp-tyo", "country": "Japan",
                "latitude": 35.6, "longitude": 139.7},
   "port": 1080, "weight": 100},
  {"online": false, "hostname": "se-mma-wg-socks5-002.relays.mullvad.net",
   "ipv4_address": "10.124.1.9", "ipv6_address": null,
   "location": {"city": "Malmö", "code": "se-mma", "country": "Sweden"},
   "port": 1080, "weight": 0},
  {"online": true, "hostname": "elsewhere", "ipv4_address": "192.0.2.1",
   "location": null, "port": 1080, "weight": 100},
  {"online": true, "hostname": "another-port", "ipv4_address": "10.124.0.8",
   "location": null, "port": 1081, "weight": 100},
  {"online": true, "hostname": "twice", "ipv4_address": "10.124.0.7",
   "location": null, "port": 1080, "weight": 100},
  {"online": true, "hostname": "no-address", "ipv4_address": null,
   "location": null, "port": 1080, "weight": 100},
  "of another shape"
]"#;

#[test]
fn mullvads_list_keeps_what_lies_in_its_own_network() {
    let exits = read_list(ExitSource::Mullvad, MULLVAD.as_bytes()).expect("taken");
    assert_eq!(
        lines(&exits),
        [
            "10.124.0.7:1080 JP Tokyo jp-tyo-wg-socks5-001.relays.mullvad.net up",
            "10.124.1.9:1080 SE Malmö se-mma-wg-socks5-002.relays.mullvad.net down",
        ]
    );
}

const IVPN: &str = r#"{"servers": [
  {"gateway": "jp2.gw.ivpn.net", "is_active": true, "in_maintenance": false,
   "country_code": "JP", "country": "Japan", "city": "Tokyo",
   "socks5": "socks5.jp2.gw.ivpn.net:10.1.0.66"},
  {"gateway": "se1.gw.ivpn.net", "is_active": true, "in_maintenance": true,
   "country_code": "SE", "city": "Stockholm",
   "socks5": "socks5.se1.gw.ivpn.net:10.1.0.5"},
  {"gateway": "the-gateway-itself", "is_active": true, "in_maintenance": false,
   "country_code": "SE", "city": "", "socks5": "socks5.x.gw.ivpn.net:10.1.0.1"},
  {"gateway": "without", "is_active": true, "in_maintenance": false,
   "country_code": "SE", "city": "Stockholm"}
], "config": {}}"#;

#[test]
fn ivpns_list_keeps_what_lies_in_its_own_network() {
    let exits = read_list(ExitSource::Ivpn, IVPN.as_bytes()).expect("taken");
    assert_eq!(
        lines(&exits),
        [
            "10.1.0.66:1080 JP Tokyo jp2.gw.ivpn.net up",
            "10.1.0.5:1080 SE Stockholm se1.gw.ivpn.net down",
        ]
    );
}

const OWN: &str = "\u{feff}# my exits
10.0.0.5
socks5h://127.0.0.1:1081/ se The cellar  # a comment
192.168.1.2:9000, JP
172.16.0.9:1080;attic

100.64.0.3:1080 Box
192.0.2.1:1080 JP a public one
socks5://name:word@10.0.0.6:1080
10.0.0.7:port
host.example:1080
";

#[test]
fn an_own_list_is_read_line_by_line() {
    let exits = read_list(ExitSource::Own, OWN.as_bytes()).expect("taken");
    assert_eq!(
        lines(&exits),
        [
            "10.0.0.5:1080 - -  up",
            "127.0.0.1:1081 SE - The cellar up",
            "192.168.1.2:9000 JP -  up",
            "172.16.0.9:1080 - - attic up",
            "100.64.0.3:1080 - - Box up",
        ]
    );
}

/// A name comes from somebody else: nothing in it can turn the text around
/// it, hide, or fill the page.
#[test]
fn names_keep_letters_digits_and_few_signs() {
    assert_eq!(plain("a\u{202e}b\nc<d>\u{200b}"), "abcd");
    assert_eq!(plain(&"n".repeat(1000)).len(), NAME_CHARS);
    assert_eq!(plain_some(Some("\u{2066}".to_owned())), None);
    assert_eq!(letters("jp").as_deref(), Some("JP"));
    for none in ["", "j", "jpn", "ß", "j1"] {
        assert_eq!(letters(none), None, "{none}");
    }
}

#[test]
fn what_is_no_list_is_not_taken() {
    for source in [ExitSource::Mullvad, ExitSource::Ivpn] {
        for text in ["", "<html>", "{}", "7"] {
            let read = read_list(source, text.as_bytes());
            assert_eq!(read, Err(NotTaken::Unreadable), "{source:?} {text}");
        }
    }
    let empty = [
        (ExitSource::Mullvad, "[]"),
        (ExitSource::Ivpn, r#"{"servers": []}"#),
        (ExitSource::Own, "# nothing"),
        (ExitSource::Own, "192.0.2.1:1080"),
    ];
    for (source, text) in empty {
        let read = read_list(source, text.as_bytes());
        assert_eq!(read, Err(NotTaken::NothingUsable), "{source:?} {text}");
    }
    assert_eq!(
        read_list(ExitSource::Own, &[0xff, 0xfe]),
        Err(NotTaken::Unreadable)
    );
}

#[test]
fn a_list_that_is_too_large_is_not_taken() {
    let most = usize::try_from(LIST_BYTES).expect("fits");
    let mut text = b"10.0.0.5\n#".to_vec();
    text.resize(most, b'x');
    assert_eq!(read_list(ExitSource::Own, &text).map(|e| e.len()), Ok(1));
    text.push(b'x');
    assert_eq!(read_list(ExitSource::Own, &text), Err(NotTaken::TooLarge));
    // Entries count whether or not they can be used.
    let most = usize::try_from(LIST_ENTRIES).expect("fits");
    let lines = |n: usize| format!("10.0.0.5\n{}", "no\n".repeat(n - 1));
    let read = read_list(ExitSource::Own, lines(most).as_bytes());
    assert_eq!(read.map(|e| e.len()), Ok(1));
    let read = read_list(ExitSource::Own, lines(most + 1).as_bytes());
    assert_eq!(read, Err(NotTaken::TooLarge));
}
