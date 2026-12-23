// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The ffmpeg routes of the processing step
//! ([D51, D52](../../../docs/architecture.md#decision-records),
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#video-audio-documents-and-archives)):
//! no ffmpeg, a `tor` account, an ffmpeg found on `PATH` and approved, and
//! the configured one.
//!
//! The tests that run a real ffmpeg find it on this process's `PATH`, as
//! kyubi does before it asks the user, and skip with a message when there
//! is none: nothing here installs one. Without ffmpeg they show only that
//! none runs where none is given.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

use kyubi_core::attachment::{FindingKind, MimeKey, Unstrippable};
use kyubi_core::egress::NetworkPolicy;
use kyubi_media::ffmpeg::{Container, FfmpegPath, find_on_path};
use kyubi_media::{Done, Ffmpeg, MediaError, Outcome, Prepared, Settings, examine, process};

/// The strings `scripts/media-corpus.sh` writes into the videos' metadata,
/// the location's ISO 6709 text among them.
const VIDEO_SEEDS: [&[u8]; 4] = [b"CorpusCam", b"CorpusSoft", b"Corpus title", b"+12.3456"];

/// The corpus videos' creation time, 2001-02-03 04:05:06 UTC, as the
/// headers hold it: seconds since 1904, big-endian.
const CREATED: [u8; 4] = 3_064_017_906_u32.to_be_bytes();

static NEXT_DIR: AtomicU32 = AtomicU32::new(0);

fn read(file: &str) -> Vec<u8> {
    let path = format!("{}/tests/corpus/{file}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).expect("a file of the corpus")
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// A new, empty directory of this test run, standing in for the private
/// directory the account actor makes owner-only.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "kyubi-media-ffmpeg-{}-{}-{name}",
        std::process::id(),
        NEXT_DIR.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    dir
}

fn is_empty(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .expect("the scratch directory")
        .next()
        .is_none()
}

fn settings(ffmpeg: Option<Ffmpeg>, policy: NetworkPolicy) -> Settings {
    Settings {
        strip: true,
        original_quality: false,
        unstrippable: Unstrippable::Ask,
        max_dimension: 2048,
        jpeg_quality: 85,
        ffmpeg,
        policy,
    }
}

/// An ffmpeg that cannot start: a run that reached it would fail with
/// [`MediaError::Ffmpeg`].
fn absent(dir: &Path) -> Ffmpeg {
    Ffmpeg::new(dir.join("no-such-ffmpeg"), dir.to_path_buf())
}

/// The ffmpeg on this process's `PATH`, as kyubi would offer it, or `None`
/// with a message saying the test is skipped.
fn installed(test: &str) -> Option<PathBuf> {
    let found = std::env::var_os("PATH").and_then(|path| find_on_path(&path));
    if found.is_none() {
        skip(test, "no ffmpeg on PATH (this test does not install one)");
    }
    found
}

/// Says on stderr that `test` is skipped, and why.
#[expect(
    clippy::print_stderr,
    reason = "a test without ffmpeg says that it is skipped"
)]
fn skip(test: &str, why: &str) {
    eprintln!("{test}: skipped, {why}");
}

/// A small AVIF image written by the installed ffmpeg, or `None` when its
/// build has no AV1 encoder.
fn avif(program: &Path, dir: &Path) -> Option<Vec<u8>> {
    let out = dir.join("made.avif");
    for encoder in ["libaom-av1", "libsvtav1", "librav1e"] {
        let status = Command::new(program)
            .args(["-nostdin", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc=size=64x48:rate=1")
            .args(["-frames:v", "1", "-c:v", encoder, "-still-picture", "1"])
            .arg(&out)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if status.is_ok_and(|s| s.success()) {
            let bytes = std::fs::read(&out).ok()?;
            let _removed = std::fs::remove_file(&out);
            return Some(bytes);
        }
    }
    None
}

/// Without an ffmpeg, a video is left as it is and asked about, as before
/// ffmpeg was built; with one that is not given to a `tor` account, the
/// same.
#[test]
fn without_ffmpeg_or_on_tor_a_video_is_asked_about() {
    let dir = scratch("none");
    for (ffmpeg, policy) in [
        (None, NetworkPolicy::Direct),
        (Some(absent(&dir)), NetworkPolicy::Tor),
        (Some(absent(&dir)), NetworkPolicy::TorExternal),
    ] {
        let tor = ffmpeg.is_some();
        let (sniffed, outcome) = process(&read("clip.mp4"), &settings(ffmpeg, policy))
            .expect("nothing runs, so nothing fails");
        assert_eq!(sniffed.mime, Some(MimeKey::Mp4));
        assert!(
            matches!(outcome, Outcome::Ask { .. }),
            "asked about (Tor: {tor})"
        );
    }
    assert!(is_empty(&dir), "no input file was written");
}

/// A run asked for directly on a Tor account is refused before anything is
/// written or started.
#[test]
fn a_run_for_a_tor_account_is_refused() {
    let dir = scratch("tor");
    let ffmpeg = absent(&dir);
    for policy in [NetworkPolicy::Tor, NetworkPolicy::TorExternal] {
        assert_eq!(
            ffmpeg.still_to_png(b"bytes", policy),
            Err(MediaError::FfmpegRefused)
        );
        assert_eq!(
            ffmpeg.remux(Container::Mp4, b"bytes", policy),
            Err(MediaError::FfmpegRefused)
        );
    }
    assert!(is_empty(&dir), "no input file was written");
}

/// A direct account with an ffmpeg given runs it where the core says: a
/// video is stripped through it. An ffmpeg that cannot start fails the
/// step, and a HEIC image's input file is deleted whatever the outcome.
#[test]
fn a_given_ffmpeg_that_cannot_start_fails_the_step_and_leaves_no_file() {
    let dir = scratch("absent");
    let video = process(
        &read("clip.mp4"),
        &settings(Some(absent(&dir)), NetworkPolicy::Direct),
    );
    assert!(matches!(video, Err(MediaError::Ffmpeg)));
    let ftyp_heic = [
        0, 0, 0, 24, b'f', b't', b'y', b'p', b'h', b'e', b'i', b'c', 0, 0, 0, 0, b'm', b'i', b'f',
        b'1', b'h', b'e', b'i', b'c',
    ];
    assert_eq!(examine(&ftyp_heic).sniffed.mime, Some(MimeKey::Heic));
    assert_eq!(
        absent(&dir).still_to_png(&ftyp_heic, NetworkPolicy::Direct),
        Err(MediaError::Ffmpeg)
    );
    assert!(is_empty(&dir), "the input file was deleted");
}

/// The setting's three readings, and the value an approval writes.
#[test]
fn the_ffmpeg_path_setting_reads_unset_none_or_a_program() {
    assert_eq!(FfmpegPath::from_setting(""), FfmpegPath::Unset);
    assert_eq!(FfmpegPath::from_setting("none"), FfmpegPath::Never);
    let program = std::env::temp_dir().join("ffmpeg");
    let path = program.to_str().expect("a UTF-8 path");
    assert_eq!(
        FfmpegPath::from_setting(path),
        FfmpegPath::Program(program.clone())
    );
    assert_eq!(FfmpegPath::Unset.to_setting(), None);
    assert_eq!(
        FfmpegPath::Never.to_setting().as_deref(),
        Some(OsStr::new("none"))
    );
    assert_eq!(
        FfmpegPath::Program(program.clone()).to_setting().as_deref(),
        Some(program.as_os_str())
    );
}

/// `PATH` is searched for the program by its full name, in order, and a
/// relative directory is never searched.
#[test]
fn ffmpeg_is_found_on_path_by_full_path_only_in_absolute_directories() {
    let name = format!("ffmpeg{}", std::env::consts::EXE_SUFFIX);
    let first = scratch("path-first");
    let second = scratch("path-second");
    std::fs::write(second.join(&name), b"").expect("a stand-in program");
    let path = std::env::join_paths([first.clone(), second.clone()]).expect("a PATH");
    assert_eq!(find_on_path(&path), Some(second.join(&name)));
    let none = std::env::join_paths([first]).expect("a PATH");
    assert_eq!(find_on_path(&none), None);
    let relative = std::env::join_paths([PathBuf::from("relative-dir")]).expect("a PATH");
    assert_eq!(find_on_path(&relative), None);
}

/// The approved `PATH` ffmpeg strips a video: the streams are copied
/// without the metadata the corpus script wrote, the output is parsed again
/// from its bytes, and that parse finds no location, device, person or
/// software part. A zeroed header date is still a `Time` finding to
/// confirm: `inventory` counts the tag, whatever its value.
#[test]
fn an_approved_path_ffmpeg_strips_a_video() {
    let Some(program) = installed("an_approved_path_ffmpeg_strips_a_video") else {
        return;
    };
    let approved = FfmpegPath::from_setting(program.to_str().expect("a UTF-8 path"));
    let FfmpegPath::Program(program) = approved else {
        panic!("an approved path is a program");
    };
    let dir = scratch("video");
    for (file, mime) in [("clip.mp4", MimeKey::Mp4), ("clip.mov", MimeKey::QuickTime)] {
        let ffmpeg = Ffmpeg::new(program.clone(), dir.clone());
        let prepared = Prepared::new(read(file), &settings(Some(ffmpeg), NetworkPolicy::Direct))
            .expect("stripped through ffmpeg");
        assert_eq!(prepared.done(), Done::Processed, "{file}");
        assert_eq!(prepared.sniffed().mime, Some(mime), "{file}");
        assert!(prepared.inventory().parse_ok, "{file}: the output reads");
        // What is left to confirm is a `Time` finding at most: `+bitexact`
        // writes the header dates as zero, and nom-exif still reports the
        // `CreateDate` tag, so the inventory counts it (the date itself is
        // gone, checked below).
        assert!(
            prepared
                .inventory()
                .findings
                .iter()
                .all(|f| f.kind == FindingKind::Time),
            "{file}: no location, device, person, software or unknown part is left"
        );
        let bytes = prepared.into_bytes();
        assert!(
            !contains(&bytes, &CREATED),
            "{file}: the creation date is gone from the headers"
        );
        for seed in VIDEO_SEEDS {
            assert!(
                !contains(&bytes, seed),
                "{file}: {} survives",
                String::from_utf8_lossy(seed)
            );
        }
        assert_eq!(examine(&bytes).sniffed.mime, Some(mime), "{file}");
    }
    assert!(is_empty(&dir), "a video writes no input file");
}

/// The configured ffmpeg converts an AVIF image to PNG through a private
/// input file, which is gone afterwards, and the PNG goes through the image
/// pipeline: it is sent as a JPEG, as opaque as the video frame it was.
#[test]
fn a_configured_ffmpeg_makes_an_avif_image_a_jpeg() {
    let Some(program) = installed("a_configured_ffmpeg_makes_an_avif_image_a_jpeg") else {
        return;
    };
    let dir = scratch("avif");
    let Some(bytes) = avif(&program, &dir) else {
        skip(
            "a_configured_ffmpeg_makes_an_avif_image_a_jpeg",
            "this ffmpeg has no AV1 encoder",
        );
        return;
    };
    assert_eq!(examine(&bytes).sniffed.mime, Some(MimeKey::Avif));
    let ffmpeg = Ffmpeg::new(program, dir.clone());
    let png = ffmpeg
        .still_to_png(&bytes, NetworkPolicy::Direct)
        .expect("one PNG frame");
    assert!(
        png.starts_with(b"\x89PNG\r\n\x1a\n"),
        "PNG on standard output"
    );
    assert!(is_empty(&dir), "the input file was deleted");
    let (sent, outcome) =
        process(&bytes, &settings(Some(ffmpeg), NetworkPolicy::Direct)).expect("re-encoded");
    assert_eq!(sent.mime, Some(MimeKey::Jpeg));
    let Outcome::ReEncoded { inventory, .. } = outcome else {
        panic!("a still image is re-encoded");
    };
    assert!(inventory.parse_ok && inventory.findings.is_empty());
    assert!(is_empty(&dir), "the input file was deleted");
}

/// Bytes ffmpeg cannot read as HEIC fail the run, and the input file is
/// deleted all the same.
#[test]
fn a_failed_conversion_leaves_no_input_file() {
    let Some(program) = installed("a_failed_conversion_leaves_no_input_file") else {
        return;
    };
    let dir = scratch("broken");
    let ffmpeg = Ffmpeg::new(program, dir.clone());
    let broken = [
        0, 0, 0, 24, b'f', b't', b'y', b'p', b'h', b'e', b'i', b'c', 0, 0, 0, 0, b'm', b'i', b'f',
        b'1', b'h', b'e', b'i', b'c', 0, 0, 0, 8, b'm', b'e', b't', b'a',
    ];
    assert_eq!(
        ffmpeg.still_to_png(&broken, NetworkPolicy::Direct),
        Err(MediaError::Ffmpeg)
    );
    assert_eq!(
        ffmpeg.remux(Container::Mp4, &broken, NetworkPolicy::Direct),
        Err(MediaError::Ffmpeg)
    );
    assert!(is_empty(&dir), "the input file was deleted");
}
