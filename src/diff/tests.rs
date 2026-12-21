//! The diff's properties over generated specifications, and the cases they
//! rest on.
//!
//! The property tests run a fixed set of 1024 cases each, the same on
//! every run, so that CI is reproducible. `PROPTEST_RNG_SEED=<n>` and
//! `PROPTEST_CASES=<n>` run others.

use std::collections::BTreeSet;
use std::path::Path;

use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{RngSeed, TestRunner};

use super::apply::{apply, inverse};
use super::generate::{documents, pairs};
use super::{Diff, Edit, FieldChange, Node, NodeId, Place, Warning};
use crate::fs::format::Format;
use crate::spec::graph::SlcrRequirementsDocument;

const FORMATS: [Format; 3] = [Format::Json, Format::Toml, Format::Yaml];

fn config() -> ProptestConfig {
    let mut config = ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    if std::env::var_os("PROPTEST_RNG_SEED").is_none() {
        config.rng_seed = RngSeed::Fixed(2199);
    }
    if std::env::var_os("PROPTEST_CASES").is_none() {
        config.cases = 1024;
    }
    config
}

fn diff(base: &SlcrRequirementsDocument, proposed: &SlcrRequirementsDocument) -> Diff {
    Diff::between(base, proposed)
}

/// `document` in every format, byte for byte.
fn serialized(document: &SlcrRequirementsDocument) -> Vec<String> {
    FORMATS
        .iter()
        .map(|format| format.serialize(document).unwrap())
        .collect()
}

/// `document` written in `format` and read back.
fn reread(document: &SlcrRequirementsDocument, format: Format) -> SlcrRequirementsDocument {
    let source = format.serialize(document).unwrap();
    format.parse(Path::new("spec"), source).unwrap()
}

/// What makes an edit minimal: it changes something.
fn assert_minimal(edit: &Edit) {
    match edit {
        Edit::FieldChanged { change } => {
            let equal = match change {
                FieldChange::Schema { before, after } => before == after,
                FieldChange::SpecName { before, after } => before == after,
                FieldChange::Title { before, after, .. } => before == after,
                FieldChange::Body { before, after, .. } => before == after,
                FieldChange::Rationale { before, after, .. } => before == after,
                FieldChange::Modality { before, after, .. } => before == after,
                FieldChange::Refinement { before, after, .. } => before == after,
                FieldChange::Aliases { before, after, .. } => before == after,
                FieldChange::Definition { before, after, .. } => before == after,
            };
            assert!(!equal, "{change:?} changes nothing");
        }
        Edit::NodeMoved { from, to, .. } => {
            assert_ne!(from.list(), to.list(), "{edit:?} stays in its list");
        }
        Edit::ChildrenReordered { before, after, .. } => {
            assert_ne!(before, after, "{edit:?} keeps the order");
            let before: BTreeSet<_> = before.iter().collect();
            let after: BTreeSet<_> = after.iter().collect();
            assert_eq!(before, after, "a reorder has the same children both sides");
        }
        Edit::SpecificationAdded { .. }
        | Edit::SpecificationRemoved { .. }
        | Edit::NodeAdded { .. }
        | Edit::NodeRemoved { .. }
        | Edit::EdgeAdded { .. }
        | Edit::EdgeRemoved { .. } => {}
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn replaying_a_diff_on_its_base_gives_the_proposed_document(
        (base, proposed) in pairs()
    ) {
        let applied = apply(Some(&base), &diff(&base, &proposed)).expect("a document");
        prop_assert_eq!(&applied, &proposed);
        prop_assert_eq!(serialized(&applied), serialized(&proposed));
    }

    #[test]
    fn replaying_an_absent_side_adds_or_removes_the_whole_specification(
        document in documents()
    ) {
        let added = apply(None, &Diff::added(&document)).expect("a document");
        prop_assert_eq!(&added, &document);
        prop_assert_eq!(serialized(&added), serialized(&document));
        prop_assert_eq!(apply(Some(&document), &Diff::removed(&document)), None);
    }

    #[test]
    fn a_graph_read_from_any_format_diffs_to_nothing(document in documents()) {
        let toml = reread(&document, Format::Toml);
        let yaml = reread(&document, Format::Yaml);
        let json = reread(&document, Format::Json);
        prop_assert!(diff(&toml, &yaml).is_empty());
        prop_assert!(diff(&yaml, &json).is_empty());
        prop_assert!(diff(&document, &toml).is_empty());
        prop_assert!(diff(&toml, &yaml).warnings().is_empty());
    }

    #[test]
    fn the_same_documents_give_the_same_diff((base, proposed) in pairs()) {
        let first = diff(&base, &proposed);
        let second = diff(&base.clone(), &proposed.clone());
        prop_assert_eq!(&first, &second);
        prop_assert_eq!(
            serde_json::to_string(&first).unwrap(),
            serde_json::to_string(&second).unwrap()
        );
    }

    #[test]
    fn no_edit_changes_nothing((base, proposed) in pairs()) {
        let edits = diff(&base, &proposed);
        for edit in edits.edits() {
            assert_minimal(edit);
        }
        // Each fact is in one edit.
        let unique: BTreeSet<String> = edits
            .edits()
            .iter()
            .map(|edit| serde_json::to_string(edit).unwrap())
            .collect();
        prop_assert_eq!(unique.len(), edits.edits().len());
        prop_assert!(diff(&base, &base).is_empty());
    }

    #[test]
    fn diffing_the_other_way_gives_the_inverse_edits((base, proposed) in pairs()) {
        let forward = diff(&base, &proposed);
        let backward = diff(&proposed, &base);
        let inverted: Vec<Edit> = forward.edits().iter().map(inverse).collect();
        prop_assert_eq!(backward.edits(), inverted.as_slice());
        prop_assert_eq!(backward.warnings(), forward.warnings());
    }

    #[test]
    fn an_absent_side_inverts_the_other(document in documents()) {
        let added = Diff::added(&document);
        let inverted: Vec<Edit> = added.edits().iter().map(inverse).collect();
        let removed = Diff::removed(&document);
        prop_assert_eq!(removed.edits(), inverted.as_slice());
    }
}

/// The kind of an edit, as it serializes, with a field change's field.
fn kind(edit: &Edit) -> String {
    let value = serde_json::to_value(edit).unwrap();
    let kind = value["edit"].as_str().unwrap().to_owned();
    match edit {
        Edit::FieldChanged { change } => {
            let field = serde_json::to_value(change).unwrap()["field"].clone();
            format!("{kind} {}", field.as_str().unwrap())
        }
        Edit::NodeAdded { place, .. } | Edit::NodeRemoved { place, .. } => {
            let place = serde_json::to_value(place).unwrap()["in"].clone();
            format!("{kind} in {}", place.as_str().unwrap())
        }
        _ => kind,
    }
}

/// The generated pairs exercise every kind of edit and warning, or the
/// properties would hold of less than they claim.
#[test]
fn generated_pairs_hold_every_kind_of_edit() {
    let mut runner = TestRunner::deterministic();
    let strategy = pairs();
    let mut kinds = BTreeSet::new();
    let mut warned = false;
    for _ in 0..400 {
        let (base, proposed) = strategy.new_tree(&mut runner).unwrap().current();
        let diff = diff(&base, &proposed);
        kinds.extend(diff.edits().iter().map(kind));
        warned |= !diff.warnings().is_empty();
    }
    let expected = [
        "childrenReordered",
        "edgeAdded",
        "edgeRemoved",
        "fieldChanged $schema",
        "fieldChanged aliases",
        "fieldChanged body",
        "fieldChanged definition",
        "fieldChanged modality",
        "fieldChanged rationale",
        "fieldChanged refinement",
        "fieldChanged spec.name",
        "fieldChanged title",
        "nodeAdded in acceptanceCriteria",
        "nodeAdded in children",
        "nodeAdded in glossary",
        "nodeAdded in root",
        "nodeAdded in terms",
        "nodeMoved",
        "nodeRemoved in acceptanceCriteria",
        "nodeRemoved in children",
        "nodeRemoved in glossary",
        "nodeRemoved in root",
        "nodeRemoved in terms",
    ];
    let kinds: Vec<&str> = kinds.iter().map(String::as_str).collect();
    assert_eq!(kinds, expected);
    assert!(warned, "no pair warns of a reused ID");
}

// The cases the properties rest on.

const TODO_API: &str = include_str!("../../tests/fixtures/todo-api.spec.yaml");

fn todo_api() -> serde_json::Value {
    let document: SlcrRequirementsDocument = Format::Yaml
        .parse(Path::new("todo-api.spec.yaml"), TODO_API.to_owned())
        .unwrap();
    serde_json::to_value(document).unwrap()
}

fn read(value: serde_json::Value) -> SlcrRequirementsDocument {
    serde_json::from_value(value).unwrap()
}

#[test]
fn a_document_diffs_to_nothing_against_itself() {
    let document = read(todo_api());
    let diff = diff(&document, &document);
    assert!(diff.is_empty());
    assert!(diff.warnings().is_empty());
    assert_eq!(
        serde_json::to_value(&diff).unwrap(),
        serde_json::json!({ "edits": [], "warnings": [] })
    );
}

#[test]
fn a_child_inserted_before_its_siblings_reorders_nothing() {
    let base = todo_api();
    let mut proposed = base.clone();
    // A new section first under the root shifts every other child.
    proposed["root"]["children"].as_array_mut().unwrap().insert(
        0,
        serde_json::json!({ "kind": "section", "id": "SEC-007", "title": "New" }),
    );
    let diff = diff(&read(base), &read(proposed));
    assert_eq!(diff.edits().len(), 1, "{:?}", diff.edits());
    assert!(matches!(
        diff.edits()[0],
        Edit::NodeAdded {
            place: Place::Children { index: 0, .. },
            ..
        }
    ));
}

#[test]
fn swapped_siblings_are_one_reorder_of_their_parent() {
    let base = todo_api();
    let mut proposed = base.clone();
    let children = proposed["root"]["children"].as_array_mut().unwrap();
    children.swap(0, 3);
    let diff = diff(&read(base), &read(proposed));
    let section = |n| NodeId::Section(crate::SectionId::new(n));
    assert_eq!(
        diff.edits(),
        [Edit::ChildrenReordered {
            parent: section(1),
            list: super::ChildList::Children,
            before: vec![section(2), section(3), section(4), section(5)],
            after: vec![section(5), section(3), section(4), section(2)],
        }]
    );
}

#[test]
fn a_node_rewritten_whole_is_a_suspected_reuse() {
    let base = todo_api();
    let mut proposed = base.clone();
    let table = &mut proposed["root"]["children"][2]["children"][0];
    table["title"] = "Something else".into();
    table["body"] = "It MUST do something else.".into();
    let mut renamed = base.clone();
    renamed["root"]["children"][2]["children"][0]["title"] = "Renamed".into();
    let diff_reused = diff(&read(base.clone()), &read(proposed));
    assert_eq!(
        diff_reused.warnings(),
        [Warning::SuspectedIdReuse {
            node: NodeId::Requirement(crate::RequirementId::new(7))
        }]
    );
    // A title alone is not every content field.
    assert!(diff(&read(base), &read(renamed)).warnings().is_empty());
}

#[test]
fn a_node_whose_only_content_is_its_title_is_renamed_without_a_warning() {
    // SEC-003, "Controllers", has no body in either document.
    let base = todo_api();
    let mut proposed = base.clone();
    assert!(proposed["root"]["children"][1].get("body").is_none());
    proposed["root"]["children"][1]["title"] = "Handlers".into();
    let renamed = diff(&read(base), &read(proposed));
    assert!(matches!(
        renamed.edits(),
        [Edit::FieldChanged {
            change: FieldChange::Title { node, .. }
        }] if *node == NodeId::Section(crate::SectionId::new(3))
    ));
    assert!(renamed.warnings().is_empty());
}

#[test]
fn a_content_field_left_alike_is_no_reuse() {
    // REQ-007 gets the same rationale in both documents.
    let mut base = todo_api();
    base["root"]["children"][2]["children"][0]["rationale"] = "Items need storing.".into();
    let mut proposed = base.clone();
    let table = &mut proposed["root"]["children"][2]["children"][0];
    table["title"] = "Something else".into();
    table["body"] = "It MUST do something else.".into();
    let kept = diff(&read(base.clone()), &read(proposed.clone()));
    assert_eq!(kept.edits().len(), 2);
    assert!(kept.warnings().is_empty());
    // Changing the rationale as well changes every content field.
    proposed["root"]["children"][2]["children"][0]["rationale"] = "Something else again.".into();
    assert_eq!(
        diff(&read(base), &read(proposed)).warnings(),
        [Warning::SuspectedIdReuse {
            node: NodeId::Requirement(crate::RequirementId::new(7))
        }]
    );
}

#[test]
fn an_added_node_carries_its_own_fields_only() {
    let base = read(todo_api());
    let diff = Diff::added(&base);
    let nodes: Vec<&Node> = diff
        .edits()
        .iter()
        .filter_map(|edit| match edit {
            Edit::NodeAdded { node, .. } => Some(node),
            _ => None,
        })
        .collect();
    // Six sections, ten requirements, a criterion, and a term.
    assert_eq!(nodes.len(), 18);
    let endpoint = serde_json::to_value(nodes[6]).unwrap();
    assert_eq!(
        endpoint,
        serde_json::json!({
            "kind": "requirement",
            "id": "REQ-001",
            "title": "TodoListItem endpoint",
            "body": "There MUST be an endpoint for the TodoListItem resource.",
            "modality": "MUST",
            "refinement": "AND"
        })
    );
}
