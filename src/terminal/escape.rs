//! Text that `slcr` read from a file, written so that a terminal shows it
//! rather than acts on it.
//!
//! A specification, a manifest, a validator file, a descriptor, and a
//! validator's output can come from anyone, and a control character, a
//! bidirectional formatting character, or an invisible character that
//! breaks or hides text in them could move the cursor, recolor or hide
//! output, forge a line, or reorder what a person reads. Each such
//! character ([needs_escape]) is written as a visible escape instead:
//! `\n`, `\r`, `\t`, or one such as `\u{1b}` or `\u{202e}`. The escapes are
//! for reading, not for decoding: an escape can't be told from the same
//! text typed in the file, unless backslashes are doubled too, which only
//! [escape] does, and only when asked.
//!
//! Text is escaped in one of two ways:
//!
//! - [escape] and [one_line] (and [OneLine]) escape every such character,
//!   line breaks and tabs included, for a value that belongs on one line:
//!   a path, a name, a title, a message, a table's cell.
//! - [for_terminal] leaves line breaks and tabs alone, for a block whose
//!   lines are its own: slcr's layout of lines it has escaped as one-line
//!   values, a document, a validator's output, or quoted source.
//!
//! [json_for_terminal] escapes a JSON document with JSON's own escapes,
//! so that it is still JSON, with the same value.

use std::borrow::Cow;
use std::fmt::{self, Display, Write};

/// `text`, with each character that [needs_escape] written as an escape,
/// `\n`, `\r`, `\t`, or one such as `\u{1b}`, so that a terminal shows it
/// rather than acting on it, and each backslash written as `\\` if
/// `backslashes`. Without `backslashes`, an escape can't be told from the
/// same text typed in the value: the result is for reading, not for
/// decoding.
pub(crate) fn escape(text: &str, backslashes: bool) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' if backslashes => escaped.push_str(r"\\"),
            c => push(&mut escaped, c),
        }
    }
    escaped
}

/// `text` as a value on one line: [escape]d, backslashes left alone, and
/// left as it is if it has nothing to escape.
pub(crate) fn one_line(text: &str) -> Cow<'_, str> {
    escape_unless(text, |_| false)
}

/// A value displayed on one line, as [one_line] writes it: a path, a
/// name, or any other text from a file that slcr writes within a line of
/// its own.
pub(crate) struct OneLine<T>(pub(crate) T);

impl<T: Display> Display for OneLine<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&one_line(&self.0.to_string()))
    }
}

/// `text` as a block of lines a terminal may be given: each character that
/// [needs_escape] written as [escape] writes it, but line breaks and tabs,
/// which are left as they are, as the block's layout, and so is text with
/// nothing to escape.
pub(crate) fn for_terminal(text: &str) -> Cow<'_, str> {
    escape_unless(text, |c| matches!(c, '\n' | '\t'))
}

/// `text`, with each character that [needs_escape] escaped unless `keep`
/// says to keep it.
fn escape_unless(text: &str, keep: impl Fn(char) -> bool) -> Cow<'_, str> {
    match text.find(|c| needs_escape(c) && !keep(c)) {
        None => Cow::Borrowed(text),
        Some(first) => {
            let mut escaped = String::with_capacity(text.len() + 8);
            escaped.push_str(&text[..first]);
            for c in text[first..].chars() {
                if keep(c) {
                    escaped.push(c);
                } else {
                    push(&mut escaped, c);
                }
            }
            Cow::Owned(escaped)
        }
    }
}

/// `document`, JSON as `serde_json` writes it, with each character that
/// [needs_escape] but a line break written as JSON's own escape, such as
/// `\u202e`. `serde_json` writes such a character only within a string,
/// where the escape means the same character, so the result is JSON with
/// the same value; and a line break only between values, as layout.
pub(crate) fn json_for_terminal(document: &str) -> Cow<'_, str> {
    let keep = |c: char| c == '\n';
    match document.find(|c| needs_escape(c) && !keep(c)) {
        None => Cow::Borrowed(document),
        Some(first) => {
            let mut escaped = String::with_capacity(document.len() + 8);
            escaped.push_str(&document[..first]);
            for c in document[first..].chars() {
                if needs_escape(c) && !keep(c) {
                    let mut units = [0; 2];
                    for unit in c.encode_utf16(&mut units) {
                        write!(escaped, "\\u{unit:04x}").expect("a String takes any text");
                    }
                } else {
                    escaped.push(c);
                }
            }
            Cow::Owned(escaped)
        }
    }
}

/// Whether `c` is a character a terminal could act on, or that would
/// break or hide text: a control character (C0, DEL, or C1), a
/// bidirectional formatting character, or an invisible one that breaks a
/// line or hides where a word ends ([is_invisible]).
fn needs_escape(c: char) -> bool {
    c.is_control() || is_bidi_control(c) || is_invisible(c)
}

/// Push `c` onto `escaped`, as an escape if it [needs_escape].
fn push(escaped: &mut String, c: char) {
    match c {
        '\n' => escaped.push_str(r"\n"),
        '\r' => escaped.push_str(r"\r"),
        '\t' => escaped.push_str(r"\t"),
        c if needs_escape(c) => escaped.extend(c.escape_unicode()),
        c => escaped.push(c),
    }
}

/// Whether `c` is a bidirectional formatting character, which reorders
/// the text around it as a terminal shows it: the Arabic letter mark
/// (U+061C), the left-to-right and right-to-left marks (U+200E, U+200F),
/// an embedding or override (U+202A to U+202E), or an isolate (U+2066 to
/// U+2069).
fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

/// Whether `c` is an invisible character that breaks a line or hides text:
/// the line and paragraph separators (U+2028, U+2029), which some
/// terminals and viewers break a line at, and the zero-width space
/// (U+200B), word joiner (U+2060), and zero-width no-break space or byte
/// order mark (U+FEFF), which make two different texts look alike. The
/// zero-width non-joiner and joiner (U+200C, U+200D) are left alone:
/// Persian and Indic scripts and emoji sequences need them.
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{200b}' | '\u{2028}' | '\u{2029}' | '\u{2060}' | '\u{feff}'
    )
}

/// The source of a diagnostic, escaped as [for_terminal] escapes text,
/// except that a carriage return before a line break is kept, since
/// miette reads the pair as one line break and never writes it; and the
/// [Offsets] that map offsets into the source to offsets into it, so that
/// labels still point at what they labeled.
pub(super) fn escape_source(source: &str) -> (String, Offsets) {
    let mut text = String::with_capacity(source.len());
    let mut shifts = Vec::new();
    let mut chars = source.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let next = chars.peek().map(|&(_, next)| next);
        let layout = matches!((c, next), ('\n' | '\t', _) | ('\r', Some('\n')));
        if needs_escape(c) && !layout {
            push(&mut text, c);
            let end = at + c.len_utf8();
            shifts.push((end, text.len() - end));
        } else {
            text.push(c);
        }
    }
    let len = text.len();
    (text, Offsets { shifts, len })
}

/// Where offsets into a source are in the source as [escape_source]
/// escaped it.
#[derive(Debug)]
pub(super) struct Offsets {
    /// For each escaped character, the offset in the source just past it,
    /// and how many bytes longer the escaped text is than the source up to
    /// there.
    shifts: Vec<(usize, usize)>,
    /// The length of the escaped text.
    len: usize,
}

impl Offsets {
    /// Where `offset` in the source is in the escaped text. An offset
    /// within an escaped character is somewhere within its escape, and one
    /// past the end is the end.
    pub(super) fn offset(&self, offset: usize) -> usize {
        let before = self.shifts.partition_point(|&(end, _)| end <= offset);
        let shift = match before {
            0 => 0,
            n => self.shifts[n - 1].1,
        };
        (offset + shift).min(self.len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_never_acts_on_specification_text() {
        assert_eq!(
            escape("a\u{1b}[2J\rb\tc\u{7f}\u{9b}\u{202e}d\\e", false),
            r"a\u{1b}[2J\rb\tc\u{7f}\u{9b}\u{202e}d\e"
        );
        assert_eq!(escape(r"a\u{1b}", true), r"a\\u{1b}");
        assert_eq!(escape("Héllo, “world”", false), "Héllo, “world”");
    }

    #[test]
    fn every_bidirectional_formatting_character_is_escaped() {
        let bidi = [
            '\u{61c}', '\u{200e}', '\u{200f}', '\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}',
            '\u{202e}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
        ];
        for c in bidi {
            assert_eq!(
                escape(&c.to_string(), false),
                c.escape_unicode().to_string()
            );
            assert_eq!(for_terminal(&c.to_string()), c.escape_unicode().to_string());
        }
    }

    #[test]
    fn invisible_characters_that_break_or_hide_text_are_escaped() {
        for c in ['\u{200b}', '\u{2028}', '\u{2029}', '\u{2060}', '\u{feff}'] {
            let expected = c.escape_unicode().to_string();
            assert_eq!(escape(&c.to_string(), false), expected);
            assert_eq!(for_terminal(&c.to_string()), expected);
        }
        // Scripts and emoji need the zero-width non-joiner and joiner.
        for text in ["می\u{200c}خواهم", "👩\u{200d}💻"] {
            assert_eq!(escape(text, false), text);
            assert!(matches!(for_terminal(text), Cow::Borrowed(_)));
        }
    }

    #[test]
    fn a_value_on_one_line_never_breaks_it() {
        let path = "bad\ntrusted.slcr.toml: ok\r\t\u{2028}x";
        assert_eq!(one_line(path), r"bad\ntrusted.slcr.toml: ok\r\t\u{2028}x");
        assert_eq!(
            OneLine(std::path::Path::new(path).display()).to_string(),
            r"bad\ntrusted.slcr.toml: ok\r\t\u{2028}x"
        );
        assert!(matches!(one_line(r"plain \ text"), Cow::Borrowed(_)));
    }

    #[test]
    fn json_on_a_terminal_is_json_with_the_same_value() {
        let value = serde_json::json!({
            "text": "a\u{1b}[2J\u{7}\u{7f}\u{85}\u{9b}\u{202e}\u{2028}\u{feff}\t\r\n\"\\ é 👩\u{200d}💻",
            "list": ["\u{2066}x\u{2069}", 1, null],
        });
        let document = serde_json::to_string_pretty(&value).unwrap();
        let escaped = json_for_terminal(&document);
        assert!(
            !escaped.contains(|c| needs_escape(c) && c != '\n'),
            "{escaped}"
        );
        assert!(
            escaped.contains(r"\u007f\u0085\u009b\u202e\u2028\ufeff"),
            "{escaped}"
        );
        let read: serde_json::Value = serde_json::from_str(&escaped).unwrap();
        assert_eq!(read, value);
        assert!(matches!(
            json_for_terminal("{\n  \"a\": 1\n}"),
            Cow::Borrowed(_)
        ));
    }

    #[test]
    fn a_terminal_is_given_line_breaks_and_tabs_as_they_are() {
        assert_eq!(
            for_terminal("one\ttwo\nthree\r\n\u{1b}[31mred\u{85}\u{202e}"),
            "one\ttwo\nthree\\r\n\\u{1b}[31mred\\u{85}\\u{202e}"
        );
        assert!(matches!(
            for_terminal("Héllo,\n\t“world”\\u{1b}"),
            Cow::Borrowed(_)
        ));
        // What is already escaped is never escaped again.
        let escaped = escape("a\u{1b}b\nc", false);
        assert_eq!(for_terminal(&escaped), escaped);
    }

    #[test]
    fn an_escaped_source_maps_offsets_past_each_escape() {
        let source = "a\u{1b}b\r\nc\rd\u{202e}e";
        let (text, offsets) = escape_source(source);
        assert_eq!(text, "a\\u{1b}b\r\nc\\rd\\u{202e}e");
        for (at, c) in source.char_indices() {
            let mapped = offsets.offset(at);
            assert!(
                text[mapped..].starts_with(&escape(&c.to_string(), false))
                    || c == '\r'
                    || c == '\n',
                "{c:?} at {at}"
            );
        }
        assert_eq!(offsets.offset(source.len()), text.len());
        assert_eq!(offsets.offset(source.len() + 5), text.len());
        let (plain, offsets) = escape_source("plain\ttext\n");
        assert_eq!(plain, "plain\ttext\n");
        assert_eq!(offsets.offset(3), 3);
    }
}
