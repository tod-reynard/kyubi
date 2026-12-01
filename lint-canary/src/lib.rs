// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Calls every disallowed path once that this crate can load. Each call must be
//! reported by clippy under the root clippy.toml. This crate depends on reqwest
//! but not on matrix-sdk, GPUI, tokio or jiff, so it also shows how clippy
//! treats clippy.toml entries for crates it does not load (Q54).

/// One call per disallowed path.
pub fn canary() {
    let _built = reqwest::Client::new();
    let _builder = reqwest::Client::builder();
    let _named: Option<reqwest::Client> = None;
    let _custom = reqwest::Proxy::custom(|_url| None::<String>);
    let _proxy_type: Option<reqwest::Proxy> = None;
    let _socket = std::net::TcpStream::connect("127.0.0.1:9");
    let _udp: Option<std::net::UdpSocket> = None;
    std::thread::sleep(std::time::Duration::from_millis(0));
}
