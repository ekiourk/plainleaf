//! The immediate patch that shows an edit before the full parse finishes.

use std::sync::Arc;

use plainleaf_core::{
    Block, BlockKind, DisplayDocument, Document, EditKind, Parser, Projection, Reveal, Selection,
};
use plainleaf_markdown::MarkdownParser;
use proptest::prelude::*;

fn new_parser() -> Box<dyn Parser> {
    Box::new(MarkdownParser::default())
}

struct Editor {
    document: Document,
    display: DisplayDocument,
}

fn open(source: &str) -> Editor {
    let document = Document::new(source);
    let display = DisplayDocument::new(new_parser().update(document.text(), &[]).blocks);
    Editor { document, display }
}

impl Editor {
    fn replace(&mut self, a: usize, b: usize, insert: &str) -> std::ops::Range<usize> {
        self.document.select(Selection::new(a, b));
        self.document.insert(insert, EditKind::Command);
        let edits = self.document.take_pending_edits();
        self.display.patch(self.document.text(), &edits, &new_parser).replaced
    }

    fn full(&self) -> Vec<Arc<Block>> {
        new_parser().update(self.document.text(), &[]).blocks
    }

    fn shown(&self) -> Vec<String> {
        (0..self.display.len())
            .map(|at| {
                let source = self.document.text().slice(self.display.range(at));
                Projection::new(self.display.block(at), source, &Reveal::Nothing).text
            })
            .collect()
    }
}

#[test]
fn typing_in_a_paragraph_replaces_only_that_block() {
    let mut editor = open("a\n\nb\n\nc\n\nd\n\ne\n");
    assert_eq!(editor.replace(7, 7, "x"), 4..5);
    assert_eq!(editor.display.blocks(), editor.full());
}

#[test]
fn removing_a_blank_line_joins_paragraphs() {
    let mut editor = open("one\n\ntwo\n\nthree");
    editor.replace(3, 4, "");
    assert_eq!(editor.shown(), ["one two", "", "three"]);
}

#[test]
fn an_edited_paragraph_keeps_its_distant_link_and_footnote() {
    let mut editor = open("see [d] and[^1]\n\na\n\nb\n\nc\n\nd\n\n[d]: http://x\n\n[^1]: N\n");
    editor.replace(3, 3, "!");
    assert_eq!(editor.display.blocks(), editor.full());
}

#[test]
fn a_dash_line_in_the_middle_is_not_front_matter() {
    let mut editor = open("a\n\nb\n\n---\nx: 1\n\n---\n\nc\n");
    editor.replace(8, 8, "-");
    let kinds = editor.display.blocks().iter().map(|block| &block.kind);
    assert_eq!(kinds.filter(|kind| **kind == BlockKind::FrontMatter).count(), 0);
}

#[test]
fn several_edits_are_patched_together() {
    let mut editor = open("one\n\ntwo\n\nthree\n");
    editor.document.select(Selection::caret(0));
    editor.document.insert("# ", EditKind::Command);
    editor.document.select(Selection::caret(12));
    editor.document.insert("> ", EditKind::Command);
    let edits = editor.document.take_pending_edits();
    editor.display.patch(editor.document.text(), &edits, &new_parser);
    assert_eq!(editor.display.blocks(), editor.full());
}

const SOURCE: &str = r"(a|b| |\n|\n\n|# |> |- |\*\*|`|```\n|---\n|\| a \| b \|\n|\|--\|--\|\n|\[\^1\]|\[\^1\]: |<details>\n|<summary>|</summary>\n|</details>\n|é){0,40}";

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]
    #[test]
    fn a_patch_always_covers_the_new_text(
        start in SOURCE,
        edits in prop::collection::vec((0usize..100, 0usize..100, SOURCE), 1..4),
    ) {
        let mut editor = open(&start);
        for (a, b, insert) in &edits {
            editor.replace(*a, *b, insert);
            let total: usize = editor.display.blocks().iter().map(|block| block.len).sum();
            prop_assert_eq!(total, editor.document.text().len());
            for at in 0..editor.display.len() - 1 {
                let range = editor.display.range(at);
                prop_assert!(editor.document.text().slice(range).ends_with('\n'));
            }
        }
    }
}
