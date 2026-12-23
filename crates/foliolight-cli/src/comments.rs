// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! `comments`. Comments are read here, and written only in the app.

use crate::Setup;
use crate::output::{Outcome, code, counted, write_new};
use clap::{Args, Subcommand, ValueEnum};
use foliolight_core::comments::{Shared, State, Status, to_json};
use foliolight_core::config::FollowLinks;
use foliolight_core::paths::resolve;
use foliolight_service::comment_calls::Format;
use foliolight_service::comments::{Wanted, of_library};
use serde_json::json;
use std::path::{Component, Path, PathBuf};

#[derive(Subcommand)]
pub enum Comments {
    /// List the comments of a library
    List {
        #[command(flatten)]
        which: Which,
        /// Only comments in this state in the newest version
        #[arg(long)]
        state: Option<StateName>,
    },
    /// Write the comments of a library to a new file
    Export {
        #[command(flatten)]
        which: Which,
        #[arg(long, value_parser = ["md", "csv", "json"])]
        format: String,
        /// The new file. One that exists is never replaced
        #[arg(long, value_name = "FILE")]
        out: PathBuf,
        /// Also write the text kept from the documents
        #[arg(long)]
        excerpts: bool,
    },
}

#[derive(Args)]
pub struct Which {
    /// The id of the library
    library: String,
    /// Only this system, by the name of its folder
    #[arg(long, value_name = "NAME")]
    csp: Option<String>,
    /// Only this document type, such as SSP
    #[arg(long = "type", value_name = "TYPE")]
    document_type: Option<String>,
    /// Only comments with this status. Can be given more than once
    #[arg(long)]
    status: Vec<StatusName>,
}

#[derive(Clone, Copy, ValueEnum)]
enum StatusName {
    Open,
    Resolved,
    AcceptedRisk,
    Info,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum StateName {
    Attached,
    Changed,
    Orphaned,
}

impl From<StatusName> for Status {
    fn from(name: StatusName) -> Self {
        match name {
            StatusName::Open => Self::Open,
            StatusName::Resolved => Self::Resolved,
            StatusName::AcceptedRisk => Self::AcceptedRisk,
            StatusName::Info => Self::Info,
        }
    }
}

impl StateName {
    fn fits(self, state: Option<State>) -> bool {
        match self {
            Self::Attached => matches!(state, Some(State::Attached | State::Relocated)),
            Self::Changed => state == Some(State::Changed),
            Self::Orphaned => state == Some(State::Orphaned),
        }
    }
}

/// The comments asked for. What cannot be read is an error in the outcome,
/// and the rest is still in the answer.
fn collect(outcome: &mut Outcome, setup: &Setup, which: &Which) -> Option<Vec<Shared>> {
    let config = &setup.settings.config;
    let Some(library) = config.libraries.iter().find(|l| l.id == which.library) else {
        let message = format!("There is no library \"{}\"", which.library);
        outcome.fail(code::NOT_FOUND, "NO_LIBRARY", message, "");
        return None;
    };
    let is_system = |name: &str| {
        let mut parts = Path::new(name).components();
        !name.is_empty()
            && parts.all(|p| matches!(p, Component::Normal(_)))
            && resolve(
                &library.path,
                name,
                library.follow_links == FollowLinks::WithinRoot,
            )
            .is_ok_and(|p| p.is_dir())
    };
    if let Some(system) = &which.csp
        && library.path.is_dir()
        && !is_system(system)
    {
        let message = "There is no system with this name in the library";
        outcome.fail(code::NOT_FOUND, "NO_SYSTEM", message, system);
        return None;
    }
    let wanted = Wanted {
        system: which.csp.clone(),
        document_type: which.document_type.clone(),
        ..Wanted::default()
    };
    let mut found = match of_library(library, config, &wanted) {
        Ok(found) => found,
        Err(failure) => {
            outcome.fail(code::GENERAL, "UNREADABLE", failure.detail, "");
            return None;
        }
    };
    for (path, failure) in &found.unread {
        let message = match failure.code.as_str() {
            "comments-broken" => format!("The comments file is damaged: {}", failure.detail),
            "comments-link" => "The comments file is a link, and links are not followed".into(),
            "comments-unread" => "The comments file cannot be read".into(),
            _ => "This folder cannot be read".to_owned(),
        };
        outcome.fail(code::GENERAL, "COMMENTS_UNREAD", message, path);
    }
    let wanted: Vec<Status> = which.status.iter().map(|s| (*s).into()).collect();
    found
        .comments
        .retain(|c| wanted.is_empty() || wanted.contains(&c.comment.status));
    Some(found.comments)
}

fn state(one: &Shared) -> &'static str {
    match one.state {
        Some(State::Attached | State::Relocated) => "attached",
        Some(State::Changed) => "changed",
        Some(State::Orphaned) => "orphaned",
        None => "not checked",
    }
}

fn list(setup: &Setup, which: &Which, wanted: Option<StateName>) -> Outcome {
    let mut outcome = Outcome::new("comments list");
    let Some(mut comments) = collect(&mut outcome, setup, which) else {
        return outcome;
    };
    comments.retain(|c| wanted.is_none_or(|w| w.fits(c.state)));
    let mut last = None;
    for one in &comments {
        let place = (&one.system, &one.document_type);
        if last != Some(place) {
            let names = [place.0.as_str(), place.1.as_str()];
            let names: Vec<_> = names.into_iter().filter(|n| !n.is_empty()).collect();
            outcome.line(names.join(", "));
            last = Some(place);
        }
        let comment = &one.comment;
        // One line for each comment, however long it is.
        let first = comment.text.lines().next().unwrap_or_default();
        outcome.line(format!(
            "  {} [{}, {}] {}: {first}",
            comment.id,
            comment.status.name(),
            state(one),
            comment.anchor.title(),
        ));
    }
    outcome.line(counted(comments.len(), "comment"));
    outcome.data = to_json(&comments, false);
    outcome
}

fn export(setup: &Setup, which: &Which, format: &str, out: &Path, excerpts: bool) -> Outcome {
    let mut outcome = Outcome::new("comments export");
    let shown = out.display().to_string();
    let Some(format) = Format::parse(format) else {
        outcome.fail(code::USAGE, "USAGE", "This format is not known", "");
        return outcome;
    };
    if !setup.settings.config.export.enabled {
        let message = "Exporting is turned off in the settings";
        outcome.fail(code::DENIED, "EXPORT_DISABLED", message, "");
        return outcome;
    }
    let Some(comments) = collect(&mut outcome, setup, which) else {
        return outcome;
    };
    let written = format
        .write(&comments, excerpts)
        .and_then(|bytes| write_new(out, &bytes));
    if let Err(error) = written {
        outcome.not_written(&error, &shown);
        return outcome;
    }
    let count = comments.len();
    outcome.line(format!("Exported {} to {shown}", counted(count, "comment")));
    outcome.data = json!({"path": shown, "comments": count});
    outcome
}

pub fn run(setup: &Setup, command: &Comments) -> Outcome {
    match command {
        Comments::List { which, state } => list(setup, which, *state),
        Comments::Export {
            which,
            format,
            out,
            excerpts,
        } => export(setup, which, format, out, *excerpts),
    }
}
