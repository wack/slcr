use std::io::{self, IsTerminal};

use console::{Term, colors_enabled, colors_enabled_stderr};

use crate::Cli;

/// A TermDestination references an output file, usually stdout.
pub(super) struct TermDestination {
    sink: Sink,
    allow_color: bool,
    is_terminal: bool,
}

/// Where a [TermDestination] writes.
enum Sink {
    Term(Term),
    /// A buffer that tests read back, standing in for a stream that is a
    /// terminal or isn't, as the test says.
    #[cfg(test)]
    Captured(std::sync::Arc<std::sync::Mutex<String>>),
}

impl TermDestination {
    /// Write `text`, adding no newline.
    pub(super) fn write_str(&self, text: &str) -> io::Result<()> {
        match &self.sink {
            Sink::Term(term) => term.write_str(text),
            #[cfg(test)]
            Sink::Captured(buffer) => {
                buffer.lock().expect("an unpoisoned buffer").push_str(text);
                Ok(())
            }
        }
    }

    /// Write `line` and a newline.
    pub(super) fn write_line(&self, line: &str) -> io::Result<()> {
        self.write_str(line)?;
        self.write_str("\n")
    }

    /// Getter for whether color is allowed.
    pub(super) fn allow_color(&self) -> bool {
        self.allow_color
    }

    /// Whether this destination is a terminal, which a person reads, rather
    /// than a pipe or a file.
    pub(super) fn is_terminal(&self) -> bool {
        self.is_terminal
    }

    pub(super) fn stdout(cli: &Cli) -> Self {
        // Respect the user's preference for color,
        // but fall back to inspecting the terminal for a tty
        // if no preference has been provided.
        let allow_color = cli
            .enable_colors()
            .color_preference()
            .unwrap_or_else(colors_enabled);
        TermDestination {
            sink: Sink::Term(Term::stdout()),
            allow_color,
            is_terminal: io::stdout().is_terminal(),
        }
    }

    /// This function is very similar to stdout, but using stderr
    /// instead.
    pub(super) fn stderr(cli: &Cli) -> Self {
        // Respect the user's preference for color,
        // but fall back to inspecting the terminal for a tty
        // if no preference has been provided.
        let allow_color = cli
            .enable_colors()
            .color_preference()
            .unwrap_or_else(colors_enabled_stderr);
        TermDestination {
            sink: Sink::Term(Term::stderr()),
            allow_color,
            is_terminal: io::stderr().is_terminal(),
        }
    }

    /// A destination that writes to a buffer, uncolored, and is a terminal
    /// if `is_terminal`; and the buffer.
    #[cfg(test)]
    pub(super) fn captured(is_terminal: bool) -> (Self, std::sync::Arc<std::sync::Mutex<String>>) {
        let buffer = std::sync::Arc::default();
        let destination = TermDestination {
            sink: Sink::Captured(std::sync::Arc::clone(&buffer)),
            allow_color: false,
            is_terminal,
        };
        (destination, buffer)
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    #[test]
    fn explicit_preference_overrides_tty_detection() {
        let always = Cli::parse_from(["slcr", "--enable-colors", "always"]);
        assert!(TermDestination::stdout(&always).allow_color());
        assert!(TermDestination::stderr(&always).allow_color());

        let never = Cli::parse_from(["slcr", "--enable-colors", "never"]);
        assert!(!TermDestination::stdout(&never).allow_color());
        assert!(!TermDestination::stderr(&never).allow_color());
    }
}
