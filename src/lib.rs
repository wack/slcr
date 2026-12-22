//! SLCR: requirements written as a graph, and checked with validators.
//!
//! The crate is the `slcr` CLI and the library it is built on. A program
//! that stores or serves SLCR documents, such as a server, uses the library
//! to read, vet, write, render, slice, and query them exactly as the CLI
//! does, so that there is one definition of the format:
//!
//! - [spec] is the specification graph, [SlcrRequirementsDocument], read
//!   in any [Format] with [Format::parse] and written in its canonical form
//!   with [Format::serialize]. Reading it as an [UnvettedDocument] keeps a
//!   document that breaks its invariants, to report them.
//! - [vet] vets specifications and projects held in memory, and reports
//!   what it found as `slcr vet --format json` does.
//! - [diff()] computes what changed between two vetted revisions of a
//!   specification as a [Diff]: typed edits ([diff::Edit]) in a fixed
//!   order, and warnings of suspected ID reuse. [Diff::added] and
//!   [Diff::removed] diff a specification absent on one side. Only these
//!   make a [Diff], which serializes as JSON as `slcr diff --format json`
//!   writes it.
//! - [render], [slice()], and [query()] produce what `slcr render`, `slcr
//!   slice`, and `slcr query --format json` write; [render_html] and
//!   [slice_html] what `render` and `slice` write with `--format html`, in
//!   a [Theme].
//! - [slice_members] returns what a requirement's slice includes, as
//!   [slice::Members]: each Section and Requirement, with how much of it
//!   ([slice::Detail]), and each Term. Comparing it between two revisions of
//!   a specification names the nodes that entered or left the slice, which
//!   comparing rendered slices can't.
//! - [Manifest] is a project's `SLCR.toml`, read with [Manifest::parse]
//!   and written with [Manifest::to_toml]. Reading, writing, and vetting a
//!   manifest never fetch a tool's descriptor from its [Source]; only the
//!   calls below that install, add, and update tools do.
//! - [check::Report] reads back the document `slcr check --format json`
//!   writes.
//! - [Initialized], [ToolAdded], [ToolUpdated], [ToolRemoved], and
//!   [Installed], what creating a project and managing its tools return,
//!   serialize as JSON, and [vet::ErrorJson] writes any error a call
//!   returns, as `slcr vet --format json` writes an error (see "JSON
//!   Schemas").
//!
//! A program that keeps a project's SLCR files apart from its code, such
//! as a desktop application that keeps each repository's in a directory
//! of its own, works on the project on disk, as `slcr` does with
//! `--slcr-dir` and `--project-root`:
//!
//! - [Project::open] names a project by its SLCR directory, which holds
//!   `SLCR.toml`, its specifications, and its validator files, and its
//!   project root, the code its validators check. A validator file checks
//!   the directory at its own path, relative to the SLCR directory, under
//!   the project root. Files are named relative to the SLCR directory.
//! - [Project::create] creates a specification, and the manifest if there
//!   is none, as `slcr init --slcr-dir` does, and opens the project.
//! - [Project::add_tool], [Project::update_tool], and
//!   [Project::remove_tool] edit the manifest's tools as `slcr tools add`,
//!   `update`, and `remove` do; a path source is relative to the SLCR
//!   directory, and must be inside it.
//! - [DescriptorStore::at] names where the project's tools' descriptors are
//!   installed.
//! - [Project::vet] vets the project as `slcr vet` does, validator files
//!   and pinned descriptors included; [vet::json] writes what it found.
//! - [Project::install] installs every descriptor the store lacks, fetched
//!   with a [Fetcher], as `slcr tools install` does. It, adding a tool, and
//!   updating one are all that fetch.
//! - [Project::check] checks the project as `slcr check --offline` does,
//!   asynchronously on the caller's tokio runtime, which must have its I/O
//!   and time drivers enabled, reporting each [check::ValidatorStatus] as
//!   it would be written, stopping when the caller cancels it, and running
//!   tools on the `PATH` [check::Options] names. It returns a
//!   [check::Report]. On Unix, dropping the check kills every validator's
//!   process group still alive there and then; a process that left its
//!   group, or outlived its leader's reaping, isn't.
//!
//! [Project::install], [Project::add_tool], and [Project::update_tool]
//! need a tokio runtime with its I/O and time drivers too; the rest are
//! synchronous.
//!
//! # Getting started
//!
//! A desktop application that tracks a user's repositories keeps each
//! one's SLCR files in a directory of its own, and checks the repository
//! on its own runtime:
//!
//! ```no_run
//! use miette::IntoDiagnostic;
//! use slcr::check::Options;
//! use slcr::{DescriptorStore, Fetcher, Project, ProjectError, SpecName};
//!
//! # async fn example() -> miette::Result<()> {
//! // The application's directory for this repository's SLCR files, and
//! // the repository itself, which its validators check.
//! let slcr_dir = "/home/me/.local/share/my-app/projects/shop";
//! let repository = "/home/me/src/shop";
//! // Nothing in the library creates a directory.
//! std::fs::create_dir_all(slcr_dir).into_diagnostic()?;
//! let project = match Project::open(slcr_dir, repository) {
//!     Ok(project) => project,
//!     // No `SLCR.toml` there yet: start the project.
//!     Err(ProjectError::NoManifest { .. }) => {
//!         let name = SpecName::try_from("shop".to_owned())?;
//!         let (project, _) = Project::create(slcr_dir, repository, "SPEC.slcr.toml", name, None)?;
//!         project
//!     }
//!     Err(error) => return Err(error.into()),
//! };
//! // Where the application installs descriptors, for every project.
//! let store = DescriptorStore::at("/home/me/.local/share/my-app/descriptors");
//! // Fetching happens only here, when the application allows it. It
//! // succeeds even when a tool fails; each one's status says how it went.
//! let installed = project.install(&store, &Fetcher::new()).await?;
//! if !installed.passed() {
//!     for failure in installed.failures() {
//!         eprintln!("{failure:?}");
//!     }
//! }
//! // An application started from the macOS Finder or Dock has a minimal
//! // PATH; give the check the one the user's shell has.
//! let mut options = Options::default();
//! options.path = Some("/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin".into());
//! // Completes when the user presses Cancel.
//! let cancelled = std::future::pending::<()>();
//! let report = project
//!     .check(&store, &options, |status| println!("{status}"), cancelled)
//!     .await;
//! println!("passed: {}", report.passed);
//! # Ok(())
//! # }
//! ```
//!
//! None of these read or change the process's working directory or its
//! signal handlers, or change its environment, so that a program can work
//! on several projects at once. Of the environment they read only what
//! `slcr` itself reads: the `PATH` a check falls back to, the variables
//! that locate git's global excludes, and, while fetching, the proxy
//! variables.
//!
//! [Pin] spells a BLAKE3 hash as SLCR does everywhere: `blake3:` and 64
//! lowercase hexadecimal digits.
//!
//! # JSON Schemas
//!
//! A program that passes these documents to code in another language, and
//! generates that language's types from the Rust ones, enables the
//! `schemars` feature, which is off by default and which the `slcr` binary
//! never uses. The types of every JSON document the library reads and
//! writes then implement `schemars::JsonSchema` (`schemars` 1.x):
//!
//! - [vet::Report], the document `slcr vet --format json` writes, with
//!   every finding and problem it holds, and [check::Report], the document
//!   `slcr check --format json` writes, whose `vet` is that document and
//!   whose `error`s are [vet::ErrorJson];
//! - [Diff], with every edit and warning it holds;
//! - [Initialized], [ToolAdded], [ToolUpdated], [ToolRemoved], and
//!   [Installed], which serialize as objects with camelCase keys, and
//!   [vet::ErrorJson], which any error a call returns writes as, through
//!   [vet::ErrorJson::of] or [vet::ErrorJson::new];
//! - the strings they hold, such as [SpecName], [ToolKey], [Pin],
//!   [DescriptorVersion], and each kind of ID, as strings with the pattern
//!   their parser enforces.
//!
//! A schema describes exactly the JSON its type serializes to: a field the
//! writer leaves out is optional, and never `null`, an object the writer
//! writes with a fixed set of fields rejects any other (an object that
//! flattens a `code` and its fields, as a finding does, does it with
//! `unevaluatedProperties`), and a string's pattern accepts what its parser
//! reads. It is the same whether it describes how a type is read or how it
//! is written. A pattern says exactly what its parser accepts but for the
//! numbers of a [DescriptorVersion], which it limits to 20 digits, not to
//! what a `u64` holds. Only the types of these documents have schemas: the
//! specification graph, [Manifest], and the rows of a query have none.

#![allow(dead_code)]

use std::time::Instant;

use miette::Diagnostic;
use thiserror::Error;

pub use cli::init::Initialized;
/// The binary's command line, which only `slcr` itself needs.
#[doc(hidden)]
pub use config::Cli;
pub use diff::Diff;
pub use fs::format::{Format, ParseError};
pub use query::{Cell, InvalidQuery, Rows};
pub use render::Theme;
pub use render::theme::{BuiltInTheme, DEFAULT_THEME};
pub use spec::graph::{FormatVersion, SCHEMA_URL, SlcrRequirementsDocument, UnvettedDocument};
pub use spec::id::{CriterionId, RequirementId, SectionId, TermId};
pub use spec::text::{SpecName, Title};
pub use spec::vet::Report;
/// The binary's output, which only `slcr` itself needs.
#[doc(hidden)]
pub use terminal::Terminal;
pub use tools::add::Added as ToolAdded;
pub use tools::install::Installed;
pub use tools::manifest::{
    DirectoryProblem, Given, MANIFEST, Manifest, Project, ProjectError, ProjectGlob,
    RenderSettings, ThemeSetting, ToolEntry, UnusableDirectory,
};
pub use tools::pin::Pin;
pub use tools::remove::Removed as ToolRemoved;
pub use tools::source::{Fetcher, HttpsUrl, InvalidAuthority, ProjectPath, Source};
pub use tools::store::DescriptorStore;
pub use tools::update::Updated as ToolUpdated;
pub use tools::{DescriptorVersion, ToolKey};

pub mod check;
pub mod diff;
pub mod slice;
pub mod vet;

/// Contains the dispatch logic for running individual CLI subcommands.
/// The CLI's main function calls into these entrypoints for each subcommand.
pub(crate) mod cli;
/// configuration of the CLI, either from the environment of flags.
mod config;
/// An abstraction over the user's filesystem, respecting $XDG_CONFIG.
mod fs;
/// What a program does with a project on disk: vet, install, check.
mod library;
/// A project's specifications: discovering, loading, and indexing them.
mod project;
pub mod query;
/// The canonical renderings of a specification, in Markdown and in HTML.
mod render;
/// Running one validator and reading its outcome.
mod run;
/// Whether each requirement is satisfied, from its validators' verdicts.
mod satisfaction;
/// What the hand-written JSON Schemas share.
#[cfg(feature = "schemars")]
mod schema;
pub mod spec;
/// Terminal output, color detection, and the miette error hook.
mod terminal;
/// External tools: the project manifest and tool descriptors.
mod tools;
/// Validator files, which bind requirements to the tools that check them.
mod validators;

/// What changed from `base` to `proposed`, two vetted revisions of one
/// specification, as a [Diff] of typed edits. It is pure, and it cannot
/// fail: the same two documents always give the same diff. Nodes are
/// matched by ID; the caller pairs the two documents, so a changed
/// `spec.name` is a field edit. [Diff::added] and [Diff::removed] diff a
/// specification absent on one side.
pub fn diff(base: &SlcrRequirementsDocument, proposed: &SlcrRequirementsDocument) -> Diff {
    Diff::between(base, proposed)
}

/// `document` as Markdown, byte for byte as `slcr render` writes it.
pub fn render(document: &SlcrRequirementsDocument) -> String {
    render::document(document)
}

/// `document` as an HTML page in `theme`, byte for byte as `slcr render
/// --format html` writes it.
pub fn render_html(document: &SlcrRequirementsDocument, theme: &Theme) -> String {
    render::html(document, theme)
}

/// The slice of `requirement` in `document`, as Markdown, byte for byte as
/// `slcr slice` writes it.
pub async fn slice(
    document: &SlcrRequirementsDocument,
    requirement: RequirementId,
) -> Result<String, SliceError> {
    let members = slice_members(document, requirement).await?;
    Ok(render::slice(document, &members))
}

/// The slice of `requirement` in `document`, as an HTML page in `theme`,
/// byte for byte as `slcr slice --format html` writes it.
pub async fn slice_html(
    document: &SlcrRequirementsDocument,
    requirement: RequirementId,
    theme: &Theme,
) -> Result<String, SliceError> {
    let members = slice_members(document, requirement).await?;
    Ok(render::slice_html(document, &members, theme))
}

/// What the slice of `requirement` in `document` includes: the nodes that
/// [slice()] and [slice_html] render, and how much of each. It fails as
/// [slice()] does.
pub async fn slice_members(
    document: &SlcrRequirementsDocument,
    requirement: RequirementId,
) -> Result<slice::Members, SliceError> {
    let known = document
        .requirements()
        .iter()
        .any(|candidate| *candidate.id() == requirement);
    if !known {
        return Err(SliceError::UnknownRequirement { requirement });
    }
    let graph = query::SpecGraph::new(document).await?;
    Ok(slice::members(&graph, requirement).await?)
}

/// Why [slice()], [slice_html], or [slice_members] returned nothing.
#[derive(Debug, Error, Diagnostic)]
pub enum SliceError {
    #[error("the specification has no requirement {requirement}")]
    #[diagnostic(help("`slcr query 'MATCH (r:Requirement) RETURN r, r.title'` lists them"))]
    UnknownRequirement { requirement: RequirementId },

    /// The queries that find the slice's members failed, which they don't
    /// on a vetted document.
    #[error("could not find what the slice includes")]
    Failed(#[from] slcr_gql::Error),
}

impl From<slcr_gql::StoreError> for SliceError {
    fn from(error: slcr_gql::StoreError) -> Self {
        Self::Failed(error.into())
    }
}

/// Run the read-only GQL query `text` against `document`, with `params`
/// bound to its `$parameters` as `slcr query --param NAME=JSON` binds them.
/// [Rows::to_json] writes the rows as `slcr query --format json` does.
///
/// With a `deadline`, a query still running when it passes is stopped with
/// [QueryError::DeadlineReached].
pub async fn query(
    document: &SlcrRequirementsDocument,
    text: &str,
    params: serde_json::Map<String, serde_json::Value>,
    deadline: Option<Instant>,
) -> Result<Rows, QueryError> {
    let invalid = |error| QueryError::Invalid(InvalidQuery::new(text, error));
    let parsed = slcr_gql::parse_query(text).map_err(invalid)?;
    let params: slcr_gql::Params = params
        .into_iter()
        .map(|(name, value)| (name, query::value(value)))
        .collect();
    let graph = query::SpecGraph::new(document)
        .await
        .map_err(|error| invalid(error.into()))?;
    match deadline {
        None => graph.query(&parsed, &params).await.map_err(invalid),
        Some(deadline) => match graph.query_until(&parsed, &params, deadline).await {
            Ok(rows) => Ok(rows),
            Err(query::Stopped::DeadlineReached) => Err(QueryError::DeadlineReached),
            Err(query::Stopped::Failed(error)) => Err(invalid(error)),
        },
    }
}

/// Why [query()] returned no rows.
#[derive(Debug, Error, Diagnostic)]
pub enum QueryError {
    /// The query can't run, or failed while running: the diagnostic `slcr
    /// query` reports, which labels a syntax error in the query's text.
    #[error(transparent)]
    #[diagnostic(transparent)]
    Invalid(InvalidQuery),

    #[error("the query was stopped: it reached its time limit")]
    #[diagnostic(help("narrow the query, for instance by bounding its quantified paths"))]
    DeadlineReached,
}
