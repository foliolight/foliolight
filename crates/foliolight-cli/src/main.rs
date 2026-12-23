// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Foliolight for scripts. It never prompts, never opens other programs, and
//! never writes to package files.

mod commands;
mod comments;
mod output;
mod packs;
mod views;

use clap::{Args, Parser, Subcommand};
use foliolight_core::config::Loaded;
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
    /// Say what kind of file this is and which view would show it
    Detect {
        file: PathBuf,
        /// Also say what the view does not find and check the published format
        #[arg(long)]
        fit: bool,
    },
    /// Work with view files
    #[command(subcommand)]
    Schema(Schema),
    /// Work with view packs
    #[command(subcommand)]
    Pack(packs::Pack),
    /// Say whose packs to trust
    #[command(subcommand)]
    Trust(packs::TrustCommand),
    /// Print or compare the hashes of files
    Hash(commands::Hash),
    /// Work with the libraries in the settings
    #[command(subcommand)]
    Library(Library),
    /// Read the comments of a library
    #[command(subcommand)]
    Comments(comments::Comments),
    /// Report where settings are and whether libraries can be reached
    Doctor,
}

#[derive(Subcommand)]
enum Schema {
    /// Draft a view from a sample file
    Infer(views::Infer),
    /// Check view files for mistakes
    Validate {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Fail on warnings too
        #[arg(long)]
        strict: bool,
    },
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
    if let Some(config) = &cli.options.config {
        let missing = (!config.exists()).then_some("There is nothing there.");
        if let Some(problem) = folders::config_problem(config).or(missing) {
            let mut outcome = Outcome::new("settings");
            let shown = config.display().to_string();
            outcome.fail(code::USAGE, "BAD_CONFIG", problem, &shown);
            let _ = outcome.print(cli.options.json, cli.options.quiet);
            return ExitCode::from(outcome.exit);
        }
    }
    let program = std::env::current_exe().unwrap_or_default();
    let env = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let folders = folders::find(cli.options.config.as_deref(), &program, &env);
    let settings = folders.load();
    let setup = Setup { folders, settings };
    let outcome: Outcome = match &cli.command {
        Command::Detect { file, fit } => commands::detect(&setup, file, *fit),
        Command::Schema(Schema::Infer(args)) => views::infer(&setup, args),
        Command::Schema(Schema::Validate { files, strict }) => {
            views::validate(&setup, files, *strict)
        }
        Command::Pack(command) => packs::run(&setup, command),
        Command::Trust(command) => packs::trust(&setup, command),
        Command::Hash(args) => commands::hash(args),
        Command::Library(Library::List) => commands::list_libraries(&setup),
        Command::Library(Library::Verify { id }) => commands::verify(&setup, id.as_deref()),
        Command::Comments(command) => comments::run(&setup, command),
        Command::Doctor => commands::doctor(&setup),
    };
    // A closed pipe, as in `| head`, is not worth a message.
    match outcome.print(cli.options.json, cli.options.quiet) {
        Ok(()) => ExitCode::from(outcome.exit),
        Err(_) => ExitCode::from(code::GENERAL),
    }
}
