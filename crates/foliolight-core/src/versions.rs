// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Deciding which file of a group is the current one.
//!
//! The date inside the document comes first because copying, unzipping,
//! restoring and syncing all reset modified times. The provider's own date
//! does not change when a file is copied. Modified time stays as the last
//! fallback because every file has one. Please do not simplify this to
//! modified time.

use crate::dates::{Millis, day_number};
use regex::Regex;
use std::cmp::{Ordering, Reverse};
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Strategy {
    #[default]
    Auto,
    DocumentDate,
    FileName,
    Modified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Compare {
    #[default]
    Date,
    Semver,
    Integer,
    Natural,
}

#[derive(Debug, Clone, Default)]
pub struct Versioning {
    pub strategy: Strategy,
    pub pattern: Option<Regex>,
    pub compare: Compare,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub name: String,
    pub modified: Option<Millis>,
    /// The date written inside the document, when the format has one.
    pub document_date: Option<Millis>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    DocumentDate,
    FileName,
    Modified,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ranked {
    /// Position in the input.
    pub index: usize,
    pub basis: Basis,
    /// Nothing better than the modified time could place this file.
    pub estimated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    /// Newest first.
    pub files: Vec<Ranked>,
    /// The dates inside the files and the dates on disk pick different files.
    pub disk_disagrees: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum NameKey {
    Version(Vec<u64>),
    Date(Millis),
    Natural(Vec<Part>),
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Number(u128),
    Text(String),
}

#[allow(clippy::unwrap_used, reason = "fixed patterns, covered by tests")]
static DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|[^0-9])((?:19|20)\d{2})(?:-(\d{2})(?:-(\d{2}))?|(\d{2})(\d{2}))(?:[^0-9]|$)")
        .unwrap()
});
#[allow(clippy::unwrap_used, reason = "fixed patterns, covered by tests")]
static VERSION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[^a-z])(?:v|ver|version|rev|revision)[ ._-]?(\d+(?:\.\d+)*)").unwrap()
});

fn name_date(text: &str) -> Option<Millis> {
    DATE.captures_iter(text).find_map(|found| {
        let part = |i: usize| found.get(i).and_then(|m| m.as_str().parse::<u32>().ok());
        let month = part(2).or(part(4))?;
        let day = part(3).or(part(5)).unwrap_or(1);
        Some(day_number(i64::from(part(1)?), month, day)? * 86_400_000)
    })
}

fn numbers(text: &str) -> Option<Vec<u64>> {
    let mut parts = text
        .trim_start_matches(['v', 'V'])
        .split('.')
        .map(|p| p.parse().ok())
        .collect::<Option<Vec<u64>>>()?;
    // 3 and 3.0 are the same version.
    while parts.len() > 1 && parts.last() == Some(&0) {
        parts.pop();
    }
    Some(parts)
}

fn natural(text: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let digit = first.is_ascii_digit();
        let end = rest
            .find(|c: char| c.is_ascii_digit() != digit)
            .unwrap_or(rest.len());
        let (part, next) = rest.split_at(end);
        parts.push(match part.parse() {
            Ok(n) if digit => Part::Number(n),
            _ => Part::Text(part.to_lowercase()),
        });
        rest = next;
    }
    parts
}

fn name_key(name: &str, rules: &Versioning) -> Option<NameKey> {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let Some(pattern) = &rules.pattern else {
        return name_date(stem).map(NameKey::Date).or_else(|| {
            let found = VERSION.captures(stem)?;
            numbers(found.get(1)?.as_str()).map(NameKey::Version)
        });
    };
    let found = pattern.captures(stem)?;
    let text = ["date", "version"]
        .iter()
        .find_map(|n| found.name(n))
        .or_else(|| found.get(1))
        .or_else(|| found.get(0))?
        .as_str();
    match rules.compare {
        Compare::Date => name_date(text).map(NameKey::Date),
        Compare::Semver => numbers(text).map(NameKey::Version),
        Compare::Integer => text.parse().ok().map(|n| NameKey::Version(vec![n])),
        Compare::Natural => Some(NameKey::Natural(natural(text))),
    }
}

/// Whether a name says which version it is, by a date or a number.
pub fn names_version(name: &str) -> bool {
    name_date(name).is_some() || VERSION.is_match(name)
}

/// The best date there is for a file by itself, for comparing files of
/// different kinds.
pub fn date_of(file: &Candidate) -> Option<Millis> {
    let stem = file.name.rsplit_once('.').map_or(&*file.name, |(s, _)| s);
    file.document_date
        .or_else(|| name_date(stem))
        .or(file.modified)
}

/// Put files in order, newest first.
pub fn order(files: &[Candidate], rules: &Versioning) -> Order {
    let use_document = matches!(rules.strategy, Strategy::Auto | Strategy::DocumentDate);
    let use_name = matches!(rules.strategy, Strategy::Auto | Strategy::FileName);
    struct Key {
        document: Option<Millis>,
        name: Option<NameKey>,
        modified: Option<Millis>,
    }
    let keys: Vec<Key> = files
        .iter()
        .map(|f| Key {
            document: f.document_date.filter(|_| use_document),
            name: use_name.then(|| name_key(&f.name, rules)).flatten(),
            modified: f.modified,
        })
        .collect();
    let all_documents = keys.iter().all(|k| k.document.is_some());
    let same_kind =
        |a: &NameKey, b: &NameKey| std::mem::discriminant(a) == std::mem::discriminant(b);
    let all_names = keys
        .first()
        .and_then(|k| k.name.as_ref())
        .is_some_and(|first| {
            keys.iter()
                .all(|k| k.name.as_ref().is_some_and(|n| same_kind(n, first)))
        });
    // One rule for the whole group keeps the order consistent. When only some
    // files have a date, each is placed by the best date it has.
    let best = |k: &Key| {
        let name = match &k.name {
            Some(NameKey::Date(d)) => Some(*d),
            _ => None,
        };
        k.document.or(name).or(k.modified)
    };
    let compare = |a: &Key, b: &Key| -> Ordering {
        let by_name = if all_names {
            a.name.cmp(&b.name)
        } else {
            Ordering::Equal
        };
        let first = if all_documents {
            a.document.cmp(&b.document).then(by_name)
        } else if all_names {
            by_name
        } else {
            best(a).cmp(&best(b))
        };
        first.then(a.modified.cmp(&b.modified))
    };
    let mut order: Vec<usize> = (0..files.len()).collect();
    order.sort_by(|&a, &b| {
        compare(&keys[b], &keys[a]).then_with(|| files[a].name.cmp(&files[b].name))
    });
    let newest_on_disk = keys.iter().map(|k| k.modified).max().flatten();
    let disk_disagrees = order.first().is_some_and(|&i| {
        all_documents && keys[i].modified.is_some() && keys[i].modified < newest_on_disk
    });
    let ranked = |index: usize| {
        let key = &keys[index];
        let basis = if key.document.is_some() && (all_documents || !all_names) {
            Basis::DocumentDate
        } else if all_names || matches!(key.name, Some(NameKey::Date(_))) {
            Basis::FileName
        } else {
            Basis::Modified
        };
        Ranked {
            index,
            basis,
            estimated: basis == Basis::Modified && rules.strategy != Strategy::Modified,
        }
    };
    Order {
        files: order.into_iter().map(ranked).collect(),
        disk_disagrees,
    }
}

/// Sort key so the most useful name order is also used for plain lists.
pub fn natural_key(name: &str) -> impl Ord + use<> {
    (natural(name), Reverse(name.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, modified: i64, document_date: Option<i64>) -> Candidate {
        Candidate {
            name: name.to_owned(),
            modified: Some(modified),
            document_date,
        }
    }

    fn names(files: &[Candidate], rules: &Versioning) -> Vec<String> {
        let order = order(files, rules);
        let name = |r: &Ranked| files[r.index].name.clone();
        order.files.iter().map(name).collect()
    }

    #[test]
    fn the_date_inside_wins_over_a_copy_date() {
        let files = [file("b.json", 900, Some(10)), file("a.json", 100, Some(20))];
        let found = order(&files, &Versioning::default());
        assert_eq!(found.files[0].index, 1);
        assert_eq!(found.files[0].basis, Basis::DocumentDate);
        assert!(found.disk_disagrees);
    }

    #[test]
    fn a_warning_needs_dates_to_compare() {
        // The names decided the order here, so the dates cannot disagree.
        let files = [
            file("ssp-2026-07.json", 1, Some(10)),
            file("ssp-2026-06.json", 9, None),
        ];
        assert!(!order(&files, &Versioning::default()).disk_disagrees);
        // A folder that gives no date for a file is not a disagreement.
        let mut files = [file("b.json", 9, Some(10)), file("a.json", 1, Some(20))];
        files[1].modified = None;
        assert!(!order(&files, &Versioning::default()).disk_disagrees);
    }

    #[test]
    fn a_name_can_hold_a_number_that_only_looks_like_a_date() {
        assert_eq!(
            name_date("id-2099-99-ssp-2026-07-01"),
            name_date("2026-07-01")
        );
        assert!(name_date("2026-07-01").is_some());
    }

    #[test]
    fn file_names_are_next() {
        let files = [
            file("ssp-2026-07.json", 9, None),
            file("ssp-2026-10-14.json", 1, None),
            file("ssp-20260901.json", 5, None),
        ];
        assert_eq!(
            names(&files, &Versioning::default()),
            [
                "ssp-2026-10-14.json",
                "ssp-20260901.json",
                "ssp-2026-07.json"
            ]
        );
        let files = [
            file("plan v3.2.json", 9, None),
            file("plan v3.10.json", 1, None),
            file("plan rev 4.json", 1, None),
        ];
        assert_eq!(
            names(&files, &Versioning::default()),
            ["plan rev 4.json", "plan v3.10.json", "plan v3.2.json"]
        );
    }

    #[test]
    fn ties_inside_use_the_file_name() {
        let files = [file("a-v1.json", 9, Some(5)), file("a-v2.json", 1, Some(5))];
        assert_eq!(names(&files, &Versioning::default())[0], "a-v2.json");
    }

    #[test]
    fn plain_names_fall_back_and_say_so() {
        let files = [file("a.json", 1, None), file("b.json", 2, None)];
        let found = order(&files, &Versioning::default());
        assert_eq!(found.files[0].index, 1);
        assert!(found.files.iter().all(|f| f.estimated));
        let rules = Versioning {
            strategy: Strategy::Modified,
            ..Versioning::default()
        };
        assert!(order(&files, &rules).files.iter().all(|f| !f.estimated));
    }

    #[test]
    fn custom_patterns() {
        let rules = Versioning {
            strategy: Strategy::FileName,
            pattern: Some(Regex::new(r"build(?P<version>\d+)").unwrap()),
            compare: Compare::Integer,
        };
        let files = [file("build9.json", 5, None), file("build10.json", 1, None)];
        assert_eq!(names(&files, &rules)[0], "build10.json");
    }

    #[test]
    fn numbers_that_are_not_dates_are_ignored() {
        for name in [
            "ssp-2026-19.json",
            "120261014",
            "id-20269999.json",
            "review.json",
        ] {
            assert_eq!(name_key(name, &Versioning::default()), None, "{name}");
        }
    }

    #[test]
    fn the_order_is_consistent_for_mixed_groups() {
        // Every mix of present and missing keys must sort without surprises.
        let files: Vec<_> = (0..60)
            .map(|i| {
                let name = match i % 4 {
                    0 => format!("a-2026-{:02}.json", i % 12 + 1),
                    1 => format!("a-v{i}.json"),
                    _ => format!("a{i}.json"),
                };
                file(&name, i * 7 % 13, (i % 3 == 0).then_some(i * 5 % 17))
            })
            .collect();
        let forward = names(&files, &Versioning::default());
        let mut reversed = files.clone();
        reversed.reverse();
        assert_eq!(forward, names(&reversed, &Versioning::default()));
    }
}
