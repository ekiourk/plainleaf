//! Which collapsible sections of a document are open.

use std::{collections::HashMap, ops::Range};

use plainleaf_core::{BlockId, BlockKind, DisplayDocument, Text};

struct Section {
    id: BlockId,
    /// The block with the summary.
    start: usize,
    /// The blocks that a closed section hides, including its end.
    content: Range<usize>,
    is_open: bool,
}

/// Opening a section doesn't change the document.
#[derive(Default)]
pub struct Sections {
    revision: Option<u64>,
    /// In document order.
    sections: Vec<Section>,
}

impl Sections {
    /// Follows a change of the document. Sections keep their state.
    pub fn update(&mut self, display: &DisplayDocument, text: &Text) {
        if self.revision.replace(display.revision()) == Some(display.revision()) {
            return;
        }
        let old = std::mem::take(&mut self.sections);
        self.sections = find(display, text);
        let by_id: HashMap<_, _> = old.iter().map(|old| (old.id, old)).collect();
        let is_same_count = old.len() == self.sections.len();
        for (index, section) in self.sections.iter_mut().enumerate() {
            let known = by_id.get(&section.id).copied();
            // A summary that was edited has a new id.
            let known = known.or_else(|| old.get(index).filter(|_| is_same_count));
            section.is_open = known.map_or(section.is_open, |known| known.is_open);
        }
    }

    pub fn is_hidden(&self, block: usize) -> bool {
        self.sections.iter().any(|section| !section.is_open && section.content.contains(&block))
    }

    /// Whether the section that starts at a block is open. `None` if there is
    /// no section.
    pub fn is_open(&self, block: usize) -> Option<bool> {
        self.sections.iter().find(|section| section.start == block).map(|section| section.is_open)
    }

    pub fn toggle(&mut self, block: usize) {
        if let Some(section) = self.sections.iter_mut().find(|section| section.start == block) {
            section.is_open = !section.is_open;
        }
    }

    /// Opens all sections that hide a block. Returns whether there were any.
    pub fn show(&mut self, block: usize) -> bool {
        let is_hidden = self.is_hidden(block);
        for section in &mut self.sections {
            section.is_open |= section.content.contains(&block);
        }
        is_hidden
    }
}

fn find(display: &DisplayDocument, text: &Text) -> Vec<Section> {
    let mut found = vec![];
    // Sections without an end yet, and how deep they are in lists and quotes.
    let mut started: Vec<(Section, usize)> = vec![];
    for (index, block) in display.blocks().iter().enumerate() {
        let depth = block.containers.len();
        if let BlockKind::SectionStart { open } = block.kind {
            let id = display.id(index);
            let section = Section { id, start: index, content: 0..0, is_open: open };
            started.push((section, depth));
            continue;
        }
        let ends = match block.kind {
            _ if started.is_empty() => false,
            BlockKind::SectionEnd => true,
            BlockKind::Paragraph | BlockKind::Html => {
                ends_section(text.slice(display.range(index)))
            }
            _ => false,
        };
        if !ends {
            continue;
        }
        // A section can't reach out of the list or quote it started in.
        while started.last().is_some_and(|(_, inner)| *inner > depth) {
            started.pop();
        }
        if let Some((mut section, _)) = started.pop() {
            section.content = section.start + 1..index + 1;
            found.push(section);
        }
    }
    found.sort_by_key(|section| section.start);
    found
}

/// Whether text ends with a closing tag whose section started before it.
fn ends_section(source: &str) -> bool {
    const END: &str = "</details>";
    let source = source.trim_end().as_bytes();
    let has =
        |tag: &str| source.windows(tag.len()).any(|part| part.eq_ignore_ascii_case(tag.as_bytes()));
    source.len() >= END.len()
        && source[source.len() - END.len()..].eq_ignore_ascii_case(END.as_bytes())
        && !has("<details")
}
