// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! A view says how one kind of file is shown: its records, tables, charts and
//! fields. Views are data. Reading one checks it completely, so the rest of
//! the app never meets a field that does not exist.

mod check;
mod extend;
mod fit;
mod infer;
mod matching;
mod overlay;
mod read;
mod shown;

pub use check::{Checked, Problem, check, whole};
pub use extend::extend;
pub use fit::{Fits, Outcome};
pub use infer::{Draft, FieldFound, add_new, fields_at, infer, plain_table};
pub use matching::Facts;
pub use overlay::overlay;
pub use read::{base_of, humanize, id_from, is_id, parse};
pub use shown::{NOT_STATED, shown};

use crate::condition::{Condition, Mistake};
use crate::dataset::{Bucket, Definition, Measure};
use crate::document::Format;
use crate::fpath::Path as FPath;
use matching::Match;
use semver::{Version, VersionReq};
use serde::{Serialize, Serializer};

pub const API_VERSION: &str = "foliolight/view-schema/v1";

/// What reading a view found. A view with errors is never used.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub errors: Vec<Mistake>,
    pub warnings: Vec<Mistake>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub id: String,
    pub name: String,
    pub version: Version,
    pub description: String,
    #[serde(skip)]
    pub priority: i64,
    #[serde(skip)]
    pub matches: Match,
    /// A field in the file that names it, such as its title.
    #[serde(skip)]
    pub title: Option<FPath>,
    /// Shown above the pages, such as the period of a report.
    pub summary: Vec<Shown>,
    #[serde(skip)]
    pub datasets: Vec<Dataset>,
    pub pages: Vec<Page>,
    #[serde(skip)]
    pub hidden: Vec<FPath>,
    #[serde(skip)]
    pub fit: Fit,
    #[serde(skip)]
    pub structure: Option<String>,
    #[serde(skip)]
    pub version_field: Option<FPath>,
}

/// The view another one builds on, as `builtin:oscal/ssp@^1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Base {
    pub id: String,
    pub version: VersionReq,
}

#[derive(Debug, Clone)]
pub struct Dataset {
    pub id: String,
    pub label: String,
    /// The field that names a record, if there is one.
    pub key: Option<String>,
    /// Labels for fields, for chips and exports.
    pub labels: Vec<(String, String)>,
    pub definition: Definition,
}

#[derive(Debug, Clone, Serialize)]
pub struct Page {
    pub id: String,
    pub label: String,
    pub sections: Vec<Section>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub id: String,
    pub label: String,
    /// Only shown for these formats. Empty means all.
    #[serde(skip)]
    pub formats: Vec<Format>,
    pub collapsed: bool,
    pub empty_text: String,
    #[serde(skip)]
    pub source: FPath,
    /// The records a table or dashboard is about.
    pub dataset: Option<String>,
    #[serde(serialize_with = "condition")]
    pub filter: Option<Condition>,
    #[serde(flatten)]
    pub body: Body,
    pub sections: Vec<Section>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "layout", rename_all = "kebab-case")]
pub enum Body {
    /// Only a heading for the sections inside.
    Group,
    Fields {
        fields: Vec<Shown>,
    },
    Cards {
        fields: Vec<Shown>,
    },
    Table(TableBody),
    Dashboard {
        columns: u64,
        widgets: Vec<Widget>,
    },
    List,
    Tree,
    Text {
        format: Formatter,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableBody {
    pub columns: Vec<Column>,
    pub detail: Vec<Shown>,
    /// A field, and whether the largest comes first.
    pub sort: Option<(String, bool)>,
    pub group_by: Option<String>,
    pub filters: Vec<String>,
}

/// One labelled value.
#[derive(Debug, Clone, Serialize)]
pub struct Shown {
    pub label: String,
    pub path: FPath,
    #[serde(flatten)]
    pub shape: Shape,
    /// The values are identifiers of items in another file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<CrossLink>,
}

/// How to find what an identifier stands for in another file of the same
/// system. Nothing is looked for until someone selects it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossLink {
    pub label: String,
    /// The kind of document to look in, such as SSP.
    pub document_type: String,
    /// The version closest in time and not newer, not the current one.
    pub same_period: bool,
    pub id_kind: IdKind,
    /// The view whose key fields say which record is meant.
    pub view: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Column {
    pub field: String,
    pub label: String,
    pub width: Width,
    #[serde(flatten)]
    pub shape: Shape,
    /// For the details of a row, when they are the columns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<CrossLink>,
}

/// How a value is written on screen.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Shape {
    pub format: Formatter,
    /// Words for values, in the order the view gives.
    pub labels: Vec<(String, String)>,
    pub badges: Vec<(String, Tone)>,
}

/// A fixed list of names, as written in a view.
macro_rules! names {
    ($(#[$doc:meta])* $name:ident { $($(#[$first:meta])? $item:ident = $text:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
        pub enum $name { $($(#[$first])? $item),+ }
        impl $name {
            const NAMES: &'static [&'static str] = &[$($text),+];
            pub fn parse(text: &str) -> Option<Self> {
                match text { $($text => Some(Self::$item),)+ _ => None }
            }
            pub fn name(self) -> &'static str {
                match self { $(Self::$item => $text),+ }
            }
        }
        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
                to.serialize_str(self.name())
            }
        }
    };
}

names!(Formatter {
    #[default] Text = "text",
    Markdown = "markdown",
    Date = "date",
    DateTime = "datetime",
    Number = "number",
    Bytes = "bytes",
    Percent = "percent",
    Boolean = "boolean",
    EnumLabel = "enum-label",
    Badge = "badge",
    ControlId = "control-id",
    ControlFamily = "control-family",
    UuidLink = "uuid-link",
    FileLink = "file-link",
    Url = "url",
    Count = "count",
    List = "list",
    Code = "code",
    Image = "image",
});
names!(Tone {
    #[default] Neutral = "neutral",
    Success = "success",
    Warning = "warning",
    Danger = "danger",
    Info = "info",
});
names!(IdKind {
    #[default] ControlId = "oscal-control-id",
    Uuid = "oscal-uuid",
    Key = "record-key",
    Pointer = "json-pointer",
});
names!(Width {
    Narrow = "narrow",
    #[default] Normal = "normal",
    Wide = "wide",
});
names!(Chart {
    #[default] Tile = "tile",
    Bar = "bar",
    StackedBar = "stacked-bar",
    Donut = "donut",
    Matrix = "matrix",
    Timeline = "timeline",
    Table = "table",
});

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Widget {
    #[serde(rename = "type")]
    pub chart: Chart,
    pub label: String,
    /// A sentence under the label, such as how a number was stated.
    pub note: String,
    pub tone: Tone,
    #[serde(serialize_with = "condition")]
    pub filter: Option<Condition>,
    #[serde(skip)]
    pub measure: Measure,
    /// Show a tile's number with the total, as in "12 of 51".
    pub of_total: bool,
    pub group: Option<String>,
    /// The second category: the parts of a bar, or the columns of a matrix.
    pub then: Option<String>,
    #[serde(skip)]
    pub bucket: Option<Bucket>,
    #[serde(skip)]
    pub order: Vec<String>,
    #[serde(skip)]
    pub then_order: Vec<String>,
    /// Words for values of `group` and `then`.
    pub labels: Vec<(String, String)>,
    pub then_labels: Vec<(String, String)>,
    pub limit: Option<u64>,
    /// For a table of the first few rows.
    pub columns: Vec<Column>,
    pub sort: Option<(String, bool)>,
    /// How many grid columns this takes.
    pub span: u64,
}

fn condition<S: Serializer>(value: &Option<Condition>, to: S) -> Result<S::Ok, S::Error> {
    value.as_ref().map(Condition::to_json).serialize(to)
}

/// What a file must hold for the view to work.
#[derive(Debug, Clone, Default)]
pub struct Fit {
    pub required: Vec<Needed>,
    pub expected: Vec<Needed>,
    /// Records whose unknown fields are worth a mention.
    pub watch: Vec<FPath>,
    /// Ignore fields present in a smaller share of records than this.
    pub min_share: f64,
    pub sample: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Needed {
    pub path: FPath,
    /// `Some(true)` when it must be a list, `Some(false)` when an object.
    pub list: Option<bool>,
    /// What to call it in a message.
    pub label: String,
}

impl View {
    pub fn dataset(&self, id: &str) -> Option<&Dataset> {
        self.datasets.iter().find(|d| d.id == id)
    }

    /// Every section, with the ones inside others.
    pub fn sections(&self) -> Vec<&Section> {
        fn add<'v>(list: &'v [Section], out: &mut Vec<&'v Section>) {
            for section in list {
                out.push(section);
                add(&section.sections, out);
            }
        }
        let mut out = Vec::new();
        for page in &self.pages {
            add(&page.sections, &mut out);
        }
        out
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
