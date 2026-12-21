//! Every command that writes a document to stdout, with a specification
//! whose text holds control and bidirectional formatting characters, with
//! stdout a terminal and not.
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

/// Each command that writes a document, and how its document holds the
/// escape character: as it is, or within a JSON string, where serde
/// escapes it, as JSON requires, but not the right-to-left override.
const COMMANDS: [(&[&str], &str); 7] = [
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
    (
        &[
            "query",
            "--format",
            "json",
            "MATCH (r:Requirement {id: 'REQ-003'}) RETURN r.title, r.body",
            "spec.yaml",
        ],
        r"\u001b",
    ),
    (
        &["diff", "--format", "json", "canon.yaml", "spec.yaml"],
        r"\u001b",
    ),
];

#[test]
fn documents_on_a_terminal_are_escaped() {
    Jail::expect_with(|jail| {
        jail.create_file("spec.yaml", &hostile())?;
        jail.create_file("canon.yaml", TODO_API_YAML)?;
        for (args, _) in COMMANDS {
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
fn documents_not_on_a_terminal_are_exact() {
    Jail::expect_with(|jail| {
        jail.create_file("spec.yaml", &hostile())?;
        jail.create_file("canon.yaml", TODO_API_YAML)?;
        for (args, written) in COMMANDS {
            let stdout = run(args, false).stdout();
            assert!(
                stdout.contains(written) && stdout.contains("an\u{202e} item"),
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
