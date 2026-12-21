//! `slcr diff`'s report for a person: each changed node under a line with
//! its ID and title, and its edits beneath, in the diff's order.
//!
//! The diff orders its edits node by node (the specification's own first),
//! so a run of edits that belong to one node is one group. Values are
//! written in full, a line at a time: a line of the value before starts
//! with `-`, and a line of the value after with `+`.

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
                    Some(title) => out.line(format!("{id} {title}")),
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
        if let Some(before) = before {
            self.value('-', &before);
        }
        if let Some(after) = after {
            self.value('+', &after);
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
        if value.contains('\n') {
            self.line(format!("    {sign} {name}:"));
            for line in value.lines() {
                self.value_line(sign, "  ", line);
            }
        } else {
            self.line(format!("    {sign} {name}: {value}"));
        }
    }

    /// Write each line of `value`, starting with `sign`.
    fn value(&mut self, sign: char, value: &str) {
        for line in value.lines() {
            self.value_line(sign, "", line);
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
