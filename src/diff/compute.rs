//! Diffing two flattened documents.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::flat::{Flat, ListKey};
use super::{
    ChildList, Diff, Edge, Edit, FieldChange, Node, NodeId, Place, Specification, Warning,
};
use crate::spec::graph::{FormatVersion, SpecMetadata};
use crate::spec::text::Title;

/// The diff from `base` to `proposed`, either of which may be absent.
pub(super) fn diff(base: Option<&Flat>, proposed: Option<&Flat>) -> Diff {
    let mut edits = Vec::new();
    let mut warnings = Vec::new();
    specification(
        base.map(|flat| &flat.specification),
        proposed.map(|flat| &flat.specification),
        &mut edits,
    );

    // An absent specification has no nodes, lists, or edges.
    let (no_nodes, no_lists, no_edges) = (BTreeMap::new(), BTreeMap::new(), BTreeSet::new());
    let (base_nodes, base_lists, base_edges) = match base {
        Some(flat) => (&flat.nodes, &flat.lists, &flat.edges),
        None => (&no_nodes, &no_lists, &no_edges),
    };
    let (proposed_nodes, proposed_lists, proposed_edges) = match proposed {
        Some(flat) => (&flat.nodes, &flat.lists, &flat.edges),
        None => (&no_nodes, &no_lists, &no_edges),
    };

    nodes(base_nodes, proposed_nodes, &mut edits, &mut warnings);
    reorders(base_lists, proposed_lists, &mut edits);
    edits.extend(
        base_edges
            .difference(proposed_edges)
            .map(|&edge| Edit::EdgeRemoved { edge }),
    );
    edits.extend(
        proposed_edges
            .difference(base_edges)
            .map(|&edge| Edit::EdgeAdded { edge }),
    );

    edits.sort_by_key(key);
    Diff { edits, warnings }
}

/// The edits of the specification as a whole.
fn specification(
    base: Option<&Specification>,
    proposed: Option<&Specification>,
    edits: &mut Vec<Edit>,
) {
    let (base, proposed) = match (base, proposed) {
        (None, None) => return,
        (None, Some(specification)) => {
            let specification = specification.clone();
            return edits.push(Edit::SpecificationAdded { specification });
        }
        (Some(specification), None) => {
            let specification = specification.clone();
            return edits.push(Edit::SpecificationRemoved { specification });
        }
        (Some(base), Some(proposed)) => (base, proposed),
    };
    let Specification {
        schema,
        format_version,
        spec: SpecMetadata { name },
    } = base;
    let Specification {
        schema: after_schema,
        format_version: after_format_version,
        spec: SpecMetadata { name: after_name },
    } = proposed;
    if schema != after_schema {
        edits.push(Edit::FieldChanged {
            change: FieldChange::Schema {
                before: schema.clone(),
                after: after_schema.clone(),
            },
        });
    }
    // There is one format version. A second one needs a field edit here.
    match (format_version, after_format_version) {
        (FormatVersion::V1, FormatVersion::V1) => {}
    }
    if name != after_name {
        edits.push(Edit::FieldChanged {
            change: FieldChange::SpecName {
                before: name.clone(),
                after: after_name.clone(),
            },
        });
    }
}

/// The edits of each node, and the warnings.
fn nodes(
    base: &BTreeMap<NodeId, (Node, Place)>,
    proposed: &BTreeMap<NodeId, (Node, Place)>,
    edits: &mut Vec<Edit>,
    warnings: &mut Vec<Warning>,
) {
    let ids: BTreeSet<NodeId> = base.keys().chain(proposed.keys()).copied().collect();
    for id in ids {
        match (base.get(&id), proposed.get(&id)) {
            (Some((node, place)), None) => edits.push(Edit::NodeRemoved {
                node: node.clone(),
                place: *place,
            }),
            (None, Some((node, place))) => edits.push(Edit::NodeAdded {
                node: node.clone(),
                place: *place,
            }),
            (Some((before, from)), Some((after, to))) => {
                if from.list() != to.list() {
                    edits.push(Edit::NodeMoved {
                        node: id,
                        from: *from,
                        to: *to,
                    });
                }
                let mut fields = Fields {
                    edits,
                    content: 0,
                    changed: 0,
                };
                fields.compare(before, after);
                if fields.reused() {
                    warnings.push(Warning::SuspectedIdReuse { node: id });
                }
            }
            (None, None) => unreachable!("{id} is in one of the documents"),
        }
    }
}

/// The field edits of one node in both documents, and what changed of its
/// content.
struct Fields<'a> {
    edits: &'a mut Vec<Edit>,
    /// How many content fields the node has in either document.
    content: usize,
    /// How many of them changed.
    changed: usize,
}

/// Whether a field is the node's content, for [Warning::SuspectedIdReuse].
#[derive(Clone, Copy)]
enum Content {
    /// Not content: `modality` and `refinement`.
    No,
    /// Content the node has in at least one of the documents.
    Present,
    /// Content neither document gives the node.
    Absent,
}

impl Content {
    fn of<T>(before: &Option<T>, after: &Option<T>) -> Self {
        if before.is_some() || after.is_some() {
            Self::Present
        } else {
            Self::Absent
        }
    }

    fn of_list<T>(before: &[T], after: &[T]) -> Self {
        if before.is_empty() && after.is_empty() {
            Self::Absent
        } else {
            Self::Present
        }
    }
}

impl Fields<'_> {
    /// Compare one field, recording an edit if it changed.
    fn field<T: PartialEq + Clone>(
        &mut self,
        before: &T,
        after: &T,
        content: Content,
        change: impl FnOnce(T, T) -> FieldChange,
    ) {
        let changed = before != after;
        if let Content::Present = content {
            self.content += 1;
            self.changed += usize::from(changed);
        }
        if changed {
            let change = change(before.clone(), after.clone());
            self.edits.push(Edit::FieldChanged { change });
        }
    }

    /// Whether every content field changed, and there is more than the
    /// title.
    fn reused(&self) -> bool {
        self.content >= 2 && self.changed == self.content
    }

    /// Compare every own field of a node, by exhaustive destructuring.
    fn compare(&mut self, before: &Node, after: &Node) {
        match (before, after) {
            (
                Node::Section { id, title, body },
                Node::Section {
                    id: _,
                    title: after_title,
                    body: after_body,
                },
            ) => {
                let node = NodeId::Section(*id);
                self.title(node, title, after_title);
                self.field(body, after_body, Content::of(body, after_body), |b, a| {
                    FieldChange::Body {
                        node,
                        before: b,
                        after: a,
                    }
                });
            }
            (
                Node::Requirement {
                    id,
                    title,
                    body,
                    rationale,
                    modality,
                    refinement,
                },
                Node::Requirement {
                    id: _,
                    title: after_title,
                    body: after_body,
                    rationale: after_rationale,
                    modality: after_modality,
                    refinement: after_refinement,
                },
            ) => {
                let node = *id;
                self.title(node.into(), title, after_title);
                self.field(body, after_body, Content::Present, |b, a| {
                    FieldChange::Body {
                        node: node.into(),
                        before: Some(b),
                        after: Some(a),
                    }
                });
                let content = Content::of(rationale, after_rationale);
                self.field(rationale, after_rationale, content, |b, a| {
                    FieldChange::Rationale {
                        node,
                        before: b,
                        after: a,
                    }
                });
                self.field(modality, after_modality, Content::No, |b, a| {
                    FieldChange::Modality {
                        node,
                        before: b,
                        after: a,
                    }
                });
                self.field(refinement, after_refinement, Content::No, |b, a| {
                    FieldChange::Refinement {
                        node,
                        before: b,
                        after: a,
                    }
                });
            }
            (
                Node::AcceptanceCriterion { id, title, body },
                Node::AcceptanceCriterion {
                    id: _,
                    title: after_title,
                    body: after_body,
                },
            ) => {
                let node = NodeId::Criterion(*id);
                self.title(node, title, after_title);
                self.field(body, after_body, Content::Present, |b, a| {
                    FieldChange::Body {
                        node,
                        before: Some(b),
                        after: Some(a),
                    }
                });
            }
            (
                Node::Term {
                    id,
                    title,
                    aliases,
                    definition,
                },
                Node::Term {
                    id: _,
                    title: after_title,
                    aliases: after_aliases,
                    definition: after_definition,
                },
            ) => {
                let node = *id;
                self.title(node.into(), title, after_title);
                let content = Content::of_list(aliases, after_aliases);
                self.field(aliases, after_aliases, content, |b, a| {
                    FieldChange::Aliases {
                        node,
                        before: b,
                        after: a,
                    }
                });
                self.field(definition, after_definition, Content::Present, |b, a| {
                    FieldChange::Definition {
                        node,
                        before: b,
                        after: a,
                    }
                });
            }
            (before, after) => unreachable!(
                "{} and {} have one ID but are of different kinds",
                before.id(),
                after.id()
            ),
        }
    }

    fn title(&mut self, node: NodeId, before: &Title, after: &Title) {
        self.field(before, after, Content::Present, |b, a| FieldChange::Title {
            node,
            before: b,
            after: a,
        });
    }
}

/// The reorder of each list that is in both documents.
fn reorders(
    base: &BTreeMap<ListKey, Vec<NodeId>>,
    proposed: &BTreeMap<ListKey, Vec<NodeId>>,
    edits: &mut Vec<Edit>,
) {
    for (list, before) in base {
        let Some(after) = proposed.get(list) else {
            continue;
        };
        let (parent, list) = match *list {
            ListKey::Children(parent) => (parent, ChildList::Children),
            ListKey::AcceptanceCriteria(parent) => (parent.into(), ChildList::AcceptanceCriteria),
            // A slot holds one node, and vetting keeps the terms in ID
            // order, so neither has an order to change.
            ListKey::Root | ListKey::Glossary | ListKey::Terms => continue,
        };
        let in_before: HashSet<NodeId> = before.iter().copied().collect();
        let in_after: HashSet<NodeId> = after.iter().copied().collect();
        let before: Vec<NodeId> = before
            .iter()
            .copied()
            .filter(|id| in_after.contains(id))
            .collect();
        let after: Vec<NodeId> = after
            .iter()
            .copied()
            .filter(|id| in_before.contains(id))
            .collect();
        if before != after {
            edits.push(Edit::ChildrenReordered {
                parent,
                list,
                before,
                after,
            });
        }
    }
}

/// Where an edit comes in the fixed order: the specification's edits
/// first, then each node's, by ID. An edit and its inverse have one key.
fn key(edit: &Edit) -> (Option<NodeId>, u8, u8, Option<NodeId>) {
    match edit {
        Edit::SpecificationAdded { .. } | Edit::SpecificationRemoved { .. } => (None, 0, 0, None),
        Edit::FieldChanged { change } => {
            let (node, rank): (Option<NodeId>, u8) = match change {
                FieldChange::Schema { .. } => return (None, 1, 0, None),
                FieldChange::SpecName { .. } => return (None, 2, 0, None),
                FieldChange::Title { node, .. } => (Some(*node), 0),
                FieldChange::Body { node, .. } => (Some(*node), 1),
                FieldChange::Rationale { node, .. } => (Some((*node).into()), 2),
                FieldChange::Modality { node, .. } => (Some((*node).into()), 3),
                FieldChange::Refinement { node, .. } => (Some((*node).into()), 4),
                FieldChange::Aliases { node, .. } => (Some((*node).into()), 5),
                FieldChange::Definition { node, .. } => (Some((*node).into()), 6),
            };
            (node, 2, rank, None)
        }
        Edit::NodeAdded { node, .. } | Edit::NodeRemoved { node, .. } => {
            (Some(node.id()), 0, 0, None)
        }
        Edit::NodeMoved { node, .. } => (Some(*node), 1, 0, None),
        Edit::ChildrenReordered { parent, list, .. } => {
            let rank = match list {
                ChildList::Children => 0,
                ChildList::AcceptanceCriteria => 1,
            };
            (Some(*parent), 3, rank, None)
        }
        Edit::EdgeAdded { edge } | Edit::EdgeRemoved { edge } => {
            let rank = match edge {
                Edge::Refines { .. } => 0,
                Edge::DependsOn { .. } => 1,
                Edge::UsesTerm { .. } => 2,
            };
            (Some(edge.source()), 4, rank, Some(edge.target()))
        }
    }
}
