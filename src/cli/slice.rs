use std::path::PathBuf;

use clap::Args;
use miette::{Diagnostic, IntoDiagnostic, Result};
use thiserror::Error;

use super::block_on;
use super::findings::FileFindings;
use super::theme::{self, RenderFormat, THEME_VARIABLE};
use crate::Terminal;
use crate::fs::FileSystem;
use crate::query::SpecGraph;
use crate::render;
use crate::slice::members;
use crate::spec::file::{DEFAULT_FILE, RequirementsFile};
use crate::spec::id::RequirementId;

/// The arguments to `slcr slice`.
#[derive(Args, Clone, Debug)]
pub struct SliceArgs {
    /// The requirement to slice, e.g. `REQ-042`.
    #[arg(value_name = "REQUIREMENT")]
    requirement: RequirementId,

    /// The requirements file to slice: `.yaml`, `.yml`, `.json`, or `.toml`.
    #[arg(value_name = "FILE", default_value = DEFAULT_FILE)]
    file: PathBuf,

    /// What to write the slice as: Markdown, or one self-contained HTML
    /// page styled by a theme.
    #[arg(long, value_enum, default_value_t = RenderFormat::Markdown)]
    format: RenderFormat,

    /// The theme of an HTML slice: a built-in theme's name, or the path of
    /// a CSS file to embed after the base styles. Defaults to
    /// `$SLCR_THEME`, and then to `default`. `slcr render --list-themes`
    /// lists the built-in themes.
    #[arg(long, value_name = "THEME")]
    theme: Option<String>,
}

/// Write the slice for one requirement: the smallest subgraph an agent
/// needs to implement or verify it, rendered as Markdown or as an HTML
/// page in a theme.
///
/// The specification must break none of its invariants; its findings,
/// warnings included, are reported on stderr as `slcr vet` reports them.
/// The slice is written to stdout.
pub struct Slice {
    terminal: Terminal,
    args: SliceArgs,
}

impl Slice {
    pub fn new(terminal: Terminal, args: SliceArgs) -> Self {
        Self { terminal, args }
    }

    pub fn dispatch(self) -> Result<()> {
        let SliceArgs {
            requirement,
            file: path,
            format,
            theme,
        } = self.args;
        let file = RequirementsFile::new(path.clone())?;
        let environment = std::env::var(THEME_VARIABLE).ok();
        let theme = theme::resolve(format, theme.as_deref(), environment.as_deref())?;

        tracing::debug!(path = %path.display(), %requirement, "slicing a requirements file");
        let fs = FileSystem::new()?;
        let unvetted = fs.load_file(file.unvetted())?;
        let report = unvetted.report();
        if !report.is_clean() {
            let findings = FileFindings::new(&path, &report, false);
            self.terminal.write_diagnostic(&findings)?;
        }
        let Ok(document) = unvetted.into_vetted() else {
            return Err(SliceFailed { path }.into());
        };
        let known = document
            .requirements()
            .iter()
            .any(|candidate| *candidate.id() == requirement);
        if !known {
            return Err(UnknownRequirement { requirement, path }.into());
        }

        let members = block_on(async {
            let graph = SpecGraph::new(&document).await.into_diagnostic()?;
            members(&graph, requirement).await.into_diagnostic()
        })??;
        let slice = match &theme {
            None => render::slice(&document, &members),
            Some(theme) => render::slice_html(&document, &members, theme),
        };
        self.terminal.write_stdout(&slice)
    }
}

/// The error returned when the specification breaks its invariants, which
/// have been reported.
#[derive(Debug, Error, Diagnostic, PartialEq, Eq)]
#[error("could not slice {}, which breaks its invariants", .path.display())]
#[diagnostic(help("fix the violations reported above, then slice it again"))]
pub struct SliceFailed {
    path: PathBuf,
}

/// The error returned when the specification has no such requirement.
#[derive(Debug, Error, Diagnostic, PartialEq, Eq)]
#[error("{} has no requirement {requirement}", .path.display())]
#[diagnostic(help("`slcr query 'MATCH (r:Requirement) RETURN r, r.title'` lists them"))]
pub struct UnknownRequirement {
    requirement: RequirementId,
    path: PathBuf,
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

    /// The arguments `slcr` parses `slice` and then `args` into.
    fn parse(args: &[&str]) -> Result<SliceArgs, clap::Error> {
        let argv = ["slcr", "slice"].iter().chain(args);
        match Cli::try_parse_from(argv)?.cmd() {
            Some(SlcrCommand::Slice(args)) => Ok(args.clone()),
            _ => panic!("expected `slice`"),
        }
    }

    /// Run `slcr slice` with `args`.
    fn run(args: &[&str]) -> Result<()> {
        let argv = ["slcr", "--enable-colors", "never", "slice"]
            .iter()
            .chain(args);
        let cli = Cli::parse_from(argv);
        let terminal = Terminal::new(&cli);
        cli.cmd().clone().unwrap().dispatch(terminal)
    }

    #[test]
    fn slice_defaults_to_the_well_known_file() {
        let args = parse(&["REQ-042"]).unwrap();
        assert_eq!(args.requirement, RequirementId::new(42));
        assert_eq!(args.file, PathBuf::from(DEFAULT_FILE));
    }

    #[test]
    fn slice_accepts_a_file() {
        let args = parse(&["REQ-1000", "specs/api.json"]).unwrap();
        assert_eq!(args.requirement, RequirementId::new(1000));
        assert_eq!(args.file, PathBuf::from("specs/api.json"));
    }

    #[test]
    fn slice_requires_a_requirement_id() {
        let err = parse(&[]).unwrap_err();
        assert_eq!(err.kind(), clap::error::ErrorKind::MissingRequiredArgument);
        for id in ["REQ-42", "req-042", "SEC-001", "42"] {
            let err = parse(&[id]).unwrap_err();
            assert_eq!(err.kind(), clap::error::ErrorKind::ValueValidation, "{id}");
        }
    }

    #[test]
    fn slice_reads_the_well_known_file() {
        Jail::expect_with(|jail| {
            jail.create_file("SPEC.slcr.toml", TODO_API_TOML)?;
            run(&["REQ-005"]).unwrap();
            Ok(())
        });
    }

    #[test]
    fn slice_rejects_a_requirement_the_specification_lacks() {
        Jail::expect_with(|jail| {
            jail.create_file("todo-api.yaml", TODO_API_YAML)?;
            let err = run(&["REQ-099", "todo-api.yaml"]).unwrap_err();
            assert_eq!(
                err.downcast_ref::<UnknownRequirement>(),
                Some(&UnknownRequirement {
                    requirement: RequirementId::new(99),
                    path: PathBuf::from("todo-api.yaml"),
                })
            );
            Ok(())
        });
    }

    #[test]
    fn errors_render_with_their_help() {
        let cases: [(&dyn Diagnostic, &str); 2] = [
            (
                &SliceFailed {
                    path: PathBuf::from("SPEC.slcr.toml"),
                },
                "  × could not slice SPEC.slcr.toml, which breaks its invariants\n  \
                 help: fix the violations reported above, then slice it again\n",
            ),
            (
                &UnknownRequirement {
                    requirement: RequirementId::new(99),
                    path: PathBuf::from("SPEC.slcr.toml"),
                },
                "  × SPEC.slcr.toml has no requirement REQ-099\n  \
                 help: `slcr query 'MATCH (r:Requirement) RETURN r, r.title'` lists them\n",
            ),
        ];
        for (diagnostic, expected) in cases {
            assert_eq!(render_plain(diagnostic), expected);
        }
    }
}
