//! How `slcr query` writes the rows it finds: an aligned table, TSV, or
//! JSON.
//!
//! In a table or TSV, a string is written as it is and null as nothing.
//! A line break or tab in a cell would break the layout, so it is escaped as
//! `\n`, `\r`, or `\t`; TSV also escapes a backslash as `\\`, so that every
//! cell can be read back exactly. A table is for a person to read, so every
//! other control character and bidirectional formatting character in it is
//! escaped too, as `slcr diff` escapes them: it is for reading, not for
//! decoding. TSV is a document, which `Terminal` escapes only on a
//! terminal.

use console::measure_text_width;

use crate::query::Rows;
use crate::terminal::escape;

/// The rows as aligned columns under a header and a rule, then the number
/// of rows, e.g.
///
/// ```text
/// id       modality
/// -------  --------
/// REQ-001  MUST
/// (1 row)
/// ```
pub(super) fn table(rows: &Rows) -> String {
    let header: Vec<String> = rows.columns.iter().map(|c| escape(c, false)).collect();
    let body: Vec<Vec<String>> = rows
        .rows
        .iter()
        .map(|row| row.iter().map(|cell| escape(&cell.text(), false)).collect())
        .collect();
    let widths: Vec<usize> = (0..header.len())
        .map(|i| {
            body.iter()
                .map(|row| measure_text_width(&row[i]))
                .chain([measure_text_width(&header[i])])
                .max()
                .unwrap_or(0)
        })
        .collect();
    let line = |cells: &[String]| {
        let padded: Vec<String> = cells
            .iter()
            .zip(&widths)
            .map(|(cell, &width)| {
                let padding = width - measure_text_width(cell);
                format!("{cell}{}", " ".repeat(padding))
            })
            .collect();
        let mut line = padded.join("  ").trim_end().to_owned();
        line.push('\n');
        line
    };
    let rule: Vec<String> = widths.iter().map(|&width| "-".repeat(width)).collect();

    let mut table = line(&header);
    table.push_str(&line(&rule));
    for row in &body {
        table.push_str(&line(row));
    }
    let count = match body.len() {
        1 => "(1 row)\n".to_owned(),
        n => format!("({n} rows)\n"),
    };
    table.push_str(&count);
    table
}

/// The rows as tab-separated values: a header line, then one line per row.
pub(super) fn tsv(rows: &Rows) -> String {
    let line = |cells: Vec<String>| {
        let mut line = cells.join("\t");
        line.push('\n');
        line
    };
    let mut tsv = line(rows.columns.iter().map(|c| tsv_escape(c)).collect());
    for row in &rows.rows {
        tsv.push_str(&line(
            row.iter().map(|cell| tsv_escape(&cell.text())).collect(),
        ));
    }
    tsv
}

/// `text` as a TSV cell: line breaks, tabs, and backslashes escaped, and
/// nothing else, so that the cell reads back exactly.
fn tsv_escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' => escaped.push_str(r"\n"),
            '\r' => escaped.push_str(r"\r"),
            '\t' => escaped.push_str(r"\t"),
            '\\' => escaped.push_str(r"\\"),
            c => escaped.push(c),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::Cell;

    fn rows() -> Rows {
        Rows {
            columns: vec!["id".to_owned(), "body".to_owned(), "n".to_owned()],
            rows: vec![
                vec![
                    Cell::Node("REQ-001".to_owned()),
                    Cell::String("Two\tlines\nwith a \\".to_owned()),
                    Cell::Int(1),
                ],
                vec![
                    Cell::Node("REQ-1000".to_owned()),
                    Cell::String("Héllo".to_owned()),
                    Cell::Null,
                ],
            ],
        }
    }

    #[test]
    fn a_table_aligns_its_columns_and_counts_its_rows() {
        assert_eq!(
            table(&rows()),
            "\
id        body                  n
--------  --------------------  -
REQ-001   Two\\tlines\\nwith a \\  1
REQ-1000  Héllo
(2 rows)
"
        );
    }

    #[test]
    fn a_table_counts_one_row_and_none() {
        let mut one = rows();
        one.rows.truncate(1);
        assert!(table(&one).ends_with("\n(1 row)\n"));
        let mut none = rows();
        none.rows.clear();
        assert_eq!(table(&none), "id  body  n\n--  ----  -\n(0 rows)\n");
    }

    #[test]
    fn a_table_escapes_what_a_terminal_would_act_on() {
        let rows = Rows {
            columns: vec!["title".to_owned()],
            rows: vec![vec![Cell::String("a\u{1b}[2J\u{202e}b".to_owned())]],
        };
        assert_eq!(
            table(&rows),
            "title\n-------------------\na\\u{1b}[2J\\u{202e}b\n(1 row)\n"
        );
        // TSV writes the text as it is: `Terminal` escapes it on a terminal.
        assert_eq!(tsv(&rows), "title\na\u{1b}[2J\u{202e}b\n");
    }

    #[test]
    fn tsv_escapes_what_would_break_a_line_or_a_column() {
        assert_eq!(
            tsv(&rows()),
            "id\tbody\tn\nREQ-001\tTwo\\tlines\\nwith a \\\\\t1\nREQ-1000\tHéllo\t\n"
        );
    }

    #[test]
    fn json_has_the_columns_and_the_rows() {
        let document: serde_json::Value = serde_json::from_str(&rows().to_json()).unwrap();
        assert_eq!(
            document,
            serde_json::json!({
                "columns": ["id", "body", "n"],
                "rows": [
                    ["REQ-001", "Two\tlines\nwith a \\", 1],
                    ["REQ-1000", "Héllo", null]
                ]
            })
        );
    }
}
