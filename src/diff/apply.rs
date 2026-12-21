//! Replaying a diff, and inverting one: support for the round-trip and
//! inversion tests, never a public way to change a document.
//!
//! A replay checks everything an edit claims of the base: the value a field
//! has before, the index a node leaves from, and that a node or edge it
//! adds isn't there yet. So a diff that replays to the proposed document
//! also describes its base exactly.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;

use super::flat::{Flat, ListKey};
use super::{ChildList, Diff, Edge, Edit, FieldChange, Node, NodeId, Place, Specification};
use crate::spec::graph::SlcrRequirementsDocument;
use crate::spec::node::{AcceptanceCriterion, Glossary, Requirement, Section, SectionChild, Term};

/// `diff` replayed on `base`, absent if the diff removes the
/// specification. Panics if an edit doesn't fit the base.
pub(crate) fn apply(
    base: Option<&SlcrRequirementsDocument>,
    diff: &Diff,
) -> Option<SlcrRequirementsDocument> {
    let (mut specification, mut nodes, mut lists, mut edges) = match base.map(Flat::of) {
        Some(Flat {
            specification,
            nodes,
            lists,
            edges,
        }) => {
            let nodes: BTreeMap<NodeId, Node> = nodes
                .into_iter()
                .map(|(id, (node, _))| (id, node))
                .collect();
            (Some(specification), nodes, lists, edges)
        }
        None => (None, BTreeMap::new(), BTreeMap::new(), BTreeSet::new()),
    };

    let mut leaving: Vec<(Place, NodeId)> = Vec::new();
    let mut arriving: Vec<(Place, NodeId)> = Vec::new();
    let mut reorders = Vec::new();
    for edit in diff.edits().iter().cloned() {
        match edit {
            Edit::SpecificationAdded {
                specification: added,
            } => {
                assert!(specification.is_none(), "the specification is added twice");
                specification = Some(added);
            }
            Edit::SpecificationRemoved {
                specification: removed,
            } => assert_eq!(specification.take(), Some(removed)),
            Edit::NodeAdded { node, place } => {
                let id = node.id();
                assert!(nodes.insert(id, node).is_none(), "{id} is already there");
                arriving.push((place, id));
            }
            Edit::NodeRemoved { node, place } => {
                let id = node.id();
                assert_eq!(nodes.remove(&id), Some(node));
                leaving.push((place, id));
            }
            Edit::NodeMoved { node, from, to } => {
                assert!(nodes.contains_key(&node), "{node} is moved but not there");
                assert_ne!(from.list(), to.list(), "{node} is moved within its list");
                leaving.push((from, node));
                arriving.push((to, node));
            }
            Edit::ChildrenReordered {
                parent,
                list,
                before,
                after,
            } => {
                let list = match (list, parent) {
                    (ChildList::Children, parent) => ListKey::Children(parent),
                    (ChildList::AcceptanceCriteria, NodeId::Requirement(parent)) => {
                        ListKey::AcceptanceCriteria(parent)
                    }
                    (ChildList::AcceptanceCriteria, parent) => {
                        panic!("{parent} has no acceptance criteria")
                    }
                };
                reorders.push((list, before, after));
            }
            Edit::FieldChanged { change } => change_field(&mut specification, &mut nodes, change),
            Edit::EdgeAdded { edge } => assert!(edges.insert(edge), "{edge:?} is already there"),
            Edit::EdgeRemoved { edge } => assert!(edges.remove(&edge), "{edge:?} is not there"),
        }
    }

    // From the highest index down, so that each is still the base's.
    leaving.sort_by_key(|(place, _)| Reverse(place.index()));
    for (place, id) in leaving {
        let members = lists.get_mut(&place.list()).expect("the list is there");
        assert_eq!(members.get(place.index()), Some(&id), "{place:?}");
        members.remove(place.index());
    }
    for (list, before, after) in reorders {
        let members = lists.entry(list).or_default();
        assert_eq!(*members, before, "{list:?} before its reorder");
        *members = after;
    }
    // From the lowest index up, so that each is the proposed document's.
    arriving.sort_by_key(|(place, _)| place.index());
    for (place, id) in arriving {
        let members = lists.entry(place.list()).or_default();
        assert!(place.index() <= members.len(), "{place:?} is past the end");
        members.insert(place.index(), id);
    }

    let Some(specification) = specification else {
        assert!(nodes.is_empty(), "nodes are left: {nodes:?}");
        assert!(edges.is_empty(), "edges are left: {edges:?}");
        assert!(lists.values().all(Vec::is_empty), "lists are left");
        return None;
    };
    let mut build = Build {
        nodes,
        lists,
        edges,
    };
    let document = build.document(specification);
    assert!(build.nodes.is_empty(), "unplaced: {:?}", build.nodes);
    assert!(build.edges.is_empty(), "from no node: {:?}", build.edges);
    Some(document)
}

/// Assert that `field` is `before`, and make it `after`.
#[track_caller]
fn replace<T: PartialEq + Debug>(field: &mut T, before: T, after: T) {
    assert_eq!(*field, before);
    assert_ne!(before, after, "a field edit that changes nothing");
    *field = after;
}

fn change_field(
    specification: &mut Option<Specification>,
    nodes: &mut BTreeMap<NodeId, Node>,
    change: FieldChange,
) {
    fn node(nodes: &mut BTreeMap<NodeId, Node>, id: NodeId) -> &mut Node {
        nodes.get_mut(&id).unwrap_or_else(|| panic!("no {id}"))
    }
    match change {
        FieldChange::Schema { before, after } => {
            let specification = specification.as_mut().expect("a specification");
            replace(&mut specification.schema, before, after);
        }
        FieldChange::SpecName { before, after } => {
            let specification = specification.as_mut().expect("a specification");
            replace(&mut specification.spec.name, before, after);
        }
        FieldChange::Title {
            node: id,
            before,
            after,
        } => match node(nodes, id) {
            Node::Section { title, .. }
            | Node::Requirement { title, .. }
            | Node::AcceptanceCriterion { title, .. }
            | Node::Term { title, .. } => replace(title, before, after),
        },
        FieldChange::Body {
            node: id,
            before,
            after,
        } => match node(nodes, id) {
            Node::Section { body, .. } => replace(body, before, after),
            Node::Requirement { body, .. } | Node::AcceptanceCriterion { body, .. } => {
                let (before, after) = (before.expect("a body"), after.expect("a body"));
                replace(body, before, after);
            }
            Node::Term { .. } => panic!("{id} has no body"),
        },
        FieldChange::Rationale {
            node: id,
            before,
            after,
        } => match node(nodes, id.into()) {
            Node::Requirement { rationale, .. } => replace(rationale, before, after),
            _ => panic!("{id} is not a requirement"),
        },
        FieldChange::Modality {
            node: id,
            before,
            after,
        } => match node(nodes, id.into()) {
            Node::Requirement { modality, .. } => replace(modality, before, after),
            _ => panic!("{id} is not a requirement"),
        },
        FieldChange::Refinement {
            node: id,
            before,
            after,
        } => match node(nodes, id.into()) {
            Node::Requirement { refinement, .. } => replace(refinement, before, after),
            _ => panic!("{id} is not a requirement"),
        },
        FieldChange::Aliases {
            node: id,
            before,
            after,
        } => match node(nodes, id.into()) {
            Node::Term { aliases, .. } => replace(aliases, before, after),
            _ => panic!("{id} is not a term"),
        },
        FieldChange::Definition {
            node: id,
            before,
            after,
        } => match node(nodes, id.into()) {
            Node::Term { definition, .. } => replace(definition, before, after),
            _ => panic!("{id} is not a term"),
        },
    }
}

/// A document built back from its flattened parts, each used once.
struct Build {
    nodes: BTreeMap<NodeId, Node>,
    lists: BTreeMap<ListKey, Vec<NodeId>>,
    edges: BTreeSet<Edge>,
}

impl Build {
    fn take(&mut self, id: NodeId) -> Node {
        self.nodes
            .remove(&id)
            .unwrap_or_else(|| panic!("{id} is placed twice, or not there"))
    }

    fn members(&mut self, list: ListKey) -> Vec<NodeId> {
        self.lists.remove(&list).unwrap_or_default()
    }

    /// The only node in a slot.
    fn slot(&mut self, list: ListKey) -> NodeId {
        match self.members(list).as_slice() {
            [id] => *id,
            other => panic!("{list:?} holds {other:?}"),
        }
    }

    /// The targets of the edges `pick` selects, in ID order, which is the
    /// order of the set.
    fn targets<T>(&mut self, pick: impl Fn(&Edge) -> Option<T>) -> Vec<T> {
        let mut targets = Vec::new();
        self.edges.retain(|edge| match pick(edge) {
            Some(target) => {
                targets.push(target);
                false
            }
            None => true,
        });
        targets
    }

    fn document(&mut self, specification: Specification) -> SlcrRequirementsDocument {
        let Specification {
            schema,
            format_version,
            spec,
        } = specification;
        let root = self.slot(ListKey::Root);
        let root = self.section(root);
        let glossary = self.slot(ListKey::Glossary);
        let glossary = self.glossary(glossary);
        SlcrRequirementsDocument {
            schema,
            format_version,
            spec,
            root,
            glossary,
        }
    }

    fn section(&mut self, id: NodeId) -> Section {
        let Node::Section { id, title, body } = self.take(id) else {
            panic!("{id} is not a section");
        };
        let source = NodeId::Section(id);
        let uses_term = self.targets(|edge| match *edge {
            Edge::UsesTerm {
                source: from,
                target,
            } if from == source => Some(target),
            _ => None,
        });
        let children = self
            .members(ListKey::Children(source))
            .into_iter()
            .map(|child| match child {
                NodeId::Section(_) => SectionChild::Section(self.section(child)),
                NodeId::Requirement(_) => SectionChild::Requirement(self.requirement(child)),
                other => panic!("{other} is a child of {source}"),
            })
            .collect();
        Section {
            id,
            title,
            body,
            uses_term,
            children,
        }
    }

    fn requirement(&mut self, id: NodeId) -> Requirement {
        let Node::Requirement {
            id,
            title,
            body,
            rationale,
            modality,
            refinement,
        } = self.take(id)
        else {
            panic!("{id} is not a requirement");
        };
        let refines = self.targets(|edge| match *edge {
            Edge::Refines { source, target } if source == id => Some(target),
            _ => None,
        });
        let depends_on = self.targets(|edge| match *edge {
            Edge::DependsOn { source, target } if source == id => Some(target),
            _ => None,
        });
        let uses_term = self.targets(|edge| match *edge {
            Edge::UsesTerm { source, target } if source == id.into() => Some(target),
            _ => None,
        });
        let acceptance_criteria = self
            .members(ListKey::AcceptanceCriteria(id))
            .into_iter()
            .map(|criterion| match self.take(criterion) {
                Node::AcceptanceCriterion { id, title, body } => {
                    AcceptanceCriterion { id, title, body }
                }
                other => panic!("{} is a criterion of {id}", other.id()),
            })
            .collect();
        let children = self
            .members(ListKey::Children(id.into()))
            .into_iter()
            .map(|child| self.requirement(child))
            .collect();
        Requirement {
            id,
            title,
            body,
            rationale,
            modality,
            refinement,
            refines,
            depends_on,
            uses_term,
            acceptance_criteria,
            children,
        }
    }

    fn glossary(&mut self, id: NodeId) -> Glossary {
        let Node::Section { id, title, body } = self.take(id) else {
            panic!("{id} is not a section");
        };
        let terms = self
            .members(ListKey::Terms)
            .into_iter()
            .map(|term| match self.take(term) {
                Node::Term {
                    id,
                    title,
                    aliases,
                    definition,
                } => Term {
                    id,
                    title,
                    aliases,
                    definition,
                },
                other => panic!("{} is in the glossary", other.id()),
            })
            .collect();
        Glossary {
            id,
            title,
            body,
            terms,
        }
    }
}

/// The edit that undoes `edit`: what diffing in the other direction gives.
pub(crate) fn inverse(edit: &Edit) -> Edit {
    match edit.clone() {
        Edit::SpecificationAdded { specification } => Edit::SpecificationRemoved { specification },
        Edit::SpecificationRemoved { specification } => Edit::SpecificationAdded { specification },
        Edit::NodeAdded { node, place } => Edit::NodeRemoved { node, place },
        Edit::NodeRemoved { node, place } => Edit::NodeAdded { node, place },
        Edit::NodeMoved { node, from, to } => Edit::NodeMoved {
            node,
            from: to,
            to: from,
        },
        Edit::ChildrenReordered {
            parent,
            list,
            before,
            after,
        } => Edit::ChildrenReordered {
            parent,
            list,
            before: after,
            after: before,
        },
        Edit::FieldChanged { change } => Edit::FieldChanged {
            change: match change {
                FieldChange::Schema { before, after } => FieldChange::Schema {
                    before: after,
                    after: before,
                },
                FieldChange::SpecName { before, after } => FieldChange::SpecName {
                    before: after,
                    after: before,
                },
                FieldChange::Title {
                    node,
                    before,
                    after,
                } => FieldChange::Title {
                    node,
                    before: after,
                    after: before,
                },
                FieldChange::Body {
                    node,
                    before,
                    after,
                } => FieldChange::Body {
                    node,
                    before: after,
                    after: before,
                },
                FieldChange::Rationale {
                    node,
                    before,
                    after,
                } => FieldChange::Rationale {
                    node,
                    before: after,
                    after: before,
                },
                FieldChange::Modality {
                    node,
                    before,
                    after,
                } => FieldChange::Modality {
                    node,
                    before: after,
                    after: before,
                },
                FieldChange::Refinement {
                    node,
                    before,
                    after,
                } => FieldChange::Refinement {
                    node,
                    before: after,
                    after: before,
                },
                FieldChange::Aliases {
                    node,
                    before,
                    after,
                } => FieldChange::Aliases {
                    node,
                    before: after,
                    after: before,
                },
                FieldChange::Definition {
                    node,
                    before,
                    after,
                } => FieldChange::Definition {
                    node,
                    before: after,
                    after: before,
                },
            },
        },
        Edit::EdgeAdded { edge } => Edit::EdgeRemoved { edge },
        Edit::EdgeRemoved { edge } => Edit::EdgeAdded { edge },
    }
}
