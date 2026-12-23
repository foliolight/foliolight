// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Writes plain YAML that people can read and compare. It uses no anchors or
//! tags, so any YAML reader gives back the same data.

use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write;

/// Comments, by the JSON pointer of what they are about.
pub type Comments = BTreeMap<String, String>;

/// Format a value as a YAML document.
pub fn to_yaml(value: &Value) -> String {
    to_yaml_with(value, &Comments::new())
}

/// Format a value as a YAML document, with a comment above some of its parts.
pub fn to_yaml_with(value: &Value, comments: &Comments) -> String {
    let mut out = String::new();
    match value {
        Value::Object(fields) if !fields.is_empty() => block(value, 0, "", comments, &mut out),
        Value::Array(items) if !items.is_empty() => block(value, 0, "", comments, &mut out),
        _ => {
            scalar(value, 0, &mut out);
            out.push('\n');
        }
    }
    out
}

fn is_block(value: &Value) -> bool {
    match value {
        Value::Object(fields) => !fields.is_empty(),
        Value::Array(items) => !items.is_empty(),
        _ => false,
    }
}

fn pad(depth: usize, out: &mut String) {
    for _ in 0..depth {
        out.push_str("  ");
    }
}

/// Text cannot leave its comment, whatever it holds.
fn comment(at: &str, comments: &Comments, depth: usize, out: &mut String) {
    for line in comments.get(at).into_iter().flat_map(|c| c.lines()) {
        pad(depth, out);
        out.push_str("# ");
        out.extend(line.chars().filter(|c| is_printable(*c)));
        out.push('\n');
    }
}

fn block(value: &Value, depth: usize, at: &str, comments: &Comments, out: &mut String) {
    match value {
        Value::Object(fields) => {
            for (i, (key, value)) in fields.iter().enumerate() {
                let at = format!("{at}/{}", key.replace('~', "~0").replace('/', "~1"));
                // The first field of a list item follows its dash.
                if i > 0 || !out.ends_with("- ") {
                    comment(&at, comments, depth, out);
                    pad(depth, out);
                }
                text(key, out);
                out.push(':');
                if is_block(value) {
                    out.push('\n');
                    block(value, depth + 1, &at, comments, out);
                } else {
                    out.push(' ');
                    scalar(value, depth + 1, out);
                    out.push('\n');
                }
            }
        }
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                let at = format!("{at}/{i}");
                comment(&at, comments, depth, out);
                pad(depth, out);
                out.push_str("- ");
                match item {
                    Value::Object(fields) if !fields.is_empty() => {
                        block(item, depth + 1, &at, comments, out);
                    }
                    // A list in a list is written in one line.
                    _ => {
                        scalar(item, depth + 1, out);
                        out.push('\n');
                    }
                }
            }
        }
        _ => {}
    }
}

fn scalar(value: &Value, depth: usize, out: &mut String) {
    match value {
        Value::String(s) if s.contains('\n') && fits_literal(s) => {
            out.push_str(if s.ends_with('\n') { "|" } else { "|-" });
            for line in s.strip_suffix('\n').unwrap_or(s).split('\n') {
                out.push('\n');
                if !line.is_empty() {
                    pad(depth, out);
                    out.push_str(line);
                }
            }
        }
        Value::String(s) => text(s, out),
        // JSON is valid YAML, and this covers numbers, true, false and null.
        other => {
            let _ = write!(out, "{other}");
        }
    }
}

/// Text that reads back exactly from an indented block.
fn fits_literal(s: &str) -> bool {
    let body = s.strip_suffix('\n').unwrap_or(s);
    !body.starts_with([' ', '\n'])
        && !body.ends_with('\n')
        && !body.is_empty()
        && s.chars().all(|c| c == '\n' || is_printable(c))
        && body.split('\n').all(|l| !l.ends_with(' '))
}

fn is_printable(c: char) -> bool {
    !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}' | '\u{85}')
}

fn text(s: &str, out: &mut String) {
    let plain = s.starts_with(|c: char| c.is_ascii_alphabetic())
        && s.len() < 120
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '/' | '(' | ')'))
        && !s.ends_with(' ')
        // Words some readers take for something other than text.
        && !matches!(
            s.to_ascii_lowercase().as_str(),
            "true" | "false" | "null" | "yes" | "no" | "on" | "off" | "y" | "n"
        );
    if plain {
        out.push_str(s);
        return;
    }
    // A JSON string is a valid double-quoted YAML string.
    let quoted = Value::String(s.to_owned()).to_string();
    for c in quoted.chars() {
        if is_printable(c) {
            out.push(c);
        } else {
            let _ = write!(out, "\\u{:04x}", u32::from(c));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Limits;
    use crate::parsers::yaml::parse;
    use serde_json::json;

    #[test]
    fn reads_well() {
        let value = json!({
            "kind": "Config",
            "libraries": [{"id": "main", "path": "D:\\Packages", "rules": {}}],
            "list": ["a", "12", "no"],
            "note": "two\nlines"
        });
        assert_eq!(
            to_yaml(&value),
            "kind: Config\nlibraries:\n  - id: main\n    path: \"D:\\\\Packages\"\n    rules: {}\n\
             list:\n  - a\n  - \"12\"\n  - \"no\"\nnote: |-\n  two\n  lines\n"
        );
    }

    #[test]
    fn comments_stand_above_what_they_are_about() {
        let value = json!({"a": {"b": 1}, "list": [{"id": "x"}, "y"]});
        let comments = [
            ("/a/b", "One."),
            ("/list/0", "First.\r\nb: \u{2028}2"),
            ("/none", "Not used."),
        ];
        let comments = comments.map(|(at, c)| (at.to_owned(), c.to_owned()));
        let written = to_yaml_with(&value, &comments.into());
        assert_eq!(
            written,
            "a:\n  # One.\n  b: 1\nlist:\n  # First.\n  # b: 2\n  - id: x\n  - \"y\"\n"
        );
        let read = parse(written.as_bytes(), &Limits::default()).unwrap();
        assert_eq!(read.to_json(), value);
    }

    #[test]
    fn everything_reads_back_the_same() {
        let texts = [
            "",
            " ",
            "a: b",
            "- x",
            "#c",
            "null",
            "~",
            "1e5",
            "0x1f",
            "'q'",
            "\"",
            "\\",
            "é ß 漢",
            "tab\there",
            "a\r\nb",
            "\nlead",
            "trail\n\n",
            " indent\nx",
            "x \ny",
            "end\n",
            "\u{7}",
            "\u{2028}",
            "\u{feff}x",
            "a #b",
            "!tag",
            "&a",
            "*a",
            "%x",
            "@x",
            "`x",
            "{a}",
            "[b]",
            "---",
            "...",
            "?",
            "|",
            ">",
            "a\n\nb",
            "2026-01-01",
            "true",
            "😀",
        ];
        let mut fields = serde_json::Map::new();
        for t in texts {
            fields.insert(t.to_owned(), json!([t, {"k": t}, [t, [t]]]));
        }
        fields.insert(
            "numbers".into(),
            json!([0, -4, 1.5, u64::MAX, null, false, {}, []]),
        );
        fields.insert("top".into(), json!(texts.to_vec()));
        let value = Value::Object(fields);
        let written = to_yaml(&value);
        let read = parse(written.as_bytes(), &Limits::default()).unwrap();
        assert_eq!(read.to_json(), value, "{written}");
        assert!(read.warnings.is_empty());
    }
}
