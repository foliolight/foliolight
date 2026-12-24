// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! A named set of records with the fields that matter, held as columns.
//! Tables, tiles and charts all count through this, so they always agree.
//! Every number comes with the condition that selects exactly its rows.

use crate::condition::{Condition, Test};
use crate::dates::{Millis, day_number, parse_iso};
use crate::document::Document;
use crate::fpath::Path as FPath;
use crate::parsers::node::{Flow, Kind};
use crate::tree::Tree;
use crate::{ReadError, dates};
use std::cmp::{Ordering, Reverse};
use std::collections::{HashMap, HashSet};

const DAY: Millis = 86_400_000;
/// Empty periods are only filled in for charts this long or shorter.
const MAX_PERIODS: usize = 120;
const MAX_DAYS: i64 = 366 * 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FieldType {
    #[default]
    Text,
    Number,
    Boolean,
    Date,
    /// The different values the path selects, each once.
    Distinct,
    /// How many nodes the path selects.
    Count,
    /// What an identifier starts with, such as AC for AC-2.1.
    Family,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Origin {
    Path(FPath),
    /// A CSV column, by its heading.
    Column(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub id: String,
    pub origin: Origin,
    pub kind: FieldType,
    /// How dates are written, such as `MM/DD/YYYY`. ISO dates always work.
    pub date_formats: Vec<String>,
    /// Words that mean yes and no, besides true and false.
    pub yes: Vec<String>,
    pub no: Vec<String>,
}

/// Labels given by ordered rules. The first rule that fits wins.
#[derive(Debug, Clone, PartialEq)]
pub struct Derived {
    pub id: String,
    pub rules: Vec<(Condition, String)>,
    /// Without this, records that fit no rule count as not stated.
    pub otherwise: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Definition {
    pub source: FPath,
    pub fields: Vec<Field>,
    pub derived: Vec<Derived>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    /// Absent, null, or empty. Shown as "Not stated", never filled in.
    Missing,
    Text(String),
    Number {
        value: f64,
        text: String,
    },
    Bool(bool),
    /// `day` is the calendar day as the file states it, whatever its zone.
    Date {
        at: Millis,
        day: i64,
        text: String,
    },
    /// Present, but not the type the view expects.
    Unreadable(String),
}

impl Cell {
    pub fn text(&self) -> &str {
        match self {
            Self::Missing => "",
            Self::Text(text)
            | Self::Number { text, .. }
            | Self::Date { text, .. }
            | Self::Unreadable(text) => text,
            Self::Bool(true) => "true",
            Self::Bool(false) => "false",
        }
    }
}

#[derive(Hash, PartialEq, Eq)]
enum Key {
    Text(String),
    Number(u64),
    Bool(bool),
    Date(String),
    Unreadable(String),
}

/// One field of every record. Equal values are stored once.
struct Column {
    cells: Vec<u32>,
    /// The first is always `Missing`.
    distinct: Vec<Cell>,
    known: HashMap<Key, u32>,
}

impl Column {
    fn new() -> Self {
        Self {
            cells: Vec::new(),
            distinct: vec![Cell::Missing],
            known: HashMap::new(),
        }
    }

    fn push(&mut self, cell: Cell) {
        let key = match &cell {
            Cell::Missing => {
                self.cells.push(0);
                return;
            }
            Cell::Text(text) => Key::Text(text.clone()),
            // Adding zero makes -0 and 0 the same.
            Cell::Number { value, .. } => Key::Number((value + 0.0).to_bits()),
            Cell::Bool(value) => Key::Bool(*value),
            Cell::Date { text, .. } => Key::Date(text.clone()),
            Cell::Unreadable(text) => Key::Unreadable(text.clone()),
        };
        let next = self.distinct.len() as u32;
        let id = *self.known.entry(key).or_insert(next);
        if id == next {
            self.distinct.push(cell);
        }
        self.cells.push(id);
    }
}

/// Where a record is in the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub start: u64,
    pub line: u64,
}

pub struct Table {
    names: Vec<String>,
    columns: Vec<Column>,
    places: Vec<Place>,
    /// What "today" means in conditions.
    today: Millis,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryError {
    UnknownField(String),
}

fn first_text(tree: &Tree, out: &mut Vec<String>) {
    match tree.kind {
        Kind::Array => tree.children.iter().for_each(|c| first_text(c, out)),
        Kind::Object => {
            let pairs = tree.children.iter().filter_map(|c| {
                let text = c.scalar().filter(|t| !t.trim().is_empty())?;
                Some(format!("{}: {text}", c.name.as_deref().unwrap_or_default()))
            });
            let text = pairs.collect::<Vec<_>>().join(", ");
            if !text.is_empty() {
                out.push(text);
            }
        }
        _ => out.extend(tree.scalar().filter(|t| !t.trim().is_empty())),
    }
}

/// The letters an identifier starts with.
fn family(id: &str) -> String {
    let id = id.trim();
    let end = id.find(|c: char| !c.is_alphabetic()).unwrap_or(id.len());
    if end == 0 { id } else { &id[..end] }.to_uppercase()
}

/// Read a date written in a stated format, such as `MM/DD/YYYY` or `D.M.YYYY`.
fn parse_format(text: &str, format: &str) -> Option<i64> {
    let (mut year, mut month, mut day) = (None, None, None);
    let mut text = text;
    let mut format = format;
    while let Some(letter) = format.chars().next() {
        if !matches!(letter, 'Y' | 'M' | 'D') {
            text = text.strip_prefix(letter)?;
            format = &format[letter.len_utf8()..];
            continue;
        }
        let asked = format.len() - format.trim_start_matches(letter).len();
        let most = if letter == 'Y' { 4 } else { 2 };
        let found = text
            .bytes()
            .take(most)
            .take_while(u8::is_ascii_digit)
            .count();
        if found == 0 || found < asked {
            return None;
        }
        let number: i64 = text[..found].parse().ok()?;
        match letter {
            'Y' => year = Some(number),
            'M' => month = Some(number as u32),
            _ => day = Some(number as u32),
        }
        text = &text[found..];
        format = &format[asked..];
    }
    if !text.is_empty() {
        return None;
    }
    day_number(year?, month?, day?)
}

impl Field {
    fn read(&self, record: &Tree) -> Cell {
        let found = match &self.origin {
            Origin::Path(path) => path.select(record),
            Origin::Column(name) => {
                let same = |c: &&Tree| {
                    let own = c.name.as_deref().unwrap_or_default();
                    own.trim().eq_ignore_ascii_case(name.trim())
                };
                let exact = |c: &&Tree| c.name.as_deref() == Some(name);
                let mut cells = record.children.iter();
                let found = cells.clone().find(exact).or_else(|| cells.find(same));
                found.into_iter().collect()
            }
        };
        if self.kind == FieldType::Count {
            let count = found.len();
            return Cell::Number {
                value: count as f64,
                text: count.to_string(),
            };
        }
        let mut texts = Vec::new();
        found.iter().for_each(|t| first_text(t, &mut texts));
        if texts.is_empty() {
            return Cell::Missing;
        }
        if self.kind == FieldType::Distinct {
            let mut seen = std::collections::HashSet::new();
            texts.retain(|t| seen.insert(t.clone()));
        }
        let single = texts.len() == 1;
        let text = texts.join(", ");
        let word = text.trim();
        let typed = match self.kind {
            FieldType::Text | FieldType::Distinct | FieldType::Count => return Cell::Text(text),
            FieldType::Family => return Cell::Text(family(&texts[0])),
            _ if !single => None,
            FieldType::Number => word
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .map(|value| Cell::Number {
                    value,
                    text: word.to_owned(),
                }),
            FieldType::Boolean => {
                let in_list = |list: &[String]| list.iter().any(|w| w.eq_ignore_ascii_case(word));
                if word.eq_ignore_ascii_case("true") || in_list(&self.yes) {
                    Some(Cell::Bool(true))
                } else if word.eq_ignore_ascii_case("false") || in_list(&self.no) {
                    Some(Cell::Bool(false))
                } else {
                    None
                }
            }
            FieldType::Date => self.read_date(word),
        };
        typed.unwrap_or(Cell::Unreadable(text))
    }

    fn read_date(&self, word: &str) -> Option<Cell> {
        let text = word.to_owned();
        if let Some(at) = parse_iso(word) {
            // The day as written, before any change of time zone.
            let day = parse_iso(word.get(..10)?)? / DAY;
            return Some(Cell::Date { at, day, text });
        }
        let mut formats = self.date_formats.iter();
        let day = formats.find_map(|f| parse_format(word, f))?;
        Some(Cell::Date {
            at: day * DAY,
            day,
            text,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bucket {
    Day,
    Week,
    Month,
    Quarter,
    Year,
}

/// The name of the day, week, month, quarter or year a day falls in.
/// Names sort in time order.
pub fn period(day: i64, bucket: Bucket) -> String {
    let start = if bucket == Bucket::Week {
        // 1970-01-01 was a Thursday. Weeks start on Monday.
        day - (day + 3).rem_euclid(7)
    } else {
        day
    };
    let (year, month, date) = dates::from_day_number(start);
    match bucket {
        Bucket::Day => format!("{year:04}-{month:02}-{date:02}"),
        Bucket::Week => format!("{year:04}-{month:02}-{date:02} week"),
        Bucket::Month => format!("{year:04}-{month:02}"),
        Bucket::Quarter => format!("{year:04} Q{}", (month - 1) / 3 + 1),
        Bucket::Year => format!("{year:04}"),
    }
}

/// Compare text so that AC-2 comes before AC-10.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a, b);
    loop {
        let (Some(x), Some(y)) = (a.chars().next(), b.chars().next()) else {
            return a.len().cmp(&b.len());
        };
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let end = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
            let (i, j) = (end(a), end(b));
            let (m, n) = (
                a[..i].trim_start_matches('0'),
                b[..j].trim_start_matches('0'),
            );
            let order = m.len().cmp(&n.len()).then_with(|| m.cmp(n));
            if order != Ordering::Equal {
                return order;
            }
            (a, b) = (&a[i..], &b[j..]);
        } else {
            let order = x.to_lowercase().cmp(y.to_lowercase());
            if order != Ordering::Equal {
                return order;
            }
            (a, b) = (&a[x.len_utf8()..], &b[y.len_utf8()..]);
        }
    }
}

/// Missing values sort after everything, unreadable ones just before them.
fn compare(a: &Cell, b: &Cell) -> Ordering {
    let place = |c: &Cell| match c {
        Cell::Missing => 2,
        Cell::Unreadable(_) => 1,
        _ => 0,
    };
    match (a, b) {
        (Cell::Number { value: x, .. }, Cell::Number { value: y, .. }) => x.total_cmp(y),
        (Cell::Date { at: x, .. }, Cell::Date { at: y, .. }) => x.cmp(y),
        (Cell::Bool(x), Cell::Bool(y)) => y.cmp(x),
        // Texts that differ only in case stay apart, so equal ones are together.
        _ => place(a)
            .cmp(&place(b))
            .then_with(|| natural(a.text(), b.text()))
            .then_with(|| a.text().cmp(b.text())),
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Measure {
    #[default]
    Count,
    CountDistinct(String),
    Sum(String),
    Min(String),
    Max(String),
    Average(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grouping {
    pub field: String,
    /// Group dates by period.
    pub bucket: Option<Bucket>,
    /// Values to show first, in this order, even when there are none.
    pub order: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupKind {
    Value,
    /// Every value of a second field that has no place of its own. `value`
    /// says how many there are.
    Other,
    NotStated,
    Unreadable,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub kind: GroupKind,
    /// The value as the file has it, or the period.
    pub value: String,
    pub rows: usize,
    /// `None` when no row has a number to measure.
    pub measure: Option<f64>,
    /// Selects exactly the rows counted here.
    pub condition: Condition,
    pub parts: Vec<Group>,
}

/// Groups that are split by a second field. Later ones are only counted.
const MOST_SPLIT: usize = 200;
/// Values of the second field that keep a place of their own.
const MOST_SERIES: usize = 24;

/// The different groups of one field, and which of them each value is in.
struct Slots {
    /// Kind, name, and the first value with that name.
    all: Vec<(GroupKind, String, usize)>,
    /// By the number of a value in its column.
    of: Vec<usize>,
}

/// The values of a second field, worked out once for all the groups.
struct Split<'t> {
    by: &'t Grouping,
    column: &'t Column,
    slots: Slots,
    kept: Vec<bool>,
    /// Selects the rows of every value that is not kept.
    other: Condition,
    others: usize,
    /// The same field, listing no more values than are shown.
    listing: Grouping,
}

/// Which rows are in, one entry per row.
pub type Mask = Vec<bool>;

fn chosen(mask: &Mask) -> Vec<u32> {
    (0u32..)
        .zip(mask)
        .filter_map(|(row, fits)| fits.then_some(row))
        .collect()
}

fn slots(column: &Column, by: &Grouping) -> Slots {
    // A number or a yes and no that the view lists goes by the view's name
    // for it, so that 5.0 counts with "5".
    let mut listed: HashMap<u64, &String> = HashMap::new();
    for value in &by.order {
        if let Ok(number) = value.trim().parse::<f64>() {
            listed.entry((number + 0.0).to_bits()).or_insert(value);
        }
    }
    let name = |cell: &Cell| match (cell, by.bucket) {
        (Cell::Date { day, .. }, Some(bucket)) => period(*day, bucket),
        (Cell::Number { value, .. }, _) => listed
            .get(&(value + 0.0).to_bits())
            .map_or_else(|| cell.text().to_owned(), |v| (*v).clone()),
        (Cell::Bool(value), _) => {
            let word = if *value { "true" } else { "false" };
            let found = by.order.iter().find(|v| v.eq_ignore_ascii_case(word));
            found.map_or_else(|| cell.text().to_owned(), Clone::clone)
        }
        _ => cell.text().to_owned(),
    };
    // Different values can share a name, such as two times in one month.
    let mut all: Vec<(GroupKind, String, usize)> = Vec::new();
    let mut known: HashMap<(u8, String), usize> = HashMap::new();
    let mut of: Vec<usize> = Vec::with_capacity(column.distinct.len());
    for (id, cell) in column.distinct.iter().enumerate() {
        let kind = match cell {
            Cell::Missing => GroupKind::NotStated,
            Cell::Unreadable(_) => GroupKind::Unreadable,
            _ => GroupKind::Value,
        };
        let text = if kind == GroupKind::Value {
            name(cell)
        } else {
            String::new()
        };
        let slot = *known.entry((kind as u8, text.clone())).or_insert_with(|| {
            all.push((kind, text, id));
            all.len() - 1
        });
        of.push(slot);
    }
    Slots { all, of }
}

/// Selects the rows of one group.
fn test(column: &Column, by: &Grouping, kind: GroupKind, value: &str, id: usize) -> Test {
    match (kind, by.bucket, &column.distinct[id]) {
        (GroupKind::NotStated, ..) => Test::Missing,
        (GroupKind::Unreadable, ..) => Test::Unreadable,
        (_, Some(bucket), Cell::Date { .. }) => Test::Period(bucket, value.to_owned()),
        (_, _, cell) => Test::is(cell),
    }
}

/// A group on the way to the answer, with the number of its first value and
/// its rows.
type Held = (usize, Group, Vec<u32>);

/// Add groups that have no rows but are part of the picture: the gaps in a
/// run of periods, and values the view lists.
fn fill(column: &Column, by: &Grouping, measure: &Measure, groups: &mut Vec<Held>) {
    let counts = matches!(measure, Measure::Count | Measure::CountDistinct(_));
    let empty = |value: String, test: Test| {
        let group = Group {
            kind: GroupKind::Value,
            value,
            rows: 0,
            measure: counts.then_some(0.0),
            condition: Condition::Field {
                field: by.field.clone(),
                test,
            },
            parts: Vec::new(),
        };
        (0, group, Vec::new())
    };
    let values = groups.iter().filter(|g| g.1.kind == GroupKind::Value);
    let mut there: HashSet<String> = values.map(|g| g.1.value.clone()).collect();
    if let Some(bucket) = by.bucket {
        let days = groups
            .iter()
            .filter_map(|(id, ..)| match column.distinct[*id] {
                Cell::Date { day, .. } => Some(day),
                _ => None,
            });
        let (first, last) = days.fold((i64::MAX, i64::MIN), |(a, b), d| (a.min(d), b.max(d)));
        let mut names: Vec<String> = Vec::new();
        // A mistyped year must not turn into thousands of columns.
        if first < last && last - first <= MAX_DAYS {
            for day in first..=last {
                let name = period(day, bucket);
                if names.last() != Some(&name) {
                    names.push(name);
                }
            }
        }
        if names.len() <= MAX_PERIODS {
            for value in names {
                if there.insert(value.clone()) {
                    let test = Test::Period(bucket, value.clone());
                    groups.push(empty(value, test));
                }
            }
        }
    }
    for value in &by.order {
        if there.insert(value.clone()) {
            groups.push(empty(value.clone(), Test::Equals(value.clone())));
        }
    }
}

/// Listed values first, in the view's order, and not stated last.
fn arrange(column: &Column, by: &Grouping, groups: &mut [Held]) {
    let mut order: HashMap<&str, usize> = HashMap::new();
    for (i, value) in by.order.iter().enumerate() {
        order.entry(value).or_insert(i);
    }
    let place = |g: &Group| match g.kind {
        GroupKind::Value => order
            .get(g.value.as_str())
            .copied()
            .unwrap_or(by.order.len()),
        GroupKind::Other => usize::MAX - 2,
        GroupKind::Unreadable => usize::MAX - 1,
        GroupKind::NotStated => usize::MAX,
    };
    groups.sort_by(|(i, a, _), (j, b, _)| {
        place(a).cmp(&place(b)).then_with(|| {
            if by.bucket.is_some() {
                a.value.cmp(&b.value)
            } else {
                compare(&column.distinct[*i], &column.distinct[*j])
            }
        })
    });
}

impl Table {
    /// Read every record. `progress` gets the number read so far and can stop
    /// the work, which gives `None`. A damaged file is an error: counts of
    /// part of a file would look complete.
    pub fn build(
        document: &Document,
        definition: &Definition,
        today: Millis,
        progress: &mut dyn FnMut(usize) -> Flow,
    ) -> Result<Option<Self>, ReadError> {
        let fields = &definition.fields;
        let mut columns: Vec<Column> = fields.iter().map(|_| Column::new()).collect();
        let mut places = Vec::new();
        let finished = document.records(&definition.source, &mut |record| {
            for (field, column) in fields.iter().zip(&mut columns) {
                column.push(field.read(&record));
            }
            places.push(Place {
                start: record.start,
                line: record.line,
            });
            progress(places.len())
        })?;
        if !finished {
            return Ok(None);
        }
        let mut table = Self {
            names: fields.iter().map(|f| f.id.clone()).collect(),
            columns,
            places,
            today,
        };
        for derived in &definition.derived {
            table.derive(derived);
        }
        for column in &mut table.columns {
            column.known = HashMap::new();
        }
        Ok(Some(table))
    }

    fn derive(&mut self, derived: &Derived) {
        let mut labels: Vec<Option<&str>> = vec![None; self.len()];
        for (condition, label) in &derived.rules {
            // Views are checked before use, so an unknown field cannot occur.
            let mask = self.select(condition).unwrap_or_default();
            for (slot, _) in labels.iter_mut().zip(mask).filter(|(_, fits)| *fits) {
                slot.get_or_insert(label);
            }
        }
        let mut column = Column::new();
        for label in labels {
            let label = label.or(derived.otherwise.as_deref());
            column.push(label.map_or(Cell::Missing, |l| Cell::Text(l.to_owned())));
        }
        self.names.push(derived.id.clone());
        self.columns.push(column);
    }

    pub fn len(&self) -> usize {
        self.places.len()
    }

    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    pub fn place(&self, row: usize) -> Place {
        self.places[row]
    }

    /// The last record whose place fits. A record inside another comes after it.
    pub fn row_at(&self, fits: impl Fn(&Place) -> bool) -> Option<usize> {
        self.places.iter().rposition(fits)
    }

    fn column(&self, field: &str) -> Result<&Column, QueryError> {
        let at = self.names.iter().position(|n| n == field);
        at.map(|i| &self.columns[i])
            .ok_or_else(|| QueryError::UnknownField(field.to_owned()))
    }

    pub fn cell(&self, row: usize, field: &str) -> Result<&Cell, QueryError> {
        let column = self.column(field)?;
        Ok(&column.distinct[column.cells[row] as usize])
    }

    /// Whether any record states this field.
    pub fn has_values(&self, field: &str) -> Result<bool, QueryError> {
        Ok(self.column(field)?.distinct.len() > 1)
    }

    pub fn select(&self, condition: &Condition) -> Result<Mask, QueryError> {
        let every = |list: &[Condition], start: bool| {
            let mut mask = vec![start; self.len()];
            for part in list {
                for (slot, fits) in mask.iter_mut().zip(self.select(part)?) {
                    *slot = if start { *slot && fits } else { *slot || fits };
                }
            }
            Ok(mask)
        };
        match condition {
            Condition::All(list) => every(list, true),
            Condition::Any(list) => every(list, false),
            Condition::Not(inner) => Ok(self.select(inner)?.iter().map(|fits| !fits).collect()),
            Condition::Field { field, test } => self.test(field, test),
        }
    }

    fn test(&self, field: &str, test: &Test) -> Result<Mask, QueryError> {
        let column = self.column(field)?;
        // Each different value is tested once, however many rows have it.
        let fits: Mask = column
            .distinct
            .iter()
            .map(|cell| test.fits(cell, self.today))
            .collect();
        Ok(column.cells.iter().map(|c| fits[*c as usize]).collect())
    }

    /// Rows where any of these fields contains the text, in any case.
    pub fn search(&self, text: &str, fields: &[&str]) -> Result<Mask, QueryError> {
        let mut mask = vec![false; self.len()];
        let test = Test::Contains(text.to_owned());
        for field in fields {
            for (slot, fits) in mask.iter_mut().zip(self.test(field, &test)?) {
                *slot |= fits;
            }
        }
        Ok(mask)
    }

    /// Row numbers in file order, or sorted by a field. Rows that do not state
    /// the field come last in both directions. The first field matters most.
    pub fn rows(&self, mask: &Mask, sort: &[(&str, bool)]) -> Result<Vec<u32>, QueryError> {
        let mut rows: Vec<u32> = (0u32..)
            .zip(mask)
            .filter_map(|(row, fits)| fits.then_some(row))
            .collect();
        for &(field, descending) in sort.iter().rev() {
            let column = self.column(field)?;
            // Sort the different values once, then place rows by rank.
            let mut order: Vec<usize> = (0..column.distinct.len()).collect();
            let stated =
                |i: usize| !matches!(column.distinct[i], Cell::Missing | Cell::Unreadable(_));
            order.sort_by(|&a, &b| {
                let (x, y) = (&column.distinct[a], &column.distinct[b]);
                let order = compare(x, y);
                if descending && stated(a) && stated(b) {
                    order.reverse()
                } else {
                    order
                }
            });
            let mut rank = vec![0u32; order.len()];
            let mut last = 0;
            for (i, &id) in order.iter().enumerate() {
                let same = i > 0
                    && compare(&column.distinct[order[i - 1]], &column.distinct[id])
                        == Ordering::Equal;
                if !same {
                    last = i as u32;
                }
                rank[id] = last;
            }
            rows.sort_by_key(|row| rank[column.cells[*row as usize] as usize]);
        }
        Ok(rows)
    }

    pub fn measure(&self, mask: &Mask, measure: &Measure) -> Result<Option<f64>, QueryError> {
        self.measure_rows(&chosen(mask), measure)
    }

    fn measure_rows(&self, rows: &[u32], measure: &Measure) -> Result<Option<f64>, QueryError> {
        let (Measure::CountDistinct(field)
        | Measure::Sum(field)
        | Measure::Min(field)
        | Measure::Max(field)
        | Measure::Average(field)) = measure
        else {
            return Ok(Some(rows.len() as f64));
        };
        let column = self.column(field)?;
        let cells = rows.iter().map(|row| column.cells[*row as usize]);
        if matches!(measure, Measure::CountDistinct(_)) {
            // Not stated is not a value.
            let seen: HashSet<u32> = cells.filter(|id| *id != 0).collect();
            return Ok(Some(seen.len() as f64));
        }
        let numbers = cells.filter_map(|id| match column.distinct[id as usize] {
            Cell::Number { value, .. } => Some(value),
            _ => None,
        });
        let (mut count, mut sum) = (0usize, 0.0);
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for number in numbers {
            count += 1;
            sum += number;
            low = low.min(number);
            high = high.max(number);
        }
        Ok((count > 0).then_some(match measure {
            Measure::Sum(_) => sum,
            Measure::Min(_) => low,
            Measure::Max(_) => high,
            _ => sum / count as f64,
        }))
    }

    /// Count or measure rows by the values of one field, then optionally by
    /// a second. Every row in `mask` is in exactly one group.
    pub fn groups(
        &self,
        mask: &Mask,
        by: &Grouping,
        then: Option<&Grouping>,
        measure: &Measure,
    ) -> Result<Vec<Group>, QueryError> {
        let rows = chosen(mask);
        let split = match then {
            Some(then) => Some(self.split(&rows, then)?),
            None => None,
        };
        let column = self.column(&by.field)?;
        let slots = slots(column, by);
        let mut held: Vec<Vec<u32>> = vec![Vec::new(); slots.all.len()];
        for row in rows {
            held[slots.of[column.cells[row as usize] as usize]].push(row);
        }
        let mut groups = Vec::new();
        for ((kind, value, id), rows) in slots.all.into_iter().zip(held) {
            let listed = kind == GroupKind::Value && by.order.contains(&value);
            if rows.is_empty() && !listed {
                continue;
            }
            let group = self.group(column, by, (kind, value, id), &rows, measure)?;
            groups.push((id, group, rows));
        }
        fill(column, by, measure, &mut groups);
        arrange(column, by, &mut groups);
        if let Some(split) = &split {
            for (_, group, rows) in groups.iter_mut().take(MOST_SPLIT) {
                group.parts = self.parts(split, rows, measure)?;
            }
        }
        Ok(groups.into_iter().map(|(_, g, _)| g).collect())
    }

    fn group(
        &self,
        column: &Column,
        by: &Grouping,
        (kind, value, id): (GroupKind, String, usize),
        rows: &[u32],
        measure: &Measure,
    ) -> Result<Group, QueryError> {
        Ok(Group {
            kind,
            rows: rows.len(),
            measure: self.measure_rows(rows, measure)?,
            condition: Condition::Field {
                field: by.field.clone(),
                test: test(column, by, kind, &value, id),
            },
            value,
            parts: Vec::new(),
        })
    }

    /// Choose which values of the second field are shown by themselves: the
    /// listed ones first, then those with the most rows.
    fn split<'t>(&'t self, rows: &[u32], by: &'t Grouping) -> Result<Split<'t>, QueryError> {
        let column = self.column(&by.field)?;
        let slots = slots(column, by);
        let mut counts = vec![0usize; slots.all.len()];
        for row in rows {
            counts[slots.of[column.cells[*row as usize] as usize]] += 1;
        }
        let listed = |slot: usize| {
            let (kind, value, _) = &slots.all[slot];
            let order = by.order.iter().position(|v| v == value);
            order.filter(|_| *kind == GroupKind::Value)
        };
        let mut best: Vec<usize> = (0..counts.len())
            .filter(|&slot| counts[slot] > 0 || listed(slot).is_some())
            .collect();
        best.sort_by_key(|&slot| {
            let listed = listed(slot).unwrap_or(usize::MAX);
            (listed, Reverse(counts[slot]))
        });
        let mut kept = vec![false; counts.len()];
        for &slot in best.iter().take(MOST_SERIES) {
            kept[slot] = true;
        }
        let shown = best.iter().take(MOST_SERIES).map(|&slot| {
            let (kind, value, id) = &slots.all[slot];
            Condition::Field {
                field: by.field.clone(),
                test: test(column, by, *kind, value, *id),
            }
        });
        let other = Condition::Not(Box::new(Condition::Any(shown.collect())));
        let others = best.len().saturating_sub(MOST_SERIES);
        Ok(Split {
            by,
            column,
            slots,
            kept,
            other,
            others,
            listing: Grouping {
                order: by.order.iter().take(MOST_SERIES).cloned().collect(),
                ..by.clone()
            },
        })
    }

    /// One group, split by the second field.
    fn parts(
        &self,
        split: &Split<'_>,
        rows: &[u32],
        measure: &Measure,
    ) -> Result<Vec<Group>, QueryError> {
        let Split {
            by, column, slots, ..
        } = split;
        let mut held: HashMap<usize, Vec<u32>> = HashMap::new();
        let mut rest = Vec::new();
        for &row in rows {
            let slot = slots.of[column.cells[row as usize] as usize];
            if split.kept[slot] {
                held.entry(slot).or_default().push(row);
            } else {
                rest.push(row);
            }
        }
        let mut parts = Vec::new();
        for (slot, (kind, value, id)) in slots.all.iter().enumerate() {
            let listed = *kind == GroupKind::Value && by.order.contains(value);
            let rows = held.remove(&slot).unwrap_or_default();
            if split.kept[slot] && (!rows.is_empty() || listed) {
                let found = (*kind, value.clone(), *id);
                let part = self.group(column, by, found, &rows, measure)?;
                parts.push((*id, part, rows));
            }
        }
        fill(column, &split.listing, measure, &mut parts);
        arrange(column, by, &mut parts);
        let mut parts: Vec<Group> = parts.into_iter().map(|(_, g, _)| g).collect();
        if !rest.is_empty() {
            let at = parts
                .iter()
                .position(|p| !matches!(p.kind, GroupKind::Value));
            let other = Group {
                kind: GroupKind::Other,
                value: split.others.to_string(),
                rows: rest.len(),
                measure: self.measure_rows(&rest, measure)?,
                condition: split.other.clone(),
                parts: Vec::new(),
            };
            parts.insert(at.unwrap_or(parts.len()), other);
        }
        Ok(parts)
    }
}

#[cfg(test)]
#[path = "dataset_tests.rs"]
mod tests;
