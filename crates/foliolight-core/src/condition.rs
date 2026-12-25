// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Conditions on the fields of a record: a fixed list of tests joined with
//! all, any and not. They are data, so a view can never run code.

use crate::dataset::{Bucket, Cell, period};
use crate::dates::{Millis, parse_iso};
use serde_json::{Map, Value, json};

/// Deep enough for a view's own condition inside a reader's filters.
const MAX_DEPTH: usize = 12;
const DAY: Millis = 86_400_000;

#[derive(Debug, Clone, PartialEq)]
pub enum Bound {
    Number(f64),
    Date(Millis),
    /// Days before or after the current day.
    Today(i64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Test {
    Equals(String),
    NotEquals(String),
    In(Vec<String>),
    NotIn(Vec<String>),
    /// The field is stated, readable or not.
    Exists,
    Missing,
    /// Stated, but not the type the view expects.
    Unreadable,
    Before(Bound),
    After(Bound),
    /// Both ends are included.
    Between(Bound, Bound),
    Contains(String),
    /// A date in this day, week, month, quarter or year.
    Period(Bucket, String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Condition {
    All(Vec<Condition>),
    Any(Vec<Condition>),
    Not(Box<Condition>),
    Field { field: String, test: Test },
}

/// A mistake, with a JSON Pointer to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mistake {
    pub at: String,
    pub message: String,
}

fn mistake<T>(at: &str, message: impl Into<String>) -> Result<T, Mistake> {
    Err(Mistake {
        at: at.to_owned(),
        message: message.into(),
    })
}

fn same(cell: &Cell, value: &str) -> bool {
    match cell {
        Cell::Missing | Cell::Unreadable(_) => false,
        Cell::Number { value: own, .. } => value.trim().parse::<f64>().is_ok_and(|v| v == *own),
        Cell::Bool(own) => value.eq_ignore_ascii_case(if *own { "true" } else { "false" }),
        Cell::Text(text) | Cell::Date { text, .. } => text == value,
    }
}

impl Bound {
    /// Where a cell is relative to this. `None` when they cannot be compared.
    fn compare(&self, cell: &Cell, today: Millis) -> Option<std::cmp::Ordering> {
        match (cell, self) {
            (Cell::Number { value, .. }, Self::Number(bound)) => value.partial_cmp(bound),
            (Cell::Date { at, .. }, Self::Date(bound)) => Some(at.cmp(bound)),
            // The current day counts as a whole, so something due today is
            // not before today.
            (Cell::Date { day, .. }, Self::Today(days)) => {
                Some(day.cmp(&(today.div_euclid(DAY) + days)))
            }
            _ => None,
        }
    }

    fn parse(value: &Value, at: &str) -> Result<Self, Mistake> {
        if let Some(number) = value.as_f64() {
            return Ok(Self::Number(number));
        }
        let Some(text) = value.as_str() else {
            return mistake(at, "Use a number, a date, or today.");
        };
        if let Some(offset) = text.strip_prefix("today") {
            let days = match offset.strip_suffix('d') {
                _ if offset.is_empty() => Some(0),
                Some(days) if days.starts_with(['+', '-']) => days.parse().ok(),
                _ => None,
            };
            return match days {
                Some(days @ -36_500..=36_500) => Ok(Self::Today(days)),
                _ => mistake(at, "Write an offset like today-30d."),
            };
        }
        match parse_iso(text) {
            Some(date) => Ok(Self::Date(date)),
            None => mistake(at, "Use a number, a date like 2026-12-01, or today."),
        }
    }

    fn to_json(&self) -> Value {
        match self {
            Self::Number(number) => json!(number),
            Self::Date(at) => {
                let day = period(at.div_euclid(DAY), Bucket::Day);
                let rest = at.rem_euclid(DAY);
                if rest == 0 {
                    return json!(day);
                }
                let (h, m) = (rest / 3_600_000, rest / 60_000 % 60);
                json!(format!(
                    "{day}T{h:02}:{m:02}:{:02}.{:03}Z",
                    rest / 1000 % 60,
                    rest % 1000
                ))
            }
            Self::Today(0) => json!("today"),
            Self::Today(days) => json!(format!("today{days:+}d")),
        }
    }
}

const BUCKETS: &[(&str, Bucket)] = &[
    ("day", Bucket::Day),
    ("week", Bucket::Week),
    ("month", Bucket::Month),
    ("quarter", Bucket::Quarter),
    ("year", Bucket::Year),
];

impl Bucket {
    pub fn parse(name: &str) -> Option<Self> {
        BUCKETS.iter().find(|(n, _)| *n == name).map(|(_, b)| *b)
    }
    pub fn name(self) -> &'static str {
        BUCKETS
            .iter()
            .find(|(_, b)| *b == self)
            .map_or("", |(n, _)| n)
    }
}

impl Test {
    /// The test for one readable value.
    pub fn is(cell: &Cell) -> Self {
        Self::Equals(cell.text().to_owned())
    }

    pub fn fits(&self, cell: &Cell, today: Millis) -> bool {
        use std::cmp::Ordering::{Greater, Less};
        match self {
            Self::Equals(value) => same(cell, value),
            // The exact opposite of equals, so nothing drops out of both.
            Self::NotEquals(value) => !same(cell, value),
            Self::In(values) => values.iter().any(|v| same(cell, v)),
            Self::NotIn(values) => !values.iter().any(|v| same(cell, v)),
            Self::Exists => *cell != Cell::Missing,
            Self::Missing => *cell == Cell::Missing,
            Self::Unreadable => matches!(cell, Cell::Unreadable(_)),
            Self::Before(bound) => bound.compare(cell, today) == Some(Less),
            Self::After(bound) => bound.compare(cell, today) == Some(Greater),
            Self::Between(low, high) => {
                low.compare(cell, today).is_some_and(|o| o != Less)
                    && high.compare(cell, today).is_some_and(|o| o != Greater)
            }
            Self::Contains(text) => {
                *cell != Cell::Missing && cell.text().to_lowercase().contains(&text.to_lowercase())
            }
            Self::Period(bucket, name) => {
                matches!(cell, Cell::Date { day, .. } if period(*day, *bucket) == *name)
            }
        }
    }
}

fn plain(value: &Value, at: &str) -> Result<String, Mistake> {
    match value {
        Value::String(text) => Ok(text.clone()),
        Value::Number(_) | Value::Bool(_) => Ok(value.to_string()),
        _ => mistake(at, "Use one text, number, true or false."),
    }
}

impl Condition {
    pub fn parse(value: &Value, at: &str) -> Result<Self, Mistake> {
        Self::parse_at(value, at, 1)
    }

    fn parse_at(value: &Value, at: &str, depth: usize) -> Result<Self, Mistake> {
        if depth > MAX_DEPTH {
            return mistake(at, "Conditions are nested too deeply.");
        }
        let Some(object) = value.as_object() else {
            return mistake(at, "A condition names a field and a test.");
        };
        let list = |name: &str| -> Result<Vec<Self>, Mistake> {
            let at = format!("{at}/{name}");
            let Some(items) = object[name].as_array() else {
                return mistake(&at, "Use a list of conditions.");
            };
            let each = items.iter().enumerate();
            each.map(|(i, v)| Self::parse_at(v, &format!("{at}/{i}"), depth + 1))
                .collect()
        };
        if object.len() == 1 {
            if object.contains_key("all") {
                return Ok(Self::All(list("all")?));
            }
            if object.contains_key("any") {
                return Ok(Self::Any(list("any")?));
            }
            if let Some(inner) = object.get("not") {
                let inner = Self::parse_at(inner, &format!("{at}/not"), depth + 1)?;
                return Ok(Self::Not(Box::new(inner)));
            }
        }
        let Some(field) = object.get("field").and_then(Value::as_str) else {
            return mistake(
                at,
                "A condition names a field, or uses all, any or not alone.",
            );
        };
        let mut tests = object.iter().filter(|(name, _)| *name != "field");
        let (Some((name, given)), None) = (tests.next(), tests.next()) else {
            return mistake(at, "Give each condition exactly one test.");
        };
        Ok(Self::Field {
            field: field.to_owned(),
            test: Self::parse_test(name, given, &format!("{at}/{name}"))?,
        })
    }

    fn parse_test(name: &str, given: &Value, at: &str) -> Result<Test, Mistake> {
        let texts = || -> Result<Vec<String>, Mistake> {
            let Some(items) = given.as_array() else {
                return mistake(at, "Use a list of values.");
            };
            items.iter().map(|v| plain(v, at)).collect()
        };
        let flag = |yes: Test, no: Test| match given.as_bool() {
            Some(true) => Ok(yes),
            Some(false) => Ok(no),
            None => mistake(at, "Use true or false."),
        };
        Ok(match name {
            "equals" => Test::Equals(plain(given, at)?),
            "notEquals" => Test::NotEquals(plain(given, at)?),
            "in" => Test::In(texts()?),
            "notIn" => Test::NotIn(texts()?),
            "exists" => flag(Test::Exists, Test::Missing)?,
            "missing" => flag(Test::Missing, Test::Exists)?,
            "unreadable" if *given == json!(true) => Test::Unreadable,
            "before" => Test::Before(Bound::parse(given, at)?),
            "after" => Test::After(Bound::parse(given, at)?),
            "between" => match given.as_array().map(Vec::as_slice) {
                Some([low, high]) => Test::Between(Bound::parse(low, at)?, Bound::parse(high, at)?),
                _ => return mistake(at, "Use a list of two values."),
            },
            "contains" => Test::Contains(plain(given, at)?),
            _ => match (Bucket::parse(name), given.as_str()) {
                (Some(bucket), Some(value)) => Test::Period(bucket, value.to_owned()),
                _ => return mistake(at, format!("There is no test called \"{name}\".")),
            },
        })
    }

    /// The same shape `parse` reads.
    pub fn to_json(&self) -> Value {
        let list = |items: &[Self]| items.iter().map(Self::to_json).collect::<Value>();
        let (field, test) = match self {
            Self::All(items) => return json!({"all": list(items)}),
            Self::Any(items) => return json!({"any": list(items)}),
            Self::Not(inner) => return json!({"not": inner.to_json()}),
            Self::Field { field, test } => (field, test),
        };
        let (name, value) = match test {
            Test::Equals(value) => ("equals", json!(value)),
            Test::NotEquals(value) => ("notEquals", json!(value)),
            Test::In(values) => ("in", json!(values)),
            Test::NotIn(values) => ("notIn", json!(values)),
            Test::Exists => ("exists", json!(true)),
            Test::Missing => ("missing", json!(true)),
            Test::Unreadable => ("unreadable", json!(true)),
            Test::Before(bound) => ("before", bound.to_json()),
            Test::After(bound) => ("after", bound.to_json()),
            Test::Between(low, high) => ("between", json!([low.to_json(), high.to_json()])),
            Test::Contains(text) => ("contains", json!(text)),
            Test::Period(bucket, value) => (bucket.name(), json!(value)),
        };
        let mut object = Map::new();
        object.insert("field".into(), json!(field));
        object.insert(name.into(), value);
        Value::Object(object)
    }

    /// Every field this mentions.
    pub fn fields(&self) -> Vec<&str> {
        match self {
            Self::All(items) | Self::Any(items) => items.iter().flat_map(Self::fields).collect(),
            Self::Not(inner) => inner.fields(),
            Self::Field { field, .. } => vec![field],
        }
    }
}
