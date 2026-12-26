// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Why a request got no answer, in one written-out word for the log (D771).
//!
//! The texts of reqwest's and the operating system's errors can hold a URL,
//! an address or a path, so none of them is ever logged. What is logged is
//! one of the words here.

use std::error::Error;
use std::io;

use crate::gate::GateClosed;

/// The word for a request that failed below HTTP: where it failed, and for a
/// failed connection what the operating system or TLS said.
#[must_use]
pub fn request_word(error: &reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "timeout"
    } else if error.is_connect() {
        connect_word(error)
    } else if error.is_redirect() {
        "redirect"
    } else if error.is_body() || error.is_decode() {
        "answer_cut"
    } else if error.is_builder() {
        "request_not_built"
    } else {
        // The connection was there and closed before the answer.
        beneath(error).unwrap_or("connection_lost")
    }
}

/// What kept a connection from being made.
fn connect_word(error: &reqwest::Error) -> &'static str {
    let mut cause = error.source();
    while let Some(e) = cause {
        if e.is::<GateClosed>() {
            return "gate_closed";
        }
        if let Some(word) = private_word(&e.to_string()) {
            return word;
        }
        cause = e.source();
    }
    match beneath(error) {
        // tokio-rustls wraps what rustls refused in this kind.
        Some("invalid_data") => "tls",
        Some(word) => word,
        None => "connect",
    }
}

/// The word for an error of a type that its crate keeps private, by its
/// fixed text, which is compared here and not logged: hyper-util 0.1.21's
/// `ConnectError`, `SocksError` and `TunnelError`, and reqwest 0.13.5's
/// `DnsError`. A `SocksError` also names no source, so what the operating
/// system said of the proxy cannot be read.
fn private_word(text: &str) -> Option<&'static str> {
    if matches!(text, "dns error" | "error resolving DNS") {
        return Some("dns");
    }
    if let Some(socks) = text.strip_prefix("SOCKS error: ") {
        return Some(match socks {
            "failed to create underlying connection" => "proxy_unreachable",
            "io error during SOCKS handshake" => "proxy_lost",
            "server does not support user/pass authentication"
            | "server implements authentication incorrectly"
            | "credentials not accepted" => "proxy_login",
            // What the proxy, or Tor, answered of the way to the server.
            "network unreachable" | "host unreachable" => "unreachable",
            "connection refused" => "connection_refused",
            "ttl expired" => "timeout",
            "connection not allowed" => "proxy_refused",
            _ => "proxy",
        });
    }
    match text.strip_prefix("tunnel error: ")? {
        "failed to create underlying connection" => Some("proxy_unreachable"),
        "io error establishing tunnel" | "unexpected end of file" => Some("proxy_lost"),
        "proxy authorization required" => Some("proxy_login"),
        "unsuccessful" => Some("proxy_refused"),
        _ => Some("proxy"),
    }
}

/// The word for the first of `error`'s causes that the operating system
/// gave.
fn beneath(error: &reqwest::Error) -> Option<&'static str> {
    let mut cause = error.source();
    while let Some(e) = cause {
        if let Some(io) = e.downcast_ref::<io::Error>() {
            return Some(io_word(innermost(io)));
        }
        cause = e.source();
    }
    None
}

/// The error of the operating system that `error` wraps, which `source`
/// passes over: hyper-util and rustls each put theirs in another.
fn innermost(mut error: &io::Error) -> &io::Error {
    while let Some(inner) = error.get_ref().and_then(|e| e.downcast_ref()) {
        error = inner;
    }
    error
}

/// The word for what the operating system said of a connection or a file.
#[must_use]
pub fn io_word(error: &io::Error) -> &'static str {
    use io::ErrorKind as Kind;
    match error.kind() {
        Kind::ConnectionRefused => "connection_refused",
        Kind::ConnectionReset | Kind::ConnectionAborted | Kind::BrokenPipe => "connection_lost",
        Kind::HostUnreachable | Kind::NetworkUnreachable | Kind::NetworkDown => "unreachable",
        Kind::AddrNotAvailable => "no_address",
        Kind::TimedOut => "timeout",
        Kind::UnexpectedEof => "unexpected_end",
        Kind::InvalidData => "invalid_data",
        Kind::NotFound => "file_not_found",
        Kind::PermissionDenied => "permission_denied",
        Kind::AlreadyExists => "file_exists",
        Kind::StorageFull => "disk_full",
        Kind::QuotaExceeded => "disk_quota",
        Kind::ReadOnlyFilesystem => "read_only_disk",
        Kind::ResourceBusy => "file_busy",
        _ => "io",
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::io_word;

    #[test]
    fn a_full_disk_and_a_refused_connection_have_words_of_their_own() {
        for (kind, word) in [
            (io::ErrorKind::StorageFull, "disk_full"),
            (io::ErrorKind::ConnectionRefused, "connection_refused"),
            (io::ErrorKind::PermissionDenied, "permission_denied"),
            (io::ErrorKind::Other, "io"),
        ] {
            // The text is a path, as many of the standard library's are.
            assert_eq!(io_word(&io::Error::new(kind, "/some/path")), word);
        }
    }
}
