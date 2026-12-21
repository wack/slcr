//! A document as the diff compares it: each node's own fields and place,
//! the order of each list, and the set of edges.
//!
//! Every node type is read here by exhaustive destructuring, never with
//! `..`, so a field added to a node fails to compile until the diff
//! handles it.

use std::collections::{BTreeMap, BTreeSet};

use super::{Edge, Node, NodeId, Place, Specification};
use crate::spec::graph::{SlcrRequirementsDocument, SpecMetadata};
use crate::spec::id::RequirementId;
use crate::spec::node::{AcceptanceCriterion, Glossary, Requirement, Section, SectionChild, Term};

/// A list a node is in: one of the two slots, a parent's list, or the
/// glossary's terms. A node is moved exactly when its list differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum ListKey {
    Root,
    Glossary,
    Children(NodeId),
    AcceptanceCriteria(RequirementId),
    Terms,
}

impl Place {
    /// The list the place is in.
    pub(super) fn list(self) -> ListKey {
        match self {
            Self::Root => ListKey::Root,
            Self::Glossary => ListKey::Glossary,
            Self::Children { parent, .. } => ListKey::Children(parent),
            Self::AcceptanceCriteria { parent, .. } => ListKey::AcceptanceCriteria(parent),
            Self::Terms { .. } => ListKey::Terms,
        }
    }

    /// The place's index in its list; a slot has one place, 0.
    pub(super) fn index(self) -> usize {
        match self {
            Self::Root | Self::Glossary => 0,
            Self::Children { index, .. }
            | Self::AcceptanceCriteria { index, .. }
            | Self::Terms { index } => index,
        }
    }

    /// The place at `index` in `list`.
    pub(super) fn at(list: ListKey, index: usize) -> Self {
        match list {
            ListKey::Root => Self::Root,
            ListKey::Glossary => Self::Glossary,
            ListKey::Children(parent) => Self::Children { parent, index },
            ListKey::AcceptanceCriteria(parent) => Self::AcceptanceCriteria { parent, index },
            ListKey::Terms => Self::Terms { index },
        }
    }
}

/// A document, flattened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Flat {
    pub(super) specification: Specification,
    /// Every node, root and glossary included, with its place.
    pub(super) nodes: BTreeMap<NodeId, (Node, Place)>,
    /// The nodes of each list, in order. A list the document has no node
    /// in is absent.
    pub(super) lists: BTreeMap<ListKey, Vec<NodeId>>,
    pub(super) edges: BTreeSet<Edge>,
}

impl Flat {
    pub(super) fn of(document: &SlcrRequirementsDocument) -> Self {
        let SlcrRequirementsDocument {
            schema,
            format_version,
            spec,
            root,
            glossary,
        } = document;
        let SpecMetadata { name } = spec;
        let mut flat = Self {
            specification: Specification {
                schema: schema.clone(),
                format_version: *format_version,
                spec: SpecMetadata { name: name.clone() },
            },
            nodes: BTreeMap::new(),
            lists: BTreeMap::new(),
            edges: BTreeSet::new(),
        };
        flat.section(root, ListKey::Root);
        flat.glossary(glossary);
        flat
    }

    /// Record `node` as the next in `list`.
    fn place(&mut self, node: Node, list: ListKey) {
        let id = node.id();
        let members = self.lists.entry(list).or_default();
        let place = Place::at(list, members.len());
        members.push(id);
        self.nodes.insert(id, (node, place));
    }

    fn section(&mut self, section: &Section, list: ListKey) {
        let Section {
            id,
            title,
            body,
            uses_term,
            children,
        } = section;
        let source = NodeId::Section(*id);
        self.place(
            Node::Section {
                id: *id,
                title: title.clone(),
                body: body.clone(),
            },
            list,
        );
        self.edges.extend(
            uses_term
                .iter()
                .map(|&target| Edge::UsesTerm { source, target }),
        );
        for child in children {
            match child {
                SectionChild::Section(child) => self.section(child, ListKey::Children(source)),
                SectionChild::Requirement(child) => {
                    self.requirement(child, ListKey::Children(source));
                }
            }
        }
    }

    fn requirement(&mut self, requirement: &Requirement, list: ListKey) {
        let Requirement {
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
        } = requirement;
        let source = *id;
        self.place(
            Node::Requirement {
                id: *id,
                title: title.clone(),
                body: body.clone(),
                rationale: rationale.clone(),
                modality: *modality,
                refinement: *refinement,
            },
            list,
        );
        self.edges.extend(
            refines
                .iter()
                .map(|&target| Edge::Refines { source, target }),
        );
        self.edges.extend(
            depends_on
                .iter()
                .map(|&target| Edge::DependsOn { source, target }),
        );
        self.edges
            .extend(uses_term.iter().map(|&target| Edge::UsesTerm {
                source: source.into(),
                target,
            }));
        for criterion in acceptance_criteria {
            let AcceptanceCriterion { id, title, body } = criterion;
            self.place(
                Node::AcceptanceCriterion {
                    id: *id,
                    title: title.clone(),
                    body: body.clone(),
                },
                ListKey::AcceptanceCriteria(source),
            );
        }
        for child in children {
            self.requirement(child, ListKey::Children(source.into()));
        }
    }

    fn glossary(&mut self, glossary: &Glossary) {
        let Glossary {
            id,
            title,
            body,
            terms,
        } = glossary;
        self.place(
            Node::Section {
                id: *id,
                title: title.clone(),
                body: body.clone(),
            },
            ListKey::Glossary,
        );
        for term in terms {
            let Term {
                id,
                title,
                aliases,
                definition,
            } = term;
            self.place(
                Node::Term {
                    id: *id,
                    title: title.clone(),
                    aliases: aliases.clone(),
                    definition: definition.clone(),
                },
                ListKey::Terms,
            );
        }
    }
}
