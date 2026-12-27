use std::{fs, path::PathBuf, sync::Arc};

use plainleaf_app::{
    buffer::ParserFactory,
    recovery::{Draft, DraftKeeper, Recovery},
    session::Session,
};
use plainleaf_core::EditKind;
use plainleaf_markdown::MarkdownParser;
use tempfile::TempDir;

fn parser() -> ParserFactory {
    Arc::new(|| Box::new(MarkdownParser::default()))
}

fn blank() -> Session {
    Session::blank(1, parser(), Arc::new(|| {}))
}

fn typed(mut session: Session, text: &str) -> Session {
    session.buffer.edit(|document| document.insert(text, EditKind::Typing));
    session
}

fn file(dir: &TempDir, text: &str) -> PathBuf {
    let path = dir.path().join("note.md");
    fs::write(&path, text).unwrap();
    path
}

fn opened(dir: &TempDir, text: &str) -> Session {
    Session::open(1, &file(dir, text), parser(), Arc::new(|| {})).unwrap()
}

#[test]
fn a_new_document_is_untitled_and_clean() {
    assert_eq!(blank().title(), "Untitled");
    assert!(!blank().is_dirty());
}

#[test]
fn an_opened_document_is_named_after_its_file() {
    assert_eq!(opened(&TempDir::new().unwrap(), "a").title(), "note.md");
}

#[test]
fn saving_writes_the_file_and_makes_it_clean() {
    let dir = TempDir::new().unwrap();
    let mut session = typed(opened(&dir, "b"), "a");
    session.save().unwrap();
    assert!(!session.is_dirty());
    assert_eq!(fs::read_to_string(dir.path().join("note.md")).unwrap(), "ab");
}

#[test]
fn a_failed_save_keeps_the_document_dirty() {
    let dir = TempDir::new().unwrap();
    let mut session = typed(opened(&dir, "b"), "a");
    file(&dir, "theirs");
    assert!(session.save().is_err());
    assert!(session.is_dirty());
}

#[test]
fn saving_as_gives_the_document_its_new_file() {
    let dir = TempDir::new().unwrap();
    let mut session = typed(blank(), "a");
    session.save_as(&dir.path().join("new.md")).unwrap();
    assert_eq!(session.title(), "new.md");
    assert!(!session.is_dirty());
}

#[test]
fn reloading_takes_the_disk_version_and_can_be_undone() {
    let dir = TempDir::new().unwrap();
    let mut session = typed(opened(&dir, "b"), "a");
    file(&dir, "theirs");
    session.reload().unwrap();
    assert_eq!(session.buffer.document().text().as_str(), "theirs");
    assert!(!session.is_dirty());
    session.buffer.edit(|document| document.undo());
    assert_eq!(session.buffer.document().text().as_str(), "ab");
    assert!(session.is_dirty());
}

#[test]
fn unsaved_work_is_offered_as_a_draft_once_per_change() {
    let mut session = blank();
    assert_eq!(session.draft_to_keep(), None);
    session = typed(session, "a");
    assert_eq!(session.draft_to_keep(), Some(Draft { path: None, text: "a".into() }));
    assert_eq!(session.draft_to_keep(), None);
}

#[test]
fn a_restored_draft_is_unsaved_work_on_its_file() {
    let dir = TempDir::new().unwrap();
    let draft = Draft { path: Some(file(&dir, "old")), text: "newer".into() };
    let mut session = Session::restore(7, draft, parser(), Arc::new(|| {}));
    assert_eq!(session.title(), "note.md");
    assert!(session.is_dirty());
    session.save().unwrap();
    assert_eq!(fs::read_to_string(dir.path().join("note.md")).unwrap(), "newer");
}

#[test]
fn a_restored_draft_whose_file_is_gone_can_be_saved_back() {
    let path = TempDir::new().unwrap().path().join("gone.md");
    let draft = Draft { path: Some(path), text: "a".into() };
    let session = Session::restore(7, draft, parser(), Arc::new(|| {}));
    assert_eq!(session.title(), "Untitled");
    assert!(session.is_dirty());
}

#[test]
fn drafts_are_written_and_removed_in_order() {
    let dir = TempDir::new().unwrap();
    let recovery = Recovery::new(dir.path());
    let keeper = DraftKeeper::new(recovery.clone());
    let draft = Draft { path: None, text: "a".repeat(1_000_000) };
    keeper.keep(1, draft.clone());
    keeper.discard(1);
    keeper.keep(2, draft.clone());
    keeper.finish();
    assert_eq!(recovery.drafts(), [(2, draft)]);
}
