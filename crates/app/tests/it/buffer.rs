use std::{
    sync::{Arc, mpsc},
    time::Duration,
};

use plainleaf_app::buffer::{Buffer, ParserFactory};
use plainleaf_core::{Block, BlockKind, EditKind, Selection, Text};
use plainleaf_markdown::MarkdownParser;

const SOON: Duration = Duration::from_secs(20);

fn factory() -> ParserFactory {
    Arc::new(|| Box::new(MarkdownParser::default()))
}

fn parse(text: &str) -> Vec<Arc<Block>> {
    factory()().update(&Text::new(text), &[]).blocks
}

fn open(text: &str) -> (Buffer, mpsc::Receiver<()>) {
    let (done, finished) = mpsc::channel();
    let notify = Arc::new(move || done.send(()).unwrap_or_default());
    (Buffer::new(text, factory(), notify), finished)
}

/// Large enough that a full parse happens in the background.
fn long_text() -> String {
    "A paragraph with **bold** text.\n\n".repeat(20_000)
}

#[test]
fn an_edit_shows_at_once_in_a_long_document() {
    let (mut buffer, _finished) = open(&long_text());
    buffer.edit(|document| document.insert("# ", EditKind::Typing));
    assert_eq!(buffer.display().block(0).kind, BlockKind::Heading(1));
}

#[test]
fn the_background_parse_corrects_far_reaching_edits() {
    let (mut buffer, finished) = open(&long_text());
    buffer.edit(|document| document.insert("```\n", EditKind::Typing));
    assert!(buffer.display().len() > 1);
    while !buffer.sync() {
        finished.recv_timeout(SOON).unwrap();
    }
    assert_eq!(buffer.display().blocks(), parse(buffer.document().text().as_str()));
    // The code block, and the two empty lines the text ends with.
    assert_eq!(buffer.display().len(), 3);
}

#[test]
fn an_outdated_background_result_is_ignored() {
    let (mut buffer, finished) = open(&long_text());
    buffer.edit(|document| document.insert("a", EditKind::Typing));
    finished.recv_timeout(SOON).unwrap();
    buffer.edit(|document| document.insert("b", EditKind::Typing));
    buffer.sync();
    let total: usize = buffer.display().blocks().iter().map(|block| block.len).sum();
    assert_eq!(total, buffer.document().text().len());
}

#[test]
fn a_short_document_is_always_exact() {
    let (mut buffer, _finished) = open("a\n\nb\n\nc\n\nd\n\ne\n");
    buffer.edit(|document| document.insert("```\n", EditKind::Typing));
    assert_eq!(buffer.display().blocks(), parse(buffer.document().text().as_str()));
}

#[test]
fn moving_the_caret_does_not_parse_again() {
    let (mut buffer, _finished) = open("a\n");
    let id = buffer.display().id(0);
    buffer.edit(|document| document.select(Selection::caret(1)));
    assert_eq!(buffer.display().id(0), id);
}

/// Works for the first text and for fragments, then breaks in the background.
struct Fragile(MarkdownParser);

impl plainleaf_core::Parser for Fragile {
    fn update(&mut self, text: &Text, edits: &[plainleaf_core::Edit]) -> plainleaf_core::Change {
        assert!(edits.is_empty(), "parser bug");
        self.0.update(text, edits)
    }
}

#[test]
fn a_crashed_background_parser_does_not_stop_editing() {
    let factory: ParserFactory = Arc::new(|| Box::new(Fragile(MarkdownParser::default())));
    let mut buffer = Buffer::new(&long_text(), factory, Arc::new(|| {}));
    for _ in 0..50 {
        buffer.edit(|document| document.insert("a", EditKind::Typing));
        std::thread::yield_now();
    }
    assert!(buffer.document().text().as_str().starts_with(&"a".repeat(50)));
}

#[test]
fn the_background_parser_shares_its_blocks_with_the_display() {
    let (mut buffer, finished) = open(&long_text());
    for letter in ["a", "b"] {
        buffer.edit(|document| document.insert(letter, EditKind::Typing));
        while !buffer.sync() {
            finished.recv_timeout(SOON).unwrap();
        }
    }
    let far_away = buffer.display().block(9_000);
    assert!(Arc::strong_count(far_away) > 1);
}
