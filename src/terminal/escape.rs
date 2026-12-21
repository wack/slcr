//! Text that `slcr` read from a file, written so that a terminal shows it
//! rather than acts on it.
//!
//! A specification, a manifest, a validator file, a descriptor, and a
//! validator's output can come from anyone, and a control character or a
//! bidirectional formatting character in them could move the cursor,
//! recolor or hide output, or reorder what a person reads. Each such
//! character is written as a visible escape instead: `\n`, `\r`, `\t`, or
//! one such as `\u{1b}` or `\u{202e}`. The escapes are for reading, not
//! for decoding: an escape can't be told from the same text typed in the
//! file, unless backslashes are doubled too, which only [escape] does, and
//! only when asked.
//!
//! [escape] escapes every such character, for text written within one
//! line, such as `slcr diff`'s values and the cells of `slcr query`'s
//! table. [for_terminal] leaves line breaks and tabs alone, as the layout
//! of what `Terminal` writes; every other such character it escapes.

use std::borrow::Cow;

/// `text`, with each control character and each bidirectional formatting
/// character written as an escape, `\n`, `\r`, `\t`, or one such as
/// `\u{1b}`, so that a terminal shows it rather than acting on it, and each
/// backslash written as `\\` if `backslashes`. Without `backslashes`, an
/// escape can't be told from the same text typed in the value: the result
/// is for reading, not for decoding.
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

/// `text` as a terminal may be given it: each control character but a line
/// break or a tab, and each bidirectional formatting character, written as
/// [escape] writes it. Line breaks and tabs are left as they are, as the
/// layout of the text, and so is text with nothing to escape.
pub(crate) fn for_terminal(text: &str) -> Cow<'_, str> {
    let layout = |c: char| matches!(c, '\n' | '\t');
    match text.find(|c| needs_escape(c) && !layout(c)) {
        None => Cow::Borrowed(text),
        Some(first) => {
            let mut escaped = String::with_capacity(text.len() + 8);
            escaped.push_str(&text[..first]);
            for c in text[first..].chars() {
                if layout(c) {
                    escaped.push(c);
                } else {
                    push(&mut escaped, c);
                }
            }
            Cow::Owned(escaped)
        }
    }
}

/// Whether `c` is a character a terminal could act on.
fn needs_escape(c: char) -> bool {
    c.is_control() || is_bidi_control(c)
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
/// the text around it as a terminal shows it: an embedding, override, or
/// isolate, or a directional mark.
fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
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
