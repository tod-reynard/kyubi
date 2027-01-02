// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of files that play while they are fetched
//! (`kyubi_matrix::account::streams`, D851) against matrix-sdk's
//! `MatrixMockServer`, which sends the request on to a server that gives its
//! answer in pieces: what has arrived can be read, from any place and
//! decrypted; a connection that breaks off is asked for again and changes
//! nothing; an altered file gives nothing more; one that is too large is not
//! read; only a whole and compared file is kept; and the fetch ends with who
//! asked for it. Every identifier is synthetic.

use std::io::{Cursor, Read as _};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use kyubi_matrix::account::actor::Busy;
use kyubi_matrix::account::avatars::AuthenticatedMedia;
use kyubi_matrix::account::downloads::{Downloads, NotFetched, SentFile};
use kyubi_matrix::account::pictures::Pictures;
use kyubi_matrix::account::rows::Keys;
use kyubi_matrix::account::streams::Streamed;
use kyubi_matrix::storage::AcctId;
use kyubi_player::{NotPlayed, Part, Source as _, Standing};
use matrix_sdk::ruma::api::MatrixVersion;
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk::ruma::{OwnedMxcUri, RoomId, room_id};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate, matchers};
use matrix_sdk_base::crypto::AttachmentEncryptor;
use matrix_sdk_test::JoinedRoomBuilder;
use serde_json::json;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};

use crate::mock_server::Server;

const MOST: u32 = 1024 * 1024;

/// What the server that gives its answers in pieces does next.
enum Says {
    /// Begins an answer that will have so many bytes.
    Begins(usize),
    Bytes(Vec<u8>),
    /// The connection breaks off.
    Breaks,
}

/// The server's side of one file.
struct Piecemeal {
    says: mpsc::UnboundedSender<Says>,
    /// How many connections it had.
    asked: Arc<AtomicUsize>,
}

impl Piecemeal {
    fn say(&self, says: impl IntoIterator<Item = Says>) {
        for says in says {
            self.says.send(says).expect("the server runs");
        }
    }

    /// Begins an answer of `len` bytes and gives `bytes` of it.
    fn begins(&self, len: usize, bytes: &[u8]) {
        self.say([Says::Begins(len), Says::Bytes(bytes.to_vec())]);
    }
}

fn joined() -> &'static RoomId {
    room_id!("!joined:example.org")
}

fn download(id: &str) -> String {
    format!("/_matrix/client/v1/media/download/example.org/{id}")
}

/// A homeserver and one account's fetches.
struct Account {
    server: Server,
    keys: Keys,
    busy: Busy,
    downloads: Downloads,
}

impl Account {
    async fn new() -> Self {
        let server = Server::new().await;
        let client = server
            .client_builder()
            .server_versions(vec![MatrixVersion::V1_11])
            .build()
            .await;
        client
            .set_media_fetcher(Arc::new(AuthenticatedMedia::default()))
            .await;
        server
            .sync_room(&client, JoinedRoomBuilder::new(joined()))
            .await;
        let (keys, busy) = (Keys::default(), Busy::default());
        let downloads = Downloads::new(
            client,
            AcctId::new_random(),
            keys.clone(),
            busy.clone(),
            None,
            Pictures::new(kyubi_decoder::Decoder::in_process()),
        );
        Self {
            server,
            keys,
            busy,
            downloads,
        }
    }

    /// The homeserver gives the file `id` in pieces.
    async fn piecemeal(&self, id: &str) -> Piecemeal {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let at = listener.local_addr().expect("its address");
        let (says, mut said) = mpsc::unbounded_channel();
        let asked = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&asked);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::Relaxed);
                let _request = stream.read(&mut [0; 8192]).await;
                loop {
                    let sent = match said.recv().await {
                        Some(Says::Begins(len)) => {
                            let head = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n"
                            );
                            stream.write_all(head.as_bytes()).await
                        }
                        Some(Says::Bytes(bytes)) => stream.write_all(&bytes).await,
                        Some(Says::Breaks) => break,
                        None => return,
                    };
                    if sent.is_err() {
                        break;
                    }
                }
            }
        });
        let elsewhere = format!("http://{at}/{id}");
        self.answers(
            id,
            ResponseTemplate::new(307).insert_header("Location", elsewhere),
        )
        .await;
        Piecemeal { says, asked }
    }

    async fn answers(&self, id: &str, answer: ResponseTemplate) {
        Mock::given(matchers::path(download(id)))
            .respond_with(answer)
            .mount(self.server.server())
            .await;
    }

    async fn play(&mut self, source: &MediaSource) -> Result<Streamed, NotFetched> {
        let (done, answer) = oneshot::channel();
        let key = self.keys.file(sent(source.clone()));
        self.downloads.play(key, self.keys.room(joined()), done);
        tokio::time::timeout(Duration::from_secs(20), answer)
            .await
            .expect("an answer comes in time")
            .expect("the fetch runs")
    }

    /// The requests for files so far.
    async fn asked(&self) -> usize {
        let requests = self.server.server().received_requests().await;
        requests
            .unwrap_or_default()
            .iter()
            .filter(|request| request.url.path().contains("/media/download/"))
            .count()
    }

    async fn rests(&self) {
        until("the account rests", || self.busy.get() == 0).await;
    }
}

async fn until(what: &str, enough: impl Fn() -> bool) {
    for _ in 0..800 {
        if enough() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    unreachable!("in time: {what}");
}

fn sent(source: MediaSource) -> SentFile {
    SentFile {
        source,
        name: "fox.mp4".to_owned(),
        bytes: None,
        pending: false,
        own: false,
        picture: false,
        said: None,
    }
}

fn plain(id: &str) -> MediaSource {
    MediaSource::Plain(OwnedMxcUri::from(format!("mxc://example.org/{id}")))
}

/// `file` encrypted, and where its event says it is.
fn encrypted(id: &str, file: &[u8]) -> (Vec<u8>, MediaSource) {
    let mut reader = Cursor::new(file);
    let mut encryptor = AttachmentEncryptor::new(&mut reader);
    let mut content = Vec::new();
    encryptor.read_to_end(&mut content).expect("it encrypts");
    let mut keys = serde_json::to_value(encryptor.finish()).expect("the keys serialise");
    keys["url"] = json!(format!("mxc://example.org/{id}"));
    let keys = serde_json::from_value(keys).expect("a file");
    (content, MediaSource::Encrypted(keys))
}

/// A file in which no two places look the same.
fn long() -> Vec<u8> {
    (0..100_000_u32)
        .flat_map(|n| n.wrapping_mul(2_654_435_761).to_le_bytes())
        .collect()
}

/// Reads `most` bytes from `at`, and says what it got where that is not bytes.
fn read(streamed: &Streamed, at: usize, most: u32) -> Result<Vec<u8>, &'static str> {
    match streamed.part(at as u64, most) {
        Part::Bytes(bytes) => Ok(bytes),
        Part::NoMore => Err("no more"),
        Part::Later => Err("later"),
        Part::Never => Err("never"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_has_arrived_plays_from_any_place() {
    let mut account = Account::new().await;
    let file = long();
    let (content, source) = encrypted("fox", &file);
    let server = account.piecemeal("fox").await;
    let half = content.len() / 2 + 7;
    server.begins(content.len(), &content[..half]);
    let streamed = account.play(&source).await.expect("it begins");
    assert_eq!(streamed.size(), Some(content.len() as u64));
    until("half of it", || streamed.here() == half as u64).await;
    for (at, most) in [
        (0, 16),
        (1, 1),
        (15, 40),
        (16, 16),
        (4099, 70_000),
        (half - 3, 3),
    ] {
        let there = read(&streamed, at, most).expect("it is there");
        assert_eq!(there, file[at..at + most as usize], "from {at}");
    }
    // As much as there is.
    assert_eq!(read(&streamed, half - 3, 100).map(|b| b.len()), Ok(3));
    assert_eq!(read(&streamed, half, 1), Err("later"));
    assert_eq!(streamed.standing(), Standing::Coming);
    server.say([Says::Bytes(content[half..].to_vec())]);
    until("all of it", || streamed.standing() == Standing::Whole).await;
    let last = read(&streamed, file.len() - 5, MOST);
    assert_eq!(last.as_deref(), Ok(&file[file.len() - 5..]));
    assert_eq!(read(&streamed, file.len(), 1), Err("no more"));
    drop(streamed);
    account.rests().await;

    // It was kept: no request goes out the next time.
    let streamed = account.play(&source).await.expect("it is there");
    assert_eq!(account.asked().await, 1);
    assert_eq!(read(&streamed, 0, MOST).as_ref(), Ok(&file));
    assert_eq!(read(&streamed, file.len(), 1), Err("no more"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_broken_connection_changes_nothing() {
    let mut account = Account::new().await;
    let file = long();
    let (content, source) = encrypted("fox", &file);
    let server = account.piecemeal("fox").await;
    server.begins(content.len(), &content[..1000]);
    server.say([Says::Breaks]);
    let streamed = account.play(&source).await.expect("it begins");
    until("its start", || streamed.here() == 1000).await;
    server.begins(content.len(), &content[..500]);
    until("another try", || server.asked.load(Ordering::Relaxed) == 2).await;
    // What was there stays there.
    assert_eq!(read(&streamed, 0, 1000).as_deref(), Ok(&file[..1000]));
    server.say([Says::Bytes(content[500..].to_vec())]);
    until("all of it", || streamed.standing() == Standing::Whole).await;
    assert_eq!(read(&streamed, 0, MOST).as_ref(), Ok(&file));
}

/// A server that changes one byte: what came before the end plays, and
/// nothing after.
#[tokio::test(flavor = "multi_thread")]
async fn an_altered_file_gives_nothing_more() {
    let mut account = Account::new().await;
    let file = long();
    let (mut content, source) = encrypted("fox", &file);
    content[70_000] ^= 1;
    let server = account.piecemeal("fox").await;
    let (start, end) = content.split_at(100_000);
    server.begins(content.len(), start);
    let streamed = account.play(&source).await.expect("it begins");
    until("its start", || streamed.here() == 100_000).await;
    read(&streamed, 0, 10).expect("it plays so far");
    server.say([Says::Bytes(end.to_vec())]);
    let altered = Standing::Refused(NotPlayed::Altered);
    until("its end", || streamed.standing() == altered).await;
    assert_eq!(read(&streamed, 0, 10), Err("never"));
    account.rests().await;
    // Nor is it kept.
    server.say([Says::Breaks]);
    server.begins(content.len(), &[]);
    let again = account.play(&source).await.expect("it begins");
    assert_eq!(again.standing(), Standing::Coming);
    assert_eq!(account.asked().await, 2);
}

/// Half a gigabyte is the most, and what says to be more isn't read at all.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_is_too_large_is_not_fetched() {
    let mut account = Account::new().await;
    let server = account.piecemeal("fox").await;
    server.begins(512 * 1024 * 1024 + 1, b"fox");
    let streamed = account.play(&plain("fox")).await.expect("it begins");
    let refused = Standing::Refused(NotPlayed::TooLarge);
    assert_eq!(streamed.standing(), refused);
    account.rests().await;
    assert_eq!(streamed.here(), 0);
    assert_eq!(read(&streamed, 0, 1), Err("never"));
}

/// Nothing goes on that nobody plays any more, and what is there still plays
/// after the account stops.
#[tokio::test(flavor = "multi_thread")]
async fn the_fetch_ends_with_its_player_and_with_the_account() {
    let mut account = Account::new().await;
    let server = account.piecemeal("fox").await;
    server.begins(1000, b"fox");
    let streamed = account.play(&plain("fox")).await.expect("it begins");
    until("its start", || streamed.here() == 3).await;
    assert_eq!(account.busy.get(), 1);
    drop(streamed);
    account.rests().await;

    server.say([Says::Breaks]);
    server.begins(1000, b"fox");
    let streamed = account.play(&plain("fox")).await.expect("it begins");
    until("its start", || streamed.here() == 3).await;
    account.downloads.stop().await;
    assert_eq!(streamed.standing(), Standing::Lost);
    assert_eq!(read(&streamed, 0, 9).as_deref(), Ok(&b"fox"[..]));
    assert_eq!(read(&streamed, 3, 9), Err("no more"));
}

/// The request is the very one the SDK sends for the same file (D23).
#[tokio::test(flavor = "multi_thread")]
async fn the_request_is_the_sdks() {
    let mut account = Account::new().await;
    let answer = ResponseTemplate::new(200).set_body_raw(b"fox".to_vec(), "video/mp4");
    account.answers("fox", answer).await;
    let (done, answer) = oneshot::channel();
    let key = account.keys.file(sent(plain("fox")));
    let room = account.keys.room(joined());
    account.downloads.fetch(key, room, done);
    answer.await.expect("the fetch runs").expect("it comes");
    let streamed = account.play(&plain("fox")).await.expect("it begins");
    until("all of it", || streamed.standing() == Standing::Whole).await;
    let requests = account.server.server().received_requests().await;
    let requests: Vec<_> = requests
        .unwrap_or_default()
        .into_iter()
        .filter(|request| request.url.path().contains("/media/download/"))
        .collect();
    let [saved, played] = requests.as_slice() else {
        unreachable!("one for each");
    };
    assert!(saved.headers.contains_key("authorization"));
    assert_eq!(saved.method, played.method);
    assert_eq!(saved.url, played.url);
    assert_eq!(saved.headers, played.headers);
    assert_eq!(saved.body, played.body);
}

/// A refusal is final; a busy server is asked again when it says.
#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_is_final_and_a_busy_server_is_asked_again() {
    let mut account = Account::new().await;
    let gone = account.play(&plain("gone")).await;
    assert_eq!(gone.map(|_| ()), Err(NotFetched::Failed));
    assert_eq!(account.asked().await, 1);
    Mock::given(matchers::path(download("fox")))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "2"))
        .up_to_n_times(1)
        .mount(account.server.server())
        .await;
    let answer = ResponseTemplate::new(200).set_body_raw(b"fox".to_vec(), "video/mp4");
    account.answers("fox", answer).await;
    let from = std::time::Instant::now();
    let streamed = account.play(&plain("fox")).await.expect("it begins");
    assert!(from.elapsed() >= Duration::from_secs(2));
    until("all of it", || streamed.standing() == Standing::Whole).await;
    assert_eq!(read(&streamed, 0, 9).as_deref(), Ok(&b"fox"[..]));
}
