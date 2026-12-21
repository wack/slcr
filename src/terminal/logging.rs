use std::fmt::{self, Debug};
use std::sync::Once;

use tracing::field::Field;
use tracing_subscriber::field::MakeExt;
use tracing_subscriber::fmt::format::{Writer, debug_fn};
use tracing_subscriber::{filter::LevelFilter, fmt::time::ChronoLocal};

use super::escape::one_line;

static LOGGER_READY: Once = Once::new();

/// This string is our default local formatter, putting the local time
/// into a human-readable timestamp. In the future we can add support for
/// other timestamp formats that are more machine readable, but our initial
/// release is focused on human operators.
const CHRONO_LOCAL_FMT: &str = "%c %Z";

/// `setup_logger` initializes the global logger. This function
/// can be called multiple times; each subsequent call after the first
/// has no effect. `ansi` controls whether log lines carry color codes.
/// # Panics
/// Panics if we cannot initialize the logger.
pub(super) fn setup_logger(level: LevelFilter, ansi: bool) {
    LOGGER_READY.call_once(|| {
        let subscriber = tracing_subscriber::fmt::Subscriber::builder()
            .with_max_level(level)
            .with_timer(ChronoLocal::new(CHRONO_LOCAL_FMT.to_owned()))
            .with_file(false)
            .with_line_number(false)
            .with_ansi(ansi)
            // Each field is escaped as `Terminal` escapes text, by
            // `write_field`, rather than as `tracing` would escape it.
            .with_ansi_sanitization(false)
            .fmt_fields(debug_fn(write_field).delimited(" "))
            .with_target(false)
            // Log to stderr so diagnostics never pollute a command's stdout.
            .with_writer(std::io::stderr)
            // Scope the subscriber to ONLY the slcr crate.
            .with_env_filter(format!("slcr={level}"))
            .compact()
            .finish();

        tracing::subscriber::set_global_default(subscriber)
            .expect("setting tracing default failed");
    });
}

/// Write one field of a log line: the message as it is, and any other
/// field as `name=value`, each escaped on one line, since a field can hold
/// text from a file, such as a path, and a log line is one line.
fn write_field(writer: &mut Writer<'_>, field: &Field, value: &dyn Debug) -> fmt::Result {
    let value = format!("{value:?}");
    let value = one_line(&value);
    match field.name() {
        "message" => write!(writer, "{value}"),
        name => write!(writer, "{name}={value}"),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    use super::*;

    /// A writer into a shared buffer.
    #[derive(Clone, Default)]
    struct Buffer(Arc<Mutex<Vec<u8>>>);

    impl Write for Buffer {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn log_lines_escape_what_they_log() {
        let buffer = Buffer::default();
        let writer = buffer.clone();
        let subscriber = tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_ansi_sanitization(false)
            .fmt_fields(debug_fn(write_field).delimited(" "))
            .with_target(false)
            .compact()
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!(path = %"a\u{1b}[2J\rb\u{202e}c\n WARN forged", "read\u{7} it");
        });
        let line = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
        assert_eq!(
            line,
            " WARN read\\u{7} it path=a\\u{1b}[2J\\rb\\u{202e}c\\n WARN forged\n"
        );
    }
}
