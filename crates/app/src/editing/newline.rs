use plainleaf_core::{
    BlockKind, Container, DisplayDocument, Document, Selection, SpanKind, Text, Transaction,
};

use super::{
    Mode,
    lines::list_syntax,
    prefix::{ItemPrefix, content_start, continuation, line_ending},
    table,
};

/// Handles Return: continues lists and quotes, leaves them from an empty
/// line, closes code fences, and starts paragraphs in Visual.
pub fn newline(document: &Document, view: &DisplayDocument, mode: Mode) -> Transaction {
    let text = document.text();
    let range = document.selection().range();
    let ending = line_ending(text);
    let insert = |new: String| {
        let caret = Selection::caret(range.start + new.len());
        Transaction::replace(range.clone(), new).select(caret)
    };
    let block = view.block(view.block_at(range.start));
    let line = text.line_range(text.line_at(range.start));
    let start = content_start(text, view, range.start).min(line.end);
    if range.start < start {
        return insert(ending.into());
    }
    let prefix = text.slice(line.start..start);

    match block.kind {
        BlockKind::Code { .. } | BlockKind::Math { .. } => {
            return in_code(document, view, prefix, ending);
        }
        BlockKind::Table(_) if mode == Mode::Visual => {
            if let Some(row) = table::insert_row(document, view) {
                return row;
            }
        }
        BlockKind::Table(_)
        | BlockKind::Html
        | BlockKind::SectionStart { .. }
        | BlockKind::SectionEnd
        | BlockKind::FrontMatter
        | BlockKind::Definition => {
            return insert(ending.into());
        }
        _ => {}
    }

    // An empty item right below text isn't a list item in Markdown yet.
    if range == (line.end..line.end)
        && let Some((prefix, "")) = list_syntax(text.slice(line.clone()))
        && let Some(item) = ItemPrefix::parse(prefix)
    {
        let new = leave_item(text, text.line_at(line.start), &item, mode);
        let caret = Selection::caret(line.start + new.len());
        return Transaction::replace(line, new).select(caret);
    }

    let is_empty = range.is_empty() && text.slice(start..line.end).trim().is_empty();
    let Some(container) = block.containers.last() else {
        let paragraph = mode == Mode::Visual && block.kind != BlockKind::Blank;
        return insert(ending.repeat(if paragraph { 2 } else { 1 }));
    };
    let item = match container {
        Container::Item { first: true, .. } => ItemPrefix::parse(prefix),
        _ => None,
    };
    if is_empty {
        let replacement = match &item {
            Some(item) => leave_item(text, text.line_at(line.start), item, mode),
            None => leave_quote(prefix),
        };
        let caret = Selection::caret(line.start + replacement.len());
        return Transaction::replace(line, replacement).select(caret);
    }
    match (item, mode) {
        (Some(item), _) => insert(format!("{ending}{}", item.next())),
        (None, Mode::Source) => insert(format!("{ending}{}", continuation(prefix))),
        (None, Mode::Visual) => {
            let prefix = continuation(prefix);
            insert(format!("{ending}{}{ending}{prefix}", prefix.trim_end()))
        }
    }
}

fn in_code(document: &Document, view: &DisplayDocument, prefix: &str, ending: &str) -> Transaction {
    let text = document.text();
    let range = document.selection().range();
    let index = view.block_at(range.start);
    let (block, block_range) = (view.block(index), view.range(index));
    let prefix = continuation(prefix);
    let line = text.line_range(text.line_at(range.start));
    let markers: Vec<_> =
        block.spans.iter().filter(|span| matches!(span.kind, SpanKind::Marker(_))).collect();

    if let [fence] = markers[..]
        && range == (line.end..line.end)
        && block_range.start + fence.range.end == line.end
    {
        let fence = text.slice(block_range.start + fence.range.start..line.end);
        let mark = fence.chars().next().unwrap_or('`');
        let len = fence.len() - fence.trim_start_matches(mark).len();
        let open = format!("{ending}{prefix}");
        let caret = Selection::caret(range.start + open.len());
        let close = &fence[..len];
        return Transaction::replace(range, format!("{open}{open}{close}")).select(caret);
    }

    let start = content_start(text, view, range.start).min(range.start);
    let content = text.slice(start..range.start);
    let indent = &content[..content.len() - content.trim_start_matches([' ', '\t']).len()];
    let new = format!("{ending}{prefix}{indent}");
    let caret = Selection::caret(range.start + new.len());
    Transaction::replace(range, new).select(caret)
}

/// Replaces an empty item with an item of the parent list, or with none.
fn leave_item(text: &Text, line: usize, item: &ItemPrefix<'_>, mode: Mode) -> String {
    let parent = (0..line)
        .rev()
        .map(|line| text.line(line))
        .take_while(|line| line.starts_with([' ', '\t', '>']) || list_syntax(line).is_some())
        .filter_map(|line| ItemPrefix::parse(list_syntax(line)?.0))
        .find(|above| above.outer.len() < item.outer.len());
    if let Some(parent) = parent {
        return parent.next();
    }
    let outer = continuation(item.outer);
    let after_text = line > 0 && !text.line(line - 1).trim().is_empty();
    if mode == Mode::Visual && after_text {
        format!("{}{}{outer}", outer.trim_end(), line_ending(text))
    } else {
        outer
    }
}

/// The prefix without its innermost quote mark.
fn leave_quote(prefix: &str) -> String {
    prefix.rfind('>').map_or(String::new(), |at| prefix[..at].to_owned())
}
