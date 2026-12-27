use std::ops::Range;

use crate::{Edit, Selection, Text, Transaction};

/// Decides whether an edit joins the previous undo step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    Typing,
    Deleting,
    Command,
    /// Completes the edit before it, as one step.
    Joined,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    Typing,
    Deleting,
    Composing,
    Single,
    Joined,
}

struct Step {
    id: u64,
    changes: Vec<(Transaction, Transaction)>,
    before: Selection,
    after: Selection,
}

/// Text with a selection, undo history and saved state.
#[derive(Default)]
pub struct Document {
    text: Text,
    selection: Selection,
    revision: u64,
    undo: Vec<Step>,
    redo: Vec<Step>,
    next_step: u64,
    saved_step: Option<u64>,
    open_group: Option<Group>,
    composing: Option<Range<usize>>,
    pending: Vec<Edit>,
}

impl Document {
    /// A clean document holding `content`.
    pub fn new(content: impl Into<String>) -> Self {
        Self { text: Text::new(content), saved_step: Some(0), ..Self::default() }
    }

    pub fn text(&self) -> &Text {
        &self.text
    }

    pub fn selection(&self) -> Selection {
        self.selection
    }

    /// Increases with every change to the text.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The provisional text of an unfinished input method composition.
    pub fn composing(&self) -> Option<Range<usize>> {
        self.composing.clone()
    }

    pub fn is_dirty(&self) -> bool {
        self.saved_step != Some(self.current_step())
    }

    pub fn mark_saved(&mut self) {
        self.saved_step = Some(self.current_step());
        self.open_group = None;
    }

    /// Marks the text as differing from the file, as after crash recovery.
    pub fn mark_unsaved(&mut self) {
        self.saved_step = None;
    }

    pub fn select(&mut self, selection: Selection) {
        let selection =
            Selection::new(self.text.clip(selection.anchor), self.text.clip(selection.head));
        if selection != self.selection {
            self.selection = selection;
            self.open_group = None;
        }
    }

    /// Replaces the selection with `insert`.
    pub fn insert(&mut self, insert: &str, kind: EditKind) {
        let range = self.selection.range();
        let caret = Selection::caret(range.start + insert.len());
        self.apply(Transaction::replace(range, insert).select(caret), kind);
    }

    pub fn apply(&mut self, transaction: Transaction, kind: EditKind) {
        self.composing = None;
        let group = match kind {
            EditKind::Typing => Group::Typing,
            EditKind::Deleting => Group::Deleting,
            EditKind::Command => Group::Single,
            EditKind::Joined => Group::Joined,
        };
        self.record(transaction, group);
    }

    /// Shows provisional input method text in place of `range`, the previous
    /// provisional text, or the selection. `selected` is relative to `insert`.
    pub fn compose(
        &mut self,
        range: Option<Range<usize>>,
        insert: &str,
        selected: Option<Range<usize>>,
    ) {
        let range = self.composition_target(range);
        let selected = selected.unwrap_or(insert.len()..insert.len());
        let selection = Selection::new(range.start + selected.start, range.start + selected.end);
        let start = range.start;
        self.record(Transaction::replace(range, insert).select(selection), Group::Composing);
        self.composing = (!insert.is_empty()).then(|| start..start + insert.len());
    }

    /// Replaces the provisional text with the final one.
    pub fn commit_composition(&mut self, insert: &str) {
        let range = self.composition_target(None);
        let caret = Selection::caret(range.start + insert.len());
        self.record(Transaction::replace(range, insert).select(caret), Group::Composing);
        self.finish_composition();
    }

    /// Accepts the provisional text as it is.
    pub fn finish_composition(&mut self) {
        self.composing = None;
        self.open_group = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(step) = self.undo.pop() else { return false };
        for (_, inverse) in step.changes.iter().rev() {
            self.change(inverse);
        }
        self.selection = step.before;
        self.redo.push(step);
        self.finish_composition();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(step) = self.redo.pop() else { return false };
        for (forward, _) in &step.changes {
            self.change(forward);
        }
        self.selection = step.after;
        self.undo.push(step);
        self.finish_composition();
        true
    }

    /// Every edit since the last call, in the order it was applied.
    pub fn take_pending_edits(&mut self) -> Vec<Edit> {
        std::mem::take(&mut self.pending)
    }

    fn current_step(&self) -> u64 {
        self.undo.last().map_or(0, |step| step.id)
    }

    fn composition_target(&self, range: Option<Range<usize>>) -> Range<usize> {
        range.or(self.composing.clone()).unwrap_or(self.selection.range())
    }

    fn record(&mut self, transaction: Transaction, group: Group) {
        if transaction.is_empty() {
            if let Some(selection) = transaction.selection {
                self.select(selection);
            }
            return;
        }
        let before = self.selection;
        let joins = self.joins_open_step(&transaction, group);
        let inverse = self.change(&transaction);
        self.selection = transaction.selection.unwrap_or_else(|| {
            Selection::new(transaction.map(before.anchor), transaction.map(before.head))
        });
        let after = self.selection;
        self.redo.clear();
        match self.undo.last_mut().filter(|_| joins) {
            Some(step) => {
                step.changes.push((transaction, inverse));
                step.after = after;
            }
            None => {
                self.next_step += 1;
                let changes = vec![(transaction, inverse)];
                self.undo.push(Step { id: self.next_step, changes, before, after });
            }
        }
        self.open_group = Some(group);
    }

    fn joins_open_step(&self, transaction: &Transaction, group: Group) -> bool {
        if group == Group::Joined {
            return self.open_group.is_some();
        }
        if group == Group::Single || self.open_group != Some(group) {
            return false;
        }
        if group != Group::Typing {
            return true;
        }
        let [edit] = transaction.edits() else { return false };
        let after_space =
            self.text.slice(0..edit.range.start).ends_with(|c: char| c.is_whitespace());
        let starts_word = after_space && !edit.insert.starts_with(char::is_whitespace);
        edit.range.is_empty() && !starts_word && !edit.insert.contains('\n')
    }

    fn change(&mut self, transaction: &Transaction) -> Transaction {
        let (mut removed, mut added) = (0, 0);
        for edit in transaction.edits() {
            let start = edit.range.start - removed + added;
            self.pending.push(Edit::new(start..start + edit.range.len(), &*edit.insert));
            removed += edit.range.len();
            added += edit.insert.len();
        }
        self.revision += 1;
        transaction.apply(&mut self.text)
    }
}
