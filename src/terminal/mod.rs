//! Everything `slcr` writes for people, and everything it writes to stdout.
//!
//! Text from a file can hold control characters, bidirectional formatting
//! characters, and invisible characters that break or hide text, which a
//! terminal acts on or a reader is misled by, so `Terminal` escapes them
//! (`escape`) at the boundary, whatever the command:
//!
//! - What is written for a person to read is always escaped, wherever it
//!   goes. [Terminal::write_stdout_line] writes one line, so a line break
//!   or tab in it is escaped too: a path with a line break in its name
//!   can't forge a second status line. [Terminal::write_stdout] writes a
//!   block of lines laid out by slcr, keeping its line breaks and tabs, so
//!   the values in it must be escaped on one line already (`OneLine`).
//! - A diagnostic's every part is escaped on one line ([Escaped]), but the
//!   source it quotes, whose line breaks are its own.
//! - A document, such as TSV, Markdown, or HTML, written with
//!   [Terminal::write_document], is written exactly as it is when stdout is
//!   not a terminal, so that pipes, redirects, and golden files get its
//!   bytes, and escaped as a block when it is, since a person reads it
//!   there. JSON, written with [Terminal::write_json], is escaped there
//!   with JSON's own escapes, so it is still JSON with the same value.
//! - Log lines, which go to stderr, escape each field on one line too
//!   (`logging`).
//!
//! `slcr`'s own colors are added after escaping, and so are kept.

use std::fmt;

use logging::setup_logger;
use miette::{
    Diagnostic, GraphicalReportHandler, GraphicalTheme, IntoDiagnostic, ReportHandler, Result,
};

use crate::Cli;

use dest::TermDestination;
use diagnostic::Escaped;
pub(crate) use escape::{OneLine, escape};
use escape::{for_terminal, json_for_terminal, one_line};

mod dest;
mod diagnostic;
mod escape;
mod logging;

pub struct Terminal {
    stdout: TermDestination,
    stderr: TermDestination,
}

impl Terminal {
    pub fn new(cli: &Cli) -> Self {
        // Check to see whether we should color the
        // terminal output.
        let stdout = TermDestination::stdout(cli);
        let stderr = TermDestination::stderr(cli);
        // Logs go to stderr, so they follow stderr's color preference.
        setup_logger(*cli.log_level(), stderr.allow_color());

        Self { stdout, stderr }
    }

    /// Sets the global error handler for Miette. This should be called
    /// close to `main`.
    ///
    /// Errors always render through miette's graphical handler (message,
    /// labeled source snippet, help), escaped as every diagnostic is. Only
    /// its theme follows the user's color preference for stderr: colored
    /// when allowed, plain Unicode otherwise. (miette's
    /// `DebugReportHandler` is not a "plain" mode — it prints the raw
    /// `Diagnostic { .. }` struct plus a note to enable the `fancy`
    /// feature, which this crate already enables.)
    pub fn set_error_hook(&self) -> Result<()> {
        let allow_color = self.stderr.allow_color();
        // Set the hook and coerce the `InstallError` into an `ErrorReport`
        miette::set_hook(Box::new(move |_| {
            Box::new(EscapingHandler(report_handler(allow_color)))
        }))?;

        Ok(())
    }

    /// Write a diagnostic to stderr, rendered as the error hook renders
    /// errors, followed by a blank line.
    pub fn write_diagnostic(&self, diagnostic: &dyn Diagnostic) -> Result<()> {
        self.write_diagnostic_with(diagnostic, "")
    }

    /// Write a diagnostic to stderr as [Terminal::write_diagnostic] does,
    /// with `details`, lines of text escaped as stdout's are, right under
    /// it.
    pub fn write_diagnostic_with(&self, diagnostic: &dyn Diagnostic, details: &str) -> Result<()> {
        let rendered = render(diagnostic, report_handler(self.stderr.allow_color()))?;
        let term = &self.stderr;
        term.write_line(rendered.trim_end()).into_diagnostic()?;
        term.write_str(&for_terminal(details)).into_diagnostic()?;
        term.write_line("").into_diagnostic()
    }

    /// Write `text`, a block of lines for a person to read that slcr laid
    /// out, to stdout, adding no newline. Every character a terminal could
    /// act on is escaped, but line breaks and tabs, which are the block's
    /// own: a value from a file in it must already be escaped on one line,
    /// as `OneLine` writes it.
    pub fn write_stdout(&self, text: &str) -> Result<()> {
        self.stdout.write_str(&for_terminal(text)).into_diagnostic()
    }

    /// Write `line`, one line for a person to read, and a newline to
    /// stdout. Every character a terminal could act on is escaped, line
    /// breaks and tabs included, so whatever it holds stays on one line.
    pub fn write_stdout_line(&self, line: &str) -> Result<()> {
        self.stdout.write_line(&one_line(line)).into_diagnostic()
    }

    /// Write `document`, such as TSV, Markdown, or HTML, to stdout, adding
    /// no newline: exactly as it is, unless stdout is a terminal, where it
    /// is escaped as [Terminal::write_stdout] escapes a block.
    pub fn write_document(&self, document: &str) -> Result<()> {
        let document = if self.stdout.is_terminal() {
            for_terminal(document)
        } else {
            document.into()
        };
        self.stdout.write_str(&document).into_diagnostic()
    }

    /// Write `document`, JSON as `serde_json` writes it, to stdout, adding
    /// no newline: exactly as it is, unless stdout is a terminal, where
    /// each character a terminal could act on is written as JSON's own
    /// escape, so that it is still JSON, with the same value.
    pub fn write_json(&self, document: &str) -> Result<()> {
        let document = if self.stdout.is_terminal() {
            json_for_terminal(document)
        } else {
            document.into()
        };
        self.stdout.write_str(&document).into_diagnostic()
    }

    /// Write `document` and a newline to stdout, as [Terminal::write_json]
    /// writes it.
    pub fn write_json_line(&self, document: &str) -> Result<()> {
        self.write_json(document)?;
        self.stdout.write_str("\n").into_diagnostic()
    }

    /// Whether stdout may emit color, honoring the global `--enable-colors` flag.
    pub fn stdout_allows_color(&self) -> bool {
        self.stdout.allow_color()
    }

    pub fn print_version(&self, version: &'static str) -> Result<()> {
        self.write_stdout_line(&format!("v{version}"))
    }
}

/// miette's handler, rendering each diagnostic [Escaped].
struct EscapingHandler(GraphicalReportHandler);

impl ReportHandler for EscapingHandler {
    fn debug(&self, diagnostic: &dyn Diagnostic, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // `{:#?}` asks for the diagnostic's own `Debug`, as miette's own
        // handler gives it.
        if f.alternate() {
            return fmt::Debug::fmt(diagnostic, f);
        }
        self.0.render_report(f, &Escaped::new(diagnostic))
    }
}

/// The handler that renders diagnostics: miette's graphical handler, with a
/// colored theme when color is allowed and a plain Unicode one otherwise.
fn report_handler(allow_color: bool) -> GraphicalReportHandler {
    // TODO: Add brand colors to the colored theme.
    let theme = if allow_color {
        GraphicalTheme::unicode()
    } else {
        GraphicalTheme::unicode_nocolor()
    };
    GraphicalReportHandler::new_themed(theme)
}

/// Render `diagnostic`, [Escaped], with `handler`.
fn render(diagnostic: &dyn Diagnostic, handler: GraphicalReportHandler) -> Result<String> {
    let mut rendered = String::new();
    handler
        .render_report(&mut rendered, &Escaped::new(diagnostic))
        .into_diagnostic()?;
    Ok(rendered)
}

/// Render `diagnostic` as plain text at a fixed width, as tests expect it.
#[cfg(test)]
pub(crate) fn render_plain(diagnostic: &dyn Diagnostic) -> String {
    render(diagnostic, report_handler(false).with_width(80)).unwrap()
}

/// What a [Terminal] made by [Terminal::captured] wrote.
#[cfg(test)]
pub(crate) struct Captured {
    stdout: std::sync::Arc<std::sync::Mutex<String>>,
    stderr: std::sync::Arc<std::sync::Mutex<String>>,
}

#[cfg(test)]
impl Captured {
    /// Everything written to stdout so far.
    pub(crate) fn stdout(&self) -> String {
        self.stdout.lock().expect("an unpoisoned buffer").clone()
    }

    /// Everything written to stderr so far.
    pub(crate) fn stderr(&self) -> String {
        self.stderr.lock().expect("an unpoisoned buffer").clone()
    }
}

#[cfg(test)]
impl Terminal {
    /// A terminal that writes to buffers, uncolored, whose stdout is a
    /// terminal if `stdout_is_terminal` and stderr is one; and what it
    /// writes. It sets up no logging.
    pub(crate) fn captured(stdout_is_terminal: bool) -> (Self, Captured) {
        let (stdout, stdout_buffer) = TermDestination::captured(stdout_is_terminal);
        let (stderr, stderr_buffer) = TermDestination::captured(true);
        let captured = Captured {
            stdout: stdout_buffer,
            stderr: stderr_buffer,
        };
        (Self { stdout, stderr }, captured)
    }
}

#[cfg(test)]
mod tests {
    use miette::{LabeledSpan, NamedSource, miette};
    use thiserror::Error;

    use super::*;

    #[test]
    fn plain_rendering_has_no_color_codes() {
        let report = miette!(help = "try again", "it broke");
        let rendered = render_plain(report.as_ref());
        assert_eq!(rendered, "  × it broke\n  help: try again\n");
        assert!(!rendered.contains('\u{1b}'));
    }

    #[test]
    fn colored_rendering_uses_color_codes() {
        let report = miette!("it broke");
        let rendered = render(report.as_ref(), report_handler(true)).unwrap();
        assert!(rendered.contains('\u{1b}'), "{rendered:?}");
    }

    /// A diagnostic whose every part holds `hostile` text: its message,
    /// help, URL, label, cause, related diagnostic, and the name and text
    /// of its source.
    #[derive(Debug, Error, Diagnostic)]
    #[error("bad {text}")]
    #[diagnostic(url("https://slcr.dev/{text}"), help("fix {text}"))]
    struct Hostile {
        text: String,
        #[source_code]
        source: NamedSource<String>,
        #[label("here {text}")]
        span: (usize, usize),
        #[related]
        related: Vec<Related>,
        #[source]
        cause: std::io::Error,
    }

    #[derive(Debug, Error, Diagnostic)]
    #[error("related {0}")]
    struct Related(String, #[label("there")] (usize, usize));

    fn hostile(text: &str) -> Hostile {
        let source = format!("line one\nkey = \"{text}\" # after\nline three\n");
        let at = source.find("key").unwrap();
        Hostile {
            text: text.to_owned(),
            source: NamedSource::new(format!("{text}.toml"), source),
            span: (at, "key = \"\"".len() + text.len()),
            related: vec![Related(text.to_owned(), (at + 7, text.len()))],
            cause: std::io::Error::other(format!("cause {text}")),
        }
    }

    /// `diagnostic` as [render_plain] renders it, but never with a link,
    /// which miette writes as an escape of its own where the environment
    /// says the terminal supports them.
    fn without_links(diagnostic: &dyn Diagnostic) -> String {
        let handler = report_handler(false).with_width(80).with_links(false);
        render(diagnostic, handler).unwrap()
    }

    #[test]
    fn diagnostics_never_give_a_terminal_control_characters() {
        let hostile = hostile("\u{1b}[2J\r\u{7}\u{9b}\u{202e}x");
        let rendered = without_links(&hostile);
        assert_eq!(
            rendered,
            r#"  × bad \u{1b}[2J\r\u{7}\u{9b}\u{202e}x
  ╰─▶ cause \u{1b}[2J\r\u{7}\u{9b}\u{202e}x
   ╭─[\u{1b}[2J\r\u{7}\u{9b}\u{202e}x.toml:2:1]
 1 │ line one
 2 │ key = "\u{1b}[2J\r\u{7}\u{9b}\u{202e}x" # after
   · ───────────────────┬───────────────────
   ·                    ╰── here \u{1b}[2J\r\u{7}\u{9b}\u{202e}x
 3 │ line three
   ╰────
  help: fix \u{1b}[2J\r\u{7}\u{9b}\u{202e}x

Error: 
  × related \u{1b}[2J\r\u{7}\u{9b}\u{202e}x
   ╭─[\u{1b}[2J\r\u{7}\u{9b}\u{202e}x.toml:2:8]
 1 │ line one
 2 │ key = "\u{1b}[2J\r\u{7}\u{9b}\u{202e}x" # after
   ·        ───────────────┬───────────────
   ·                       ╰── there
 3 │ line three
   ╰────
"#
        );
        let url = Escaped::new(&hostile).url().unwrap().to_string();
        assert_eq!(url, r"https://slcr.dev/\u{1b}[2J\r\u{7}\u{9b}\u{202e}x");
    }

    #[test]
    fn a_diagnostic_never_breaks_a_line_it_was_given() {
        let forged = "\nforged: ok\t\u{2028}";
        let label = LabeledSpan::at(4..9, format!("label{forged}"));
        let diagnostic = miette!(
            labels = vec![label],
            help = format!("help{forged}"),
            "message{forged}"
        )
        .with_source_code(NamedSource::new(
            format!("name{forged}"),
            "key\nvalue\n".to_owned(),
        ));
        assert_eq!(
            without_links(diagnostic.as_ref()),
            r#"  × message\nforged: ok\t\u{2028}
   ╭─[name\nforged: ok\t\u{2028}:2:1]
 1 │ key
 2 │ value
   · ──┬──
   ·   ╰── label; forged: ok\t\u{2028}
   ╰────
  help: help\nforged: ok\t\u{2028}
"#
        );
    }

    #[test]
    fn a_parser_s_message_is_shown_on_one_line_and_kept_as_it_is() {
        let error = crate::Format::Toml
            .parse::<toml::Value>(
                std::path::Path::new("garbled.toml"),
                "formatVersion = \"1\"\n[spec\nname = \"todo-api\"\n".to_owned(),
            )
            .unwrap_err();
        let message = "invalid table header\nexpected `.`, `]`";
        assert_eq!(error.message(), message);
        let labels: Vec<_> = error.labels().unwrap().collect();
        assert_eq!(labels[0].label(), Some(message));
        assert_eq!(
            without_links(&error),
            r#"  × could not parse garbled.toml as TOML
   ╭─[garbled.toml:2:6]
 1 │ formatVersion = "1"
 2 │ [spec
   ·      ┬
   ·      ╰── invalid table header; expected `.`, `]`
 3 │ name = "todo-api"
   ╰────
"#
        );
    }

    #[test]
    fn escaping_changes_nothing_else() {
        let clean = hostile("clean");
        let mut original = String::new();
        report_handler(false)
            .with_width(80)
            .render_report(&mut original, &clean)
            .unwrap();
        assert_eq!(render_plain(&clean), original);
        let colored = |diagnostic: &dyn Diagnostic| {
            let mut rendered = String::new();
            report_handler(true)
                .render_report(&mut rendered, diagnostic)
                .unwrap();
            rendered
        };
        assert_eq!(colored(&Escaped::new(&clean)), colored(&clean));
        let crlf = LabeledSpan::at(11..14, "label");
        let windows = miette!(labels = vec![crlf], "a b").with_source_code("one\r\n\ttwo\r\nthree");
        let mut original = String::new();
        report_handler(false)
            .with_width(80)
            .render_report(&mut original, windows.as_ref())
            .unwrap();
        assert_eq!(render_plain(windows.as_ref()), original);
    }

    #[test]
    fn documents_are_escaped_only_on_a_terminal() {
        let document = "# Title \u{1b}[2J\u{202e}\n\tbody\n";
        let json = "{\n  \"a\": \"\u{1b}[2J\u{202e}\u{2028}\"\n}";
        let (piped, captured) = Terminal::captured(false);
        piped.write_document(document).unwrap();
        piped.write_json_line(json).unwrap();
        assert_eq!(captured.stdout(), format!("{document}{json}\n"));

        let (terminal, captured) = Terminal::captured(true);
        terminal.write_document(document).unwrap();
        terminal.write_json_line(json).unwrap();
        assert_eq!(
            captured.stdout(),
            "# Title \\u{1b}[2J\\u{202e}\n\tbody\n\
             {\n  \"a\": \"\\u001b[2J\\u202e\\u2028\"\n}\n"
        );
    }

    #[test]
    fn text_for_a_person_is_always_escaped() {
        for is_terminal in [false, true] {
            let (terminal, captured) = Terminal::captured(is_terminal);
            terminal.write_stdout("a\u{1b}[31m\tb\n").unwrap();
            terminal.write_stdout_line("c\r\u{202e}\nd: ok\t").unwrap();
            terminal
                .write_diagnostic_with(miette!("e\u{1b}\nf: ok").as_ref(), "g\u{7}\n")
                .unwrap();
            assert_eq!(
                captured.stdout(),
                "a\\u{1b}[31m\tb\nc\\r\\u{202e}\\nd: ok\\t\n"
            );
            assert_eq!(captured.stderr(), "  × e\\u{1b}\\nf: ok\ng\\u{7}\n\n");
        }
    }
}
