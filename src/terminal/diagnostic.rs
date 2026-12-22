//! Diagnostics, escaped before miette renders them.
//!
//! miette writes a diagnostic's text as it is: its message, help, labels,
//! the source it quotes, and the source's name, all of which can hold text
//! from a file. It only turns tabs in a snippet into spaces, and drops a
//! carriage return before a line break. Escaping what it renders would
//! escape its own colors too, so [Escaped] escapes a diagnostic's parts
//! instead, before it is rendered: it is a copy of the diagnostic with
//! its message, help, code, URL, labels, causes, related diagnostics, and
//! the source's name each escaped on one line ([one_line]), so that a line
//! break from a file in them can't forge a line, except that a label's
//! lines are joined with `; ` ([label_text]), and the source it quotes
//! escaped keeping its own line breaks and tabs, with its labels moved to
//! where their text is in the escaped source. A diagnostic with nothing to
//! escape renders exactly as it did.

use std::fmt::{self, Display};

use miette::{Diagnostic, LabeledSpan, NamedSource, Severity, SourceCode, SourceSpan};

use super::escape::{Offsets, escape_source, one_line};

/// A copy of a diagnostic, with everything miette would write of it
/// escaped.
#[derive(Debug)]
pub(crate) struct Escaped {
    message: String,
    severity: Option<Severity>,
    code: Option<String>,
    help: Option<String>,
    url: Option<String>,
    source: Option<Source>,
    labels: Vec<LabeledSpan>,
    related: Vec<Escaped>,
    cause: Option<Cause>,
}

/// What caused a diagnostic, kept as the kind of error it was, since
/// miette renders a diagnostic cause and an error cause differently.
#[derive(Debug)]
enum Cause {
    Diagnostic(Box<Escaped>),
    Error(Plain),
}

/// An error that is not a diagnostic: its message, and its cause.
#[derive(Debug)]
struct Plain {
    message: String,
    source: Option<Box<Plain>>,
}

/// A diagnostic's source, escaped, and how its offsets moved.
#[derive(Debug)]
struct Source {
    code: Code,
    offsets: Offsets,
}

/// The escaped source as miette reads it, under its escaped name if it
/// has one.
#[derive(Debug)]
enum Code {
    Named(NamedSource<String>),
    Anonymous(String),
}

impl Escaped {
    /// `diagnostic`, escaped. Its labels point into its own source, or, if
    /// it has none, into `inherited`, the source of the diagnostic it is
    /// related to or caused, as miette reads them.
    pub(crate) fn new(diagnostic: &dyn Diagnostic) -> Self {
        Self::within(diagnostic, None)
    }

    fn within(diagnostic: &dyn Diagnostic, inherited: Option<&Source>) -> Self {
        let source = diagnostic.source_code().and_then(Source::read);
        let labeled = source.as_ref().or(inherited);
        let labels = match (diagnostic.labels(), labeled) {
            (Some(labels), Some(labeled)) => labels.map(|label| labeled.label(&label)).collect(),
            _ => Vec::new(),
        };
        let related = diagnostic
            .related()
            .into_iter()
            .flatten()
            .map(|related| Self::within(related, labeled))
            .collect();
        let cause = match (diagnostic.diagnostic_source(), diagnostic.source()) {
            (Some(cause), _) => Some(Cause::Diagnostic(Box::new(Self::within(cause, labeled)))),
            (None, Some(cause)) => Some(Cause::Error(Plain::new(cause))),
            (None, None) => None,
        };
        Self {
            message: escaped(&diagnostic),
            severity: diagnostic.severity(),
            code: diagnostic.code().map(|code| escaped(&code)),
            help: diagnostic.help().map(|help| escaped(&help)),
            url: diagnostic.url().map(|url| escaped(&url)),
            source,
            labels,
            related,
            cause,
        }
    }
}

impl Plain {
    fn new(error: &(dyn std::error::Error + 'static)) -> Self {
        Self {
            message: escaped(error),
            source: error.source().map(|source| Box::new(Self::new(source))),
        }
    }
}

impl Source {
    /// The whole of `code`, escaped, or none if it can't be read whole.
    fn read(code: &dyn SourceCode) -> Option<Self> {
        // No line after the start is too many, so this reads to the end.
        let contents = code
            .read_span(&SourceSpan::from(0..0), 0, usize::MAX)
            .ok()?;
        if contents.span().offset() != 0 {
            return None;
        }
        // Every source slcr reads is text, so offsets into it are never
        // within a character a lossy reading would replace.
        let text = std::str::from_utf8(contents.data()).ok()?;
        let (text, offsets) = escape_source(text);
        let code = match contents.name() {
            Some(name) => Code::Named(NamedSource::new(one_line(name), text)),
            None => Code::Anonymous(text),
        };
        Some(Self { code, offsets })
    }

    /// `label`, moved to where its text is in the escaped source, with its
    /// own text escaped.
    fn label(&self, label: &LabeledSpan) -> LabeledSpan {
        let start = self.offsets.offset(label.offset());
        let end = self.offsets.offset(label.offset() + label.len());
        let text = label.label().map(label_text);
        let span = SourceSpan::from(start..end);
        if label.primary() {
            LabeledSpan::new_primary_with_span(text, span)
        } else {
            LabeledSpan::new_with_span(text, span)
        }
    }
}

/// A label's `text`, as written for a terminal, on one line: each of its
/// lines escaped on one line, and the lines joined with `; `. A parser
/// lays its message out on several lines (TOML's says what it expected on
/// a line of its own), which a diagnostic's label shows as they read. The
/// diagnostic itself, and so everything that reads it, such as
/// `slcr vet --format json` and the library, keeps the text as it is.
fn label_text(text: &str) -> String {
    text.lines().map(one_line).collect::<Vec<_>>().join("; ")
}

/// `text`, as written for a terminal, on one line.
fn escaped(text: &dyn Display) -> String {
    one_line(&text.to_string()).into_owned()
}

impl Display for Escaped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Escaped {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self.cause.as_ref()? {
            Cause::Diagnostic(cause) => Some(&**cause),
            Cause::Error(cause) => Some(cause),
        }
    }
}

impl Diagnostic for Escaped {
    fn code<'a>(&'a self) -> Option<Box<dyn Display + 'a>> {
        self.code
            .as_ref()
            .map(|code| Box::new(code) as Box<dyn Display>)
    }

    fn severity(&self) -> Option<Severity> {
        self.severity
    }

    fn help<'a>(&'a self) -> Option<Box<dyn Display + 'a>> {
        self.help
            .as_ref()
            .map(|help| Box::new(help) as Box<dyn Display>)
    }

    fn url<'a>(&'a self) -> Option<Box<dyn Display + 'a>> {
        self.url
            .as_ref()
            .map(|url| Box::new(url) as Box<dyn Display>)
    }

    fn source_code(&self) -> Option<&dyn SourceCode> {
        match &self.source.as_ref()?.code {
            Code::Named(code) => Some(code),
            Code::Anonymous(code) => Some(code),
        }
    }

    fn labels(&self) -> Option<Box<dyn Iterator<Item = LabeledSpan> + '_>> {
        if self.labels.is_empty() {
            return None;
        }
        Some(Box::new(self.labels.iter().cloned()))
    }

    fn related<'a>(&'a self) -> Option<Box<dyn Iterator<Item = &'a dyn Diagnostic> + 'a>> {
        if self.related.is_empty() {
            return None;
        }
        Some(Box::new(
            self.related
                .iter()
                .map(|related| related as &dyn Diagnostic),
        ))
    }

    fn diagnostic_source(&self) -> Option<&dyn Diagnostic> {
        match self.cause.as_ref()? {
            Cause::Diagnostic(cause) => Some(&**cause),
            Cause::Error(_) => None,
        }
    }
}

impl Display for Plain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Plain {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source
            .as_deref()
            .map(|source| source as &(dyn std::error::Error + 'static))
    }
}
