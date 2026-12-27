use plainleaf_core::{BlockKind, DisplayDocument, Document, Selection, SpanKind, Transaction};
use unicode_width::UnicodeWidthStr;

use super::prefix::{continuation, line_ending};

/// Adds an empty row below the caret's row and moves into it.
pub fn insert_row(document: &Document, view: &DisplayDocument) -> Option<Transaction> {
    let text = document.text();
    let caret = document.selection().head;
    let index = view.block_at(caret);
    let BlockKind::Table(table) = &view.block(index).kind else { return None };
    let first = text.line_at(view.range(index).start);
    // New rows go below the rule, even from the header.
    let line = text.line_at(caret).max(first + 1);
    let prefix = continuation(table_prefix(document, view, index)?);
    let start = format!("{}{prefix}| ", line_ending(text));
    let cells = " |".to_owned() + &"  |".repeat(table.alignments.len().saturating_sub(1));
    let at = text.line_range(line).end;
    let caret = Selection::caret(at + start.len());
    Some(Transaction::replace(at..at, start + &cells).select(caret))
}

/// What comes before the table on its first line, such as `> `.
fn table_prefix<'a>(
    document: &'a Document,
    view: &DisplayDocument,
    index: usize,
) -> Option<&'a str> {
    let block = view.block(index);
    let source = document.text().slice(view.range(index));
    let span = block.spans.first().filter(|span| span.kind == SpanKind::Prefix);
    let lead = span.map_or("", |span| &source[span.range.clone()]);
    Some(lead.split('|').next().unwrap_or_default())
}

/// Lines up the pipes of the caret's table.
pub fn format_table(document: &Document, view: &DisplayDocument) -> Option<Transaction> {
    let text = document.text();
    let caret = document.selection().head;
    let index = view.block_at(caret);
    let BlockKind::Table(table) = &view.block(index).kind else { return None };
    let block = view.range(index);
    let source = text.slice(block.clone());

    let first_line = text.line_at(block.start);
    let rule: Vec<(bool, bool)> = text
        .line(first_line + 1)
        .trim_matches(|c: char| c.is_whitespace() || matches!(c, '|' | '>'))
        .split('|')
        .map(|cell| (cell.trim().starts_with(':'), cell.trim().ends_with(':')))
        .collect();
    let cells: Vec<Vec<&str>> = table
        .rows
        .iter()
        .map(|row| row.iter().map(|cell| source[cell.clone()].trim_end()).collect())
        .collect();
    let widths: Vec<usize> = (0..rule.len())
        .map(|column| {
            let width = |row: &Vec<&str>| row.get(column).map_or(0, |cell| cell.width());
            cells.iter().map(width).max().unwrap_or(0).max(3)
        })
        .collect();
    let caret_cell = table.rows.iter().enumerate().find_map(|(row, cells)| {
        let relative = caret - block.start;
        let column = cells.iter().rposition(|cell| cell.start <= relative)?;
        let on_line = text.line_at(block.start + cells[0].start) == text.line_at(caret);
        on_line.then(|| (row, column, relative - cells[column].start))
    });

    let first_prefix = table_prefix(document, view, index)?;
    let later_prefix = continuation(first_prefix);
    let ending = line_ending(text);
    let mut new = String::new();
    let mut new_caret = 0;
    for (at, row) in cells.iter().enumerate() {
        new.push_str(if at == 0 { first_prefix } else { &later_prefix });
        new.push('|');
        for (column, &width) in widths.iter().enumerate() {
            let cell = row.get(column).copied().unwrap_or("");
            let room = width - cell.width();
            let left = match rule[column] {
                (true, true) => room / 2,
                (false, true) => room,
                _ => 0,
            };
            new.push_str(&" ".repeat(left + 1));
            if let Some((caret_row, caret_column, offset)) = caret_cell
                && (caret_row, caret_column) == (at, column)
            {
                new_caret = new.len() + offset.min(cell.len());
            }
            new.push_str(cell);
            new.push_str(&" ".repeat(room - left + 1));
            new.push('|');
        }
        if at == 0 {
            new.push_str(ending);
            new.push_str(&later_prefix);
            new.push('|');
            for (&(left, right), &width) in rule.iter().zip(&widths) {
                let dashes = "-".repeat(width - usize::from(left) - usize::from(right));
                let (left, right) = (if left { ":" } else { "" }, if right { ":" } else { "" });
                new.push_str(&format!(" {left}{dashes}{right} |"));
            }
        }
        if at + 1 < cells.len() {
            new.push_str(ending);
        }
    }
    let end = block.start + source.trim_end_matches(['\r', '\n']).len();
    let caret = Selection::caret(block.start + new_caret);
    Some(Transaction::replace(block.start..end, new).select(caret))
}
