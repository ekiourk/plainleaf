use plainleaf_core::{Container, DisplayDocument, Document, Edit, Marker, Transaction};

use super::prefix::{ItemPrefix, content_start};

/// Checks or unchecks the task in a block.
pub fn toggle_task(
    document: &Document,
    view: &DisplayDocument,
    block: usize,
) -> Option<Transaction> {
    let task = view.block(block).containers.iter().rev().find_map(|container| match container {
        Container::Item { marker: Marker::Task { checked, at }, first: true } => {
            Some((*checked, *at))
        }
        _ => None,
    });
    let (checked, at) = task?;
    let at = view.range(block).start + at;
    let end = document.text().next_grapheme(at);
    Some(
        Transaction::replace(at..end, if checked { " " } else { "x" }).select(document.selection()),
    )
}

/// Nests the selected items under the item above them.
pub fn indent(document: &Document, view: &DisplayDocument) -> Option<Transaction> {
    let items = Items::selected(document, view)?;
    let above = (0..items.first).rev().find(|&at| {
        !view.block(at).spans.is_empty() && {
            let containers = &view.block(at).containers;
            containers.len() > items.depth || containers.is_empty() && at + 1 == items.first
        }
    })?;
    let sibling = items.first_block(view, above, items.depth)?;
    let width = prefix_of(document, view, sibling).map_or(2, |item| item.width());
    let column = items.column(document, view)?;
    let edits = items.lines(document, view).map(|line| {
        let at = line.start + column.min(line.len());
        Edit::new(at..at, " ".repeat(width))
    });
    Some(Transaction::new(edits.collect()))
}

/// Moves the selected items out to the level of their parent.
pub fn outdent(document: &Document, view: &DisplayDocument) -> Option<Transaction> {
    let items = Items::selected(document, view)?;
    let parent =
        items.first_block(view, items.first.checked_sub(1)?, items.depth.checked_sub(1)?)?;
    let start = prefix_of(document, view, parent)?.outer.len();
    let width = items.column(document, view)?.checked_sub(start)?;
    let text = document.text();
    let edits = items.lines(document, view).map(|line| {
        let at = line.start + start.min(line.len());
        let rest = text.slice(at..line.end);
        let indent = rest.len() - rest.trim_start_matches(' ').len();
        Edit::new(at..at + indent.min(width), "")
    });
    Some(Transaction::new(edits.collect()))
}

/// The selected list items, as blocks at one nesting depth.
struct Items {
    first: usize,
    last: usize,
    depth: usize,
}

impl Items {
    fn selected(document: &Document, view: &DisplayDocument) -> Option<Self> {
        let range = document.selection().range();
        let (start, end) = (view.block_at(range.start), view.block_at(range.end));
        let is_item = |container: &Container| matches!(container, Container::Item { .. });
        let depth = view.block(start).containers.iter().rposition(is_item)?;
        let first = first_block_at(view, start, depth)?;
        let belongs = |at: usize| {
            matches!(
                view.block(at).containers.get(depth),
                Some(Container::Item { first: false, .. })
            )
        };
        let mut last = end;
        while last + 1 < view.len() && belongs(last + 1) {
            last += 1;
        }
        Some(Self { first, last, depth })
    }

    fn first_block(&self, view: &DisplayDocument, from: usize, depth: usize) -> Option<usize> {
        first_block_at(view, from, depth)
    }

    /// Where the markers of the items start in their lines.
    fn column(&self, document: &Document, view: &DisplayDocument) -> Option<usize> {
        Some(prefix_of(document, view, self.first)?.outer.len())
    }

    /// The lines of the items that aren't empty.
    fn lines<'a>(
        &self,
        document: &'a Document,
        view: &DisplayDocument,
    ) -> impl Iterator<Item = std::ops::Range<usize>> + 'a {
        let text = document.text();
        let first = text.line_at(view.range(self.first).start);
        let last = view.range(self.last);
        let last = text.line_at(last.end.saturating_sub(1).max(last.start));
        (first..=last).map(|line| text.line_range(line)).filter(|line| !line.is_empty())
    }
}

/// The block that carries the marker of the item around `from`.
fn first_block_at(view: &DisplayDocument, from: usize, depth: usize) -> Option<usize> {
    for at in (0..=from).rev() {
        match view.block(at).containers.get(depth) {
            Some(Container::Item { first: true, .. }) => return Some(at),
            Some(Container::Item { .. }) => {}
            _ => return None,
        }
    }
    None
}

fn prefix_of<'a>(
    document: &'a Document,
    view: &DisplayDocument,
    block: usize,
) -> Option<ItemPrefix<'a>> {
    let text = document.text();
    let start = view.range(block).start;
    ItemPrefix::parse(text.slice(start..content_start(text, view, start)))
}
