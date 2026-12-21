//! What changed between two revisions of a specification, as a list of
//! typed edits: the [Diff].
//!
//! [crate::diff()] diffs two vetted documents, the base and the proposed.
//! Nodes are matched by ID, which SLCR never renumbers or reuses, so the
//! diff is a lookup and a comparison: no similarity is guessed. A
//! specification absent on one side has its own constructors,
//! [Diff::added] and [Diff::removed]. An empty document is not absence: it
//! still has a root section and a glossary.
//!
//! Each fact is in exactly one [Edit], and no edit refers to another:
//!
//! - [Edit::NodeAdded] and [Edit::NodeRemoved] hold the node's own fields
//!   ([Node]), its parent, and its index in that parent's list ([Place]).
//!   Its edges, child requirements, and acceptance criteria are edits of
//!   their own.
//! - [Edit::FieldChanged] holds a field's value before and after
//!   ([FieldChange]); an optional field is set when it has no value before,
//!   and unset when it has none after. `aliases` is compared as an ordered
//!   list, and a changed `spec.name` is a field edit.
//! - [Edit::NodeMoved] holds a node's old and new place, when its parent's
//!   list differs.
//! - [Edit::ChildrenReordered] holds, for one parent's list, the order
//!   before and after of the children in that list in both documents.
//! - [Edit::EdgeAdded] and [Edit::EdgeRemoved] hold the relation, source,
//!   and target of a `refines`, `dependsOn`, or `usesTerm` edge ([Edge]),
//!   also when its source node is added or removed. Those arrays are kept
//!   in ID order, so they are compared as sets.
//!
//! The diff stands on its own: replaying its edits on the base gives the
//! proposed document without reading it (see [Diff]).

use std::fmt::{self, Display};

use miette::Diagnostic;
use serde::{Serialize, Serializer};
use thiserror::Error;

use crate::spec::graph::{FormatVersion, SlcrRequirementsDocument, SpecMetadata};
use crate::spec::id::{CriterionId, DependencyId, RequirementId, SectionId, TermId};
use crate::spec::node::{Modality, Refinement};
use crate::spec::text::{Markdown, SpecName, Title};

#[cfg(test)]
mod apply;
mod compute;
mod flat;
#[cfg(test)]
mod generate;
#[cfg(test)]
mod tests;

/// What changed between two revisions of a specification: a list of typed
/// edits, in a fixed order, and warnings.
///
/// A `Diff` is only made by diffing documents, with [crate::diff()],
/// [Diff::added], or [Diff::removed], so holding one is proof that it
/// describes its two documents. It serializes as JSON, as an object with
/// `edits` and `warnings`.
///
/// # Order
///
/// The same two documents always give the same list. Edits of the
/// specification as a whole come first ([Edit::SpecificationAdded] or
/// [Edit::SpecificationRemoved], then `$schema`, then `spec.name`), then
/// the edits of each node in ID order (sections, requirements, acceptance
/// criteria, then terms, each by number). A node's edits are its addition
/// or removal, its move, its fields in the order the format lists them,
/// the reorders of its lists (`children`, then `acceptanceCriteria`), and
/// the edges it is the source of (`refines`, `dependsOn`, then `usesTerm`,
/// each by target). Diffing in the other direction gives the inverse of
/// each edit, in the same order.
///
/// # Replaying
///
/// A removed node's place, and a moved node's `from`, are in the base
/// document; an added node's place, and a moved node's `to`, are in the
/// proposed one. To replay a diff on the base, take every removed and every
/// moved node out of its list, put each reordered list in its `after`
/// order, then put every added and moved node in at its index, in
/// increasing order of index, and change the fields and edges the diff
/// names. Glossary terms are kept in ID order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "schemars",
    schemars(
        rename = "Diff",
        deny_unknown_fields,
        description = "What changed between two revisions of a specification: its edits, in a fixed order, and its warnings."
    )
)]
pub struct Diff {
    /// The edits, in their fixed order.
    edits: Vec<Edit>,
    /// Warnings of suspected ID reuse, in ID order.
    warnings: Vec<Warning>,
}

impl Diff {
    /// The diff from no specification to `proposed`: the specification is
    /// added, and so is each of its nodes and edges.
    pub fn added(proposed: &SlcrRequirementsDocument) -> Self {
        compute::diff(None, Some(&flat::Flat::of(proposed)))
    }

    /// The diff from `base` to no specification: the specification is
    /// removed, and so is each of its nodes and edges.
    pub fn removed(base: &SlcrRequirementsDocument) -> Self {
        compute::diff(Some(&flat::Flat::of(base)), None)
    }

    /// The diff from `base` to `proposed`, two revisions of one
    /// specification. [crate::diff()] calls this.
    pub(crate) fn between(
        base: &SlcrRequirementsDocument,
        proposed: &SlcrRequirementsDocument,
    ) -> Self {
        compute::diff(Some(&flat::Flat::of(base)), Some(&flat::Flat::of(proposed)))
    }

    /// The edits, in their fixed order.
    pub fn edits(&self) -> &[Edit] {
        &self.edits
    }

    /// The warnings, in ID order of the node each names.
    pub fn warnings(&self) -> &[Warning] {
        &self.warnings
    }

    /// Whether the two documents are the same: there are no edits, and so
    /// no warnings.
    pub fn is_empty(&self) -> bool {
        self.edits.is_empty()
    }
}

/// One atomic change between the base and the proposed document.
///
/// It serializes as an object whose `edit` names the kind of change in
/// camelCase, e.g. `nodeAdded`, alongside the variant's fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "schemars",
    schemars(
        rename = "DiffEdit",
        deny_unknown_fields,
        description = "One atomic change between two revisions of a specification: an object whose `edit` names the kind of change, alongside the change's fields."
    )
)]
#[serde(
    tag = "edit",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Edit {
    /// The specification is absent in the base document, in the diff that
    /// adds it.
    SpecificationAdded { specification: Specification },
    /// The specification is absent in the proposed document, in the diff
    /// that removes it.
    SpecificationRemoved { specification: Specification },
    /// A node only the proposed document has, at its place there.
    NodeAdded { node: Node, place: Place },
    /// A node only the base document has, at its place there.
    NodeRemoved { node: Node, place: Place },
    /// A node in both documents whose parent's list differs: `from` is its
    /// place in the base document, `to` in the proposed one.
    NodeMoved {
        node: NodeId,
        from: Place,
        to: Place,
    },
    /// A list of `parent` that is in both documents, whose children in it
    /// in both are in another order: `before` in the base document,
    /// `after` in the proposed one. Children added to it, removed from it,
    /// or moved into or out of it are left out of both.
    ChildrenReordered {
        parent: NodeId,
        #[serde(rename = "in")]
        list: ChildList,
        before: Vec<NodeId>,
        after: Vec<NodeId>,
    },
    /// A field of the specification, or of a node in both documents, with
    /// another value.
    FieldChanged { change: FieldChange },
    /// An edge only the proposed document has.
    EdgeAdded { edge: Edge },
    /// An edge only the base document has.
    EdgeRemoved { edge: Edge },
}

/// The fields of a specification as a whole, which the edits that add and
/// remove it hold, named as the document names them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "schemars",
    schemars(
        rename = "DiffSpecification",
        deny_unknown_fields,
        transform = crate::schema::omitted_not_null
    )
)]
#[serde(rename_all = "camelCase")]
pub struct Specification {
    /// The JSON Schema the document claims to conform to.
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    /// The version of the serialization format.
    pub format_version: FormatVersion,
    /// Facts about the specification as a whole: its name.
    pub spec: SpecMetadata,
}

/// The ID of a node of any kind, written as its own ID is, e.g. `REQ-042`.
///
/// IDs order by kind (sections, requirements, acceptance criteria, then
/// terms), then by number.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NodeId {
    Section(SectionId),
    Requirement(RequirementId),
    Criterion(CriterionId),
    Term(TermId),
}

impl Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Section(id) => Display::fmt(id, f),
            Self::Requirement(id) => Display::fmt(id, f),
            Self::Criterion(id) => Display::fmt(id, f),
            Self::Term(id) => Display::fmt(id, f),
        }
    }
}

impl fmt::Debug for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Display::fmt(self, f)
    }
}

impl Serialize for NodeId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl From<SectionId> for NodeId {
    fn from(id: SectionId) -> Self {
        Self::Section(id)
    }
}

impl From<RequirementId> for NodeId {
    fn from(id: RequirementId) -> Self {
        Self::Requirement(id)
    }
}

impl From<CriterionId> for NodeId {
    fn from(id: CriterionId) -> Self {
        Self::Criterion(id)
    }
}

impl From<TermId> for NodeId {
    fn from(id: TermId) -> Self {
        Self::Term(id)
    }
}

impl From<DependencyId> for NodeId {
    fn from(id: DependencyId) -> Self {
        match id {
            DependencyId::Section(id) => Self::Section(id),
            DependencyId::Requirement(id) => Self::Requirement(id),
        }
    }
}

/// A node's ID is any kind's ID, in the spelling each has.
#[cfg(feature = "schemars")]
impl schemars::JsonSchema for NodeId {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "NodeId".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        concat!(module_path!(), "::NodeId").into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        use crate::spec::id::{Kind, kind};

        let alternatives = [
            <kind::Section as Kind>::PREFIX,
            <kind::Requirement as Kind>::PREFIX,
            <kind::Criterion as Kind>::PREFIX,
            <kind::Term as Kind>::PREFIX,
        ]
        .map(crate::schema::id);
        crate::schema::string(
            "The ID of a node of any kind: `SEC-`, `REQ-`, `AC-`, or `TERM-` and then three \
             digits, or four or more without a leading zero, of a number up to 4294967295.",
            &format!("^(?:{})$", alternatives.join("|")),
        )
    }
}

/// A node's own fields: those a node edit records. Its edges, child
/// requirements, and acceptance criteria are edits of their own, and so
/// are a section's children and the glossary's terms.
///
/// It serializes as the node is written in the document, `kind` included,
/// without those fields. The root section and the glossary are sections.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "schemars",
    schemars(
        rename = "DiffNode",
        deny_unknown_fields,
        transform = crate::schema::omitted_not_null,
        description = "A node's own fields, as the document writes them, `kind` included: not its edges, its children, its acceptance criteria, or the glossary's terms."
    )
)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Node {
    Section {
        id: SectionId,
        title: Title,
        #[serde(skip_serializing_if = "Option::is_none")]
        body: Option<Markdown>,
    },
    Requirement {
        id: RequirementId,
        title: Title,
        body: Markdown,
        #[serde(skip_serializing_if = "Option::is_none")]
        rationale: Option<Markdown>,
        modality: Modality,
        #[serde(skip_serializing_if = "Option::is_none")]
        refinement: Option<Refinement>,
    },
    AcceptanceCriterion {
        id: CriterionId,
        title: Title,
        body: Markdown,
    },
    Term {
        id: TermId,
        title: Title,
        #[cfg_attr(
            feature = "schemars",
            schemars(default, extend("minItems" = 1, "uniqueItems" = true))
        )]
        #[serde(skip_serializing_if = "Vec::is_empty")]
        aliases: Vec<Title>,
        definition: Markdown,
    },
}

impl Node {
    /// The node's ID.
    pub fn id(&self) -> NodeId {
        match self {
            Self::Section { id, .. } => NodeId::Section(*id),
            Self::Requirement { id, .. } => NodeId::Requirement(*id),
            Self::AcceptanceCriterion { id, .. } => NodeId::Criterion(*id),
            Self::Term { id, .. } => NodeId::Term(*id),
        }
    }
}

/// Where a node is in a document: the root section, the glossary, or an
/// index in its parent's list, counted from 0.
///
/// It serializes as an object whose `in` names the field of the document
/// that holds the node: `root`, `glossary`, `children`,
/// `acceptanceCriteria`, or `terms`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "schemars",
    schemars(
        rename = "DiffPlace",
        deny_unknown_fields,
        description = "Where a node is in a document: an object whose `in` names the field that holds it (`root`, `glossary`, `children`, `acceptanceCriteria`, or `terms`), with the parent that has the list and the node's index in it, counted from 0."
    )
)]
#[serde(tag = "in", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Place {
    /// The document's root section.
    Root,
    /// The document's glossary.
    Glossary,
    /// The `children` of a section or a requirement.
    Children { parent: NodeId, index: usize },
    /// The `acceptanceCriteria` of a requirement.
    AcceptanceCriteria { parent: RequirementId, index: usize },
    /// The glossary's `terms`, which are in ID order. A term's parent is
    /// the document's glossary, whichever section holds that role, so no
    /// parent ID is recorded.
    Terms { index: usize },
}

/// One of the two lists a requirement has, and the one a section has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schemars", schemars(rename = "DiffList"))]
#[serde(rename_all = "camelCase")]
pub enum ChildList {
    /// The `children` of a section or a requirement.
    Children,
    /// The `acceptanceCriteria` of a requirement.
    AcceptanceCriteria,
}

/// A field with another value in the proposed document than in the base.
///
/// It serializes as an object whose `field` names the field as the
/// document does (`$schema` and `spec.name` for the specification's), with
/// the node it belongs to and its value `before` and `after`. An optional
/// field without a value on one side leaves that side out: it is set, or
/// unset. A requirement's and a criterion's `body` is never unset.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "schemars",
    schemars(
        rename = "FieldChange",
        deny_unknown_fields,
        transform = crate::schema::omitted_not_null,
        description = "A field with another value in the proposed document than in the base: an object whose `field` names it as the document does, with the node it belongs to and its value `before` and `after`. An optional field without a value on one side leaves that side out."
    )
)]
#[serde(
    tag = "field",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum FieldChange {
    /// The specification's `$schema`.
    #[serde(rename = "$schema")]
    Schema {
        #[serde(skip_serializing_if = "Option::is_none")]
        before: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        after: Option<String>,
    },
    /// The specification's `spec.name`.
    #[serde(rename = "spec.name")]
    SpecName { before: SpecName, after: SpecName },
    /// A node's `title`.
    Title {
        node: NodeId,
        before: Title,
        after: Title,
    },
    /// A node's `body`: a section's is optional.
    Body {
        node: NodeId,
        #[serde(skip_serializing_if = "Option::is_none")]
        before: Option<Markdown>,
        #[serde(skip_serializing_if = "Option::is_none")]
        after: Option<Markdown>,
    },
    /// A requirement's `rationale`.
    Rationale {
        node: RequirementId,
        #[serde(skip_serializing_if = "Option::is_none")]
        before: Option<Markdown>,
        #[serde(skip_serializing_if = "Option::is_none")]
        after: Option<Markdown>,
    },
    /// A requirement's `modality`.
    Modality {
        node: RequirementId,
        before: Modality,
        after: Modality,
    },
    /// A requirement's `refinement`, which it has exactly when another
    /// requirement refines it.
    Refinement {
        node: RequirementId,
        #[serde(skip_serializing_if = "Option::is_none")]
        before: Option<Refinement>,
        #[serde(skip_serializing_if = "Option::is_none")]
        after: Option<Refinement>,
    },
    /// A term's `aliases`, in their order: an empty list is no aliases.
    Aliases {
        node: TermId,
        #[cfg_attr(
            feature = "schemars",
            schemars(default, extend("minItems" = 1, "uniqueItems" = true))
        )]
        #[serde(skip_serializing_if = "Vec::is_empty")]
        before: Vec<Title>,
        #[cfg_attr(
            feature = "schemars",
            schemars(default, extend("minItems" = 1, "uniqueItems" = true))
        )]
        #[serde(skip_serializing_if = "Vec::is_empty")]
        after: Vec<Title>,
    },
    /// A term's `definition`.
    Definition {
        node: TermId,
        before: Markdown,
        after: Markdown,
    },
}

/// A cross edge: a `refines`, `dependsOn`, or `usesTerm` entry of its
/// source node.
///
/// It serializes as an object whose `relation` names the field, with the
/// source and the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "schemars",
    schemars(
        rename = "DiffEdge",
        deny_unknown_fields,
        description = "A cross edge: an object whose `relation` names the field of its source that holds it (`refines`, `dependsOn`, or `usesTerm`), with the source and the target."
    )
)]
#[serde(
    tag = "relation",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Edge {
    /// The source helps satisfy the target.
    Refines {
        source: RequirementId,
        target: RequirementId,
    },
    /// The source needs the target to be understood or implemented.
    DependsOn {
        source: RequirementId,
        target: DependencyId,
    },
    /// The source's slice pulls in the target's definition. The source is
    /// a section or a requirement.
    UsesTerm { source: NodeId, target: TermId },
}

impl Edge {
    /// The node whose field holds the edge.
    pub fn source(&self) -> NodeId {
        match *self {
            Self::Refines { source, .. } | Self::DependsOn { source, .. } => source.into(),
            Self::UsesTerm { source, .. } => source,
        }
    }

    /// The node the edge names.
    pub fn target(&self) -> NodeId {
        match *self {
            Self::Refines { target, .. } => target.into(),
            Self::DependsOn { target, .. } => target.into(),
            Self::UsesTerm { target, .. } => target.into(),
        }
    }
}

/// Something about a diff that may be a mistake in the proposed document.
///
/// It serializes as an object whose `code` names it in kebab-case, e.g.
/// `suspected-id-reuse`, alongside its fields.
#[derive(Clone, Debug, Error, Diagnostic, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "schemars",
    schemars(
        rename = "DiffWarning",
        deny_unknown_fields,
        description = "Something about a diff that may be a mistake in the proposed document: an object whose `code` names it in kebab-case, alongside its fields."
    )
)]
#[serde(
    tag = "code",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum Warning {
    /// A node in both documents whose every content field changed. Its
    /// content fields are its `title` and each of `body`, `rationale`,
    /// `definition`, and `aliases` that either document gives it; a
    /// requirement's `modality` and `refinement` are not content. A field
    /// present and unchanged, such as a rationale both documents give
    /// alike, means no warning. A node whose only content field is its
    /// title, such as a section with no body in either document, never
    /// warns, so renaming it is not reported. IDs are never reused, so
    /// this is most likely an unrelated node written under the old one's
    /// ID.
    #[error("every content field of {node} changed; was its ID reused for another node?")]
    #[diagnostic(
        severity(Warning),
        help("IDs are never reused: give a new node the next free ID instead")
    )]
    SuspectedIdReuse { node: NodeId },
}
