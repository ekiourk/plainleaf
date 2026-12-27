use std::ops::Range;

use crate::Text;

/// Replaces `range` with `insert`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub insert: String,
}

impl Edit {
    pub fn new(range: Range<usize>, insert: impl Into<String>) -> Self {
        Self { range, insert: insert.into() }
    }
}

/// A selection from `anchor` to `head`. The caret is at `head`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head }
    }

    pub fn caret(at: usize) -> Self {
        Self::new(at, at)
    }

    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
}

/// Edits applied together. Ranges refer to the text before any of them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Transaction {
    edits: Vec<Edit>,
    /// The selection to set afterwards. By default the old one is mapped.
    pub selection: Option<Selection>,
}

impl Transaction {
    /// Panics if any edits overlap.
    pub fn new(mut edits: Vec<Edit>) -> Self {
        edits.sort_by_key(|edit| (edit.range.start, edit.range.end));
        assert!(
            edits.windows(2).all(|pair| pair[0].range.end <= pair[1].range.start),
            "overlapping edits"
        );
        Self { edits, selection: None }
    }

    pub fn replace(range: Range<usize>, insert: impl Into<String>) -> Self {
        Self::new(vec![Edit::new(range, insert)])
    }

    pub fn select(mut self, selection: Selection) -> Self {
        self.selection = Some(selection);
        self
    }

    pub fn edits(&self) -> &[Edit] {
        &self.edits
    }

    pub fn is_empty(&self) -> bool {
        self.edits.is_empty()
    }

    /// Where `offset` ends up. Offsets in a replaced range move to its end.
    pub fn map(&self, offset: usize) -> usize {
        let (mut removed, mut added) = (0, 0);
        for edit in &self.edits {
            if edit.range.start > offset {
                break;
            }
            added += edit.insert.len();
            if edit.range.end > offset {
                return edit.range.start - removed + added;
            }
            removed += edit.range.len();
        }
        offset - removed + added
    }

    /// Applies the edits and returns the transaction that reverts them.
    pub(crate) fn apply(&self, text: &mut Text) -> Transaction {
        let mut inverse = Vec::with_capacity(self.edits.len());
        let (mut removed, mut added) = (0, 0);
        for edit in &self.edits {
            let start = edit.range.start - removed + added;
            inverse.push(Edit::new(
                start..start + edit.insert.len(),
                text.slice(start..start + edit.range.len()),
            ));
            text.replace(start..start + edit.range.len(), &edit.insert);
            removed += edit.range.len();
            added += edit.insert.len();
        }
        Transaction { edits: inverse, selection: None }
    }
}
