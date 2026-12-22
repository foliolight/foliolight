// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Values as they are written on screen. The window does the same in
//! `values.ts`, and both are tested with `app/ui/src/shown-cases.json`.

use super::{Formatter, Shape};
use regex::Regex;
use std::sync::LazyLock;

pub const NOT_STATED: &str = "Not stated";

static DATE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    let time = r"(?:[T ](\d{2}:\d{2})(?::\d{2}(?:\.\d+)?)?\s*(Z|[+-]\d{2}:?\d{2})?)?";
    Regex::new(&format!(r"(?i)^(\d{{4}}-\d{{2}}-\d{{2}}){time}$")).ok()
});

/// A date as the file has it, without changing its time zone.
fn date(text: &str, with_time: bool) -> String {
    let found = DATE.as_ref().and_then(|d| d.captures(text.trim()));
    let Some(found) = found else {
        return text.to_owned();
    };
    let part = |i: usize| found.get(i).map(|m| m.as_str());
    let day = part(1).unwrap_or(text);
    match (with_time, part(2)) {
        (true, Some(time)) => match part(3) {
            Some("Z" | "z") => format!("{day} {time} UTC"),
            Some(zone) => format!("{day} {time} UTC{zone}"),
            None => format!("{day} {time}"),
        },
        _ => day.to_owned(),
    }
}

pub fn shown(text: &str, shape: &Shape) -> String {
    if let Some((_, label)) = shape.labels.iter().find(|(value, _)| value == text) {
        return label.clone();
    }
    match shape.format {
        Formatter::Date => date(text, false),
        Formatter::DateTime => date(text, true),
        Formatter::Boolean if text.eq_ignore_ascii_case("true") => "Yes".into(),
        Formatter::Boolean if text.eq_ignore_ascii_case("false") => "No".into(),
        Formatter::Percent if text.trim().parse::<f64>().is_ok_and(f64::is_finite) => {
            format!("{text}%")
        }
        Formatter::ControlId => text.to_uppercase(),
        _ => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_as_the_window() {
        let cases = include_str!("../../../../app/ui/src/shown-cases.json");
        let cases: Vec<(String, String, String)> = serde_json::from_str(cases).unwrap();
        for (format, text, expected) in cases {
            let shape = Shape {
                format: Formatter::parse(&format).unwrap(),
                labels: vec![("open".into(), "Open now".into())],
                badges: Vec::new(),
            };
            assert_eq!(shown(&text, &shape), expected, "{format} {text}");
        }
    }
}
