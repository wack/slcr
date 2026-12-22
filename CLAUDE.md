# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

# Build Commands

```bash
cargo build --release          # Production build
cargo make check-format        # Format check (CI runs this)
cargo make clippy              # Lint — canonical blocking gate (== CI and bacon)
cargo make test                # Run all tests (== CI's nextest run)
cargo make test-doc            # Compile and run the doc examples (nextest skips them)
cargo make test-gql            # Run slcr-gql's suite (crates/gql), including the TCK gate
cargo make clippy-schemars     # Lint slcr with its `schemars` feature on
cargo make test-schemars       # Run slcr's suite with its `schemars` feature on
cargo nextest run --locked <filter>   # Run a single test / matching tests by name substring
cargo make monitor             # Headless bacon for Claude Code's Monitor tool
cargo insta review             # Review snapshot changes after a failing run (see Testing)
```

Always prefer `cargo make <task>` over invoking `cargo clippy`/`cargo test` directly.
The `Makefile.toml` tasks are the canonical, `--locked` commands that CI
(`on-push.yml`, `on-merge.yml`'s `ci-flow`) and bacon (`cargo make monitor`) all
share byte-for-byte, so a clean local run predicts a clean CI run. Plain `cargo
clippy`/`cargo test` skip `--locked` and can silently pass locally on a resolution
CI would reject.

- `cargo make clippy` expands to `cargo clippy --all-targets --workspace --locked
  -- -D warnings` (see the `[tasks.clippy]` comment in `Makefile.toml`).
- `cargo make test` expands to `cargo nextest run --locked` — CI's `ci-flow` uses
  nextest, not the built-in test harness, so `cargo test` alone doesn't fully
  match CI. Nextest never runs doctests, so `ci-flow` (and `dev-test-flow`)
  runs `cargo make test-doc` (`cargo test --doc --locked`) after it, which
  keeps `src/lib.rs`'s `no_run` example compiling.
- `on-push.yml` only runs format and clippy; the test suite (and coverage) runs in
  `on-merge.yml`'s `ci-flow`.

The toolchain is pinned in `rust-toolchain.toml`; the crate is edition 2024 and
forbids `unsafe_code`.

## Workspace

The repository is a Cargo workspace of two packages: `slcr`, at the root,
and `slcr-gql`, the query engine, in `crates/gql` (see its own `CLAUDE.md`).
They share `Cargo.lock`, `rust-toolchain.toml`, `Makefile.toml`, and CI.

- The root package is the workspace's default member, so `cargo build`,
  `cargo run`, `cargo make test`, and `cargo make test-doc` are `slcr`'s
  alone, as before. `cargo make clippy` and the format tasks cover both
  packages.
- `cargo make test-gql` (`cargo test --package slcr-gql --locked`) runs
  `slcr-gql`'s suite, in `ci-flow` after `test-doc`. Never run it under
  nextest, or pass nextest `--workspace`: the TCK gate has its own `main`.
- `slcr-gql`'s `grafeo` and `turso` features are off by default and `slcr`
  never enables them. `cargo make clippy-grafeo`/`test-grafeo` and
  `clippy-turso`/`test-turso` cover them, as CI jobs of their own (the
  clippy ones in `on-push.yml`, `grafeo` and `turso` in `on-merge.yml`).
- `slcr`'s own `schemars` feature is off by default too, and the binary
  never enables it. `cargo make clippy-schemars` and `test-schemars` (the
  latter `slcr`'s whole suite under nextest, plus the schema tests the
  feature adds) cover it, as CI jobs of their own (`clippy-schemars` in
  `on-push.yml`, `schemars` in `on-merge.yml`).
- What both packages depend on (`serde`, `serde_json`, `thiserror`) is
  declared once, in the root's `[workspace.dependencies]`, and each takes
  it with `workspace = true`. Declare a dependency there as soon as both
  need it. `slcr-gql` itself is declared there too, by `path` and
  `version`: the path is what builds here, the version what a published
  `slcr` would require. Keep the version the crate's own.
- Only `slcr` is released as a binary: `crates/gql/Cargo.toml` sets
  `dist = false`, so `dist` builds no `slcr-query` archive or installer.
  Both are published to crates.io (see Releases).

## Releases

A version tag runs `release.yml`, which `dist` generates from
`dist-workspace.toml`: never edit it by hand, run `dist generate` after
changing the config (`dist` fails the release if the two disagree).

- Once the artifacts are built and uploaded, its publish jobs run: the
  Homebrew formula, and `publish-crates-io.yml`, a custom job
  (`publish-jobs`, with `github-custom-job-permissions`) that publishes
  `slcr-gql`, then `slcr`, to crates.io. It skips a version crates.io
  already has, so a rerun is safe, and a release that leaves `slcr-gql`
  alone publishes only `slcr`. Neither job runs for a prerelease tag.
- It authenticates by Trusted Publishing, with no stored token. crates.io
  matches the workflow that started the run, so each crate's Trusted
  Publisher names `release.yml`.
- Bump `slcr-gql`'s version (and the one in `[workspace.dependencies]`)
  in any release that changes `crates/gql`. Otherwise its change isn't
  published, and the published `slcr` is built against the old one.
- Each crate's `include` list is what crates.io gets: sources, README,
  and license, no tests. A new file that `src` embeds from outside it
  (`include_str!`) in non-test code must be added to the list.
- `cargo make publish-dry-run` (`cargo publish --workspace --dry-run
  --locked`) packages both and builds each from its package; it gates the
  merge queue (`publish-dry-run` in `on-merge.yml`).

# Architecture

`slcr` is a CLI for SLCR specifications: requirements documents stored as a graph
and serialized as YAML, JSON, or TOML. A single crate exposes a library
(`src/lib.rs`) and a thin binary (`src/bin/main.rs`). Unit tests are inline
`#[cfg(test)]` modules; the integration tests are the CLI's end-to-end
snapshot suite in `tests/cli/` and the library's suite in `tests/library/`
(see Testing). `tests/fixtures/` holds data only
(the canonical `todo-api` spec in all three formats, its rendering, and the
slice of its controller, loaded via `include_str!`).

## Library (`src/lib.rs`)

The library is public API for programs that keep SLCR documents somewhere
other than files beside the code, such as a server that stores them or a
desktop app that keeps each repository's SLCR files in its own data
directory (spec section "Library"). It does what the CLI does, through the
same code, and never anything of its own: a change to how the CLI reads,
vets, renders, slices, queries, diffs, inits, installs, manages tools, or
checks changes the library with it. `src/lib.rs` documents the surface; keep it small, and re-export what it
needs rather than making modules public wholesale (`spec`, `query`, `vet`,
`check`, `diff`, and `slice` are public because their types are the data
model or the reports).

- `Format` (`parse`, `serialize`), `SlcrRequirementsDocument`,
  `UnvettedDocument`, and the `spec` types read and write documents.
- `vet` (`src/vet.rs`) vets a document from its source (`vet::source`) or
  already read (`vet::document`), and a project held in memory
  (`vet::project`): its `Manifest` and each specification's path, matched by
  `project::discover::discover_among`, the same matching `discover` does on
  disk. It reports a specification no pattern matches as `Problem::Unlisted`,
  which only a project in memory can have, and never reads descriptors.
  `vet::json`/`vet::report` are `slcr vet --format json`'s document, from
  `cli::vet::json`.
- `render`, `slice`, and `query` produce what `slcr render`, `slcr slice`,
  and `slcr query --format json` (`Rows::to_json`) write; `query` takes an
  optional deadline (`SpecGraph::query_until`, see Queries).
- `slice_members` returns what a requirement's slice includes, the
  `slice::Members` that `slice` and `slice_html` render (see Slices). The
  `slice` module is public for `Members` and `Detail` alone. `Members` holds
  no content and isn't a JSON document, so it has no `Serialize` or schema.
- `diff(base, proposed)` returns a `diff::Diff` (see Diffs), which
  serializes (`serde_json::to_string_pretty`) as `slcr diff --format json`
  writes it; `Diff::added` and `Diff::removed` diff a specification absent
  on one side. Nothing else makes a `Diff`: it has no public constructor
  and no `Deserialize`, and the library has no public way to change a
  document.
- `Manifest::parse` reads `SLCR.toml` text; `Manifest::to_toml` writes it as
  `slcr tools add` writes entries (`insert_tool`). Neither fetches.
- `check::Report` (`src/check/report.rs`) reads back `slcr check --format
  json`, field for field with `deny_unknown_fields`; keep it in step with
  `src/check/json.rs`, which its tests read back from the CLI snapshots.
- A project on disk (`src/library.rs`, methods on the public
  `tools::manifest::Project`): `Project::open(slcr_dir, project_root)`
  takes absolute paths only (`DirectoryProblem::Relative` otherwise),
  canonicalizes both, looks for `SLCR.toml` in `slcr_dir` alone, and names
  files relative to it, as `slcr` run there does. `Project::create`
  (`slcr init --slcr-dir`, via `cli::init::initialize` with `inside`, so
  FILE must be inside the SLCR directory even when joining a project:
  `OutsideExistingSlcrDir`, where starting one fails with `OutsideSlcrDir`),
  `vet` (`slcr vet --project-root`), `install` (`slcr tools install`),
  `add_tool`/`update_tool`/`remove_tool` (`slcr tools …`; a path source is
  relative to the SLCR directory or absolute, and must be inside it), and
  async `check` (`slcr check --offline`, via `check::flow`: the caller's
  runtime, with I/O and time drivers; `check::Options` (`jobs`,
  `deny_warnings`, `path`); a status callback given each
  `check::ValidatorStatus`; a cancellation future; returns `check::Report`).
  `DescriptorStore::at(dir)` files `<dir>/<hex>.toml`; `Fetcher::new` or
  `Fetcher::trusting_only(pem)` (one PEM authority, `InvalidAuthority`
  otherwise). They use `FileSystem::detached`. Only `install`, `add_tool`,
  and `update_tool` fetch.
- With the `schemars` feature (off by default; `schemars` is an optional
  dependency of `slcr` alone, so it isn't in `[workspace.dependencies]`),
  the types of every JSON document the library reads and writes implement
  `schemars::JsonSchema` (`src/schema.rs` holds what the hand-written
  implementations share), for a program that generates another language's
  types from them: `vet::Report` and `check::Report` with everything they
  nest, `diff::Diff` with every edit and warning, `Initialized`,
  `ToolAdded`, `ToolUpdated`, `ToolRemoved`, `Installed`, `vet::ErrorJson`,
  and the validated strings. Rules for them:
  - A schema describes exactly the JSON its type serializes to, and is the
    same for `Contract::Serialize` and `Contract::Deserialize`
    (`schema_of` in `tests/library/schemas.rs` asserts it). A derive gets
    some of it wrong, and the fix is an attribute, never a hand-edited
    snapshot: `omitted_not_null` (a `skip_serializing_if` field is
    optional and not nullable), `#[schemars(default)]` on a skipped
    `Vec` (it is optional to a reader too), `tagged` (a struct with a
    serde `tag`, which the derive ignores), `with` (a `serialize_with`
    field, or a `Map` field that holds a typed document), and
    `rename` (the schema's name; the serde `rename` of a tagged struct is
    its `code`).
  - An object the writer writes with a fixed set of fields is
    `deny_unknown_fields`. A `code` enum that a writer flattens beside
    other fields (`Violation`, `Warning`, `Problem`, and the like) is
    `inline`, so that flattening drops its own `additionalProperties` and
    the writer's `unevaluatedProperties` closes the whole; a `$ref` to it
    would close it before the sibling fields.
  - A validated string's pattern is its parser's grammar, in `[0-9]`, never
    `\d`. One that can't be exact (`DescriptorVersion`'s numbers) says so
    in its doc comment; the library test table that holds it to its
    parser lists the gap.
  - A type that serializes through a hand-written `Serialize`
    (`Installed`, `Initialized`) serializes through a private struct that
    derives both `Serialize` and `JsonSchema`, and borrows its schema, so
    the two can't drift.
  - A schema name is unique (`schemars(rename)`): `CheckReport`,
    `VetReport`, `ProjectProblem`, `ValidatorProblem`, and so on. Each
    root schema is committed as an insta snapshot.
- The library never reads or changes the working directory or signal
  handlers, nor changes the environment (REQ-102). It reads only what
  `slcr` reads: the `PATH` a check falls back to (`Invocation::new`), the
  variables that locate git's global excludes (`discover`), and, while
  fetching, the proxy variables (reqwest `system-proxy`). `Cli` and
  `Terminal` are public for the binary only, `#[doc(hidden)]`.

## Command flow

`main` parses `config::Cli` (clap derive), builds a `Terminal`, installs the miette
error hook, then calls `SlcrCommand::dispatch` (`src/config/command.rs`), which
constructs a per-command struct from `src/cli/` and calls its synchronous
`dispatch(self) -> miette::Result<()>`. To add a command: add a variant to
`SlcrCommand`, a struct in `src/cli/` that holds the `Terminal`, and a match arm.

- `check` runs every validator and reports whether each requirement is
  satisfied, unsatisfied, or unknown. "Check" means only this. It takes no
  FILE: it works on the project, found as `vet` finds it, with the same
  `--slcr-dir` and `--project-root`. The whole pipeline is
  `check::flow::check` (`src/check/`), which writes nothing: it reports
  each stage to an `Observer` (`installed`, `vetted`, `status`,
  `concluded`, `reported`). `src/cli/check.rs` is a presenter, the
  `Observer` that writes human output (`src/cli/check/report.rs`) or the
  JSON document, and passes in Ctrl-C (`tokio::signal::ctrl_c`) as the
  interrupt; the library passes its caller's cancellation future instead.
  1. Unless `--offline`, it installs every pinned descriptor the store
     lacks with `tools::install::install`, exactly as `tools install` does
     (never re-pinning, never writing the manifest), with a status line for
     each it fetched; a failed install fails it with `InstallFailed`. It is
     the only command besides `tools add`, `update`, and `install` that may
     fetch a descriptor.
  2. It vets the project with `project::vet::vet_project`, which also
     returns what loaded (`Loaded`, with its `Layout`), and writes vet's
     findings to stderr. If vetting fails, warnings aside (so with
     `--offline`, a missing descriptor), it writes vet's statuses too and
     fails with `NotVetted`, running nothing.
  3. `check::schedule::run_all` runs every validator in report order
     (validator file, then position), at most `-j N` at once (default
     `check::Options::default().jobs`, `available_parallelism`), building
     each `Invocation` just before it runs, against the project root. Each
     status line (`check::status::ValidatorStatus`, e.g.
     `src/.validators.slcr.toml validator 1 (shop/REQ-002, sh): red (exit
     1)`) is written as soon as it and every one before it have finished,
     so output is the same for any `-j`. The interrupt aborts every run,
     which kills its process group, and fails with `Interrupted`; dropping
     `run_all` kills every live group at once (`GroupsGuard`, see Running
     validators).
  4. Green and red runs become `satisfaction::Verdicts` under their
     validator's qualified requirement (a spawn failure gives none), and
     each specification is evaluated (`check::verdict`). Stderr gets each
     spawn failure, each red validator (as severe as its requirement's
     finding, with the last 20 lines of its stderr and stdout), and each
     specification's findings; stdout a summary line each (`shop: 5
     satisfied, 2 unsatisfied, 0 unknown (1 coverage gap)`).

  It fails with `CheckFailed` if a validator couldn't be run or a finding
  is a violation, or, with `--deny-warnings`, on any warning, vet's
  included; unknown requirements and informational findings never fail it.
  `--format json` writes one document instead (`src/check/json.rs`),
  which embeds vet's and every validator's whole captured output. No
  durations appear in human output.
- `init [FILE]` creates a new specification (`SlcrRequirementsDocument::new`:
  root `SEC-001`, Glossary `SEC-002`) at `FILE`, by default the well-known
  `SPEC.slcr.toml` (`spec::file::DEFAULT_FILE`, also the default FILE of
  `render`, `query`, and `slice`). Without `--name`, the spec is named after the file's stem
  minus any `.slcr`/`.spec`, or, for `SPEC.slcr.*`, after its directory; an
  invalid result is an error, never slugified. `--title` defaults to the name.
  Unless `Project::find_from` finds an `SLCR.toml` in the working directory
  or a parent (which it leaves untouched, and says so, warning with
  `Unlisted` if its `specs`, expanded by `project::discover`, don't match
  the new file, or can't be read to tell), it also creates
  `SLCR.toml` in the working directory, with `formatVersion` and `specs`
  listing FILE relative to it; FILE outside the working directory, or with
  glob metacharacters, is then an error (`InvalidSpecPath`), as is a
  misnamed manifest. With `--slcr-dir DIR` (an existing directory, or
  `UnusableDirectory`), it looks in DIR alone (`Project::in_dir`), joins
  that project or creates `SLCR.toml` there, listing FILE relative to DIR
  (`OutsideSlcrDir` if FILE isn't inside it); FILE stays relative to the
  working directory and defaults to `DIR/SPEC.slcr.toml`. Whether FILE is
  inside a directory is decided on its parent directory resolved,
  symlinks and `..` included (`relative_to`), so a symlink leading out is
  outside, and a new manifest lists the path discovery will find. The logic is
  `cli::init::initialize(fs, base, Request)`, which `Project::create`
  shares: relative paths are relative to `base`, files are written at
  absolute paths (`FileSystem::create_file_at`, `ensure_vacant_at`) but
  named as given, so it never overwrites anything (even a dangling
  symlink) and never creates a missing directory; it creates both or
  neither, removing the spec if the manifest can't be written.
- `vet [FILE]...` loads each requirements file with
  `RequirementsFile::unvetted()`, writes every finding to stderr as a miette
  diagnostic (`Terminal::write_diagnostic`) and each file's status to stdout,
  and fails with `VetFailed` if any file can't be loaded or breaks an
  invariant (or has warnings, under `--deny-warnings`). `--format json` writes
  one JSON document to stdout instead (`src/cli/vet/json.rs`); findings
  serialize with a kebab-case `code` plus their fields, so renaming a
  `Violation` or `Warning` variant or field changes that output. Like
  `terraform validate`, `vet` runs nothing and never uses the network.
  Given no FILE, it vets the project (`project::vet::vet_project`): it finds
  the SLCR directory, the one holding `SLCR.toml`, as `tools` does (walking
  up from the working directory, or exactly `--slcr-dir DIR`, never its
  parents), takes the project root from `--project-root DIR` (default: the
  SLCR directory), discovers the files its `specs` match in the SLCR
  directory alone, and vets each the same way, named relative to the
  working directory. Both options are canonicalized
  (`Project::locate`), fail with `UnusableDirectory` if they aren't
  directories, and are a usage error beside a FILE. The manifest counts as
  one more file, with its own status line (`SLCR.toml: 2 problems`): it fails
  if it can't be parsed or the project has a `project::Problem`, each written
  as its own diagnostic. Those include each declared tool whose pinned
  descriptor the store doesn't hold, holds corrupted or invalid, or holds
  with another version (`tools::pinned`); the store is read, never filled.
  They also include `MissingCounterpart` (`missing-counterpart`): a
  validator file whose directory, at the same path under the project root,
  isn't a directory there, which only a project root apart from the SLCR
  directory can have.
  Then each validator file the walk finds (`src/validators/`) gets a status
  line (`src/.validators.slcr.toml: 2 problems`) and one diagnostic whose
  related diagnostics are its `validators::Finding`s, each labeling its
  validator in the source. In JSON, project problems go in a `project`
  object and validator files in a `validators` array, both only in project
  mode, and problems serialize like findings, so renaming a `Problem`
  variant or field (of `project`, `validators`, or `tools::pinned`) changes
  that output too.
- `render [FILE]` renders a specification (default `SPEC.slcr.toml`) as
  Markdown with `render::document`, to FILE's base name plus `.md` beside it
  (`SPEC.slcr.toml` → `SPEC.md`), to `--output PATH`, or to stdout with `-o -`.
  Findings go to stderr as `vet` reports them, and a file that breaks an
  invariant fails with `RenderFailed`. It replaces the output atomically
  (`FileSystem::replace_file`), but only a file that starts with the
  generated-file comment, unless `--force`; an up-to-date output is left
  alone. `--expect-no-diff` writes nothing and fails with `UnexpectedDiff`
  unless the output is already up to date. (The flag avoids the word "check",
  which means running validators.) `--format html` renders with
  `render::html` instead, to `.html` by default; everything else works the
  same. `cli::theme::choose` picks its theme: `--theme NAME|PATH`, else
  `$SLCR_THEME`, else the manifest's `[render] theme` (read only then, with a
  path relative to the SLCR directory), else `default`. `--theme` with
  Markdown is an error, and `SLCR_THEME` never affects Markdown.
  `--list-themes` lists the built-in themes and reads nothing.
- `query QUERY [FILE]` runs a read-only GQL query (the SLCR query profile of
  `slcr-gql`) against a specification (default `SPEC.slcr.toml`) and writes the
  rows to stdout as an aligned table (cells escaped with `escape`), or
  with `--format tsv` / `json`, which are documents (`write_document`). The
  query is parsed before the file is read; `--param NAME=JSON` binds `$NAME`.
  Findings go to stderr as `vet` reports them, and a file that breaks an
  invariant fails with `QueryFailed`. Nodes are written as their SLCR IDs and
  edges as `(REQ-004)-[:REFINES]->(REQ-002)` (in JSON, an object with `label`,
  `source`, and `target`). A query that can't run fails with `InvalidQuery`,
  which labels syntax errors and features outside the profile in the query.
- `slice REQUIREMENT [FILE]` writes the slice of one requirement (default file
  `SPEC.slcr.toml`) to stdout as Markdown: `slice::members` finds what it
  includes with GQL, and `render::slice` renders it. Findings go to stderr as
  `vet` reports them; a file that breaks an invariant fails with
  `SliceFailed`, and an ID the file lacks with `UnknownRequirement`. A
  malformed ID is a clap usage error. `--format html` and `--theme` work as
  they do for `render`, through `render::slice_html`.
- `diff OLD NEW` reports what changed from the specification in OLD to the
  one in NEW, as `crate::diff` computes it (see Diffs). Both are required,
  and each is read in the format of its own extension, so one graph in two
  formats differs in nothing. Both files are loaded before it fails, and
  every problem of each goes to stderr: an unsupported extension, a read or
  parse error, and its findings, as `vet` reports them. If either can't be
  loaded or breaks an invariant, it fails with one `DiffFailed`, naming
  each such file and why (`Reason`). It succeeds whether or
  not the files differ, like `git diff` (no `--exit-code` yet). By default
  (`--format human`, `src/cli/diff/human.rs`) it writes, in the diff's
  order, one group per node the edits belong to (an edge to its source, a
  reorder to the list's parent, `$schema` and `spec.name` to
  `specification NAME`): a line with the node's ID and title (the
  proposed document's, else the base's), then each edit indented, with
  values written whole, a line at a time, the value before on lines
  starting `-` and the value after on lines starting `+`; places are paths such as `REQ-001.children[2]`, indexed from
  0 as in the JSON. Specification text is escaped (`escape`, in
  `src/terminal/escape.rs`, which every command shares): every
  character REQ-129 escapes but a line break (controls, bidirectional
  formatting, and U+200B, U+2028, U+2029, U+2060, U+FEFF), as `\r`, `\t`,
  or `\u{1b}`; a value's final line break is
  written as `\n`; and a changed value whose lines would still look alike
  is written again with each backslash as `\\`, so the `-` and `+` blocks
  of one field always differ. Backslashes are doubled only then, so the
  human output is for reading, not an exact encoding: two different
  changes can print alike, and `--format json` is the exact form. Two
  specifications that don't differ write `no
  difference`. The diff's warnings go to stderr as diagnostics. `--format
  json` writes the library's document instead, warnings included. It
  knows nothing about git: two paths is what `git difftool --extcmd`
  passes.
- Every `tools` subcommand takes `--slcr-dir DIR` (flattened into each
  subcommand's args, never on `slcr tools` itself) and works on the
  manifest there instead of walking up from the working directory; none
  takes `--project-root`: they never read the project root. Path sources
  are recorded and resolved relative to the SLCR directory, wherever the
  command runs.
- `tools add SOURCE [--as NAME]` declares a tool in the project manifest,
  `SLCR.toml` (`src/tools/`): it finds the SLCR directory by walking up to
  the nearest `SLCR.toml`, fetches the descriptor from an `https://` URL or
  a path inside the SLCR directory, validates it, pins its BLAKE3 hash, installs
  it in the descriptor store, and only then writes `[tools.<NAME>]`
  (`toml_edit`, so the rest of the file is untouched). The name defaults to
  the descriptor's `name`; a different tool already declared under it is an
  error, and re-adding an identical entry changes nothing.
- `tools update NAME` re-fetches the descriptor of the tool declared under
  NAME from its recorded source, validates and installs it, and re-pins the
  entry, editing only its `version` and `pin` values in place. A failed
  fetch or an invalid descriptor changes nothing, and an entry that already
  pins what its source serves is left alone.
- `tools install` installs every descriptor the manifest's tools pin that
  the store lacks (missing, corrupted, or unreadable), as `cargo fetch` and
  `terraform init` prepare a fresh clone or an offline sandbox: it fetches
  each from its recorded source, checks the bytes hash to the pin, that
  they are a valid descriptor, and that its version is the entry's, and
  only then installs it. It never writes the manifest, so a source that
  serves other bytes now is an error whose help points at `tools update`.
  One tool failing doesn't stop the rest: each tool gets a status line on
  stdout (`cargo-nextest: installed blake3:3aa337b9c338…`, `ast-grep:
  already installed`, `jev: failed`), each failure a diagnostic on stderr,
  and the command fails with `InstallFailed` if any tool did.
- `tools remove NAME` deletes the entry, and the `tools` table with it if
  it was the last. The descriptor stays in the store, which other projects
  may pin it from.
- `tools list` writes every declared tool (key, version, source, pin, and
  whether the store holds its descriptor) as a table, or with
  `--format json`. `tools show NAME` writes the descriptor a declared tool
  pins: its `invoke`, `results.pass`, and validator schema, which is what
  a validator's `with` must satisfy. Both read the store only; `show`
  fails with the `tools::pinned` problem `vet` would report.
- Commands stay synchronous; an async command calls `cli::block_on` from its
  `dispatch()` (see `src/cli/runtime.rs`), as `query`, `slice`, `check`,
  and `tools` do. The library never calls it.
- `--slcr-dir` and `--project-root` are `cli::project::{ProjectArgs,
  SlcrDirArg}`, resolved by `Project::locate`: the SLCR directory holds
  `SLCR.toml` and every SLCR file; the project root is what validators
  check, the SLCR directory unless given. Messages about a path inside the
  SLCR directory call it "the directory of SLCR.toml" (path sources,
  `specs` globs, init's `Unlisted::Outside`); only `UnusableDirectory`, which names
  a directory given as one, says "the SLCR directory, …", parallel to "the
  project root, …", the term `--slcr-dir`'s help introduces.
- All user-facing output goes through `Terminal` (`src/terminal/`), which owns
  color detection (`--enable-colors`) and logging setup (`--log-level` / `LOG_LEVEL`).
  It also escapes, at that boundary, every control character, every
  bidirectional formatting character, and U+200B, U+2028, U+2029,
  U+2060, and U+FEFF (never ZWNJ/ZWJ) in text from files (REQ-129), as
  `slcr diff` does (`terminal::escape`, the one implementation), in one
  of two ways: on one line (`one_line`, `OneLine`, `escape`), line breaks
  and tabs included, so a file name can't forge a line; or as a block
  whose line breaks and tabs are its own (`for_terminal`).
  `write_stdout_line` writes one line, escaped on one line: write a
  multi-line status a line at a time (`Initialized::lines`,
  `Installed::lines`). `write_stdout` writes a block slcr laid out, so
  every file value in it must already be `OneLine` (`tools show`, `tools
  list`). Every diagnostic goes through `terminal::diagnostic::Escaped`, a
  copy with message, help, code, URL, labels, causes, related
  diagnostics, and the source's name escaped on one line (so never put a
  line break in a help or message: it shows as `\n`; a label's lines,
  such as a TOML parse error's, are joined with `; `), and the source
  escaped as a block, labels remapped into it, so miette's own colors
  survive; the error hook renders through it too. Escape only there,
  never in the value itself: a `ParseError`, a finding, and anything
  JSON or the library hands back keep their text as it is. Log fields are escaped
  on one line by the logger's field formatter (`logging::write_field`).
  `write_document`/`write_document_line` (TSV, Markdown, HTML) and
  `write_json`/`write_json_line` (every `--format json`) are exact unless
  stdout is a terminal (`IsTerminal`), so pipes, redirects, and golden
  files get exact bytes; on one, a document is escaped as a block, and
  JSON with JSON's own escapes (`\u202e`), so it is still the same JSON.
- Errors are `thiserror` + `miette::Diagnostic` types; use `#[diagnostic(help(...))]`
  for remediation hints rather than ad-hoc messages.

## Specification graph (`src/spec/`)

The data model mirrors the specification graph JSON Schema (draft 2020-12) kept
on the "SLCR Schemas" page in Notion — that page, not this repo, is the source of
truth for field names, grammar, and the `x-vetInvariants` list.

- `graph.rs` — `SlcrRequirementsDocument`: a `root` `Section` containment tree plus a separate
  `glossary` of `Term`s. Cross edges (`refines`, `dependsOn`, `usesTerm`) are ID
  references stored on the source node.
- `node.rs` — node types. Each node carries a `kind` tag; because serde ignores a
  struct-level tag when deserializing, nodes use `#[serde(remote = "Self")]` plus
  the `tagged!` macro so the tag is actually checked. Follow that pattern for new
  node types.
- `tagged.rs` — how `tagged!` (and `SectionChild`) check the tag: the `kind` is
  read first, then the rest of the node's map streams to its derived
  deserializer, so a parse error is labeled where it is. Never deserialize nodes
  through a serde tagged enum (`#[serde(tag = ...)]` on an enum): serde buffers
  the whole map to read the tag, which relocates every error inside it to the
  root. Only fields written before a non-canonical, late `kind` are buffered.
- `id.rs` — typed IDs (`Id<kind::Requirement>` etc., e.g. `REQ-042`) with strict
  canonical spelling; `DependencyId` is a cross-kind reference.
- `text.rs` — validated newtypes (`Title`, `Markdown`, `SpecName`) via `TryFrom<String>`.
- `optional.rs` — canonical form omits empty optional fields; pair these
  deserializers with `#[serde(default)]` so a present field must be non-empty.
- `vet.rs` — invariants the schema can't express. **Deserializing a `SlcrRequirementsDocument`
  runs `vet::invariants` and fails on any `Violation`**; non-fatal findings are
  `Warning`s, exposed separately via `SlcrRequirementsDocument::warnings()`. All violations are
  collected and reported together, in document order. To see the findings
  instead of failing, read an `UnvettedDocument` (or load
  `RequirementsFile::unvetted()`), whose `report()` returns a `vet::Report`
  of every violation and warning. Canonical form includes order: glossary
  terms, and the IDs in each `refines`, `dependsOn`, and `usesTerm` (in
  `dependsOn`, sections before requirements, as `DependencyId`'s `Ord`
  has it), are in ascending ID order (`TermOutOfOrder`,
  `ReferenceOutOfOrder`); `aliases` keep their author's order. `slcr`
  never sorts them itself.
- `file.rs` — `RequirementsFile`, a caller-chosen path whose extension selects the
  format.

Structs use `rename_all = "camelCase"` and `deny_unknown_fields`, and the canonical
fixture must round-trip byte-for-byte (`the_canon_example_serializes_back_to_itself`),
so field order and omission rules matter.

## Rendering (`src/render/`)

`render::document` is a pure function from a `SlcrRequirementsDocument` to
the canonical Markdown of section 8 of the design document; the same graph
always renders to the same bytes. The canon fixture's rendering is the golden
file `tests/fixtures/todo-api.md`; when output changes on purpose, update it
with `slcr render tests/fixtures/todo-api.spec.yaml --force`.

`render::html` renders the same document as one self-contained HTML page in
a `Theme`. `Renderer` (`mod.rs`) walks the graph and decides what appears and
in what order; a `Writer` spells it: `markdown.rs`'s `MarkdownWriter` as the
canonical Markdown, `html.rs`'s `HtmlWriter` as the markup REQ-113 specifies.
That markup is the contract every theme is written against, so changing a
class or attribute is a breaking change: change the spec first. The golden
HTML is `tests/fixtures/todo-api.html` (default theme); update it with
`slcr render --format html tests/fixtures/todo-api.spec.yaml -o tests/fixtures/todo-api.html`,
and `todo-api.REQ-005.html` with `slcr slice REQ-005 tests/fixtures/todo-api.spec.yaml --format html`.

- `html.rs` — prose goes through `pulldown-cmark` with GitHub's tables,
  strikethrough, and task lists, but raw HTML becomes text (a block of it a
  code block) and a link or image whose scheme isn't `http`, `https`, or
  `mailto` becomes its text alone (REQ-114). Keep both: rendered pages run in
  browsers, and specs can come from anyone.
- `theme.rs` and `themes/` — `base.css` styles every part of the markup
  through `--slcr-*` custom properties; a built-in theme (`default.css`,
  `paper.css`) mostly sets them. Each theme's CSS begins with the comment
  `slcr theme "NAME"`, which tests look for. Keep text colors at WCAG AA
  (4.5:1) against their backgrounds in every theme and mode.

- `blocks.rs` — `Blocks` joins blocks with exactly one blank line, LF endings,
  and one trailing newline. Prose (`body`, `rationale`, `definition`) is
  emitted verbatim apart from that normalization; never indent or rewrap it.
- `inline.rs` — titles are plain text: `escape` them for Markdown, or
  `escape_html` inside the Glossary's `<dl>`. Tests check every ASCII
  punctuation character round-trips through `pulldown-cmark`.
- Each node is preceded by a hidden `<a id="ID"></a>`; IDs never appear in
  visible text, and every cross-reference is a link to an anchor.
- `slice.rs` — `render::slice` renders a slice with the same `Renderer`:
  R's ancestors as headings (bodies only), then R and the included
  requirements nested under it, then everything else under "Related
  requirements" with a breadcrumb, then a Glossary of the included terms.
  Nodes keep their document numbers. A requirement's parts are gated by its
  `slice::Detail`; a reference to a node the slice leaves out is its plain
  title, so every link resolves. The canon controller's slice is the golden
  file `tests/fixtures/todo-api.REQ-005.md`; update it with
  `slcr slice REQ-005 tests/fixtures/todo-api.spec.yaml > tests/fixtures/todo-api.REQ-005.md`.

## Slices (`src/slice.rs`)

`slice::members` computes `slice(R)` from section 9 of the design document
by running one-hop GQL queries against a `SpecGraph` until each closure stops
growing. Don't replace them with quantified patterns (`-[:REFINES]->{1,}`):
`slcr-gql` matches those once per path, which is exponential on a DAG with
diamonds. Each included node gets a `Detail` (`Body` for ancestors and what R
refines, `Dependency` for the `dependsOn` closure of R and its refinement
descendants, `Full` for R and those descendants); a node included for several
reasons gets the greatest.

## Diffs (`src/diff/`)

`diff::Diff` is what changed between two vetted revisions of one
specification, as typed edits, from the Decisions of the Notion page
"Stages 1 and 2, diff and edit classification" (which win over its Phase 1
text). The caller pairs the documents; nodes are matched by ID.

- `mod.rs` — the public types. `Edit` (tag `edit`, never
  `#[non_exhaustive]`: callers match it exhaustively) is
  `specificationAdded`/`Removed` (only from `Diff::added`/`removed`),
  `nodeAdded`/`Removed` (a `Node`: own fields only, as the document writes
  them, and a `Place`), `nodeMoved` (its list differs; `from` is in the
  base, `to` in the proposed), `childrenReordered` (one per list in both
  documents, the order of the children in it in both), `fieldChanged` (a
  `FieldChange`, tag `field`, named as the document names it, `$schema`
  and `spec.name` included; an absent side is set or unset), and
  `edgeAdded`/`Removed` (an `Edge`, tag `relation`). Edges, children,
  criteria, and terms are always edits of their own. `Place` (tag `in`) is
  `root`, `glossary`, `children`, `acceptanceCriteria`, or `terms`, with an
  index: in the base for a removal and `from`, in the proposed for an
  addition and `to`. `Warning::SuspectedIdReuse`: a node in both whose
  content fields all changed: its title and each of `body`, `rationale`,
  `definition`, and `aliases` either side gives it (never `modality` or
  `refinement`). A node whose only content field is its title never
  warns, so a rename alone is never reported.
- `flat.rs` — `Flat::of` reads a document into nodes with places, ordered
  lists, and a set of edges, destructuring every node type exhaustively
  (the node fields are `pub(crate)` for it): a new field fails to compile
  until the diff handles it. The ID arrays are sets, exact because vetting
  keeps them in ID order; `aliases` is a list.
- `compute.rs` — the diff, and its fixed order (`key`): the
  specification's edits, then each node's by `NodeId` (sections,
  requirements, criteria, terms), each node's by kind (added or removed,
  moved, fields in the format's order, reorders, edges by relation and
  target). An edit and its inverse share a key, so diffing the other way
  gives the inverse edits in the same order.
- `apply.rs` (tests only) — replays a diff on its base, checking what each
  edit claims of it, and `inverse`. It is the round-trip test's support,
  never public: replay removes and detaches, reorders, then inserts by
  increasing index, as `Diff`'s documentation tells a caller to.
- `generate.rs` and `tests.rs` (tests only) — proptest property tests
  (round trip, format independence, determinism, minimality, inversion)
  over documents built from a tape of choices, so every one vets; pairs
  are a tape with a few choices changed. A fixed seed and 1024 cases keep
  CI reproducible (`PROPTEST_RNG_SEED`, `PROPTEST_CASES` run others), and
  `generated_pairs_hold_every_kind_of_edit` keeps the generator honest.
  Their validators are in `src/diff/.validators.slcr.toml`, run with the
  `cargo-nextest-lib` tool, and left out of the package by `include`.

The worked example of the design is the fixture pair
`tests/fixtures/todo-api.spec.yaml` and `todo-api.proposed.spec.yaml`,
whose diff is the golden `tests/fixtures/todo-api.diff.json` (nine edits),
checked in `tests/library/diff.rs` and against what `slcr diff --format
json` writes in `tests/cli/diff.rs`.

## Satisfaction (`src/satisfaction.rs`)

`satisfaction::evaluate(document, verdicts)` is a pure function from one
specification and its validators' `Verdicts` (each requirement's
`Outcome`s: pass or fail) to an `Evaluation`, following section 6 of the
low-level design page. `check` evaluates each specification with it once
every validator has run.

- Statuses (`Satisfied`, `Unsatisfied`, `Unknown`) follow strong Kleene
  logic: a result is decided only when every resolution of the unknowns
  agrees (so an XOR whose refiners all fail is Unsatisfied). Only
  `refines` edges count, never containment, and each requirement is
  computed once, after its refiners, without recursion.
- A leaf is the AND of its own outcomes; one with none is Unknown and a
  coverage gap, not a finding. AND leaves out MAY refiners, and is
  vacuously Satisfied when every refiner is MAY; `vet` reports that as a
  `VacuousAnd` warning, and satisfaction doesn't repeat it. OR and XOR
  count MAY refiners. A requirement's own outcomes join its refiners'
  result under AND.
- An unsatisfied requirement's `Finding` is as severe as its modality
  (MUST/MUST NOT a violation, SHOULD/SHOULD NOT a warning, MAY
  informational), unless it is `Absorbed`: it refines something and
  everything it refines is satisfied, so it is a warning (a MAY stays
  informational). `Evaluation::passes(deny_warnings)` is the policy;
  unknowns never fail it. Findings serialize with a kebab-case `code`, like
  `vet::Violation`.

## Tools (`src/tools/`)

The project manifest and tool descriptors, from the manifest and descriptor
JSON Schemas on the Notion "Schemas" page and the rules on "SLCR — Tools:
Manifest, Descriptors, and Invocation" (which win over the older
low-level design page). The MVP has exit-code results only, no lockfile,
and no caching.

- `add.rs`, `update.rs`, `install.rs`, `remove.rs`, `list.rs`, `show.rs` —
  the whole of `slcr tools add`, `update`, `install`, `remove`, `list`, and
  `show`;
  `src/cli/tools.rs` (and `src/library.rs`) only build their
  `Environment` (`mod.rs`: filesystem, `DescriptorStore`, `Fetcher`, working
  directory, and the located `Project`) and print the result. Test new behavior there, with the
  shared test `Fixture` (`fixture.rs`), and keep CLI snapshots for what a
  user sees.
- `manifest.rs` — `Project`: a `Layout` and how messages name the
  manifest. `find_from` walks up from a directory; `at` and `in_dir` look
  in one named directory only; `locate` applies `--slcr-dir` and
  `--project-root`; `open` is the library's, absolute paths only. Named
  directories are canonicalized, or fail as `UnusableDirectory` (`Given`,
  `DirectoryProblem`, with a help that suggests the parent of a named
  `SLCR.toml`); a case-only near miss such as `slcr.toml` is an error, so
  macOS and Linux CI agree. Also `Manifest` (typed,
  `deny_unknown_fields`), `ManifestFile`, which edits the TOML document
  in place (`set_tool`, `repin_tool`, `remove_tool`), whether `tools` is
  written as `[tools.*]` headers or as an inline table, and `NewManifest`,
  what `slcr init` writes.
- `descriptor.rs` — `Descriptor::parse` checks the schema's grammar through
  serde, then the `x-vetInvariants` that concern the descriptor alone:
  `validator.schema` compiles as a self-contained draft 2020-12 schema of
  `type = "object"`, and every `{with.<field>}` names a required scalar
  property. Argument templates are parsed into `Segment`s up front.
- `pin.rs` — `blake3:` plus 64 lowercase hex; nothing else parses.
- `source.rs` — `{ url }` or `{ path }` (relative to the SLCR directory,
  and still inside it after following symlinks). `Fetcher` fetches URLs
  with async `reqwest`: HTTPS only, even across redirects, bodies capped
  at 1 MiB. It builds its client on first use, so path sources never load
  the platform's certificate authorities; `trusting_only(pem)` trusts one
  authority instead, checked up front (`InvalidAuthority`).
- `https_server.rs` (tests only) — a local HTTPS server with a throwaway
  certificate authority, and a production `Fetcher` that trusts only it, so
  fetching is tested for real: redirects, statuses, the size cap.
  `tests/library/https.rs` is a smaller one for the library's tests.
- `pinned.rs` — `load` reads the descriptor a manifest entry pins from the
  store, and `version_problem` compares its version with the entry's; each
  failure is a `DescriptorProblem`, whose help names `slcr tools install`
  for a descriptor the store lost or corrupted, and `slcr tools update`
  for one whose pinned bytes are invalid or whose version disagrees with
  the entry's. Nothing here fetches: only `add`, `update`, `install`, and
  `check` may. `install.rs` reuses `version_problem`, so
  `tools install` reports a version mismatch as `vet` does.
- `store.rs` — the content-addressed store at
  `<data dir>/descriptors/blake3/<hex>.toml` (`DescriptorStore::new`), or
  `<dir>/<hex>.toml` for a `dir` a library caller names
  (`DescriptorStore::at`); `install` takes a descriptor's
  text and returns the pin it filed it under, and `load` returns the
  descriptor filed under a pin once its bytes hash to it and it parses,
  naming it in errors by `Pin::abbreviated`, never by its absolute path.
  The data directory is the
  `directories` crate's `ProjectDirs::data_dir()`: `$XDG_DATA_HOME/slcr` on
  Linux (`~/.local/share/slcr` if unset), `~/Library/Application
  Support/slcr` on macOS.

## Projects (`src/project/`)

A project's specifications: the files the manifest's `specs` match, loaded
and indexed by `spec.name`, and its validator files. The rules are the
manifest schema's and those on "SLCR — Tools: Manifest, Descriptors, and
Invocation". Every problem is collected, never just the first, as a
`Problem` (`problem.rs`), whose paths, like `ProjectFile::shown`, are
relative to the working directory.

- `layout.rs` — `Layout`: the SLCR directory (`SLCR.toml`, specs,
  validator files, path-sourced descriptors) and the project root (what
  validators check), both absolute; `Layout::single` makes them one
  directory, which is the default. `validator_dir(file)` maps a validator
  file at `d/.validators.slcr.*` in the SLCR directory to
  `<project root>/d` (the project root itself, never with a trailing
  separator, for one at the top): `{slcr.validator_dir}`, the
  `validator-dir` working directory, and where `nearest` starts.
- `vet.rs` — `vet_project(fs, store, &Project, cwd)` vets a project on disk,
  as `slcr vet` and `check` and `Project::vet` do, and returns
  `VettedProject` (outcomes, plus `Loaded`: layout, specs, validator files,
  descriptors). It never fails; a manifest that can't be loaded is an
  outcome.
- `discover.rs` — `discover` expands each pattern under the SLCR directory:
  `globset` with `literal_separator`, so `*` never crosses a `/` but does
  match a leading dot, and an `ignore` walk that sees hidden files (never
  `.git`) and skips what git ignores: in a git repository, the `.gitignore`
  files of the SLCR directory and its parents up to the repository's root,
  `.git/info/exclude`, and the global excludes; outside one, as for git,
  nothing (`require_git(true)`). Nothing is read from the project root. A
  file matched twice counts once; files are ordered by their path relative
  to the SLCR directory. A pattern that is invalid or matches nothing, a match that is a
  validator file (`.validators.slcr.*`) or has no specification format's
  extension, and an unreadable directory are each a `Problem`. The same
  walk, whatever the patterns, finds every validator file; a second one in
  a directory is a `DuplicateValidatorFile` problem, and both are still
  vetted.
- `mod.rs` — `ProjectFile`: a discovered file's paths relative to the SLCR
  directory and to the working directory (shown), and absolute; `load_spec` reads a specification unvetted through
  `FileSystem::load_file_at`, so errors name the shown path.
- `index.rs` — `SpecIndex` borrows loaded specifications by name; a second
  file with a name already taken is a `DuplicateSpecName` problem naming
  both. `resolve` turns a `QualifiedRequirementId` into its specification
  and requirement, or fails with `UnresolvedRequirement` (`UnknownSpec`,
  whose help lists the names, or `UnknownRequirement`). `Resolved::criterion`
  resolves a validator's `AC-<n>` among the requirement's own acceptance
  criteria, or fails with `UnknownCriterion`, whose help lists them and names
  the requirement that does contain it, if one does.
- `qualified.rs` — `QualifiedRequirementId`, such as `todo-api/REQ-002`: a
  `SpecName`, `/`, and a `RequirementId`, the validator schema's pattern.
  The qualifier is the name, never a path.

## Validators (`src/validators/`)

Validator files, from the validator file JSON Schema on the Notion
"Schemas" page and the rules on "SLCR — Tools: Manifest, Descriptors, and
Invocation". Validators are anonymous: a finding names one by its position
in the file's `validator` array, from 1.

- `file.rs` — `ValidatorFile::load` reads `.validators.slcr.<ext>` in the
  format its extension names, through `Format::parse`, so a schema error is
  labeled where it is. `Validator` reuses `QualifiedRequirementId`,
  `CriterionId`, and `ToolKey`; `with` is a JSON object, never null and
  never holding a TOML date, and an omitted one is checked as `{}`.
  `is_identical` compares canonical validators: key order is irrelevant,
  and an omitted `with` equals `{}`.
- `locate.rs` — after a file parses, it is read again into a shape that
  keeps only locations (`toml::Spanned` for TOML, `serde_saphyr::Spanned`
  for YAML and for JSON, which YAML 1.2 reads), so findings can label the
  field at fault, cut to its first line. A file it can't map gets no labels.
- `vet.rs` — `vet` checks the schema's `x-vetInvariants` against a
  `Context` (the `SpecIndex`, the manifest, and each loaded descriptor's
  compiled schema): the requirement resolves, the criterion is the
  requirement's own, the tool is declared, `with` satisfies the tool's
  validator schema (one finding per schema error, with its JSON Pointer),
  and no validator repeats an earlier one. A check that depends on one that
  failed is skipped, as is an unknown specification when some
  specification couldn't be loaded.
- `problem.rs` — `Problem` reuses `UnresolvedRequirement`,
  `UnknownCriterion`, and `NotDeclared`, each serializing with its own
  `code`; `Finding` adds the validator's position and its label.

## Running validators (`src/run/`)

Running one validator, by the rules of "SLCR — Tools: Manifest,
Descriptors, and Invocation". `check` runs many at once
(`src/check/schedule.rs`).

- `mod.rs` — `Invocation::new(Target)` resolves everything up front (the
  descriptor, the entry's `with`, the absolute project root and the
  directory the validator file checks, from `Layout::validator_dir`, the
  qualified requirement, and the caller's `PATH`, if any), or fails with a
  `SpawnFailure`, which is an error, never a red result. The program is
  found on the descriptor's `env.PATH`, else the caller's `PATH`, else
  slcr's own; the child inherits the caller's `PATH` unless the
  descriptor's `env.PATH` overrides it.
- `template.rs` — each argv template is exactly one argument: `{with.*}`
  takes a scalar (strings verbatim, numbers and booleans as JSON spells
  them); a missing or non-scalar field is a `SpawnFailure`. No shell, ever.
- `cwd.rs` — `project` (the project root), `validator-dir` (the directory
  the validator file checks, under the project root), or `nearest`: that
  directory or its closest ancestor, no higher than the project root, with
  an entry of that name. None of these is in the SLCR directory unless it
  is the project root.
- `program.rs` — slcr finds the program itself, never through `Command`'s
  platform-specific search: an executable regular file (following
  symlinks) in an absolute entry of the PATH the child will see, so the
  descriptor's `env.PATH` counts. Empty and relative entries and the
  current directory are never searched.
- `process.rs` — `Invocation::run` is async (tokio `process` and `time`)
  and `Send`, so `check` can run many as tasks. Stdin is null; stdout and
  stderr are read concurrently, keeping the last 64 KiB of each
  (`Captured`). An exit code in `results.pass` is green; anything else,
  a signal, or a timeout is red. On Unix the child leads its own process
  group, which a timeout, or dropping the run before the child is
  reaped, kills through `rustix` (std can't signal a group, and
  `unsafe_code` is forbidden). That group is outside the terminal's
  foreground group, so the caller must handle Ctrl-C by dropping its runs.
  A run spawned as a task is only dropped when its runtime next polls it,
  so `run_in(&Groups)` registers its group in `Groups` until its leader is
  reaped, and dropping the `GroupsGuard` that `run_all` owns kills every
  group still registered, synchronously (Unix only; elsewhere tokio's
  `kill_on_drop` kills the direct child when the task is dropped).
  Output still open 2 s after the child exits is cut off, not waited for.

## Checking (`src/check/`)

The public `check` module: `Report` (`report.rs`), `Options`, and
`ValidatorStatus` (`status.rs`, whose `Display` is the status line), and the
crate-private pipeline `slcr check` and `Project::check` share.

- `flow.rs` — `check(env, &Options, interrupt, &mut impl Observer)`: install
  (if asked), vet, plan, `run_all`, evaluate, report. It writes nothing; the
  `Observer` sees each stage, and `reported` gets the JSON `Document` last.
  Its result is the verdict (`InstallFailed`, `NotVetted`, `Interrupted`,
  `CheckFailed`) or an observer's error.
- `schedule.rs` — `Plan` (the `Layout`, validator files, descriptors, and
  `PATH`) and `run_all`: `-j` at a time, statuses in report order, the
  interrupt, and the `GroupsGuard`.
- `verdict.rs` — verdicts, evaluation, the `Tally`, and the errors.
- `json.rs` — the `--format json` document; the library reads it back into
  `Report` through `serde_json` values.

## Queries (`src/query/`)

`slcr-gql` (the workspace crate in `crates/gql`, see Workspace) parses and
runs queries against any `GraphStore`. Its `PROFILE.md` specifies the query
language and the graph a specification maps to.

- `materialize.rs` — loads a vetted `SlcrRequirementsDocument` into a
  `GraphStoreMut`, following that mapping. `slcr_gql::load_spec` implements
  the same mapping from JSON alone; the tests hold the two to the same graph,
  element for element and **in the same insertion order** (rows without
  `ORDER BY` come back in insertion order). Change both together, or the tests
  fail.
- `mod.rs` — `SpecGraph`: a document materialized into an in-memory
  `PetgraphStore`, which runs parsed queries and resolves results into
  `Cell`s (`cell.rs`) that name nodes by SLCR ID. `query_until` runs one
  against a deadline.
- `deadline.rs` — `Bounded`, a store that fails every read once its
  deadline has passed. The in-memory store never yields, so an executor's
  timeout can't interrupt a query; failing its reads stops the engine where
  it is, since matching reads the store at every step.
- `error.rs` — `InvalidQuery`, the miette diagnostic for any query error.

## Filesystem (`src/fs/`)

`FileSystem` wraps XDG project dirs and does all serde I/O, dispatching on
`File::extension()` to TOML / JSON / YAML (`serde-saphyr`). `Format::parse`
reads YAML as the JSON data model the schemas describe (`no_schema` and
`strict_booleans`): an unquoted scalar YAML would type as a number or a
boolean fails where a string is expected, as it does in TOML and JSON.
A file that can't be read fails with a `ReadError` naming its path; one that
can't be deserialized
fails with a `ParseError` that labels the problem in the file's source when the
deserializer reports a location; `load_file_at` reads a file from one path,
such as an absolute one, while errors name it by the `File`'s own path, and
`create_file_at` and `ensure_vacant_at` do the same for creating one.
`FileSystem::new` reads the platform's directories from the environment;
`FileSystem::detached`, the library's, has none and never reads it (its
`data_dir` panics; nothing in the library calls it).
Generated text goes through
`replace_file`, which writes atomically via a temporary file and never
creates a directory. Implement `File` for
files at dynamic paths, or `StaticFile` for fixed-name files under a
`DirectoryType` (whose parent dir is created on demand).

# Testing

Three layers, all run by `cargo make test` (the doc examples are run by
`cargo make test-doc`):

- **Unit tests**, inline in `#[cfg(test)]` modules, test the library directly:
  exact strings, error types via `downcast_ref`, and `figment::Jail` for
  anything that touches the working directory.
  `Terminal::captured(stdout_is_terminal)` is a `Terminal` writing to
  buffers whose stdout is, or isn't, a terminal: the seam for what a
  terminal is given, which the CLI suite, always piped, can't see
  (`src/cli/escaped.rs` runs every document-writing command through it).
- **CLI end-to-end snapshot tests**, in `tests/cli/`, run the real binary and
  snapshot what a user sees with [`insta`](https://insta.rs) and `insta-cmd`.
  They live outside `src/` because only integration tests get the built
  binary (`env!("CARGO_BIN_EXE_slcr")`).
- **Library tests**, in `tests/library/`, use the public API alone, so they
  break when something a program embedding SLCR relies on stops being
  exported. Where the CLI's output defines the answer, they run the real
  binary on the same files and compare bytes. Their validators are in
  `tests/library/.validators.slcr.toml`, with target `library`.
  `main.rs` holds documents, vetting in memory, rendering, slicing,
  querying, and manifests; `diff.rs` the diff of two specifications,
  compared with `slcr diff --format json`, named `diff::<test>`;
  `projects.rs` holds projects on disk kept apart from their
  code (`app` the SLCR directory, `repo` the project root, a workspace
  store `slcr` run there shares), named `projects::<test>` in validators;
  `https.rs` is a local HTTPS server whose authority `Fetcher::trusting_only`
  trusts. `slcr` itself can only be made to trust it through
  `SSL_CERT_FILE`, which its verifier honors on Linux alone, so the test
  that compares tool management with the CLI over HTTPS (AC-256) checks
  the library against bytes it builds itself everywhere, and against the
  CLI on Linux. Their runtimes enable tokio's I/O and time drivers, which
  checks need.
  `schemas.rs` is compiled only with the `schemars` feature, so `cargo make
  test-schemars` runs it, and its validators run through
  `cargo-insta-features`, named `schemas::<test>`. It validates the
  schemas against the documents the CLI's own snapshot tests hold (it reads
  `tests/cli/snapshots`) and against what the library and `slcr` write
  for every kind of finding, problem, and outcome, rejects each corruption
  of them, holds each string's pattern to its parser, and snapshots every
  root schema. Review a changed schema snapshot as any other.

## CLI snapshot tests (`tests/cli/`)

`tests/cli/main.rs` is the harness; each subcommand has its own module
(`init.rs`, `render.rs`, `vet.rs`, `check.rs`, `query.rs`, `slice.rs`, `diff.rs`, `tools.rs`, `version.rs`), and
`global.rs` covers top-level behavior. Snapshots are in `tests/cli/snapshots/`, named
`cli__<module>__<name>.snap`, and are committed.

- **Isolation.** Every test makes a `Workspace` (a temp dir), writes its inputs
  with `workspace.file(..)`, and runs `workspace.slcr(&[..])` (or `slcr_in` for
  a subdirectory). Pass paths relative to the workspace so output is the same on
  every run. `slcr()` removes `LOG_LEVEL`, `CLICOLOR`, `CLICOLOR_FORCE`, and
  `NO_COLOR` so the developer's or CI's environment can't leak in; add to
  `AMBIENT` in `main.rs` if a new variable changes output. It also points
  `XDG_DATA_HOME` (read on Linux) and `HOME` (read on macOS) into the
  workspace, so `slcr`'s data directory, and with it the descriptor store,
  is the workspace's `DATA_DIR`, never the real one; `workspace.install(..)`
  files a descriptor there, at `stored(..)`, as `slcr tools add` would. insta-cmd records every
  variable a command sets in the snapshot's header, so `main.rs` wraps
  `assert_cmd_snapshot!` to redact those two (headers only, never output);
  use the wrapper, not `insta_cmd`'s. Don't `env_clear()`:
  coverage collection relies on inherited variables.
- **What to snapshot.** `assert_cmd_snapshot!(command)` records the exit code,
  stdout, and stderr. Assert side effects too: `workspace.files()` for what was
  written, `assert_eq!` against a fixture when one exists (e.g. rendered
  Markdown against `tests/fixtures/todo-api.md`), or `assert_snapshot!(name,
  contents)` for generated files that have no fixture (e.g. `init`'s output).
- **Naming.** A test with one snapshot takes its name from the test function. A
  test with several passes explicit, short names (`"refused"`, `"forced"`,
  `"json_file"`), never names derived from file names.
- **Coverage.** Each subcommand gets a `--help` snapshot, a snapshot for every
  argument and flag of its own, and one for each distinct error path, including
  clap usage errors (exit code 2). Global flags (`--log-level`, its `LOG_LEVEL`
  variable, `--enable-colors`) behave the same for every subcommand, so they're
  covered once, in `global.rs`; don't repeat them per subcommand.
  `check.rs`'s validators run `sh`, a bare name found on PATH, never a
  path, so they run on any Unix, as does its Ctrl-C test.
- **Nondeterminism.** Redact anything that changes between runs with an
  `insta::Settings` filter scoped to the test (see `without_timestamps` in
  `global.rs` and the `[VERSION]` redaction in `version.rs`). Never redact an
  absolute or temp path: one in output is a bug to fix in the code. The suite
  caught `render` leaking `tempfile`'s random temp-file path into an error this
  way.

### Workflow

- Install the reviewer once: `cargo install --locked cargo-insta`.
- When output changes, `cargo make test` fails and writes `*.snap.new` files
  beside the snapshots (they're git-ignored). Review them with `cargo insta
  review`, or inspect `cargo insta pending-snapshots` and run `cargo insta
  accept`. Never hand-edit a `.snap` file.
- A test that takes several snapshots stops at the first mismatch; run
  `INSTA_FORCE_PASS=1 cargo test --test cli` to collect every pending snapshot in
  one pass, then review.
- After renaming or deleting a test, run `cargo insta test
  --unreferenced=reject` to fail on orphaned snapshots, then delete them.
- In CI, insta sees the `CI` variable: it never writes snapshots, and any
  mismatch or missing snapshot fails the run. A snapshot must be committed
  before CI can pass.

# Self-hosting

The repository is itself an SLCR project: `SPEC.slcr.toml` (spec `slcr`,
created with `slcr init`) holds the CLI's own requirements, and `SLCR.toml`
lists it and declares the tools its validators use. `slcr check` from the
repository root runs them, and needs `cargo-insta` and `cargo-nextest`
installed (`cargo install --locked cargo-insta cargo-nextest`), and `git`,
which tells it what the tests are built from.

- `tools/prebuilt-test.sh` — every descriptor below runs its validator
  through it (`sh {slcr.project_root}/tools/prebuilt-test.sh insta|nextest
  ARGS`), so that only one validator ever builds: `slcr check` runs
  validators at once, and every cargo that builds the CLI tests replaces
  `target/debug/slcr`, even with nothing to rebuild, so a test spawning
  it at that moment failed to find it. It runs the test against one
  shared build of the root package's tests and binary, with `--features
  schemars` (its `features`), whose state it keeps in
  `target/debug/prebuilt-tests/`. Its inputs are the files `git ls-files
  --cached --others --exclude-standard` lists that exist. When the build
  is out of date (another checkout made it, its inputs gained or lost a
  file or one is newer than its stamp, or `target/debug/slcr` isn't the
  build's own, as after `cargo run`), one validator rebuilds it
  (`cargo nextest list`, then `cargo metadata`, both `--locked`) holding
  the lock on `target/debug/prebuilt-tests/lock`, while the others retry
  every 500 ms (up to `PREBUILT_TESTS_PATIENCE` seconds, 900 by default,
  then fail); no test runs until it is done. A
  failed build fails every validator, with its log, until a file
  changes. `cargo clean` resets it. Changing a file while `slcr check`
  runs rebuilds mid-check, which can fail a test running then. It tests
  the root package alone, so a validator whose nearest `Cargo.toml` is
  another package's (one under `crates/gql`) is red, and it clears every
  inherited `INSTA_*` variable, such as `INSTA_FORCE_PASS`, first.
- `tools/build-lock.rs` — the lock: one std-only source file that
  `prebuilt-test.sh` compiles with plain `rustc` (never cargo, which
  would replace `target/debug/slcr`) into
  `target/debug/prebuilt-tests/build-lock-CRC-SIZE`, named by the
  source's `cksum`, so a helper is reused only for the same source;
  helpers for older sources stay until `cargo clean`. `build-lock FILE PROGRAM ARGS` takes std's
  `File::try_lock` (flock(2)) without waiting, exits 75 if it is held,
  and otherwise runs PROGRAM with the locked file as its stdin, so the
  lock lasts until every process the build started has exited, and the
  kernel releases it if they are killed. Cargo doesn't build it and the
  package doesn't include it; `cargo make check-format` doesn't cover
  it, so run `rustfmt --edition 2024 --check tools/build-lock.rs` after
  editing it.
- `tools/prebuilt-nextest.sh` — what cargo-insta runs in place of `cargo
  nextest` (`INSTA_CARGO_NEXTEST_BIN`): `cargo nextest run` with
  `--binaries-metadata` and `--cargo-metadata`, so it never builds.
  Nextest rejects build options then, so `--test NAME` becomes the filter
  `kind(test) & binary(=NAME)` (red unless NAME is letters, digits, `_`,
  and `-`), `--lib` becomes `kind(lib)`, and
  `--features` is dropped once each feature is checked to be one the
  shared build has (red otherwise). A test that needs a new feature means
  adding it to `prebuilt-test.sh`'s `features`.
- `tools/cargo-insta-features.toml` — `cargo-insta` with a required
  `features`, for a test that exists only with a Cargo feature on, such as
  the library's schema tests (`schemars`). A descriptor can pass an
  argument only if every validator gives it (a `{with.<field>}` names a
  required property), so the feature-less `cargo-insta` stays as it was
  and this is its variant. Its `features` no longer chooses a build, as
  every validator shares one, but still states what the test needs, and
  is red if the build lacks it. Keep the two in step, and re-pin it with
  `slcr tools update cargo-insta-features`.
- `tools/cargo-nextest-lib.toml` — runs one unit test of the library
  (`nextest run --lib -- --exact <test>` through `prebuilt-test.sh`), for
  a criterion only a test inside the crate can prove, such as the diff's
  properties, which replay a diff through code that isn't public. Re-pin
  it with `slcr tools update cargo-nextest-lib` after editing it.
- `tools/cargo-insta.toml` — a descriptor that runs one test of an
  integration test target with `cargo insta test --check` under nextest
  (through `prebuilt-test.sh`): green when the test passes and its
  snapshots match. It never writes a snapshot, and a test name that
  matches nothing is red. After editing it, re-pin it with `slcr tools
  update cargo-insta`.
- The spec's "Commands" section has one requirement per subcommand
  (`tools` has one per `tools` subcommand, refining it); each behavior is a
  requirement nested under and refining it, so a subcommand is satisfied
  exactly when all its behaviors are. "Global behavior" covers top-level
  help and the global flags. Shared rules are stated once and linked with
  `dependsOn` (e.g. `render` reporting findings depends on `vet`'s REQ-012).
- Validator files sit beside the tests they run: the CLI snapshot suite's
  are in `tests/cli/.validators.slcr.toml`, grouped by subcommand, each
  proving one acceptance criterion by naming its test by its path in the
  `cli` target (`version::version_prints_the_package_version`). Every CLI
  test proves at least one criterion. The spec's "Library" section is
  proven the same way by `tests/library/.validators.slcr.toml`, in the
  `library` target (`projects::checks_never_install`), and, where only a
  unit test can prove a criterion, by a validator file beside it in `src`
  (`src/diff/.validators.slcr.toml`, tool `cargo-nextest-lib`). Renaming a
  test means updating its validator, or `slcr check` fails.
- When CLI behavior changes, change its requirement or criterion, its test,
  and its validator together; a new CLI test gets a validator for the
  criterion it proves, adding a criterion if none fits. IDs are never
  renumbered or reused: take the next free one (`slcr query "MATCH (n)
  WHERE n.id STARTS WITH 'REQ-' RETURN n.id ORDER BY n.id DESC LIMIT 1"`),
  and keep Glossary terms, and the IDs in every `refines`, `dependsOn`, and
  `usesTerm`, in ID order (`vet` fails otherwise). Requirement bodies must
  state their modality keyword, since CI denies warnings.
- `SPEC.md` is `SPEC.slcr.toml` rendered, and is committed. After changing
  the spec, or the renderer's output, run `cargo run -- render` and commit
  `SPEC.md` with it.
- CI's `Specification` job (in `on-push.yml` and `on-merge.yml`, gating
  "⚡ PR Ready") runs `cargo make render-expect-no-diff` (`slcr render
  --expect-no-diff`) and `cargo make self-check` (`slcr check
  --deny-warnings`), both with the checked-out `slcr`.
- `.githooks/pre-commit` runs `slcr render --expect-no-diff` on the staged
  `SPEC.slcr.toml` and `SPEC.md` when a commit changes either, so a
  re-rendered `SPEC.md` that isn't staged is refused too. Enable it once
  per clone with `cargo make install-hooks` (`git config core.hooksPath
  .githooks`).
