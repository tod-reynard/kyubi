// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Files read in pieces (`Downloads`, D1101), from a raw loopback listener,
//! so that the server can leave the length out, go on for ever or stop
//! within a file.

use kyubi_core::egress::{Destination, EgressSettings, NetworkPolicy, Stage, Transport};
use kyubi_net::{ClientInputs, DownloadError, KeyExchange, make_http_client};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;

/// How a server goes on after the head of its answer.
#[derive(Clone, Copy, Debug)]
enum Then {
    /// Pieces of 1000 bytes without end, in the transfer coding that names
    /// no length.
    Endless,
    /// Three such pieces and their end.
    Three,
    /// One such piece, and the connection closes.
    Breaks,
    /// A length that is too long, and nothing.
    TooLong,
    /// A length and the whole file.
    Whole,
    /// No file.
    Gone,
    /// The file is at another address.
    Moved,
}

/// Serves one file as `then` says, gives back what was asked, and how many
/// pieces were taken.
async fn serve(listener: TcpListener, then: Then) -> (String, usize) {
    let (mut stream, _from) = listener.accept().await.expect("a connection");
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(stream.read_u8().await.expect("a request"));
    }
    let chunk = [b"3e8\r\n".as_slice(), &[7; 1000], b"\r\n"].concat();
    let answer = match then {
        Then::Endless | Then::Three | Then::Breaks => "200 OK\r\nTransfer-Encoding: chunked",
        Then::TooLong => "200 OK\r\nContent-Length: 5001",
        Then::Whole => "200 OK\r\nContent-Length: 4",
        Then::Gone => "404 Not Found\r\nContent-Length: 0",
        Then::Moved => "302 Found\r\nLocation: http://127.0.0.1:9/file\r\nContent-Length: 0",
    };
    let answer = format!("HTTP/1.1 {answer}\r\n\r\n");
    stream.write_all(answer.as_bytes()).await.expect("sent");
    let most = match then {
        Then::Endless => 100_000,
        Then::Three => 3,
        Then::Breaks => 1,
        Then::TooLong | Then::Whole | Then::Gone | Then::Moved => 0,
    };
    let mut taken = 0;
    while taken < most && stream.write_all(&chunk).await.is_ok() {
        taken += 1;
    }
    let _closed = match then {
        Then::Three => stream.write_all(b"0\r\n\r\n").await,
        Then::Whole => stream.write_all(b"leaf").await,
        _ => Ok(()),
    };
    let head = String::from_utf8(head).expect("text");
    (head, taken)
}

async fn read(then: Then) -> (Result<Vec<u8>, DownloadError>, String, usize) {
    read_as(then, Some("synthetic")).await
}

/// Reads one file with `token`, or without one as a public file is read.
async fn read_as(
    then: Then,
    token: Option<&str>,
) -> (Result<Vec<u8>, DownloadError>, String, usize) {
    let settings = EgressSettings {
        third_party_on: false,
        require_tor: false,
        ipv4_only: false,
    };
    let permit = kyubi_core::egress::route(
        NetworkPolicy::Direct,
        Destination::Homeserver,
        Transport::Tcp,
        Stage::Account,
        false,
        settings,
    )
    .expect("a homeserver request over TCP is allowed");
    let inputs = ClientInputs {
        tor: None,
        os_revocation: None,
        gate: None,
        proxy: None,
        key_exchange: KeyExchange::default(),
        no_redirects: token.is_none(),
    };
    let client = make_http_client(permit, inputs).expect("a client");
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let port = listener.local_addr().expect("bound").port();
    let server = tokio::spawn(serve(listener, then));
    let url = format!("http://127.0.0.1:{port}/file");
    let downloads = client.downloads();
    let fits = |read| read <= 5000;
    let file = match token {
        Some(token) => downloads.read(&url, token, fits).await,
        None => downloads.read_public(&url, fits).await,
    };
    let (head, taken) = server.await.expect("the server ends");
    (file, head, taken)
}

/// A file whose length the server doesn't say is given up on once it is
/// longer than the caller allows, not once it ends; one that says so is not
/// read at all.
#[tokio::test]
async fn a_file_without_an_end_is_given_up_on() {
    let (file, _, taken) = read(Then::Endless).await;
    assert_eq!(file, Err(DownloadError::TooLong));
    assert!(taken < 100_000, "the server was cut off");
    let (file, _, _) = read(Then::TooLong).await;
    assert_eq!(file, Err(DownloadError::TooLong));
}

/// A file that fits is read whole, with the account's token and nothing that
/// names kyubi; one that ends early or isn't there is an error.
#[tokio::test]
async fn a_file_is_read_whole_or_not_at_all() {
    let (file, head, _) = read(Then::Three).await;
    assert_eq!(file, Ok(vec![7; 3000]));
    let head = head.to_ascii_lowercase();
    assert!(head.contains("authorization: bearer synthetic"));
    assert!(!head.contains("kyubi"));
    assert_eq!(read(Then::Whole).await.0, Ok(b"leaf".to_vec()));
    assert_eq!(read(Then::Breaks).await.0, Err(DownloadError::Failed));
    assert_eq!(read(Then::Gone).await.0, Err(DownloadError::Status(404)));
}

/// A public file is asked for without a token and without a word of what
/// asks. A server that sends the client elsewhere gets no second request.
#[tokio::test]
async fn a_public_file_is_read_from_its_own_host_alone() {
    let (file, head, _) = read_as(Then::Whole, None).await;
    assert_eq!(file, Ok(b"leaf".to_vec()));
    let head = head.to_ascii_lowercase();
    assert!(head.contains("user-agent: mozilla/5.0\r\n"));
    for word in ["authorization", "cookie", "kyubi", "matrix"] {
        assert!(!head.contains(word), "{word}");
    }
    let (file, _, _) = read_as(Then::Moved, None).await;
    assert_eq!(file, Err(DownloadError::Status(302)));
}
