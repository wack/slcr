//! Generated specifications for the property tests: every document vets,
//! and pairs share most of their IDs, so that their diffs hold every kind of
//! edit.
//!
//! A document is built from a tape of numbers, each a choice. A pair is two
//! tapes that differ in a few choices, or two unrelated tapes. Proptest
//! shrinks a tape toward fewer, smaller numbers, which build smaller
//! documents.

use std::collections::BTreeMap;

use proptest::prelude::*;

use crate::spec::graph::{FormatVersion, SCHEMA_URL, SlcrRequirementsDocument, SpecMetadata};
use crate::spec::id::{CriterionId, DependencyId, RequirementId, SectionId, TermId};
use crate::spec::node::{
    AcceptanceCriterion, Glossary, Modality, Refinement, Requirement, Section, SectionChild, Term,
};
use crate::spec::text::{Markdown, SpecName, Title};

/// How many IDs of each kind a document draws from. Few, so that two
/// documents share most of theirs.
const SECTIONS: u32 = 6;
const REQUIREMENTS: u32 = 9;
const CRITERIA: u32 = 5;
const TERMS: u32 = 4;

/// The longest tape a document reads.
const TAPE: usize = 300;

/// The choices a document is built from: once they run out, each is 0.
struct Tape<'a> {
    numbers: &'a [u32],
    at: usize,
}

impl Tape<'_> {
    /// A choice among `count`.
    fn pick(&mut self, count: usize) -> usize {
        let number = self.numbers.get(self.at).copied().unwrap_or(0);
        self.at += 1;
        number as usize % count
    }

    /// One of `options`.
    fn one_of<T: Clone>(&mut self, options: &[T]) -> T {
        options[self.pick(options.len())].clone()
    }

    /// A choice that is true one time in `count`.
    fn one_in(&mut self, count: usize) -> bool {
        self.pick(count) == 0
    }
}

fn title(text: &str) -> Title {
    Title::try_from(text.to_owned()).expect("a valid title")
}

fn markdown(text: &str) -> Markdown {
    Markdown::try_from(text.to_owned()).expect("valid Markdown")
}

/// A child of a section, by number.
#[derive(Clone, Copy)]
enum Child {
    Section(u32),
    Requirement(u32),
}

/// A document's shape: what contains what, in order.
#[derive(Default)]
struct Shape {
    sections: BTreeMap<u32, Vec<Child>>,
    requirements: BTreeMap<u32, Vec<u32>>,
    criteria: BTreeMap<u32, Vec<u32>>,
}

/// The numbers of `pool` in an order the tape chooses.
fn shuffled(tape: &mut Tape<'_>, mut pool: Vec<u32>) -> Vec<u32> {
    let mut order = Vec::new();
    while !pool.is_empty() {
        order.push(pool.remove(tape.pick(pool.len())));
    }
    order
}

/// The document `numbers` builds.
fn document(numbers: &[u32]) -> SlcrRequirementsDocument {
    let tape = &mut Tape { numbers, at: 0 };
    let schema = tape.one_of(&[
        Some(SCHEMA_URL.to_owned()),
        None,
        Some("https://example.com/spec.json".to_owned()),
    ]);
    let name = SpecName::try_from(tape.one_of(&["shop", "store"]).to_owned()).expect("a name");

    // The root and the glossary, then which other nodes there are.
    let all_sections: Vec<u32> = (1..=SECTIONS).collect();
    let root = all_sections[tape.pick(all_sections.len())];
    let others: Vec<u32> = all_sections.into_iter().filter(|&n| n != root).collect();
    let glossary = others[tape.pick(others.len())];
    let sections: Vec<u32> = others
        .into_iter()
        .filter(|&n| n != glossary && !tape.one_in(3))
        .collect();
    let requirements: Vec<u32> = (1..=REQUIREMENTS).filter(|_| !tape.one_in(4)).collect();
    let criteria: Vec<u32> = (1..=CRITERIA).filter(|_| !tape.one_in(2)).collect();
    let terms: Vec<u32> = (1..=TERMS).filter(|_| !tape.one_in(2)).collect();

    // Where each is: under a node placed before it, at any index.
    let mut shape = Shape::default();
    shape.sections.insert(root, Vec::new());
    for section in shuffled(tape, sections) {
        let parents: Vec<u32> = shape.sections.keys().copied().collect();
        let siblings = shape
            .sections
            .get_mut(&tape.one_of(&parents))
            .expect("a placed section");
        siblings.insert(tape.pick(siblings.len() + 1), Child::Section(section));
        shape.sections.insert(section, Vec::new());
    }
    for requirement in shuffled(tape, requirements.clone()) {
        let parents: Vec<u32> = shape.requirements.keys().copied().collect();
        if !parents.is_empty() && tape.one_in(2) {
            let siblings = shape
                .requirements
                .get_mut(&tape.one_of(&parents))
                .expect("a placed requirement");
            siblings.insert(tape.pick(siblings.len() + 1), requirement);
        } else {
            let parents: Vec<u32> = shape.sections.keys().copied().collect();
            let siblings = shape
                .sections
                .get_mut(&tape.one_of(&parents))
                .expect("a placed section");
            siblings.insert(
                tape.pick(siblings.len() + 1),
                Child::Requirement(requirement),
            );
        }
        shape.requirements.insert(requirement, Vec::new());
    }
    if !requirements.is_empty() {
        for criterion in shuffled(tape, criteria) {
            let siblings = shape
                .criteria
                .entry(tape.one_of(&requirements))
                .or_default();
            siblings.insert(tape.pick(siblings.len() + 1), criterion);
        }
    }

    // The edges: each requirement refines and depends on requirements
    // numbered lower only, so neither relation has a cycle.
    let section_ids: Vec<u32> = shape.sections.keys().copied().chain([glossary]).collect();
    let mut refines: BTreeMap<u32, Vec<RequirementId>> = BTreeMap::new();
    let mut depends_on: BTreeMap<u32, Vec<DependencyId>> = BTreeMap::new();
    let mut requirement_terms: BTreeMap<u32, Vec<TermId>> = BTreeMap::new();
    for &requirement in &requirements {
        let lower = requirements.iter().filter(|&&n| n < requirement);
        let targets = lower.clone().filter(|_| tape.one_in(3));
        refines.insert(
            requirement,
            targets.map(|&n| RequirementId::new(n)).collect(),
        );
        let mut dependencies: Vec<DependencyId> = section_ids
            .iter()
            .filter(|_| tape.one_in(6))
            .map(|&n| DependencyId::Section(SectionId::new(n)))
            .collect();
        dependencies.extend(
            lower
                .filter(|_| tape.one_in(4))
                .map(|&n| DependencyId::Requirement(RequirementId::new(n))),
        );
        dependencies.sort();
        depends_on.insert(requirement, dependencies);
        let used = terms.iter().filter(|_| tape.one_in(4));
        requirement_terms.insert(requirement, used.map(|&n| TermId::new(n)).collect());
    }
    let mut section_terms: BTreeMap<u32, Vec<TermId>> = BTreeMap::new();
    for &section in shape.sections.keys() {
        let used = terms.iter().filter(|_| tape.one_in(5));
        section_terms.insert(section, used.map(|&n| TermId::new(n)).collect());
    }
    let mut refined: BTreeMap<u32, Refinement> = BTreeMap::new();
    for target in refines.values().flatten() {
        refined.insert(target.number(), Refinement::And);
    }
    for refinement in refined.values_mut() {
        *refinement = tape.one_of(&[Refinement::And, Refinement::Or, Refinement::Xor]);
    }

    let mut build = Build {
        tape,
        shape,
        refines,
        depends_on,
        requirement_terms,
        section_terms,
        refined,
    };
    let root = build.section(root);
    let glossary = Glossary {
        id: SectionId::new(glossary),
        title: title(build.tape.one_of(&["Glossary", "Terms"])),
        body: build.tape.one_of(&[None, Some(markdown("Words we use."))]),
        terms: terms.iter().map(|&n| build.term(n)).collect(),
    };
    SlcrRequirementsDocument {
        schema,
        format_version: FormatVersion::V1,
        spec: SpecMetadata { name },
        root,
        glossary,
    }
}

/// What turns a shape and its edges into nodes, choosing their fields.
struct Build<'t, 'n> {
    tape: &'t mut Tape<'n>,
    shape: Shape,
    refines: BTreeMap<u32, Vec<RequirementId>>,
    depends_on: BTreeMap<u32, Vec<DependencyId>>,
    requirement_terms: BTreeMap<u32, Vec<TermId>>,
    section_terms: BTreeMap<u32, Vec<TermId>>,
    refined: BTreeMap<u32, Refinement>,
}

impl Build<'_, '_> {
    fn section(&mut self, number: u32) -> Section {
        let children = self.shape.sections.remove(&number).unwrap_or_default();
        Section {
            id: SectionId::new(number),
            title: title(self.tape.one_of(&["Overview", "Details", "Notes"])),
            body: self.tape.one_of(&[
                None,
                Some(markdown("Some prose.")),
                Some(markdown("Other prose.")),
            ]),
            uses_term: self.section_terms.remove(&number).unwrap_or_default(),
            children: children
                .into_iter()
                .map(|child| match child {
                    Child::Section(n) => SectionChild::Section(self.section(n)),
                    Child::Requirement(n) => SectionChild::Requirement(self.requirement(n)),
                })
                .collect(),
        }
    }

    fn requirement(&mut self, number: u32) -> Requirement {
        let modality = self.tape.one_of(&[
            Modality::Must,
            Modality::MustNot,
            Modality::Should,
            Modality::ShouldNot,
            Modality::May,
        ]);
        let body = match self.tape.pick(3) {
            0 => format!("It {modality} work."),
            1 => format!("It {modality} work well."),
            // A body that doesn't state its modality is only a warning.
            _ => "Plain words.".to_owned(),
        };
        let children = self.shape.requirements.remove(&number).unwrap_or_default();
        let criteria = self.shape.criteria.remove(&number).unwrap_or_default();
        Requirement {
            id: RequirementId::new(number),
            title: title(self.tape.one_of(&["Works", "Is fast", "Is safe"])),
            body: markdown(&body),
            rationale: self.tape.one_of(&[
                None,
                Some(markdown("Because.")),
                Some(markdown("Since.")),
            ]),
            modality,
            refinement: self.refined.get(&number).copied(),
            refines: self.refines.remove(&number).unwrap_or_default(),
            depends_on: self.depends_on.remove(&number).unwrap_or_default(),
            uses_term: self.requirement_terms.remove(&number).unwrap_or_default(),
            acceptance_criteria: criteria
                .into_iter()
                .map(|n| AcceptanceCriterion {
                    id: CriterionId::new(n),
                    title: title(self.tape.one_of(&["Passes", "Is shown"])),
                    body: markdown(self.tape.one_of(&["A test passes.", "It is seen."])),
                })
                .collect(),
            children: children.into_iter().map(|n| self.requirement(n)).collect(),
        }
    }

    fn term(&mut self, number: u32) -> Term {
        let aliases = ["One", "Two", "Three"]
            .into_iter()
            .filter(|_| self.tape.one_in(3))
            .map(title)
            .collect();
        Term {
            id: TermId::new(number),
            title: title(self.tape.one_of(&["Item", "List"])),
            aliases: shuffled_titles(self.tape, aliases),
            definition: markdown(self.tape.one_of(&["A thing.", "A kind of thing."])),
        }
    }
}

/// `titles` in an order the tape chooses: aliases keep their author's
/// order.
fn shuffled_titles(tape: &mut Tape<'_>, mut titles: Vec<Title>) -> Vec<Title> {
    let mut order = Vec::new();
    while !titles.is_empty() {
        order.push(titles.remove(tape.pick(titles.len())));
    }
    order
}

/// A tape of choices.
fn tape() -> impl Strategy<Value = Vec<u32>> {
    prop::collection::vec(any::<u32>(), 0..TAPE)
}

/// Any document.
pub(super) fn documents() -> impl Strategy<Value = SlcrRequirementsDocument> {
    tape().prop_map(|numbers| document(&numbers))
}

/// A base and a proposed document: mostly one built from a tape with a few
/// of its choices changed, and sometimes two unrelated ones.
pub(super) fn pairs() -> impl Strategy<Value = (SlcrRequirementsDocument, SlcrRequirementsDocument)>
{
    let related = (tape(), prop::collection::vec((0..TAPE, any::<u32>()), 1..6)).prop_map(
        |(base, changes)| {
            let mut proposed = base.clone();
            proposed.resize(TAPE, 0);
            for (at, number) in changes {
                proposed[at] = number;
            }
            (document(&base), document(&proposed))
        },
    );
    let unrelated =
        (tape(), tape()).prop_map(|(base, proposed)| (document(&base), document(&proposed)));
    prop_oneof![4 => related, 1 => unrelated]
}
