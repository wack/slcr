use std::fmt::{self, Display};
use std::path::{Path, PathBuf};

use clap::{Args, ValueEnum};
use miette::{Diagnostic, IntoDiagnostic, Result};
use thiserror::Error;

use super::findings::FileFindings;
use crate::Terminal;
use crate::fs::FileSystem;
use crate::spec::file::RequirementsFile;
use crate::spec::graph::SlcrRequirementsDocument;

mod human;

/// The arguments to `slcr diff`.
#[derive(Args, Clone, Debug)]
pub struct DiffArgs {
    /// The specification as it was: `.yaml`, `.yml`, `.json`, or `.toml`.
    #[arg(value_name = "OLD")]
    old: PathBuf,

    /// The specification as it is now, in any of those formats.
    #[arg(value_name = "NEW")]
    new: PathBuf,

    /// How to report what changed.
    #[arg(long, value_enum, default_value_t = OutputFormat::Human)]
    format: OutputFormat,
}

/// How `slcr diff` reports what changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    /// Each changed node under its ID and title, with its edits, on
    /// stdout, and the diff's warnings on stderr.
    #[default]
    Human,
    /// The diff as one JSON document on stdout: its edits and its
    /// warnings.
    Json,
}

/// Report what changed from one revision of a specification to another,
/// as typed edits matched by ID: nodes added, removed, and moved, lists
/// reordered, fields changed, and edges added and removed.
///
/// Each file is read in the format its extension names, so one graph in
/// two formats differs in nothing. Both must break none of their
/// invariants; their findings, warnings included, are reported on stderr
/// as `slcr vet` reports them. The command succeeds whether or not the
/// files differ.
pub struct Diff {
    terminal: Terminal,
    args: DiffArgs,
}

impl Diff {
    pub fn new(terminal: Terminal, args: DiffArgs) -> Self {
        Self { terminal, args }
    }

    pub fn dispatch(self) -> Result<()> {
        let DiffArgs { old, new, format } = &self.args;
        let old_file = RequirementsFile::new(old.clone())?;
        let new_file = RequirementsFile::new(new.clone())?;

        tracing::debug!(old = %old.display(), new = %new.display(), "diffing two requirements files");
        let fs = FileSystem::new()?;
        let base = self.load(&fs, old_file, old)?;
        let proposed = self.load(&fs, new_file, new)?;
        let (Some(base), Some(proposed)) = (&base, &proposed) else {
            let mut paths = Vec::new();
            if base.is_none() {
                paths.push(old.clone());
            }
            if proposed.is_none() {
                paths.push(new.clone());
            }
            return Err(DiffFailed { paths }.into());
        };

        let diff = crate::diff(base, proposed);
        match format {
            OutputFormat::Human => {
                self.terminal
                    .write_stdout(&human::report(&diff, base, proposed))?;
                for warning in diff.warnings() {
                    self.terminal.write_diagnostic(warning)?;
                }
                Ok(())
            }
            OutputFormat::Json => {
                let document = serde_json::to_string_pretty(&diff).into_diagnostic()?;
                self.terminal.write_stdout_line(&document)
            }
        }
    }

    /// The specification in `file`, at `path`, once its findings are
    /// reported, or nothing if it breaks an invariant.
    fn load(
        &self,
        fs: &FileSystem,
        file: RequirementsFile,
        path: &Path,
    ) -> Result<Option<SlcrRequirementsDocument>> {
        let unvetted = fs.load_file(file.unvetted())?;
        let report = unvetted.report();
        if !report.is_clean() {
            let findings = FileFindings::new(path, &report, false);
            self.terminal.write_diagnostic(&findings)?;
        }
        Ok(unvetted.into_vetted().ok())
    }
}

/// The error returned when either specification breaks its invariants,
/// which have been reported.
#[derive(Debug, Error, Diagnostic, PartialEq, Eq)]
#[error("could not diff {}, which {}", Paths(.paths), break_their(.paths.len()))]
#[diagnostic(help("fix the violations reported above, then diff them again"))]
pub struct DiffFailed {
    paths: Vec<PathBuf>,
}

/// "breaks its invariants" for one file, "break their invariants" for more.
fn break_their(count: usize) -> &'static str {
    match count {
        1 => "breaks its invariants",
        _ => "break their invariants",
    }
}

/// Paths joined in prose: "a.yaml", or "a.yaml and b.yaml".
struct Paths<'a>(&'a [PathBuf]);

impl Display for Paths<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, path) in self.0.iter().enumerate() {
            match index {
                0 => {}
                _ if index + 1 == self.0.len() => f.write_str(" and ")?,
                _ => f.write_str(", ")?,
            }
            Display::fmt(&path.display(), f)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    // `figment::Jail`'s closure returns a large `Result`; unavoidable here.
    #![allow(clippy::result_large_err)]

    use clap::Parser;
    use figment::Jail;

    use super::*;
    use crate::Cli;
    use crate::config::command::SlcrCommand;
    use crate::terminal::render_plain;

    const TODO_API_YAML: &str = include_str!("../../tests/fixtures/todo-api.spec.yaml");
    const TODO_API_TOML: &str = include_str!("../../tests/fixtures/todo-api.spec.toml");

    /// The arguments `slcr` parses `diff` and then `args` into.
    fn parse(args: &[&str]) -> Result<DiffArgs, clap::Error> {
        let argv = ["slcr", "diff"].iter().chain(args);
        match Cli::try_parse_from(argv)?.cmd() {
            Some(SlcrCommand::Diff(args)) => Ok(args.clone()),
            _ => panic!("expected `diff`"),
        }
    }

    /// Run `slcr diff` with `args`.
    fn run(args: &[&str]) -> Result<()> {
        let argv = ["slcr", "--enable-colors", "never", "diff"]
            .iter()
            .chain(args);
        let cli = Cli::parse_from(argv);
        let terminal = Terminal::new(&cli);
        cli.cmd().clone().unwrap().dispatch(terminal)
    }

    #[test]
    fn diff_takes_two_files_and_reports_for_a_person_by_default() {
        let args = parse(&["old.toml", "new.yaml"]).unwrap();
        assert_eq!(args.old, PathBuf::from("old.toml"));
        assert_eq!(args.new, PathBuf::from("new.yaml"));
        assert_eq!(args.format, OutputFormat::Human);
        let args = parse(&["--format", "json", "old.toml", "new.yaml"]).unwrap();
        assert_eq!(args.format, OutputFormat::Json);
    }

    #[test]
    fn diff_requires_both_files() {
        for args in [&[][..], &["old.toml"]] {
            let err = parse(args).unwrap_err();
            assert_eq!(
                err.kind(),
                clap::error::ErrorKind::MissingRequiredArgument,
                "{args:?}"
            );
        }
    }

    #[test]
    fn diff_refuses_every_file_that_breaks_its_invariants() {
        Jail::expect_with(|jail| {
            let broken = TODO_API_YAML.replace("refines: [REQ-008]", "refines: [REQ-099]");
            jail.create_file("old.yaml", &broken)?;
            jail.create_file("new.yaml", &broken)?;
            jail.create_file("canon.toml", TODO_API_TOML)?;
            let err = run(&["old.yaml", "new.yaml"]).unwrap_err();
            assert_eq!(
                err.downcast_ref::<DiffFailed>(),
                Some(&DiffFailed {
                    paths: vec![PathBuf::from("old.yaml"), PathBuf::from("new.yaml")],
                })
            );
            let err = run(&["canon.toml", "new.yaml"]).unwrap_err();
            assert_eq!(
                err.downcast_ref::<DiffFailed>(),
                Some(&DiffFailed {
                    paths: vec![PathBuf::from("new.yaml")],
                })
            );
            run(&["canon.toml", "canon.toml"]).unwrap();
            Ok(())
        });
    }

    #[test]
    fn errors_render_with_their_help() {
        let one = DiffFailed {
            paths: vec![PathBuf::from("old.yaml")],
        };
        let two = DiffFailed {
            paths: vec![PathBuf::from("old.yaml"), PathBuf::from("new.yaml")],
        };
        assert_eq!(
            render_plain(&one),
            "  × could not diff old.yaml, which breaks its invariants\n  \
             help: fix the violations reported above, then diff them again\n"
        );
        assert_eq!(
            render_plain(&two),
            "  × could not diff old.yaml and new.yaml, which break their invariants\n  \
             help: fix the violations reported above, then diff them again\n"
        );
    }
}
