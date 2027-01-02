// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! No byte of a picture that arrives is on disk in the clear, neither of the
//! file as it was sent nor of its pixels, and none of a file that is played
//! while it arrives (D637, D851;
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#kyubis-own-caches)).
//!
//! An account with the stores kyubi gives it gets a picture in each format
//! kyubi shows, by each way a picture takes to the screen, encrypted and not.
//! Then every file of the account, and every file the run left in the
//! temporary directory, is searched for the picture. What was written and
//! removed again before the search is not seen here: `kyubi-e2e`'s
//! `inventory` names every place in the source that writes a file.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::{Cursor, Read as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use image::{DynamicImage, ImageFormat, RgbaImage};
use kyubi_decoder::Palette;
use kyubi_matrix::account::actor::{AccountEvent, Busy};
use kyubi_matrix::account::avatars::{AvatarAsk, AvatarWant, Avatars};
use kyubi_matrix::account::downloads::{Downloads, SentFile, Writes};
use kyubi_matrix::account::pictures::Pictures;
use kyubi_matrix::account::previews::{PreviewAnswer, PreviewFiles, PreviewWant, Previews};
use kyubi_matrix::account::rows::Keys;
use kyubi_matrix::account::{AccountDirs, build_client};
use kyubi_matrix::storage::AcctId;
use kyubi_player::{Part, Source as _};
use matrix_sdk::Client;
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk::ruma::{OwnedMxcUri, RoomId, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate, matchers};
use matrix_sdk_base::crypto::AttachmentEncryptor;
use matrix_sdk_test::JoinedRoomBuilder;
use serde_json::json;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};

use crate::databases::{Fixture, restore};
use crate::previews::settings;

/// The length of each piece of a picture that is searched for. Every
/// picture is noise, so a piece is found nowhere by chance.
const PIECE: usize = 16;

/// The side of a picture, in pixels.
const SIDE: u32 = 48;

fn joined() -> &'static RoomId {
    room_id!("!joined:example.org")
}

/// A picture of noise in `format`, different for each `seed`.
fn picture(seed: u64, format: ImageFormat) -> Vec<u8> {
    // xorshift64*: noise that is the same in every run.
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let pixels = RgbaImage::from_fn(SIDE, SIDE, |_, _| {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        let [r, g, b, ..] = state.wrapping_mul(0x2545_f491_4f6c_dd1d).to_be_bytes();
        image::Rgba([r, g, b, 255])
    });
    let pixels = DynamicImage::ImageRgba8(pixels);
    let pixels = if format == ImageFormat::Jpeg {
        DynamicImage::ImageRgb8(pixels.into_rgb8())
    } else {
        pixels
    };
    let mut out = Cursor::new(Vec::new());
    pixels.write_to(&mut out, format).expect("it is written");
    out.into_inner()
}

/// What is searched for, each with what it is.
#[derive(Default)]
struct Pieces(Vec<(String, Vec<u8>)>);

impl Pieces {
    /// Pieces from along the whole of `bytes`.
    fn of(&mut self, what: &str, bytes: &[u8]) {
        for tenth in 1..10 {
            let at = bytes.len() / 10 * tenth;
            let piece = bytes.get(at..at + PIECE).expect("it is long enough");
            self.0.push((what.to_owned(), piece.to_vec()));
        }
    }

    /// Pieces of decoded pixels, in the orders of colours a screen takes.
    fn of_pixels(&mut self, what: &str, rgba: &[u8]) {
        self.of(what, rgba);
        let swapped: Vec<u8> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&[r, g, b, a]| [b, g, r, a])
            .collect();
        self.of(what, &swapped);
        let without: Vec<u8> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&[r, g, b, _]| [r, g, b])
            .collect();
        self.of(what, &without);
    }

    /// What of the pieces is in `file`.
    fn within(&self, file: &[u8]) -> BTreeSet<&str> {
        // One look at each place of the file, however many pieces there are.
        let whole: HashMap<&[u8], &str> = self
            .0
            .iter()
            .map(|(what, piece)| (piece.as_slice(), what.as_str()))
            .collect();
        let starts: HashSet<[u8; 2]> = self.0.iter().map(|(_, p)| [p[0], p[1]]).collect();
        let mut may_start = vec![false; 1 << 16];
        for start in starts {
            may_start[usize::from(u16::from_be_bytes(start))] = true;
        }
        file.windows(PIECE)
            .filter(|w| may_start[usize::from(u16::from_be_bytes([w[0], w[1]]))])
            .filter_map(|w| whole.get(w).copied())
            .collect()
    }
}

/// The files under `dir`, changed since `since` if it says so.
fn files(dir: &Path, since: Option<SystemTime>, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        // Not through a link.
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            files(&entry.path(), since, out);
        } else if meta.is_file()
            && since.is_none_or(|since| meta.modified().is_ok_and(|at| at >= since))
        {
            out.push(entry.path());
        }
    }
}

/// Searches the files of the account in `dirs`, and all that changed in the
/// temporary directory since `start`, for `pieces`. The account keeps `sent`
/// bytes or more, sealed.
fn search(dirs: &AccountDirs, pieces: &Pieces, start: SystemTime, sent: usize) {
    let mut all = Vec::new();
    for dir in [&dirs.sdk, &dirs.cache] {
        let before = all.len();
        files(dir, None, &mut all);
        assert!(all.len() > before, "the account has files there");
    }
    let size = |path: &PathBuf| std::fs::metadata(path).map_or(0, |meta| meta.len());
    let kept: u64 = all.iter().map(size).sum();
    assert!(kept > sent as u64, "what arrived is kept, sealed");
    files(&std::env::temp_dir(), Some(start), &mut all);
    for path in all {
        // One another test removed meanwhile is not there to be read.
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let found = pieces.within(&bytes);
        assert!(found.is_empty(), "{} holds {found:?}", path.display());
    }
}

/// Puts `bytes` on the homeserver as `id`, whole and as a thumbnail.
async fn serve(server: &MatrixMockServer, id: &str, bytes: Vec<u8>) {
    for endpoint in ["download", "thumbnail"] {
        let path = format!("/_matrix/client/v1/media/{endpoint}/example.org/{id}");
        Mock::given(matchers::path(path))
            .respond_with(ResponseTemplate::new(200).set_body_raw(bytes.clone(), "image/png"))
            .mount(server.server())
            .await;
    }
}

fn plain(id: &str) -> MediaSource {
    MediaSource::Plain(OwnedMxcUri::from(format!("mxc://example.org/{id}")))
}

/// `bytes` encrypted, and what its event says of it as `id`.
fn sealed(id: &str, bytes: &[u8]) -> (Vec<u8>, MediaSource) {
    let mut reader = Cursor::new(bytes);
    let mut encryptor = AttachmentEncryptor::new(&mut reader);
    let mut content = Vec::new();
    encryptor.read_to_end(&mut content).expect("it encrypts");
    let mut file = serde_json::to_value(encryptor.finish()).expect("the keys serialise");
    file["url"] = json!(format!("mxc://example.org/{id}"));
    let file = serde_json::from_value(file).expect("a file");
    (content, MediaSource::Encrypted(file))
}

/// Puts `bytes`, encrypted, on the homeserver as `id`.
async fn encrypted(server: &MatrixMockServer, id: &str, bytes: &[u8]) -> MediaSource {
    let (content, source) = sealed(id, bytes);
    serve(server, id, content).await;
    source
}

async fn in_time<T>(answer: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(20), answer)
        .await
        .expect("an answer comes in time")
}

/// Shows the picture at `source` in the timeline, in the viewer and, where it
/// is not encrypted, as an avatar, and has it fetched to be saved. Returns
/// the pixels that were made of it.
async fn show(client: &Client, source: &MediaSource) -> Vec<Vec<u8>> {
    let (keys, acct) = (Keys::default(), AcctId::new_random());
    let room = keys.room(joined());
    let mut pixels = Vec::new();
    let (events, mut sent) = mpsc::unbounded_channel();

    let rules = Some(settings("joined", "joined", true));
    let pictures = Pictures::new(kyubi_decoder::Decoder::in_process());
    let mut previews = Previews::new(
        client.clone(),
        acct,
        keys.clone(),
        events.clone(),
        rules.clone(),
        pictures.clone(),
    );
    let preview = keys.preview(PreviewFiles {
        image: source.clone(),
        bytes: None,
        thumbnail: None,
        thumbnail_bytes: None,
        pending: false,
        drawing: None,
        small: false,
    });
    let want = PreviewWant {
        preview,
        room,
        clicked: true,
        shown: false,
        palette: Palette::PAPER,
    };
    previews.load(vec![want]);
    let shown = match in_time(sent.recv()).await {
        Some(AccountEvent::Preview {
            answer: PreviewAnswer::Loaded(shown),
            ..
        }) => Some(shown),
        _ => None,
    }
    .expect("the preview is shown");
    pixels.push(shown.rgba.clone());

    let mut downloads = Downloads::new(
        client.clone(),
        acct,
        keys.clone(),
        Busy::default(),
        rules.clone(),
        pictures.clone(),
    );
    let file = keys.file(SentFile {
        source: source.clone(),
        name: "fox".to_owned(),
        bytes: None,
        pending: false,
        own: true,
        picture: true,
        said: None,
    });
    let (done, answer) = oneshot::channel();
    downloads.view(file, room, Palette::PAPER, done);
    let viewed = match in_time(answer).await {
        Ok(PreviewAnswer::Loaded(viewed)) => Some(viewed),
        _ => None,
    }
    .expect("the viewer shows it");
    pixels.push(viewed.rgba.clone());
    let (done, answer) = oneshot::channel();
    downloads.fetch(file, room, done);
    let _fetched = in_time(answer)
        .await
        .expect("the fetch runs")
        .expect("it is fetched");

    if let MediaSource::Plain(uri) = source {
        let mut avatars = Avatars::new(client.clone(), acct, keys.clone(), events, rules, pictures);
        let want = AvatarWant {
            avatar: keys.avatar(uri),
            room: Some(room),
            asks: true,
        };
        avatars.load(&[AvatarAsk { want, anew: true }]);
        let image = match in_time(sent.recv()).await {
            Some(AccountEvent::Avatar { image, .. }) => Some(image),
            _ => None,
        }
        .expect("the avatar is shown");
        pixels.push(rgba(&image.0));
        pixels.push(image.0.to_vec());
        avatars.stop().await;
    }
    previews.stop().await;
    downloads.stop().await;
    pixels
}

#[tokio::test(flavor = "multi_thread")]
async fn no_picture_that_arrives_is_on_disk_in_the_clear() {
    // A file system may keep times to two seconds.
    let start = SystemTime::now() - Duration::from_secs(2);
    let fixture = Fixture::new().await;
    let (server, dirs) = (&fixture.server, &fixture.dirs);
    let client = build_client(&fixture.spec())
        .await
        .expect("the client is built");
    restore(&client).await;
    server
        .sync_room(&client, JoinedRoomBuilder::new(joined()))
        .await;

    let formats = [
        ("PNG", ImageFormat::Png),
        ("JPEG", ImageFormat::Jpeg),
        ("GIF", ImageFormat::Gif),
        ("WebP", ImageFormat::WebP),
    ];
    let mut pieces = Pieces::default();
    let (mut seed, mut sent) = (0, 0);
    for (name, format) in formats {
        for encrypts in [false, true] {
            seed += 1;
            let bytes = picture(seed, format);
            let id = format!("fox{seed}");
            let source = if encrypts {
                encrypted(server, &id, &bytes).await
            } else {
                serve(server, &id, bytes.clone()).await;
                plain(&id)
            };
            sent += bytes.len();
            let what = format!("{name}, encrypted: {encrypts}");
            pieces.of(&format!("{what}, the file"), &bytes);
            for pixels in show(&client, &source).await {
                pieces.of_pixels(&format!("{what}, its pixels"), &pixels);
            }
        }
    }

    // While the stores are open, with their journals, and closed.
    search(dirs, &pieces, start, sent);
    client.pause().await.expect("the stores close");
    search(dirs, &pieces, start, sent);
}

/// The homeserver gives the first `bytes` of the file `id` and never the rest.
async fn half(server: &MatrixMockServer, id: &str, bytes: Vec<u8>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let at = listener.local_addr().expect("its address");
    tokio::spawn(async move {
        let mut open = Vec::new();
        while let Ok((mut stream, _)) = listener.accept().await {
            let _request = stream.read(&mut [0; 8192]).await;
            let len = bytes.len() * 2;
            let head =
                format!("HTTP/1.1 200 OK\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n");
            let _closed = stream.write_all(head.as_bytes()).await;
            let _closed = stream.write_all(&bytes).await;
            open.push(stream);
        }
    });
    let elsewhere = format!("http://{at}/{id}");
    let path = format!("/_matrix/client/v1/media/download/example.org/{id}");
    Mock::given(matchers::path(path))
        .respond_with(ResponseTemplate::new(307).insert_header("Location", elsewhere))
        .mount(server.server())
        .await;
}

/// A file that is played is on disk in the clear neither while it plays nor
/// after, whether all of it came or its player closed before.
#[tokio::test(flavor = "multi_thread")]
async fn no_file_that_plays_is_on_disk_in_the_clear() {
    let start = SystemTime::now() - Duration::from_secs(2);
    let fixture = Fixture::new().await;
    let (server, dirs) = (&fixture.server, &fixture.dirs);
    let client = build_client(&fixture.spec())
        .await
        .expect("the client is built");
    restore(&client).await;
    server
        .sync_room(&client, JoinedRoomBuilder::new(joined()))
        .await;
    let (keys, busy) = (Keys::default(), Busy::default());
    let room = keys.room(joined());
    let mut downloads = Downloads::new(
        client.clone(),
        AcctId::new_random(),
        keys.clone(),
        busy.clone(),
        Some(settings("joined", "joined", true)),
        Pictures::new(kyubi_decoder::Decoder::in_process()),
    );

    let mut pieces = Pieces::default();
    let mut whole = 0;
    let mut playing = Vec::new();
    for (seed, (encrypts, cut)) in [(false, false), (true, false), (false, true), (true, true)]
        .into_iter()
        .enumerate()
    {
        // Noise, which is all that this asks of a video.
        let bytes = picture(seed as u64 + 50, ImageFormat::Png).repeat(8);
        let id = format!("lake{seed}");
        let (sent, source) = if encrypts {
            sealed(&id, &bytes)
        } else {
            (bytes.clone(), plain(&id))
        };
        let here = if cut { bytes.len() / 2 } else { bytes.len() };
        if cut {
            half(server, &id, sent[..here].to_vec()).await;
        } else {
            serve(server, &id, sent).await;
            whole += bytes.len();
        }
        pieces.of(&format!("encrypted: {encrypts}, cut: {cut}"), &bytes);

        let file = keys.file(SentFile {
            source,
            name: "lake.mp4".to_owned(),
            bytes: None,
            pending: false,
            own: false,
            picture: false,
            said: None,
        });
        let (done, answer) = oneshot::channel();
        downloads.play(file, room, done);
        let streamed = in_time(answer)
            .await
            .expect("the fetch runs")
            .expect("it plays");
        // What a player does with it: it reads all there is.
        let mut read = Vec::new();
        while read.len() < here {
            match streamed.part(read.len() as u64, 65_536) {
                Part::Bytes(part) => read.extend(part),
                Part::Later => tokio::time::sleep(Duration::from_millis(10)).await,
                Part::NoMore | Part::Never => break,
            }
        }
        assert!(read == bytes[..here], "it was given what was sent");
        playing.push(streamed);
    }
    // While they play, and once their players are closed and the account has
    // kept what it keeps.
    search(dirs, &pieces, start, 0);
    drop(playing);
    in_time(async {
        while busy.get() > 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    search(dirs, &pieces, start, whole);
    downloads.stop().await;
    client.pause().await.expect("the stores close");
    search(dirs, &pieces, start, whole);
}

/// The pixels in a PNG.
#[expect(
    clippy::disallowed_methods,
    reason = "the test decodes a picture it or kyubi made"
)]
fn rgba(png: &[u8]) -> Vec<u8> {
    let decoded = image::load_from_memory(png).expect("a PNG");
    decoded.into_rgba8().into_raw()
}

/// The search above finds what is there: a picture the user saves is in the
/// clear, as a file and, uncompressed, as pixels.
#[test]
fn the_search_finds_a_picture_in_the_clear() {
    let bytes = picture(99, ImageFormat::Png);
    let rgba = rgba(&bytes);
    let mut pieces = Pieces::default();
    pieces.of("the file", &bytes);
    pieces.of_pixels("its pixels", &rgba);
    let dir = std::env::temp_dir().join(format!("kyubi-t0-clear-{}", uuid::Uuid::new_v4()));
    let start = SystemTime::now() - Duration::from_secs(2);
    std::fs::create_dir_all(dir.join("deeper")).expect("a directory");
    kyubi_platform::write_received(
        &dir.join("deeper").join("saved.png"),
        &bytes,
        false,
        &Writes::default(),
    )
    .expect("it is saved");
    std::fs::write(dir.join("raw"), [b"before".as_slice(), &rgba].concat()).expect("written");
    let mut found = BTreeSet::new();
    let mut all = Vec::new();
    files(&dir, Some(start), &mut all);
    for path in all {
        found.extend(pieces.within(&std::fs::read(path).expect("it is read")));
    }
    let _removed = std::fs::remove_dir_all(&dir);
    assert_eq!(found, BTreeSet::from(["its pixels", "the file"]));
}
