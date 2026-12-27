//! Checks that every implementation of a part must pass.

use crate::{Block, BlockKind, DisplayDocument, Document, EditKind, Parser, Selection, Text};

/// Edits `start` step by step and checks the blocks after each one.
/// Each step replaces the text between two offsets.
pub fn check_parser(
    new_parser: impl Fn() -> Box<dyn Parser>,
    start: &str,
    steps: &[(usize, usize, String)],
) {
    let mut document = Document::new(start);
    let mut parser = new_parser();
    let mut blocks = DisplayDocument::new(parser.update(document.text(), &[]).blocks);
    check_blocks(document.text(), &blocks);
    for (a, b, insert) in steps {
        let (a, b) = (document.text().clip(*a), document.text().clip(*b));
        document.select(Selection::new(a, b));
        document.insert(insert, EditKind::Command);
        let edits = document.take_pending_edits();
        blocks.apply(parser.update(document.text(), &edits));
        check_blocks(document.text(), &blocks);
        let fresh = new_parser().update(document.text(), &[]).blocks;
        assert_eq!(blocks.blocks(), fresh, "edits and a fresh parse disagree");
    }
}

fn check_blocks(text: &Text, blocks: &DisplayDocument) {
    let source = text.as_str();
    assert!(!blocks.is_empty(), "a document always has a block");
    let total: usize = blocks.blocks().iter().map(|block| block.len).sum();
    assert_eq!(total, text.len(), "blocks must cover the text: {source:?}");
    for index in 0..blocks.len() {
        let range = blocks.range(index);
        let last = index + 1 == blocks.len();
        assert!(last || source[range.clone()].ends_with('\n'), "blocks hold whole lines");
        check_spans(&source[range], blocks.block(index));
    }
}

fn check_spans(source: &str, block: &Block) {
    let mut at = 0;
    for span in &block.spans {
        assert_eq!(span.range.start, at, "gap or overlap in {source:?}: {block:#?}");
        assert!(span.range.end > at, "empty span in {source:?}: {block:#?}");
        assert!(source.is_char_boundary(span.range.end), "split character in {source:?}");
        at = span.range.end;
    }
    assert_eq!(at, block.len, "spans must cover {source:?}");
    if let BlockKind::Code { body, .. } | BlockKind::Math { body } = &block.kind {
        assert!(source.get(body.clone()).is_some(), "bad body in {source:?}");
    }
    if let BlockKind::Table(table) = &block.kind {
        for cell in table.rows.iter().flatten() {
            assert!(source.get(cell.clone()).is_some(), "bad cell in {source:?}");
        }
    }
}
