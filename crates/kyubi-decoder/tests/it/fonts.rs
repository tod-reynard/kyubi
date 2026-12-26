// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A theme's font through the decoding process (D1005): what comes back can
//! be used, and what a process that was taken over sends instead can't.

use std::time::Duration;

use kyubi_core::decoding::{MOST_CLEAN_BYTES, MOST_TO_CLEAN_BYTES};
use kyubi_decoder::{Decoder, NotDecoded, Program, clean_font};

const FONT: &[u8] = include_bytes!("../../../kyubi-ui/assets/fonts/SourceSans3-Regular.ttf");

fn decoder() -> Decoder {
    Decoder::new(Program::at(env!("CARGO_BIN_EXE_kyubi-decoder").into()))
}

fn hostile() -> Decoder {
    let program = Program::at(env!("CARGO_BIN_EXE_kyubi-decoder-hostile").into())
        .with_arg("honest")
        .with_limit(Duration::from_secs(3));
    Decoder::new(program)
}

/// Whether a process gives `clean` for `file`, and no more than that, since a font is too long to print where a test fails.
fn gives(decoder: &Decoder, file: &[u8], number: u32, clean: &[u8]) -> Result<bool, NotDecoded> {
    decoder.font(file, number).map(|font| font == clean)
}

/// The file that has the stand-in answer with `font`.
fn telling(word: &str, font: &[u8]) -> Vec<u8> {
    let digit = |at: u8| char::from_digit(at.into(), 16).expect("four bits");
    let hex: String = font
        .iter()
        .flat_map(|byte| [digit(byte >> 4), digit(byte & 15)])
        .collect();
    format!("{word} {hex}").into_bytes()
}

#[test]
fn a_font_comes_back_clean() {
    let here = clean_font(FONT, 7).expect("a font");
    assert!(kyubi_fonts::is_clean(&here, 7));
    assert_eq!(gives(&decoder(), FONT, 7, &here), Ok(true));
}

#[test]
fn what_is_no_font_is_refused_and_the_next_one_is_not() {
    let decoder = decoder();
    let too_long = vec![0; usize::try_from(MOST_TO_CLEAN_BYTES).expect("it fits") + 1];
    for file in [&b""[..], b"no font", &FONT[..FONT.len() / 2], &too_long] {
        assert_eq!(decoder.font(file, 1), Err(NotDecoded::Refused));
    }
    let here = clean_font(FONT, 1).expect("a font");
    assert_eq!(gives(&decoder, FONT, 1, &here), Ok(true));
}

/// A process that was taken over can answer anything. Nothing reaches the
/// system but a font that cleaning could have given for this very number.
#[test]
fn a_font_that_was_not_cleaned_is_refused() {
    let decoder = hostile();
    let clean = clean_font(FONT, 7).expect("a font");
    let good = telling("font", &clean);
    assert_eq!(gives(&decoder, &good, 7, &clean), Ok(true));
    for (what, file) in [
        ("the file as it was", telling("font", FONT)),
        ("no font", telling("font", b"no font")),
        ("half of it", telling("font", &clean[..clean.len() / 2])),
        ("less than it said", telling("short", &clean)),
        ("a picture", telling("picture", &[])),
        ("no bytes", telling("empty", &[])),
        ("too many bytes", telling("endless", &clean)),
        ("a refusal", telling("refuse", &[])),
        ("an end", telling("end", &[])),
        ("no answer", telling("babble", &[])),
    ] {
        let given = gives(&decoder, &file, 7, &clean);
        assert_eq!(given, Err(NotDecoded::Refused), "{what}");
    }
    // One under another number would take that font's place.
    let other = gives(&decoder, &good, 8, &clean);
    assert_eq!(other, Err(NotDecoded::Refused));
    assert_eq!(gives(&decoder, &good, 7, &clean), Ok(true), "the next one");
}

/// The cleaner and the core draw the lines in the same place (DC-11, DC-12).
#[test]
fn the_cleaner_has_the_core_s_limits() {
    assert_eq!(kyubi_fonts::MOST_FILE_BYTES as u64, MOST_TO_CLEAN_BYTES);
    assert_eq!(kyubi_fonts::MOST_CLEAN_BYTES as u64, MOST_CLEAN_BYTES);
}

#[test]
fn without_a_program_there_is_no_font_yet() {
    assert_eq!(
        Decoder::default().font(FONT, 1),
        Err(NotDecoded::Unavailable)
    );
}
