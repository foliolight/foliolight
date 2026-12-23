// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Pictures from library files. The first bytes must agree with the type, and
//! the window shows them only as images, where nothing in them can run.

use crate::failure::{Answer, Failure};
use foliolight_core::tree::Tree;
use serde_json::{Value, json};

/// A small file can unpack to an enormous picture, so those are refused
/// before anything decodes them.
const MAX_PIXELS: u64 = 100_000_000;

fn is_svg(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_lowercase();
    let head = head.trim_start_matches('\u{feff}').trim_start();
    ["<svg", "<?xml", "<!--"]
        .iter()
        .any(|s| head.starts_with(s))
        && head.contains("<svg")
}

fn sniff(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some("image/gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        [b'B', b'M', ..] => Some("image/bmp"),
        _ if is_svg(bytes) => Some("image/svg+xml"),
        _ => None,
    }
}

/// Width and height. `None` for a drawing, which has no pixels to unpack, and
/// for a picture whose size cannot be read.
fn dimensions(kind: &str, bytes: &[u8]) -> Option<(u32, u32)> {
    let four = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let two = |at: usize| Some([*bytes.get(at)?, *bytes.get(at + 1)?]);
    let little = |at: usize| two(at).map(|b| u32::from(u16::from_le_bytes(b)));
    let big = |at: usize| two(at).map(|b| u32::from(u16::from_be_bytes(b)));
    match kind {
        "image/png" => Some((four(16)?, four(20)?)),
        "image/gif" => Some((little(6)?, little(8)?)),
        "image/jpeg" => {
            let mut at = 2;
            loop {
                if *bytes.get(at)? != 0xff {
                    return None;
                }
                let marker = *bytes.get(at + 1)?;
                // Padding, and markers with nothing after them.
                if marker == 0xff {
                    at += 1;
                    continue;
                }
                if matches!(marker, 0x01 | 0xd0..=0xd8) {
                    at += 2;
                    continue;
                }
                if marker == 0xd9 {
                    return None;
                }
                if matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
                    return Some((big(at + 7)?, big(at + 5)?));
                }
                at += 2 + big(at + 2)?.max(2) as usize;
            }
        }
        "image/webp" => match bytes.get(12..16)? {
            b"VP8 " => Some((little(26)? & 0x3fff, little(28)? & 0x3fff)),
            b"VP8L" => {
                let bits = u32::from_le_bytes(bytes.get(21..25)?.try_into().ok()?);
                Some(((bits & 0x3fff) + 1, (bits >> 14 & 0x3fff) + 1))
            }
            b"VP8X" => {
                let three = |at: usize| Some(little(at)? | u32::from(*bytes.get(at + 2)?) << 16);
                Some((three(24)? + 1, three(27)? + 1))
            }
            _ => None,
        },
        "image/bmp" => {
            let signed = |at: usize| {
                let four = bytes.get(at..at + 4)?.try_into().ok()?;
                Some(i32::from_le_bytes(four).unsigned_abs())
            };
            // The oldest kind of header has shorter sizes.
            if bytes.get(14..18)? == [12, 0, 0, 0] {
                return Some((little(18)?, little(20)?));
            }
            Some((signed(18)?, signed(22)?))
        }
        _ => None,
    }
}

/// Check a picture and wrap it for the window. `declared` is the type the
/// document claims, if it claims one.
pub fn show(bytes: &[u8], declared: Option<&str>) -> Answer<Value> {
    let kind = sniff(bytes).ok_or_else(|| Failure::new("not-an-image"))?;
    let declared = declared.map(|d| d.split(';').next().unwrap_or("").trim().to_lowercase());
    if let Some(declared) = declared
        && declared.replace("image/jpg", "image/jpeg") != kind
    {
        let detail = format!("the content is {kind}");
        return Err(Failure::with("image-type-differs", detail));
    }
    let size = dimensions(kind, bytes);
    if size.is_none() && kind != "image/svg+xml" {
        return Err(Failure::new("not-an-image"));
    }
    if size.is_some_and(|(w, h)| u64::from(w) * u64::from(h) > MAX_PIXELS) {
        return Err(Failure::new("image-too-large"));
    }
    Ok(json!({
        "type": kind,
        "data": encode(bytes),
        "bytes": bytes.len(),
        "width": size.map(|s| s.0),
        "height": size.map(|s| s.1),
    }))
}

/// A file kept inside a document as base64, with what the document says
/// about it. `None` when there is no content.
pub fn embedded(tree: &Tree, most: u64) -> Option<Value> {
    let text = tree
        .child("value")
        .and_then(Tree::scalar)
        .or_else(|| tree.scalar())?;
    if text.trim().is_empty() {
        return None;
    }
    let said = |name: &str| tree.child(name).and_then(Tree::scalar);
    let mut found = json!({
        "embedded": true,
        "name": said("filename"),
        "type": said("media-type"),
    });
    if text.len() as u64 / 4 * 3 > most {
        found["problem"] = json!("attachment-too-large");
        return Some(found);
    }
    let Some(bytes) = decode(&text) else {
        found["problem"] = json!("bad-base64");
        return Some(found);
    };
    found["bytes"] = json!(bytes.len());
    match show(&bytes, said("media-type").as_deref()) {
        Ok(picture) => found["picture"] = picture,
        Err(failure) => found["problem"] = json!(failure.code),
    }
    Some(found)
}

/// Standard base64. Spaces and line breaks are allowed, anything else is not.
fn decode(text: &str) -> Option<Vec<u8>> {
    let clean: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let data = clean
        .strip_suffix(b"==")
        .or_else(|| clean.strip_suffix(b"="))
        .unwrap_or(&clean);
    if data.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(data.len() / 4 * 3 + 2);
    for chunk in data.chunks(4) {
        let mut bits = 0u32;
        for i in 0..4 {
            let six = match chunk.get(i) {
                Some(&letter) => LETTERS.iter().position(|&l| l == letter)?,
                None => 0,
            };
            bits = bits << 6 | u32::try_from(six).ok()?;
        }
        out.extend_from_slice(&bits.to_be_bytes()[1..chunk.len()]);
    }
    Some(out)
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64, for handing a picture to the window.
fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let byte = |i: usize| u32::from(chunk.get(i).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(LETTERS[(bits >> (18 - 6 * i) & 63) as usize].into());
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_states_its_size() {
        let jpeg = b"\xff\xd8\xff\xff\xe0\0\x04ab\xff\x01\xff\xc0\0\x11\x08\0\x03\0\x02";
        let mut extended = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0".to_vec();
        extended.extend([0x4f, 0xc3, 0, 0x4f, 0xc3, 0]);
        let mut bitmap = b"BM\0\0\0\0\0\0\0\0\0\0\0\0\x28\0\0\0".to_vec();
        bitmap.extend([2, 0, 0, 0, 0xfd, 0xff, 0xff, 0xff]);
        assert_eq!(dimensions("image/jpeg", jpeg), Some((2, 3)));
        assert_eq!(dimensions("image/webp", &extended), Some((50_000, 50_000)));
        assert_eq!(show(&extended, None).unwrap_err().code, "image-too-large");
        assert_eq!(dimensions("image/bmp", &bitmap), Some((2, 3)));
        // A size that cannot be read could be any size.
        assert_eq!(
            show(b"\xff\xd8\xff\xd9", None).unwrap_err().code,
            "not-an-image"
        );
    }

    #[test]
    fn content_decides_the_type() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x02\0\0\0\x03";
        let shown = show(png, Some("image/PNG; charset=x")).unwrap();
        assert_eq!(
            (&shown["type"], &shown["width"]),
            (&json!("image/png"), &json!(2))
        );
        let code = |bytes: &[u8], declared| show(bytes, declared).unwrap_err().code;
        assert_eq!(code(png, Some("image/gif")), "image-type-differs");
        assert_eq!(code(b"<html><svg>", None), "not-an-image");
        assert_eq!(code(b"MZ\x90", None), "not-an-image");
        let svg = show(b"<?xml version='1.0'?>\n<svg xmlns='x'/>", None).unwrap();
        assert_eq!(svg["type"], "image/svg+xml");
        let jpeg = [
            0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 11, 8, 0, 5, 0, 7, 1, 1, 0x11, 0,
        ];
        let shown = show(&jpeg, Some("image/jpg")).unwrap();
        assert_eq!((&shown["width"], &shown["height"]), (&json!(7), &json!(5)));
    }

    #[test]
    fn huge_pictures_are_refused_before_decoding() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\xff\0\0\0\xff\0\0";
        assert_eq!(show(png, None).unwrap_err().code, "image-too-large");
    }

    #[test]
    fn base64() {
        for (bytes, text) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(encode(bytes.as_bytes()), text);
        }
        assert_eq!(encode(&[0xff, 0xfe, 0xfd]), "//79");
    }

    #[test]
    fn base64_back_again() {
        let all: Vec<u8> = (0..=255).collect();
        for length in [0, 1, 2, 3, 4, 256] {
            let bytes = &all[..length];
            assert_eq!(decode(&encode(bytes)).unwrap(), bytes);
        }
        assert_eq!(decode("Zm9v\r\n YmFy").unwrap(), b"foobar");
        assert_eq!(decode("Zg").unwrap(), b"f");
        for wrong in ["YWJ*", "A", "Y=Wx", "data:image/png;base64,Zg=="] {
            assert_eq!(decode(wrong), None, "{wrong}");
        }
    }
}
