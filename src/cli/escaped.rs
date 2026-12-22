//! Every command that writes a document to stdout, with a specification,
//! file names, a descriptor, and a validator's output that hold control
//! and bidirectional formatting characters, with stdout a terminal and
//! not.
//!
//! The CLI's snapshot tests run `slcr` with stdout a pipe, so only these
//! tests see what a terminal is given: they run each command with a
//! [Terminal] whose stdout says it is one.

// `figment::Jail`'s closure returns a large `Result`; unavoidable here.
#![allow(clippy::result_large_err)]

use std::path::Path;

use clap::Parser;
use figment::Jail;

use crate::terminal::{Captured, Terminal};
use crate::{Cli, Format};

const TODO_API_YAML: &str = include_str!("../../tests/fixtures/todo-api.spec.yaml");

/// The canon example, with an escape sequence that would clear the screen
/// and a right-to-left override in REQ-003's title, and a carriage return
/// and a bell in its body.
fn hostile() -> String {
    let title = "title: GET reads an item";
    let body = "body: The endpoint MUST accept GET to read an item.";
    assert!(TODO_API_YAML.contains(title) && TODO_API_YAML.contains(body));
    TODO_API_YAML
        .replace(title, r#"title: "GET reads\e[2J an\u202E item""#)
        .replace(
            body,
            r#"body: "The endpoint MUST accept GET\rto read\a an item.""#,
        )
}

/// Run `slcr` with `args`, its stdout a terminal if `is_terminal`, and
/// what it wrote.
fn run(args: &[&str], is_terminal: bool) -> Captured {
    let cli = Cli::parse_from(["slcr"].iter().chain(args));
    let (terminal, captured) = Terminal::captured(is_terminal);
    cli.cmd().clone().unwrap().dispatch(terminal).unwrap();
    captured
}

/// Each command that writes a document that isn't JSON, and how its
/// document holds the escape character.
const TEXT: [(&[&str], &str); 5] = [
    (&["render", "-o", "-", "spec.yaml"], "\u{1b}"),
    (
        &["render", "--format", "html", "-o", "-", "spec.yaml"],
        "\u{1b}",
    ),
    (&["slice", "REQ-003", "spec.yaml"], "\u{1b}"),
    (
        &["slice", "REQ-003", "spec.yaml", "--format", "html"],
        "\u{1b}",
    ),
    (
        &[
            "query",
            "--format",
            "tsv",
            "MATCH (r:Requirement {id: 'REQ-003'}) RETURN r.title, r.body",
            "spec.yaml",
        ],
        "\u{1b}",
    ),
];

/// A specification file whose name holds an escape sequence that would
/// clear the screen and a right-to-left override.
const HOSTILE_FILE: &str = "spec\u{1b}[2J\u{202e}.yaml";

/// A tool descriptor whose path and description hold an escape sequence
/// that would clear the screen, a right-to-left override, and a bell.
const HOSTILE_TOOL: &str = "tools/sh\u{1b}[2J\u{202e}.toml";

/// A descriptor of `sh`, whose script a validator gives.
const SH: &str = r#"formatVersion = "1"
name = "sh"
version = "1.0.0"

[validator.schema]
type = "object"
required = ["script"]
additionalProperties = false
properties.script = { type = "string", description = "Runs\u001B[2J\u202E\u0007." }

[invoke]
argv = ["sh", "-c", "{with.script}"]
cwd = "project"

[results]
pass = [0]
"#;

/// Each command that writes a JSON document, in the project [project]
/// makes: every one holds the escape character, as JSON requires
/// (`\u001b`), and the right-to-left override as it is.
const JSON: [&[&str]; 6] = [
    &[
        "query",
        "--format",
        "json",
        "MATCH (r:Requirement {id: 'REQ-003'}) RETURN r.title, r.body",
        "spec.yaml",
    ],
    &["diff", "--format", "json", "canon.yaml", "spec.yaml"],
    &["vet", "--format", "json", HOSTILE_FILE],
    &["check", "--offline", "--format", "json"],
    &["tools", "list", "--format", "json"],
    &["tools", "show", "sh", "--format", "json"],
];

/// A project in `jail`: [hostile] as `spec.yaml` and as [HOSTILE_FILE],
/// the canon example as `canon.yaml`, the `sh` tool, added from
/// [HOSTILE_TOOL], and a validator of REQ-003 that passes, writing an
/// escape sequence and a right-to-left override. The descriptor store is
/// in `jail` too.
fn project(jail: &mut Jail) -> figment::error::Result<()> {
    let home = jail.directory().to_string_lossy().into_owned();
    jail.set_env("HOME", &home);
    jail.set_env("XDG_DATA_HOME", &home);
    jail.create_file("spec.yaml", &hostile())?;
    jail.create_file(HOSTILE_FILE, &hostile())?;
    jail.create_file("canon.yaml", TODO_API_YAML)?;
    jail.create_file(
        "SLCR.toml",
        "formatVersion = \"1\"\nspecs = [\"spec.yaml\"]\n",
    )?;
    std::fs::create_dir("tools").unwrap();
    jail.create_file(HOSTILE_TOOL, SH)?;
    run(&["tools", "add", HOSTILE_TOOL], false);
    jail.create_file(
        ".validators.slcr.toml",
        r#"formatVersion = "1"

[[validator]]
requirement = "todo-api/REQ-003"
tool = "sh"
with = { script = "printf 'cleared\\033[2J \\342\\200\\256txt.exe\\n'" }
"#,
    )?;
    Ok(())
}

#[test]
fn documents_on_a_terminal_are_escaped() {
    Jail::expect_with(|jail| {
        project(jail)?;
        for (args, _) in TEXT {
            let stdout = run(args, true).stdout();
            assert!(
                !stdout.contains(|c: char| c.is_control() && !matches!(c, '\n' | '\t')),
                "{args:?}: {stdout:?}"
            );
            assert!(!stdout.contains('\u{202e}'), "{args:?}: {stdout:?}");
            assert!(stdout.contains(r"an\u{202e} item"), "{args:?}: {stdout:?}");
        }
        Ok(())
    });
}

#[test]
fn json_on_a_terminal_is_the_same_json() {
    Jail::expect_with(|jail| {
        project(jail)?;
        for args in JSON {
            let piped = run(args, false).stdout();
            let shown = run(args, true).stdout();
            assert!(
                !shown.contains(|c: char| (c.is_control() && c != '\n') || c == '\u{202e}'),
                "{args:?}: {shown:?}"
            );
            assert!(shown.contains(r"\u202e"), "{args:?}: {shown:?}");
            let value = |document: &str| -> serde_json::Value {
                serde_json::from_str(document).unwrap_or_else(|e| panic!("{args:?}: {e}"))
            };
            let (mut piped, mut shown) = (value(&piped), value(&shown));
            if args[0] == "check" {
                // How long the validator took is the one thing that
                // differs between runs.
                for document in [&mut piped, &mut shown] {
                    let run = &mut document["validators"][0];
                    assert!(run["durationMs"].is_u64(), "{run}");
                    run["durationMs"] = 0.into();
                }
            }
            assert_eq!(shown, piped, "{args:?}");
        }
        Ok(())
    });
}

#[test]
fn documents_not_on_a_terminal_are_exact() {
    Jail::expect_with(|jail| {
        project(jail)?;
        for (args, written) in TEXT {
            let stdout = run(args, false).stdout();
            assert!(
                stdout.contains(written) && stdout.contains("an\u{202e} item"),
                "{args:?}: {stdout:?}"
            );
        }
        for args in JSON {
            let stdout = run(args, false).stdout();
            assert!(
                stdout.contains(r"\u001b") && stdout.contains('\u{202e}'),
                "{args:?}: {stdout:?}"
            );
        }
        // Exactly what the library renders.
        let document = Format::Yaml
            .parse(Path::new("spec.yaml"), hostile())
            .unwrap();
        assert_eq!(
            run(&["render", "-o", "-", "spec.yaml"], false).stdout(),
            crate::render(&document)
        );
        Ok(())
    });
}
