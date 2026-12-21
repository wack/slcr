//! The canonical Markdown spelling of a rendering.

use super::blocks::{self, Blocks};
use super::inline::{anchor, escape, escape_html, link};
use super::{
    DEEPEST_HEADING, GENERATED_PREFIX, Head, Label, Origin, Reference, TermEntry, Writer,
    refinement_sentence,
};
use crate::spec::node::{AcceptanceCriterion, Refinement};
use crate::spec::text::Markdown;

/// Writes a rendering as CommonMark, which reads as plain text and renders
/// wherever code is read.
#[derive(Debug, Default)]
pub(super) struct MarkdownWriter {
    blocks: Blocks,
}

impl MarkdownWriter {
    pub(super) fn new() -> Self {
        Self::default()
    }
}

impl Writer for MarkdownWriter {
    fn begin(&mut self, origin: Origin<'_>, _title: &str) {
        let comment = match origin.slice {
            None => format!(
                "{GENERATED_PREFIX}from the {} specification. Do not edit: change the \
                 specification and run `slcr render`. -->",
                origin.spec
            ),
            Some(requirement) => format!(
                "{GENERATED_PREFIX}from the {} specification: the slice for {requirement}. Do \
                 not edit: change the specification and run `slcr slice {requirement}`. -->",
                origin.spec
            ),
        };
        self.blocks.push(&comment);
    }

    fn open(&mut self, head: Head<'_>) {
        let title = escape(head.title.as_str());
        let text = if head.number.depth() == 0 {
            title
        } else {
            format!("{} {title}", head.number)
        };
        let heading = if head.level <= DEEPEST_HEADING {
            format!("{} {text}", "#".repeat(head.level))
        } else {
            format!("**{text}**")
        };
        self.blocks.push(&format!("{}\n{heading}", anchor(head.id)));
    }

    fn end_entry(&mut self) {}

    fn close(&mut self) {}

    fn prose(&mut self, markdown: &Markdown) {
        self.blocks.prose(markdown);
    }

    fn rationale(&mut self, markdown: &Markdown) {
        self.paragraph("Rationale", markdown.as_str());
    }

    fn refinement(&mut self, refinement: Refinement, refiners: &[Reference<'_>]) {
        let items: Vec<String> = refiners
            .iter()
            .map(|refiner| format!("- {}", spell(refiner)))
            .collect();
        self.blocks.push(refinement_sentence(refinement));
        self.blocks.push(&items.join("\n"));
    }

    fn labeled(&mut self, label: Label, items: &[Reference<'_>]) {
        let items: Vec<String> = items.iter().map(spell).collect();
        self.paragraph(label.text(), &items.join(label.separator()));
    }

    fn criteria(&mut self, criteria: &[AcceptanceCriterion]) {
        self.blocks.push("*Acceptance criteria:*");
        for criterion in criteria {
            self.blocks.push(&format!(
                "{}**{}**",
                anchor(criterion.id()),
                escape(criterion.title().as_str())
            ));
            self.blocks.prose(criterion.body());
        }
    }

    fn related(&mut self) {
        self.blocks.push("## Related requirements");
    }

    fn terms(&mut self, terms: &[TermEntry<'_>]) {
        // CommonMark has no definition list, so the Glossary is an HTML one
        // whose definitions are Markdown, set off by blank lines.
        for (index, term) in terms.iter().enumerate() {
            // Each term's tags close the previous term's definition.
            let opening = if index == 0 { "<dl>" } else { "</dd>" };
            self.blocks.push(&format!(
                "{opening}\n<dt>{}{}</dt>\n<dd>",
                anchor(term.id),
                escape_html(term.title.as_str())
            ));
            self.labeled(Label::AlsoCalled, &term.aliases);
            self.blocks.prose(term.definition);
        }
        self.blocks.push("</dd>\n</dl>");
    }

    fn finish(self) -> String {
        self.blocks.finish()
    }
}

impl MarkdownWriter {
    /// A paragraph of `text` after an italic `label`, unless `text` is
    /// empty.
    fn paragraph(&mut self, label: &str, text: &str) {
        let text = blocks::normalize(text);
        if !text.is_empty() {
            self.blocks.push(&format!("*{label}:* {text}"));
        }
    }
}

/// `reference` as Markdown: a link to a node, its title alone if what is
/// rendered leaves it out, or its text.
fn spell(reference: &Reference<'_>) -> String {
    match reference {
        Reference::Node {
            id,
            title,
            included: true,
            ..
        } => link(title, id),
        Reference::Node {
            title,
            included: false,
            ..
        } => escape(title.as_str()),
        Reference::Missing(id) => id.clone(),
        Reference::Text(text) => escape(text),
    }
}
