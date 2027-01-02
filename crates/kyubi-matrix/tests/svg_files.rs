// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of an SVG the user attaches (D1375) through a started actor,
//! against matrix-sdk's `MatrixMockServer`: what the review says of it, and
//! what reaches the homeserver. Every identifier and file is synthetic.

use std::sync::atomic::{AtomicUsize, Ordering};

use kyubi_core::attachment::NameMode;
use kyubi_matrix::account::actor::{AccountHandle as _, Command, Options};
use kyubi_matrix::account::attachments::{Attachment, AttachmentSend, Done, Review, SvgGoes};
use kyubi_matrix::account::send_as::SendAs;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::path_regex;
use matrix_sdk::test_utils::wiremock::{Mock, Request, ResponseTemplate};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::actor_timelines::Account;
use crate::file_replies::{send, takes_files};
use crate::message_edits::{requests, start_with};

/// A drawing of 300 by 100 with what an editor leaves in one.
const SVG: &str = r##"<?xml version="1.0"?>
<!-- secret comment -->
<svg xmlns="http://www.w3.org/2000/svg" width="300" height="100"
   data-export="/home/alice/secret.png">
  <title>secret title</title>
  <rect width="300" height="100" fill="#204080"/>
</svg>"##;

async fn started(name: &str) -> Account {
    let options = Options {
        decoder: kyubi_decoder::Decoder::in_process(),
        ..Options::default()
    };
    let (account, _queue) = start_with(name, options).await;
    // Each upload gets an address of its own, as on a homeserver.
    let given = AtomicUsize::new(0);
    Mock::given(path_regex("/media/.*/upload"))
        .respond_with(move |_: &Request| {
            let file = given.fetch_add(1, Ordering::Relaxed);
            let stored = json!({ "content_uri": format!("mxc://hs.test/file{file}") });
            ResponseTemplate::new(200).set_body_json(stored)
        })
        .mount(account.server.server())
        .await;
    takes_files(&account).await;
    account
}

/// What the review says of `bytes`, at original quality where that is asked.
async fn review(account: &mut Account, bytes: &[u8], original_quality: bool) -> Review {
    let (done, review) = oneshot::channel();
    account.command(Command::PrepareAttachment {
        room: account.room,
        thread: None,
        attachment: Attachment {
            bytes: bytes.to_vec(),
            name: "plan.svg".to_owned(),
        },
        original_quality: Some(original_quality),
        done,
    });
    account.answer(review).await.expect("it is prepared")
}

/// Sends what `review` shows, and gives the event.
async fn sent(account: &mut Account, review: &Review) -> Value {
    let file = AttachmentSend {
        item: review.item,
        caption: None,
        name: NameMode::Neutral,
        confirmed: Vec::new(),
    };
    let me = SendAs::new(account.handle.acct());
    let queued = send(account, &file, None, None, me, true).await;
    queued.expect("it is queued");
    requests(account, "/send/", 1).await[0].1.clone()
}

/// The bodies that were uploaded, in their order.
async fn uploads(server: &MatrixMockServer) -> Vec<Vec<u8>> {
    let requests = server.server().received_requests().await;
    requests
        .unwrap_or_default()
        .into_iter()
        .filter(|request| request.url.path().ends_with("/upload"))
        .filter(|request| request.url.path().contains("/media/"))
        .map(|request| request.body)
        .collect()
}

fn holds(bytes: &[u8], part: &str) -> bool {
    bytes.windows(part.len()).any(|at| at == part.as_bytes())
}

/// By default a picture of the SVG goes, twice its own size, and the review
/// shows that picture. Nothing of the file itself is uploaded.
#[tokio::test(flavor = "multi_thread")]
async fn an_svg_is_sent_as_a_picture_of_it() {
    let mut account = started("svg-picture").await;
    let review = review(&mut account, SVG.as_bytes(), false).await;
    let svg = review.svg.expect("it is an SVG");
    assert_eq!((svg.goes, svg.missing_text), (SvgGoes::Picture, false));
    assert_eq!(review.done, Done::ReEncoded);
    assert_eq!(review.dimensions, Some((600, 200)));
    assert_eq!(review.mime_type, "image/webp");
    assert!(review.parse_ok && review.findings.is_empty());
    assert!(review.picture.is_some(), "the review shows it");

    let event = sent(&mut account, &review).await;
    assert_eq!(event["msgtype"], "m.image");
    assert_eq!(event["body"], "image.webp");
    assert_eq!(event["info"]["mimetype"], "image/webp");
    assert_eq!(
        (&event["info"]["w"], &event["info"]["h"]),
        (&600.into(), &200.into())
    );
    assert!(event["info"].get("thumbnail_url").is_none(), "{event}");
    let uploads = uploads(&account.server).await;
    assert_eq!(uploads.len(), 1);
    assert!(uploads[0].starts_with(b"RIFF") && !holds(&uploads[0], "secret"));
    account.stop().await;
}

/// At original quality the cleaned SVG goes, with a small picture as its
/// thumbnail, and the event gives both their sizes.
#[tokio::test(flavor = "multi_thread")]
async fn an_svg_at_original_quality_has_a_small_picture_beside_it() {
    let mut account = started("svg-itself").await;
    let review = review(&mut account, SVG.as_bytes(), true).await;
    let svg = review.svg.expect("it is an SVG");
    assert_eq!(svg.goes, SvgGoes::Itself);
    assert_eq!(review.mime_type, "image/svg+xml");
    assert_eq!(review.dimensions, Some((300, 100)), "its own size");
    assert!(review.parse_ok && review.findings.is_empty());
    assert!(review.picture.is_some(), "the review shows it");

    let event = sent(&mut account, &review).await;
    assert_eq!(event["msgtype"], "m.image");
    assert_eq!(event["body"], "image.svg");
    let info = &event["info"];
    assert_eq!(info["mimetype"], "image/svg+xml");
    assert_eq!((&info["w"], &info["h"]), (&300.into(), &100.into()));
    assert_eq!(info["thumbnail_info"]["mimetype"], "image/webp");
    assert!(info["thumbnail_url"].is_string(), "{event}");
    let uploads = uploads(&account.server).await;
    assert_eq!(uploads.len(), 2);
    let (file, small): (Vec<_>, Vec<_>) = uploads.iter().partition(|body| holds(body, "<svg"));
    assert_eq!((file.len(), small.len()), (1, 1));
    assert!(small[0].starts_with(b"RIFF"));
    assert_eq!(info["size"], file[0].len());
    assert_eq!(info["thumbnail_info"]["size"], small[0].len());
    assert!(!uploads.iter().any(|body| holds(body, "secret")));
    account.stop().await;
}

/// One that can't be drawn goes as a file, cleaned all the same, and one that
/// is no well-formed SVG is the text it was.
#[tokio::test(flavor = "multi_thread")]
async fn an_svg_that_cannot_be_drawn_goes_as_a_file() {
    let mut account = started("svg-file").await;
    // No size can be made of this one.
    let none = SVG.replace(
        "width=\"300\" height=\"100\"\n",
        "width=\"0\" height=\"0\"\n",
    );
    let shown = review(&mut account, none.as_bytes(), false).await;
    let svg = shown.svg.expect("it is an SVG");
    assert_eq!(svg.goes, SvgGoes::File);
    assert_eq!((shown.dimensions, shown.picture.is_none()), (None, true));
    assert!(shown.parse_ok && shown.findings.is_empty());

    let text = review(&mut account, b"a note about <svg>", false).await;
    assert_eq!(text.svg, None);

    let event = sent(&mut account, &shown).await;
    assert_eq!(event["msgtype"], "m.file");
    let uploads = uploads(&account.server).await;
    assert_eq!(uploads.len(), 1);
    assert!(holds(&uploads[0], "<svg") && !holds(&uploads[0], "secret"));
    account.stop().await;
}
