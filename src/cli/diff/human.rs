//! `slcr diff`'s report for a person: each changed node under a line with
//! its ID and title, and its edits beneath, in the diff's order.
//!
//! The diff orders its edits node by node (the specification's own first),
//! so a run of edits that belong to one node is one group. Values are
//! written in full, a line at a time: a line of the value before starts
//! with `-`, and a line of the value after with `+`.
//!
//! Specification text is written so that a terminal shows it rather than
//! acts on it: a control character other than a line break, and a
//! bidirectional formatting character, is written as an escape (`\r`,
//! `\t`, or `\u{1b}`), and a value's final line break as `\n` at the end
//! of its last line. Within one changed field, the value before and the
//! value after are always written differently: should their lines still
//! be the same, which only a backslash in them can cause, each backslash
//! of both is written as `\\` too. Backslashes are doubled only then, so
//! as not to garble ordinary prose, and so the report is for reading, not
//! an exact encoding of the values: two different changes can be written
//! alike. `--format json` holds the values exactly.

use std::collections::HashMap;
use std::fmt::Display;

use crate::diff::{ChildList, Diff, Edge, Edit, FieldChange, Node, NodeId, Place, Specification};
use crate::spec::graph::SlcrRequirementsDocument;
use crate::spec::node::{Requirement, Section, SectionChild};
use crate::spec::text::Title;

/// What `slcr diff` writes to stdout for `diff`, from `base` to `proposed`.
pub(super) fn report(
    diff: &Diff,
    base: &SlcrRequirementsDocument,
    proposed: &SlcrRequirementsDocument,
) -> String {
    if diff.is_empty() {
        return "no difference\n".to_owned();
    }
    // A node's title as the proposed document gives it, or else the base.
    let mut titles = titles(base);
    titles.extend(self::titles(proposed));

    let mut out = Out::default();
    let mut current = None;
    for edit in diff.edits() {
        let owner = owner(edit);
        if current != Some(owner) {
            if current.is_some() {
                out.line("");
            }
            match owner {
                Owner::Specification => out.line(format!("specification {}", proposed.spec.name())),
                Owner::Node(id) => match titles.get(&id) {
                    Some(title) => out.line(format!("{id} {}", escape(title.as_str(), false))),
                    None => out.line(id),
                },
            }
            current = Some(owner);
        }
        out.edit(edit);
    }
    out.0
}

/// What a group of edits is about: the specification as a whole, or one
/// node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    Specification,
    Node(NodeId),
}

/// The node an edit belongs to, as the diff orders it: an edge belongs to
/// its source, and a reorder to the parent of the list.
fn owner(edit: &Edit) -> Owner {
    match edit {
        Edit::SpecificationAdded { .. } | Edit::SpecificationRemoved { .. } => Owner::Specification,
        Edit::NodeAdded { node, .. } | Edit::NodeRemoved { node, .. } => Owner::Node(node.id()),
        Edit::NodeMoved { node, .. } => Owner::Node(*node),
        Edit::ChildrenReordered { parent, .. } => Owner::Node(*parent),
        Edit::FieldChanged { change } => match change {
            FieldChange::Schema { .. } | FieldChange::SpecName { .. } => Owner::Specification,
            FieldChange::Title { node, .. } | FieldChange::Body { node, .. } => Owner::Node(*node),
            FieldChange::Rationale { node, .. }
            | FieldChange::Modality { node, .. }
            | FieldChange::Refinement { node, .. } => Owner::Node((*node).into()),
            FieldChange::Aliases { node, .. } | FieldChange::Definition { node, .. } => {
                Owner::Node((*node).into())
            }
        },
        Edit::EdgeAdded { edge } | Edit::EdgeRemoved { edge } => Owner::Node(edge.source()),
    }
}

/// Every node's title in `document`, by ID.
fn titles(document: &SlcrRequirementsDocument) -> HashMap<NodeId, &Title> {
    fn visit_section<'a>(section: &'a Section, titles: &mut HashMap<NodeId, &'a Title>) {
        titles.insert(section.id.into(), &section.title);
        for child in &section.children {
            match child {
                SectionChild::Section(child) => visit_section(child, titles),
                SectionChild::Requirement(child) => visit_requirement(child, titles),
            }
        }
    }

    fn visit_requirement<'a>(
        requirement: &'a Requirement,
        titles: &mut HashMap<NodeId, &'a Title>,
    ) {
        titles.insert(requirement.id.into(), &requirement.title);
        for criterion in &requirement.acceptance_criteria {
            titles.insert(criterion.id.into(), &criterion.title);
        }
        for child in &requirement.children {
            visit_requirement(child, titles);
        }
    }

    let mut titles = HashMap::new();
    visit_section(&document.root, &mut titles);
    let glossary = &document.glossary;
    titles.insert(glossary.id.into(), &glossary.title);
    for term in &glossary.terms {
        titles.insert(term.id.into(), &term.title);
    }
    titles
}

/// The report, as it is written.
#[derive(Default)]
struct Out(String);

impl Out {
    /// Write `line` and a newline.
    fn line(&mut self, line: impl Display) {
        self.0 += &line.to_string();
        self.0.push('\n');
    }

    /// Write one edit under its node's line.
    fn edit(&mut self, edit: &Edit) {
        match edit {
            Edit::SpecificationAdded { specification } => {
                self.line("  added");
                self.specification('+', specification);
            }
            Edit::SpecificationRemoved { specification } => {
                self.line("  removed");
                self.specification('-', specification);
            }
            Edit::NodeAdded { node, place: at } => {
                self.line(format!("  added at {}", place(at)));
                self.node('+', node);
            }
            Edit::NodeRemoved { node, place: at } => {
                self.line(format!("  removed from {}", place(at)));
                self.node('-', node);
            }
            Edit::NodeMoved { from, to, .. } => {
                self.line(format!("  moved from {} to {}", place(from), place(to)));
            }
            Edit::ChildrenReordered {
                list,
                before,
                after,
                ..
            } => {
                self.line(format!("  {} reordered", list_name(*list)));
                self.value('-', &joined(before));
                self.value('+', &joined(after));
            }
            Edit::FieldChanged { change } => self.change(change),
            Edit::EdgeAdded { edge } => self.line(format!("  {} added", edge_name(edge))),
            Edit::EdgeRemoved { edge } => self.line(format!("  {} removed", edge_name(edge))),
        }
    }

    /// Write a field's change: whether it changed, was set, or was unset,
    /// then its value before and after.
    fn change(&mut self, change: &FieldChange) {
        fn text(value: impl ToString) -> Option<String> {
            Some(value.to_string())
        }
        let (field, before, after) = match change {
            FieldChange::Schema { before, after } => ("$schema", before.clone(), after.clone()),
            FieldChange::SpecName { before, after } => ("spec.name", text(before), text(after)),
            FieldChange::Title { before, after, .. } => ("title", text(before), text(after)),
            FieldChange::Body { before, after, .. } => (
                "body",
                before.as_ref().and_then(text),
                after.as_ref().and_then(text),
            ),
            FieldChange::Rationale { before, after, .. } => (
                "rationale",
                before.as_ref().and_then(text),
                after.as_ref().and_then(text),
            ),
            FieldChange::Modality { before, after, .. } => ("modality", text(before), text(after)),
            FieldChange::Refinement { before, after, .. } => {
                ("refinement", before.and_then(text), after.and_then(text))
            }
            FieldChange::Aliases { before, after, .. } => {
                ("aliases", aliases(before), aliases(after))
            }
            FieldChange::Definition { before, after, .. } => {
                ("definition", text(before), text(after))
            }
        };
        let verb = match (&before, &after) {
            (None, _) => "set",
            (_, None) => "unset",
            _ => "changed",
        };
        self.line(format!("  {field} {verb}"));
        let written = |backslashes| {
            let lines =
                |value: &Option<String>| value.as_deref().map(|value| lines(value, backslashes));
            (lines(&before), lines(&after))
        };
        let (mut was, mut is) = written(false);
        if was.is_some() && was == is {
            (was, is) = written(true);
        }
        for line in was.iter().flatten() {
            self.value_line('-', "", line);
        }
        for line in is.iter().flatten() {
            self.value_line('+', "", line);
        }
    }

    /// Write the fields of a specification added or removed whole.
    fn specification(&mut self, sign: char, specification: &Specification) {
        if let Some(schema) = &specification.schema {
            self.field(sign, "$schema", schema);
        }
        self.field(sign, "formatVersion", specification.format_version.as_str());
        self.field(sign, "spec.name", specification.spec.name().as_str());
    }

    /// Write the fields of a node added or removed, but its title, which
    /// its node's line shows.
    fn node(&mut self, sign: char, node: &Node) {
        match node {
            Node::Section { body, .. } => {
                if let Some(body) = body {
                    self.field(sign, "body", body.as_str());
                }
            }
            Node::Requirement {
                body,
                rationale,
                modality,
                refinement,
                ..
            } => {
                self.field(sign, "body", body.as_str());
                if let Some(rationale) = rationale {
                    self.field(sign, "rationale", rationale.as_str());
                }
                self.field(sign, "modality", modality.keyword());
                if let Some(refinement) = refinement {
                    self.field(sign, "refinement", refinement.keyword());
                }
            }
            Node::AcceptanceCriterion { body, .. } => self.field(sign, "body", body.as_str()),
            Node::Term {
                aliases: names,
                definition,
                ..
            } => {
                if let Some(names) = aliases(names) {
                    self.field(sign, "aliases", &names);
                }
                self.field(sign, "definition", definition.as_str());
            }
        }
    }

    /// Write one field of a node: `+ name: value` for a value of one line,
    /// and otherwise `+ name:` followed by the value's lines, indented.
    fn field(&mut self, sign: char, name: &str, value: &str) {
        match lines(value, false).as_slice() {
            [line] => self.line(format!("    {sign} {name}: {line}")),
            lines => {
                self.line(format!("    {sign} {name}:"));
                for line in lines {
                    self.value_line(sign, "  ", line);
                }
            }
        }
    }

    /// Write each line of `value`, starting with `sign`.
    fn value(&mut self, sign: char, value: &str) {
        for line in lines(value, false) {
            self.value_line(sign, "", &line);
        }
    }

    /// Write one line of a value after `sign` and `indent`, with no
    /// trailing whitespace when the line is blank.
    fn value_line(&mut self, sign: char, indent: &str, line: &str) {
        if line.is_empty() {
            self.line(format!("    {sign}"));
        } else {
            self.line(format!("    {sign} {indent}{line}"));
        }
    }
}

/// The lines `value` is written as: split at each line break and each
/// [escape]d, with a final line break written as `\n` at the end of the
/// last line, so that it is never dropped.
fn lines(value: &str, backslashes: bool) -> Vec<String> {
    let (text, final_break) = match value.strip_suffix('\n') {
        Some(text) => (text, true),
        None => (value, false),
    };
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|line| escape(line, backslashes))
        .collect();
    if let (true, Some(last)) = (final_break, lines.last_mut()) {
        last.push_str(r"\n");
    }
    lines
}

/// `text`, with each control character and each bidirectional formatting
/// character written as an escape, `\n`, `\r`, `\t`, or one such as
/// `\u{1b}`, so that a terminal shows it rather than acting on it, and each
/// backslash written as `\\` if `backslashes`. Without `backslashes`, an
/// escape can't be told from the same text typed in the value: the result
/// is for reading, not for decoding.
fn escape(text: &str, backslashes: bool) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' => escaped.push_str(r"\n"),
            '\r' => escaped.push_str(r"\r"),
            '\t' => escaped.push_str(r"\t"),
            '\\' if backslashes => escaped.push_str(r"\\"),
            c if c.is_control() || is_bidi_control(c) => {
                escaped.extend(c.escape_unicode());
            }
            c => escaped.push(c),
        }
    }
    escaped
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

/// A term's aliases, one a line, or nothing if it has none.
fn aliases(aliases: &[Title]) -> Option<String> {
    let aliases: Vec<&str> = aliases.iter().map(Title::as_str).collect();
    (!aliases.is_empty()).then(|| aliases.join("\n"))
}

/// IDs, comma-separated.
fn joined(ids: &[NodeId]) -> String {
    let ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
    ids.join(", ")
}

/// Where a node is, as a path from its parent to its index in the list
/// that holds it, counted from 0 as in the JSON document:
/// `REQ-001.children[2]`.
fn place(place: &Place) -> String {
    match place {
        Place::Root => "root".to_owned(),
        Place::Glossary => "glossary".to_owned(),
        Place::Children { parent, index } => format!("{parent}.children[{index}]"),
        Place::AcceptanceCriteria { parent, index } => {
            format!("{parent}.acceptanceCriteria[{index}]")
        }
        Place::Terms { index } => format!("glossary.terms[{index}]"),
    }
}

/// A list, named as the document names it.
fn list_name(list: ChildList) -> &'static str {
    match list {
        ChildList::Children => "children",
        ChildList::AcceptanceCriteria => "acceptanceCriteria",
    }
}

/// An edge from its source, as its field and its target: `refines REQ-001`.
fn edge_name(edge: &Edge) -> String {
    let relation = match edge {
        Edge::Refines { .. } => "refines",
        Edge::DependsOn { .. } => "dependsOn",
        Edge::UsesTerm { .. } => "usesTerm",
    };
    format!("{relation} {}", edge.target())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::fs::format::Format;
    use crate::spec::id::RequirementId;

    const TODO_API_YAML: &str = include_str!("../../../tests/fixtures/todo-api.spec.yaml");

    fn parse(source: &str) -> SlcrRequirementsDocument {
        Format::Yaml
            .parse(Path::new("spec.yaml"), source.to_owned())
            .unwrap()
    }

    #[test]
    fn the_same_document_is_no_difference() {
        let canon = parse(TODO_API_YAML);
        let diff = crate::diff(&canon, &canon);
        assert_eq!(report(&diff, &canon, &canon), "no difference\n");
    }

    #[test]
    fn values_of_several_lines_are_written_a_line_at_a_time() {
        let mut out = Out::default();
        out.value('-', "First paragraph.\n\nSecond.");
        out.field('+', "body", "One.\n\nTwo.");
        out.field('+', "modality", "MUST");
        assert_eq!(
            out.0,
            "    - First paragraph.\n    -\n    - Second.\n\
             \x20   + body:\n    +   One.\n    +\n    +   Two.\n\
             \x20   + modality: MUST\n"
        );
    }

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
    fn a_final_line_break_is_written_as_an_escape() {
        assert_eq!(lines("One.", false), ["One."]);
        assert_eq!(lines("One.\n", false), [r"One.\n"]);
        assert_eq!(lines("One.\n\nTwo.\n", false), ["One.", "", r"Two.\n"]);
        assert_eq!(lines("One.\n\n", false), ["One.", r"\n"]);
        assert_eq!(lines("One.\r\nTwo.", false), [r"One.\r", "Two."]);
    }

    #[test]
    fn a_changed_value_never_looks_the_same_before_and_after() {
        let body = |text: &str| Some(text.to_owned().try_into().unwrap());
        let node = NodeId::Requirement(RequirementId::new(1));
        let cases = [
            (
                "One.",
                "One.\n",
                "  body changed\n    - One.\n    + One.\\n\n",
            ),
            (
                "A \u{1b} B",
                r"A \u{1b} B",
                "  body changed\n    - A \\u{1b} B\n    + A \\\\u{1b} B\n",
            ),
        ];
        for (before, after, expected) in cases {
            let mut out = Out::default();
            out.change(&FieldChange::Body {
                node,
                before: body(before),
                after: body(after),
            });
            assert_eq!(out.0, expected, "{before:?} {after:?}");
        }
    }

    #[test]
    fn places_are_paths_into_the_document() {
        let requirement = RequirementId::new(1);
        let cases = [
            (Place::Root, "root"),
            (Place::Glossary, "glossary"),
            (
                Place::Children {
                    parent: requirement.into(),
                    index: 2,
                },
                "REQ-001.children[2]",
            ),
            (
                Place::AcceptanceCriteria {
                    parent: requirement,
                    index: 0,
                },
                "REQ-001.acceptanceCriteria[0]",
            ),
            (Place::Terms { index: 3 }, "glossary.terms[3]"),
        ];
        for (at, expected) in cases {
            assert_eq!(place(&at), expected);
        }
    }

    #[test]
    fn a_specification_added_whole_lists_its_fields() {
        let canon = parse(TODO_API_YAML);
        let report = report(&Diff::added(&canon), &canon, &canon);
        assert!(
            report.starts_with(
                "specification todo-api\n  added\n    \
                 + $schema: https://slcr.dev/reference/schemas/spec/v1.schema.json\n    \
                 + formatVersion: 1\n    + spec.name: todo-api\n\nSEC-001 TodoList API\n  \
                 added at root\n"
            ),
            "{report}"
        );
    }
}
