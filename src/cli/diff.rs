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
    /// For reading: each changed node under its ID and title, with its
    /// edits, on stdout, and the diff's warnings on stderr. Control
    /// characters in the text are written as escapes.
    #[default]
    Human,
    /// The diff as one JSON document on stdout: its edits, with every
    /// value exactly as the files hold it, and its warnings. Written to a
    /// terminal, its control characters are written as escapes.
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
        tracing::debug!(old = %old.display(), new = %new.display(), "diffing two requirements files");
        let fs = FileSystem::new()?;
        // Both files are loaded, and every problem of each reported, before
        // either can fail the command.
        let base = self.load(&fs, old)?;
        let proposed = self.load(&fs, new)?;
        let (Ok(base), Ok(proposed)) = (&base, &proposed) else {
            let files = [(old, &base), (new, &proposed)]
                .into_iter()
                .filter_map(|(path, loaded)| {
                    let reason = *loaded.as_ref().err()?;
                    Some(Failed {
                        path: path.clone(),
                        reason,
                    })
                })
                .collect();
            return Err(DiffFailed { files }.into());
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
                self.terminal.write_document_line(&document)
            }
        }
    }

    /// The specification at `path`, once every problem with it is reported
    /// on stderr: that it names no supported format, can't be read or
    /// parsed, or has findings. A file that can't be loaded or breaks an
    /// invariant gives the [Reason] it can't be diffed.
    fn load(
        &self,
        fs: &FileSystem,
        path: &Path,
    ) -> Result<std::result::Result<SlcrRequirementsDocument, Reason>> {
        let loaded = RequirementsFile::new(path.to_owned())
            .map_err(miette::Report::new)
            .and_then(|file| fs.load_file(file.unvetted()));
        let unvetted = match loaded {
            Ok(unvetted) => unvetted,
            Err(error) => {
                self.terminal.write_diagnostic(error.as_ref())?;
                return Ok(Err(Reason::Unloadable));
            }
        };
        let report = unvetted.report();
        if !report.is_clean() {
            let findings = FileFindings::new(path, &report, false);
            self.terminal.write_diagnostic(&findings)?;
        }
        Ok(unvetted.into_vetted().map_err(|_| Reason::Unsound))
    }
}

/// The error returned when either file can't be loaded or breaks its
/// invariants, once every problem of both has been reported.
///
/// It names each such file, with why: "could not diff old.yaml, which
/// breaks its invariants, and new.yaml, which could not be loaded".
#[derive(Debug, Error, Diagnostic, PartialEq, Eq)]
#[error("could not diff {}", Clauses(.files))]
#[diagnostic(help("fix the problems reported above, then diff them again"))]
pub struct DiffFailed {
    files: Vec<Failed>,
}

/// A file that can't be diffed, and why.
#[derive(Debug, PartialEq, Eq)]
struct Failed {
    path: PathBuf,
    reason: Reason,
}

/// Why a file can't be diffed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reason {
    /// It names no supported format, or can't be read or parsed.
    Unloadable,
    /// It breaks an invariant.
    Unsound,
}

impl Reason {
    /// What is wrong with `count` files for this reason, after "which".
    fn clause(self, count: usize) -> &'static str {
        match (self, count) {
            (Self::Unloadable, _) => "could not be loaded",
            (Self::Unsound, 1) => "breaks its invariants",
            (Self::Unsound, _) => "break their invariants",
        }
    }
}

/// The files that failed, in prose: "a.yaml and b.yaml, which break their
/// invariants" when they failed alike, and otherwise a clause for each.
struct Clauses<'a>(&'a [Failed]);

impl Display for Clauses<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let alike = self
            .0
            .windows(2)
            .all(|pair| pair[0].reason == pair[1].reason);
        let and = |f: &mut fmt::Formatter<'_>, index: usize| match index {
            0 => Ok(()),
            _ if index + 1 == self.0.len() && alike => f.write_str(" and "),
            _ if index + 1 == self.0.len() => f.write_str(", and "),
            _ => f.write_str(", "),
        };
        for (index, failed) in self.0.iter().enumerate() {
            and(f, index)?;
            Display::fmt(&failed.path.display(), f)?;
            if !alike {
                write!(f, ", which {}", failed.reason.clause(1))?;
            }
        }
        match self.0.first() {
            Some(first) if alike => write!(f, ", which {}", first.reason.clause(self.0.len())),
            _ => Ok(()),
        }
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

    /// A file that can't be diffed, for `reason`.
    fn failed(path: &str, reason: Reason) -> Failed {
        Failed {
            path: PathBuf::from(path),
            reason,
        }
    }

    #[test]
    fn diff_refuses_every_file_it_cannot_diff() {
        Jail::expect_with(|jail| {
            let broken = TODO_API_YAML.replace("refines: [REQ-008]", "refines: [REQ-099]");
            jail.create_file("old.yaml", &broken)?;
            jail.create_file("new.yaml", &broken)?;
            jail.create_file("canon.toml", TODO_API_TOML)?;
            jail.create_file("garbled.yaml", "root: [unclosed")?;
            let cases = [
                (
                    ["old.yaml", "new.yaml"],
                    vec![
                        failed("old.yaml", Reason::Unsound),
                        failed("new.yaml", Reason::Unsound),
                    ],
                ),
                (
                    ["canon.toml", "new.yaml"],
                    vec![failed("new.yaml", Reason::Unsound)],
                ),
                (
                    ["old.yaml", "SPEC.md"],
                    vec![
                        failed("old.yaml", Reason::Unsound),
                        failed("SPEC.md", Reason::Unloadable),
                    ],
                ),
                (
                    ["garbled.yaml", "missing.toml"],
                    vec![
                        failed("garbled.yaml", Reason::Unloadable),
                        failed("missing.toml", Reason::Unloadable),
                    ],
                ),
            ];
            for (args, files) in cases {
                let err = run(&args).unwrap_err();
                assert_eq!(
                    err.downcast_ref::<DiffFailed>(),
                    Some(&DiffFailed { files }),
                    "{args:?}"
                );
            }
            run(&["canon.toml", "canon.toml"]).unwrap();
            Ok(())
        });
    }

    #[test]
    fn errors_name_each_file_and_why() {
        let cases = [
            (
                vec![failed("old.yaml", Reason::Unsound)],
                "could not diff old.yaml, which breaks its invariants",
            ),
            (
                vec![failed("new.yaml", Reason::Unloadable)],
                "could not diff new.yaml, which could not be loaded",
            ),
            (
                vec![
                    failed("old.yaml", Reason::Unsound),
                    failed("new.yaml", Reason::Unsound),
                ],
                "could not diff old.yaml and new.yaml, which break their invariants",
            ),
            (
                vec![
                    failed("old.yaml", Reason::Unloadable),
                    failed("new.yaml", Reason::Unloadable),
                ],
                "could not diff old.yaml and new.yaml, which could not be loaded",
            ),
            (
                vec![
                    failed("old.yaml", Reason::Unsound),
                    failed("new.yaml", Reason::Unloadable),
                ],
                "could not diff old.yaml, which breaks its invariants, and new.yaml, \
                 which could not be loaded",
            ),
        ];
        for (files, message) in cases {
            assert_eq!(DiffFailed { files }.to_string(), message);
        }
        let one = DiffFailed {
            files: vec![failed("old.yaml", Reason::Unsound)],
        };
        assert_eq!(
            render_plain(&one),
            "  × could not diff old.yaml, which breaks its invariants\n  \
             help: fix the problems reported above, then diff them again\n"
        );
    }
}
