// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Deciding whether a file may be handed to its default application. The
//! blocked list is fixed: neither settings nor policy can relax it.

const BLOCKED: &[&str] = &[
    "exe",
    "com",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "psd1",
    "ps1xml",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "ws",
    "hta",
    "msi",
    "msp",
    "mst",
    "msix",
    "msixbundle",
    "appx",
    "appxbundle",
    "appinstaller",
    "scr",
    "pif",
    "cpl",
    "dll",
    "ocx",
    "lnk",
    "url",
    "reg",
    "jar",
    "jnlp",
    "application",
    "appref-ms",
    "chm",
    "hlp",
    "inf",
    "sys",
    "drv",
    "iso",
    "img",
    "vhd",
    "vhdx",
    "library-ms",
    "search-ms",
    "searchconnector-ms",
    "settingcontent-ms",
    "msc",
    "gadget",
    "sct",
    "shb",
    "shs",
    "theme",
    "themepack",
    "website",
    "xbap",
    "xll",
    "wll",
    "scf",
    "py",
    "pyw",
    "pyc",
    "pl",
    "rb",
    "sh",
    "command",
    "app",
    "workflow",
    "terminal",
    "webloc",
    "fileloc",
    "desktop",
    "diagcab",
    "diagpkg",
    "rdp",
    "ade",
    "adp",
    "mde",
    "mdb",
    "accde",
    "xbf",
    "udl",
    "iqy",
    "slk",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// On the allowed list. Ask once per session.
    Allowed,
    /// Not known. Ask every time, or refuse if policy says so.
    Unknown,
    /// Never opened, whatever the settings say.
    Blocked,
}

/// `allowed` holds extensions such as `.pdf`.
pub fn classify(file_name: &str, allowed: &[String]) -> Verdict {
    let trimmed = file_name.trim_end_matches(['.', ' ']);
    let odd = file_name
        .chars()
        .any(|c| c.is_control() || is_direction_mark(c) || c == ':');
    let Some((stem, extension)) = trimmed.rsplit_once('.') else {
        return Verdict::Blocked;
    };
    let extension = extension.to_lowercase();
    if odd
        || stem.is_empty()
        || trimmed.len() != file_name.len()
        || extension.is_empty()
        || BLOCKED.contains(&extension.as_str())
    {
        return Verdict::Blocked;
    }
    let listed = allowed
        .iter()
        .any(|a| a.trim_start_matches('.').eq_ignore_ascii_case(&extension));
    if listed {
        Verdict::Allowed
    } else {
        Verdict::Unknown
    }
}

/// Characters that can make `annexe.pdf` hide its real ending.
fn is_direction_mark(c: char) -> bool {
    matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// What to do with a link found in a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// Shown as text with a copy button. Never opened or checked.
    Web(String),
    /// A path to try inside the library, with `/` between names.
    Local(String),
    /// A link to a part of the same document.
    Fragment(String),
    /// Shown as text only.
    Inert,
}

/// Classify a link from a document. `folder` is where the document is, as a
/// path inside the library. Nothing on disk is touched.
pub fn classify_link(href: &str, folder: &str) -> Link {
    let href = href.trim();
    if href.chars().any(|c| c.is_control() || is_direction_mark(c)) || href.len() > 4096 {
        return Link::Inert;
    }
    if let Some(fragment) = href.strip_prefix('#') {
        return Link::Fragment(fragment.to_owned());
    }
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return Link::Web(href.to_owned());
    }
    // Any other scheme, drive letter, network path or root is refused.
    if href.is_empty() || href.contains(':') || href.starts_with(['/', '\\']) {
        return Link::Inert;
    }
    let path = href
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .replace("%20", " ");
    if path.contains(['%', '\\']) {
        return Link::Inert;
    }
    let mut names: Vec<&str> = folder.split('/').filter(|n| !n.is_empty()).collect();
    for name in path.split('/') {
        match name {
            "." | "" => {}
            // Going above the library root ends here, not at `resolve`.
            ".." => {
                if names.pop().is_none() {
                    return Link::Inert;
                }
            }
            name => names.push(name),
        }
    }
    let joined = names.join("/");
    match crate::paths::segments(&joined) {
        Ok(parts) if !parts.is_empty() => Link::Local(joined),
        _ => Link::Inert,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dangerous_types_are_always_blocked() {
        let allowed = [".pdf".to_owned(), ".exe".to_owned(), ".js".to_owned()];
        for name in [
            "a.exe",
            "a.EXE",
            "report.pdf.exe",
            "a.js",
            "README",
            "a.lnk",
            "a.pdf.",
            "a.pdf ",
            "a.",
            ".pdf",
            "x\u{202e}fdp.exe",
            "x\u{202e}exe.pdf",
            "a.pdf:evil.exe",
            "a.iso",
            "a.app",
        ] {
            assert_eq!(classify(name, &allowed), Verdict::Blocked, "{name:?}");
        }
        assert_eq!(classify("Plan v1.2.PDF", &allowed), Verdict::Allowed);
        assert_eq!(classify("a.xyz", &allowed), Verdict::Unknown);
    }

    #[test]
    fn links_are_sorted_without_touching_the_disk() {
        let local = |s: &str| Link::Local(s.to_owned());
        for (href, expected) in [
            ("./img/a.png", local("Aster/SSP/img/a.png")),
            ("../Other/a%20b.pdf#p2", local("Aster/Other/a b.pdf")),
            ("../../../etc/passwd", Link::Inert),
            ("..\\..\\x.pdf", Link::Inert),
            ("\\\\server.example.com\\share\\x.pdf", Link::Inert),
            ("//server.example.com/share", Link::Inert),
            ("file://server.example.com/x", Link::Inert),
            ("javascript:alert(1)", Link::Inert),
            ("C:/Windows/x.txt", Link::Inert),
            ("a.pdf:stream", Link::Inert),
            ("NUL", Link::Inert),
            ("%2e%2e/x", Link::Inert),
            ("..", Link::Inert),
            ("#8a3f", Link::Fragment("8a3f".into())),
            (
                "HTTPS://example.org/a",
                Link::Web("HTTPS://example.org/a".into()),
            ),
        ] {
            let folder = if href == ".." { "" } else { "Aster/SSP" };
            assert_eq!(classify_link(href, folder), expected, "{href}");
        }
    }
}
