use std::{fs, path::PathBuf};

use plainleaf_app::recovery::{Draft, Recovery};
use tempfile::TempDir;

fn texts(recovery: &Recovery) -> Vec<(u64, String)> {
    recovery.drafts().into_iter().map(|(id, draft)| (id, draft.text)).collect()
}

fn draft(text: &str) -> Draft {
    Draft { path: Some(PathBuf::from("/notes/a.md")), text: text.into() }
}

#[test]
fn drafts_survive_a_restart() {
    let dir = TempDir::new().unwrap();
    Recovery::new(dir.path()).keep(1, &draft("work")).unwrap();
    assert_eq!(Recovery::new(dir.path()).drafts(), [(1, draft("work"))]);
}

#[test]
fn a_newer_draft_replaces_the_older_one() {
    let dir = TempDir::new().unwrap();
    let recovery = Recovery::new(dir.path());
    recovery.keep(1, &draft("old")).unwrap();
    recovery.keep(1, &draft("new")).unwrap();
    assert_eq!(texts(&recovery), [(1, "new".into())]);
}

#[test]
fn a_discarded_draft_is_gone() {
    let dir = TempDir::new().unwrap();
    let recovery = Recovery::new(dir.path());
    recovery.keep(1, &draft("a")).unwrap();
    recovery.discard(1);
    assert!(recovery.drafts().is_empty());
}

#[test]
fn a_damaged_draft_does_not_hide_the_others() {
    let dir = TempDir::new().unwrap();
    let recovery = Recovery::new(dir.path());
    recovery.keep(1, &draft("good")).unwrap();
    fs::write(dir.path().join("2.json"), "{").unwrap();
    assert_eq!(texts(&recovery), [(1, "good".into())]);
    assert!(dir.path().join("2.json").exists(), "the damaged file is kept for inspection");
}

#[test]
fn a_missing_folder_means_no_drafts() {
    let dir = TempDir::new().unwrap();
    assert!(Recovery::new(dir.path().join("none")).drafts().is_empty());
}
