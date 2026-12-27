use std::ops::Range;

use plainleaf_core::{Document, Edit, Selection, Text, Transaction};

/// Adds or removes `syntax`, such as `**`, around the selection or word.
pub fn toggle_wrap(document: &Document, syntax: &str) -> Transaction {
    let text = document.text();
    let selection = document.selection();
    let range = if selection.is_empty() {
        word_beside(text, selection.head)
    } else {
        trimmed(text, selection.range())
    };
    let mark = syntax.chars().next().unwrap_or_default();
    let source = text.slice(range.clone());

    let outside = run_before(text.slice(0..range.start), mark)
        .min(run_after(text.slice(range.end..text.len()), mark));
    if is_wrapped(syntax, outside) {
        return Transaction::new(vec![
            Edit::new(range.start - syntax.len()..range.start, ""),
            Edit::new(range.end..range.end + syntax.len(), ""),
        ]);
    }
    let inside = run_after(source, mark).min(run_before(source, mark));
    if is_wrapped(syntax, inside) && source.len() > 2 * inside {
        return Transaction::new(vec![
            Edit::new(range.start..range.start + syntax.len(), ""),
            Edit::new(range.end - syntax.len()..range.end, ""),
        ]);
    }

    let shift = |at: usize| at.clamp(range.start, range.end) + syntax.len();
    let selection = Selection::new(shift(selection.anchor), shift(selection.head));
    if range.is_empty() {
        return Transaction::replace(range, syntax.repeat(2)).select(selection);
    }
    Transaction::new(vec![
        Edit::new(range.start..range.start, syntax),
        Edit::new(range.end..range.end, syntax),
    ])
    .select(selection)
}

/// Turns the selection into a link and puts the caret in the missing part.
pub fn link(document: &Document) -> Transaction {
    let range = document.selection().range();
    let source = document.text().slice(range.clone());
    let is_url = (source.starts_with("https://") || source.starts_with("http://"))
        && !source.contains(char::is_whitespace);
    let (link, caret) = if is_url {
        (format!("[]({source})"), 1)
    } else {
        (format!("[{source}]()"), if source.is_empty() { 1 } else { source.len() + 3 })
    };
    let caret = Selection::caret(range.start + caret);
    Transaction::replace(range, link).select(caret)
}

/// Emphasis shares one character: three marks are bold and italic together.
fn is_wrapped(syntax: &str, marks: usize) -> bool {
    match syntax {
        "*" => marks == 1 || marks == 3,
        _ => marks >= syntax.len(),
    }
}

fn run_before(text: &str, mark: char) -> usize {
    text.len() - text.trim_end_matches(mark).len()
}

fn run_after(text: &str, mark: char) -> usize {
    text.len() - text.trim_start_matches(mark).len()
}

fn trimmed(text: &Text, range: Range<usize>) -> Range<usize> {
    let source = text.slice(range.clone());
    let start = range.start + source.len() - source.trim_start().len();
    let end = range.end - (source.len() - source.trim_end().len());
    if start < end { start..end } else { range }
}

/// The word that contains or touches `offset`, or an empty range.
fn word_beside(text: &Text, offset: usize) -> Range<usize> {
    let is_word = |range: &Range<usize>| text.slice(range.clone()).contains(char::is_alphanumeric);
    let after = text.word_at(offset);
    if is_word(&after) {
        return after;
    }
    let before = text.word_at(text.prev_grapheme(offset));
    if before.end == offset && is_word(&before) { before } else { offset..offset }
}
