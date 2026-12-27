//! Parses GitHub-style Markdown into display blocks with `comrak`.

mod blocks;
mod inlines;
mod options;
mod sections;
mod spans;

use std::sync::Arc;

use plainleaf_core::{Block, Change, Edit, Parser, Text};

pub use options::options;

/// Parses the whole text on every update and reports what changed.
#[derive(Default)]
pub struct MarkdownParser {
    blocks: Vec<Arc<Block>>,
}

impl Parser for MarkdownParser {
    fn update(&mut self, text: &Text, _edits: &[Edit]) -> Change {
        let change = Change::between(&self.blocks, &blocks::parse(text));
        self.blocks.splice(change.replaced.clone(), change.blocks.iter().cloned());
        change
    }
}
