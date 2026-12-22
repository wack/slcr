use clap::{Args, Subcommand, ValueEnum};
use miette::{IntoDiagnostic, Result};
use serde::Serialize;

use super::{SlcrDirArg, block_on};
use crate::Terminal;
use crate::fs::FileSystem;
use crate::tools::{
    Environment, InvalidToolKey, ToolKey,
    add::add,
    install::install,
    list::list,
    remove::remove,
    show::show,
    source::{Fetcher, SourceArg},
    store::DescriptorStore,
    update::update,
};

/// The arguments to `slcr tools`.
#[derive(Args, Clone, Debug)]
pub struct ToolsArgs {
    #[command(subcommand)]
    command: ToolsCommand,
}

/// The subcommands of `slcr tools`, which edit and read the `[tools]`
/// table of the project manifest, `SLCR.toml`.
#[derive(Subcommand, Clone, Debug)]
pub enum ToolsCommand {
    /// Declare a tool in SLCR.toml: fetch its descriptor, check it, pin it,
    /// and install it
    Add(AddArgs),
    /// Re-fetch a declared tool's descriptor from its source, check it,
    /// re-pin it, and install it
    Update(KeyArgs),
    /// Install every descriptor SLCR.toml pins that isn't installed yet:
    /// fetch it from its source and check it against its pin, never
    /// re-pinning it
    Install(InstallArgs),
    /// Remove a tool from SLCR.toml
    Remove(KeyArgs),
    /// List the tools SLCR.toml declares, and whether each one's descriptor
    /// is installed
    List(ListArgs),
    /// Print a declared tool's installed descriptor: how it runs, and the
    /// schema each validator's `with` must satisfy
    Show(ShowArgs),
}

/// The arguments to `slcr tools add`.
#[derive(Args, Clone, Debug)]
pub struct AddArgs {
    /// Where to fetch the descriptor from: an `https://` URL, or the path to
    /// a file inside the directory of SLCR.toml.
    #[arg(value_name = "SOURCE")]
    source: SourceArg,

    /// The name to declare the tool under, which validators refer to it by.
    /// Defaults to the descriptor's own name.
    #[arg(long = "as", value_name = "NAME", value_parser = parse_key)]
    key: Option<ToolKey>,

    #[command(flatten)]
    slcr_dir: SlcrDirArg,
}

/// The arguments to `slcr tools update` and `slcr tools remove`.
#[derive(Args, Clone, Debug)]
pub struct KeyArgs {
    /// The name the tool is declared under in SLCR.toml.
    #[arg(value_name = "NAME", value_parser = parse_key)]
    key: ToolKey,

    #[command(flatten)]
    slcr_dir: SlcrDirArg,
}

/// The arguments to `slcr tools install`.
#[derive(Args, Clone, Debug)]
pub struct InstallArgs {
    #[command(flatten)]
    slcr_dir: SlcrDirArg,
}

/// The arguments to `slcr tools list`.
#[derive(Args, Clone, Debug)]
pub struct ListArgs {
    /// How to write the tools.
    #[arg(long, value_enum, default_value_t = OutputFormat::Human)]
    format: OutputFormat,

    #[command(flatten)]
    slcr_dir: SlcrDirArg,
}

/// The arguments to `slcr tools show`.
#[derive(Args, Clone, Debug)]
pub struct ShowArgs {
    /// The name the tool is declared under in SLCR.toml.
    #[arg(value_name = "NAME", value_parser = parse_key)]
    key: ToolKey,

    /// How to write the tool.
    #[arg(long, value_enum, default_value_t = OutputFormat::Human)]
    format: OutputFormat,

    #[command(flatten)]
    slcr_dir: SlcrDirArg,
}

impl ToolsCommand {
    /// Where the subcommand's project is.
    fn slcr_dir(&self) -> &SlcrDirArg {
        match self {
            Self::Add(AddArgs { slcr_dir, .. })
            | Self::Update(KeyArgs { slcr_dir, .. })
            | Self::Install(InstallArgs { slcr_dir })
            | Self::Remove(KeyArgs { slcr_dir, .. })
            | Self::List(ListArgs { slcr_dir, .. })
            | Self::Show(ShowArgs { slcr_dir, .. }) => slcr_dir,
        }
    }
}

/// How `slcr tools list` and `slcr tools show` write what they find.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    /// Text for people.
    #[default]
    Human,
    /// One JSON document.
    Json,
}

impl OutputFormat {
    /// Write `found` to stdout in this format: for a person, as a block of
    /// lines whose values from files are escaped on one line, or as a JSON
    /// document.
    fn write<T: std::fmt::Display + Serialize>(self, terminal: &Terminal, found: &T) -> Result<()> {
        match self {
            Self::Human => terminal.write_stdout(&format!("{found}\n")),
            Self::Json => terminal.write_json_line(
                &serde_json::to_string_pretty(found)
                    .expect("what the tools commands find serializes"),
            ),
        }
    }
}

fn parse_key(value: &str) -> Result<ToolKey, InvalidToolKey> {
    ToolKey::try_from(value.to_owned())
}

/// Edit and read the tools a project declares. `list` and `show` read
/// descriptors from the descriptor store only, and never fetch one;
/// `install` fills the store, and never edits the manifest.
pub struct Tools {
    terminal: Terminal,
    args: ToolsArgs,
}

impl Tools {
    pub fn new(terminal: Terminal, args: ToolsArgs) -> Self {
        Self { terminal, args }
    }

    pub fn dispatch(self) -> Result<()> {
        let fs = FileSystem::new()?;
        let store = DescriptorStore::new(&fs);
        let fetcher = Fetcher::new();
        let cwd = std::env::current_dir().into_diagnostic()?;
        let project = self.args.command.slcr_dir().locate(&cwd)?;
        let env = Environment {
            fs: &fs,
            store: &store,
            fetcher: &fetcher,
            cwd: &cwd,
            project,
        };
        let status = match self.args.command {
            ToolsCommand::Add(AddArgs { source, key, .. }) => {
                block_on(add(&env, source, key))??.to_string()
            }
            ToolsCommand::Update(KeyArgs { key, .. }) => block_on(update(&env, key))??.to_string(),
            ToolsCommand::Remove(KeyArgs { key, .. }) => {
                remove(&fs, &env.project, key)?.to_string()
            }
            ToolsCommand::Install(_) => {
                // Each tool that failed is a diagnostic; every tool gets a
                // status line, and any failure fails the command.
                let installed = block_on(install(&env))??;
                for error in installed.errors() {
                    self.terminal.write_diagnostic(error.as_ref())?;
                }
                // A line at a time, so that each is escaped on one line.
                for line in installed.lines() {
                    self.terminal.write_stdout_line(&line)?;
                }
                return Ok(installed.verdict()?);
            }
            ToolsCommand::List(ListArgs { format, .. }) => {
                return format.write(&self.terminal, &list(&fs, &store, &env.project)?);
            }
            ToolsCommand::Show(ShowArgs { key, format, .. }) => {
                return format.write(&self.terminal, &show(&fs, &store, &env.project, key)?);
            }
        };
        self.terminal.write_stdout_line(&status)
    }
}
