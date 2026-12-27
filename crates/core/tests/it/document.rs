use plainleaf_core::{Document, Edit, EditKind, Selection, Transaction};
use proptest::prelude::*;

fn typed(doc: &mut Document, text: &str) {
    doc.insert(text, EditKind::Typing);
}

#[test]
fn typing_replaces_the_selection_and_moves_the_caret() {
    let mut doc = Document::new("hello world");
    doc.select(Selection::new(6, 11));
    typed(&mut doc, "you");
    assert_eq!(doc.text().as_str(), "hello you");
    assert_eq!(doc.selection(), Selection::caret(9));
}

#[test]
fn consecutive_typing_is_one_undo_step() {
    let mut doc = Document::new("");
    typed(&mut doc, "a");
    typed(&mut doc, "b");
    doc.undo();
    assert_eq!(doc.text().as_str(), "");
}

#[test]
fn moving_the_caret_starts_a_new_undo_step() {
    let mut doc = Document::new("");
    typed(&mut doc, "a");
    doc.select(Selection::caret(0));
    typed(&mut doc, "b");
    doc.undo();
    assert_eq!(doc.text().as_str(), "a");
}

#[test]
fn a_new_word_starts_a_new_undo_step() {
    let mut doc = Document::new("");
    typed(&mut doc, "a");
    typed(&mut doc, " ");
    typed(&mut doc, "b");
    doc.undo();
    assert_eq!(doc.text().as_str(), "a ");
}

#[test]
fn undo_restores_the_selection_from_before_the_edit() {
    let mut doc = Document::new("hello");
    doc.select(Selection::new(5, 0));
    typed(&mut doc, "x");
    doc.undo();
    assert_eq!(doc.selection(), Selection::new(5, 0));
}

#[test]
fn redo_restores_the_undone_text_and_caret() {
    let mut doc = Document::new("");
    typed(&mut doc, "hi");
    doc.undo();
    doc.redo();
    assert_eq!(doc.text().as_str(), "hi");
    assert_eq!(doc.selection(), Selection::caret(2));
}

#[test]
fn a_new_edit_discards_redo() {
    let mut doc = Document::new("");
    typed(&mut doc, "a");
    doc.undo();
    typed(&mut doc, "b");
    assert!(!doc.redo());
    assert_eq!(doc.text().as_str(), "b");
}

#[test]
fn a_transaction_applies_all_edits_in_original_coordinates() {
    let mut doc = Document::new("one two");
    doc.apply(
        Transaction::new(vec![Edit::new(0..3, "1"), Edit::new(4..7, "2")]),
        EditKind::Command,
    );
    assert_eq!(doc.text().as_str(), "1 2");
    doc.undo();
    assert_eq!(doc.text().as_str(), "one two");
}

#[test]
#[should_panic(expected = "overlapping edits")]
fn overlapping_edits_are_rejected() {
    Transaction::new(vec![Edit::new(0..3, ""), Edit::new(2..4, "")]);
}

#[test]
fn undoing_back_to_the_saved_text_makes_it_clean() {
    let mut doc = Document::new("a");
    doc.mark_saved();
    typed(&mut doc, "b");
    assert!(doc.is_dirty());
    doc.undo();
    assert!(!doc.is_dirty());
}

#[test]
fn typing_after_a_save_is_undone_only_back_to_the_save() {
    let mut doc = Document::new("");
    typed(&mut doc, "a");
    doc.mark_saved();
    typed(&mut doc, "b");
    doc.undo();
    assert_eq!(doc.text().as_str(), "a");
    assert!(!doc.is_dirty());
}

#[test]
fn a_different_edit_after_undoing_past_a_save_stays_dirty() {
    let mut doc = Document::new("");
    typed(&mut doc, "a");
    doc.mark_saved();
    doc.undo();
    typed(&mut doc, "b");
    assert!(doc.is_dirty());
}

#[test]
fn revision_changes_on_edit_and_on_undo() {
    let mut doc = Document::new("");
    let first = doc.revision();
    typed(&mut doc, "a");
    let second = doc.revision();
    doc.undo();
    assert!(first < second && second < doc.revision());
}

#[test]
fn pending_edits_replay_an_old_snapshot_to_the_current_text() {
    let mut doc = Document::new("abc");
    let mut old = doc.text().clone();
    doc.take_pending_edits();
    doc.select(Selection::caret(1));
    typed(&mut doc, "X");
    doc.undo();
    typed(&mut doc, "Y");
    for edit in doc.take_pending_edits() {
        old.replace(edit.range, &edit.insert);
    }
    assert_eq!(old.as_str(), "aYbc");
}

#[test]
fn composition_replaces_its_own_provisional_text() {
    let mut doc = Document::new("ab");
    doc.select(Selection::caret(1));
    doc.compose(None, "に", None);
    doc.compose(None, "日本", None);
    assert_eq!(doc.text().as_str(), "a日本b");
    assert_eq!(doc.composing(), Some(1..7));
}

#[test]
fn a_committed_composition_is_one_undo_step() {
    let mut doc = Document::new("ab");
    doc.select(Selection::caret(1));
    doc.compose(None, "に", None);
    doc.compose(None, "日本", None);
    doc.commit_composition("日本");
    assert_eq!(doc.composing(), None);
    doc.undo();
    assert_eq!(doc.text().as_str(), "ab");
}

#[test]
fn positions_after_an_edit_shift_with_it() {
    let change = Transaction::new(vec![Edit::new(2..4, "xyz")]);
    assert_eq!(change.map(1), 1);
    assert_eq!(change.map(3), 5);
    assert_eq!(change.map(6), 7);
}

proptest! {
    #[test]
    fn undo_and_redo_retrace_any_history(
        steps in prop::collection::vec((0usize..60, 0usize..60, "[a \n😀]{0,4}"), 1..12)
    ) {
        let mut doc = Document::new("start 😀 text");
        for (a, b, insert) in &steps {
            let (a, b) = (doc.text().clip(*a), doc.text().clip(*b));
            doc.select(Selection::new(a, b));
            doc.insert(insert, EditKind::Typing);
        }
        let end = doc.text().as_str().to_owned();
        while doc.undo() {}
        prop_assert_eq!(doc.text().as_str(), "start 😀 text");
        while doc.redo() {}
        prop_assert_eq!(doc.text().as_str(), end);
    }
}

#[test]
fn a_joined_edit_is_undone_with_the_one_before_it() {
    let mut document = Document::new("/x");
    document.apply(Transaction::replace(0..2, ""), EditKind::Command);
    document.apply(Transaction::replace(0..0, "# "), EditKind::Joined);
    document.undo();
    assert_eq!(document.text().as_str(), "/x");
    assert!(!document.can_undo());
}
