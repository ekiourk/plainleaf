use std::ops::Range;

use plainleaf_core::{BlockKind, DisplayDocument, Document, Edit, Selection, Text, Transaction};

use super::{
    Mode,
    prefix::{ItemPrefix, content_start, line_ending},
};

/// Replaces the selection with typed text. In Visual, text typed on a blank
/// line stays separate from the paragraphs beside it.
pub fn type_text(
    document: &Document,
    view: &DisplayDocument,
    insert: &str,
    mode: Mode,
) -> Transaction {
    let range = document.selection().range();
    let index = view.block_at(range.start);
    let block = view.block(index);
    let separate = mode == Mode::Visual
        && range.is_empty()
        && block.kind == BlockKind::Blank
        && block.containers.is_empty()
        && !insert.trim().is_empty();
    let is_text = |index: usize| index < view.len() && view.block(index).kind != BlockKind::Blank;
    let ending = line_ending(document.text());
    let before = if separate && index > 0 && is_text(index - 1) { ending } else { "" };
    let after = if separate && is_text(index + 1) { ending } else { "" };
    let caret = Selection::caret(range.start + before.len() + insert.len());
    Transaction::replace(range, format!("{before}{insert}{after}")).select(caret)
}

/// Makes the caret's line a heading, or ordinary text if it already has that
/// level.
pub fn set_heading(document: &Document, view: &DisplayDocument, level: u8) -> Transaction {
    let text = document.text();
    let caret = document.selection().head;
    let line = text.line_range(text.line_at(caret));
    let start = content_start(text, view, caret).min(line.end);
    let current = heading_syntax(text.slice(start..line.end));
    let block = view.block_at(caret);
    let mut edits = vec![];
    let mut old_level = current.0;
    if let BlockKind::Heading(underlined) = view.block(block).kind
        && old_level == 0
    {
        old_level = underlined;
        let first = text.line_range(text.line_at(view.range(block).start));
        let last = text.line_range(text.line_at(view.range(block).end.saturating_sub(1)));
        let underline = text.line_range(text.line_at(last.start).saturating_sub(1)).end;
        if first.start != last.start {
            edits.push(Edit::new(underline.max(start)..last.end, ""));
        }
    }
    let syntax = if level == old_level || level == 0 {
        String::new()
    } else {
        format!("{} ", "#".repeat(level.into()))
    };
    edits.push(Edit::new(start..start + current.1, syntax));
    Transaction::new(edits)
}

/// The level and length of the `#` marks that start `line`.
pub fn heading_syntax(line: &str) -> (u8, usize) {
    let rest = line.trim_start_matches('#');
    let level = line.len() - rest.len();
    let space = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    if (1..=6).contains(&level) && (space > 0 || rest.is_empty()) {
        (level as u8, level + space)
    } else {
        (0, 0)
    }
}

/// Makes the selected lines a list, or removes the list if they all have the
/// style of `marker` already.
pub fn toggle_list(document: &Document, marker: &str) -> Transaction {
    let text = document.text();
    let lines = selected_lines(document);
    let is_numbered = marker.starts_with(|c: char| c.is_ascii_digit());
    let style = |item: &ItemPrefix<'_>| {
        let numbered = item.marker.starts_with(|c: char| c.is_ascii_digit());
        numbered == is_numbered && item.task == marker.contains('[')
    };
    let only_line = lines.len() == 1;
    let lines: Vec<_> = lines
        .map(|line| text.line_range(line))
        .filter(|line| only_line || !text.slice(line.clone()).trim().is_empty())
        .collect();
    let markers: Vec<_> =
        lines.iter().map(|line| (line, list_syntax(text.slice(line.clone())))).collect();
    let remove = markers.iter().all(|(_, found)| {
        found
            .as_ref()
            .is_some_and(|(prefix, _)| ItemPrefix::parse(prefix).is_some_and(|p| style(&p)))
    });
    let edits = markers.into_iter().enumerate().map(|(index, (line, found))| {
        let source = text.slice(line.clone());
        let indent = source.len() - source.trim_start_matches([' ', '\t', '>']).len();
        let start = line.start + indent;
        let end = found.map_or(start, |(prefix, _)| line.start + prefix.len());
        let new = match (remove, is_numbered) {
            (true, _) => String::new(),
            (false, true) => format!("{}. ", index + 1),
            (false, false) => marker.to_owned(),
        };
        Edit::new(start..end, new)
    });
    Transaction::new(edits.collect())
}

/// Quotes the selected lines, or removes one level if all are quoted.
pub fn toggle_quote(document: &Document) -> Transaction {
    let text = document.text();
    let remove = selected_lines(document).all(|line| text.line(line).starts_with('>'));
    let is_one_line = selected_lines(document).count() == 1;
    let edits = selected_lines(document).map(|line| {
        let range = text.line_range(line);
        let source = text.slice(range.clone());
        if remove {
            let len = if source.starts_with("> ") { 2 } else { 1 };
            Edit::new(range.start..range.start + len, "")
        } else {
            let mark = if source.is_empty() && !is_one_line { ">" } else { "> " };
            Edit::new(range.start..range.start, mark)
        }
    });
    Transaction::new(edits.collect())
}

/// Splits a line into everything up to its list marker, and its content.
pub fn list_syntax(line: &str) -> Option<(&str, &str)> {
    let start = line.len() - line.trim_start_matches([' ', '\t', '>']).len();
    let marker = line[start..].find([' ', '\t']).map_or(line.len(), |at| start + at);
    let space = line[marker..].len() - line[marker..].trim_start_matches([' ', '\t']).len();
    let mut end = marker + space;
    ItemPrefix::parse(&line[..end])?;
    let content = &line[end..];
    let is_task = ["[ ]", "[x]", "[X]"].iter().any(|task| content.starts_with(task));
    if is_task && content[3..].starts_with([' ', '\t']) {
        end += 4;
    }
    Some(line.split_at(end))
}

fn selected_lines(document: &Document) -> Range<usize> {
    let text: &Text = document.text();
    let range = document.selection().range();
    text.line_at(range.start)..text.line_at(range.end) + 1
}
