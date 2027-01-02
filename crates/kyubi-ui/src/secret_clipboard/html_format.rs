// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! HTML as a clipboard holds it (D1332): the header Windows puts before it,
//! and the encodings programs hand it over in. Reading and writing a wire
//! format is the shell's (EX-5).
//!
//! Windows' registered format `HTML Format` is UTF-8 with a header of lines
//! such as `StartFragment:0000000105`, each a byte offset from the very
//! start, and two comments around the part that was copied
//! (<https://learn.microsoft.com/en-us/windows/win32/dataxchg/html-clipboard-format>,
//! read 2027-01-01). Kyubi writes no `SourceURL`.

/// What stands around the copied part, whose offsets the header names.
const BEFORE: &str = "<html><body>\r\n<!--StartFragment-->";
const AFTER: &str = "<!--EndFragment-->\r\n</body></html>";

/// `html` with the header Windows asks for, and the NUL that ends it.
#[cfg_attr(
    not(any(windows, test)),
    expect(
        dead_code,
        reason = "only Windows has the header; its tests run everywhere"
    )
)]
pub(super) fn written(html: &str) -> Vec<u8> {
    let header = |start: usize, from: usize, to: usize, end: usize| {
        format!(
            "Version:0.9\r\nStartHTML:{start:010}\r\nEndHTML:{end:010}\r\n\
             StartFragment:{from:010}\r\nEndFragment:{to:010}\r\n"
        )
    };
    // Each offset has ten digits, so the header's length is always the same.
    let start = header(0, 0, 0, 0).len();
    let from = start + BEFORE.len();
    let to = from + html.len();
    let end = to + AFTER.len();
    let mut out = header(start, from, to, end);
    out.push_str(BEFORE);
    out.push_str(html);
    out.push_str(AFTER);
    out.push('\0');
    out.into_bytes()
}

/// The part of `bytes` that was copied, by the header's offsets. A program
/// may get them wrong, so one that leads nowhere gives nothing.
#[cfg_attr(
    not(any(windows, test)),
    expect(
        dead_code,
        reason = "only Windows has the header; its tests run everywhere"
    )
)]
pub(super) fn fragment(bytes: &[u8]) -> Option<&[u8]> {
    let offset = |name: &str| {
        let mut lines = bytes.split(|&b| b == b'\n' || b == b'\r');
        // The header ends where the HTML begins.
        let line = lines
            .by_ref()
            .take_while(|line| !line.starts_with(b"<"))
            .find_map(|line| line.strip_prefix(name.as_bytes()))?;
        std::str::from_utf8(line).ok()?.trim().parse::<usize>().ok()
    };
    bytes.get(offset("StartFragment:")?..offset("EndFragment:")?)
}

/// `bytes` as text: UTF-8, or UTF-16 after its byte order mark, as Firefox
/// wrote it on X11 for long. A NUL ends it.
pub(super) fn decoded(bytes: &[u8]) -> Option<String> {
    let wide = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let (pairs, _odd) = rest.as_chunks::<2>();
        let units: Vec<u16> = pairs.iter().map(|&pair| unit(pair)).collect();
        String::from_utf16(&units).ok()
    };
    let text = match bytes {
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes)?,
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes)?,
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8(rest.to_vec()).ok()?,
        bytes => String::from_utf8(bytes.to_vec()).ok()?,
    };
    let text = text.split('\0').next().unwrap_or_default();
    (!text.trim().is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{decoded, fragment, written};

    #[test]
    fn the_header_leads_back_to_the_html() {
        for html in ["", "<b>a</b>", "<p>\u{e9}\u{1f98a}</p>"] {
            let bytes = written(html);
            assert_eq!(fragment(&bytes), Some(html.as_bytes()));
            let whole = String::from_utf8(bytes).expect("UTF-8");
            let at = |name: &str| -> usize {
                let (_, rest) = whole.split_once(name).expect("the line");
                rest.get(..10)
                    .expect("ten digits")
                    .parse()
                    .expect("a number")
            };
            let all = whole.get(at("StartHTML:")..at("EndHTML:"));
            let all = all.expect("the offsets are in the text");
            assert!(all.starts_with("<html>") && all.ends_with("</html>"));
            assert!(!whole.to_lowercase().contains("kyubi"));
            assert!(!whole.contains("SourceURL"));
        }
    }

    #[test]
    fn a_wrong_header_gives_nothing() {
        for bad in [
            "",
            "<b>no header</b>",
            "StartFragment:5\r\nEndFragment:3\r\n<b>",
            "StartFragment:5\r\nEndFragment:999\r\n<b>",
            "StartFragment:-1\r\nEndFragment:3\r\n<b>",
            "StartFragment:x\r\nEndFragment:3\r\n<b>",
            // The HTML may say what it likes.
            "<b>\r\nStartFragment:0\r\nEndFragment:3\r\n",
        ] {
            assert_eq!(fragment(bad.as_bytes()), None, "{bad:?}");
        }
    }

    #[test]
    fn every_encoding_is_read() {
        let html = "<b>\u{e9}</b>";
        let little: Vec<u8> = html.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let big: Vec<u8> = html.encode_utf16().flat_map(u16::to_be_bytes).collect();
        for bytes in [
            html.as_bytes().to_vec(),
            format!("{html}\0rest").into_bytes(),
            [&[0xef, 0xbb, 0xbf], html.as_bytes()].concat(),
            [&[0xff, 0xfe], little.as_slice()].concat(),
            [&[0xfe, 0xff], big.as_slice()].concat(),
        ] {
            assert_eq!(decoded(&bytes).as_deref(), Some(html), "{bytes:?}");
        }
        assert_eq!(decoded(b" \0"), None);
        assert_eq!(decoded(&[0xff, 0x80]), None);
    }
}
