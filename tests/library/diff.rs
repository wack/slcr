//! Diffing two revisions of a specification, as a program that turns a
//! change to a specification into work does: it diffs the pair, numbers
//! the edits, and matches each one.

use std::path::Path;

use slcr::diff::{ChildList, Diff, Edge, Edit, FieldChange, Node, NodeId, Place, Warning};
use slcr::{Format, RequirementId, SlcrRequirementsDocument, SpecName, Title};

use super::{TODO_API_JSON, TODO_API_TOML, TODO_API_YAML, canon, directory, slcr};

pub(super) const PROPOSED_YAML: &str = include_str!("../fixtures/todo-api.proposed.spec.yaml");
const DIFF_JSON: &str = include_str!("../fixtures/todo-api.diff.json");

/// The canon example revised for the worked example of the diff's design.
pub(super) fn proposed() -> SlcrRequirementsDocument {
    Format::Yaml
        .parse(
            Path::new("todo-api.proposed.spec.yaml"),
            PROPOSED_YAML.to_owned(),
        )
        .unwrap()
}

/// A diff as the JSON the library writes, as the golden file holds it.
pub(super) fn json(diff: &Diff) -> String {
    serde_json::to_string_pretty(diff).unwrap() + "\n"
}

/// Where a node is, in a few words.
fn place(place: &Place) -> String {
    match place {
        Place::Root => "the root".to_owned(),
        Place::Glossary => "the glossary".to_owned(),
        Place::Children { parent, index } => format!("{parent} child {index}"),
        Place::AcceptanceCriteria { parent, index } => format!("{parent} criterion {index}"),
        Place::Terms { index } => format!("term {index}"),
    }
}

/// An edit in a few words, matched exhaustively, as a program that acts
/// on each kind of edit matches it.
fn describe(edit: &Edit) -> String {
    match edit {
        Edit::SpecificationAdded { specification } => {
            format!("{} added", specification.spec.name())
        }
        Edit::SpecificationRemoved { specification } => {
            format!("{} removed", specification.spec.name())
        }
        Edit::NodeAdded { node, place: at } => format!("{} added at {}", node.id(), place(at)),
        Edit::NodeRemoved { node, place: at } => {
            format!("{} removed from {}", node.id(), place(at))
        }
        Edit::NodeMoved { node, from, to } => {
            format!("{node} moved from {} to {}", place(from), place(to))
        }
        Edit::ChildrenReordered {
            parent,
            list,
            before,
            after,
        } => format!("{parent} {list:?} reordered from {before:?} to {after:?}"),
        Edit::FieldChanged { change } => match change {
            FieldChange::Schema { .. } => "$schema changed".to_owned(),
            FieldChange::SpecName { before, after } => format!("renamed {before} to {after}"),
            FieldChange::Title { node, .. } => format!("{node} title changed"),
            FieldChange::Body { node, .. } => format!("{node} body changed"),
            FieldChange::Rationale { node, .. } => format!("{node} rationale changed"),
            FieldChange::Modality {
                node,
                before,
                after,
            } => {
                format!("{node} modality changed from {before} to {after}")
            }
            FieldChange::Refinement { node, .. } => format!("{node} refinement changed"),
            FieldChange::Aliases { node, .. } => format!("{node} aliases changed"),
            FieldChange::Definition { node, .. } => format!("{node} definition changed"),
        },
        Edit::EdgeAdded { edge } => format!("{} {} added", edge.source(), relation(edge)),
        Edit::EdgeRemoved { edge } => format!("{} {} removed", edge.source(), relation(edge)),
    }
}

fn relation(edge: &Edge) -> String {
    match edge {
        Edge::Refines { target, .. } => format!("refines {target}"),
        Edge::DependsOn { target, .. } => format!("dependsOn {target}"),
        Edge::UsesTerm { target, .. } => format!("usesTerm {target}"),
    }
}

#[test]
fn the_worked_example_is_nine_edits() {
    let diff = slcr::diff(&canon(), &proposed());
    let edits: Vec<String> = diff.edits().iter().map(describe).collect();
    assert_eq!(
        edits,
        [
            "REQ-003 body changed",
            "REQ-004 moved from REQ-002 child 0 to SEC-005 child 0",
            "REQ-004 refines REQ-011 added",
            "REQ-007 body changed",
            "REQ-011 added at REQ-001 child 2",
            "REQ-011 refines REQ-001 added",
            "AC-001 body changed",
            "AC-002 added at REQ-011 criterion 0",
            "TERM-001 definition changed",
        ]
    );
    assert!(diff.warnings().is_empty());
    assert_eq!(json(&diff), DIFF_JSON);

    // An added node holds its own fields: REQ-011's criterion and edges are
    // edits of their own.
    let Edit::NodeAdded { node, .. } = &diff.edits()[4] else {
        panic!("{:?}", diff.edits()[4]);
    };
    let Node::Requirement { id, refinement, .. } = node else {
        panic!("{node:?}");
    };
    assert_eq!(*id, RequirementId::new(11));
    assert_eq!(
        refinement.map(|refinement| refinement.keyword()),
        Some("AND")
    );
}

#[test]
fn the_worked_example_diffs_the_same_from_every_format() {
    let expected = json(&slcr::diff(&canon(), &proposed()));
    for (format, source) in [
        (Format::Json, TODO_API_JSON),
        (Format::Toml, TODO_API_TOML),
        (Format::Yaml, TODO_API_YAML),
    ] {
        let base: SlcrRequirementsDocument = format
            .parse(Path::new("todo-api"), source.to_owned())
            .unwrap();
        assert!(slcr::diff(&base, &canon()).is_empty(), "{format}");
        assert_eq!(json(&slcr::diff(&base, &proposed())), expected, "{format}");
    }
}

#[test]
fn a_specification_absent_on_one_side_is_added_or_removed_whole() {
    let count = |diff: &Diff, kind: &str| {
        diff.edits()
            .iter()
            .filter(|edit| serde_json::to_value(edit).unwrap()["edit"] == kind)
            .count()
    };
    let added = Diff::added(&canon());
    assert_eq!(describe(&added.edits()[0]), "todo-api added");
    assert_eq!(count(&added, "specificationAdded"), 1);
    assert_eq!(count(&added, "nodeAdded"), 18);
    assert_eq!(count(&added, "edgeAdded"), 10);
    assert_eq!(added.edits().len(), 29);
    let removed = Diff::removed(&canon());
    assert_eq!(describe(&removed.edits()[0]), "todo-api removed");
    assert_eq!(count(&removed, "specificationRemoved"), 1);
    assert_eq!(count(&removed, "nodeRemoved"), 18);
    assert_eq!(count(&removed, "edgeRemoved"), 10);
    assert_eq!(removed.edits().len(), 29);

    // An empty specification still has a root section and a glossary.
    let empty = SlcrRequirementsDocument::new(
        SpecName::try_from("empty".to_owned()).unwrap(),
        Title::try_from("Empty".to_owned()).unwrap(),
    );
    let edits: Vec<String> = Diff::added(&empty).edits().iter().map(describe).collect();
    assert_eq!(
        edits,
        [
            "empty added",
            "SEC-001 added at the root",
            "SEC-002 added at the glossary",
        ]
    );
    assert!(slcr::diff(&empty, &empty).is_empty());
}

#[test]
fn a_node_whose_every_content_field_changed_is_suspected_of_id_reuse() {
    let rewritten = TODO_API_YAML
        .replace("title: GET reads an item", "title: Lists are archived")
        .replace(
            "The endpoint MUST accept GET to read an item.",
            "A list MUST be archived after a year.",
        );
    let rewritten: SlcrRequirementsDocument = Format::Yaml
        .parse(Path::new("spec.yaml"), rewritten)
        .unwrap();
    let diff = slcr::diff(&canon(), &rewritten);
    let node = NodeId::Requirement(RequirementId::new(3));
    assert_eq!(diff.warnings(), [Warning::SuspectedIdReuse { node }]);
    assert_eq!(
        serde_json::to_value(diff.warnings()).unwrap(),
        serde_json::json!([{ "code": "suspected-id-reuse", "node": "REQ-003" }])
    );

    // A new title alone is a rename.
    let renamed = TODO_API_YAML.replace("title: GET reads an item", "title: GET reads one item");
    let renamed: SlcrRequirementsDocument =
        Format::Yaml.parse(Path::new("spec.yaml"), renamed).unwrap();
    let diff = slcr::diff(&canon(), &renamed);
    assert_eq!(diff.edits().len(), 1);
    assert!(diff.warnings().is_empty());
}

#[test]
fn siblings_in_another_order_are_one_reorder_of_their_parent() {
    // REQ-009 and REQ-010 swap places under REQ-008.
    let swapped = TODO_API_YAML
        .replace("id: REQ-009", "id: REQ-TMP")
        .replace("id: REQ-010", "id: REQ-009")
        .replace("id: REQ-TMP", "id: REQ-010")
        .replace("title: Accepts OAuth tokens", "title: TMP")
        .replace("title: Accepts API keys", "title: Accepts OAuth tokens")
        .replace("title: TMP", "title: Accepts API keys")
        .replace("The API MAY accept OAuth tokens.", "TMP")
        .replace(
            "The API MAY accept API keys.",
            "The API MAY accept OAuth tokens.",
        )
        .replace("TMP", "The API MAY accept API keys.");
    let swapped: SlcrRequirementsDocument =
        Format::Yaml.parse(Path::new("spec.yaml"), swapped).unwrap();
    let diff = slcr::diff(&canon(), &swapped);
    let requirement = |n| NodeId::Requirement(RequirementId::new(n));
    assert_eq!(
        diff.edits(),
        [Edit::ChildrenReordered {
            parent: requirement(8),
            list: ChildList::Children,
            before: vec![requirement(9), requirement(10)],
            after: vec![requirement(10), requirement(9)],
        }]
    );
}

#[test]
fn diffs_serialize_as_slcr_diff_writes_them() {
    let reused = TODO_API_YAML
        .replace("title: GET reads an item", "title: Lists are archived")
        .replace(
            "The endpoint MUST accept GET to read an item.",
            "A list MUST be archived after a year.",
        );
    let dir = directory(&[
        ("todo-api.toml", TODO_API_TOML),
        ("todo-api.yaml", TODO_API_YAML),
        ("todo-api.proposed.yaml", PROPOSED_YAML),
        ("todo-api.reused.yaml", &reused),
    ]);
    let read = |path: &str, source: &str| -> SlcrRequirementsDocument {
        Format::Yaml
            .parse(Path::new(path), source.to_owned())
            .unwrap()
    };
    for (old, new, base, proposed) in [
        ("todo-api.toml", "todo-api.yaml", canon(), canon()),
        (
            "todo-api.yaml",
            "todo-api.proposed.yaml",
            canon(),
            proposed(),
        ),
        (
            "todo-api.proposed.yaml",
            "todo-api.yaml",
            proposed(),
            canon(),
        ),
        (
            "todo-api.yaml",
            "todo-api.reused.yaml",
            canon(),
            read("todo-api.reused.yaml", &reused),
        ),
    ] {
        let cli = slcr(dir.path(), &["diff", "--format", "json", old, new]);
        assert_eq!(json(&slcr::diff(&base, &proposed)), cli, "{old} {new}");
    }
}
