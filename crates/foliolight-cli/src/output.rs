// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! One result, printed as text for people or as JSON for scripts.

use foliolight_service::verify::Finding;
use serde_json::{Value, json};
use std::io::{self, Write};
use std::path::Path;

/// Exit codes, as documented in the command line spec.
pub mod code {
    pub const OK: u8 = 0;
    pub const GENERAL: u8 = 1;
    pub const USAGE: u8 = 2;
    pub const INVALID: u8 = 3;
    pub const MISMATCH: u8 = 4;
    pub const NOT_FOUND: u8 = 5;
    pub const DENIED: u8 = 6;
    pub const NOT_WRITABLE: u8 = 7;
    pub const UPDATE: u8 = 10;
}

pub struct Outcome {
    pub command: &'static str,
    pub exit: u8,
    pub data: Value,
    /// What a person sees.
    pub lines: Vec<String>,
    pub warnings: Vec<Finding>,
    pub errors: Vec<Finding>,
}

impl Outcome {
    pub fn new(command: &'static str) -> Self {
        Self {
            command,
            exit: code::OK,
            data: json!({}),
            lines: Vec::new(),
            warnings: Vec::new(),
            errors: Vec::new(),
        }
    }

    pub fn line(&mut self, text: impl Into<String>) {
        self.lines.push(text.into());
    }

    pub fn warn(&mut self, code: &'static str, message: &str, path: &str) {
        self.warnings.push(Finding {
            code,
            message: message.to_owned(),
            path: path.to_owned(),
        });
    }

    /// Record an error. The first one decides the exit code.
    pub fn fail(&mut self, exit: u8, code: &'static str, message: impl Into<String>, path: &str) {
        if self.exit == code::OK {
            self.exit = exit;
        }
        self.errors.push(Finding {
            code,
            message: message.into(),
            path: path.to_owned(),
        });
    }

    /// Say why a file could not be made.
    pub fn not_written(&mut self, error: &io::Error, path: &str) {
        let message = match error.kind() {
            io::ErrorKind::AlreadyExists => "There is already a file with this name".to_owned(),
            _ => error.to_string(),
        };
        self.fail(code::NOT_WRITABLE, "NOT_WRITABLE", message, path);
    }

    pub fn print(&self, as_json: bool, quiet: bool) -> io::Result<()> {
        let mut out = io::stdout().lock();
        let mut err = io::stderr().lock();
        if as_json {
            let envelope = json!({
                "schema": "foliolight/cli-output/v1",
                "command": self.command,
                "ok": matches!(self.exit, code::OK | code::UPDATE),
                "data": self.data,
                "warnings": self.warnings,
                "errors": self.errors,
            });
            return writeln!(out, "{}", serde_json::to_string_pretty(&envelope)?);
        }
        if !quiet {
            for line in &self.lines {
                writeln!(out, "{}", plain(line))?;
            }
            for warning in &self.warnings {
                writeln!(err, "warning: {}", describe(warning))?;
            }
        }
        for error in &self.errors {
            writeln!(err, "error: {}", describe(error))?;
        }
        Ok(())
    }
}

pub fn counted(count: usize, one: &str) -> String {
    match count {
        1 => format!("1 {one}"),
        _ => format!("{count} {one}s"),
    }
}

/// Create a file. One that exists is never replaced.
pub fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = std::fs::File::create_new(path)?;
    file.write_all(bytes)
}

fn describe(finding: &Finding) -> String {
    if finding.path.is_empty() {
        plain(&finding.message)
    } else {
        plain(&format!("{}: {}", finding.path, finding.message))
    }
}

/// Text from files and file names must not be able to control the terminal.
fn plain(text: &str) -> String {
    let unsafe_ =
        |c: char| c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    text.chars()
        .map(|c| if unsafe_(c) { '\u{FFFD}' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::plain;

    #[test]
    fn terminal_codes_are_removed() {
        assert_eq!(plain("a\x1b[31mb\u{202E}c"), "a\u{FFFD}[31mb\u{FFFD}c");
        assert_eq!(plain("é 漢"), "é 漢");
    }
}
