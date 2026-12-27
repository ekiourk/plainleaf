use std::ops::Range;

use plainleaf_core::{
    BlockKind, Container, DisplayDocument, Document, Selection, SpanKind, Transaction,
};

use super::{
    Mode,
    lines::heading_syntax,
    prefix::{ItemPrefix, content_start, continuation, line_ending},
};

/// Handles Backspace.
pub fn delete_backward(
    document: &Document,
    view: &DisplayDocument,
    mode: Mode,
) -> Option<Transaction> {
    let selection = document.selection();
    if !selection.is_empty() {
        return Some(Transaction::replace(selection.range(), ""));
    }
    if mode == Mode::Visual
        && let Some(structure) = delete_structure(document, view)
    {
        return Some(structure);
    }
    let caret = selection.head;
    let mut start = document.text().prev_grapheme(caret);
    if mode == Mode::Visual {
        start = view.caret_stop(start, false).min(caret);
    }
    delete(view, start..caret, start, mode)
}

/// Handles Delete.
pub fn delete_forward(
    document: &Document,
    view: &DisplayDocument,
    mode: Mode,
) -> Option<Transaction> {
    let selection = document.selection();
    if !selection.is_empty() {
        return Some(Transaction::replace(selection.range(), ""));
    }
    let caret = selection.head;
    let mut end = document.text().next_grapheme(caret);
    if mode == Mode::Visual {
        end = view.caret_stop(end, true).max(caret);
    }
    delete(view, caret..end, end, mode)
}

/// Deletes `range`, or only moves to `target` where deleting would break a
/// table's structure.
fn delete(
    view: &DisplayDocument,
    range: Range<usize>,
    target: usize,
    mode: Mode,
) -> Option<Transaction> {
    if range.is_empty() {
        return None;
    }
    let breaks_table = |index: usize| {
        let base = view.range(index).start;
        matches!(view.block(index).kind, BlockKind::Table(_))
            && view.block(index).spans.iter().any(|span| {
                span.kind == SpanKind::Prefix
                    && base + span.range.start < range.end
                    && base + span.range.end > range.start
            })
    };
    if mode == Mode::Visual
        && (view.block_at(range.start)..=view.block_at(range.end)).any(breaks_table)
    {
        return Some(Transaction::default().select(Selection::caret(target)));
    }
    Some(Transaction::replace(range, ""))
}

/// Removes the heading, list or quote syntax just before the caret.
pub fn delete_structure(document: &Document, view: &DisplayDocument) -> Option<Transaction> {
    let text = document.text();
    let caret = document.selection().head;
    let index = view.block_at(caret);
    let block = view.block(index);
    let line = text.line_range(text.line_at(caret));
    let start = content_start(text, view, caret).min(line.end);
    if !document.selection().is_empty() {
        return None;
    }
    if matches!(block.kind, BlockKind::Heading(_)) {
        let (level, len) = heading_syntax(text.slice(start..line.end));
        if level > 0 && caret == start + len {
            return Some(Transaction::replace(start..caret, ""));
        }
    }
    if caret != start || view.range(index).start != line.start {
        return None;
    }
    let prefix = text.slice(line.start..start);
    let new = match block.containers.last()? {
        Container::Item { first: true, .. } => {
            let outer = continuation(ItemPrefix::parse(prefix)?.outer);
            let after_text = index > 0 && view.block(index - 1).kind != BlockKind::Blank;
            if after_text {
                format!("{}{}{outer}", outer.trim_end(), line_ending(text))
            } else {
                outer
            }
        }
        Container::Quote | Container::Callout(_) => prefix[..prefix.rfind('>')?].to_owned(),
        _ => return None,
    };
    let caret = Selection::caret(line.start + new.len());
    Some(Transaction::replace(line.start..start, new).select(caret))
}
