//! The headings of a document.

use std::{collections::HashMap, sync::Arc};

use plainleaf_core::{Block, BlockKind, Projection, Reveal, Text};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub level: u8,
    pub title: String,
    /// The name that `#links` use.
    pub anchor: String,
    pub offset: usize,
}

pub fn outline(blocks: &[Arc<Block>], text: &Text) -> Vec<Heading> {
    let mut used: HashMap<String, usize> = HashMap::new();
    let mut headings = vec![];
    let mut offset = 0;
    for block in blocks {
        if let BlockKind::Heading(level) = block.kind {
            let source = text.slice(offset..offset + block.len);
            let title = Projection::new(block, source, &Reveal::Nothing).text;
            let title = title.replace('\n', " ").trim().to_owned();
            let name = anchor(&title);
            let count = used.entry(name.clone()).or_default();
            let anchor = if *count == 0 { name } else { format!("{name}-{count}") };
            *count += 1;
            headings.push(Heading { level, title, anchor, offset });
        }
        offset += block.len;
    }
    headings
}

/// Names a heading the way GitHub does.
fn anchor(title: &str) -> String {
    title
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}
