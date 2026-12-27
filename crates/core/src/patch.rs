use std::{ops::Range, sync::Arc};

use crate::{Block, BlockKind, Change, Container, DisplayDocument, Edit, Parser, Text};

impl DisplayDocument {
    /// Updates the blocks around some edits at once, without parsing the whole
    /// text. A later full parse corrects effects that reach further, such as a
    /// new code fence.
    pub fn patch(
        &mut self,
        text: &Text,
        edits: &[Edit],
        new_parser: &dyn Fn() -> Box<dyn Parser>,
    ) -> Change {
        let Some((edited, old_len)) = hull(edits, text.len()) else {
            return Change { replaced: 0..0, blocks: vec![] };
        };
        let mut old = self.region(edited);
        let mut start = self.start_of(old.start);
        while start > 0 && text.slice(start..text.len()).starts_with("---") {
            old.start = self.previous_top(old.start);
            start = self.start_of(old.start);
        }
        let end = self.start_of(old.end) + text.len() - old_len;
        let source = text.slice(start..end);
        let parse = |source: String| new_parser().update(&Text::new(source), &[]).blocks;
        let blocks = first_blocks(
            parse(format!("{source}\n\n{}", self.definitions(text, &old, old_len))),
            source.len(),
        )
        .or_else(|| first_blocks(parse(source.to_owned()), source.len()))
        .expect("blocks cover the parsed text");
        let blocks =
            if old.end == self.len() { with_last_line(blocks, source, parse) } else { blocks };
        let within = Change::between(&self.blocks()[old.clone()], &blocks);
        let change = Change {
            replaced: old.start + within.replaced.start..old.start + within.replaced.end,
            blocks: within.blocks,
        };
        self.apply(change.clone());
        change
    }

    /// The blocks to parse again: the edited top-level constructs and one on
    /// each side, since an edit can join them.
    fn region(&self, edited: Range<usize>) -> Range<usize> {
        let first = self.previous_top(self.previous_top(self.block_at(edited.start) + 1));
        let last = self.next_top(self.next_top(self.block_at(edited.end)));
        first..last
    }

    fn previous_top(&self, before: usize) -> usize {
        self.blocks()[..before].iter().rposition(|block| block.top).unwrap_or(0)
    }

    fn next_top(&self, after: usize) -> usize {
        let from = (after + 1).min(self.len());
        self.blocks()[from..].iter().position(|block| block.top).map_or(self.len(), |at| from + at)
    }

    fn start_of(&self, index: usize) -> usize {
        if index < self.len() { self.range(index).start } else { self.end() }
    }

    fn end(&self) -> usize {
        self.len().checked_sub(1).map_or(0, |last| self.range(last).end)
    }

    /// Link and footnote definitions outside `region`, so references resolve.
    fn definitions(&self, text: &Text, region: &Range<usize>, old_len: usize) -> String {
        let mut definitions = String::new();
        for (index, block) in self.blocks().iter().enumerate() {
            let first = match block.containers.first() {
                None => block.kind == BlockKind::Definition,
                Some(Container::Footnote { first, .. }) => *first,
                Some(_) => false,
            };
            if !first || region.contains(&index) {
                continue;
            }
            let mut range = self.range(index);
            if index >= region.end {
                range = range.start + text.len() - old_len..range.end + text.len() - old_len;
            }
            definitions.push_str(text.slice(range));
            definitions.push_str("\n\n");
        }
        definitions
    }
}

/// The blocks covering exactly the first `len` bytes, if there is a border.
fn first_blocks(mut blocks: Vec<Arc<Block>>, len: usize) -> Option<Vec<Arc<Block>>> {
    let mut total = 0;
    let count = blocks.iter().take_while(|block| {
        total += block.len;
        total <= len && block.len > 0
    });
    let count = count.count();
    blocks.truncate(count);
    (blocks.iter().map(|block| block.len).sum::<usize>() == len).then_some(blocks)
}

/// Adds the empty block that follows a final line ending.
fn with_last_line(
    mut blocks: Vec<Arc<Block>>,
    source: &str,
    parse: impl Fn(String) -> Vec<Arc<Block>>,
) -> Vec<Arc<Block>> {
    if source.is_empty() || source.ends_with('\n') {
        blocks.extend(parse(String::new()));
    }
    blocks
}

/// The range of the old text that the edits touched, and the old length.
fn hull(edits: &[Edit], new_len: usize) -> Option<(Range<usize>, usize)> {
    let first = edits.first()?;
    let (mut start, mut end) = (first.range.start, first.range.end);
    let mut delta = 0isize;
    for edit in edits {
        start = start.min(edit.range.start);
        let current_end = end.checked_add_signed(delta).expect("edits stay in the text");
        if edit.range.end > current_end {
            end = edit.range.end.checked_add_signed(-delta).expect("edits stay in the text");
        }
        delta += edit.insert.len() as isize - edit.range.len() as isize;
    }
    Some((start..end, new_len.checked_add_signed(-delta).expect("edits stay in the text")))
}
