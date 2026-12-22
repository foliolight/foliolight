// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Foliolight for scripts. It never prompts, never opens other programs, and
//! never writes to package files.

mod commands;
mod output;

use clap::{Args, Parser, Subcommand};
use foliolight_core::config::{Loaded, load};
use foliolight_service::folders::{self, Folders};
use output::{Outcome, code};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "foliolight-cli",
    version,
    about,
    disable_help_subcommand = true
)]
struct Cli {
    #[command(flatten)]
    options: Options,
    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
struct Options {
    /// Use this settings file, or the folder it is in
    #[arg(long, global = true, value_name = "PATH")]
    config: Option<PathBuf>,
    /// Print the result as JSON
    #[arg(long, global = true)]
    json: bool,
    /// Print errors only
    #[arg(long, global = true)]
    quiet: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Say what kind of file this is
    Detect { file: PathBuf },
    /// Print or compare the hashes of files
    Hash(commands::Hash),
    /// Work with the libraries in the settings
    #[command(subcommand)]
    Library(Library),
    /// Report where settings are and whether libraries can be reached
    Doctor,
}

#[derive(Subcommand)]
enum Library {
    /// List the libraries
    List,
    /// Check every folder of one library, or of all of them
    Verify { id: Option<String> },
}

struct Setup {
    folders: Folders,
    settings: Loaded,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let program = std::env::current_exe().unwrap_or_default();
    let env = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let folders = folders::find(cli.options.config.as_deref(), &program, &env);
    let settings = match &folders.data {
        Some(data) => load(data, &folders.policy),
        None => Loaded::default(),
    };
    let setup = Setup { folders, settings };
    let outcome: Outcome = match &cli.command {
        Command::Detect { file } => commands::detect(&setup, file),
        Command::Hash(args) => commands::hash(args),
        Command::Library(Library::List) => commands::list_libraries(&setup),
        Command::Library(Library::Verify { id }) => commands::verify(&setup, id.as_deref()),
        Command::Doctor => commands::doctor(&setup),
    };
    // A closed pipe, as in `| head`, is not worth a message.
    match outcome.print(cli.options.json, cli.options.quiet) {
        Ok(()) => ExitCode::from(outcome.exit),
        Err(_) => ExitCode::from(code::GENERAL),
    }
}
